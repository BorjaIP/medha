use super::report::{Finding, Kind};
use super::text::spans;

/// A skill is linted for the one thing a reader decides on: the description is the trigger.
pub(super) fn lint_skill(lines: &[&str]) -> Vec<Finding> {
    if lines.first().is_some_and(|first| *first != "---") {
        let message = "missing frontmatter (a skill must start with ---)".to_owned();
        return vec![(1, message, Kind::Warning)];
    }
    let (mut closed, mut has_name, mut description) = (false, false, None::<(usize, String)>);
    for (index, line) in lines.iter().enumerate().skip(1) {
        if *line == "---" {
            closed = true;
            break;
        }
        if line.starts_with("name:") {
            has_name = true;
        } else if let Some(rest) = line.strip_prefix("description:") {
            let rest = rest.trim_start_matches(' ');
            let rest = rest.strip_prefix(['>', '|']).unwrap_or(rest);
            description = Some((index + 1, rest.trim_start_matches(' ').to_owned()));
        } else if let Some((_, text)) = description.as_mut()
            && line.starts_with(' ')
        {
            text.push(' ');
            text.push_str(line);
        }
    }
    if !closed {
        return vec![(1, "frontmatter is not closed".to_owned(), Kind::Warning)];
    }
    let mut found = Vec::new();
    if !has_name {
        found.push((1, "frontmatter missing \"name\"".to_owned(), Kind::Warning));
    }
    let Some((line, text)) = description else {
        let message = "frontmatter missing \"description\"".to_owned();
        found.push((1, message, Kind::Warning));
        return found;
    };
    if !text.to_lowercase().contains("use when") && spans(&text, '"').is_empty() {
        found.push((
            line,
            "description has no trigger: say \"Use when the user says \\\"...\\\"\" so a reader knows when to load it"
                .to_owned(),
            Kind::Warning,
        ));
    }
    found
}
