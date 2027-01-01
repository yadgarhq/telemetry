//! `store_refusal`, the one encoder and the one decoder of a `-db` refusal's
//! internal reason (yaadgaar 154).
//!
//! The reason travels as a `google.rpc.ErrorInfo` detail. These tests read that
//! detail with `tonic-types` directly where the wire form is the claim, so a
//! helper that agrees only with itself cannot pass them.

#![cfg(feature = "grpc")]

use std::collections::HashMap;

use tonic::{Code, Status};
use tonic_types::{ErrorDetails, StatusExt};
use yadgar_telemetry::grpc::store_refusal::{reason_of, refuse, strip, DOMAIN};
use yadgar_telemetry::pb::yadgar::common::v1::StoreRefusalReason;

/// Every value the contract declares, written out rather than iterated from
/// the generated type: a table read from the code under test agrees with it by
/// construction.
const ALL: &[StoreRefusalReason] = &[
    StoreRefusalReason::Unspecified,
    StoreRefusalReason::VersionMoved,
    StoreRefusalReason::NotFoundInScope,
    StoreRefusalReason::NotModifiable,
    StoreRefusalReason::InvalidField,
    StoreRefusalReason::WriteRaced,
    StoreRefusalReason::IdempotencyKeyReused,
];

fn with_error_info(reason: &str, domain: &str) -> Status {
    Status::with_error_details(
        Code::FailedPrecondition,
        "refused",
        ErrorDetails::with_error_info(reason, domain, HashMap::new()),
    )
}

/// Catches: a `refuse` that drops the detail, or a `reason_of` that reads the
/// wrong field or collapses every value to one.
#[test]
fn every_reason_carries_its_own_name_and_reads_back() {
    for &reason in ALL {
        let status = refuse(Code::FailedPrecondition, reason, "refused");
        assert_eq!(reason_of(&status), reason, "{reason:?}");
    }
}

/// The wire form is the contract's: domain `yadgar.store`, reason the value's
/// FULL name, never a number (yadgar.common.v1.StoreRefusalReason).
///
/// Catches: a shortened name, the number as text, or another domain.
#[test]
fn the_detail_is_error_info_in_the_store_domain_with_the_full_value_name() {
    let status = refuse(
        Code::FailedPrecondition,
        StoreRefusalReason::VersionMoved,
        "m",
    );
    let info = status
        .get_details_error_info()
        .expect("an ErrorInfo detail");
    assert_eq!(DOMAIN, "yadgar.store");
    assert_eq!(info.domain, "yadgar.store");
    assert_eq!(info.reason, "STORE_REFUSAL_REASON_VERSION_MOVED");
    assert!(info.metadata.is_empty(), "{:?}", info.metadata);
}

/// `refuse` changes nothing a caller already reads: the code and the message
/// stay exactly what the `-db` chose.
#[test]
fn refuse_keeps_the_code_and_the_message() {
    let status = refuse(
        Code::Aborted,
        StoreRefusalReason::WriteRaced,
        "raced — retry",
    );
    assert_eq!(status.code(), Code::Aborted);
    assert_eq!(status.message(), "raced — retry");
}

/// D67: the reason becomes a metric label, so whatever arrives must read as a
/// value of the closed set. A status from a `-db` that predates this, or from
/// anything else, carries no detail.
#[test]
fn a_status_with_no_detail_reads_unspecified() {
    let status = Status::failed_precondition("refused");
    assert_eq!(reason_of(&status), StoreRefusalReason::Unspecified);
}

/// Catches: a `reason_of` that trusts the name without checking the domain —
/// another system's ErrorInfo could then pick a label.
#[test]
fn a_detail_from_another_domain_reads_unspecified() {
    let status = with_error_info("STORE_REFUSAL_REASON_VERSION_MOVED", "example.com");
    assert_eq!(reason_of(&status), StoreRefusalReason::Unspecified);
}

/// Catches: a name this build does not know (a newer `-db`, or caller-shaped
/// text) widening the label set instead of collapsing to UNSPECIFIED.
#[test]
fn an_unknown_name_in_the_store_domain_reads_unspecified() {
    for name in [
        "STORE_REFUSAL_REASON_SOMETHING_NEW",
        "VERSION_MOVED",
        "1",
        "",
    ] {
        let status = with_error_info(name, DOMAIN);
        assert_eq!(
            reason_of(&status),
            StoreRefusalReason::Unspecified,
            "{name:?}"
        );
    }
}

/// Ruling (a): the reason never reaches an end caller. `strip` is what a logic
/// tier returns through, so the stripped status must carry no detail at all,
/// and the same code and message.
///
/// Catches: a `strip` that returns its input, or one that rebuilds the status
/// but copies the details across.
#[test]
fn strip_removes_the_detail_and_keeps_the_code_and_the_message() {
    let stripped = strip(refuse(
        Code::FailedPrecondition,
        StoreRefusalReason::NotModifiable,
        "refused",
    ));
    assert_eq!(stripped.code(), Code::FailedPrecondition);
    assert_eq!(stripped.message(), "refused");
    assert!(stripped.details().is_empty(), "{:?}", stripped.details());
    assert!(stripped.get_details_error_info().is_none());
    assert_eq!(reason_of(&stripped), StoreRefusalReason::Unspecified);
}

/// `strip` also drops the status's metadata: a logic tier's response carries
/// only what the logic tier chose, and `grpc-status-details-bin` can ride there
/// too.
#[test]
fn strip_drops_metadata() {
    let mut status = refuse(Code::NotFound, StoreRefusalReason::NotFoundInScope, "gone");
    status
        .metadata_mut()
        .insert("x-yadgar-store-hint", "anything".parse().unwrap());
    let stripped = strip(status);
    assert!(stripped.metadata().is_empty(), "{:?}", stripped.metadata());
}
