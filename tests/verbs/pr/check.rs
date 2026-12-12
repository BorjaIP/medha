use medha::verbs::pr::check_body;

use super::TEMPLATE;

fn filled() -> String {
    TEMPLATE
        .replace(
            "<!-- One paragraph. Name the files or the behaviour that moved, not the intention. -->",
            "It moved.",
        )
        .replace(
            "<!-- The problem this solves. `Closes #123` if there is an issue. -->",
            "Because.",
        )
        .replace("<!-- Paste the command and its real output. A promise is not evidence. -->", "")
        .replace("- [ ] ", "- [x] ")
}

#[test]
fn check_body_accepts_a_filled_template_in_any_line_ending() {
    assert!(
        check_body(&filled()).is_empty(),
        "{:?}",
        check_body(&filled())
    );
    assert!(check_body(&filled().replace('\n', "\r\n")).is_empty());
}

#[test]
fn check_body_fails_the_untouched_template_on_every_section() {
    let problems = check_body(TEMPLATE);
    for needle in ["## What changed", "## Why", "## Checklist"] {
        assert!(
            problems.iter().any(|line| line.contains(needle)),
            "{needle}"
        );
    }
}

#[test]
fn check_body_names_one_line_per_missing_thing() {
    let body = filled().replace("## Why\n\nBecause.\n\n", "");
    assert_eq!(check_body(&body), ["missing heading: ## Why".to_owned()]);
    assert_eq!(check_body("").len(), 4);
    let unticked = filled().replacen("- [x] ", "- [ ] ", 1);
    let problems = check_body(&unticked);
    assert_eq!(problems.len(), 1);
    assert!(problems[0].contains("## Checklist"));
}

#[test]
fn check_body_never_echoes_the_body() {
    let problems = check_body("SECRET-MARKER-9f3 in a body that has no headings\n");
    assert_eq!(problems.len(), 4);
    assert!(problems.iter().all(|line| !line.contains("SECRET-MARKER")));
}

#[test]
fn check_body_ignores_a_heading_inside_a_fence() {
    let body = filled().replace("It moved.", "```\n## Why\n```");
    assert!(check_body(&body).is_empty());
    let hidden = filled()
        .replace("Because.", "```\n## Why\n```")
        .replace("## Why\n\n```", "## Elsewhere\n\n```");
    assert!(
        check_body(&hidden)
            .iter()
            .any(|line| line.contains("## Why"))
    );
}
