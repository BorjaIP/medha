const DEFAULT_PER_TASK: u32 = 3;
const DEFAULT_PER_RUN: u32 = 10;
const DEFAULT_OWNER: &str = "me";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Limits {
    pub per_task: u32,
    pub per_run: u32,
    pub owner: String,
}

impl Default for Limits {
    fn default() -> Self {
        Limits {
            per_task: DEFAULT_PER_TASK,
            per_run: DEFAULT_PER_RUN,
            owner: DEFAULT_OWNER.to_owned(),
        }
    }
}

fn count(text: &str) -> Option<u32> {
    text.bytes()
        .all(|byte| byte.is_ascii_digit())
        .then(|| text.parse::<u32>().ok())
        .flatten()
        .filter(|number| text.len() <= 9 && *number >= 1)
}

pub fn parse_caps(value: &str) -> Result<(u32, u32), String> {
    let bad =
        || format!("discovered: expected <per-task>/<per-run>, two integers >= 1, got \"{value}\"");
    let (task, run) = value.split_once('/').ok_or_else(bad)?;
    Ok((count(task).ok_or_else(bad)?, count(run).ok_or_else(bad)?))
}

pub fn parse_owner(value: &str) -> Result<String, String> {
    match value {
        "me" | "agent" => Ok(value.to_owned()),
        _ => Err(format!(
            "discovered-owner: expected me or agent, got \"{value}\""
        )),
    }
}

impl Limits {
    #[must_use]
    pub fn with(caps: Option<(u32, u32)>, owner: Option<String>) -> Limits {
        let base = Limits::default();
        Limits {
            per_task: caps.map_or(base.per_task, |(task, _)| task),
            per_run: caps.map_or(base.per_run, |(_, run)| run),
            owner: owner.unwrap_or(base.owner),
        }
    }

    pub fn from_frontmatter(text: &str) -> Result<Limits, String> {
        let mut caps = None;
        let mut owner = None;
        for (index, raw) in text.lines().enumerate() {
            let line = raw.trim_end();
            if index == 0 {
                if line != "---" {
                    break;
                }
                continue;
            }
            if line == "---" {
                break;
            }
            let Some((key, rest)) = line.split_once(':') else {
                continue;
            };
            let value = rest.trim().trim_matches('"');
            match key {
                "discovered" if caps.is_some() => {
                    return Err("discovered is declared twice".to_owned());
                }
                "discovered" => caps = Some(parse_caps(value)?),
                "discovered-owner" if owner.is_some() => {
                    return Err("discovered-owner is declared twice".to_owned());
                }
                "discovered-owner" => owner = Some(parse_owner(value)?),
                _ => {}
            }
        }
        Ok(Limits::with(caps, owner))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_are_two_integers_of_one_or_more() {
        assert_eq!(parse_caps("3/10"), Ok((3, 10)));
        assert_eq!(parse_caps("1/2"), Ok((1, 2)));
        for bad in [
            "3", "0/5", "3/0", "a/5", "3/10/1", "-1/5", "+3/5", "3 /5", "",
        ] {
            assert!(parse_caps(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_owner_is_me_or_agent() {
        assert_eq!(parse_owner("agent"), Ok("agent".to_owned()));
        assert!(parse_owner("robot").is_err());
    }

    #[test]
    fn a_missing_key_keeps_the_defaults() {
        let text = "---\nproject: atlas\n---\ndiscovered: 1/1\n";
        assert_eq!(Limits::from_frontmatter(text), Ok(Limits::default()));
    }

    #[test]
    fn the_frontmatter_overrides_the_defaults() {
        let text = "---\ndiscovered: 1/2\ndiscovered-owner: agent\n---\n";
        let limits = Limits::from_frontmatter(text);
        assert_eq!(
            limits,
            Ok(Limits {
                per_task: 1,
                per_run: 2,
                owner: "agent".to_owned()
            })
        );
    }
}
