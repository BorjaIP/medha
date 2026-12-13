#![allow(dead_code)]

use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub type TestResult = Result<(), Box<dyn Error>>;

pub const NOW: &str = "2026-12-09 10:00";

pub struct Out {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

pub struct Scratch {
    pub root: PathBuf,
    pub vault: PathBuf,
}

impl Scratch {
    pub fn new(tag: &str) -> Result<Self, Box<dyn Error>> {
        let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let raw =
            std::env::temp_dir().join(format!("medha-verbs-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(raw.join("vault").join("medha"))?;
        fs::create_dir_all(raw.join("config").join("medha"))?;
        let root = fs::canonicalize(raw)?;
        let vault = root.join("vault");
        fs::write(
            root.join("config").join("medha").join("config.md"),
            format!("vault: {}\n", vault.display()),
        )?;
        Ok(Self { root, vault })
    }

    pub fn project_dir(&self, folder: &str) -> PathBuf {
        self.vault.join("medha").join(folder)
    }

    pub fn project(&self, folder: &str, text: &str) -> Result<PathBuf, Box<dyn Error>> {
        let dir = self.project_dir(folder);
        fs::create_dir_all(&dir)?;
        let file = dir.join("project.md");
        fs::write(&file, text)?;
        Ok(file)
    }

    pub fn cmd(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_medha"));
        cmd.args(args)
            .env_remove("MDN_NOW")
            .env_remove("MEDHA_CONFIG")
            .env_remove("MEDHA_REPOS")
            .env_remove("MEDHA_VAULTS")
            .env_remove("NO_COLOR")
            .env("HOME", &self.root)
            .env("XDG_CONFIG_HOME", self.root.join("config"))
            .env("APPDATA", self.root.join("config"))
            .env("MEDHA_LOCK_DIR", self.root.join("locks"))
            .env("MDN_NOW", NOW)
            .current_dir(&self.root);
        cmd
    }

    pub fn run(&self, args: &[&str]) -> Result<Out, Box<dyn Error>> {
        collect(&mut self.cmd(args))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

pub fn collect(cmd: &mut Command) -> Result<Out, Box<dyn Error>> {
    let output = cmd.output()?;
    Ok(Out {
        code: output.status.code().ok_or("terminated by a signal")?,
        stdout: String::from_utf8(output.stdout)?,
        stderr: String::from_utf8(output.stderr)?,
    })
}

pub fn read(path: &Path) -> Result<String, Box<dyn Error>> {
    Ok(fs::read_to_string(path)?)
}

pub fn note(project: &str, extra_frontmatter: &str, tasks: &str) -> String {
    format!(
        "---\nproject: {project}\nstatus: active\n{extra_frontmatter}---\n# {project}\n\n## Tasks\n\n{tasks}"
    )
}

pub fn anti_vision(dir: &Path) -> Result<(), Box<dyn Error>> {
    let notes = dir.join("notes");
    fs::create_dir_all(&notes)?;
    fs::write(
        notes.join("anti-vision.md"),
        "- 2026-12-01 · a receipt that says failed and nobody re-reads the diff\n\
         - 2026-12-01 · a board of tasks nobody dares to delete\n\
         - 2026-12-01 · a release note for a feature nobody uses\n",
    )?;
    Ok(())
}

pub fn taste(dir: &Path) -> Result<(), Box<dyn Error>> {
    let notes = dir.join("notes");
    fs::create_dir_all(&notes)?;
    fs::write(
        notes.join("taste.md"),
        "want: a diff a person can read without the description\n\
         want: a receipt that names the commit it judged\n\
         want: a board whose next move is obvious\n\
         want: a test that fails before the fix\n\
         want: a note a newcomer can follow\n\
         never: a green board that hides a red build\n\
         never: a comment that restates the code\n\
         never: a branch nobody dares to delete\n\
         never: a release without a reader\n\
         never: a task that outlives its reason\n\
         bar: one sentence a reviewer holds a diff against\n",
    )?;
    Ok(())
}

pub fn notes(dir: &Path) -> Result<(), Box<dyn Error>> {
    anti_vision(dir)?;
    taste(dir)
}

pub fn task(fields: &str, blocks: &[&str]) -> String {
    let mut out = format!("- [ ] #task {fields}\n");
    for block in blocks {
        out.push_str(&format!("  {block}\n"));
    }
    out.push('\n');
    out
}
