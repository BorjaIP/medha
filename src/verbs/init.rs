//! `medha init <dir>`: the project folder, its board, `notes/`, `verify.md` and `loop.md`.
//!
//! Idempotent: nothing that exists is rewritten.

use std::path::Path;

use crate::cli::InitArgs;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, commit, io_failure, is_kebab_slug};

const PROJECT: &str = "---\ntitle: {title}\nproject: {name}\nstatus: active\ntags:\n  - project\n---\n# {title}\n\n> TODO: add a one-line description of this project.\n\n---\n\n## Notes\n\n## Tasks\n";

const VERIFY: &str = "# medha/{name}/verify.md
# The acceptance command for this project. Uncomment and edit; the agent cannot pass one in.
# written-by: me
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

Prose for humans only. Everything the loop runs is in the frontmatter above.

- blind:: write what this number cannot see, in six words or more
"#;

/// `my-app` -> `My App`, the title the other projects carry.
fn title_of(slug: &str) -> String {
    slug.split('-')
        .map(|word| {
            let mut chars = word.chars();
            chars.next().map_or_else(String::new, |first| {
                first.to_uppercase().chain(chars).collect()
            })
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn fill(template: &str, name: &str, title: &str) -> String {
    template.replace("{title}", title).replace("{name}", name)
}

/// The kebab-case slug of `dir`: its name, or the resolved folder's for `.`.
fn slug_of(dir: &str) -> Result<String, MedhaError> {
    let name = dir.rsplit('/').next().unwrap_or(dir);
    if is_kebab_slug(name) {
        return Ok(name.to_owned());
    }
    let real = std::path::absolute(dir).map_err(|err| io_failure(Path::new(dir), &err))?;
    let name = real
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    if is_kebab_slug(&name) {
        return Ok(name);
    }
    Err(MedhaError::Usage(format!(
        "project must be kebab-case: {name}; pass --project <slug>"
    )))
}

/// Write `body` unless `path` exists; `false` when it did.
fn scaffold(path: &Path, body: &str) -> Result<bool, MedhaError> {
    if path.exists() {
        return Ok(false);
    }
    commit(path, body.as_bytes(), None)?;
    Ok(true)
}

/// Write the nine skills into an existing directory, printing each path written.
fn install_skills(dir: &Path) -> Result<VerbOutput, MedhaError> {
    if !dir.exists() {
        return Err(MedhaError::Usage(format!(
            "skills directory does not exist: {}",
            dir.display()
        )));
    }
    if !dir.is_dir() {
        return Err(MedhaError::Usage(format!(
            "skills directory is not a directory: {}",
            dir.display()
        )));
    }
    let mut out = String::new();
    for path in crate::skills::install(dir)? {
        out.push_str(&format!("{}\n", path.display()));
    }
    Ok(VerbOutput::new(out, String::new()))
}

/// # Errors
/// [`MedhaError::Usage`] for a slug that is not kebab-case or a skills directory that does not
/// exist, [`MedhaError::Failure`] when a folder or file cannot be created.
pub fn run(args: &InitArgs) -> Result<VerbOutput, MedhaError> {
    if let Some(dir) = &args.skills {
        return install_skills(dir);
    }
    let Some(dir) = args.dir.as_deref() else {
        return Err(MedhaError::Usage(
            "init needs a project directory or --skills <DIR>".to_owned(),
        ));
    };
    // Textual, like the script: `.` names itself and `/` is kept.
    let text = dir.to_string_lossy();
    let dir = match text.trim_end_matches('/') {
        "" => "/",
        trimmed => trimmed,
    };
    let folder = dir.rsplit('/').next().unwrap_or(dir).to_owned();
    let slug = match args.project.as_deref() {
        Some(project) if !is_kebab_slug(project) => {
            return Err(MedhaError::Usage(format!(
                "project must be kebab-case: {project}"
            )));
        }
        Some(project) => project.to_owned(),
        None => slug_of(dir)?,
    };
    let root = Path::new(dir);
    if root.join("medha").is_dir() {
        return Ok(VerbOutput::new(
            format!("{dir}: already holds a medha/ tree; nothing written\n"),
            String::new(),
        ));
    }
    let notes = root.join("notes");
    std::fs::create_dir_all(&notes).map_err(|err| io_failure(&notes, &err))?;
    let title = title_of(&slug);

    let mut out = format!("notes: {dir}/notes\n");
    let board = root.join("project.md");
    if scaffold(&board, &fill(PROJECT, &slug, &title))? {
        out.push_str(&format!(
            "project: {dir}/project.md (the description is a placeholder; a person writes it)\n"
        ));
    }
    let verify = root.join("verify.md");
    if scaffold(&verify, &fill(VERIFY, &folder, &title))? {
        out.push_str(&format!(
            "verify: {dir}/verify.md (the command is commented out; a person writes it)\n"
        ));
    }
    let loop_md = root.join("loop.md");
    if scaffold(&loop_md, &fill(LOOP, &slug, &title))? {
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
        let args = InitArgs {
            dir: Some(dir.clone()),
            project: None,
            skills: None,
        };
        let first = run(&args)?.stdout;
        assert!(first.contains("project:") && first.contains("verify:") && first.contains("loop:"));
        assert!(std::fs::read_to_string(dir.join("project.md"))?.contains("project: proj\n"));
        assert!(std::fs::read_to_string(dir.join("loop.md"))?.contains("project: proj\n"));
        std::fs::write(dir.join("verify.md"), "mine")?;
        let second = run(&args)?.stdout;
        assert_eq!(second, format!("notes: {}/notes\n", dir.display()));
        assert_eq!(std::fs::read_to_string(dir.join("verify.md"))?, "mine");
        std::fs::remove_dir_all(tmp)?;
        Ok(())
    }

    #[test]
    fn the_dir_name_becomes_the_slug_and_title() -> Result<(), Box<dyn std::error::Error>> {
        let tmp = std::env::temp_dir().join(format!("medha-init-slug-{}", std::process::id()));
        let dir = tmp.join("budget-app");
        run(&InitArgs {
            dir: Some(dir.clone()),
            project: None,
            skills: None,
        })?;
        let text = std::fs::read_to_string(dir.join("project.md"))?;
        assert!(text.contains("title: Budget App\nproject: budget-app\nstatus: active\n"));
        std::fs::remove_dir_all(tmp)?;
        Ok(())
    }
}
