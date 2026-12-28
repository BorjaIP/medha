use super::runline::normalize_words;
use crate::ledger::{BlockKind, TaskBlock};

const COMMIT_TYPES: [&str; 11] = [
    "feat", "fix", "docs", "test", "refactor", "chore", "perf", "build", "ci", "style", "revert",
];

pub(crate) fn lesson_refusal(lesson: &str, title: &str, slug: &str) -> Option<String> {
    let complaint = if normalize_words(lesson) == normalize_words(title) {
        format!("the lesson restates the title of {slug}")
    } else if is_commit_subject(lesson) {
        format!("the lesson for {slug} is only a commit subject")
    } else {
        return None;
    };
    Some(format!(
        "{complaint}: say what you would want to know next time"
    ))
}

pub(crate) fn landing_refusals<'a>(
    lesson: &str,
    tasks: impl Iterator<Item = &'a TaskBlock>,
) -> Vec<(&'a str, String)> {
    let mut tasks = tasks.peekable();
    if tasks.peek().is_some() && normalize_words(lesson).is_empty() {
        let missing =
            "closing a task needs a lesson: --lesson \"<what you would want to know next time>\"";
        return vec![("", missing.to_owned())];
    }
    tasks
        .filter_map(|task| {
            let slug = task.slug().unwrap_or_default();
            let title = task
                .block(&BlockKind::Title)
                .map_or("", |block| block.value.as_str());
            lesson_refusal(lesson, title, slug).map(|why| (slug, why))
        })
        .collect()
}

fn is_commit_subject(text: &str) -> bool {
    let Some((head, subject)) = text.trim().split_once(": ") else {
        return false;
    };
    let head = head.strip_suffix('!').unwrap_or(head);
    let kind = match head.split_once('(') {
        Some((kind, scope)) if scope.len() > 1 && scope.ends_with(')') => kind,
        Some(_) => return false,
        None => head,
    };
    COMMIT_TYPES.contains(&kind) && !subject.trim().is_empty()
}

#[cfg(test)]
mod tests {
    use super::is_commit_subject;

    #[test]
    fn tells_a_commit_subject_from_a_sentence() {
        for subject in [
            "feat(run): add a runner",
            "fix: typo",
            "refactor(cli)!: drop it",
        ] {
            assert!(is_commit_subject(subject), "{subject}");
        }
        for sentence in [
            "Note: check the lock directory first",
            "Fix the lock before: it matters",
            "fix:typo",
            "fix(): typo",
            "a fix: typo",
        ] {
            assert!(!is_commit_subject(sentence), "{sentence}");
        }
    }
}
