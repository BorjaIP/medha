//! The `land.*` lines of `config.md`: what may land itself, and how.

use std::ffi::OsString;

use super::{clean_value, config_file};
use crate::error::MedhaError;

/// What runs after a task clears `land.threshold`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Transport {
    /// `gh pr merge --squash --delete-branch`, the default: the forge keeps the record.
    #[default]
    Pr,
    /// `git push origin HEAD:main`, for a repository that wants no pull request.
    Push,
    /// Nothing: the score is printed and the task stays in review.
    None,
}

impl Transport {
    /// The word `land.transport` takes.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pr => "pr",
            Self::Push => "push",
            Self::None => "none",
        }
    }
}

/// The `land.*` lines: what may land itself, and where a run may be judged.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LandPolicy {
    /// The minimum score `medha queue --land` accepts, 0 to 100.
    pub threshold: u8,
    /// Where a task that clears it goes.
    pub transport: Transport,
    /// Whether `medha verify` may judge a `checkout:` outside the repository root.
    pub allow_outside: bool,
}

impl Default for LandPolicy {
    fn default() -> Self {
        Self {
            threshold: 80,
            transport: Transport::Pr,
            allow_outside: false,
        }
    }
}

/// Parse the top-level `land.*` lines of a `config.md`.
///
/// # Errors
/// [`MedhaError::Usage`] (exit 2) for a threshold outside 0-100, a transport that is
/// not `pr`, `push` or `none`, or an `allow_outside` that is not `true` or `false`.
pub fn parse_land(text: &str) -> Result<LandPolicy, MedhaError> {
    let mut policy = LandPolicy::default();
    for raw in text.trim_start_matches('\u{feff}').lines() {
        let line = raw.split(" #").next().unwrap_or("").trim_end();
        let item = line.trim_start();
        if item.is_empty()
            || item.starts_with('#')
            || item.trim_end() == "---"
            || line.starts_with([' ', '\t'])
        {
            continue;
        }
        if let Some(value) = item.strip_prefix("land.threshold:") {
            let value = clean_value(value);
            policy.threshold = value
                .parse::<u8>()
                .ok()
                .filter(|threshold| *threshold <= 100)
                .ok_or_else(|| {
                    MedhaError::Usage(format!(
                        "land.threshold must be an integer 0-100, got '{value}'"
                    ))
                })?;
        }
        if let Some(value) = item.strip_prefix("land.allow_outside:") {
            let value = clean_value(value);
            policy.allow_outside = value.parse().map_err(|_| {
                MedhaError::Usage(format!(
                    "land.allow_outside must be true or false, got '{value}'"
                ))
            })?;
        }
        if let Some(value) = item.strip_prefix("land.transport:") {
            let value = clean_value(value);
            policy.transport = match value.as_str() {
                "pr" => Transport::Pr,
                "push" => Transport::Push,
                "none" => Transport::None,
                other => {
                    return Err(MedhaError::Usage(format!(
                        "land.transport must be pr, push or none, got '{other}'"
                    )));
                }
            };
        }
    }
    Ok(policy)
}

/// The landing policy of this environment: the defaults when there is no config file.
///
/// # Errors
/// [`MedhaError::Usage`] when the config cannot be read or a `land.*` line is invalid.
pub fn read_land(env: &dyn Fn(&str) -> Option<OsString>) -> Result<LandPolicy, MedhaError> {
    let path = config_file(env)?;
    if !path.is_file() {
        return Ok(LandPolicy::default());
    }
    let bytes = std::fs::read(&path)
        .map_err(|err| MedhaError::Usage(format!("cannot read {}: {err}", path.display())))?;
    parse_land(&String::from_utf8_lossy(&bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_land_policy_defaults_and_refuses_what_it_cannot_read() {
        assert_eq!(parse_land("vault: /v\n").ok(), Some(LandPolicy::default()));
        assert_eq!(LandPolicy::default().threshold, 80);
        assert_eq!(LandPolicy::default().transport, Transport::Pr);

        let set = parse_land("land.threshold: 60\nland.transport: push\n");
        assert_eq!(
            set.ok()
                .map(|policy| (policy.threshold, policy.transport.as_str())),
            Some((60, "push"))
        );
        assert_eq!(
            parse_land("land.transport: none\n")
                .ok()
                .map(|policy| policy.transport),
            Some(Transport::None)
        );

        assert!(!LandPolicy::default().allow_outside);
        assert_eq!(
            parse_land("land.allow_outside: true\n")
                .ok()
                .map(|policy| policy.allow_outside),
            Some(true)
        );
        assert!(parse_land("land.allow_outside: yes\n").is_err());

        assert!(parse_land("land.threshold: 101\n").is_err());
        assert!(parse_land("land.threshold: -1\n").is_err());
        assert!(parse_land("land.threshold: plenty\n").is_err());
        assert!(parse_land("land.transport: carrier-pigeon\n").is_err());
        assert_eq!(
            parse_land("  land.transport: push\n")
                .ok()
                .map(|policy| policy.transport),
            Some(Transport::Pr),
            "an indented key belongs to another section"
        );
    }
}
