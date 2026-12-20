//! Menu mnemonics, independent of platform key codes.

pub fn split_mnemonic(title: &str) -> (String, Option<usize>) {
    let mut clean = String::new();
    let mut key = None;
    let mut chars = title.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '&' {
            match chars.peek() {
                Some('&') => {
                    chars.next();
                    clean.push('&');
                }
                Some(_) if key.is_none() => key = Some(clean.chars().count()),
                _ => {}
            }
        } else {
            clean.push(c);
        }
    }
    (clean, key)
}

pub fn menu_for_key(titles: &[String], key: char) -> Option<usize> {
    titles.iter().position(|title| {
        let (clean, at) = split_mnemonic(title);
        at.and_then(|i| clean.chars().nth(i)).is_some_and(|c| c.eq_ignore_ascii_case(&key))
    })
}
