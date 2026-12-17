use std::borrow::Cow;

use super::builder::Builder;
use super::{Effect, Options};
use crate::tags;

pub(super) struct XmlAttribute<'a> {
    pub(super) name: &'a str,
    raw: &'a str,
}

impl XmlAttribute<'_> {
    pub(super) fn value(&self) -> Cow<'_, str> {
        unescape(self.raw)
    }
}

/// Reads the effects of a `.ffx.xml`'s text, in file order.
///
/// An effect the engine would drop is not returned; at the first error the engine stops the file and the effects before
/// it stand. A `domain="cinematics"` effect read with [`Options::cinematics_allowed`] off is returned empty, and the
/// file's effects after it are lost.
pub fn read(text: &str, options: Options) -> Vec<Effect> {
    let mut builder = Builder::new(options);
    // Element names, which expat requires to match exactly.
    let mut open = Vec::new();
    let mut attributes = Vec::new();
    let mut at = 0;
    while at < text.len() {
        let Some(rel_lt) = text[at..].find('<') else {
            give_text(&mut builder, &text[at..], false);
            break;
        };
        let lt = at + rel_lt;
        give_text(&mut builder, &text[at..lt], false);
        let rest = &text[lt..];
        if let Some(next) = skip_markup(&mut builder, rest) {
            at = lt + next;
            continue;
        }
        let Some(close) = rest.find('>') else {
            break;
        };
        if !give_tag(&mut builder, &mut open, &mut attributes, &rest[1..close]) {
            break;
        }
        at = lt + close + 1;
    }
    builder.done()
}

fn trimmed_end(text: &str) -> &str {
    let b = text.as_bytes();
    let mut end = b.len();
    while end > 0 && tags::space(b[end - 1]) {
        end -= 1;
    }
    &text[..end]
}

fn parse_start<'a>(tag: &'a str, attributes: &mut Vec<XmlAttribute<'a>>) -> Option<&'a str> {
    attributes.clear();
    let b = tag.as_bytes();
    let mut at = 0;
    while at < b.len() && !tags::space(b[at]) {
        at += 1;
    }
    let name = &tag[..at];
    if name.is_empty() {
        return None;
    }
    loop {
        while at < b.len() && tags::space(b[at]) {
            at += 1;
        }
        if at >= b.len() {
            return Some(name);
        }
        let equals = at + tag[at..].find('=')?;
        let key = trimmed_end(&tag[at..equals]);
        at = equals + 1;
        while at < b.len() && tags::space(b[at]) {
            at += 1;
        }
        if key.is_empty() || at >= b.len() || (b[at] != b'"' && b[at] != b'\'') {
            return None;
        }
        let quote = b[at] as char;
        let end = at + 1 + tag[at + 1..].find(quote)?;
        attributes.push(XmlAttribute {
            name: key,
            raw: &tag[at + 1..end],
        });
        at = end + 1;
    }
}

fn unescape(text: &str) -> Cow<'_, str> {
    if text.contains('&') {
        Cow::Owned(tags::unescape(text))
    } else {
        Cow::Borrowed(text)
    }
}

/// Character data in the chunks expat hands `OnCharacterData` (0x00469BA0, through `CharacterDataHandler` 0x00469CA0):
/// a line at a time, and outside a CDATA section each entity reference a chunk of its own, its letter. A CDATA
/// section's text is as written. CRLF produces an empty chunk between its two separators, which the builder ignores.
fn give_text(builder: &mut Builder, text: &str, cdata: bool) {
    for mut line in text.split_terminator(['\r', '\n']) {
        let entity = |line: &str| {
            let amp = line.find('&').filter(|_| !cdata)?;
            Some((amp, amp + line[amp..].find(';')? + 1))
        };
        while let Some((amp, end)) = entity(line) {
            builder.text(&line[..amp]);
            builder.text(&unescape(&line[amp..end]));
            line = &line[end..];
        }
        builder.text(line);
    }
}

fn skip_markup(builder: &mut Builder, rest: &str) -> Option<usize> {
    let past = |opener: &str, closer: &str| {
        rest[opener.len()..]
            .find(closer)
            .map_or(rest.len(), |end| opener.len() + end + closer.len())
    };
    if rest.starts_with("<!--") {
        return Some(past("<!--", "-->"));
    }
    if rest.starts_with("<?") {
        return Some(past("<?", "?>"));
    }
    if rest.starts_with("<![CDATA[") {
        let Some(end) = rest.find("]]>") else {
            return Some(rest.len());
        };
        give_text(builder, &rest[9..end], true);
        return Some(end + 3);
    }
    if rest.starts_with("<!") {
        return Some(past("<!", ">"));
    }
    None
}

fn give_tag<'a>(
    builder: &mut Builder,
    open: &mut Vec<&'a str>,
    attributes: &mut Vec<XmlAttribute<'a>>,
    mut tag: &'a str,
) -> bool {
    if let Some(after_slash) = tag.strip_prefix('/') {
        let name = trimmed_end(after_slash);
        if open.last().copied() != Some(name) {
            return false;
        }
        open.pop();
        builder.end(name);
        return true;
    }
    let self_closing = tag.ends_with('/');
    if self_closing {
        tag = &tag[..tag.len() - 1];
    }
    let Some(name) = parse_start(tag, attributes) else {
        return false;
    };
    builder.start(name, attributes);
    if self_closing {
        builder.end(name);
    } else {
        open.push(name);
    }
    true
}
