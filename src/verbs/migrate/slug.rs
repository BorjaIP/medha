//! A task title in, a slug out; and the `#task` head a legacy line needs.

pub(super) fn slugify(title: &str) -> String {
    let rest = ["Verify:", "Review:"]
        .iter()
        .find_map(|prefix| title.strip_prefix(prefix))
        .unwrap_or(title)
        .trim_start_matches(' ');
    let mut slug = String::new();
    for c in rest.to_ascii_lowercase().chars() {
        if c.is_ascii_lowercase() || c.is_ascii_digit() {
            slug.push(c);
        } else if !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let mut slug = slug.trim_matches('-').to_owned();
    if slug.len() > 50 {
        let mut cut = slug[..50].to_owned();
        if slug.as_bytes()[50] != b'-'
            && let Some(at) = cut.rfind('-').filter(|at| at + 1 >= 20)
        {
            cut.truncate(at);
        }
        slug = cut.trim_end_matches('-').to_owned();
    }
    if slug.is_empty() {
        "task".to_owned()
    } else {
        slug
    }
}

pub(super) fn task_head(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("- [")?;
    let mut chars = rest.chars();
    matches!(chars.next()?, ' ' | 'x' | 'X').then_some(())?;
    chars.as_str().strip_prefix("] #task")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_are_cut_at_a_word_and_prefixes_dropped() {
        assert_eq!(
            slugify("Verify: Research: token cost"),
            "research-token-cost"
        );
        assert_eq!(slugify("***"), "task");
        assert_eq!(
            slugify("Review: simplify the template for agent and human readability today"),
            "simplify-the-template-for-agent-and-human"
        );
        assert_eq!(slugify(&"x".repeat(60)), "x".repeat(50));
    }

    #[test]
    fn task_heads_need_the_marker() {
        assert_eq!(task_head("- [x] #task a::b"), Some(" a::b"));
        assert_eq!(task_head("- [ ] task"), None);
    }
}
