use std::fmt::Display;

use crate::error::MedhaError;
use crate::verbs::VerbOutput;

pub(super) enum Fail {
    Task(String),
    Interrupted(Option<String>),
}

pub(super) enum Early {
    NoSlot,
    Skip(String),
    Interrupted,
}

impl From<Fail> for Early {
    fn from(fail: Fail) -> Self {
        match fail {
            Fail::Task(reason) => Early::Skip(reason),
            Fail::Interrupted(_) => Early::Interrupted,
        }
    }
}

pub(super) fn fail<E: Display>(what: &str) -> impl FnOnce(E) -> Fail + '_ {
    move |err| Fail::Task(format!("{what}: {err}"))
}

pub(super) fn broke(what: &str) -> impl FnOnce(MedhaError) -> Fail + '_ {
    move |err| match err {
        MedhaError::Interrupted(_) => Fail::Interrupted(None),
        other => Fail::Task(format!("{what}: {other}")),
    }
}

pub(super) fn tag(failure: Fail, extra: &str) -> Fail {
    match failure {
        Fail::Task(reason) => Fail::Task(format!("{reason} · {extra}")),
        Fail::Interrupted(_) => Fail::Interrupted(Some(extra.to_owned())),
    }
}

pub(super) fn said(out: &VerbOutput) -> String {
    let text = if out.stderr.trim().is_empty() {
        &out.stdout
    } else {
        &out.stderr
    };
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map_or_else(|| format!("exit {}", out.exit_code), str::to_owned)
}

pub(super) fn judged(
    result: Result<VerbOutput, MedhaError>,
    what: &str,
) -> Result<VerbOutput, Fail> {
    let out = result.map_err(broke(what))?;
    if out.exit_code == 0 {
        Ok(out)
    } else {
        Err(Fail::Task(format!("{what}: {}", said(&out))))
    }
}
