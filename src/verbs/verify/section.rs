#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Check {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) run: Option<String>,
    pub(crate) line: String,
}

#[must_use]
pub(crate) fn has(text: &str) -> bool {
    text.lines().any(|line| line.trim_end() == "## Checks")
}

fn value_of(item: &str, key: &str) -> Option<String> {
    item.split(" · ").find_map(|segment| {
        let (name, value) = segment.split_once(':')?;
        (name.trim() == key).then(|| value.trim().to_owned())
    })
}

#[must_use]
pub(crate) fn parse(text: &str) -> Vec<Check> {
    let mut found = Vec::new();
    let (mut inside, mut done) = (false, false);
    for line in text.lines() {
        let trimmed = line.trim_end();
        if done {
            continue;
        }
        if trimmed == "## Checks" {
            inside = true;
            continue;
        }
        if inside && trimmed.starts_with("## ") {
            done = true;
            continue;
        }
        if !inside {
            continue;
        }
        let Some(item) = trimmed.trim_start().strip_prefix("- ") else {
            continue;
        };
        if item.trim().is_empty() {
            continue;
        }
        found.push(Check {
            id: value_of(item, "id").unwrap_or_default(),
            kind: value_of(item, "kind").unwrap_or_default(),
            run: value_of(item, "run"),
            line: item.trim().to_owned(),
        });
    }
    found
}

#[must_use]
pub(crate) fn line(id: &str, command: &str) -> String {
    format!("- id: {id} · kind: command · run: {command}")
}

#[must_use]
pub(crate) fn with_section(text: &str, body: &[String]) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
    if let Some(start) = lines.iter().position(|line| line.trim_end() == "## Checks") {
        let end = lines[start + 1..]
            .iter()
            .position(|line| line.starts_with("## "))
            .map_or(lines.len(), |offset| start + 1 + offset);
        lines.drain(start..end);
    }
    let at = lines
        .iter()
        .position(|line| line.starts_with("## "))
        .unwrap_or(lines.len());
    let mut out: Vec<String> = lines[..at].to_vec();
    while out.last().is_some_and(|line| line.trim().is_empty()) {
        out.pop();
    }
    if !out.is_empty() {
        out.push(String::new());
    }
    out.push("## Checks".to_owned());
    out.extend(body.iter().cloned());
    let tail: Vec<String> = lines[at..].to_vec();
    if !tail.is_empty() {
        out.push(String::new());
        out.extend(tail);
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_is_read_until_the_next_heading() {
        let text = "# v\nproposed-by: agent · t\n\n## Checks\n- id: fmt · kind: command · run: cargo fmt\n- id: guide · kind: file-exists · path: docs/a.md\n\n## Runs\n- id: not-a-check\n";
        let checks = parse(text);
        assert_eq!(checks.len(), 2);
        assert_eq!(checks[0].id, "fmt");
        assert_eq!(checks[0].kind, "command");
        assert_eq!(checks[0].run.as_deref(), Some("cargo fmt"));
        assert_eq!(checks[1].id, "guide");
        assert_eq!(checks[1].run, None);
        assert!(has(text));
        assert!(parse("## Runs\n").is_empty());
    }

    #[test]
    fn a_section_is_appended_replaced_in_place_and_kept_before_runs() {
        let body = [line("test", "cargo test --locked")];
        assert_eq!(
            with_section("", &body),
            "## Checks\n- id: test · kind: command · run: cargo test --locked\n"
        );
        let text = "command: true\n";
        assert_eq!(
            with_section(text, &body),
            "command: true\n\n## Checks\n- id: test · kind: command · run: cargo test --locked\n"
        );
        let text = "proposed-by: agent · t\n\n## Checks\n- id: old · kind: command · run: true\n\n## Runs\n- x\n";
        assert_eq!(
            with_section(text, &[line("fmt", "cargo fmt --all --check")]),
            "proposed-by: agent · t\n\n## Checks\n- id: fmt · kind: command · run: cargo fmt --all --check\n\n## Runs\n- x\n"
        );
        let text = "proposed-by: agent · t\n\n## Checks\n- id: old · kind: command · run: true\n";
        assert_eq!(
            with_section(text, &body),
            "proposed-by: agent · t\n\n## Checks\n- id: test · kind: command · run: cargo test --locked\n"
        );
    }
}
