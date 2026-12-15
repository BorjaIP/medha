use std::path::{Path, PathBuf};

use crate::verbs::done::normalize_words;

pub const NAME: &str = "anti-vision.md";
pub const SHAPE: usize = 3;
const CONCRETE: usize = 6;
const SHARED: usize = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sentence {
    pub line: usize,
    pub day: String,
    pub text: String,
}

#[must_use]
pub fn path_of(project_dir: &Path) -> PathBuf {
    project_dir.join("notes").join(NAME)
}

fn head(line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix("- ")?;
    let day = rest.get(..10)?;
    chrono::NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    let text = rest.get(10..)?.strip_prefix(" · ")?;
    (!text.trim().is_empty()).then(|| (day.to_owned(), text.trim().to_owned()))
}

#[must_use]
pub fn parse(text: &str) -> Vec<Sentence> {
    let mut rows: Vec<Sentence> = Vec::new();
    let mut open = false;
    for (index, line) in text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .enumerate()
    {
        if let Some((day, text)) = head(line) {
            rows.push(Sentence {
                line: index + 1,
                day,
                text,
            });
            open = true;
        } else if open && line.starts_with([' ', '\t']) && !line.trim().is_empty() {
            if let Some(last) = rows.last_mut() {
                last.text.push(' ');
                last.text.push_str(line.trim());
            }
        } else {
            open = false;
        }
    }
    rows
}

#[must_use]
pub fn read(project_dir: &Path) -> Option<Vec<Sentence>> {
    let text = std::fs::read_to_string(path_of(project_dir)).ok()?;
    Some(parse(&text))
}

#[must_use]
pub fn problems(sentences: &[Sentence]) -> Vec<(usize, String)> {
    if sentences.is_empty() {
        return vec![(
            0,
            format!(
                "{NAME} has no dated sentence; three, one per line: `- YYYY-MM-DD · <the bad Tuesday>`"
            ),
        )];
    }
    let mut problems = Vec::new();
    if sentences.len() != SHAPE {
        problems.push((
            0,
            format!(
                "{NAME} has {} sentence(s); three is the shape",
                sentences.len()
            ),
        ));
    }
    for sentence in sentences {
        let words = sentence.text.split_whitespace().count();
        if words < CONCRETE {
            problems.push((
                sentence.line,
                format!(
                    "{NAME}: \"{}\" is a slogan, not a bad Tuesday ({CONCRETE} words or more)",
                    sentence.text
                ),
            ));
        }
    }
    problems
}

fn long_words(text: &str) -> Vec<String> {
    normalize_words(text)
        .split(' ')
        .filter(|word| word.len() >= 5)
        .map(ToOwned::to_owned)
        .collect()
}

#[must_use]
pub fn quote<'a>(sentences: &'a [Sentence], reason: &str) -> Option<&'a Sentence> {
    let reason = long_words(reason);
    sentences
        .iter()
        .map(|sentence| {
            let own = long_words(&sentence.text);
            let hits = own.iter().filter(|word| reason.contains(word)).count();
            (hits, sentence)
        })
        .filter(|(hits, _)| *hits >= SHARED)
        .max_by_key(|(hits, _)| *hits)
        .map(|(_, sentence)| sentence)
}

#[must_use]
pub fn since<'a>(sentences: &'a [Sentence], cutoff: &str) -> Vec<&'a Sentence> {
    sentences
        .iter()
        .filter(|sentence| sentence.day.as_str() >= cutoff)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "# anti-vision\n\n\
        - 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n\
        - 2026-12-01 · a board of tasks nobody dares to delete\n\
        - 2026-12-01 · a release note for a feature nobody uses\n";

    #[test]
    fn reads_dated_bullets_and_folds_continuations() {
        let rows = parse(BODY);
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[0].line, 3);
        assert_eq!(rows[0].day, "2026-12-01");
        assert_eq!(
            rows[0].text,
            "a receipt that says failed and nobody re-reads the diff"
        );
        let folded = parse("- 2026-12-01 · one line\n  and the rest of it\n");
        assert_eq!(folded[0].text, "one line and the rest of it");
        assert!(parse("- not a date · nope\n").is_empty());
        assert!(parse("three sentences, no dates\n").is_empty());
    }

    #[test]
    fn the_shape_is_three_concrete_dated_sentences() {
        assert!(problems(&parse(BODY)).is_empty());
        assert!(
            problems(&parse("prose only\n"))[0]
                .1
                .contains("no dated sentence")
        );
        let two = parse("- 2026-12-01 · a\n- 2026-12-01 · b\n");
        assert!(problems(&two)[0].1.contains("has 2 sentence(s)"));
        let slogan = parse("- 2026-12-01 · sloppy\n- 2026-12-01 · b\n- 2026-12-01 · c\n");
        assert_eq!(problems(&slogan)[0].0, 1);
        assert!(problems(&slogan)[0].1.contains("is a slogan"));
    }

    #[test]
    fn a_refusal_quotes_the_sentence_it_shares_reasons_with() {
        let rows = parse(BODY);
        assert_eq!(
            quote(&rows, "refusing to review 'x': the receipt says 'failed'")
                .map(|sentence| sentence.text.as_str()),
            Some("a receipt that says failed and nobody re-reads the diff")
        );
        assert!(quote(&rows, "the pass at abc1234 no longer matches the head").is_none());
    }

    #[test]
    fn the_week_is_read_by_date() {
        let rows = parse(BODY);
        assert_eq!(since(&rows, "2026-12-01").len(), 3);
        assert!(since(&rows, "2026-12-02").is_empty());
    }
}
