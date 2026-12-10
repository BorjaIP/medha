//! Phase 0 contract: exit codes, failure envelope, clock resolution, `--version`.

use std::error::Error;
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, Output};

use medha::clock::{self, Clock, FixedClock};
use medha::error::{LoopStop, MedhaError};
use medha::{exit, paths};

type TestResult = Result<(), Box<dyn Error>>;

/// The binary with the variables the contract reads cleared, so the host's own
/// environment never leaks into an assertion.
fn medha(args: &[&str]) -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_medha"));
    cmd.args(args)
        .env_remove("MDN_NOW")
        .env_remove("MEDHA_CONFIG")
        .env("XDG_CONFIG_HOME", "/xdg/config")
        .env("HOME", "/home/test");
    cmd
}

fn run(cmd: &mut Command) -> Result<(Output, i32), Box<dyn Error>> {
    let out = cmd.output()?;
    let code = out.status.code().ok_or("terminated by a signal")?;
    Ok((out, code))
}

fn text(bytes: &[u8]) -> Result<&str, Box<dyn Error>> {
    Ok(std::str::from_utf8(bytes)?)
}

// --- the table -------------------------------------------------------------

#[test]
fn every_variant_maps_to_its_documented_code() {
    let m = || "msg".to_owned();
    let cases = [
        (MedhaError::Failure(m()), 1, "failure"),
        (MedhaError::Usage(m()), 2, "usage"),
        (MedhaError::Conflict(m()), 3, "conflict"),
        (MedhaError::Contract(m()), 4, "contract"),
        (MedhaError::Verification(m()), 5, "verification"),
        (MedhaError::Refusal(m()), 6, "refusal"),
        (MedhaError::ReviewCap(m()), 7, "review-cap"),
        (MedhaError::Budget(m()), 8, "budget"),
        (MedhaError::Lesson(m()), 9, "lesson"),
        (MedhaError::Untrusted(m()), 18, "untrusted"),
        (MedhaError::Interrupted(m()), 130, "interrupted"),
    ];
    for (err, code, kind) in cases {
        assert_eq!(err.code(), code, "{kind}");
        assert_eq!(err.kind(), kind);
        assert_eq!(err.to_string(), "msg");
    }
}

#[test]
fn loop_stop_reasons_map_to_10_through_17_and_19() {
    let expected = [
        (LoopStop::BudgetTokens, 10, "budget-tokens"),
        (LoopStop::BudgetWall, 11, "budget-wall"),
        (LoopStop::BudgetCalls, 12, "budget-calls"),
        (LoopStop::BudgetAttempts, 13, "budget-attempts"),
        (LoopStop::Stall, 14, "stall"),
        (LoopStop::Regression, 15, "regression"),
        (LoopStop::RedBaseline, 16, "red-baseline"),
        (LoopStop::Gate, 17, "gate"),
        (LoopStop::Goal, 19, "goal"),
    ];
    assert_eq!(expected.len(), LoopStop::ALL.len());
    for (reason, code, name) in expected {
        let err = MedhaError::LoopStop {
            reason,
            message: "stopped".to_owned(),
        };
        assert_eq!(err.code(), code);
        assert_eq!(err.kind(), name);
    }
    assert_eq!(exit::LOOP_FIRST, 10);
    assert_eq!(exit::LOOP_LAST, 17);
    assert_eq!(exit::LOOP_GOAL, 19);
}

#[test]
fn constants_match_the_table() {
    let table = [
        (exit::OK, 0),
        (exit::FAILURE, 1),
        (exit::USAGE, 2),
        (exit::CONFLICT, 3),
        (exit::CONTRACT, 4),
        (exit::VERIFICATION, 5),
        (exit::REFUSAL, 6),
        (exit::REVIEW_CAP, 7),
        (exit::BUDGET, 8),
        (exit::LESSON, 9),
        (exit::LOOP_FIRST, 10),
        (exit::LOOP_LAST, 17),
        (exit::UNTRUSTED, 18),
        (exit::LOOP_GOAL, 19),
        (exit::INTERRUPTED, 130),
    ];
    for (constant, documented) in table {
        assert_eq!(constant, documented);
    }
}

// --- the envelope ----------------------------------------------------------

#[test]
fn envelope_is_exact_and_sorted() {
    let err = MedhaError::Conflict("lock busy".to_owned());
    assert_eq!(
        exit::json_envelope(&err),
        r#"{"code":3,"details":{},"error":"conflict","message":"lock busy","ok":false}"#
    );
}

#[test]
fn envelope_escapes_the_message() -> TestResult {
    let err = MedhaError::Failure("say \"hi\"\nthen \\ leave".to_owned());
    let value: serde_json::Value = serde_json::from_str(&exit::json_envelope(&err))?;
    assert_eq!(value["message"], "say \"hi\"\nthen \\ leave");
    Ok(())
}

#[test]
fn json_failure_goes_to_stderr_only() -> TestResult {
    let (out, code) = run(&mut medha(&["--json"]))?;
    assert_eq!(code, 2);
    assert!(out.stdout.is_empty(), "stdout must stay empty on failure");
    let envelope: serde_json::Value = serde_json::from_str(text(&out.stderr)?.trim_end())?;
    assert_eq!(envelope["ok"], false);
    assert_eq!(envelope["code"], 2);
    assert_eq!(envelope["error"], "usage");
    assert_eq!(envelope["details"], serde_json::json!({}));
    Ok(())
}

#[test]
fn json_applies_when_the_flag_follows_the_subcommand() -> TestResult {
    let (out, code) = run(&mut medha(&["config", "path", "--now", "nope", "--json"]))?;
    assert_eq!(code, 2);
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr)?.starts_with(r#"{"code":2,"#));
    Ok(())
}

#[test]
fn plain_failure_is_not_json() -> TestResult {
    let (out, code) = run(&mut medha(&[]))?;
    assert_eq!(code, 2);
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr)?.starts_with("medha: "));
    Ok(())
}

// --- clap usage errors -----------------------------------------------------

#[test]
fn clap_argument_errors_exit_2() -> TestResult {
    for args in [&["--no-such-flag"][..], &["config", "nope"], &["--now"]] {
        let (out, code) = run(&mut medha(args))?;
        assert_eq!(code, 2, "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    Ok(())
}

// --- the clock -------------------------------------------------------------

#[test]
fn flag_beats_env_beats_system() -> TestResult {
    let flag = clock::resolve(Some("2026-01-02 03:04"), Some("2030-05-06 07:08"))?;
    assert_eq!(
        flag.now().format(clock::FORMAT).to_string(),
        "2026-01-02 03:04"
    );

    let env = clock::resolve(None, Some("2030-05-06 07:08"))?;
    assert_eq!(
        env.now().format(clock::FORMAT).to_string(),
        "2030-05-06 07:08"
    );

    // Empty counts as unset, like `${MDN_NOW:-...}`: the system clock answers.
    let system = clock::resolve(None, Some(""))?;
    assert!(system.now().format("%Y").to_string().parse::<i32>()? >= 2026);
    Ok(())
}

#[test]
fn a_valid_flag_wins_over_a_bad_env() -> TestResult {
    let clock = clock::resolve(Some("2026-01-02 03:04"), Some("garbage"))?;
    assert_eq!(
        clock.now().format(clock::FORMAT).to_string(),
        "2026-01-02 03:04"
    );
    Ok(())
}

#[test]
fn unparsable_overrides_are_usage_errors() {
    let bad = [
        "not-a-date",
        "2026-01-02",
        "2026-01-02 03:04:05",
        "2026-1-2 3:4",
        "2026-01-02 03:04 ",
        "2026-13-02 03:04",
        "2026-02-30 03:04",
        "",
    ];
    for text in bad {
        for result in [
            clock::resolve(Some(text), None),
            clock::resolve(None, Some(text)),
        ] {
            // An empty env is "unset" and falls back; every other case must fail.
            if text.is_empty() && result.is_ok() {
                continue;
            }
            assert!(
                matches!(result, Err(MedhaError::Usage(_))),
                "{text:?} should be a usage error"
            );
        }
    }
}

#[test]
fn fixed_clock_returns_its_instant() -> TestResult {
    let at = clock::parse_stamp("2026-12-09 14:05", "test")?;
    assert_eq!(FixedClock(at).now(), at);
    Ok(())
}

#[test]
fn mdn_now_is_honoured_by_the_binary() -> TestResult {
    let (out, code) = run(medha(&["config", "path"]).env("MDN_NOW", "2026-12-09 14:05"))?;
    assert_eq!(code, 0);
    assert!(out.stderr.is_empty());
    Ok(())
}

#[test]
fn a_bad_mdn_now_exits_2() -> TestResult {
    let (out, code) = run(medha(&["config", "path"]).env("MDN_NOW", "not-a-date"))?;
    assert_eq!(code, 2);
    assert!(out.stdout.is_empty());
    assert!(text(&out.stderr)?.contains("MDN_NOW"));
    Ok(())
}

#[test]
fn a_bad_now_flag_exits_2_and_the_flag_beats_a_bad_env() -> TestResult {
    let (_, code) = run(&mut medha(&["--now", "not-a-date", "config", "path"]))?;
    assert_eq!(code, 2);

    let (_, code) =
        run(medha(&["--now", "2026-12-09 14:05", "config", "path"]).env("MDN_NOW", "bad"))?;
    assert_eq!(code, 0);
    Ok(())
}

// --- --version -------------------------------------------------------------

#[test]
fn version_prints_name_and_semver() -> TestResult {
    for flag in ["--version", "-V"] {
        let (out, code) = run(&mut medha(&[flag]))?;
        assert_eq!(code, 0);
        let line = text(&out.stdout)?;
        assert_eq!(line, format!("medha {}\n", env!("CARGO_PKG_VERSION")));
        let semver = line.trim_end().strip_prefix("medha ").ok_or("no prefix")?;
        let core: Vec<&str> = semver
            .split(['-', '+'])
            .next()
            .ok_or("empty")?
            .split('.')
            .collect();
        assert_eq!(core.len(), 3, "{semver}");
        for part in core {
            part.parse::<u64>()?;
        }
    }
    Ok(())
}

// --- config path -----------------------------------------------------------

fn lookup(pairs: &[(&'static str, &'static str)]) -> impl Fn(&str) -> Option<OsString> {
    let pairs = pairs.to_vec();
    move |name| {
        pairs
            .iter()
            .find(|(key, _)| *key == name)
            .map(|(_, value)| OsString::from(*value))
    }
}

#[test]
fn config_path_resolution_unix() -> TestResult {
    let xdg = lookup(&[("XDG_CONFIG_HOME", "/xdg"), ("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&xdg, false)?,
        PathBuf::from("/xdg/medha/config.md")
    );

    let home = lookup(&[("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&home, false)?,
        PathBuf::from("/home/u/.config/medha/config.md")
    );

    let empty_xdg = lookup(&[("XDG_CONFIG_HOME", ""), ("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&empty_xdg, false)?,
        PathBuf::from("/home/u/.config/medha/config.md")
    );

    let over = lookup(&[("MEDHA_CONFIG", "/etc/m.md"), ("HOME", "/home/u")]);
    assert_eq!(
        paths::config_path(&over, false)?,
        PathBuf::from("/etc/m.md")
    );

    assert!(matches!(
        paths::config_path(&lookup(&[]), false),
        Err(MedhaError::Usage(_))
    ));
    Ok(())
}

#[test]
fn config_path_resolution_windows_and_lock_dir() -> TestResult {
    let win = lookup(&[("APPDATA", "C:/Roaming"), ("LOCALAPPDATA", "C:/Local")]);
    assert_eq!(
        paths::config_path(&win, true)?,
        PathBuf::from("C:/Roaming").join("medha").join("config.md")
    );
    assert_eq!(
        paths::lock_dir(&win, true)?,
        PathBuf::from("C:/Local").join("medha").join("locks")
    );

    let unix = lookup(&[("HOME", "/home/u")]);
    assert_eq!(
        paths::lock_dir(&unix, false)?,
        PathBuf::from("/home/u/.local/state/medha/locks")
    );
    let state = lookup(&[("XDG_STATE_HOME", "/st"), ("HOME", "/home/u")]);
    assert_eq!(
        paths::lock_dir(&state, false)?,
        PathBuf::from("/st/medha/locks")
    );
    let over = lookup(&[("MEDHA_LOCK_DIR", "/run/locks")]);
    assert_eq!(paths::lock_dir(&over, false)?, PathBuf::from("/run/locks"));
    Ok(())
}

#[cfg(unix)]
#[test]
fn config_path_prints_the_path_and_nothing_else() -> TestResult {
    let (out, code) = run(&mut medha(&["config", "path"]))?;
    assert_eq!(code, 0);
    assert_eq!(text(&out.stdout)?, "/xdg/config/medha/config.md\n");
    assert!(out.stderr.is_empty());

    let (out, _) = run(medha(&["config", "path"]).env("MEDHA_CONFIG", "/tmp/custom.md"))?;
    assert_eq!(text(&out.stdout)?, "/tmp/custom.md\n");
    Ok(())
}
