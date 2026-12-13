use serde::Serialize;

use crate::clock::{self, Clock};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct VerbOutput {
    pub stdout: String,
    pub stderr: String,
    pub exit_code: u8,
}

impl VerbOutput {
    #[must_use]
    pub fn new(stdout: String, stderr: String) -> Self {
        Self {
            stdout,
            stderr,
            exit_code: 0,
        }
    }
}

#[must_use]
pub fn json_pretty<T: Serialize>(value: &T) -> String {
    let rendered = serde_json::to_value(value)
        .and_then(|value| serde_json::to_string_pretty(&value))
        .unwrap_or_else(|err| format!("serialisation failed: {err}"));
    format!("{rendered}\n")
}

#[must_use]
pub fn stamp(clock: &dyn Clock) -> String {
    clock.now().format(clock::FORMAT).to_string()
}

#[must_use]
pub fn one_line(text: &str, tabs_too: bool) -> String {
    text.chars()
        .map(|c| {
            if c == '\n' || c == '\r' || (tabs_too && c == '\t') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

#[must_use]
pub fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[must_use]
pub fn task_table(rows: &[(&str, &str, &str)]) -> String {
    if rows.is_empty() {
        return "nothing\n".to_owned();
    }
    let width = rows
        .iter()
        .map(|(_, slug, _)| slug.chars().count())
        .max()
        .unwrap_or(0);
    rows.iter()
        .map(|(status, slug, title)| format!("{status:<11} {slug:<width$}  {title}\n"))
        .collect()
}
