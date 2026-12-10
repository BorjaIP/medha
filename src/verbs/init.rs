//! `medha init <dir>`: the folder layout of a project, `notes/`, `verify.md` and `loop.md`.
//!
//! Idempotent: nothing that exists is rewritten. `project.md` is `/medha-init`'s.

use std::path::Path;

use crate::cli::InitArgs;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, commit, io_failure};

const VERIFY: &str = "# medha/{name}/verify.md
# The acceptance command for this project. Uncomment and edit; the agent cannot pass one in.
# command: bash tests/run.sh
";

const LOOP: &str = r#"---
project: {name}
milestone: m1
round: 0
kpi: "bash scripts/medha-kpi.sh --direction up"
gates: [plan, review]
budget:
  tokens: 400k
  wall: 3h
  calls: 400
  attempts: 9
stages:
  plan:   {model: opus, tokens: 60k}
  apply:  {model: sonnet, tokens: 300k}
  verify: {model: none, tokens: 40k}
---

# Loop

Prose for humans only. The script never parses this body.
"#;

/// Write `body` (with `{name}` filled in) unless `path` exists; `None` when it did.
fn scaffold(path: &Path, template: &str, name: &str) -> Result<Option<()>, MedhaError> {
    if path.exists() {
        return Ok(None);
    }
    commit(path, template.replace("{name}", name).as_bytes(), None)?;
    Ok(Some(()))
}

/// # Errors
/// [`MedhaError::Failure`] when a folder or file cannot be created.
pub fn run(args: &InitArgs) -> Result<VerbOutput, MedhaError> {
    // Textual, like the script: `.` names itself and `/` is kept.
    let text = args.dir.to_string_lossy();
    let dir = match text.trim_end_matches('/') {
        "" => "/",
        trimmed => trimmed,
    };
    let name = dir.rsplit('/').next().unwrap_or(dir);
    let notes = Path::new(dir).join("notes");
    std::fs::create_dir_all(&notes).map_err(|err| io_failure(&notes, &err))?;

    let mut out = format!("notes: {dir}/notes\n");
    let verify = Path::new(dir).join("verify.md");
    if scaffold(&verify, VERIFY, name)?.is_some() {
        out.push_str(&format!(
            "verify: {dir}/verify.md (the command is commented out; a person writes it)\n"
        ));
    }
    let loop_md = Path::new(dir).join("loop.md");
    if scaffold(&loop_md, LOOP, name)?.is_some() {
        out.push_str(&format!(
            "loop: {dir}/loop.md (write the KPI command before the first round)\n"
        ));
    }
    Ok(VerbOutput::new(out, String::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffolds_once_and_never_rewrites() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = std::env::temp_dir().join(format!("medha-init-{}", std::process::id()));
        let dir = tmp.join("proj");
        let args = InitArgs { dir: dir.clone() };
        let first = run(&args)?.stdout;
        assert!(first.contains("verify:") && first.contains("loop:"));
        assert!(std::fs::read_to_string(dir.join("loop.md"))?.contains("project: proj\n"));
        std::fs::write(dir.join("verify.md"), "mine")?;
        let second = run(&args)?.stdout;
        assert_eq!(second, format!("notes: {}/notes\n", dir.display()));
        assert_eq!(std::fs::read_to_string(dir.join("verify.md"))?, "mine");
        std::fs::remove_dir_all(tmp)?;
        Ok(())
    }
}
