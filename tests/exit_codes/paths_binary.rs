use crate::support::{TestResult, medha, run, text};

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
