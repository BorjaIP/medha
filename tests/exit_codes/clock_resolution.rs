use medha::clock::{self, Clock, FixedClock};
use medha::error::MedhaError;

use crate::support::{TestResult, medha, run, text};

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
