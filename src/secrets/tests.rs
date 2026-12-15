use super::*;

#[test]
fn refuses_credential_files_and_values() {
    let cases = [
        ("read the .env before deploying", ".env"),
        ("see .env", ".env"),
        ("copied ~/.ssh/id_rsa to the box", "/id_rsa"),
        ("loaded credentials.json at boot", "credentials.json"),
        ("cert /etc/ssl/site.pem expired", "/etc/ssl/site.pem"),
        ("exported HASS_TOKEN=abc123def", "HASS_TOKEN=abc123def"),
        ("uses .netrc now", ".netrc"),
        ("see secrets.yaml for it", "secrets.yaml"),
        ("Bearer abcdefgh12345", "Bearer abcdefgh12345"),
        ("key sk-abcdefghijklmnopqrstu", "sk-abcdefghijklmnopqrstu"),
        ("tok ghp_abcdefghijklmnopqrstu", "ghp_abcdefghijklmnopqrstu"),
        ("AKIAABCDEFGHIJKLMNOP end", "AKIAABCDEFGHIJKLMNOP"),
        (
            "-----BEGIN RSA PRIVATE KEY-----",
            "-----BEGIN RSA PRIVATE KEY-----",
        ),
        (
            "jwt eyJhbGciOiJIUzI.abcdefghij",
            "eyJhbGciOiJIUzI.abcdefghij",
        ),
    ];
    for (text, want) in cases {
        assert_eq!(check_refusal(text).as_deref(), Some(want), "text {text:?}");
    }
}

#[test]
fn lets_ordinary_text_through() {
    for text in [
        "merged as 3f2a9b1 after CI",
        "the environment is fine",
        "my.envelope",
        "TOKEN=abc",
        "id_rsa_pub_note",
        "a keyboard.keyboard",
        "Bearer short",
    ] {
        assert_eq!(check_refusal(text), None, "text {text:?}");
    }
}

#[test]
fn long_offenders_are_cut() {
    let text = format!("x sk-{}", "a".repeat(80));
    let offender = check_refusal(&text).unwrap_or_default();
    assert_eq!(offender.chars().count(), 51);
    assert!(offender.ends_with("..."));
}

#[test]
fn redacts_pairs_and_opaque_tokens() {
    let cases = [
        ("api_key=7f3Kq9Pp stored", "api_key=[redacted] stored"),
        (
            "deploy key 4f9aQ2wE7rT1yU6iO3pA8sD5 rejected",
            "deploy key [redacted] rejected",
        ),
        ("merged as 3f2a9b1 after CI", "merged as 3f2a9b1 after CI"),
        ("path=/usr/local/bin", "path=/usr/local/bin"),
        ("size=12345", "size=12345"),
        ("name=Abcdefgh1234x", "name=[redacted]"),
        (
            "at 2026-10-14T10:00:00Z-abc12345678",
            "at 2026-10-14T10:00:00Z-abc12345678",
        ),
        ("mail=a@b.com", "mail=a@b.com"),
    ];
    for (input, want) in cases {
        let (got, changed) = redact_line(input);
        assert_eq!(got, want, "input {input:?}");
        assert_eq!(changed, got != input);
    }
}

#[test]
fn block_keeps_endings() {
    let block = "  **Trace:** token 4f9aQ2wE7rT1yU6iO3pA8sD5 in the run\r\n  **Title:** Leaky";
    let (out, changed) = redact_block(block);
    assert!(changed);
    assert_eq!(
        out,
        "  **Trace:** token [redacted] in the run\r\n  **Title:** Leaky"
    );
    let (same, changed) = redact_block("a\nb\n");
    assert!(!changed);
    assert_eq!(same, "a\nb\n");
}
