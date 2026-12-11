use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::cli::PrArgs;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, git_output, io_failure};

const TEMPLATE: &str = include_str!("../../.github/pull_request_template.md");
const HEADINGS: [&str; 4] = [
    "## What changed",
    "## Why",
    "## How it was verified",
    "## Checklist",
];
const TYPES: [&str; 6] = ["feat", "fix", "docs", "test", "refactor", "chore"];
const RUN_URL: &str = "https://github.com/";

fn usage(message: String) -> MedhaError {
    MedhaError::Usage(message)
}

fn uncommented(line: &str, open: &mut bool) -> String {
    let mut rest = line;
    let mut kept = String::new();
    loop {
        if *open {
            let Some(end) = rest.find("-->") else { break };
            rest = &rest[end + 3..];
            *open = false;
        } else if let Some(start) = rest.find("<!--") {
            kept.push_str(&rest[..start]);
            rest = &rest[start + 4..];
            *open = true;
        } else {
            kept.push_str(rest);
            break;
        }
    }
    kept
}

fn has_content(text: &str) -> bool {
    let mut open = false;
    text.lines()
        .any(|line| !uncommented(line, &mut open).trim().is_empty())
}

fn block(text: &str) -> String {
    let kept: Vec<&str> = text
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .collect();
    let end = kept
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .map_or(0, |last| last + 1);
    kept[..end].join("\n")
}

fn is_fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("```") || line.starts_with("~~~")
}

fn has_run_url(line: &str) -> bool {
    let clean = |part: &str| !part.is_empty() && !part.contains(char::is_whitespace);
    line.match_indices(RUN_URL).any(|(at, _)| {
        let mut parts = line[at + RUN_URL.len()..].splitn(5, '/');
        matches!(
            (parts.next(), parts.next(), parts.next(), parts.next(), parts.next()),
            (Some(owner), Some(repo), Some("actions"), Some("runs"), Some(id))
                if clean(owner) && clean(repo) && id.starts_with(|c: char| c.is_ascii_digit())
        )
    })
}

fn has_evidence(text: &str) -> bool {
    text.lines().any(|line| {
        line.contains("all tests passed") || line.starts_with("ok  ") || has_run_url(line)
    })
}

fn is_conventional(title: &str) -> bool {
    let Some(rest) = TYPES.iter().find_map(|kind| title.strip_prefix(kind)) else {
        return false;
    };
    let rest = match rest.strip_prefix('(') {
        Some(scoped) => match scoped.split_once(')') {
            Some((scope, after)) if !scope.is_empty() && !scope.contains('(') => after,
            _ => return false,
        },
        None => rest,
    };
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    rest.strip_prefix(": ")
        .is_some_and(|subject| !subject.starts_with(' ') && !subject.is_empty())
}

/// One line per way `body` fails the template; empty when it follows it.
///
/// The body is never echoed: it may carry something private.
#[must_use]
pub fn check_body(body: &str) -> Vec<String> {
    let mut seen = [false; 4];
    let mut content = [0_usize; 4];
    let (mut ticked, mut unticked) = (0_usize, 0_usize);
    let mut section: Option<usize> = None;
    let (mut fenced, mut open) = (false, false);
    for line in body.lines() {
        if is_fence(line) {
            fenced = !fenced;
            if let Some(at) = section {
                content[at] += 1;
            }
            continue;
        }
        if !fenced && line.starts_with("## ") {
            let heading = line.trim_end();
            section = HEADINGS.iter().position(|known| *known == heading);
            if let Some(at) = section {
                seen[at] = true;
            }
            continue;
        }
        let Some(at) = section else { continue };
        if fenced {
            if !line.trim().is_empty() {
                content[at] += 1;
            }
            continue;
        }
        let rest = uncommented(line, &mut open);
        if rest.trim().is_empty() {
            continue;
        }
        content[at] += 1;
        if at == 3 {
            let item = rest.trim_start();
            let item = item
                .strip_prefix(['-', '*'])
                .and_then(|r| r.strip_prefix(' '));
            match item {
                Some(r) if r.starts_with("[x]") || r.starts_with("[X]") => ticked += 1,
                Some(r) if r.starts_with("[]") || r.starts_with("[ ]") => unticked += 1,
                _ => {}
            }
        }
    }
    let mut problems = Vec::new();
    for (at, heading) in HEADINGS.iter().enumerate() {
        if !seen[at] {
            problems.push(format!("missing heading: {heading}"));
        } else if at == 3 {
            if unticked > 0 {
                problems.push(format!(
                    "{heading} has {unticked} unticked item(s): tick every box or say why in the section"
                ));
            } else if ticked < 3 {
                problems.push(format!(
                    "{heading} has {ticked} ticked item(s), the template has 3"
                ));
            }
        } else if content[at] == 0 {
            problems.push(format!(
                "empty section: {heading} has no line besides the template comment"
            ));
        }
    }
    problems
}

enum Skip {
    No,
    Blank,
    Block,
}

fn render(
    what: &str,
    why: &str,
    verified: &str,
    closes: Option<&str>,
) -> Result<String, MedhaError> {
    let mut out = String::new();
    let mut section = "";
    let mut skip = Skip::No;
    let (mut filled, mut ticked, mut dropped) = (0, 0, false);
    for line in TEMPLATE.lines() {
        if line.starts_with("## ") {
            section = line;
        }
        match skip {
            Skip::Block => {
                if line.starts_with("```") {
                    skip = Skip::No;
                }
                continue;
            }
            Skip::Blank if line.trim().is_empty() => continue,
            Skip::Blank if line.starts_with("```") => {
                skip = Skip::Block;
                dropped = true;
                continue;
            }
            Skip::Blank => skip = Skip::No,
            Skip::No => {}
        }
        if line.starts_with("<!--") && line.trim_end().ends_with("-->") {
            match section {
                "## What changed" => {
                    out.push_str(&format!("{}\n", block(what)));
                    filled += 1;
                    continue;
                }
                "## Why" => {
                    out.push_str(&format!("{}\n", block(why)));
                    if let Some(number) = closes {
                        out.push_str(&format!("\nCloses #{number}\n"));
                    }
                    filled += 1;
                    continue;
                }
                "## How it was verified" => {
                    if verified.lines().any(is_fence) {
                        out.push_str(&format!("{}\n", block(verified)));
                    } else {
                        out.push_str(&format!("```console\n{}\n```\n", block(verified)));
                    }
                    filled += 1;
                    skip = Skip::Blank;
                    continue;
                }
                _ => {}
            }
        }
        if section == "## Checklist"
            && let Some(item) = line.strip_prefix("- [ ] ")
        {
            out.push_str(&format!("- [x] {item}\n"));
            ticked += 1;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if filled != 3 || ticked != 3 || !dropped || !matches!(skip, Skip::No) {
        return Err(MedhaError::Contract(
            "the template no longer has the three comments, the console block and the three boxes this verb fills"
                .to_owned(),
        ));
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    Ok(out)
}

fn read_section(flag: &str, path: &Path) -> Result<String, MedhaError> {
    if !path.is_file() {
        return Err(usage(format!("{flag}: no such file: {}", path.display())));
    }
    let bytes = std::fs::read(path).map_err(|err| io_failure(path, &err))?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    if !has_content(&text) {
        return Err(usage(format!(
            "{flag} is empty once whitespace and comments are stripped: {}",
            path.display()
        )));
    }
    Ok(text)
}

struct TempBody(PathBuf);

impl TempBody {
    fn create(body: &str) -> Result<Self, MedhaError> {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or_default();
        let path = std::env::temp_dir().join(format!("medha-pr.{}-{nanos}", std::process::id()));
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = options.open(&path).map_err(|err| io_failure(&path, &err))?;
        let guard = Self(path);
        file.write_all(body.as_bytes())
            .map_err(|err| io_failure(&guard.0, &err))?;
        Ok(guard)
    }
}

impl Drop for TempBody {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// `medha pr`: render the template, then hand it to `gh pr create`.
///
/// # Errors
/// [`MedhaError::Usage`] for a refused input, [`MedhaError::Contract`] when the
/// template lost a part this verb fills, [`MedhaError::Failure`] when `gh` fails.
pub fn run(args: &PrArgs) -> Result<VerbOutput, MedhaError> {
    if !is_conventional(&args.title) {
        return Err(usage(
            "--title is not a Conventional Commit subject (feat|fix|docs|test|refactor|chore, then \"(scope): what moved\")"
                .to_owned(),
        ));
    }
    if args.base.is_empty() {
        return Err(usage("--base needs a value".to_owned()));
    }
    if let Some(number) = &args.closes
        && (number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(usage(format!(
            "--closes takes an issue number, got \"{number}\""
        )));
    }
    let what = read_section("--what-file", &args.what_file)?;
    let why = read_section("--why-file", &args.why_file)?;
    let verified = read_section("--verified-file", &args.verified_file)?;
    if !has_evidence(&verified) {
        return Err(usage(
            "--verified-file carries no evidence (need \"all tests passed\", a line starting with \"ok  \", or an actions/runs/<id> URL); a promise is not evidence"
                .to_owned(),
        ));
    }

    let body = render(&what, &why, &verified, args.closes.as_deref())?;
    let problems = check_body(&body);
    if !problems.is_empty() {
        return Err(usage(format!(
            "the rendered body does not follow the template: {}",
            problems.join("; ")
        )));
    }
    if args.dry_run {
        return Ok(VerbOutput::new(body, String::new()));
    }

    let branch = git_output(Path::new("."), &["branch", "--show-current"])
        .filter(|name| !name.is_empty())
        .ok_or_else(|| {
            usage("not on a branch: check out the branch the pull request is for".to_owned())
        })?;
    let file = TempBody::create(&body)?;
    let mut gh = Command::new("gh");
    gh.args(["pr", "create", "--body-file"]).arg(&file.0).args([
        "--title",
        &args.title,
        "--base",
        &args.base,
        "--head",
        &branch,
    ]);
    if args.draft {
        gh.arg("--draft");
    }
    let output = gh
        .stdin(Stdio::null())
        .output()
        .map_err(|err| match err.kind() {
            ErrorKind::NotFound => {
                usage("gh is not on PATH (use --dry-run to print the body)".to_owned())
            }
            _ => MedhaError::Failure(format!("cannot run gh: {err}")),
        })?;
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    if !output.status.success() {
        let why = stderr.trim();
        return Err(MedhaError::Failure(if why.is_empty() {
            "gh pr create failed".to_owned()
        } else {
            why.to_owned()
        }));
    }
    if args.draft || args.no_auto {
        return Ok(VerbOutput::new(stdout, stderr));
    }
    let url = stdout.trim();
    let number = url
        .rsplit('/')
        .next()
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
    // The pull request is open either way: a merge that cannot be armed is one line, not a failure.
    let armed = number.map(|number| {
        Command::new("gh")
            .args([
                "pr",
                "merge",
                number,
                "--auto",
                "--squash",
                "--delete-branch",
            ])
            .stdin(Stdio::null())
            .output()
    });
    let note = match armed {
        None => "auto-merge not armed: gh printed no pull request number".to_owned(),
        Some(Ok(out)) if out.status.success() => "auto-merge armed".to_owned(),
        Some(Ok(out)) => {
            let said = String::from_utf8_lossy(&out.stderr);
            let line = said
                .lines()
                .find(|l| !l.trim().is_empty())
                .unwrap_or("gh pr merge failed");
            format!("auto-merge not armed: {}", line.trim())
        }
        Some(Err(err)) => format!("auto-merge not armed: cannot run gh: {err}"),
    };
    Ok(VerbOutput::new(format!("{url} · {note}\n"), stderr))
}
