/// Whether `text` is a URL for ED-17's paste rule: one word (no spaces or
/// control characters, no `<` or `>`) starting with `http://`, `https://`
/// or `ftp://` and something after it, or `mailto:` and an address.
/// Letter case in the scheme doesn't matter.
pub fn is_url(text: &str) -> bool {
    if text.is_empty()
        || text
            .chars()
            .any(|c| c.is_whitespace() || c.is_control() || c == '<' || c == '>')
    {
        return false;
    }
    let lower = text.to_ascii_lowercase();
    ["http://", "https://", "ftp://"]
        .iter()
        .any(|s| lower.starts_with(s) && lower.len() > s.len())
        || lower
            .strip_prefix("mailto:")
            .is_some_and(|rest| rest.contains('@') && !rest.starts_with('@'))
}

/// Whether every `[` in `text` is closed by a `]` after it (escaped ones
/// don't count): link text can hold balanced brackets only.
fn brackets_balance(text: &str) -> bool {
    let mut depth = 0i32;
    let mut escaped = false;
    for c in text.chars() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '[' => depth += 1,
            ']' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0
}

/// The Markdown a paste of `pasted` over the selected text `selected`
/// makes, when it is a link (ED-17): `[selected](url)`, when `pasted`
/// (spaces around it ignored) is a URL and `selected` is text on one line
/// that isn't a URL itself. Spaces at the selection's ends stay outside the
/// brackets. A URL with unbalanced parentheses goes in angle brackets, so
/// the link still ends where it should. `None`: paste the text as it is.
pub fn paste_link(selected: &str, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    let text = selected.trim();
    if text.is_empty()
        || selected.contains(['\n', '\r', '\u{2029}'])
        || is_url(text)
        || !is_url(url)
        || !brackets_balance(text)
        || text.ends_with('\\')
    {
        return None;
    }
    let mut depth = 0i32;
    let balanced = url.chars().all(|c| {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ => {}
        }
        depth >= 0
    }) && depth == 0;
    let dest = if balanced {
        url.to_string()
    } else {
        format!("<{url}>")
    };
    let lead = &selected[..selected.len() - selected.trim_start().len()];
    let trail = &selected[selected.trim_end().len()..];
    Some(format!("{lead}[{text}]({dest}){trail}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        for u in [
            "https://example.com",
            "http://x.org/a?b=c#d",
            "HTTPS://EXAMPLE.COM",
            "ftp://files.example.com/a",
            "mailto:ben@example.com",
            "https://en.wikipedia.org/wiki/Rust_(programming_language)",
        ] {
            assert!(is_url(u), "{u}");
        }
        for u in [
            "",
            "https://",
            "example.com",
            "www.example.com",
            "https://a b",
            "see https://x.org",
            "mailto:",
            "mailto:@x",
            "javascript:alert(1)",
            "https://x.org/<b>",
            "file:///etc/passwd",
        ] {
            assert!(!is_url(u), "{u}");
        }
    }

    #[test]
    fn a_url_pasted_over_text_makes_a_link() {
        assert_eq!(
            paste_link("docs", "https://example.com").as_deref(),
            Some("[docs](https://example.com)")
        );
        assert_eq!(
            paste_link("docs", "  https://example.com\n").as_deref(),
            Some("[docs](https://example.com)")
        );
        assert_eq!(
            paste_link(" docs ", "https://x.org").as_deref(),
            Some(" [docs](https://x.org) ")
        );
        assert_eq!(
            paste_link("Rust", "https://en.wikipedia.org/wiki/Rust_(lang)").as_deref(),
            Some("[Rust](https://en.wikipedia.org/wiki/Rust_(lang))")
        );
        assert_eq!(
            paste_link("odd", "https://x.org/a)b").as_deref(),
            Some("[odd](<https://x.org/a)b>)")
        );
    }

    #[test]
    fn other_pastes_are_verbatim() {
        assert_eq!(paste_link("", "https://x.org"), None);
        assert_eq!(paste_link("   ", "https://x.org"), None);
        assert_eq!(paste_link("docs", "plain words"), None);
        assert_eq!(paste_link("two\nlines", "https://x.org"), None);
        assert_eq!(paste_link("https://old.org", "https://x.org"), None);
        assert_eq!(paste_link("docs", "https://x.org and more"), None);
        // Brackets that would break the link.
        assert_eq!(paste_link("see [x", "https://x.org"), None);
        assert_eq!(paste_link("a] b", "https://x.org"), None);
        assert_eq!(paste_link("end\\", "https://x.org"), None);
        assert_eq!(
            paste_link("a [b] c", "https://x.org").as_deref(),
            Some("[a [b] c](https://x.org)")
        );
    }
}
