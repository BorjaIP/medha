use std::path::{Path, PathBuf};

use crate::atomic::write_atomic;
use crate::error::MedhaError;
use crate::verbs::io_failure;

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
