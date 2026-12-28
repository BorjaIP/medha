use std::collections::BTreeSet;
use std::path::Path;

use crate::ledger::Document;
use crate::secrets;

const FIRST_MARK: u32 = 0xE000;
const LAST_MARK: u32 = 0xF8FF;

pub(crate) struct KnownNames(Vec<String>);

impl KnownNames {
    pub(crate) fn of_project(doc: &Document, dir: &Path) -> Self {
        let mut names: BTreeSet<String> = doc
            .tasks()
            .iter()
            .filter_map(|task| task.slug().map(str::to_owned))
            .collect();
        for entry in std::fs::read_dir(dir.join("notes"))
            .into_iter()
            .flatten()
            .flatten()
        {
            if !entry.path().is_file() {
                continue;
            }
            let Ok(file) = entry.file_name().into_string() else {
                continue;
            };
            if let Some(stem) = file.strip_suffix(".md") {
                names.insert(stem.to_owned());
            }
            names.insert(file);
        }
        Self(names.into_iter().collect())
    }

    pub(crate) fn redact_block(&self, block: &str) -> (String, bool) {
        if block.chars().any(is_mark) {
            return secrets::redact_block(block);
        }
        let mut masked = String::with_capacity(block.len());
        for piece in block.split_inclusive(is_delimiter) {
            let token = piece.trim_end_matches(is_delimiter);
            let name = token.trim_end_matches('.');
            match self.mark_of(name) {
                Some(mark) => {
                    masked.push(mark);
                    masked.push_str(&piece[name.len()..]);
                }
                None => masked.push_str(piece),
            }
        }
        let (redacted, changed) = secrets::redact_block(&masked);
        (self.restore(&redacted), changed)
    }

    fn mark_of(&self, token: &str) -> Option<char> {
        let at = self
            .0
            .binary_search_by(|name| name.as_str().cmp(token))
            .ok()?;
        let code = FIRST_MARK.checked_add(u32::try_from(at).ok()?)?;
        char::from_u32(code).filter(|mark| is_mark(*mark))
    }

    fn restore(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for ch in text.chars() {
            let name = is_mark(ch)
                .then(|| usize::try_from(u32::from(ch) - FIRST_MARK).ok())
                .flatten()
                .and_then(|at| self.0.get(at));
            match name {
                Some(name) => out.push_str(name),
                None => out.push(ch),
            }
        }
        out
    }
}

fn is_mark(ch: char) -> bool {
    (FIRST_MARK..=LAST_MARK).contains(&u32::from(ch))
}

fn is_delimiter(ch: char) -> bool {
    ch.is_whitespace() || "/:#[]()`\"',;|<>".contains(ch)
}
