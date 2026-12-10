use crate::ledger::Document;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Kpi {
    pub line: usize,
    pub command: String,
    pub blind: Option<Blind>,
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
    Some(Kpi {
        line: field.line_range.start + 1,
        command,
        blind: blind(text, front.close_line),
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
}
