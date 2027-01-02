//! The builder and the wire shape.
//!
//! `build()` returns the `CallRecord`, so every field the builder sets is
//! assertable — and `Wire` is what a collector actually parses, so its field
//! MAPPING is a contract. Transposing `user_id` and `project_id` there produces
//! telemetry that is wrong in a way `src/observe.rs:19-21` admits no test
//! catches. These tests are that test.

mod common;

use std::sync::Arc;
use std::time::Duration;

use common::{capture, Capture};
use yadgar_telemetry::estimator::{Class, VERSION};
use yadgar_telemetry::pb::yadgar::telemetry::v1::{CallRecord, Kind};
use yadgar_telemetry::record::{self, Builder};

/// Every field `Wire` serialises, in the order it declares them. A collector
/// parses these NAMES; renaming or dropping one is a breaking change to
/// something outside this repository.
const ALWAYS_PRESENT: &[&str] = &[
    "request_id",
    "instance_id",
    "user_id",
    "project_id",
    "tool",
    "service",
    "kind",
    "outcome",
    "duration_us",
    "bytes_returned",
    "words_returned",
    "rows_returned",
    "suppressed_by_dedup",
    "bytes_suppressed",
];

/// Round-trip one record through `emit` and read back what a collector sees.
fn emitted(record: &CallRecord) -> serde_json::Value {
    let (records, _guard) = capture();
    record::emit(record);
    records.only()
}

fn keys(value: &serde_json::Value) -> Vec<String> {
    let mut keys: Vec<String> = value
        .as_object()
        .expect("a record is a JSON object")
        .keys()
        .cloned()
        .collect();
    keys.sort();
    keys
}

/// The scope fields are four strings of the same type, which is exactly why
/// transposing two of them is invisible. Four DISTINCT values are what make it
/// visible.
///
/// Catches: swapping `user_id` and `project_id` in `Wire::from`, or in
/// `Builder::scope`.
#[test]
fn each_scope_field_lands_in_its_own_wire_column() {
    let record = Builder::new("the-service", "the-tool", Kind::Read)
        .scope("the-request", "the-instance", "the-user", "the-project")
        .outcome("OK")
        .build();

    let wire = emitted(&record);
    assert_eq!(wire["request_id"], "the-request");
    assert_eq!(wire["instance_id"], "the-instance");
    assert_eq!(wire["user_id"], "the-user");
    assert_eq!(wire["project_id"], "the-project");
    assert_eq!(wire["service"], "the-service");
    assert_eq!(wire["tool"], "the-tool");
}

/// The record a collector parses has exactly these keys. An added one is a
/// schema change nobody downstream agreed to; a missing one is a column that
/// silently becomes null.
#[test]
fn the_wire_carries_exactly_the_always_present_fields() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .scope("r", "i", "u", "p")
        .outcome("OK")
        .build();

    let mut expected: Vec<String> = ALWAYS_PRESENT.iter().map(|s| (*s).to_string()).collect();
    expected.sort();
    assert_eq!(keys(&emitted(&record)), expected);
}

/// MICROseconds, as the field name and the proto both say. Milliseconds would
/// be a thousandfold error that every latency dashboard would render as a
/// plausible number.
///
/// Catches: `d.as_micros()` becoming `d.as_millis()`.
#[test]
fn duration_is_recorded_in_microseconds() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .duration(Duration::from_millis(3))
        .build();
    assert_eq!(
        record.duration_us, 3_000,
        "three milliseconds is three thousand microseconds"
    );

    let record = Builder::new("svc", "Tool", Kind::Read)
        .duration(Duration::from_micros(1_234))
        .build();
    assert_eq!(record.duration_us, 1_234);
    assert_eq!(emitted(&record)["duration_us"], 1_234);
}

/// `payload` measures AND estimates from the same features, and the estimate is
/// never separated from the version that produced it.
///
/// Catches: `payload` dropping the estimate, or attaching one with no version.
#[test]
fn payload_records_the_measurement_and_an_estimate_carrying_its_version() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .payload("alpha beta gamma", Class::Prose)
        .build();

    assert_eq!(record.bytes_returned, 16, "the raw measurement, kept as-is");
    assert_eq!(record.words_returned, 3);
    assert_eq!(
        record.tokens_estimated,
        Some(4),
        "16 bytes of prose over 4.0, against 3 words times 1.3 — words win"
    );
    assert_eq!(record.estimator_version.as_deref(), Some(VERSION));

    let wire = emitted(&record);
    assert_eq!(wire["tokens_estimated"], 4);
    assert_eq!(wire["estimator_version"], VERSION);
}

/// The two optionals are OMITTED rather than sent as null when nothing measured
/// the payload — an estimate of zero and no estimate at all are different facts.
#[test]
fn an_unmeasured_payload_omits_the_estimate_entirely() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .outcome("INTERNAL")
        .build();
    let wire = emitted(&record);
    assert!(wire.get("tokens_estimated").is_none());
    assert!(wire.get("estimator_version").is_none());
}

/// `payload` measures a rendering; `encoded_bytes` measures the wire. Bytes
/// come from the wire, words from the rendering — each feature from the source
/// that actually has it.
///
/// Catches: `encoded_bytes` made a no-op, or clobbering the word count too.
#[test]
fn encoded_bytes_replaces_the_byte_count_and_leaves_the_words() {
    let rendered = "a much longer rendered debug string than the wire form";
    let record = Builder::new("svc", "Tool", Kind::Read)
        .payload(rendered, Class::Envelope)
        .encoded_bytes(12)
        .build();

    assert_eq!(
        record.bytes_returned,
        12,
        "the wire's 12, not the rendering's {}",
        rendered.len()
    );
    assert_eq!(
        record.words_returned, 10,
        "words survive: the encoded form has none to offer"
    );
}

/// The counters that are not the payload: rows, and D49's pair.
#[test]
fn rows_and_the_dedup_pair_are_recorded_separately() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .rows_returned(5)
        .dedup(true, 4_096)
        .build();

    assert_eq!(record.rows_returned, 5);
    assert!(record.suppressed_by_dedup);
    assert_eq!(record.bytes_suppressed, 4_096);

    let wire = emitted(&record);
    assert_eq!(wire["rows_returned"], 5);
    assert_eq!(wire["suppressed_by_dedup"], true);
    assert_eq!(wire["bytes_suppressed"], 4_096);
}

/// `kind` is one of the few fields that may also be a metric label, so it is an
/// enum and it reaches the wire as its numeric discriminant.
#[test]
fn kind_reaches_the_wire_as_its_discriminant() {
    for (kind, discriminant) in [
        (Kind::Read, 1),
        (Kind::Write, 2),
        (Kind::Generate, 3),
        (Kind::Job, 4),
    ] {
        let record = Builder::new("svc", "Tool", kind).build();
        assert_eq!(record.kind(), kind);
        assert_eq!(emitted(&record)["kind"], discriminant);
    }
}

/// D67's rule, at the point it was only half true: serialisation failure was
/// handled, the WRITE was a `println!` that panics on a closed stdout.
///
/// Catches: `emit` propagating or unwrapping a sink error.
#[test]
fn emit_survives_a_sink_that_cannot_write() {
    let _guard = record::set_sink(Arc::new(common::FailingSink));
    record::emit(
        &Builder::new("svc", "Tool", Kind::Read)
            .outcome("OK")
            .build(),
    );
}

/// The default sink is stdout and is restored the moment an override's guard
/// drops — an override that leaked would silently swallow a service's telemetry.
#[test]
fn an_override_lasts_exactly_as_long_as_its_guard() {
    let capture = Arc::new(Capture::default());
    {
        let _guard = record::set_sink(capture.clone());
        record::emit(&Builder::new("svc", "Inside", Kind::Read).build());
    }
    record::emit(&Builder::new("svc", "Outside", Kind::Read).build());

    let records = capture.records();
    assert_eq!(records.len(), 1, "only the record emitted under the guard");
    assert_eq!(records[0]["tool"], "Inside");
}

/// An over-long request id is cut on the record itself, with the same bound and
/// marker `request_id::capped` gives, so a service that never calls `capped`
/// still cannot put an unbounded caller string on every record (D25: cap, never
/// refuse). The record is built, not rejected.
///
/// Catches: `Builder::scope` storing `request_id` uncapped.
#[test]
fn an_over_long_request_id_is_capped_on_the_record() {
    let long = "z".repeat(1000);
    let record = Builder::new("svc", "Tool", Kind::Read)
        .scope(&long, "i", "u", "p")
        .outcome("OK")
        .build();
    let cut = format!("{}...", "z".repeat(256));
    assert_eq!(record.request_id, cut);
    assert_eq!(emitted(&record)["request_id"], cut.as_str());
}

/// An id of 256 characters or fewer is stored byte-for-byte as before: the cap
/// must not alter any id a hop already recorded.
///
/// Catches: a cap that rewrites, trims or re-marks an id inside the bound.
#[test]
fn a_request_id_within_the_cap_is_recorded_unchanged() {
    for id in ["", "0192e5a0-7c3d-7000-8000-000000000000", &"a".repeat(256)] {
        let record = Builder::new("svc", "Tool", Kind::Read)
            .scope(id, "i", "u", "p")
            .build();
        assert_eq!(record.request_id, id);
    }
}

/// What `emit` wrote before `subject` and `subject_level` existed, for one
/// fixed record, byte for byte. Every consumer's output is pinned to it: the
/// two new fields are skipped when absent, so nothing a collector already
/// parses may move, not even the key order.
///
/// Catches: a new field serialised as `null` or `""`, or inserted before an old
/// one.
const GOLDEN_WITHOUT_SUBJECT: &str = r#"{"request_id":"r","instance_id":"i","user_id":"u","project_id":"p","tool":"Tool","service":"svc","kind":1,"outcome":"OK","duration_us":0,"bytes_returned":0,"words_returned":0,"rows_returned":0,"suppressed_by_dedup":false,"bytes_suppressed":0}"#;

fn emitted_line(record: &CallRecord) -> String {
    let (records, _guard) = capture();
    record::emit(record);
    let lines = records.lines();
    assert_eq!(lines.len(), 1, "expected one record, got: {lines:?}");
    lines[0].clone()
}

#[test]
fn a_record_with_no_subject_is_byte_identical_to_the_old_output() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .scope("r", "i", "u", "p")
        .outcome("OK")
        .build();
    assert_eq!(record.subject, None);
    assert_eq!(record.subject_level, None);
    assert_eq!(emitted_line(&record), GOLDEN_WITHOUT_SUBJECT);
}

#[test]
fn a_record_with_both_fields_serialises_both_after_the_old_fields() {
    let record = Builder::new("svc", "Tool", Kind::Read)
        .scope("r", "i", "u", "p")
        .outcome("OK")
        .subject("the-prompt")
        .subject_level("team")
        .build();
    assert_eq!(record.subject.as_deref(), Some("the-prompt"));
    assert_eq!(record.subject_level.as_deref(), Some("team"));

    let line = emitted_line(&record);
    let old = GOLDEN_WITHOUT_SUBJECT.trim_end_matches('}');
    assert_eq!(
        line,
        format!(r#"{old},"subject":"the-prompt","subject_level":"team"}}"#)
    );
}

#[test]
fn each_field_is_omitted_on_its_own_when_the_other_is_set() {
    let only_subject = Builder::new("svc", "Tool", Kind::Read).subject("n").build();
    let wire = emitted(&only_subject);
    assert_eq!(wire["subject"], "n");
    assert!(wire.get("subject_level").is_none());

    let only_level = Builder::new("svc", "Tool", Kind::Read)
        .subject_level("org")
        .build();
    let wire = emitted(&only_level);
    assert_eq!(wire["subject_level"], "org");
    assert!(wire.get("subject").is_none());
}

/// Cap, never refuse (D25): a long name is cut with the `request_id` marker, on
/// a character boundary, and the cut value is at most CAP plus the marker.
#[test]
fn subject_and_level_are_capped_like_a_request_id() {
    use yadgar_telemetry::request_id::{CAP, CUT_MARKER};

    let long = "é".repeat(CAP + 50);
    let record = Builder::new("svc", "Tool", Kind::Read)
        .subject(&long)
        .subject_level(&long)
        .build();
    let expected = format!("{}{CUT_MARKER}", "é".repeat(CAP));
    assert_eq!(record.subject.as_deref(), Some(expected.as_str()));
    assert_eq!(record.subject_level.as_deref(), Some(expected.as_str()));

    let exact = "a".repeat(CAP);
    let record = Builder::new("svc", "Tool", Kind::Read)
        .subject(&exact)
        .build();
    assert_eq!(
        record.subject.as_deref(),
        Some(exact.as_str()),
        "a value at the cap is stored unchanged"
    );
}

/// `rows_touched` is its own column, never `rows_returned` (D67: a job reports
/// what it changed, a `-db` read what it returned; summing them is meaningless).
///
/// Catches: the setter writing `rows_returned`, or `Wire` not carrying the
/// field at all.
#[test]
fn rows_touched_is_its_own_field_on_the_record_and_the_wire() {
    let record = Builder::new("svc", "claim_sweep", Kind::Job)
        .rows_touched(7)
        .build();
    assert_eq!(record.rows_touched, 7);
    assert_eq!(record.rows_returned, 0);

    let wire = emitted(&record);
    assert_eq!(wire["rows_touched"], 7);
    assert_eq!(wire["rows_returned"], 0);
}

/// A job that changed nothing says so: `0` on the wire, not an absent key a
/// collector reads as null. Proto3 cannot tell an unset `uint32` from zero, so
/// the kind decides.
///
/// Catches: skipping the field when it is zero regardless of kind.
#[test]
fn a_job_record_carries_rows_touched_even_at_zero() {
    let record = Builder::new("svc", "claim_sweep", Kind::Job).build();
    let wire = emitted(&record);
    assert_eq!(wire["rows_touched"], 0);
}

/// What a job's record looks like byte for byte: the old fields in their old
/// order, then `rows_touched` last, so a collector that parses the old columns
/// reads a job record unchanged.
///
/// Catches: `rows_touched` inserted before an old field.
#[test]
fn a_job_record_serialises_rows_touched_after_the_old_fields() {
    let record = Builder::new("svc", "Tool", Kind::Job)
        .scope("r", "i", "u", "p")
        .outcome("ok")
        .rows_touched(3)
        .build();
    assert_eq!(
        emitted_line(&record),
        r#"{"request_id":"r","instance_id":"i","user_id":"u","project_id":"p","tool":"Tool","service":"svc","kind":4,"outcome":"ok","duration_us":0,"bytes_returned":0,"words_returned":0,"rows_returned":0,"suppressed_by_dedup":false,"bytes_suppressed":0,"rows_touched":3}"#
    );
}

/// A call that is not a job and sets no `rows_touched` keeps today's output:
/// the golden line above, with no `rows_touched` key.
///
/// Catches: `rows_touched` serialised on every record.
#[test]
fn a_non_job_record_without_rows_touched_omits_the_key() {
    for kind in [Kind::Read, Kind::Write, Kind::Generate] {
        let record = Builder::new("svc", "Tool", kind).build();
        let wire = emitted(&record);
        assert!(
            wire.get("rows_touched").is_none(),
            "{kind:?} must not carry rows_touched: {wire}"
        );
    }
}
