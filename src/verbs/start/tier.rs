use std::path::Path;

use crate::budget::{TIERS, Tier, model_of_line, project_default};
use crate::error::MedhaError;
use crate::ledger::{BlockKind, Document};
use crate::text_safety::safe_text;
use crate::verbs::header_of;

const NEEDS_A_TIER: &str =
    "--escalate needs a tier to escalate from: write model:: on the task or model: in loop.md";

const NEEDS_THE_RUN_TIER: &str =
    "--escalate needs the tier the run is on: pass --tier, or a --harness MODEL that names one";

pub(super) struct Placement {
    pub(super) segment: String,
    pub(super) requested: Option<Tier>,
    pub(super) actual: Option<Tier>,
}

pub(super) fn place(
    doc: &Document,
    slug: &str,
    project_dir: &Path,
    stated: Option<&str>,
    escalate: Option<String>,
    harness: &str,
) -> Result<Placement, MedhaError> {
    let declared = {
        let task = doc.require_task(slug)?;
        model_of_line(header_of(doc, task))
            .map_err(|err| MedhaError::Contract(format!("task '{slug}': {err}")))?
    };
    let requested = match declared {
        Some(tier) => Some(tier),
        None => default_of(project_dir)?,
    };
    let named_by_harness = harness
        .split_once(':')
        .and_then(|(_, model)| Tier::parse(model.trim()));
    let actual = match stated.map(str::trim).filter(|tier| !tier.is_empty()) {
        Some(value) => {
            let tier = Tier::parse(value).ok_or_else(|| {
                MedhaError::Usage(format!("--tier takes {}: {value}", TIERS.join("|")))
            })?;
            if let Some(named) = named_by_harness
                && named != tier
            {
                return Err(MedhaError::Refusal(format!(
                    "refusing {slug}: --tier says {tier} and --harness names {named}; the tier is \
                     measured from the run, not declared over it"
                )));
            }
            Some(tier)
        }
        None => named_by_harness,
    };
    match requested {
        Some(requested) => compare(doc, slug, requested, actual, escalate),
        None if escalate.is_some() => Err(MedhaError::Usage(NEEDS_A_TIER.to_owned())),
        None => Ok(Placement {
            segment: String::new(),
            requested: None,
            actual,
        }),
    }
}

fn compare(
    doc: &Document,
    slug: &str,
    requested: Tier,
    actual: Option<Tier>,
    escalate: Option<String>,
) -> Result<Placement, MedhaError> {
    let Some(actual) = actual else {
        if escalate.is_some() {
            return Err(MedhaError::Usage(NEEDS_THE_RUN_TIER.to_owned()));
        }
        return Ok(Placement {
            segment: format!(" \u{b7} tier:{requested}>unknown"),
            requested: Some(requested),
            actual: None,
        });
    };
    if actual <= requested {
        if escalate.is_some() {
            return Err(MedhaError::Usage(format!(
                "--escalate is for a run above the task's tier: model::{requested}, this run is {actual}"
            )));
        }
        return Ok(Placement {
            segment: format!(" \u{b7} tier:{requested}>{actual}"),
            requested: Some(requested),
            actual: Some(actual),
        });
    }
    let Some(reason) = escalate else {
        return Err(MedhaError::Refusal(format!(
            "refusing {slug}: the task allows model::{requested} and this run is {actual} \
             (pass --escalate \"<reason>\" to overrule it)"
        )));
    };
    let rejected = doc
        .require_task(slug)?
        .blocks_of(&BlockKind::Rejected)
        .count();
    if rejected < 2 {
        return Err(MedhaError::Refusal(format!(
            "refusing to escalate {slug}: {rejected} rejected attempt(s) recorded, and \
             model::{requested} is left for {actual} only after two failed fixes"
        )));
    }
    Ok(Placement {
        segment: format!(
            " \u{b7} tier:{requested}>{actual} \u{b7} escalate {}",
            safe_text(&reason)
        ),
        requested: Some(requested),
        actual: Some(actual),
    })
}

fn default_of(project_dir: &Path) -> Result<Option<Tier>, MedhaError> {
    let path = project_dir.join("loop.md");
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(err) => {
            return Err(MedhaError::Refusal(format!(
                "refusing: cannot read {}: {err}",
                path.display()
            )));
        }
    };
    project_default(&text).map_err(|err| MedhaError::Usage(format!("{}: {err}", path.display())))
}
