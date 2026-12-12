pub(super) fn digits(text: &str) -> bool {
    !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit())
}

pub(super) fn is_number(text: &str) -> bool {
    let rest = text
        .strip_prefix('+')
        .or_else(|| text.strip_prefix('-'))
        .unwrap_or(text);
    let (mantissa, exponent) = match rest.split_once(['e', 'E']) {
        Some(pair) => pair,
        None => (rest, ""),
    };
    if mantissa.len() != rest.len() {
        let exponent = exponent
            .strip_prefix('+')
            .or_else(|| exponent.strip_prefix('-'))
            .unwrap_or(exponent);
        if !digits(exponent) {
            return false;
        }
    }
    match mantissa.split_once('.') {
        Some((whole, fraction)) => {
            (whole.is_empty() || digits(whole))
                && digits(fraction)
                && !(whole.is_empty() && fraction.is_empty())
        }
        None => digits(mantissa),
    }
}

pub(super) fn number(text: &str) -> f64 {
    text.parse::<f64>().unwrap_or(0.0)
}

pub(super) fn whole(value: f64) -> String {
    format!("{value:.0}")
}

fn g10(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let exponent = value.abs().log10().floor() as i32;
    if !(-4..10).contains(&exponent) {
        let text = format!("{value:.9e}");
        let (mantissa, power) = text.split_once('e').unwrap_or((text.as_str(), "0"));
        let mantissa = mantissa.trim_end_matches('0').trim_end_matches('.');
        let power = power.parse::<i32>().unwrap_or(0);
        return format!(
            "{mantissa}e{}{:02}",
            if power < 0 { "-" } else { "+" },
            power.abs()
        );
    }
    let decimals = usize::try_from(9 - exponent).unwrap_or(0);
    let text = format!("{value:.decimals$}");
    if text.contains('.') {
        text.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        text
    }
}

pub(super) fn delta_of(value: &str, previous: &str) -> String {
    if previous.is_empty() {
        return "unknown".to_owned();
    }
    let delta = number(value) - number(previous);
    let rendered = g10(delta);
    if delta > 0.0 {
        format!("+{rendered}")
    } else {
        rendered
    }
}

fn comment_start(text: &str) -> Option<usize> {
    let mut previous = '\0';
    for (at, c) in text.char_indices() {
        if c == '#' && (at == 0 || previous == ' ' || previous == '\t') {
            return Some(at);
        }
        previous = c;
    }
    None
}

pub(super) fn scalar(raw: &str) -> Result<String, String> {
    let text = raw.trim_start_matches([' ', '\t']);
    let quote = text.chars().next().filter(|c| matches!(c, '"' | '\''));
    let Some(quote) = quote else {
        let value = comment_start(text).map_or(text, |at| &text[..at]);
        return Ok(value.trim_end_matches([' ', '\t']).to_owned());
    };
    let mut out = String::new();
    let mut rest = String::new();
    let mut iter = text.char_indices().skip(1);
    while let Some((at, c)) = iter.next() {
        if quote == '"' {
            if c == '\\' {
                match iter.next() {
                    Some((_, next)) => match next {
                        '"' => out.push('"'),
                        '\\' => out.push('\\'),
                        other => {
                            out.push('\\');
                            out.push(other);
                        }
                    },
                    None => return Err("unterminated quote".to_owned()),
                }
                continue;
            }
            if c == '"' {
                rest = text[at + 1..].to_owned();
                break;
            }
            out.push(c);
        } else {
            if c == '\'' {
                if text[at..].chars().nth(1) == Some('\'') {
                    out.push('\'');
                    iter.next();
                    continue;
                }
                rest = text[at + 1..].to_owned();
                break;
            }
            out.push(c);
        }
    }
    if rest.is_empty() && !text.ends_with(quote) {
        return Err("unterminated quote".to_owned());
    }
    let after = rest.trim_start_matches([' ', '\t']);
    if !after.is_empty() && !after.starts_with('#') {
        return Err("text after the closing quote".to_owned());
    }
    Ok(out)
}

pub(super) fn split_kpi(value: &str) -> Result<(String, String), String> {
    let tail = "kpi: must end in --direction up|down|none";
    let Some(at) = value.rfind("--direction") else {
        return Err(tail.to_owned());
    };
    let before = &value[..at];
    let command = before.trim_end_matches([' ', '\t']);
    if command.len() == before.len() || command.is_empty() {
        if before.is_empty() || command.is_empty() {
            return Err("kpi: no command before --direction".to_owned());
        }
        return Err(tail.to_owned());
    }
    let after = &value[at + "--direction".len()..];
    let word = after.trim_start_matches([' ', '\t']);
    if word.len() == after.len() || word.is_empty() || word.contains([' ', '\t']) {
        return Err(tail.to_owned());
    }
    if !matches!(word, "up" | "down" | "none") {
        return Err(format!("kpi: --direction {word} is not up|down|none"));
    }
    Ok((command.to_owned(), word.to_owned()))
}

pub(super) fn check_gates(value: &str) -> Result<(), String> {
    if !(value.starts_with('[') && value.ends_with(']')) {
        return Err("gates: expected a list like [plan, review]".to_owned());
    }
    for item in value[1..value.len() - 1].split(',') {
        let gate = item.trim_matches([' ', '\t']);
        if !matches!(gate, "plan" | "review") {
            return Err(format!("gates: unknown gate \"{gate}\""));
        }
    }
    Ok(())
}
