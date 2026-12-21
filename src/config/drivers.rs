use std::ffi::OsString;
use std::path::Path;

use super::{clean_value, config_file};
use crate::error::MedhaError;

#[derive(Default)]
pub struct Driver {
    pub name: String,
    pub command: String,
    pub argv: Vec<String>,
    pub quota: Vec<String>,
    line: usize,
}

fn invalid(line: usize, why: &str) -> MedhaError {
    MedhaError::Usage(format!("config.md:{line}: {why}"))
}

pub fn expand_argument(
    mut arg: &str,
    slug: &str,
    tree: &Path,
    brief: &Path,
    model: &str,
) -> Option<String> {
    let mut result = String::new();
    while let Some(at) = arg.find(['{', '}']) {
        result.push_str(&arg[..at]);
        let (key, tail) = arg[at..].split_once('}')?;
        match key {
            "{brief" => result.push_str(&brief.to_string_lossy()),
            "{worktree" => result.push_str(&tree.to_string_lossy()),
            "{slug" => result.push_str(slug),
            "{model" => result.push_str(model),
            _ => return None,
        }
        arg = tail;
    }
    result.push_str(arg);
    Some(result)
}

fn arguments(command: &str, line: usize) -> Result<(String, Vec<String>), MedhaError> {
    let (command, argv) =
        super::words::split(command.trim_start()).ok_or_else(|| invalid(line, "unclosed quote"))?;
    if argv.first().is_none_or(String::is_empty) || command.contains('\0') {
        return Err(invalid(line, "invalid command"));
    }
    let lower = argv.join(" ").to_ascii_lowercase();
    if ["bearer", "--api-key", "token="]
        .iter()
        .any(|key| lower.contains(key))
        || crate::secrets::check_refusal(command).is_some()
    {
        return Err(invalid(line, "do not put secrets in command"));
    }
    for arg in &argv {
        if expand_argument(arg, "", Path::new(""), Path::new(""), "").is_none() {
            return Err(invalid(line, "unknown placeholder in command"));
        }
    }
    Ok((command.to_owned(), argv))
}

pub(crate) fn quota_terms(value: &str) -> Result<Vec<String>, &'static str> {
    if value.chars().any(char::is_control) {
        return Err("quota does not allow control characters");
    }
    let mut terms = Vec::new();
    for term in value.split('|').map(str::trim) {
        if terms.len() == 8 || term.is_empty() || term.chars().count() > 80 {
            return Err("quota needs 1 to 8 texts of 1 to 80 characters");
        }
        terms.push(term.to_owned());
    }
    Ok(terms)
}

fn parse_drivers(text: &str) -> Result<Vec<Driver>, MedhaError> {
    let mut drivers = Vec::<Driver>::new();
    let mut active = false;
    let mut seen = false;
    for (index, raw) in text.trim_start_matches('\u{feff}').lines().enumerate() {
        let line = index + 1;
        let row = if raw.trim_start().starts_with("command:") {
            raw
        } else {
            raw.split(" #")
                .next()
                .unwrap_or_default()
                .trim_end_matches(' ')
        };
        let item = row.trim_start();
        if item.is_empty() || item.starts_with('#') {
            continue;
        }
        let indent = row.len() - item.len();
        if indent == 0 {
            active = item.starts_with("drivers:");
            if active {
                if seen || item != "drivers:" {
                    return Err(invalid(line, "exactly one drivers: block is required"));
                }
                seen = true;
            }
            continue;
        }
        if !active {
            continue;
        }
        if indent == 2
            && let Some(name) = item.strip_suffix(':')
        {
            if !crate::harness::known(name) || drivers.iter().any(|d| d.name == name) {
                return Err(invalid(line, "unknown or duplicate harness"));
            }
            drivers.push(Driver {
                name: name.to_owned(),
                line,
                ..Driver::default()
            });
            continue;
        }
        let Some(driver) = drivers.last_mut().filter(|_| indent == 4) else {
            return Err(invalid(
                line,
                "expected a harness with two spaces and fields with four",
            ));
        };
        match item.split_once(':') {
            Some(("command", value)) if driver.command.is_empty() => {
                (driver.command, driver.argv) = arguments(value, line)?;
            }
            Some(("quota", value)) if driver.quota.is_empty() => {
                if value.chars().any(char::is_control) {
                    return Err(invalid(line, "quota does not allow control characters"));
                }
                driver.quota =
                    quota_terms(&clean_value(value)).map_err(|why| invalid(line, why))?;
            }
            _ => return Err(invalid(line, "unknown or duplicate field in drivers")),
        }
    }
    if let Some(driver) = drivers.iter().find(|d| d.command.is_empty()) {
        return Err(invalid(driver.line, "command is missing"));
    }
    Ok(drivers)
}

pub fn read_drivers(env: &dyn Fn(&str) -> Option<OsString>) -> Result<Vec<Driver>, MedhaError> {
    let path = config_file(env)?;
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let text = std::fs::read_to_string(&path)
        .map_err(|err| MedhaError::Usage(format!("{}: {err}", path.display())))?;
    parse_drivers(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drivers_keep_argv_boundaries_and_validate_quota() -> Result<(), MedhaError> {
        let drivers = parse_drivers(
            "\u{feff}---\ndrivers:\n  hermes:\n    quota: 'a|b'\n    command: stub 'a b' {slug} # note\n  codex:\n    command: c\nvault: /v",
        )?;
        assert_eq!(drivers.len(), 2);
        assert_eq!(drivers[0].argv, ["stub", "a b", "{slug}"]);
        assert_eq!(drivers[0].quota, ["a", "b"]);
        assert!(drivers[1].quota.is_empty());
        Ok(())
    }

    #[test]
    fn quota_accepts_eight_literal_terms_of_up_to_eighty_chars() {
        let terms = format!("Rate limit | [ |429|a|b|c|d|{}", "é".repeat(80));
        let config = format!("drivers:\n  hermes:\n    command: c\n    quota: {terms}");
        assert!(
            parse_drivers(&config).is_ok_and(|d| d[0].quota[..3] == ["Rate limit", "[", "429"])
        );
    }

    #[test]
    fn quota_rejects_empty_excess_long_or_control_terms() {
        for value in [
            "",
            "|a",
            "a|",
            "a|  |b",
            "1|2|3|4|5|6|7|8|9",
            &"é".repeat(81),
            "\ta",
            "a\t",
            "a\u{7f}b",
        ] {
            let config = format!("drivers:\n  hermes:\n    command: c\n    quota: {value}");
            assert!(parse_drivers(&config).is_err(), "{value:?}");
        }
    }

    #[test]
    fn split_command_words() -> Result<(), MedhaError> {
        for (command, expected) in [
            ("c\t  x", "x"),
            (r#"c 'a # b\"$'"#, r#"a # b\"$"#),
            (r#"c "a \"b\" \\ \$ \q""#, r#"a "b" \ $ \q"#),
            (r"c a\ b\q", r"a b\q"),
            (r#"c a'b'"c""#, "abc"),
            ("c ''", ""),
        ] {
            let config = format!("drivers:\n  hermes:\n    command: {command}");
            assert_eq!(parse_drivers(&config)?[0].argv, ["c", expected]);
        }
        Ok(())
    }

    #[test]
    fn unterminated_quotes_report_the_command_line() {
        for quote in ['\'', '"'] {
            let config = format!("drivers:\n  hermes:\n    command: c {quote}x");
            assert!(parse_drivers(&config).is_err_and(|e| e.to_string().contains("config.md:3:")));
        }
    }

    #[test]
    fn drivers_refuse_invalid_fields() {
        for fields in [
            "quota: missing-command",
            "command: c\n    quota: a\n    quota: b",
            "command: c\n    command: duplicate",
            "command: c\n  hermes:\n    command: duplicate",
            "command: ''",
            "command: 'unclosed",
            "command: c {other}",
            "command: c {slug",
            "command: c Bearer x",
            "command: c --api-key=x",
            "command: c ToKen=x",
        ] {
            assert!(
                parse_drivers(&format!("drivers:\n  hermes:\n    {fields}")).is_err(),
                "{fields}"
            );
        }
    }
}
