use std::time::Duration;

pub(super) type QuotaTerms = Vec<String>;

pub(super) fn duration(value: &str) -> Result<Duration, &'static str> {
    let error = "a positive duration such as 90s, 15m or 2h is required";
    let (number, unit) = value
        .split_at_checked(value.len().saturating_sub(1))
        .ok_or(error)?;
    let factor = match unit {
        "s" => 1,
        "m" => 60,
        "h" => 3600,
        _ => return Err(error),
    };
    if !number.bytes().all(|b| b.is_ascii_digit()) {
        return Err(error);
    }
    number
        .parse::<u64>()
        .ok()
        .and_then(|n| n.checked_mul(factor))
        .filter(|&n| n > 0)
        .map(Duration::from_secs)
        .ok_or(error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cli::Cli;
    use clap::Parser;

    #[test]
    fn waits_require_positive_whole_units() {
        for (text, seconds) in [("90s", 90), ("15m", 900), ("2h", 7200)] {
            assert_eq!(duration(text), Ok(Duration::from_secs(seconds)));
        }
        for text in ["", "0s", "-5s", "5", "1.5h", "2é", "18446744073709551615h"] {
            assert!(duration(text).is_err());
        }
    }

    #[test]
    fn quota_terms_are_for_ad_hoc_commands_only() {
        let run = ["medha", "run", "--project", "atlas", "--quota"];
        for value in ["", "a||b", "a\tb", "1|2|3|4|5|6|7|8|9", &"é".repeat(81)] {
            assert!(Cli::try_parse_from(run.into_iter().chain([value, "--", "stub"])).is_err());
        }
        assert!(Cli::try_parse_from(run.into_iter().chain(["429", "--harness", "codex"])).is_err());
        assert!(Cli::try_parse_from(run.into_iter().chain(["a | b", "--", "stub"])).is_ok());
    }
}
