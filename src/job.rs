//! A job's wide event: D67 "Jobs use the same envelope".
//!
//! Consolidation, a `-db`'s retention sweep, the drainer: the same
//! [`CallRecord`](crate::pb::yadgar::telemetry::v1::CallRecord) a call emits,
//! with `kind` = `KIND_JOB`, its duration, and `rows_touched` in place of the
//! bytes a call returns. One record per run.
//!
//! **Not a [`Call`](crate::observe::Call).** A job answers no request, so it
//! has no scope to carry and no gRPC status; its names are the owner's, known
//! at run time rather than `'static`; and it owns its metrics (a sweep has its
//! `yadgar_<module>_<kind>_sweep_total`). So a job emits the wide event only and
//! adds nothing to `yadgar_calls_total` or the other call metrics, which count
//! RPCs.

use std::time::Instant;

use crate::pb::yadgar::telemetry::v1::Kind;
use crate::record;

/// A job run in progress. Start it before the work; [`Job::finish`] it after.
///
/// A `Job` that is dropped unfinished (a panic, a cancelled future) still
/// emits, with outcome `UNRECORDED` and no rows, as a dropped `Call` does: a
/// run is recorded whatever happens to it.
pub struct Job {
    service: String,
    tool: String,
    started: Instant,
    span: tracing::Span,
    finished: bool,
}

impl Job {
    /// Open a span and start the clock. `service` is the owner that runs the
    /// job (which hop, as on a call); `tool` names the job, e.g.
    /// `claim_sweep`. Both are code names, never user content.
    pub fn start(service: &str, tool: &str) -> Self {
        let span = tracing::info_span!("job", service = service, tool = tool);
        Self {
            service: service.to_string(),
            tool: tool.to_string(),
            started: Instant::now(),
            span,
            finished: false,
        }
    }

    /// The span, for a job that wants to enter it or attach its own fields.
    pub fn span(&self) -> &tracing::Span {
        &self.span
    }

    /// Emit the one record for this run.
    ///
    /// `outcome` is the job's own BOUNDED label, the value its metrics carry
    /// (a sweep: `ok`, `capped`, `deadlock`, `unavailable`). `rows_touched` is
    /// what it changed; above `u32::MAX`, the proto field's width, it is
    /// recorded as `u32::MAX`, never wrapped.
    ///
    /// Never blocks and never fails the job (D67), as [`record::emit`].
    pub fn finish(mut self, outcome: &str, rows_touched: u64) {
        self.finished = true;
        self.emit(outcome, rows_touched);
    }

    fn emit(&self, outcome: &str, rows_touched: u64) {
        let record = record::Builder::new(&self.service, &self.tool, Kind::Job)
            .outcome(outcome)
            .duration(self.started.elapsed())
            .rows_touched(u32::try_from(rows_touched).unwrap_or(u32::MAX))
            .build();
        record::emit(&record);
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        if !self.finished {
            self.emit("UNRECORDED", 0);
        }
    }
}
