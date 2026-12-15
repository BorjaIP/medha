const BINS: [&str; 25] = [
    "medha",
    "bash",
    "sh",
    "python",
    "python3",
    "node",
    "npm",
    "npx",
    "uv",
    "uvx",
    "gh",
    "git",
    "curl",
    "docker",
    "make",
    "pytest",
    "jq",
    "grep",
    "awk",
    "sed",
    "tar",
    "zip",
    "sha256sum",
    "ls",
    "cat",
];

pub(super) const WS: [char; 2] = [' ', '\t'];
pub(super) fn spans(text: &str, quote: char) -> Vec<&str> {
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find(quote) {
        let after = &rest[open + quote.len_utf8()..];
        match after.find(quote) {
            None => break,
            Some(0) => rest = after,
            Some(end) => {
                found.push(&after[..end]);
                rest = &after[end + quote.len_utf8()..];
            }
        }
    }
    found
}

pub(super) fn indented(line: &str) -> Option<&str> {
    line.starts_with(WS).then(|| line.trim_start_matches(WS))
}

pub(super) fn block_value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let rest = indented(line)?
        .strip_prefix("**")?
        .strip_prefix(name)?
        .strip_prefix(":**")?;
    Some(rest.trim_start_matches(' '))
}

pub(super) fn task_prefix(line: &str) -> Option<(bool, &str)> {
    let rest = line.strip_prefix("- [")?;
    let mark = rest
        .chars()
        .next()
        .filter(|c| matches!(c, ' ' | 'x' | 'X'))?;
    let rest = rest[1..].strip_prefix("] #task")?;
    Some((mark != ' ', rest))
}

pub(super) fn one_of(value: &str, list: &[&str]) -> bool {
    list.contains(&value)
}

pub(super) fn verifiable(line: &str) -> bool {
    let bytes = line.as_bytes();
    let numbered = line
        .match_indices('#')
        .any(|(at, _)| bytes.get(at + 1).is_some_and(u8::is_ascii_digit));
    let url = line.match_indices("https://").any(|(at, found)| {
        line[at + found.len()..]
            .chars()
            .next()
            .is_some_and(|c| !WS.contains(&c))
    });
    let log = line.match_indices(".verify/").any(|(at, _)| {
        at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_')
    });
    numbered
        || url
        || log
        || line
            .split(|c: char| !c.is_ascii_alphanumeric())
            .any(|token| {
                (7..=40).contains(&token.len())
                    && token
                        .bytes()
                        .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
}

pub(super) fn cites_session(line: &str) -> bool {
    line.contains("sessions/")
}

pub(super) fn names_command(item: &str) -> bool {
    spans(item, '`').into_iter().any(|inner| {
        let first = inner
            .trim_start_matches(' ')
            .split(' ')
            .next()
            .unwrap_or("");
        let program = first.rsplit('/').next().unwrap_or(first);
        one_of(program, &BINS)
            || inner.contains('/')
            || [".sh", ".py", ".js", ".ts", ".json", ".md", ".toml", ".yaml"]
                .iter()
                .any(|ext| inner.ends_with(ext))
    })
}

pub(super) fn acceptance_items(text: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut rest = text;
    for k in 1..=30 {
        let marker = format!("{k}. ");
        let Some((at, _)) = rest
            .match_indices(&marker)
            .find(|(at, _)| *at == 0 || rest.as_bytes()[at - 1] == b' ')
        else {
            break;
        };
        let tail = &rest[at + marker.len()..];
        let next = format!(" {}. ", k + 1);
        items.push(tail.find(&next).map_or(tail, |end| &tail[..end]));
        rest = tail;
    }
    items
}
