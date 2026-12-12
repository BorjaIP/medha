//! The ledger codec: lossless round trips, minimal byte splices and the
//! exit-code mapping of every refusal.

mod blocks;
mod logs;
mod parsing;
mod refusals;
mod roundtrip;

use std::error::Error;
use std::path::PathBuf;

use medha::ledger::NewTask;

type TestResult = Result<(), Box<dyn Error>>;

fn fixture(rel: &str) -> Result<Vec<u8>, Box<dyn Error>> {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), rel].iter().collect();
    Ok(std::fs::read(path)?)
}

fn crlf(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(raw.len() + raw.len() / 16);
    for &b in raw {
        if b == b'\n' {
            out.push(b'\r');
        }
        out.push(b);
    }
    out
}

const HEAD: &str = "---\nproject: p\nstatus: active\n---\n\n";
const TASK_A: &str =
    "- [ ] #task owner::agent status::backlog priority::low type::chore slug::a\n  **Title:** A\n";

fn new_task() -> NewTask {
    NewTask {
        owner: "agent".into(),
        status: "backlog".into(),
        priority: "low".into(),
        task_type: "chore".into(),
        slug: "b".into(),
        extra_fields: vec![],
        blocks: vec![],
    }
}
