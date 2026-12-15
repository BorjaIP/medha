use super::check::is_fence;

const TEMPLATE: &str = include_str!("../../../.github/pull_request_template.md");

fn block(text: &str) -> String {
    let kept: Vec<&str> = text
        .lines()
        .skip_while(|line| line.trim().is_empty())
        .collect();
    let end = kept
        .iter()
        .rposition(|line| !line.trim().is_empty())
        .map_or(0, |last| last + 1);
    kept[..end].join("\n")
}

enum Skip {
    No,
    Blank,
    Block,
}

pub(super) fn render(
    what: &str,
    why: &str,
    verified: &str,
    closes: Option<&str>,
) -> Option<String> {
    let mut out = String::new();
    let mut section = "";
    let mut skip = Skip::No;
    let (mut filled, mut ticked, mut dropped) = (0, 0, false);
    for line in TEMPLATE.lines() {
        if line.starts_with("## ") {
            section = line;
        }
        match skip {
            Skip::Block => {
                if line.starts_with("```") {
                    skip = Skip::No;
                }
                continue;
            }
            Skip::Blank if line.trim().is_empty() => continue,
            Skip::Blank if line.starts_with("```") => {
                skip = Skip::Block;
                dropped = true;
                continue;
            }
            Skip::Blank => skip = Skip::No,
            Skip::No => {}
        }
        if line.starts_with("<!--") && line.trim_end().ends_with("-->") {
            match section {
                "## What changed" => {
                    out.push_str(&format!("{}\n", block(what)));
                    filled += 1;
                    continue;
                }
                "## Why" => {
                    out.push_str(&format!("{}\n", block(why)));
                    if let Some(number) = closes {
                        out.push_str(&format!("\nCloses #{number}\n"));
                    }
                    filled += 1;
                    continue;
                }
                "## How it was verified" => {
                    if verified.lines().any(is_fence) {
                        out.push_str(&format!("{}\n", block(verified)));
                    } else {
                        out.push_str(&format!("```console\n{}\n```\n", block(verified)));
                    }
                    filled += 1;
                    skip = Skip::Blank;
                    continue;
                }
                _ => {}
            }
        }
        if section == "## Checklist"
            && let Some(item) = line.strip_prefix("- [ ] ")
        {
            out.push_str(&format!("- [x] {item}\n"));
            ticked += 1;
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    if filled != 3 || ticked != 3 || !dropped || !matches!(skip, Skip::No) {
        return None;
    }
    out.truncate(out.trim_end().len());
    out.push('\n');
    Some(out)
}
