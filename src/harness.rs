//! Which harness invoked the verb, as a closed vocabulary.
//!
//! The runner stamps it onto the `**Run:**` line, never the agent that did the work: a model can
//! claim any harness, an environment variable cannot. Anything outside the list is `unknown`,
//! because a guess is worse than a gap.

use std::ffi::OsString;

/// The values `harness:` may take, `unknown` included.
pub const NAMES: [&str; 7] = [
    "claude-code",
    "codex",
    "hermes",
    "opencode",
    "cursor",
    "human",
    "unknown",
];

/// Whether `name` is one of [`NAMES`].
#[must_use]
pub fn known(name: &str) -> bool {
    NAMES.contains(&name)
}

/// The harness that invoked this process: `MEDHA_HARNESS` when it names a known one, else the
/// first environment signature found, else `unknown`.
#[must_use]
pub fn detect(env: &dyn Fn(&str) -> Option<OsString>) -> &'static str {
    let has = |key: &str| env(key).is_some_and(|value| !value.is_empty());
    if let Some(named) = env("MEDHA_HARNESS") {
        let named = named.to_string_lossy().into_owned();
        if let Some(found) = NAMES.iter().find(|name| **name == named) {
            return found;
        }
        return "unknown";
    }
    if has("CLAUDECODE") || has("CLAUDE_CODE_ENTRYPOINT") {
        "claude-code"
    } else if has("CODEX_SANDBOX") || has("CODEX_THREAD_ID") || has("CODEX_HOME") {
        "codex"
    } else if has("HERMES_HOME") || has("HERMES_SESSION") || has("HERMES_AGENT") {
        "hermes"
    } else if has("OPENCODE") {
        "opencode"
    } else if has("CURSOR_TRACE_ID") {
        "cursor"
    } else {
        "unknown"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let owned: Vec<(String, OsString)> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), OsString::from(v)))
            .collect();
        move |key| {
            owned
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v.clone())
        }
    }

    #[test]
    fn a_signature_names_the_harness_and_a_stranger_is_unknown() {
        assert_eq!(detect(&only(&[("CLAUDECODE", "1")])), "claude-code");
        assert_eq!(detect(&only(&[("CODEX_HOME", "/x")])), "codex");
        assert_eq!(detect(&only(&[("HERMES_HOME", "/y")])), "hermes");
        assert_eq!(detect(&only(&[])), "unknown");
        assert_eq!(detect(&only(&[("MEDHA_HARNESS", "cursor")])), "cursor");
        assert_eq!(detect(&only(&[("MEDHA_HARNESS", "grok")])), "unknown");
    }
}
