use std::path::Path;

use serde_json::Value;

use crate::budget::usd;

fn rounded_cents(number: f64) -> Option<u64> {
    let text = number.to_string();
    let Some((whole, fraction)) = text.split_once('.') else {
        return usd::parse(&text);
    };
    if fraction.len() <= 2 {
        return usd::parse(&text);
    }
    let rounded = u64::from(fraction.as_bytes()[2] >= b'5');
    usd::parse(&format!("{whole}.{}", &fraction[..2]))?.checked_add(rounded)
}

fn cents(value: &Value) -> Option<u64> {
    let number = value.as_f64().or_else(|| value.as_str()?.parse().ok())?;
    if !number.is_finite() || number < 0.0 {
        return Some(u64::MAX);
    }
    match rounded_cents(number) {
        Some(amount) => value.is_number().then_some(amount),
        None => Some(u64::MAX),
    }
}

pub(super) fn recover_nonfinite(line: &str) -> Option<Value> {
    let mut repaired = String::new();
    let mut start = 0;
    for (index, key) in line.match_indices("cost_usd\"") {
        let rest = &line[index + key.len()..];
        let Some(value) = rest.trim_start().strip_prefix(':') else {
            continue;
        };
        let raw = &value[..value.find([',', '}'])?];
        if raw.trim().parse::<f64>().is_ok_and(|n| !n.is_finite()) {
            let offset = line.len() - value.len();
            repaired.push_str(&line[start..offset]);
            repaired.push_str("-1");
            start = offset + raw.len();
        }
    }
    if start == 0 {
        return None;
    }
    repaired.push_str(&line[start..]);
    serde_json::from_str(&repaired).ok()
}

pub(super) fn reported(event: &Value) -> Option<u64> {
    [Some(event), event.get("result"), event.get("message")]
        .into_iter()
        .flatten()
        .flat_map(|node| [Some(node), node.get("usage")])
        .flatten()
        .flat_map(|node| [node.get("total_cost_usd"), node.get("cost_usd")])
        .flatten()
        .filter_map(cents)
        .max()
}

pub(super) fn field(dir: &Path, used: Option<u64>, cap: Option<u64>) -> String {
    match used {
        Some(n) => format!(", ${}", usd::amount(n)),
        None if cap.is_some() || crate::verbs::r#loop::usd::capped(dir) => {
            ", unknown usd".to_owned()
        }
        None => String::new(),
    }
}
