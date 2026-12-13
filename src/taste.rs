use std::path::{Path, PathBuf};

pub const NAME: &str = "taste.md";
pub const WANTS: usize = 5;
pub const NEVERS: usize = 5;
const SENTENCE: usize = 6;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub line: usize,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Taste {
    pub wants: Vec<Line>,
    pub nevers: Vec<Line>,
    pub bar: Option<Line>,
}

pub const TEMPLATE: &str = "\
# taste

The five things this project wants, the five it never does, and the one sentence a reviewer holds a diff against.

want: write the first thing this project wants, in a sentence
want: write the second thing this project wants, in a sentence
want: write the third thing this project wants, in a sentence
want: write the fourth thing this project wants, in a sentence
want: write the fifth thing this project wants, in a sentence
never: write the first thing this project never does, in a sentence
never: write the second thing this project never does, in a sentence
never: write the third thing this project never does, in a sentence
never: write the fourth thing this project never does, in a sentence
never: write the fifth thing this project never does, in a sentence
bar: TODO
";

#[must_use]
pub fn path_of(project_dir: &Path) -> PathBuf {
    project_dir.join("notes").join(NAME)
}

fn head<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let text = line.strip_prefix(key)?.trim();
    (!text.is_empty()).then_some(text)
}

#[must_use]
pub fn parse(text: &str) -> Taste {
    let mut taste = Taste::default();
    for (index, raw) in text
        .lines()
        .map(|line| line.trim_end_matches('\r'))
        .enumerate()
    {
        let line = raw.trim_start();
        if let Some(text) = head(line, "want:") {
            taste.wants.push(Line {
                line: index + 1,
                text: text.to_owned(),
            });
        } else if let Some(text) = head(line, "never:") {
            taste.nevers.push(Line {
                line: index + 1,
                text: text.to_owned(),
            });
        } else if let Some(text) = head(line, "bar:")
            && taste.bar.is_none()
        {
            taste.bar = Some(Line {
                line: index + 1,
                text: text.to_owned(),
            });
        }
    }
    taste
}

#[must_use]
pub fn read(project_dir: &Path) -> Option<Taste> {
    let text = std::fs::read_to_string(path_of(project_dir)).ok()?;
    Some(parse(&text))
}

#[must_use]
pub fn problems(taste: &Taste) -> Vec<(usize, String)> {
    let mut problems = Vec::new();
    if taste.wants.len() < WANTS {
        problems.push((
            0,
            format!(
                "{NAME} has {} want: line(s); five is the shape",
                taste.wants.len()
            ),
        ));
    }
    if taste.nevers.len() < NEVERS {
        problems.push((
            0,
            format!(
                "{NAME} has {} never: line(s); five is the shape",
                taste.nevers.len()
            ),
        ));
    }
    match &taste.bar {
        None => problems.push((
            0,
            format!("{NAME} has no bar: line; one sentence is the bar"),
        )),
        Some(bar) => {
            let words = bar.text.split_whitespace().count();
            if words < SENTENCE {
                problems.push((
                    bar.line,
                    format!(
                        "{NAME}: bar: \"{}\" is shorter than a sentence ({SENTENCE} words or more)",
                        bar.text
                    ),
                ));
            }
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &str = "\
want: a diff a person can read without the description
want: a receipt that names the commit it judged
want: a board whose next move is obvious
want: a test that fails before the fix
want: a note a newcomer can follow
never: a green board that hides a red build
never: a comment that restates the code
never: a branch nobody dares to delete
never: a release without a reader
never: a task that outlives its reason
bar: one sentence a reviewer holds a diff against
";

    #[test]
    fn reads_the_three_kinds_and_their_line_numbers() {
        let taste = parse(BODY);
        assert_eq!(
            (taste.wants.len(), taste.nevers.len(), taste.bar.is_some()),
            (5, 5, true)
        );
        assert_eq!(taste.wants[0].line, 1);
        assert_eq!(
            taste.wants[0].text,
            "a diff a person can read without the description"
        );
        assert_eq!(taste.nevers[0].line, 6);
        assert_eq!(
            taste.bar.as_ref().map(|bar| bar.text.as_str()),
            Some("one sentence a reviewer holds a diff against")
        );
        assert!(parse("prose only\n").bar.is_none());
        assert_eq!(
            parse("bar:  first\nbar: second\n")
                .bar
                .as_ref()
                .map(|bar| bar.text.as_str()),
            Some("first")
        );
    }

    #[test]
    fn five_of_each_under_one_sentence_is_the_shape() {
        assert!(problems(&parse(BODY)).is_empty());
        let thin = parse("want: one\nnever: one\n");
        let found = problems(&thin);
        assert_eq!(found.len(), 3);
        assert!(found[0].1.contains("has 1 want: line(s)"));
        assert!(found[1].1.contains("has 1 never: line(s)"));
        assert!(found[2].1.contains("has no bar: line"));
        let short = parse("bar: TODO\n");
        let found = problems(&short);
        assert_eq!(
            found[0].1,
            "taste.md has 0 want: line(s); five is the shape"
        );
        assert_eq!(
            found[1].1,
            "taste.md has 0 never: line(s); five is the shape"
        );
        assert_eq!(
            found[2],
            (
                1,
                "taste.md: bar: \"TODO\" is shorter than a sentence (6 words or more)".to_owned()
            )
        );
    }

    #[test]
    fn the_scaffold_has_the_shape_and_an_unwritten_bar() {
        let taste = parse(TEMPLATE);
        assert_eq!(
            (taste.wants.len(), taste.nevers.len(), taste.bar.is_some()),
            (5, 5, true)
        );
        assert_eq!(
            problems(&taste),
            vec![(
                15,
                "taste.md: bar: \"TODO\" is shorter than a sentence (6 words or more)".to_owned()
            )]
        );
    }
}
