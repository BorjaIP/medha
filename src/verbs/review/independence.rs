use std::ffi::OsString;

use crate::error::MedhaError;
use crate::harness;

pub(super) struct Pairing {
    pub model: String,
    pub of: String,
    pub same: bool,
}

pub(super) fn pairing(
    flag: Option<&str>,
    run: Option<&str>,
    env: &dyn Fn(&str) -> Option<OsString>,
) -> Result<Option<Pairing>, MedhaError> {
    let from_env = env("MEDHA_REVIEW_MODEL").map(|value| value.to_string_lossy().into_owned());
    let Some(asked) = flag
        .map(str::to_owned)
        .or(from_env)
        .filter(|text| !text.trim().is_empty())
    else {
        return Ok(None);
    };
    let model = harness::spec(&asked).ok_or_else(|| {
        MedhaError::Usage(format!(
            "--model takes <type> or <type>:<model> with <type> one of {}: {asked}",
            harness::NAMES.join(" ")
        ))
    })?;
    let of = run.and_then(harness::spec_in).unwrap_or("unknown");
    Ok(Some(Pairing {
        model: model.to_owned(),
        of: of.to_owned(),
        same: harness::same_model(model, of),
    }))
}

pub(super) fn refusal(slug: &str, pairing: &Pairing) -> MedhaError {
    MedhaError::NotIndependent(format!(
        "'{slug}' is in review but not independent: review_model::{} matches review_of::{}, the harness that ran it; \
         review on another model, or pass --allow-same-model",
        pairing.model, pairing.of
    ))
}
