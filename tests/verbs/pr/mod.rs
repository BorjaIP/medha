use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::common::{Out, Scratch, collect};

mod check;
mod create;
mod render;

const TEMPLATE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/.github/pull_request_template.md"
));
const TITLE: &str = "feat(pr): render the template";
const CLOSING: &str = "## The vault is not touched from a PR";

struct World {
    scratch: Scratch,
    what: PathBuf,
    why: PathBuf,
    verified: PathBuf,
    gh: PathBuf,
    tmp: PathBuf,
}

fn world(tag: &str) -> Result<World, Box<dyn Error>> {
    let scratch = Scratch::new(tag)?;
    let put = |name: &str, text: &str| -> Result<PathBuf, Box<dyn Error>> {
        let path = scratch.root.join(name);
        fs::write(&path, text)?;
        Ok(path)
    };
    let what = put("what.md", "src/verbs/pr.rs renders the template.\n")?;
    let why = put("why.md", "gh pr create never loads the template.\n")?;
    let verified = put("verified.txt", "$ cargo test\nok   pr\nall tests passed\n")?;
    let gh = scratch.root.join("gh");
    let tmp = scratch.root.join("tmp");
    fs::create_dir_all(&gh)?;
    fs::create_dir_all(&tmp)?;
    let shim = gh.join("gh");
    fs::write(
        &shim,
        format!(
            "#!/usr/bin/env bash\nroot={}\necho called >> \"$root/gh-called\"\nif [ \"$2\" = merge ]; then echo \"$*\" >> \"$root/gh-merge\"; [ -e \"$root/gh-merge-fail\" ] && {{ printf '\\nX auto-merge is not allowed\\nmore\\n' >&2; exit 1; }}; exit 0; fi\nprintf '%s\\n' \"$@\" > \"$root/gh-args\"\nwhile [ $# -gt 0 ]; do\n  if [ \"$1\" = --body-file ]; then cp \"$2\" \"$root/gh-body\"; printf '%s' \"$2\" > \"$root/gh-body-path\"; fi\n  shift\ndone\n[ -e \"$root/gh-fail\" ] && {{ echo 'gh: not authenticated' >&2; exit 1; }}\necho https://github.com/acme/demo/pull/7\n",
            scratch.root.display()
        ),
    )?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&shim, fs::Permissions::from_mode(0o755))?;
    }
    Ok(World {
        scratch,
        what,
        why,
        verified,
        gh,
        tmp,
    })
}

impl World {
    fn pr(&self, extra: &[&str], dir: Option<&Path>) -> Result<Out, Box<dyn Error>> {
        let mut cmd = self.scratch.cmd(&[
            "pr",
            "--title",
            TITLE,
            "--what-file",
            &self.what.display().to_string(),
            "--why-file",
            &self.why.display().to_string(),
            "--verified-file",
            &self.verified.display().to_string(),
        ]);
        cmd.args(extra).env("TMPDIR", &self.tmp);
        let path = format!(
            "{}:{}",
            self.gh.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        cmd.env("PATH", path);
        if let Some(dir) = dir {
            cmd.current_dir(dir);
        }
        collect(&mut cmd)
    }

    fn dry(&self, extra: &[&str]) -> Result<Out, Box<dyn Error>> {
        let mut args = vec!["--dry-run"];
        args.extend_from_slice(extra);
        self.pr(&args, None)
    }

    fn called(&self) -> bool {
        self.scratch.root.join("gh-called").exists()
    }
}

fn repo(world: &World, branch: &str) -> Result<PathBuf, Box<dyn Error>> {
    let dir = world.scratch.root.join("repo");
    fs::create_dir_all(&dir)?;
    for args in [
        vec!["init", "-q"],
        vec!["checkout", "-q", "-b", branch],
        vec![
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@example.invalid",
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "init",
        ],
    ] {
        let status = Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(&args)
            .status()?;
        assert!(status.success(), "git {args:?}");
    }
    Ok(dir)
}

fn closing(text: &str) -> &str {
    text.split_once(CLOSING).map_or("", |(_, rest)| rest)
}
