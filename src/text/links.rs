//! Finding links in message text.

/// Splits text into alternating (plain, url) fragments.
pub fn parse_urls(body: &str) -> Vec<(&str, bool)>
{
    let mut parts = Vec::new();
    let mut remaining = body;

    // Check both schemes in one forward scan. Searching the entire remainder
    // separately for an absent scheme makes dense link messages quadratic.
    while let Some(start) = remaining.as_bytes().iter().enumerate().find_map(|(index, byte)| {
        if !matches!(byte, b'h' | b'H') { return None; }
        let tail = &remaining.as_bytes()[index..];
        (tail.get(..7).is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"http://"))
            || tail.get(..8).is_some_and(|prefix| prefix.eq_ignore_ascii_case(b"https://"))).then_some(index)
    })
    {
        if start > 0
        {
            parts.push((&remaining[..start], false));
        }

        let url_text = &remaining[start..];
        // Angle brackets and double quotes delimit URLs in prose; they are
        // not part of a raw URI. Keep valid URL punctuation and percent escapes.
        let end = url_text.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"')).unwrap_or(url_text.len());

        parts.push((&remaining[start..start + end], true));
        remaining = &remaining[start + end..];
    }

    if !remaining.is_empty()
    {
        parts.push((remaining, false));
    }

    return parts;
}
