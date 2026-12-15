use std::fs;

use super::{contract, log, looped, read, world};
use crate::common::TestResult;

#[test]
fn the_one_validator_refuses_every_contract_it_cannot_read() -> TestResult {
    let (scratch, _) = world("loop-contract")?;
    let file = scratch.project_dir("atlas").join("loop.md");
    let base = contract("0", "up", "400k");
    let cases: Vec<(String, &str)> = vec![
        (
            base.trim_start_matches("---\n").to_owned(),
            "no frontmatter: loop.md must start with ---",
        ),
        (
            base.replace("---\n\n# Loop\n\nProse for humans.\n", ""),
            "the frontmatter is not closed",
        ),
        (
            base.replace("milestone:", "milestones:"),
            "unknown key milestones",
        ),
        (
            base.replace("gates: [plan, review]\n", "gates: [plan, review]\ngates: [plan]\n"),
            "gates is declared twice",
        ),
        (
            base.replace("gates: [plan, review]\n", ""),
            "missing key gates",
        ),
        (
            base.replace("  calls: 400\n", ""),
            "missing key budget.calls",
        ),
        (
            base.replace("budget:", "budget: 400k"),
            "budget: its entries go on the indented lines below",
        ),
        (
            contract("0", "up", "80x"),
            "budget.tokens: cannot read \"80x\"",
        ),
        (
            base.replace("  wall: 3h", "  wall: 3x"),
            "budget.wall: cannot read \"3x\"",
        ),
        (
            base.replace("  calls: 400", "  calls: 400c"),
            "budget.calls: cannot read \"400c\"",
        ),
        (
            base.replace("round: 0", "round: one"),
            "round: \"one\" is not a number",
        ),
        (
            base.replace(" --direction up", ""),
            "kpi: must end in --direction up|down|none",
        ),
        (
            base.replace("--direction up", "--direction sideways"),
            "kpi: --direction sideways is not up|down|none",
        ),
        (
            base.replace("\"cat kpi.txt --direction up\"", "\"--direction up\""),
            "kpi: no command before --direction",
        ),
        (
            base.replace("\"cat kpi.txt --direction up\"", "\"\""),
            "kpi is empty",
        ),
        (
            base.replace("[plan, review]", "[plan, ship]"),
            "gates: unknown gate \"ship\"",
        ),
        (
            base.replace("[plan, review]", "plan, review"),
            "gates: expected a list like [plan, review]",
        ),
        (
            base.replace("stages:", "stages: here"),
            "stages: its entries go on the indented lines below",
        ),
        (
            base.replace(
                "  plan:   {model: opus, tokens: 60k}\n  apply:  {model: sonnet, tokens: 300k}\n  verify: {model: none, tokens: 40k}\n",
                "",
            ),
            "stages is empty",
        ),
        (
            base.replace("  plan:", "  deploy:"),
            "unknown key stages.deploy",
        ),
        (
            base.replace("  plan:   {model: opus, tokens: 60k}", "  what is this"),
            "cannot read \"  what is this\"",
        ),
        (
            base.replace("{model: opus, tokens: 60k}", "opus"),
            "stages.plan: expected {model: <name>, tokens: <cap>}",
        ),
        (
            base.replace("{model: opus, tokens: 60k}", "{tokens: 60k}"),
            "stages.plan: a stage needs a model",
        ),
        (
            base.replace("{model: opus, tokens: 60k}", "{model: opus, tokens: 60k, wall: 3h}"),
            "unknown key stages.plan.wall",
        ),
        (
            base.replace(
                "{model: sonnet, tokens: 300k}",
                "{model: sonnet, model: opus, tokens: 300k}",
            ),
            "stages.apply.model is declared twice",
        ),
        (
            base.replace("tokens: 60k", "tokens: 60x"),
            "stages.plan.tokens: cannot read \"60x\"",
        ),
    ];
    for (broken, want) in cases {
        fs::write(&file, &broken)?;
        let out = looped(&scratch, &["kpi", "--project", "atlas"])?;
        assert_eq!(out.code, 4, "{want}: {}", out.stderr);
        assert!(out.stderr.contains(want), "{want}: {}", out.stderr);
        assert_eq!(read(&file)?, broken, "{want}");
        assert!(!log(&scratch).exists(), "{want}");
    }
    Ok(())
}
