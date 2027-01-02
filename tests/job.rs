//! A job's wide event (D67 "Jobs use the same envelope"): one `KIND_JOB`
//! record per run, with `rows_touched`, and no call metrics.

mod common;

use std::collections::BTreeMap;

use common::capture;
use metrics_util::debugging::DebuggingRecorder;
use yadgar_telemetry::job::Job;

/// One job, one record: kind 4, the names, the outcome and what it touched.
///
/// Catches: `finish` not setting `finished` (two records), `Kind::Job`
/// replaced by another kind, or the count landing in `rows_returned`.
#[test]
fn a_finished_job_records_once_as_a_job() {
    let (records, _guard) = capture();

    let job = Job::start("taskdb", "claim_sweep");
    job.finish("capped", 42);

    let record = records.only();
    assert_eq!(record["kind"], 4, "KIND_JOB = 4");
    assert_eq!(record["service"], "taskdb");
    assert_eq!(record["tool"], "claim_sweep");
    assert_eq!(record["outcome"], "capped");
    assert_eq!(record["rows_touched"], 42);
    assert_eq!(record["rows_returned"], 0);
}

/// A job that ends without `finish` (a panic, a cancelled future) is still
/// recorded, as a `Call` is, under the value that says so.
///
/// Catches: deleting `impl Drop for Job`.
#[test]
fn a_dropped_job_still_records_as_unrecorded() {
    let (records, _guard) = capture();

    drop(Job::start("taskdb", "claim_sweep"));

    let record = records.only();
    assert_eq!(record["outcome"], "UNRECORDED");
    assert_eq!(record["kind"], 4);
    assert_eq!(record["rows_touched"], 0);
}

/// The proto field is a `uint32`; a count above it is pinned at the top, never
/// wrapped to a small number.
///
/// Catches: `n as u32`, which wraps `u32::MAX + 1` to 0.
#[test]
fn rows_touched_saturates_at_the_proto_width() {
    let (records, _guard) = capture();
    Job::start("m", "t").finish("ok", u64::from(u32::MAX) + 1);
    assert_eq!(records.only()["rows_touched"], u64::from(u32::MAX));
}

/// The duration is measured from `start`, in microseconds.
///
/// Catches: a duration that is always zero.
#[test]
fn a_job_records_how_long_it_ran() {
    let (records, _guard) = capture();
    let job = Job::start("m", "t");
    std::thread::sleep(std::time::Duration::from_millis(2));
    job.finish("ok", 0);
    let us = records.only()["duration_us"].as_u64().expect("a number");
    assert!(us >= 2_000, "ran at least 2 ms, recorded {us} us");
}

/// A job owns its metrics (a sweep has `yadgar_<m>_<k>_sweep_total`); it is not
/// an RPC, so it adds nothing to `yadgar_calls_total` and the other call
/// metrics.
///
/// Catches: `Job` calling `metrics::record`.
#[test]
fn a_job_emits_no_call_metrics() {
    let (_records, _guard) = capture();
    let recorder = DebuggingRecorder::new();
    let snapshotter = recorder.snapshotter();
    metrics::with_local_recorder(&recorder, || {
        Job::start("m", "t").finish("ok", 5);
        drop(Job::start("m", "t"));
    });
    let names: BTreeMap<String, ()> = snapshotter
        .snapshot()
        .into_vec()
        .into_iter()
        .map(|(k, _, _, _)| (k.key().name().to_string(), ()))
        .collect();
    assert!(names.is_empty(), "a job emitted call metrics: {names:?}");
}
