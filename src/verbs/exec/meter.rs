use std::collections::{HashMap, HashSet};

use crate::budget::{Budget, TurnCaps};
use crate::verbs::log::clean_text;

fn usage_of(node: &serde_json::Value) -> Option<u64> {
    let block = node.get("usage")?;
    let mut sum = 0.0_f64;
    let mut found = false;
    for key in ["input_tokens", "output_tokens"] {
        if let Some(value) = block.get(key).and_then(serde_json::Value::as_f64) {
            sum += value;
            found = true;
        }
    }
    found.then_some(sum as u64)
}

fn load_of(usage: &serde_json::Value) -> Option<u64> {
    let mut sum = 0.0_f64;
    let mut found = false;
    for key in [
        "input_tokens",
        "cache_read_input_tokens",
        "cache_creation_input_tokens",
    ] {
        if let Some(value) = usage.get(key).and_then(serde_json::Value::as_f64) {
            sum += value;
            found = true;
        }
    }
    found.then_some(sum as u64)
}

fn tool_label(map: &serde_json::Map<String, serde_json::Value>) -> Option<String> {
    let name = map.get("name").and_then(serde_json::Value::as_str)?;
    let input = map.get("input");
    for key in [
        "file_path",
        "notebook_path",
        "path",
        "pattern",
        "command",
        "url",
    ] {
        if let Some(value) = input
            .and_then(|input| input.get(key))
            .and_then(serde_json::Value::as_str)
        {
            return Some(clean_text(&format!("{name} {value}")));
        }
    }
    Some(clean_text(name))
}

#[derive(Debug, Default)]
pub(super) struct Meter {
    pub(super) cents: Option<u64>,
    plain: u64,
    by_id: HashMap<String, u64>,
    total: u64,
    ids: HashSet<String>,
    anonymous: u64,
    pub(super) turns: u64,
    turn_seq: HashMap<String, u64>,
    current_seq: u64,
    pub(super) peak: Option<u64>,
    peak_seq: Option<u64>,
    turn_tools: HashMap<u64, String>,
    pub(super) saw_usage: bool,
    pub(super) saw_json: bool,
    pub(super) crossed: Option<&'static str>,
}

impl Meter {
    pub(super) fn tokens(&self) -> u64 {
        (self.plain + self.by_id.values().sum::<u64>()).max(self.total)
    }

    pub(super) fn calls(&self) -> u64 {
        self.ids.len() as u64 + self.anonymous
    }

    fn turn(&mut self, id: Option<&str>, load: Option<u64>) {
        let seq = match id {
            Some(id) => match self.turn_seq.get(id) {
                Some(seq) => *seq,
                None => {
                    self.turns += 1;
                    self.turn_seq.insert(id.to_owned(), self.turns);
                    self.turns
                }
            },
            None => {
                self.turns += 1;
                self.turns
            }
        };
        self.current_seq = seq;
        if let Some(load) = load
            && self.peak.is_none_or(|peak| load > peak)
        {
            self.peak = Some(load);
            self.peak_seq = Some(seq);
        }
    }

    pub(super) fn loader(&self) -> Option<String> {
        self.peak_seq
            .and_then(|seq| self.turn_tools.get(&seq).cloned())
    }

    pub(super) fn feed(&mut self, line: &str, caps: &Budget, turn_caps: &TurnCaps) {
        let Some(event) = serde_json::from_str::<serde_json::Value>(line)
            .ok()
            .or_else(|| super::cost::recover_nonfinite(line))
        else {
            return;
        };
        if !event.is_object() {
            return;
        }
        self.saw_json = true;
        self.cents = self.cents.max(super::cost::reported(&event));
        if let Some(own) = usage_of(&event) {
            self.saw_usage = true;
            if event.get("type").and_then(serde_json::Value::as_str) == Some("result") {
                self.total = self.total.max(own);
            } else {
                self.plain += own;
                if event.get("message").is_none() {
                    self.turn(None, event.get("usage").and_then(load_of));
                }
            }
        }
        if let Some(message) = event.get("message")
            && message.is_object()
        {
            let id = message.get("id").and_then(serde_json::Value::as_str);
            if let Some(value) = usage_of(message) {
                self.saw_usage = true;
                match id {
                    Some(id) => {
                        let slot = self.by_id.entry(id.to_owned()).or_insert(0);
                        *slot = (*slot).max(value);
                    }
                    None => self.plain += value,
                }
            }
            let assistant = event.get("type").and_then(serde_json::Value::as_str)
                == Some("assistant")
                || message.get("role").and_then(serde_json::Value::as_str) == Some("assistant")
                || message.get("usage").is_some();
            if assistant {
                self.turn(id, message.get("usage").and_then(load_of));
            }
        }
        if let Some(value) = event.get("result").and_then(usage_of) {
            self.saw_usage = true;
            self.plain += value;
        }
        let mut stack = vec![&event];
        while let Some(node) = stack.pop() {
            match node {
                serde_json::Value::Object(map) => {
                    if map.get("type").and_then(serde_json::Value::as_str) == Some("tool_use") {
                        match map.get("id").and_then(serde_json::Value::as_str) {
                            Some(id) => {
                                self.ids.insert(id.to_owned());
                            }
                            None => self.anonymous += 1,
                        }
                        if let Some(label) = tool_label(map) {
                            self.turn_tools.insert(self.current_seq, label);
                        }
                    }
                    stack.extend(map.values());
                }
                serde_json::Value::Array(items) => stack.extend(items.iter()),
                _ => {}
            }
        }
        if turn_caps.turns.is_some_and(|cap| self.turns > cap) {
            self.crossed = Some("turns");
        } else if turn_caps
            .size
            .zip(self.peak)
            .is_some_and(|(cap, peak)| peak > cap)
        {
            self.crossed = Some("turn-size");
        } else if caps.tokens.is_some_and(|cap| self.tokens() > cap) {
            self.crossed = Some("tokens");
        } else if caps.calls.is_some_and(|cap| self.calls() > cap) {
            self.crossed = Some("calls");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READ: &str = r#"{"type":"assistant","message":{"id":"m1","usage":{"input_tokens":2400},"content":[{"type":"tool_use","id":"t1","name":"Read","input":{"file_path":"/repo/src/lib.rs"}}]}}"#;
    const GREP: &str = r#"{"type":"assistant","message":{"id":"m2","usage":{"input_tokens":100},"content":[{"type":"tool_use","id":"t2","name":"Grep","input":{"pattern":"fn main"}}]}}"#;
    const HEAVY: &str =
        r#"{"type":"assistant","message":{"id":"m3","usage":{"input_tokens":2400}}}"#;
    const BARE_ONE: &str = r#"{"type":"assistant","message":{"id":"m4","content":[]}}"#;
    const BARE_TWO: &str = r#"{"type":"assistant","message":{"id":"m5","content":[]}}"#;

    fn metered(lines: &[&str]) -> Meter {
        let mut meter = Meter::default();
        let caps = Budget::default();
        let turn_caps = TurnCaps {
            size: Some(1000),
            ..TurnCaps::default()
        };
        for line in lines {
            meter.feed(line, &caps, &turn_caps);
        }
        meter
    }

    #[test]
    fn usd_reads_reported_cost_only() {
        for line in [
            r#"{"type":"result","total_cost_usd":1.23}"#,
            r#"{"usage":{"cost_usd":1.23}}"#,
            r#"{"message":{"usage":{"cost_usd":1.23}}}"#,
            r#"{"result":{"usage":{"total_cost_usd":1.23}}}"#,
        ] {
            assert_eq!(metered(&[line]).cents, Some(123));
        }
        assert_eq!(metered(&[r#"{"cost_usd":0}"#]).cents, Some(0));
        assert_eq!(metered(&[r#"{"cost_usd":-1}"#]).cents, Some(u64::MAX));
        assert_eq!(metered(&[r#"{"cost_usd":"1.50"}"#]).cents, None);
        assert_eq!(
            metered(&[r#"{"cost_usd":NaN,"usage":{"cost_usd":1e500}}"#]).cents,
            Some(u64::MAX)
        );
        assert_eq!(metered(&[r#"{"cost":3}"#]).cents, None);
        assert_eq!(metered(&[READ]).cents, None);
    }

    #[test]
    fn a_later_turn_never_becomes_the_loader() {
        let meter = metered(&[READ, GREP]);
        assert_eq!(meter.loader().as_deref(), Some("Read /repo/src/lib.rs"));
    }

    #[test]
    fn a_peak_turn_without_a_tool_names_nobody() {
        let meter = metered(&[GREP, HEAVY]);
        assert_eq!(meter.loader(), None);
    }

    #[test]
    fn an_assistant_message_without_usage_is_still_a_turn() {
        let meter = metered(&[BARE_ONE, BARE_TWO]);
        assert_eq!(meter.turns, 2);
    }

    #[test]
    fn the_loader_label_cannot_break_the_budget_line() {
        let mut map = serde_json::Map::new();
        map.insert("name".to_owned(), serde_json::json!("Bash"));
        map.insert(
            "input".to_owned(),
            serde_json::json!({"command": "echo one\necho two\u{7}"}),
        );
        let label = tool_label(&map).unwrap_or_default();
        assert!(!label.contains('\n'), "{label:?}");
        assert!(!label.contains('\u{7}'), "{label:?}");
        assert_eq!(label, "Bash echo one echo two");
    }
}
