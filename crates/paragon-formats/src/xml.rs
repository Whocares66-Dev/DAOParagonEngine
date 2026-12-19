//! An XML document as the exe's TinyXML reads one (`TiXmlDocument::LoadFile` and `Parse`, linked into DAOrigins.exe for
//! the settings' AddIns.xml and offers.xml, `AddInsManager::LoadAddIns` 0x005FA760): elements with their attributes,
//! their text and their children, nothing else kept.
//!
//! TinyXML's rules, as the exe runs them (its defaults: white space condensed):
//! - the file's line ends are made `\n` first (`LoadFile`: CR LF and a lone CR alike), and a UTF-8 byte order mark is
//!   skipped;
//! - an element's text has its white space condensed (`ReadText` with trimming: leading and trailing white space gone,
//!   each run inside made one space) and its entities read; a text of white space alone is no node at all;
//! - a CDATA section is a text node of its own, kept as it stands (no entity read, no white space touched), even blank;
//! - an attribute's value is kept as it stands but for its entities;
//! - the entities are the five named ones and the numeric `&#...;` and `&#x...;`; any other `&` is kept;
//! - comments, the declaration and any other `<!...>` are read past and kept nowhere;
//! - a document that does not parse (an element not closed, a closing tag of another name, an attribute twice) is no
//!   document: `LoadFile` fails, and the exe's readers then read nothing of it.

/// An element: its name, its attributes in the file's order, and its children (elements and texts) in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Node>,
}

/// A child of an element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Node {
    Element(Element),
    /// A text, condensed, or a CDATA section's as it stands.
    Text(String),
}

impl Element {
    /// `TiXmlElement::Attribute(name)`: the value of the attribute of that name (matched exactly), none where there is
    /// none.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes.iter().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    /// `FirstChildElement(name)`: the first child element of that name (matched exactly).
    pub fn first_child_element<'a>(&'a self, name: &str) -> Option<&'a Self> {
        self.child_elements(name).next()
    }

    /// The child elements of that name, in order (`FirstChildElement` then `NextSiblingElement` with the name).
    pub fn child_elements<'a, 'n>(&'a self, name: &'n str) -> impl Iterator<Item = &'a Self> + use<'a, 'n> {
        self.children.iter().filter_map(move |c| match c {
            Node::Element(e) if e.name == name => Some(e),
            _ => None,
        })
    }

    /// `TiXmlElement::GetText`: the element's first child's text where that child is a text, none otherwise (no child,
    /// or an element first).
    pub fn text(&self) -> Option<&str> {
        match self.children.first() {
            Some(Node::Text(t)) => Some(t),
            _ => None,
        }
    }
}

/// How deep elements may nest. The game's XML files nest only a few levels deep; deeper nesting is rejected instead of
/// overflowing the stack.
const MAX_XML_DEPTH: usize = 128;

/// The document's first element (`TiXmlDocument::FirstChildElement`), none where the bytes do not parse as a document
/// (`LoadFile` false) or hold no element.
pub fn read(bytes: &[u8]) -> Option<Element> {
    let text = String::from_utf8_lossy(bytes);
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(&*text);
    // `LoadFile`: CR LF, and then a lone CR, made LF.
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut p = Parser { s: &text, at: 0 };
    let mut first = None;
    loop {
        p.skip_white();
        if p.at >= p.s.len() {
            break;
        }
        if !p.rest().starts_with('<') {
            // Text outside every element: the document's parse stops there (`Identify` gives no node).
            break;
        }
        if let Some(Node::Element(e)) = p.node(0)? {
            first = first.or(Some(e));
        }
    }
    first
}

/// `IsWhiteSpace`: `isspace` or a line end.
fn is_white(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\x0B' | '\x0C' | '\r')
}

/// A name's first character (`IsAlpha` or `_`) and the rest (`IsAlphaNum`, `_`, `-`, `.`, `:`).
fn name_start(c: char) -> bool {
    c.is_alphabetic() || c == '_'
}

fn name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ':')
}

struct Parser<'a> {
    s: &'a str,
    at: usize,
}

impl<'a> Parser<'a> {
    fn rest(&self) -> &'a str {
        &self.s[self.at..]
    }

    fn skip_white(&mut self) {
        let rest = self.rest();
        self.at += rest.len() - rest.trim_start_matches(is_white).len();
    }

    /// Past `token` where the text goes on with it.
    fn eat(&mut self, token: &str) -> bool {
        let found = self.rest().starts_with(token);
        if found {
            self.at += token.len();
        }
        found
    }

    /// Past the next `end`, none where there is none.
    fn past(&mut self, end: &str) -> Option<&'a str> {
        let start = self.at;
        let len = self.rest().find(end)?;
        self.at += len + end.len();
        Some(&self.s[start..start + len])
    }

    /// A node at a `<` (`TiXmlNode::Identify`, then its parse): an element, a CDATA text, or none for a comment, a
    /// declaration or another `<!`; an error where it does not parse.
    fn node(&mut self, depth: usize) -> Option<Option<Node>> {
        if self.eat("<?") {
            self.past("?>")?;
            Some(None)
        } else if self.eat("<!--") {
            self.past("-->")?;
            Some(None)
        } else if self.eat("<![CDATA[") {
            Some(Some(Node::Text(self.past("]]>")?.to_owned())))
        } else if self.eat("<!") {
            self.past(">")?;
            Some(None)
        } else if self.rest()[1..].starts_with(name_start) {
            self.at += 1;
            Some(Some(Node::Element(self.element(depth)?)))
        } else {
            None
        }
    }

    fn name(&mut self) -> Option<String> {
        let rest = self.rest();
        if !rest.starts_with(name_start) {
            return None;
        }
        let len = rest.len() - rest.trim_start_matches(name_char).len();
        self.at += len;
        Some(rest[..len].to_owned())
    }

    /// An element after its `<`: its name, attributes, and either `/>` or its content and its closing tag of the same
    /// name.
    fn element(&mut self, depth: usize) -> Option<Element> {
        if depth >= MAX_XML_DEPTH {
            return None;
        }
        let mut e = Element {
            name: self.name()?,
            ..Element::default()
        };
        loop {
            self.skip_white();
            if self.eat("/>") {
                return Some(e);
            }
            if self.eat(">") {
                break;
            }
            let name = self.name()?;
            self.skip_white();
            if !self.eat("=") {
                return None;
            }
            self.skip_white();
            let value = if let quote @ ('"' | '\'') = self.rest().chars().next()? {
                self.at += 1;
                entities(self.past(&quote.to_string())?)
            } else {
                // An unquoted value runs to white space, `/` or `>`.
                let rest = self.rest();
                let len = rest
                    .find(|c: char| is_white(c) || c == '/' || c == '>')
                    .unwrap_or(rest.len());
                self.at += len;
                entities(&rest[..len])
            };
            if e.attribute(&name).is_some() {
                return None;
            }
            e.attributes.push((name, value));
        }
        // The content (`ReadValue`): white space skipped before each node, a blank text dropped.
        loop {
            self.skip_white();
            let rest = self.rest();
            if rest.is_empty() {
                return None;
            }
            if self.eat("</") {
                let closing = self.name()?;
                self.skip_white();
                return (closing == e.name && self.eat(">")).then_some(e);
            }
            if rest.starts_with('<') {
                if let Some(node) = self.node(depth + 1)? {
                    e.children.push(node);
                }
            } else {
                let len = rest.find('<').unwrap_or(rest.len());
                self.at += len;
                let text = condensed(&rest[..len]);
                if !text.is_empty() {
                    e.children.push(Node::Text(text));
                }
            }
        }
    }
}

/// A text as `ReadText` reads it with its white space condensed: none at either end, a run inside made one space, the
/// entities read.
fn condensed(raw: &str) -> String {
    entities(
        &raw.split(is_white)
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
    )
}

/// The entities read (`TiXmlBase::GetEntity`): the five named, `&#x<hex>;` and `&#<decimal>;` as their character; any
/// other `&` kept as it is.
fn entities(raw: &str) -> String {
    const NAMED: [(&str, char); 5] = [
        ("&amp;", '&'),
        ("&lt;", '<'),
        ("&gt;", '>'),
        ("&quot;", '"'),
        ("&apos;", '\''),
    ];
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        if let Some((name, c)) = NAMED.iter().find(|(name, _)| rest.starts_with(name)) {
            out.push(*c);
            rest = &rest[name.len()..];
            continue;
        }
        let numeric = rest.strip_prefix("&#").and_then(|r| {
            let end = r.find(';')?;
            let (digits, radix) = match r[..end].strip_prefix('x') {
                Some(hex) => (hex, 16),
                None => (&r[..end], 10),
            };
            let c = char::from_u32(u32::from_str_radix(digits, radix).ok()?)?;
            Some((c, 2 + end + 1))
        });
        if let Some((c, len)) = numeric {
            out.push(c);
            rest = &rest[len..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The AddIns.xml reader (0x005FA760) uses TinyXML. LoadFile normalizes line endings even inside
    /// CDATA, while ReadText only condenses whitespace and expands entities in plain text.
    #[test]
    fn text_and_cdata_keep_different_whitespace_and_entity_rules() {
        for (xml, expected) in [
            ("<a>\n  one   two\n three  </a>", "one two three"),
            ("<a>  x &amp;\n  y  </a>", "x & y"),
            ("<a>\n   <![CDATA[ x &amp;\n  y ]]>\n</a>", " x &amp;\n  y "),
            ("<a><![CDATA[x\r\ny]]></a>", "x\ny"),
        ] {
            let root = read(xml.as_bytes()).unwrap();
            assert_eq!(root.text(), Some(expected), "{xml:?}");
        }
    }

    /// An attribute's value is kept as it stands but for its entities, the five named and the numeric ones; another `&`
    /// is kept.
    #[test]
    fn an_attributes_value_has_its_entities_read() {
        let root = read("<a v=\" &lt;b&gt; &amp; &quot;&apos; &#65;&#x42; &c \"/>".as_bytes()).unwrap();
        assert_eq!(root.attribute("v"), Some(" <b> & \"' AB &c "));
        assert_eq!(root.attribute("w"), None);
    }

    /// The byte order mark, the declaration and comments are read past; the first element is the document's.
    #[test]
    fn the_first_element_follows_the_declaration_and_comments() {
        let root = read("\u{FEFF}<?xml version=\"1.0\" ?>\n<!-- c -->\n<List><Item/></List>".as_bytes()).unwrap();
        assert_eq!(root.name, "List");
        assert_eq!(root.child_elements("Item").count(), 1);
    }

    /// An element's text is its first child's only: an element first gives none, and blank text is no child.
    #[test]
    fn an_elements_text_is_its_first_childs() {
        let root = read(b"<a>  <b>x</b> y</a>").unwrap();
        assert_eq!(root.text(), None);
        assert_eq!(root.first_child_element("b").and_then(Element::text), Some("x"));
    }

    /// A document that does not parse is none: an element left open, a closing tag of another name, an attribute twice.
    #[test]
    fn a_document_that_does_not_parse_is_none() {
        assert_eq!(read(b"<a><b></a>"), None);
        assert_eq!(read(b"<a>"), None);
        assert_eq!(read(b"<a x=\"1\" x=\"2\"/>"), None);
    }

    /// Deeply nested XML is rejected cleanly instead of overflowing the stack.
    #[test]
    fn deeply_nested_xml_is_rejected_without_stack_overflow() {
        let deep = format!("{}{}", "<a>".repeat(500), "</a>".repeat(500));
        assert_eq!(read(deep.as_bytes()), None);
        assert_eq!(read("<a>".repeat(500).as_bytes()), None);

        let at_limit = format!("{}{}", "<a>".repeat(MAX_XML_DEPTH), "</a>".repeat(MAX_XML_DEPTH));
        assert!(read(at_limit.as_bytes()).is_some());
        let over_limit = format!(
            "{}{}",
            "<a>".repeat(MAX_XML_DEPTH + 1),
            "</a>".repeat(MAX_XML_DEPTH + 1)
        );
        assert_eq!(read(over_limit.as_bytes()), None);
    }
}
