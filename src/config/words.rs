pub(super) fn split(command: &str) -> Option<(&str, Vec<String>)> {
    let mut chars = command.char_indices().peekable();
    let mut words = Vec::new();
    let mut word = String::new();
    let mut started = false;
    let mut quote = None;
    let mut end = 0;
    while let Some((at, ch)) = chars.next() {
        if quote.is_none() && ch.is_whitespace() {
            if started {
                words.push(std::mem::take(&mut word));
                started = false;
            }
            continue;
        }
        if !started && ch == '#' {
            break;
        }
        started = true;
        end = at + ch.len_utf8();
        match (quote, ch) {
            (None, '\'' | '"') => quote = Some(ch),
            (Some(q), _) if q == ch => quote = None,
            (None | Some('"'), '\\') => {
                if let Some((i, next)) = chars.next_if(|&(_, c)| match quote {
                    None => c == ' ',
                    _ => matches!(c, '"' | '\\' | '$'),
                }) {
                    word.push(next);
                    end = i + next.len_utf8();
                } else {
                    word.push(ch);
                }
            }
            _ => word.push(ch),
        }
    }
    if started {
        words.push(word);
    }
    quote.is_none().then_some((&command[..end], words))
}
