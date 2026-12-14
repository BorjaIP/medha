use crate::loop_contract;

use super::report::{Diag, Kind};

pub(super) fn diags(text: &str, file: &str) -> Vec<Diag> {
    let Some(kpi) = loop_contract::declare(text) else {
        return Vec::new();
    };
    let mut enforced = 0;
    let mut wish = 0;
    let mut diags = Vec::new();
    for boundary in &kpi.boundaries {
        if boundary.enforcement.is_empty() {
            diags.push(finding(
                file,
                boundary.line,
                loop_contract::ENFORCEMENT_HELP,
                Kind::Error,
            ));
        } else if boundary.enforcement == loop_contract::WISH {
            wish += 1;
        } else if loop_contract::is_enforcement(&boundary.enforcement) {
            enforced += 1;
        } else {
            diags.push(finding(
                file,
                boundary.line,
                &loop_contract::enforcement_error(&boundary.enforcement),
                Kind::Error,
            ));
        }
    }
    if !kpi.boundaries.is_empty() {
        diags.push(finding(
            file,
            0,
            &format!("{enforced} enforced, {wish} wish"),
            Kind::Note,
        ));
    }
    diags
}

fn finding(file: &str, line: usize, message: &str, kind: Kind) -> Diag {
    Diag {
        file: file.to_owned(),
        finding: (line, message.to_owned(), kind),
    }
}
