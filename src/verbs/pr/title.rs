const TYPES: [&str; 6] = ["feat", "fix", "docs", "test", "refactor", "chore"];

pub(super) fn is_conventional(title: &str) -> bool {
    let Some(rest) = TYPES.iter().find_map(|kind| title.strip_prefix(kind)) else {
        return false;
    };
    let rest = match rest.strip_prefix('(') {
        Some(scoped) => match scoped.split_once(')') {
            Some((scope, after)) if !scope.is_empty() && !scope.contains('(') => after,
            _ => return false,
        },
        None => rest,
    };
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    rest.strip_prefix(": ")
        .is_some_and(|subject| !subject.starts_with(' ') && !subject.is_empty())
}
