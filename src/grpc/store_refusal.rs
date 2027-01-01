//! A `-db` refusal's internal reason, encoded and decoded once (yaadgaar 154).
//!
//! A `-db` used to give the reason for a refusal only as prose. A logic tier
//! cannot branch on prose, so it rebuilt a status from the code alone, and it
//! could not tell one FAILED_PRECONDITION from another. Here a `-db` attaches a
//! [`StoreRefusalReason`] as a `google.rpc.ErrorInfo` detail, and a logic tier
//! reads it back.
//!
//! **INTERNAL ONLY** (ruling (a) on yaadgaar 154, 2026-11-07). A reason drives
//! the logic tier's log line, a closed-set counter label (D67) and the choice
//! among the constant bodies ADR-0657 already allows. It never gives the end
//! caller a new distinction. A logic tier returns every status through
//! [`strip`], so the detail stops at the logic tier.
//!
//! Written once for the reason ADR-0484 gives: an encoder in each `-db` and a
//! decoder in each logic tier are six places to disagree about the domain or
//! the spelling, and a disagreement reads as UNSPECIFIED everywhere with no
//! error.

use tonic::{Code, Status};
use tonic_types::{ErrorDetails, StatusExt};

use crate::pb::yadgar::common::v1::StoreRefusalReason;

/// The `ErrorInfo.domain` of every store refusal reason.
pub const DOMAIN: &str = "yadgar.store";

/// A refusal with `code` and `message`, carrying `reason` as an `ErrorInfo`
/// detail: `domain` is [`DOMAIN`] and `reason` is the value's full name, as
/// `yadgar.common.v1.StoreRefusalReason` declares it. Never the number.
///
/// The code and the message are exactly what the caller passes. The detail
/// adds a reason and changes nothing a caller already reads.
pub fn refuse(code: Code, reason: StoreRefusalReason, message: impl Into<String>) -> Status {
    Status::with_error_details(
        code,
        message,
        ErrorDetails::with_error_info(
            reason.as_str_name(),
            DOMAIN,
            std::collections::HashMap::<String, String>::new(),
        ),
    )
}

/// The reason `status` carries, or UNSPECIFIED.
///
/// **The result is always a value of the closed set** (D67), because a logic
/// tier uses it as a metric label. No detail, a detail in another domain, or a
/// name this build does not know all read UNSPECIFIED. A `-db` that predates
/// this module therefore reads UNSPECIFIED too, with no error.
pub fn reason_of(status: &Status) -> StoreRefusalReason {
    status
        .get_details_error_info()
        .filter(|info| info.domain == DOMAIN)
        .and_then(|info| StoreRefusalReason::from_str_name(&info.reason))
        .unwrap_or(StoreRefusalReason::Unspecified)
}

/// `status` with the same code and message, and nothing else: no details and
/// no metadata.
///
/// A logic tier returns every status through this, so a store reason never
/// reaches an end caller (ruling (a)). The metadata goes too, because the
/// details can also travel there as `grpc-status-details-bin`, and a logic
/// tier's response carries only what the logic tier chose.
pub fn strip(status: Status) -> Status {
    Status::new(status.code(), status.message())
}
