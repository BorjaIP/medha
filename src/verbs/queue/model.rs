use std::ffi::OsString;
use std::path::PathBuf;

use crate::cli::Cli;
use crate::clock::Clock;
use crate::ledger::Document;
use crate::verbs::{VerbOutput, record_gate_refusal};

pub(super) const AGING_SECS: i64 = 172_800;

pub(super) const STALE_SECS: i64 = 604_800;

pub(super) const DIGEST_LIMIT: usize = 10;

pub(super) struct Ctx<'a> {
    pub(super) cli: &'a Cli,
    pub(super) vault: PathBuf,
    pub(super) env: &'a dyn Fn(&str) -> Option<OsString>,
    pub(super) clock: &'a dyn Clock,
    /// Seconds `--land` waits for a pull request's checks.
    pub(super) wait: u64,
}

pub(super) struct Project {
    pub(super) name: String,
    pub(super) file: PathBuf,
    pub(super) doc: Document,
    pub(super) repo: Option<PathBuf>,
}

#[derive(Default)]
pub(super) struct Row {
    pub(super) slug: String,
    pub(super) outcome: Option<&'static str>,
    pub(super) sha: String,
    pub(super) trace: String,
    pub(super) has_trace: bool,
    pub(super) prs: Vec<u64>,
    pub(super) when: String,
    pub(super) diff: String,
    pub(super) stamp: String,
    pub(super) title: String,
    pub(super) baseline: String,
}

#[derive(Default)]
pub(super) struct Class {
    pub(super) name: Option<&'static str>,
    pub(super) stale: bool,
    pub(super) proof: String,
    pub(super) tried: String,
    pub(super) cited: String,
    pub(super) refuted: bool,
}

#[derive(Default)]
pub(super) struct Say {
    pub(super) out: String,
    pub(super) err: String,
    pub(super) worst: u8,
    pub(super) gate: Option<(PathBuf, String)>,
}

impl Say {
    pub(super) fn refuse(&mut self, code: u8, slug: &str, message: &str) {
        self.err.push_str(&format!("medha: {message}\n"));
        if let (5 | 6, Some((dir, now))) = (code, &self.gate)
            && let Some(warning) = record_gate_refusal(dir, i32::from(code), slug, now)
        {
            self.err.push_str(&warning);
        }
        self.worst = self.worst.max(code);
    }

    pub(super) fn finish(self) -> VerbOutput {
        VerbOutput {
            stdout: self.out,
            stderr: self.err,
            exit_code: self.worst,
        }
    }
}

pub(super) fn silent(exit_code: u8) -> VerbOutput {
    VerbOutput {
        exit_code,
        ..VerbOutput::default()
    }
}
