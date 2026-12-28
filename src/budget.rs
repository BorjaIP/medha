mod model;
pub(crate) mod usd;

pub use model::{TIERS, Tier, model_of_line, parse_default, project_default};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Budget {
    pub tokens: Option<u64>,
    pub wall: Option<u64>,
    pub attempts: Option<u64>,
    pub calls: Option<u64>,
    pub cents: Option<u64>,
    pub raw_tokens: Option<String>,
    pub raw_wall: Option<String>,
}

const UNREADABLE: &str = "tokens 80k|1.5m|80000, wall 90s|25m|2h, attempts 3a, calls 120c, USD 5usd|12.5usd (0 to 10000, at most 2 decimal places)";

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

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TurnCaps {
    pub turns: Option<u64>,
    pub size: Option<u64>,
    pub raw_turns: Option<String>,
    pub raw_size: Option<String>,
}

fn whole(text: &str) -> Option<u64> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse::<u64>().ok().filter(|count| *count > 0)
}

fn one_turn(text: &str) -> Option<u64> {
    if text.contains(',') {
        return None;
    }
    parse_budget(text).ok().and_then(|budget| budget.tokens)
}

pub fn turn_caps_of_line(line: &str) -> Result<Option<TurnCaps>, String> {
    let mut caps = TurnCaps::default();
    for token in line.split([' ', '\t', '\r']) {
        if let Some(value) = token.strip_prefix("turns::") {
            if caps.turns.is_some() {
                return Err("turns:: is declared twice on one task".to_owned());
            }
            caps.turns = Some(whole(value).ok_or_else(|| {
                format!("turns:: cannot read \"{value}\" (a whole number of turns, 1 or more)")
            })?);
            caps.raw_turns = Some(value.to_owned());
        } else if let Some(value) = token.strip_prefix("maxturn::") {
            if caps.size.is_some() {
                return Err("maxturn:: is declared twice on one task".to_owned());
            }
            caps.size = Some(one_turn(value).ok_or_else(|| {
                format!("maxturn:: cannot read \"{value}\" (tokens one turn loads: 120k|1.5m)")
            })?);
            caps.raw_size = Some(value.to_owned());
        }
    }
    Ok((caps.turns.is_some() || caps.size.is_some()).then_some(caps))
}

pub fn parse_budget(value: &str) -> Result<Budget, String> {
    if value.is_empty() {
        return Err("budget:: is empty".to_owned());
    }
    let mut budget = Budget::default();
    for item in value.split(',') {
        if let Some(value) = item.strip_suffix("usd") {
            if budget.cents.is_some() {
                return Err("budget:: declares usd twice".to_owned());
            }
            budget.cents = Some(
                usd::cap(value)
                    .ok_or_else(|| format!("budget:: cannot read \"{item}\" ({UNREADABLE})"))?,
            );
            continue;
        }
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
    fn usd_accepts_only_bounded_decimal_amounts() {
        for value in ["0usd", "5usd", "12.5usd", "0.01usd", "10000.00usd"] {
            assert!(parse_budget(value).is_ok(), "{value}");
        }
        for value in [
            "-1usd",
            "+2usd",
            ".5usd",
            "1.usd",
            "1.000usd",
            "10000.01usd",
            "1e2usd",
            "usd",
            "0usd,1usd",
        ] {
            assert!(parse_budget(value).is_err(), "{value}");
        }
    }

    #[test]
    fn usd_round_trips_as_integer_cents() {
        for (value, cents) in [("0", 0), ("12.5", 1250), ("0.29", 29), ("10000", 1_000_000)] {
            let budget = parse_budget(&format!("3a,{value}usd,2c")).unwrap_or_default();
            assert_eq!(budget.cents, Some(cents));
            assert_eq!(usd::parse(&usd::amount(cents)), Some(cents));
        }
    }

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
                cents: None,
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

    #[test]
    fn reads_the_two_turn_caps() {
        assert_eq!(turn_caps_of_line("- [ ] #task slug::a"), Ok(None));
        let caps = turn_caps_of_line("- [ ] #task turns::12 maxturn::120k slug::a")
            .ok()
            .flatten()
            .unwrap_or_default();
        assert_eq!(
            caps,
            TurnCaps {
                turns: Some(12),
                size: Some(120_000),
                raw_turns: Some("12".to_owned()),
                raw_size: Some("120k".to_owned()),
            }
        );
        assert_eq!(
            turn_caps_of_line("- [ ] #task turns::12 turns::13"),
            Err("turns:: is declared twice on one task".to_owned())
        );
    }

    #[test]
    fn refuses_a_turn_cap_it_cannot_read() {
        let cases = [
            (
                "turns::0",
                "turns:: cannot read \"0\" (a whole number of turns, 1 or more)",
            ),
            (
                "turns::twelve",
                "turns:: cannot read \"twelve\" (a whole number of turns, 1 or more)",
            ),
            (
                "maxturn::1m,2h",
                "maxturn:: cannot read \"1m,2h\" (tokens one turn loads: 120k|1.5m)",
            ),
            (
                "maxturn::0a",
                "maxturn:: cannot read \"0a\" (tokens one turn loads: 120k|1.5m)",
            ),
        ];
        for (field, want) in cases {
            let err = turn_caps_of_line(&format!("- [ ] #task {field}"))
                .err()
                .unwrap_or_default();
            assert_eq!(err, want);
        }
    }
}
