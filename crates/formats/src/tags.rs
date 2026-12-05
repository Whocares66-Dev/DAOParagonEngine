//! The toolset's XML files read a tag at a time, as DAOLib reads them (`src/dao/core/XmlTags.h` at daa5266): the
//! material objects ([`crate::mao`]) and the rooms' animation trees ([`crate::anb`]). They are tools' output, flat
//! and regular, so this reads tags and their quoted attributes rather than XML in general: XML's five named entities
//! in a value and no other, no CDATA, a comment skipped whole even where it holds tags, `<?...?>` and `<!...>` left
//! out. And a number read as the C++ library's `from_chars` reads one, which DAOLib reads the files' numbers with.
//!
//! The exe reads these files with an XML reader of its own (a material object through
//! `Graphics::MaterialObjectBuilderXML2`, 0x00507FE0 to 0x00508C07, filing elements at their closing tags); on the
//! game's files the two agree, by DAOLib's reading of 2,632 materials.

/// The white space between a tag's parts: space, tab, line feed and carriage return.
pub(crate) fn space(c: u8) -> bool {
    matches!(c, b' ' | b'\t' | b'\n' | b'\r')
}

/// Text with XML's five named entities replaced by their letters; any other `&` kept.
pub(crate) fn unescape(text: &str) -> String {
    const ENTITIES: [(&str, char); 5] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
    ];
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        match ENTITIES.iter().find(|(entity, _)| rest.starts_with(entity)) {
            Some((entity, letter)) => {
                out.push(*letter);
                rest = &rest[entity.len()..];
            }
            None => {
                out.push(c);
                rest = &rest[c.len_utf8()..];
            }
        }
    }
    out
}

/// A tag's element: its text up to the first white space or slash.
pub(crate) fn element_of(tag: &str) -> &str {
    let end = tag.bytes().position(|c| space(c) || c == b'/').unwrap_or(tag.len());
    &tag[..end]
}

/// Each tag's text between its `<` and `>`, in order: an element's opening (ending in `/` where it closes itself) or
/// its closing (starting with `/`). A comment is skipped to its `-->`; a tag starting `?` or `!` is left out. The walk
/// stops at a comment or a tag with no end.
pub(crate) fn tags(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(found) = text.get(from..).and_then(|rest| rest.find('<')) {
        let open = from + found;
        let after = &text[open + 1..];
        if after.starts_with("!--") {
            let Some(comment) = text[open..].find("-->") else { break };
            from = open + comment + 1;
            continue;
        }
        let Some(close) = after.find('>') else { break };
        let tag = &after[..close];
        if !tag.starts_with('?') && !tag.starts_with('!') {
            out.push(tag);
        }
        from = open + 1 + close + 1;
    }
    out
}

/// The value of `name="..."` in a tag's text, as DAOLib's `xml::Attribute` finds it: the first place the name stands
/// whole after white space, then `=` with white space allowed about it, then a value in either quote; its entities
/// replaced. None where there is none. The name is matched as written.
pub(crate) fn attribute(tag: &str, name: &str) -> Option<String> {
    let b = tag.as_bytes();
    let skip = |mut p: usize| {
        while p < b.len() && space(b[p]) {
            p += 1;
        }
        p
    };
    let mut at = 0;
    while let Some(found) = tag.get(at..).and_then(|rest| rest.find(name)) {
        at += found;
        let starts = at > 0 && space(b[at - 1]);
        let mut p = skip(at + name.len());
        if starts && b.get(p) == Some(&b'=') {
            p = skip(p + 1);
            if let Some(&quote) = b.get(p).filter(|&&q| q == b'"' || q == b'\'')
                && let Some(end) = tag[p + 1..].find(quote as char)
            {
                return Some(unescape(&tag[p + 1..p + 1 + end]));
            }
        }
        at += name.len().max(1);
    }
    None
}

/// The longest start of `text` that `from_chars` reads as a float (general format): an optional `-`; then `inf`,
/// `infinity` or `nan` in any case (a `nan` may carry a parenthesised run of letters, digits and underscores), or
/// digits with at most one point among them, at least one digit, then an exponent where `e` or `E` is followed by
/// digits (with an optional sign). No white space before it, no `+`.
fn float_prefix(text: &str) -> Option<&str> {
    let b = text.as_bytes();
    let mut p = usize::from(b.first() == Some(&b'-'));
    let lower: String = text[p..].chars().take(8).collect::<String>().to_ascii_lowercase();
    if lower.starts_with("infinity") {
        return Some(&text[..p + 8]);
    }
    if lower.starts_with("inf") {
        return Some(&text[..p + 3]);
    }
    if lower.starts_with("nan") {
        let mut end = p + 3;
        if b.get(end) == Some(&b'(') {
            let inside = b[end + 1..]
                .iter()
                .position(|c| !(c.is_ascii_alphanumeric() || *c == b'_'));
            if let Some(n) = inside
                && b.get(end + 1 + n) == Some(&b')')
            {
                end += n + 2;
            }
        }
        return Some(&text[..end]);
    }
    let digits = |p: usize| b[p..].iter().take_while(|c| c.is_ascii_digit()).count();
    let whole = digits(p);
    p += whole;
    let mut fraction = 0;
    if b.get(p) == Some(&b'.') {
        fraction = digits(p + 1);
        p += 1 + fraction;
    }
    if whole + fraction == 0 {
        return None;
    }
    if matches!(b.get(p), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(b.get(p + 1), Some(b'+' | b'-')));
        let exponent = digits(p + 1 + sign);
        if exponent > 0 {
            p += 1 + sign + exponent;
        }
    }
    Some(&text[..p])
}

/// A float read from the start of `text` as `from_chars` reads one: the value and the bytes it took. None where there
/// is no number there, or it is out of a float's range (too great to be finite, or a number not zero that rounds to
/// zero), which `from_chars` answers `result_out_of_range` for.
pub(crate) fn from_chars(text: &str) -> Option<(f32, usize)> {
    let number = float_prefix(text)?;
    let lower = number.to_ascii_lowercase();
    let named = lower.contains("inf") || lower.contains("nan");
    let sign = if number.starts_with('-') { -1.0 } else { 1.0 };
    // The named values are made here: from_chars takes a NaN's parenthesised payload, which Rust's parse does not.
    let value = if lower.trim_start_matches('-').starts_with("nan") {
        sign * f32::NAN
    } else if named {
        sign * f32::INFINITY
    } else {
        number.parse::<f32>().ok()?
    };
    let mantissa = lower.split('e').next().unwrap_or_default();
    let not_zero = mantissa.bytes().any(|c| (b'1'..=b'9').contains(&c));
    if !named && (value.is_infinite() || (value == 0.0 && not_zero)) {
        return None;
    }
    Some((value, number.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A tag shall be given with its text between `<` and `>`; a comment shall be skipped whole even where it holds a
    /// tag, and a declaration left out; a tag with no end shall end the walk.
    #[test]
    fn tags_are_walked_past_comments_and_declarations() {
        let text = "<?xml v?><!-- <Hidden/> --><A x='1'><B/></A><C";
        assert_eq!(tags(text), vec!["A x='1'", "B/", "/A"]);
        assert_eq!(element_of("B/"), "B");
        assert_eq!(element_of("Texture\tName='a'"), "Texture");
    }

    /// An attribute shall be found by its whole name after white space, either quote and white space about `=`
    /// allowed, and its five named entities replaced; a name inside another's shall not count.
    #[test]
    fn an_attribute_is_found_by_its_whole_name() {
        let tag = "AnimationNode Name = 'a&amp;b' Animation=\"x.ani\"";
        assert_eq!(attribute(tag, "Name").as_deref(), Some("a&b"));
        assert_eq!(attribute(tag, "Animation").as_deref(), Some("x.ani"));
        assert_eq!(attribute("AnimationNode Speed=1", "Speed"), None);
        assert_eq!(attribute("A NoName='x'", "Name"), None);
        assert_eq!(unescape("&lt;&gt;&quot;&apos;&nbsp;"), "<>\"'&nbsp;");
    }

    /// A number shall be read from the text's start as from_chars reads it: the longest number there, an exponent
    /// only with its digits, no leading `+` or white space; nothing where there is none or it is out of range.
    #[test]
    fn a_number_is_read_as_from_chars_reads_it() {
        assert_eq!(from_chars("1.5 2"), Some((1.5, 3)));
        assert_eq!(from_chars("-.25x"), Some((-0.25, 4)));
        assert_eq!(from_chars("3.e"), Some((3.0, 2)));
        assert_eq!(from_chars("2e-1,"), Some((0.2, 4)));
        assert_eq!(from_chars("INF"), Some((f32::INFINITY, 3)));
        assert!(from_chars("nan(ind)").is_some_and(|(v, n)| v.is_nan() && n == 8));
        assert_eq!(from_chars("+1"), None);
        assert_eq!(from_chars(" 1"), None);
        assert_eq!(from_chars("."), None);
        assert_eq!(from_chars("1e99"), None);
        assert_eq!(from_chars("1e-99"), None);
        assert_eq!(from_chars("0e-99"), Some((0.0, 5)));
    }
}
