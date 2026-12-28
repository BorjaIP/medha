use std::ffi::OsString;
use std::time::Duration;

use crate::verbs::{Ran, run_with_timeout, shell};

const DEFAULT_STOP_SECS: u64 = 300;
const ENV_STOP_TIMEOUT: &str = "MEDHA_LOOP_TIMEOUT";

pub(super) fn stop_timeout(env: &dyn Fn(&str) -> Option<OsString>) -> u64 {
    env(ENV_STOP_TIMEOUT)
        .and_then(|value| value.into_string().ok())
        .filter(|text| !text.is_empty() && !text.starts_with('0'))
        .filter(|text| text.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|text| text.parse::<u64>().ok())
        .unwrap_or(DEFAULT_STOP_SECS)
}

pub(super) fn goal_met(line: &str, cap: u64, stderr: &mut String) -> bool {
    goal_in(line, None, cap, stderr)
}

pub(super) fn goal_in(
    line: &str,
    tree: Option<&std::path::Path>,
    cap: u64,
    stderr: &mut String,
) -> bool {
    let mut command = shell(line);
    if let Some(tree) = tree {
        command.current_dir(tree);
    }
    match run_with_timeout(command, Duration::from_secs(cap), false) {
        Ran::Exited { code, .. } => code == 0,
        Ran::TimedOut => {
            stderr.push_str(&format!(
                "medha: the stop line was still running at {cap}s, so goal is not met\n"
            ));
            false
        }
        Ran::SpawnFailed => false,
    }
}
