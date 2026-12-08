//! Safe subset of notification body markup (freedesktop `body-markup`).
//!
//! Supported: `<b>`/`<strong>`, `<i>`/`<em>`, `<u>`, `<a href="…">` and
//! `<br>`, plus the standard XML entities. Every other tag is stripped
//! (its text is kept), a malformed `<` stays literal text, and link URLs
//! are restricted to `http:`, `https:` and `mailto:` so a notification
//! can never smuggle a `javascript:` (or similar) target into the shell.

use super::types::TextSegment;

#[derive(Default)]
struct Style {
    bold: u32,
    italic: u32,
    underline: u32,
    link: Option<String>,
}

impl Style {
    fn segment(&self, text: String) -> TextSegment {
        TextSegment {
            text,
            bold: self.bold > 0,
            italic: self.italic > 0,
            underline: self.underline > 0,
            link: self.link.clone(),
        }
    }
}

/// Whether `href` is a safe link target for a notification body.
pub(crate) fn safe_href(href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty()
        || href.len() > 2048
        || href.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        return None;
    }
    let lower = href.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"]
        .iter()
        .any(|scheme| lower.starts_with(scheme))
    {
        Some(href.to_owned())
    } else {
        None
    }
}

fn decode_entity(entity: &str) -> Option<char> {
    Some(match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" | "#39" => '\'',
        "nbsp" => '\u{00a0}',
        _ => {
            let number = match entity.strip_prefix("#x") {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => entity.strip_prefix('#')?.parse::<u32>().ok()?,
            };
            char::from_u32(number)?
        }
    })
}

/// Parse `input` into styled segments. Adjacent segments with identical
/// styling are merged and empty segments dropped.
pub(crate) fn parse(input: &str) -> Vec<TextSegment> {
    let mut segments: Vec<TextSegment> = Vec::new();
    let mut style = Style::default();
    let mut link_stack: Vec<Option<String>> = Vec::new();
    let mut current = String::new();

    macro_rules! flush {
        () => {
            if !current.is_empty() {
                let segment = style.segment(std::mem::take(&mut current));
                match segments.last_mut() {
                    Some(last)
                        if last.bold == segment.bold
                            && last.italic == segment.italic
                            && last.underline == segment.underline
                            && last.link == segment.link =>
                    {
                        last.text.push_str(&segment.text);
                    }
                    _ => segments.push(segment),
                }
            }
        };
    }

    let chars: Vec<char> = input.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            '<' => {
                // Find the closing '>' without crossing another '<'.
                let mut j = i + 1;
                while j < chars.len() && chars[j] != '>' && chars[j] != '<' && j - i <= 256 {
                    j += 1;
                }
                if j >= chars.len() || chars[j] != '>' {
                    current.push('<');
                    i += 1;
                    continue;
                }
                let tag: String = chars[i + 1..j].iter().collect();
                let tag = tag.trim();
                let (closing, rest) = match tag.strip_prefix('/') {
                    Some(rest) => (true, rest.trim_start()),
                    None => (false, tag),
                };
                let name_end = rest
                    .find(|c: char| !c.is_ascii_alphanumeric())
                    .unwrap_or(rest.len());
                let name = &rest[..name_end];
                let attrs = &rest[name_end..];
                match (name.to_ascii_lowercase().as_str(), closing) {
                    ("b" | "strong", false) => {
                        flush!();
                        style.bold += 1;
                    }
                    ("b" | "strong", true) => {
                        flush!();
                        style.bold = style.bold.saturating_sub(1);
                    }
                    ("i" | "em", false) => {
                        flush!();
                        style.italic += 1;
                    }
                    ("i" | "em", true) => {
                        flush!();
                        style.italic = style.italic.saturating_sub(1);
                    }
                    ("u", false) => {
                        flush!();
                        style.underline += 1;
                    }
                    ("u", true) => {
                        flush!();
                        style.underline = style.underline.saturating_sub(1);
                    }
                    ("a", false) => {
                        flush!();
                        link_stack.push(style.link.clone());
                        style.link = extract_href(attrs).and_then(|href| safe_href(&href));
                    }
                    ("a", true) => {
                        flush!();
                        style.link = link_stack.pop().unwrap_or(None);
                    }
                    ("br", false) => current.push('\n'),
                    _ => {} // Unknown tags are stripped; their text remains.
                }
                i = j + 1;
            }
            '&' => {
                let mut j = i + 1;
                while j < chars.len()
                    && chars[j] != ';'
                    && chars[j] != '&'
                    && chars[j] != '<'
                    && j - i <= 16
                {
                    j += 1;
                }
                if j < chars.len() && chars[j] == ';' {
                    let entity: String = chars[i + 1..j].iter().collect();
                    match decode_entity(&entity) {
                        Some(decoded) => current.push(decoded),
                        None => current.push_str(&chars[i..=j].iter().collect::<String>()),
                    }
                    i = j + 1;
                } else {
                    current.push('&');
                    i += 1;
                }
            }
            c => {
                current.push(c);
                i += 1;
            }
        }
    }
    flush!();
    segments
}

fn extract_href(attrs: &str) -> Option<String> {
    let mut rest = attrs.trim_start();
    while !rest.is_empty() {
        let eq = rest.find(|c: char| !c.is_ascii_alphabetic() && c != '-')?;
        let name = &rest[..eq];
        let after = rest[eq..].trim_start();
        let Some(after) = after.strip_prefix('=') else {
            rest = after;
            continue;
        };
        let after = after.trim_start();
        let (value, consumed) = match after.chars().next()? {
            '"' | '\'' => {
                let quote = after.chars().next()?;
                let end = after[1..].find(quote)? + 1;
                (&after[1..end], end + 1)
            }
            _ => {
                let end = after
                    .find(|c: char| c.is_whitespace())
                    .unwrap_or(after.len());
                (&after[..end], end)
            }
        };
        if name.eq_ignore_ascii_case("href") {
            return Some(value.to_owned());
        }
        rest = after[consumed..].trim_start();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(segments: &[TextSegment]) -> Vec<&str> {
        segments.iter().map(|s| s.text.as_str()).collect()
    }

    #[test]
    fn markup_becomes_bold_italic_underline_and_links() {
        let segments = parse(
            "Hi <b>bold <i>both</i></b> <u>under</u> <a href=\"https://example.com\">site</a>",
        );
        assert_eq!(
            texts(&segments),
            ["Hi ", "bold ", "both", " ", "under", " ", "site"]
        );
        assert!(segments[1].bold && !segments[1].italic);
        assert!(segments[2].bold && segments[2].italic);
        assert!(segments[4].underline);
        assert_eq!(segments[6].link.as_deref(), Some("https://example.com"));
    }

    #[test]
    fn unsupported_and_malicious_markup_is_stripped_safely() {
        let segments = parse(
            "<script>alert(1)</script> <a href=\"javascript:alert(1)\">click</a> \
             <a href='HTTPS://EXAMPLE.COM/x y'>spaced</a> <font color=\"red\">red</font>",
        );
        assert_eq!(texts(&segments), ["alert(1) click spaced red"]);
        assert!(segments.iter().all(|s| s.link.is_none()));
        // Merged into one plain segment: unmatched/unknown tags never leak.
        assert_eq!(segments.len(), 1);
    }

    #[test]
    fn entities_decode_and_malformed_tags_stay_literal() {
        let segments = parse("a &amp; b &lt; c &#65; &#x42; &unknown; 1 < 2 and <b unfinished");
        assert_eq!(
            texts(&segments),
            ["a & b < c A B &unknown; 1 < 2 and <b unfinished"]
        );
    }

    #[test]
    fn line_breaks_and_unclosed_styles_do_not_panic() {
        let segments = parse("<b>one<br>two <a href=\"mailto:a@b.c\">mail");
        assert_eq!(texts(&segments), ["one\ntwo ", "mail"]);
        assert!(segments[0].bold);
        assert_eq!(segments[1].link.as_deref(), Some("mailto:a@b.c"));
        assert!(parse("").is_empty());
        assert!(parse("</b></a>plain").iter().all(|s| !s.bold));
    }

    #[test]
    fn href_extraction_tolerates_quotes_and_attribute_order() {
        assert_eq!(
            extract_href(" class=\"x\" href='https://a.b/c' target=\"_blank\"").as_deref(),
            Some("https://a.b/c")
        );
        assert_eq!(
            extract_href("href=https://a.b/c").as_deref(),
            Some("https://a.b/c")
        );
        assert_eq!(extract_href("title=\"no link\""), None);
        assert_eq!(safe_href("mailto:a@b.c").as_deref(), Some("mailto:a@b.c"));
        assert_eq!(safe_href("file:///etc/passwd"), None);
    }
}
