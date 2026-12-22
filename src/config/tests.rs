use super::*;

fn env(name: &str) -> Option<OsString> {
    (name == home_var()).then(|| OsString::from("/home/u"))
}

#[test]
fn reads_default_and_both_list_forms() {
    let block = "---\nvault: \"~/vault\"\nvaults:\n  - /a\n  - '/b/'   # comment\ndelivery:\n---\n";
    let config = parse_config(block, &env);
    assert_eq!(config.default, Some(PathBuf::from("/home/u/vault")));
    assert_eq!(config.extra, vec![PathBuf::from("/a"), PathBuf::from("/b")]);

    let inline = parse_config(
        "vault: /v\nvaults: [/a, ~/b]\nrepo: ~/projects/app/\n",
        &env,
    );
    assert_eq!(inline.default, Some(PathBuf::from("/v")));
    assert_eq!(inline.repo, Some(PathBuf::from("/home/u/projects/app")));
    assert_eq!(config.repo, None);
    assert_eq!(
        inline.extra,
        vec![PathBuf::from("/a"), PathBuf::from("/home/u/b")]
    );
}

#[test]
fn the_review_marker_is_a_value_with_a_default_in_the_binary() {
    let named = parse_config("vault: /v\nreview: 'human:review'  # ours\n", &env);
    assert_eq!(named.review.as_deref(), Some("human:review"));
    assert_eq!(parse_config("vault: /v\n", &env).review, None);
    assert_eq!(DEFAULT_REVIEW_MARKER, "pr-agent:review:full");
}

#[test]
fn indented_vault_keys_and_a_missing_value_are_ignored() {
    let config = parse_config("delivery:\n  vault: /nope\nvault:\n", &env);
    assert_eq!(config.default, None);
    assert!(config.extra.is_empty());
}

#[test]
fn the_harness_order_is_a_comma_separated_line() {
    let config = parse_config(
        "vault: /v\nharnesses: hermes, 'codex'  # the two installed\ndelivery:\n",
        &env,
    );
    assert_eq!(config.harnesses, vec!["hermes", "codex"]);

    let empty = parse_config("vault: /v\n", &env);
    assert!(empty.harnesses.is_empty());
}

#[test]
fn the_documented_keys_are_the_keys_read_with_the_defaults_used() {
    let docs = include_str!("../../docs/configuration.md");
    let rows: Vec<&str> = docs
        .lines()
        .skip_while(|line| !line.starts_with("| Field |"))
        .skip(2)
        .take_while(|line| line.starts_with('|'))
        .collect();
    let keys: Vec<&str> = rows
        .iter()
        .filter_map(|row| row.strip_prefix("| `")?.split_once('`'))
        .map(|(key, _)| key)
        .collect();
    assert_eq!(
        keys,
        [
            "vault",
            "vaults",
            "harnesses",
            "drivers",
            "review",
            "repo",
            "trace.docs",
            "land.threshold",
            "land.transport",
            "land.allow_outside"
        ]
    );

    let land = LandPolicy::default();
    let defaults = [
        ("land.threshold", land.threshold.to_string()),
        ("land.transport", land.transport.as_str().to_owned()),
        ("land.allow_outside", land.allow_outside.to_string()),
    ];
    for (key, default) in defaults {
        let row = rows
            .iter()
            .find(|row| row.starts_with(&format!("| `{key}`")))
            .unwrap_or(&"");
        assert!(
            row.contains(&format!("default `{default}`")),
            "{key}: {row}"
        );
    }
}
