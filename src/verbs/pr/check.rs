const HEADINGS: [&str; 4] = [
    "## What changed",
    "## Why",
    "## How it was verified",
    "## Checklist",
];

pub(super) fn is_fence(line: &str) -> bool {
    let line = line.trim_start();
    line.starts_with("```") || line.starts_with("~~~")
}

fn uncommented(line: &str, open: &mut bool) -> String {
    let mut rest = line;
    let mut kept = String::new();
    loop {
        if *open {
            let Some(end) = rest.find("-->") else { break };
            rest = &rest[end + 3..];
            *open = false;
        } else if let Some(start) = rest.find("<!--") {
            kept.push_str(&rest[..start]);
            rest = &rest[start + 4..];
            *open = true;
        } else {
            kept.push_str(rest);
            break;
        }
    }
    kept
}

pub(super) fn has_content(text: &str) -> bool {
    let mut open = false;
    text.lines()
        .any(|line| !uncommented(line, &mut open).trim().is_empty())
}

/// One line per way `body` fails the template; empty when it follows it.
///
/// The body is never echoed: it may carry something private.
#[must_use]
pub fn check_body(body: &str) -> Vec<String> {
    let mut seen = [false; 4];
    let mut content = [0_usize; 4];
    let (mut ticked, mut unticked) = (0_usize, 0_usize);
    let mut section: Option<usize> = None;
    let (mut fenced, mut open) = (false, false);
    for line in body.lines() {
        if is_fence(line) {
            fenced = !fenced;
            if let Some(at) = section {
                content[at] += 1;
            }
            continue;
        }
        if !fenced && line.starts_with("## ") {
            let heading = line.trim_end();
            section = HEADINGS.iter().position(|known| *known == heading);
            if let Some(at) = section {
                seen[at] = true;
            }
            continue;
        }
        let Some(at) = section else { continue };
        if fenced {
            if !line.trim().is_empty() {
                content[at] += 1;
            }
            continue;
        }
        let rest = uncommented(line, &mut open);
        if rest.trim().is_empty() {
            continue;
        }
        content[at] += 1;
        if at == 3 {
            let item = rest.trim_start();
            let item = item
                .strip_prefix(['-', '*'])
                .and_then(|r| r.strip_prefix(' '));
            match item {
                Some(r) if r.starts_with("[x]") || r.starts_with("[X]") => ticked += 1,
                Some(r) if r.starts_with("[]") || r.starts_with("[ ]") => unticked += 1,
                _ => {}
            }
        }
    }
    let mut problems = Vec::new();
    for (at, heading) in HEADINGS.iter().enumerate() {
        if !seen[at] {
            problems.push(format!("missing heading: {heading}"));
        } else if at == 3 {
            if unticked > 0 {
                problems.push(format!(
                    "{heading} has {unticked} unticked item(s): tick every box or say why in the section"
                ));
            } else if ticked < 3 {
                problems.push(format!(
                    "{heading} has {ticked} ticked item(s), the template has 3"
                ));
            }
        } else if content[at] == 0 {
            problems.push(format!(
                "empty section: {heading} has no line besides the template comment"
            ));
        }
    }
    problems
}
