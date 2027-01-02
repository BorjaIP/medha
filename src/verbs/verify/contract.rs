use crate::lock::sha256_hex;
use std::path::Path;

use crate::verbs::{acceptance_command, command_trust, folder_name};

pub(crate) const CHANGED: &str = "the command changed after it was approved";
pub(crate) const PERSON: &str = "person";

#[must_use]
pub(crate) fn approve_command(project_dir: &Path) -> String {
    format!("medha acceptance {} --approve", folder_name(project_dir))
}

#[must_use]
pub(crate) fn approve_hint(project_dir: &Path) -> String {
    format!("; {}", approve_command(project_dir))
}

#[must_use]
pub(crate) fn propose_hint(project_dir: &Path) -> String {
    format!(
        "; medha acceptance {} --propose proposes a checks section",
        folder_name(project_dir)
    )
}

#[must_use]
pub(crate) fn line_value(text: &str, key: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            return None;
        }
        let rest = trimmed.strip_prefix(key)?.trim_start().strip_prefix(':')?;
        Some(rest.trim().to_owned())
    })
}

#[must_use]
pub(crate) fn canonical(text: &str) -> String {
    let items = crate::ledger::checks::project_lines(text);
    if items.is_empty() {
        let command = acceptance_command(text).unwrap_or_default();
        return format!(
            "{command}\n{}",
            line_value(text, "source").unwrap_or_default()
        );
    }
    crate::ledger::checks::canonical_join(items)
}

#[must_use]
pub(crate) fn hash(canonical: &str) -> String {
    sha256_hex(canonical.as_bytes())
}

#[must_use]
pub(crate) fn short(canonical: &str) -> String {
    hash(canonical).chars().take(12).collect()
}

#[must_use]
pub(crate) fn source_of(text: &str) -> String {
    line_value(text, "source")
        .filter(|source| !source.is_empty())
        .unwrap_or_else(|| PERSON.to_owned())
}

pub(crate) fn decide(text: &str) -> Option<Result<(), String>> {
    let approved = line_value(text, "approved-sha256");
    let proposed = line_value(text, "proposed-by").is_some();
    let Some(approved) = approved else {
        return proposed.then(|| {
            Err("its command was proposed by a machine and no person approved it".to_owned())
        });
    };
    let by = line_value(text, "approved-by").filter(|by| !by.is_empty());
    let sound = by.is_some() && approved == hash(&canonical(text));
    Some(if sound {
        Ok(())
    } else {
        Err(CHANGED.to_owned())
    })
}

#[must_use]
pub(crate) fn approval_changed(text: &str) -> bool {
    matches!(decide(text), Some(Err(why)) if why == CHANGED)
}

#[must_use]
pub(crate) fn is_legacy(text: &str) -> bool {
    decide(text).is_none() && acceptance_command(text).is_some() && command_trust(text).is_ok()
}

#[must_use]
pub(crate) fn needs_approval(text: &str) -> bool {
    let absent = |key: &str| {
        line_value(text, key)
            .filter(|value| !value.is_empty())
            .is_none()
    };
    acceptance_command(text).is_some() && absent("written-by") && absent("approved-sha256")
}

#[must_use]
pub(crate) fn with_fields(text: &str, fields: &[(&str, &str)]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    for (key, value) in fields {
        let line = format!("{key}: {value}");
        let at = lines.iter().position(|l| {
            let trimmed = l.trim_start();
            !trimmed.starts_with('#')
                && trimmed
                    .strip_prefix(key)
                    .is_some_and(|rest| rest.trim_start().starts_with(':'))
        });
        match at {
            Some(at) => lines[at] = line,
            None => {
                let mut end = lines
                    .iter()
                    .position(|l| l.starts_with("## "))
                    .unwrap_or(lines.len());
                while end > 0 && lines[end - 1].trim().is_empty() {
                    end -= 1;
                }
                lines.insert(end, line);
            }
        }
    }
    lines.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn approved(command: &str, source: &str) -> String {
        let text = format!("command: {command}\nsource: {source}\n");
        format!(
            "command: {command}\nsource: {source}\napproved-by: me · t · tty\napproved-sha256: {}\n",
            hash(&canonical(&text))
        )
    }

    #[test]
    fn the_hash_binds_the_command_and_its_source() {
        assert_eq!(hash("a").len(), 64);
        assert_ne!(hash("a"), hash("b"));
        assert_ne!(
            canonical("command: a\nsource: b\n"),
            canonical("command: a\nsource: c\n")
        );
    }

    #[test]
    fn an_approved_section_binds_every_line_and_an_edit_is_a_change() {
        let text = "approved-by: me · t · tty\n\n## Checks\n- id: fmt · kind: command · run: cargo fmt\n- id: guide · kind: file-exists · path: docs/a.md\n";
        let approved = format!("{text}approved-sha256: {}\n", hash(&canonical(text)));
        assert_eq!(decide(&approved), Some(Ok(())));
        assert!(approval_changed(
            &approved.replace("cargo fmt", "cargo test")
        ));
    }

    #[test]
    fn an_approval_holds_until_either_line_changes() {
        let text = approved("cargo test", "cargo");
        assert_eq!(decide(&text), Some(Ok(())));
        assert!(approval_changed(&text.replace("cargo test", "true")));
        assert!(approval_changed(
            &text.replace("source: cargo", "source: person")
        ));
        assert!(approval_changed(
            &text.replace("approved-by: me · t · tty\n", "")
        ));
    }

    #[test]
    fn a_proposal_and_a_declaration_are_not_approvals() {
        assert_eq!(decide("written-by: me\ncommand: true\n"), None);
        assert!(is_legacy("written-by: me\ncommand: true\n"));
        assert!(!is_legacy(&approved("true", "person")));
        let proposed = decide("written-by: me\ncommand: true\nproposed-by: agent · t\n");
        assert!(matches!(proposed, Some(Err(why)) if why.contains("proposed")));
    }

    #[test]
    fn an_old_verify_needs_approval_without_a_usable_author_or_hash() {
        assert!(needs_approval("command: true\n"));
        assert!(needs_approval("written-by:\ncommand: true\n"));
        assert!(!needs_approval("written-by: me\ncommand: true\n"));
        assert!(!needs_approval("command: true\napproved-sha256: abc\n"));
        assert!(!needs_approval("written-by: me\n"));
    }

    #[test]
    fn fields_replace_in_place_and_otherwise_land_before_the_first_section() {
        let text = "# h\ncommand: a\n\n## Runs\n- x\n";
        let out = with_fields(text, &[("command", "b"), ("source", "cargo")]);
        assert_eq!(out, "# h\ncommand: b\nsource: cargo\n\n## Runs\n- x\n");
        assert_eq!(with_fields("", &[("command", "b")]), "command: b\n");
    }
}
