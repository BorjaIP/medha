use std::collections::HashSet;

use crate::ledger::Document;
use crate::verbs::header_of;

pub(super) enum Touch {
    Absent,
    Unknown,
    Globs(String),
}

impl Touch {
    pub(super) fn read(doc: &Document, slug: &str) -> Self {
        let declared = |task| {
            header_of(doc, task)
                .split_whitespace()
                .any(|token| token.starts_with("touch::"))
        };
        if !doc.tasks().iter().any(declared) {
            return Self::Absent;
        }
        let Ok(Some(task)) = doc.find_task(slug) else {
            return Self::Unknown;
        };
        let mut fields = task.fields("touch");
        let Some(field) = fields.next() else {
            return Self::Unknown;
        };
        let malformed = |glob: &str| {
            glob.is_empty()
                || glob.split('/').any(|part| matches!(part, "" | "." | ".."))
                || glob.contains(['[', ']', '{', '}', '\\'])
        };
        if fields.next().is_some()
            || !task.stray_tokens.is_empty()
            || field.value.split(',').any(malformed)
        {
            return Self::Unknown;
        }
        Self::Globs(field.value.clone())
    }

    pub(super) fn conflicts(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Absent, Self::Absent) => false,
            (Self::Globs(a), Self::Globs(b)) => {
                a.split(',').any(|x| b.split(',').any(|y| overlap(x, y)))
            }
            _ => true,
        }
    }
}

fn star(pattern: &[u8]) -> usize {
    match pattern {
        [b'*', b'*', ..] => 2,
        [b'*', ..] => 1,
        _ => 0,
    }
}

fn overlap(left: &str, right: &str) -> bool {
    let mut pending = vec![(left, right)];
    let mut seen = HashSet::new();
    while let Some((a, b)) = pending.pop() {
        if !seen.insert((a.len(), b.len())) {
            continue;
        }
        if seen.len() > 65536 || (a.is_empty() && b.is_empty()) {
            return true;
        }
        let (x, y) = (star(a.as_bytes()), star(b.as_bytes()));
        if x > 0 {
            pending.push((&a[x..], b));
        }
        if y > 0 {
            pending.push((a, &b[y..]));
        }
        if let Some(rest) = a.strip_prefix("**/") {
            pending.push((rest, b));
        }
        if let Some(rest) = b.strip_prefix("**/") {
            pending.push((a, rest));
        }
        let (Some(l), Some(r)) = (a.chars().next(), b.chars().next()) else {
            continue;
        };
        let matches = match (l, r) {
            ('?' | '*', '/') => x == 2,
            ('/', '?' | '*') => y == 2,
            ('?' | '*', _) | (_, '?' | '*') => true,
            _ => l == r,
        };
        if matches {
            let next_a = if x == 0 { &a[l.len_utf8()..] } else { a };
            let next_b = if y == 0 { &b[r.len_utf8()..] } else { b };
            pending.push((next_a, next_b));
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{Touch, overlap};

    #[test]
    fn question_mark_consumes_one_unicode_scalar() {
        let one = Touch::Globs("d?.txt".into());
        let two = Touch::Globs("d??.txt".into());
        for scalar in ['e', 'é', '界', '🦀'] {
            let path = Touch::Globs(format!("d{scalar}.txt"));
            assert!(one.conflicts(&path), "d?.txt vs d{scalar}.txt");
            assert!(path.conflicts(&one));
            assert!(!two.conflicts(&path));
            assert!(!path.conflicts(&two));
        }
    }

    #[test]
    fn intersection_tracks_segments_empty_matches_and_suffixes() {
        for (left, right, expected) in [
            ("src/**", "src/a/*.rs", true),
            ("src/*", "src/a/*.rs", false),
            ("a*b", "ab", true),
            ("a?b", "ab", false),
            ("a?b", "a/b", false),
            ("*.rs", "*.md", false),
            ("src/*a?", "src/b*b", true),
            ("**", "x/y/z", true),
            ("**/x", "x", true),
            ("a/**/b", "a/b", true),
            ("src/**/main.rs", "src/main.rs", true),
        ] {
            assert_eq!(overlap(left, right), expected, "{left} vs {right}");
            assert_eq!(overlap(right, left), expected, "{right} vs {left}");
        }
    }
}
