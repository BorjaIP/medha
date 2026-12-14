use crate::ledger::Document;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Kpi {
    pub line: usize,
    pub command: String,
    pub blind: Option<Blind>,
    pub boundaries: Vec<Boundary>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Boundary {
    pub line: usize,
    pub text: String,
    pub enforcement: String,
}

pub const CHECKS: [&str; 6] = ["touch", "denied", "receipt", "baseline", "verify", "lock"];

pub const WISH: &str = "wish";

pub const ENFORCEMENT_HELP: &str = "boundary: expected <text> enforcement: <check|wish>";

#[must_use]
pub fn is_enforcement(value: &str) -> bool {
    CHECKS.contains(&value)
}

#[must_use]
pub fn is_known(value: &str) -> bool {
    value == WISH || is_enforcement(value)
}

#[must_use]
pub fn enforcement_error(value: &str) -> String {
    format!(
        "boundary enforcement \"{value}\" is not one of {} (or {WISH})",
        CHECKS.join(", ")
    )
}

pub fn boundary_entry(value: &str) -> Result<(String, String), String> {
    let Some((text, enforcement)) = value.rsplit_once(" enforcement: ") else {
        return Err(ENFORCEMENT_HELP.to_owned());
    };
    let text = text.trim();
    let enforcement = enforcement.trim();
    if text.is_empty() || enforcement.is_empty() {
        return Err(ENFORCEMENT_HELP.to_owned());
    }
    Ok((text.to_owned(), enforcement.to_owned()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Blind {
    pub line: usize,
    pub sentence: String,
}

impl Blind {
    #[must_use]
    pub fn words(&self) -> usize {
        words(&self.sentence)
    }
}

#[must_use]
pub fn declare(text: &str) -> Option<Kpi> {
    let doc = Document::parse(text).ok()?;
    let front = doc.frontmatter()?;
    let field = front.get("kpi")?;
    let command = command_of(&field.value);
    if command.is_empty() {
        return None;
    }
    let boundaries = front
        .fields
        .iter()
        .filter(|field| field.key == "boundary")
        .map(|field| {
            let line = field.line_range.start + 1;
            match boundary_entry(&field.value) {
                Ok((text, enforcement)) => Boundary {
                    line,
                    text,
                    enforcement,
                },
                Err(_) => Boundary {
                    line,
                    text: field.value.trim().to_owned(),
                    enforcement: String::new(),
                },
            }
        })
        .collect();
    Some(Kpi {
        line: field.line_range.start + 1,
        command,
        blind: blind(text, front.close_line),
        boundaries,
    })
}

#[must_use]
pub fn recorded(log: &str) -> Option<String> {
    let mut value = None;
    for raw in log.lines() {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let mut fields = line.split(" · ");
        let Some(first) = fields.next() else {
            continue;
        };
        if !(first.starts_with("**Round:**") || first.starts_with("**Round-end:**")) {
            continue;
        }
        for field in fields {
            if let Some(found) = field.strip_prefix("kpi ") {
                value = Some(found.trim().to_owned());
            }
        }
    }
    value
}

#[must_use]
pub fn words(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let mut count = 1;
    let mut previous_blank = false;
    for c in text.chars() {
        let blank = matches!(c, ' ' | '\t');
        count += usize::from(blank && !previous_blank);
        previous_blank = blank;
    }
    count
}

fn command_of(value: &str) -> String {
    let value = value.trim();
    let command = value.rfind("--direction").map_or(value, |at| &value[..at]);
    command.trim_end().to_owned()
}

fn blind(text: &str, close: Option<usize>) -> Option<Blind> {
    let body = close? + 1;
    for (index, raw) in text.lines().enumerate().skip(body) {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        let rest = line.trim_start_matches([' ', '\t']);
        let rest = rest
            .strip_prefix('-')
            .map_or(rest, |after| after.trim_start_matches([' ', '\t']));
        let Some(sentence) = rest.strip_prefix("blind::") else {
            continue;
        };
        return Some(Blind {
            line: index + 1,
            sentence: sentence.trim().to_owned(),
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn loop_md(kpi: &str, body: &str) -> String {
        format!("---\nproject: atlas\nround: 0\nkpi: {kpi}\n---\n\n{body}")
    }

    #[test]
    fn reads_the_command_without_its_direction() {
        let text = loop_md("\"bash tools/kpi.sh --direction up\"", "");
        let kpi = declare(&text);
        assert_eq!(
            kpi.as_ref()
                .map(|kpi| (kpi.line, kpi.command.as_str(), kpi.blind.is_some())),
            Some((4, "bash tools/kpi.sh", false))
        );
    }

    #[test]
    fn finds_the_blind_spot_in_the_body_only() {
        let body = "# Loop\n\nProse.\n\n- blind:: it cannot see a bug the suite never covered\n";
        let blind = declare(&loop_md("bash k.sh --direction down", body)).and_then(|kpi| kpi.blind);
        assert_eq!(
            blind
                .as_ref()
                .map(|blind| (blind.line, blind.words(), blind.sentence.as_str())),
            Some((11, 9, "it cannot see a bug the suite never covered"))
        );

        let nested =
            "---\nblind:: seven words that are not the blind spot\nkpi: b --direction up\n---\n";
        assert!(declare(nested).and_then(|kpi| kpi.blind).is_none());
    }

    #[test]
    fn no_kpi_is_no_declaration() {
        assert_eq!(declare("---\nproject: atlas\n---\n"), None);
        assert_eq!(
            declare("# Loop\n\n- blind:: a sentence of six words here\n"),
            None
        );
        assert_eq!(declare("---\nproject: atlas\nkpi: \"\"\n---\n"), None);
    }

    #[test]
    fn the_log_carries_the_last_value_a_round_recorded() {
        let log = "**Round:** 1 · started 2026-12-09 08:00 · kpi 5\n\
                   **Round-baseline:** 1 · exit 0\n\
                   **Round:** 1 · failing 3 · sha abc1234\n\
                   **Round-end:** 1 · ended 2026-12-09 09:00 · kpi 7 · delta +2\n";
        assert_eq!(recorded(log).as_deref(), Some("7"));
        assert_eq!(
            recorded("**Round:** 2 · started 2026-12-09 10:00 · kpi 9\n").as_deref(),
            Some("9")
        );
        assert_eq!(recorded("**Round-baseline:** 1 · exit 0\n"), None);
    }

    #[test]
    fn words_splits_on_runs_of_blanks() {
        assert_eq!(words(""), 0);
        assert_eq!(words("one"), 1);
        assert_eq!(words("one  two\tthree"), 3);
    }

    #[test]
    fn boundaries_keep_their_text_line_and_enforcement() {
        let text = "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n\
                    boundary: only src/** changes enforcement: touch\n\
                    boundary: no new dependencies enforcement: wish\n---\n";
        let kpi = declare(text).unwrap_or_default();
        let found: Vec<(usize, &str, &str)> = kpi
            .boundaries
            .iter()
            .map(|b| (b.line, b.text.as_str(), b.enforcement.as_str()))
            .collect();
        assert_eq!(
            found,
            vec![
                (4, "only src/** changes", "touch"),
                (5, "no new dependencies", "wish"),
            ]
        );
    }

    #[test]
    fn an_entry_without_enforcement_is_kept_for_the_linter() {
        let text = "---\nproject: atlas\nkpi: \"bash k.sh --direction up\"\n\
                    boundary: no new dependencies\n---\n";
        let kpi = declare(text).unwrap_or_default();
        assert_eq!(kpi.boundaries.len(), 1);
        assert_eq!(kpi.boundaries[0].line, 4);
        assert!(kpi.boundaries[0].enforcement.is_empty());
    }

    #[test]
    fn the_known_enforcements_are_the_runner_checks_and_a_wish() {
        assert_eq!(
            CHECKS,
            ["touch", "denied", "receipt", "baseline", "verify", "lock"]
        );
        for check in CHECKS {
            assert!(is_enforcement(check), "{check}");
            assert!(is_known(check), "{check}");
        }
        assert!(is_known(WISH));
        assert!(!is_known("audit"));
        assert!(!is_enforcement(WISH));
    }
}
