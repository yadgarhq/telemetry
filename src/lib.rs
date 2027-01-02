//! `yadgar-telemetry` — D67's instrumentation seam.
//!
//! Three signals, one emission point, and they are not interchangeable:
//!
//! | | carries | why it cannot be one of the others |
//! | --- | --- | --- |
//! | metric | `tool`, `kind`, `outcome` — BOUNDED | a per-user label is one series per user per tool |
//! | wide event | plus user, instance, project, exact timestamp | unbounded dimensions have to live somewhere |
//! | span | causality across hops | answers *where the time went*, which neither other can |
//!
//! **The cardinality rule is the whole boundary**: an unbounded dimension goes on
//! the event, never on a metric label.
//!
//! **Emission never blocks and never fails a call.** This sits on `recall`, the
//! only latency-critical path (D67, after D25). A record that cannot be written is lost and
//! the call still succeeds — telemetry that can fail a request is a new outage
//! source bolted to every path in the system.
//!
//! That is the exact opposite of the capability probe (D69), which must ALWAYS
//! fail boot. The two rules point opposite ways on purpose.
//!
//! # Text an operator reads is written once, too
//!
//! [`diagnose::chain`] and `grpc::status_name` are not signals and do not
//! belong in the table above. They are here for the reason D19 and D51 give:
//! each had been written once per service, and a phrase rendered per service is
//! a phrase five services can disagree about. `status_name` bounds the label a
//! dashboard groups by; `chain` is the sentence a refusing process leaves in a
//! crash loop.
//!
//! **`grpc::status_name` is written in plain backticks rather than as an
//! intra-doc link, and deliberately.** It sits behind the `grpc` feature, and a
//! link to an item behind a `cfg` is a broken link in the build where the `cfg`
//! is off.

#![forbid(unsafe_code)]

pub mod diagnose;
pub mod estimator;
#[cfg(feature = "grpc")]
pub mod grpc;
pub mod job;
pub mod metrics;
pub mod observe;
pub mod record;
pub mod request_id;

/// Generated from the vendored contract (D16, D70).
pub mod pb {
    pub mod yadgar {
        pub mod common {
            pub mod v1 {
                include!(concat!(env!("OUT_DIR"), "/yadgar.common.v1.rs"));
            }
        }
        pub mod telemetry {
            pub mod v1 {
                include!(concat!(env!("OUT_DIR"), "/yadgar.telemetry.v1.rs"));
            }
        }
    }
}
