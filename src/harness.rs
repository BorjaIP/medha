//! Which harness invoked the verb, as a closed vocabulary.
//!
//! The runner stamps it onto the `**Run:**` line, never the agent that did the work: a model can
//! claim any harness, an environment variable cannot. Anything outside the list is `unknown`,
//! because a guess is worse than a gap.

use std::ffi::OsString;

use crate::error::MedhaError;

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

/// The harness type a **Run:** line names, in either form: the stamped `harness:<type>` or the
/// `harness <type>[:<model>]` spec `start --harness` writes. Only a whole ` · ` field is read, so a
/// run note that merely starts with `harness` stays prose.
#[must_use]
pub fn type_in(text: &str) -> Option<&str> {
    text.split(" · ").find_map(|field| {
        let spec = field
            .strip_prefix("harness ")
            .or_else(|| field.strip_prefix("harness:"))?;
        let kind = spec.split_once(':').map_or(spec, |(kind, _)| kind);
        (!kind.contains(char::is_whitespace)).then_some(kind)
    })
}

/// The whole ` · ` field [`type_in`] reads, prefix and model included.
#[must_use]
pub fn field_in(text: &str) -> Option<&str> {
    text.split(" · ").find(|field| type_in(field).is_some())
}

/// The harness type a **Run:** line names when it is outside [`NAMES`], or `None` when the line
/// names no type or a known one.
#[must_use]
pub fn unknown_in(text: &str) -> Option<&str> {
    type_in(text).filter(|named| !known(named))
}

/// An explicit `--harness` value as a **Run:** token, or `None` when it is not `<type>` or
/// `<type>:<model>` with a `<type>` from [`NAMES`].
#[must_use]
pub fn spec(text: &str) -> Option<&str> {
    let spec = text.trim();
    let (kind, model) = spec.split_once(':').unwrap_or((spec, ""));
    let clean = !spec.contains([' ', '\t', '\n', '\r', '·']);
    let has_model = !spec.contains(':') || !model.is_empty();
    (clean && has_model && known(kind)).then_some(spec)
}

/// The **Run:** token this start writes: the explicit `--harness` spec verbatim as
/// `harness <spec>`, else the detected `harness:<type>`.
///
/// # Errors
/// The explicit value is not `<type>` or `<type>:<model>` with a `<type>` from [`NAMES`].
pub fn token(
    explicit: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<String, MedhaError> {
    let Some(explicit) = explicit.map(str::trim).filter(|spec| !spec.is_empty()) else {
        return Ok(format!("harness:{}", detect(env)));
    };
    match spec(explicit) {
        Some(spec) => Ok(format!("harness {spec}")),
        None => Err(MedhaError::Usage(format!(
            "--harness takes <type> or <type>:<model> with <type> one of {}: {explicit}",
            NAMES.join(" ")
        ))),
    }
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
        move |key| owned.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone())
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

    #[test]
    fn both_forms_name_the_type_and_a_bad_one_is_reported() {
        assert_eq!(
            type_in("started 2026-12-09 10:00 · harness claude-code:sonnet"),
            Some("claude-code")
        );
        assert_eq!(type_in("harness:codex"), Some("codex"));
        assert_eq!(type_in("started 2026-12-09 10:00"), None);
        assert_eq!(unknown_in("harness claude-code:sonnet"), None);
        assert_eq!(unknown_in("harness grok:model"), Some("grok"));
        assert_eq!(unknown_in("started x · harness grok"), Some("grok"));
    }

    #[test]
    fn a_run_note_that_starts_with_harness_is_not_a_spec() {
        let line = "started 2026-12-09 10:00 · harness restart mid-task · harness:codex";
        assert_eq!(type_in(line), Some("codex"));
        assert_eq!(unknown_in(line), None);
    }

    #[test]
    fn a_harness_field_inside_a_run_line_is_still_read() {
        let line = "started 2026-12-09 10:00 · repo /r · harness grok:model · outcome passed";
        assert_eq!(type_in(line), Some("grok"));
        assert_eq!(unknown_in(line), Some("grok"));
    }

    #[test]
    fn an_explicit_spec_is_typed_or_written_verbatim() {
        assert_eq!(spec("claude-code"), Some("claude-code"));
        assert_eq!(
            spec("hermes:deepseek-v4.1-flash"),
            Some("hermes:deepseek-v4.1-flash")
        );
        assert_eq!(spec("grok:model"), None);
        assert_eq!(spec("codex:"), None);
        assert_eq!(spec("two words"), None);
        assert_eq!(
            token(Some("claude-code:sonnet"), &only(&[]))
                .ok()
                .as_deref(),
            Some("harness claude-code:sonnet")
        );
        assert_eq!(
            token(None, &only(&[("CODEX_HOME", "/x")])).ok().as_deref(),
            Some("harness:codex")
        );
        assert!(token(Some("grok"), &only(&[])).is_err());
    }
}
