use std::fmt::Write;
use std::path::PathBuf;

/// One indent of TinyXML's print (the string at 0x00AEEAB0, written once for each level at 0x004B5EE4 and 0x004B5FF0).
const INDENT: &str = "    ";
/// The declaration as `TiXmlDeclaration`'s print writes it (0x004B6890) for the version `1.0` (0x00AEB35C) and the
/// encoding `UTF-8` (0x00AEF1AC) the function gives it (0x007B9116 to 0x007B9127); its empty standalone (0x00ADFF52) is
/// not printed (the length's test at 0x004B6962).
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>";

/// A `TiXmlElement`: its name, its attributes in the order first set, and its child elements in the order linked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Self>,
}

impl Element {
    pub(super) fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// `TiXmlElement::SetAttribute` (0x004B5DE0): the value of the attribute of that name where the element has one
    /// (0x004B5E31), else a new attribute after the others (0x004B5E6D). An int is given as its decimal text
    /// (0x004B6E90).
    pub(super) fn set_attribute(&mut self, name: &str, value: impl ToString) {
        self.set_text_attribute(name, value.to_string());
    }

    pub(super) fn set_text_attribute(&mut self, name: &str, value: impl Into<String>) {
        let value = value.into();
        match self.attributes.iter_mut().find(|(n, _)| n == name) {
            Some(held) => held.1 = value,
            None => self.attributes.push((name.to_owned(), value)),
        }
    }

    /// The value of the attribute of that name.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }

    /// The first child element of that name.
    pub fn child(&self, name: &str) -> Option<&Self> {
        self.children.iter().find(|c| c.name == name)
    }

    /// `TiXmlElement`'s print (0x004B5ED0) at `depth`: the indent, `<` and the name as it is, each attribute after a
    /// space, then ` />` for an element with no child (0x004B5F4D), else `>`, each child on a line of its own one level
    /// in (0x004B5FB5, 0x004B5FCF), and the closing tag on its own line at the element's indent (0x004B5FD8 to
    /// 0x004B6010).
    fn print(&self, out: &mut String, depth: usize, line_end: &str) {
        print_indent(out, depth);
        out.push('<');
        self.print_name(out, line_end);
        for (name, value) in &self.attributes {
            out.push(' ');
            print_attribute(out, name, value);
        }
        if self.children.is_empty() {
            out.push_str(" />");
            return;
        }
        out.push('>');
        for child in &self.children {
            out.push_str(line_end);
            child.print(out, depth + 1, line_end);
        }
        out.push_str(line_end);
        print_indent(out, depth);
        out.push_str("</");
        self.print_name(out, line_end);
        out.push('>');
    }

    fn print_name(&self, out: &mut String, line_end: &str) {
        // The file stream translates even line feeds in raw element names.
        let mut parts = self.name.split('\n');
        out.push_str(parts.next().unwrap_or_default());
        for part in parts {
            out.push_str(line_end);
            out.push_str(part);
        }
    }
}

fn print_indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str(INDENT);
    }
}

/// `TiXmlAttribute`'s print (0x004B64F0): the name and the value, both encoded, the value between double quotes, or
/// between single ones where the value as held has a double quote in it (the search from 0x004B654B).
fn print_attribute(out: &mut String, name: &str, value: &str) {
    let quote = if value.contains('"') { '\'' } else { '"' };
    encode_string(out, name);
    out.push('=');
    out.push(quote);
    encode_string(out, value);
    out.push(quote);
}

/// `TiXmlBase::EncodeString` (0x004B5AA0): `&`, `<`, `>`, `"` and `'` as their entities, a character below 0x20 as
/// `&#xNN;` (the format at 0x004B5B8F), any other as it is. An `&` that begins `&#x` with a character after it is a
/// character reference kept as written: it is copied up to its `;`, or to the string's last character where it has
/// none.
fn encode_string(out: &mut String, text: &str) {
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        let rest = chars.as_str();
        if c == '&' && rest.starts_with("#x") {
            // With no semicolon, copy up to the last character and encode that character normally.
            let end = rest
                .find(';')
                .map_or_else(|| rest.char_indices().next_back().unwrap().0, |semicolon| semicolon + 1);
            out.push('&');
            out.push_str(&rest[..end]);
            chars = rest[end..].chars();
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if u32::from(c) < 0x20 => {
                write!(out, "&#x{:02X};", u32::from(c)).expect("writing to a String cannot fail");
            }
            c => out.push(c),
        }
    }
}

/// What `GUI::WriteHeroStatsXml` (0x007B8ED0) saves: the file's path and its `PlayerCharacter` element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroStatsXml {
    /// `<players><folder>\<folder>.xml` (0x007B8FF3 to 0x007B904A) as `TiXmlDocument::SaveFile` (0x004B63B0) is given
    /// it: narrowed from the wide string by keeping each character's low byte (0x004C3AE0 at 0x007BA6EF, the byte
    /// copied at 0x004C3B8D), the bytes taken here as Latin-1.
    pub path: PathBuf,
    /// The document's one element, after its declaration.
    pub player_character: Element,
}

impl HeroStatsXml {
    /// The document as `TiXmlDocument`'s print writes it (0x004B5710): the declaration and the element, a line end
    /// after each (0x004B572D). No byte order mark comes first: the document is made with its flag clear (+0x44 at
    /// 0x004B6181, tested at 0x004B56B3).
    pub fn text(&self) -> String {
        self.print("\n")
    }

    /// The file's bytes: [`Self::text`] through the text stream `SaveFile` opens (`fopen_s` with the mode at
    /// 0x00AE0C04, 0x004B53E0), which writes each line end as a carriage return and a line feed.
    pub fn file_bytes(&self) -> Vec<u8> {
        self.print("\r\n").into_bytes()
    }

    fn print(&self, line_end: &str) -> String {
        let mut out = String::from(DECLARATION);
        out.push_str(line_end);
        self.player_character.print(&mut out, 0, line_end);
        out.push_str(line_end);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn character_references_are_copied_with_the_original_boundaries() {
        for (text, expected) in [
            ("déjà &#xE9; &", "déjà &#xE9; &amp;"),
            ("&#x<; &", "&#x<; &amp;"),
            ("&#x<&", "&#x<&amp;"),
            ("&#x漢", "&#x漢"),
            ("&#x", "&#x"),
        ] {
            let mut out = String::new();
            encode_string(&mut out, text);
            assert_eq!(out, expected);
        }
    }

    #[test]
    fn file_bytes_translate_raw_line_feeds_in_element_names() {
        let mut root = Element::new("Player\nCharacter");
        root.set_text_attribute("Name", "Ana\nMaria");
        root.children.push(Element::new("Stats\nList"));
        let document = HeroStatsXml {
            path: PathBuf::new(),
            player_character: root,
        };
        assert_eq!(
            document.file_bytes(),
            concat!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>\r\n",
                "<Player\r\nCharacter Name=\"Ana&#x0A;Maria\">\r\n",
                "    <Stats\r\nList />\r\n",
                "</Player\r\nCharacter>\r\n",
            )
            .as_bytes()
        );
    }
}
