//! The nine skills, compiled into the binary: `medha init --skills <DIR>` writes them where a
//! harness reads skills, so an install needs neither a checkout nor a shell script.

use std::path::{Path, PathBuf};

use crate::atomic::write_atomic;
use crate::error::MedhaError;
use crate::verbs::io_failure;

/// Each skill's folder name and its `SKILL.md`, in the order the folder lists them.
pub const SKILLS: [(&str, &str); 9] = [
    ("medha-add", include_str!("../skills/medha-add/SKILL.md")),
    (
        "medha-archive",
        include_str!("../skills/medha-archive/SKILL.md"),
    ),
    (
        "medha-daily",
        include_str!("../skills/medha-daily/SKILL.md"),
    ),
    ("medha-done", include_str!("../skills/medha-done/SKILL.md")),
    ("medha-init", include_str!("../skills/medha-init/SKILL.md")),
    ("medha-note", include_str!("../skills/medha-note/SKILL.md")),
    ("medha-run", include_str!("../skills/medha-run/SKILL.md")),
    (
        "medha-status",
        include_str!("../skills/medha-status/SKILL.md"),
    ),
    (
        "medha-track",
        include_str!("../skills/medha-track/SKILL.md"),
    ),
];

/// Write `<dir>/<skill>/SKILL.md` for every skill and return the paths in order.
///
/// # Errors
/// [`MedhaError::Failure`] when a folder or file cannot be created, or the writer refuses.
pub fn install(dir: &Path) -> Result<Vec<PathBuf>, MedhaError> {
    let mut written = Vec::with_capacity(SKILLS.len());
    for (name, body) in SKILLS {
        let folder = dir.join(name);
        std::fs::create_dir_all(&folder).map_err(|err| io_failure(&folder, &err))?;
        let file = folder.join("SKILL.md");
        write_atomic(&file, body.as_bytes()).map_err(MedhaError::from)?;
        written.push(file);
    }
    Ok(written)
}
