//! The exit-code table (`docs/guardrails.md`) and the JSON failure envelope.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::error::MedhaError;

/// Success, including an idempotent no-op.
pub const OK: i32 = 0;
/// Operational failure, lint errors, nothing to do, task not found.
pub const FAILURE: i32 = 1;
/// Usage error, invalid flag, unreadable config, unlisted vault.
pub const USAGE: i32 = 2;
/// Lock timeout, or a precondition state mismatch.
pub const CONFLICT: i32 = 3;
/// Malformed ledger contract.
pub const CONTRACT: i32 = 4;
/// Verification failed, or Trace/Baseline missing on close.
pub const VERIFICATION: i32 = 5;
/// Receipt or gate refusal.
pub const REFUSAL: i32 = 6;
/// Review WIP cap reached, or the trace cites a harvested transcript.
pub const REVIEW_CAP: i32 = 7;
/// Budget exceeded, or a preflight check failed.
pub const BUDGET: i32 = 8;
/// A lesson is required or unusable when closing.
pub const LESSON: i32 = 9;
/// First loop stop reason (`budget-tokens`).
pub const LOOP_FIRST: i32 = 10;
/// Last loop stop reason (`gate`).
pub const LOOP_LAST: i32 = 17;
pub const UNTRUSTED: i32 = 18;
/// The loop's `stop:` line was met (`goal`); 18 was already taken.
pub const LOOP_GOAL: i32 = 19;
/// Interrupted by SIGINT (128 + 2).
pub const INTERRUPTED: i32 = 130;

/// The failure envelope written to stderr under `--json`.
///
/// Field order here is irrelevant: [`json_envelope`] goes through
/// `serde_json::Value`, whose map is a `BTreeMap`, so the keys come out sorted.
#[derive(Serialize)]
struct Envelope<'a> {
    ok: bool,
    code: i32,
    error: &'a str,
    message: String,
    details: BTreeMap<String, String>,
}

/// `{"code":<n>,"details":{},"error":"<kind>","message":"<msg>","ok":false}`,
/// keys sorted, no trailing newline.
#[must_use]
pub fn json_envelope(err: &MedhaError) -> String {
    let envelope = Envelope {
        ok: false,
        code: err.code(),
        error: err.kind(),
        message: err.to_string(),
        details: BTreeMap::new(),
    };
    // Serialising plain strings, integers and an empty map cannot fail; fall
    // back to a fixed envelope rather than panic if that ever stops being true.
    serde_json::to_value(&envelope)
        .and_then(|value| serde_json::to_string(&value))
        .unwrap_or_else(|_| {
            String::from(
                r#"{"code":1,"details":{},"error":"failure","message":"envelope serialisation failed","ok":false}"#,
            )
        })
}
