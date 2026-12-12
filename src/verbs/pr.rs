mod check;
mod render;
mod sections;
mod title;

use std::io::ErrorKind;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::cli::PrArgs;
use crate::error::MedhaError;
use crate::verbs::{VerbOutput, git_output};

use render::render;
use sections::{TempBody, has_evidence, read_section};
use title::is_conventional;

pub use check::check_body;

fn usage(message: String) -> MedhaError {
    MedhaError::Usage(message)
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

    let body = render(&what, &why, &verified, args.closes.as_deref()).ok_or_else(|| {
        MedhaError::Contract(
            "the template no longer has the three comments, the console block and the three boxes this verb fills"
                .to_owned(),
        )
    })?;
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
