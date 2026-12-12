use medha::error::MedhaError;
use medha::exit;

use crate::support::{TestResult, medha, run, text};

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

#[test]
fn clap_argument_errors_exit_2() -> TestResult {
    for args in [&["--no-such-flag"][..], &["config", "nope"], &["--now"]] {
        let (out, code) = run(&mut medha(args))?;
        assert_eq!(code, 2, "{args:?}");
        assert!(out.stdout.is_empty(), "{args:?}");
    }
    Ok(())
}
