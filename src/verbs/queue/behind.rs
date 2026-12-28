use std::path::Path;

use serde_json::Value;

use crate::clock::Clock;

use super::checks::record_land;
use super::model::Row;

pub(super) fn refuse_behind(
    view: &Value,
    number: u64,
    state: &Path,
    row: &Row,
    clock: &dyn Clock,
) -> Result<(), (u8, String)> {
    if view.get("mergeStateStatus").and_then(Value::as_str) != Some("BEHIND") {
        return Ok(());
    }
    let command = format!("gh pr update-branch {number}");
    record_land(state, row, "behind", &command, clock);
    Err((
        6,
        format!(
            "the pull request is behind main: run `{command}`, then pull the branch and verify it again, because the update changes the judged sha"
        ),
    ))
}
