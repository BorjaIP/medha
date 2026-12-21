pub(crate) fn parse(text: &str) -> Option<u64> {
    let (whole, fraction) = match text.split_once('.') {
        None => (text, ""),
        Some((whole, fraction)) if fraction.len() <= 2 && super::digits(fraction) => {
            (whole, fraction)
        }
        _ => return None,
    };
    if !super::digits(whole) {
        return None;
    }
    let cents = format!("{fraction:0<2}").parse().ok()?;
    whole
        .parse::<u64>()
        .ok()?
        .checked_mul(100)?
        .checked_add(cents)
}

pub(crate) fn cap(value: &str) -> Option<u64> {
    parse(value).filter(|cents| *cents <= 1_000_000)
}

pub(crate) fn amount(cents: u64) -> String {
    format!("{}.{:02}", cents / 100, cents % 100)
}

pub(crate) fn detail(used: Option<u64>, cap: u64) -> String {
    let spent = used.map_or_else(|| "unknown".to_owned(), |n| format!("${}", amount(n)));
    format!("{spent}/${}", amount(cap))
}
