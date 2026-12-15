use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Tier {
    Haiku,
    Sonnet,
    Opus,
    Top,
}

pub const TIERS: [&str; 4] = ["haiku", "sonnet", "opus", "top"];

const UNREADABLE: &str = "haiku|sonnet|opus|top";

impl Tier {
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        match text {
            "haiku" => Some(Tier::Haiku),
            "sonnet" => Some(Tier::Sonnet),
            "opus" => Some(Tier::Opus),
            "top" => Some(Tier::Top),
            _ => None,
        }
    }

    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Tier::Haiku => "haiku",
            Tier::Sonnet => "sonnet",
            Tier::Opus => "opus",
            Tier::Top => "top",
        }
    }
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

pub fn model_of_line(line: &str) -> Result<Option<Tier>, String> {
    let mut declared = line
        .split([' ', '\t', '\r'])
        .filter_map(|token| token.strip_prefix("model::"));
    let Some(value) = declared.next() else {
        return Ok(None);
    };
    if declared.next().is_some() {
        return Err("model:: is declared twice on one task".to_owned());
    }
    Tier::parse(value)
        .map(Some)
        .ok_or_else(|| format!("model:: cannot read \"{value}\" ({UNREADABLE})"))
}

pub fn parse_default(value: &str) -> Result<Tier, String> {
    Tier::parse(value).ok_or_else(|| format!("model: cannot read \"{value}\" ({UNREADABLE})"))
}

pub fn project_default(text: &str) -> Result<Option<Tier>, String> {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return Ok(None);
    }
    let mut found = None;
    for raw in lines {
        let line = raw.trim_end();
        if line == "---" {
            break;
        }
        let Some(rest) = line.strip_prefix("model:") else {
            continue;
        };
        if found.is_some() {
            return Err("model: is declared twice in loop.md".to_owned());
        }
        let value = rest.trim();
        let value = match value.split_once(" #") {
            Some((head, _)) => head.trim_end(),
            None => value,
        };
        found = Some(parse_default(value)?);
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_four_tiers_are_ordered_by_price() {
        let parsed: Vec<Tier> = TIERS.iter().filter_map(|name| Tier::parse(name)).collect();
        assert_eq!(parsed.len(), 4);
        assert_eq!(
            parsed,
            vec![Tier::Haiku, Tier::Sonnet, Tier::Opus, Tier::Top]
        );
        assert!(Tier::Top > Tier::Opus && Tier::Opus > Tier::Sonnet);
        assert_eq!(Tier::Sonnet.to_string(), "sonnet");
        assert_eq!(Tier::parse("Sonnet"), None);
        assert_eq!(Tier::parse("none"), None);
    }

    #[test]
    fn the_field_sits_beside_the_other_caps() {
        assert_eq!(model_of_line("- [ ] #task slug::a"), Ok(None));
        assert_eq!(
            model_of_line("- [ ] #task model::sonnet budget::3a turns::12"),
            Ok(Some(Tier::Sonnet))
        );
        assert_eq!(
            model_of_line("- [ ] #task model::sonnet model::opus"),
            Err("model:: is declared twice on one task".to_owned())
        );
        assert_eq!(
            model_of_line("- [ ] #task model::turbo"),
            Err("model:: cannot read \"turbo\" (haiku|sonnet|opus|top)".to_owned())
        );
    }

    #[test]
    fn the_project_default_lives_in_the_frontmatter() {
        let text = "---\nproject: atlas\nmodel: opus\n---\n\n# Loop\n";
        assert_eq!(project_default(text), Ok(Some(Tier::Opus)));
        assert_eq!(project_default("---\nproject: atlas\n---\n"), Ok(None));
        assert_eq!(
            project_default("# Loop\n\n- blind:: none at all\n"),
            Ok(None)
        );
        assert_eq!(
            project_default("---\nmodel: haiku\nmodel: top\n---\n"),
            Err("model: is declared twice in loop.md".to_owned())
        );
        assert_eq!(
            project_default("---\nmodel: turbo\n---\n"),
            Err("model: cannot read \"turbo\" (haiku|sonnet|opus|top)".to_owned())
        );
        assert_eq!(
            project_default("---\nmodel: sonnet   # the default\n---\n"),
            Ok(Some(Tier::Sonnet))
        );
        assert_eq!(
            project_default("---\nstages:\n  plan: {model: opus, tokens: 60k}\n---\n"),
            Ok(None)
        );
    }
}
