use std::path::Path;

use serde_json::Value;

use crate::budget::usd;

fn cents(value: &Value) -> Option<u64> {
    let number = value.as_f64()?;
    if number < 0.0 {
        return None;
    }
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
