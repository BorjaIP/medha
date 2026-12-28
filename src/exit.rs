use std::collections::BTreeMap;

use serde::Serialize;

use crate::error::MedhaError;

pub const OK: i32 = 0;
pub const FAILURE: i32 = 1;
pub const USAGE: i32 = 2;
pub const CONFLICT: i32 = 3;
pub const CONTRACT: i32 = 4;
pub const VERIFICATION: i32 = 5;
pub const REFUSAL: i32 = 6;
pub const REVIEW_CAP: i32 = 7;
pub const BUDGET: i32 = 8;
pub const LESSON: i32 = 9;
pub const LOOP_FIRST: i32 = 10;
pub const LOOP_LAST: i32 = 17;
pub const UNTRUSTED: i32 = 18;
pub const LOOP_GOAL: i32 = 19;
pub const FINDINGS: i32 = 20;
pub const LOOP_PLATEAU: i32 = 21;
pub const RUN_REVIEW_CAP: i32 = 22;
pub const LOOP_BUDGET_USD: i32 = 23;
pub const RUN_QUOTA: i32 = 24;
pub const RUN_ITERATIONS: i32 = 25;
pub const INTERRUPTED: i32 = 130;

#[derive(Serialize)]
struct Envelope<'a> {
    ok: bool,
    code: i32,
    error: &'a str,
    message: String,
    details: BTreeMap<String, String>,
}

#[must_use]
pub fn json_envelope(err: &MedhaError) -> String {
    let envelope = Envelope {
        ok: false,
        code: err.code(),
        error: err.kind(),
        message: err.to_string(),
        details: BTreeMap::new(),
    };
    serde_json::to_value(&envelope)
        .and_then(|value| serde_json::to_string(&value))
        .unwrap_or_else(|_| {
            String::from(
                r#"{"code":1,"details":{},"error":"failure","message":"envelope serialisation failed","ok":false}"#,
            )
        })
}
