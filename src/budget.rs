//! The grammar of `budget::` (`scripts/medha-budget.sh`, `board.py:parse_budget`).
//!
//! A dimension is tokens (`80k`, `1.5m`, `80000`), wall (`90s`, `25m`, `2h`), attempts (`3a`)
//! or calls (`120c`). `m` is minutes and millions: the decimal point decides, so `25m` is
//! minutes and `1.5m` is tokens. Zero, a repeated dimension and anything else is an error: a
//! cap that cannot be read is never replaced by a default.

/// The caps a `budget::` declares; wall is in seconds.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Budget {
    pub tokens: Option<u64>,
    pub wall: Option<u64>,
    pub attempts: Option<u64>,
    pub calls: Option<u64>,
    pub raw_tokens: Option<String>,
    pub raw_wall: Option<String>,
}

const UNREADABLE: &str = "tokens 80k|1.5m|80000, wall 90s|25m|2h, attempts 3a, calls 120c";

#[derive(Clone, Copy)]
enum Dim {
    Tokens,
    Wall,
    Attempts,
    Calls,
}

fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

/// `[0-9]+` or `[0-9]+.[0-9]+`.
fn decimal(text: &str) -> bool {
    text.split_once('.').map_or_else(
        || digits(text),
        |(whole, frac)| digits(whole) && digits(frac),
    )
}

fn number(text: &str, scale: f64) -> Option<f64> {
    text.parse::<f64>().ok().map(|n| n * scale)
}

fn classify(item: &str) -> Option<(Dim, f64)> {
    let (body, unit) = item.split_at(item.len().checked_sub(1)?);
    match unit {
        "c" if digits(body) => number(body, 1.0).map(|n| (Dim::Calls, n)),
        "a" if digits(body) => number(body, 1.0).map(|n| (Dim::Attempts, n)),
        "s" | "m" | "h" if digits(body) => {
            let scale = match unit {
                "h" => 3600.0,
                "m" => 60.0,
                _ => 1.0,
            };
            number(body, scale).map(|n| (Dim::Wall, n))
        }
        "k" if decimal(body) => number(body, 1000.0).map(|n| (Dim::Tokens, n)),
        "m" if body.contains('.') && decimal(body) => {
            number(body, 1_000_000.0).map(|n| (Dim::Tokens, n))
        }
        _ if digits(item) => number(item, 1.0).map(|n| (Dim::Tokens, n)),
        _ => None,
    }
}

/// The `budget::` value of a task line: `None` when there is none.
///
/// # Errors
/// The reason the field cannot be read, as `medha-lint.sh` words it.
pub fn budget_of_line(line: &str) -> Result<Option<Budget>, String> {
    let mut declared = line
        .split([' ', '\t', '\r'])
        .filter_map(|token| token.strip_prefix("budget::"));
    let Some(value) = declared.next() else {
        return Ok(None);
    };
    if declared.next().is_some() {
        return Err("budget:: is declared twice on one task".to_owned());
    }
    parse_budget(value).map(Some)
}

/// Parse the comma-separated dimensions of one `budget::` value.
///
/// # Errors
/// The reason the value cannot be read.
pub fn parse_budget(value: &str) -> Result<Budget, String> {
    if value.is_empty() {
        return Err("budget:: is empty".to_owned());
    }
    let mut budget = Budget::default();
    for item in value.split(',') {
        let (dim, amount) = classify(item)
            .ok_or_else(|| format!("budget:: cannot read \"{item}\" ({UNREADABLE})"))?;
        let (slot, name) = match dim {
            Dim::Tokens => (&mut budget.tokens, "tokens"),
            Dim::Wall => (&mut budget.wall, "wall"),
            Dim::Attempts => (&mut budget.attempts, "attempts"),
            Dim::Calls => (&mut budget.calls, "calls"),
        };
        if slot.is_some() {
            return Err(format!("budget:: declares {name} twice"));
        }
        if item.len() > 15 || amount < 1.0 {
            return Err(format!("budget:: \"{item}\" is out of range"));
        }
        // Whole units only: `1.5m` tokens is 1500000, `0.5k` is 500.
        *slot = Some(amount as u64);
        match dim {
            Dim::Tokens => budget.raw_tokens = Some(item.to_owned()),
            Dim::Wall => budget.raw_wall = Some(item.to_owned()),
            Dim::Attempts | Dim::Calls => {}
        }
    }
    Ok(budget)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_dimension() {
        let budget = parse_budget("80k,25m,3a,120c").unwrap_or_default();
        assert_eq!(
            budget,
            Budget {
                tokens: Some(80_000),
                wall: Some(1500),
                attempts: Some(3),
                calls: Some(120),
                raw_tokens: Some("80k".to_owned()),
                raw_wall: Some("25m".to_owned()),
            }
        );
        assert_eq!(parse_budget("1.5m").map(|b| b.tokens), Ok(Some(1_500_000)));
        assert_eq!(parse_budget("2h").map(|b| b.wall), Ok(Some(7200)));
        assert_eq!(parse_budget("80000").map(|b| b.tokens), Ok(Some(80_000)));
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        let cases = [
            ("", "budget:: is empty"),
            ("80k,1.5m", "budget:: declares tokens twice"),
            ("0a", "budget:: \"0a\" is out of range"),
            (
                "1234567890123456",
                "budget:: \"1234567890123456\" is out of range",
            ),
            ("80k,", "budget:: cannot read \"\""),
            ("5x", "budget:: cannot read \"5x\""),
            ("1.5", "budget:: cannot read \"1.5\""),
        ];
        for (value, want) in cases {
            let err = parse_budget(value).err().unwrap_or_default();
            assert!(err.starts_with(want), "{value:?}: {err}");
        }
    }

    #[test]
    fn finds_the_field_on_a_task_line() {
        assert_eq!(budget_of_line("- [ ] #task slug::a"), Ok(None));
        assert!(matches!(
            budget_of_line("- [ ] #task budget::3a slug::a"),
            Ok(Some(_))
        ));
        assert_eq!(
            budget_of_line("- [ ] #task budget::3a budget::4a"),
            Err("budget:: is declared twice on one task".to_owned())
        );
    }
}
