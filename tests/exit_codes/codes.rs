use medha::error::{LoopStop, MedhaError};
use medha::exit;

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
        (LoopStop::Plateau, 21, "plateau"),
        (LoopStop::BudgetUsd, 23, "budget-usd"),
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
    assert_eq!(exit::LOOP_PLATEAU, 21);
    assert_eq!(exit::RUN_REVIEW_CAP, 22);
    assert_ne!(exit::RUN_REVIEW_CAP, exit::LOOP_PLATEAU);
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
        (exit::RUN_QUOTA, 24),
        (exit::RUN_ITERATIONS, 25),
        (exit::INTERRUPTED, 130),
    ];
    for (constant, documented) in table {
        assert_eq!(constant, documented);
    }
}

#[test]
fn invalid_verify_mode_is_a_contract_error() -> crate::support::TestResult {
    use crate::support::{medha, run, text};
    use std::fs;

    let dir = std::env::temp_dir().join(format!("medha-mode-{}", std::process::id()));
    fs::create_dir(&dir)?;
    fs::write(dir.join("project.md"), "---\nproject: atlas\n---\n")?;
    fs::write(dir.join("loop.md"), "---\nverify: other\n---\n")?;
    let path = dir.to_str().ok_or("invalid path")?;
    let result = run(&mut medha(&["loop", "status", "--project", path]));
    fs::remove_dir_all(dir)?;
    let (out, code) = result?;
    assert_eq!(code, exit::CONTRACT);
    let error = text(&out.stderr)?;
    assert!(error.contains("local") && error.contains("ci"), "{error}");
    Ok(())
}
