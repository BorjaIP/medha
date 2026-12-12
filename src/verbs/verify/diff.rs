//! What the judged tree holds: the files it changed and the token that sizes them.

use std::path::Path;

use crate::verbs::git_output;

/// The empty tree of a SHA-1 repository: the first commit's change is the whole tree.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbf2158";

/// Whether `path` is matched by `glob`: `*` stays inside a path segment, `**` crosses them.
pub(crate) fn glob_matches(glob: &[u8], path: &[u8]) -> bool {
    match glob.split_first() {
        None => path.is_empty(),
        Some((b'*', rest)) => {
            let (deep, rest) = match rest.split_first() {
                Some((b'*', after)) => (true, after),
                _ => (false, rest),
            };
            (0..=path.len())
                .take_while(|&n| deep || n == 0 || path[n - 1] != b'/')
                .any(|n| glob_matches(rest, &path[n..]))
        }
        Some((b'?', rest)) => path
            .split_first()
            .is_some_and(|(c, tail)| *c != b'/' && glob_matches(rest, tail)),
        Some((c, rest)) => path
            .split_first()
            .is_some_and(|(p, tail)| p == c && glob_matches(rest, tail)),
    }
}

/// Files changed in the working tree, tracked or not, sorted and unique.
pub(super) fn changed_files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = [
        &["-c", "core.quotepath=off", "diff", "--name-only", "HEAD"][..],
        &[
            "-c",
            "core.quotepath=off",
            "ls-files",
            "--others",
            "--exclude-standard",
        ],
    ]
    .iter()
    .filter_map(|args| git_output(dir, args))
    .flat_map(|text| text.lines().map(str::to_owned).collect::<Vec<_>>())
    .filter(|line| !line.is_empty())
    .collect();
    files.sort();
    files.dedup();
    files
}

/// `diff:+A/-D,Nf` from `git diff --shortstat`, which words it ` 2 files changed, 3 insertions(+)`.
fn diff_token(shortstat: &str) -> String {
    let words: Vec<&str> = shortstat.split_whitespace().collect();
    let count = |prefix: &str| {
        words
            .windows(2)
            .find(|pair| pair[1].starts_with(prefix))
            .and_then(|pair| pair[0].parse::<u64>().ok())
            .unwrap_or(0)
    };
    format!(
        "diff:+{}/-{},{}f",
        count("insertion"),
        count("deletion"),
        count("file")
    )
}

/// What was judged: `sha:<short>` and the size of the change, or `sha:none`.
pub(super) fn judged(dir: &Path) -> (String, Option<String>) {
    let Some(short) = git_output(dir, &["rev-parse", "--short", "HEAD"]).filter(|s| !s.is_empty())
    else {
        return ("sha:none".to_owned(), None);
    };
    let shortstat = git_output(dir, &["diff", "--shortstat", "origin/main...HEAD"])
        .or_else(|| git_output(dir, &["diff", "--shortstat", "HEAD~1..HEAD"]))
        .or_else(|| git_output(dir, &["diff", "--shortstat", EMPTY_TREE, "HEAD"]))
        .unwrap_or_default();
    let dirty = git_output(dir, &["status", "--porcelain"]).is_some_and(|out| !out.is_empty());
    let diff = format!(
        "{}{}",
        diff_token(&shortstat),
        if dirty { "+dirty" } else { "" }
    );
    (format!("sha:{short}"), Some(diff))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn globs_stay_in_a_segment_unless_doubled() {
        let cases = [
            ("src/**", "src/app.py", true),
            ("src/**", "src/a/b.py", true),
            ("src/**", "README.md", false),
            ("src/*", "src/a/b.py", false),
            ("docs/*.md", "docs/a.md", true),
            ("docs/*.md", "docs/a/b.md", false),
            ("**/x.py", "a/b/x.py", true),
            ("a?c", "abc", true),
            ("a?c", "a/c", false),
            ("exact.txt", "exact.txt", true),
            ("exact.txt", "exact.txtx", false),
        ];
        for (glob, path, want) in cases {
            assert_eq!(
                glob_matches(glob.as_bytes(), path.as_bytes()),
                want,
                "{glob} {path}"
            );
        }
    }

    #[test]
    fn the_diffstat_becomes_a_token() {
        assert_eq!(
            diff_token(" 2 files changed, 3 insertions(+), 1 deletion(-)"),
            "diff:+3/-1,2f"
        );
        assert_eq!(
            diff_token(" 1 file changed, 1 deletion(-)"),
            "diff:+0/-1,1f"
        );
        assert_eq!(diff_token(""), "diff:+0/-0,0f");
    }
}
