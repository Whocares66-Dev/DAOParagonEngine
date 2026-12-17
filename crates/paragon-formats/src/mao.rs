//! A material object (`.mao`): the material definition it is an instance of, its textures and its parameters, as the
//! toolset's Material Editor writes them.
//!
//! Sources: the game's files (DAOLib's reading of 2,632 materials with DAOElgaraShaders, and `clouds.mao`, which writes
//! `<texture>` in lower case); DAOLib's reading (`src/dao/core/MaterialObject.cpp`, `.h` at daa5266), which this
//! follows and which is its oracle; and the exe's reader as DAOLib read it, `Graphics::MaterialObjectBuilderXML2`
//! (0x00507FE0 to 0x00508C07), cited below.
//!
//! # The file
//!
//! XML: a comment `<!-- dc:source=file:///<path> -->` before one `MaterialObject` with a Name; inside it a `Material`
//! naming the definition (`"Character.mat"`), a `DefaultSemantic`, an `Override`, `Texture`s each a Name (the slot),
//! a ResName and maybe `RequiresID="true"`, and parameters, each an element named for its type with a Name and a
//! Value written as text:
//!
//! | Element | Value |
//! |---|---|
//! | `Float` | a float, `_wtof`'s (0x005087FD): the number at the start, 0 where there is none |
//! | `Vector4f` | four floats, those missing 0 |
//! | `Vector4fArray` | vectors of four, read until the text ends |
//! | `Matrix4x4f` | sixteen floats, those missing 0 |
//! | `SoundType` | an integer, `_wtoi`'s (0x00508799) |
//!
//! # Reading
//!
//! The exe files an element at its closing tag, from the attributes of its opening one (`EndElement` 0x005077F0). Expat
//! stops the file at a closing tag that is not the open element's, or at anything past the top element's close, before
//! any handler sees it; the object stands where an element was filed after it was made (`TakeMaterialObject`
//! 0x00507700 answers none unless an `EndElement` set `hasObject`), its `</MaterialObject>` or none. Element and
//! attribute names are matched without regard to ASCII case (`_wcsicmp`, `EqualsNoCase` 0x004C0A50; the shipped files
//! write `value` where the reader names `Value`). An element needs a Name, or an ID in its place; a texture its
//! ResName too; a parameter its Value. Only the first `MaterialObject` counts (0x00507E9F), and an element before it
//! is filed nowhere. A slot or a parameter may come twice, so all are kept in the file's order. Any other element (the
//! `Int` of `arm_mash.mao`) is filed nowhere, by the exe or here.
//!
//! A value's floats are read as the exe's wide string stream reads them (0x00508220): white space skipped, a `+`
//! allowed, a number read; a read that finds none fails, and a read at or to the text's end ends it. A
//! `Vector4fArray` tests for the end before each four, so a value that ends in white space, or is empty, gives one
//! more vector, of zeros where its reads failed (0x0050845E to 0x00508512, read in the code by DAOLib, not run).
//!
//! The `.mat`'s defaults are not applied here: the engine applies them when it takes the finished object
//! (`TakeMaterialObject` 0x00507700, `ApplyMaterialDefaults` 0x00502BB0).

use crate::bytes::ReadError;
use crate::tags;

/// What the exporter's comment says before the source's path.
const SOURCE: &str = "dc:source=file:///";

/// A texture in a slot: `"mml_tDiffuse"` and `"pn_arm_masi_0d.dds"`, as written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Texture {
    pub slot: String,
    pub resource: String,
    /// `RequiresID="true"` (in any case): the engine files it as a texture request that can be substituted
    /// (`AddTextureRequest` 0x00500DF0), not as a plain texture parameter (`SetTextureParameterByName` 0x00502840).
    pub requires_id: bool,
}

/// A parameter's value, of the type its element names.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Float(f32),
    Vector4([f32; 4]),
    Vector4Array(Vec<[f32; 4]>),
    Matrix4x4([f32; 16]),
    SoundType(i32),
}

impl Value {
    /// The element a value of this type is written as.
    pub fn element(&self) -> &'static str {
        match self {
            Self::Float(_) => "Float",
            Self::Vector4(_) => "Vector4f",
            Self::Vector4Array(_) => "Vector4fArray",
            Self::Matrix4x4(_) => "Matrix4x4f",
            Self::SoundType(_) => "SoundType",
        }
    }
}

/// A parameter: its name and its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Parameter {
    pub name: String,
    pub value: Value,
}

/// A material object as its file says it, names as written.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaterialObject {
    /// The first `MaterialObject`'s Name (or ID).
    pub name: String,
    /// The `Material`'s, the definition's: `"Character.mat"` (the object's +0x8, 0x0050158F).
    pub material: String,
    /// The `DefaultSemantic`'s: `"EmissiveNoTint"`; empty where there is none (0x00507A60).
    pub default_semantic: String,
    /// The `Override`'s (the object's +0x38, 0x004FE930); empty where there is none.
    pub override_name: String,
    /// In the file's order.
    pub textures: Vec<Texture>,
    /// In the file's order.
    pub parameters: Vec<Parameter>,
    /// The exporter's `dc:source` path after `file:///`, to its comment's end less the spaces and tabs before it;
    /// empty where there is none.
    pub source: String,
}

impl MaterialObject {
    /// The first texture in a slot, the slot matched as written.
    pub fn texture_in(&self, slot: &str) -> Option<&Texture> {
        self.textures.iter().find(|t| t.slot == slot)
    }

    /// The first parameter of a name, of whatever type, the name matched as written.
    pub fn parameter(&self, name: &str) -> Option<&Parameter> {
        self.parameters.iter().find(|p| p.name == name)
    }
}

/// Whether two names are the same but for ASCII letters' case.
fn is(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// The exporter's source path, as [`MaterialObject::source`] says.
fn source_of(text: &str) -> String {
    let Some(start) = text.find(SOURCE) else {
        return String::new();
    };
    let from = start + SOURCE.len();
    let path = text[from..].find("-->").map_or("", |end| &text[from..from + end]);
    path.trim_end_matches([' ', '\t']).to_owned()
}

/// A tag's quoted attributes as written, in order: a name, white space allowed about the `=`, either quote; the walk
/// ends at a name with no `=` and quoted value after it.
fn attributes_of(tag: &str) -> Vec<(String, String)> {
    let b = tag.as_bytes();
    let skip = |mut at: usize| {
        while at < b.len() && tags::space(b[at]) {
            at += 1;
        }
        at
    };
    let mut out = Vec::new();
    let mut at = tags::element_of(tag).len();
    while at < b.len() {
        while at < b.len() && (tags::space(b[at]) || b[at] == b'/') {
            at += 1;
        }
        let Some(name_end) = b[at..]
            .iter()
            .position(|&c| tags::space(c) || c == b'=' || c == b'/')
            .map(|n| at + n)
        else {
            break;
        };
        let name = &tag[at..name_end];
        at = skip(name_end);
        if b.get(at) != Some(&b'=') {
            continue;
        }
        at = skip(at + 1);
        let Some(&quote) = b.get(at).filter(|&&q| q == b'"' || q == b'\'') else {
            break;
        };
        let Some(close) = tag[at + 1..].find(quote as char).map(|n| at + 1 + n) else {
            break;
        };
        out.push((name.to_owned(), tags::unescape(&tag[at + 1..close])));
        at = close + 1;
    }
    out
}

/// `MaterialObjectBuilderXML2::ReadAttributes` (0x00508220): the last attribute of any of these names, matched without
/// regard to case, as the walk sets its value at each in document order (`Name` and `ID` both set the name).
fn find<'a>(attributes: &'a [(String, String)], names: &[&str]) -> Option<&'a str> {
    attributes
        .iter()
        .rev()
        .find(|(n, _)| names.iter().any(|name| is(n, name)))
        .map(|(_, v)| v.as_str())
}

/// A value's floats read as the exe's stream reads them, one after another.
struct FloatStream<'t> {
    text: &'t str,
    at: usize,
    at_end: bool,
    failed: bool,
}

impl<'t> FloatStream<'t> {
    fn new(text: &'t str) -> Self {
        Self {
            text,
            at: 0,
            at_end: false,
            failed: false,
        }
    }

    /// The next float; none where there is none, after which every read fails.
    fn read(&mut self) -> Option<f32> {
        if self.failed {
            return None;
        }
        let b = self.text.as_bytes();
        while self.at < b.len() && tags::space(b[self.at]) {
            self.at += 1;
        }
        let from = self.at + usize::from(b.get(self.at) == Some(&b'+'));
        if let Some((value, len)) = self.text.get(from..).and_then(tags::from_chars) {
            self.at = from + len;
            self.at_end = self.at >= b.len();
            Some(value)
        } else {
            self.failed = true;
            self.at_end = self.at_end || from >= b.len();
            None
        }
    }
}

/// `N` floats from a value, as many as it has; the rest 0.
fn floats<const N: usize>(value: &str) -> [f32; N] {
    let mut out = [0.0; N];
    let mut stream = FloatStream::new(value);
    for slot in &mut out {
        match stream.read() {
            Some(v) => *slot = v,
            None => break,
        }
    }
    out
}

/// A `Vector4fArray`'s vectors: four read at a time until the stream ends, the end tested before each four.
fn vector4s(value: &str) -> Vec<[f32; 4]> {
    let mut out = Vec::new();
    let mut stream = FloatStream::new(value);
    while !stream.at_end {
        let mut vector = [0.0; 4];
        for slot in &mut vector {
            if let Some(v) = stream.read() {
                *slot = v;
            }
        }
        out.push(vector);
        if stream.failed {
            break;
        }
    }
    out
}

/// `strtol`'s base-10 reading, as `_wtoi` gives it: white space skipped, a sign, the digits; 0 where there are none; a
/// number past a 32-bit integer's range the nearest end of it.
fn int_of(value: &str) -> i32 {
    let text = value.trim_start_matches([' ', '\t', '\n', '\u{0B}', '\u{0C}', '\r']);
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'-') => (true, &text[1..]),
        Some(b'+') => (false, &text[1..]),
        _ => (false, text),
    };
    let mut magnitude: i64 = 0;
    for c in digits.bytes().take_while(u8::is_ascii_digit) {
        magnitude = (magnitude * 10 + i64::from(c - b'0')).min(i64::from(u32::MAX));
    }
    let value = if negative { -magnitude } else { magnitude };
    value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
}

/// An element between its opening tag and its close.
struct Open {
    element: String,
    attributes: Vec<(String, String)>,
}

/// The object being built, whether its `MaterialObject` has opened, and whether an element was filed since
/// (`hasObject`).
#[derive(Default)]
struct Builder {
    out: MaterialObject,
    seen: bool,
    filed: bool,
}

impl Builder {
    /// An element opens (`StartElement` 0x00507E00): the first `MaterialObject` makes the object and reads its Name.
    fn opened(&mut self, open: &Open) {
        if !is(&open.element, "MaterialObject") || self.seen {
            return;
        }
        self.seen = true;
        let a = &open.attributes;
        self.out.name = find(a, &["Name", "ID"]).unwrap_or_default().to_owned();
    }

    /// An element closes and is filed (`EndElement` 0x005077F0, the kinds at 0x005078E0 to 0x00507B7A).
    fn file(&mut self, open: &Open) {
        if !self.seen || is(&open.element, "Meta") {
            return;
        }
        self.filed = true;
        let a = &open.attributes;
        let Some(name) = find(a, &["Name", "ID"]).map(str::to_owned) else {
            return;
        };
        let element = open.element.as_str();
        if is(element, "Texture") {
            // 0x005078A2: a texture needs its ResName too.
            if let Some(resource) = find(a, &["ResName"]) {
                self.out.textures.push(Texture {
                    slot: name,
                    resource: resource.to_owned(),
                    requires_id: find(a, &["RequiresID"]).is_some_and(|r| is(r, "true")),
                });
            }
        } else if is(element, "Material") {
            self.out.material = name;
        } else if is(element, "DefaultSemantic") {
            self.out.default_semantic = name;
        } else if is(element, "Override") {
            self.out.override_name = name;
        } else if let Some(value) = find(a, &["Value"]) {
            let value = if is(element, "Vector4f") {
                Value::Vector4(floats(value))
            } else if is(element, "Vector4fArray") {
                Value::Vector4Array(vector4s(value))
            } else if is(element, "Matrix4x4f") {
                Value::Matrix4x4(floats(value))
            } else if is(element, "Float") {
                Value::Float(floats::<1>(value)[0])
            } else if is(element, "SoundType") {
                Value::SoundType(int_of(value))
            } else {
                return;
            };
            self.out.parameters.push(Parameter { name, value });
        }
    }
}

/// Reads a material object from its file. Refuses a text in which no element closed after its `MaterialObject` opened,
/// expat having stopped first. A text that is not UTF-8 is read with its bad bytes replaced.
pub fn read(bytes: &[u8]) -> Result<MaterialObject, ReadError> {
    let text = String::from_utf8_lossy(bytes);
    let mut builder = Builder {
        out: MaterialObject {
            source: source_of(&text),
            ..MaterialObject::default()
        },
        ..Builder::default()
    };
    let mut stack: Vec<Open> = Vec::new();
    for tag in tags::tags(&text) {
        let closed = if let Some(name) = tag.strip_prefix('/') {
            match stack.pop() {
                Some(open) if open.element == name.trim_end() => open,
                _ => break,
            }
        } else {
            let open = Open {
                element: tags::element_of(tag).to_owned(),
                attributes: attributes_of(tag),
            };
            builder.opened(&open);
            if !tag.ends_with('/') {
                stack.push(open);
                continue;
            }
            open
        };
        builder.file(&closed);
        if stack.is_empty() {
            break;
        }
    }
    if !builder.filed {
        return Err(ReadError {
            at: 0,
            what: "a material object: an element closed in its MaterialObject",
        });
    }
    Ok(builder.out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proof_mao_last_name_or_id_attribute_wins() {
        // MaterialObjectBuilderXML2::ReadAttributes (0x00508220) assigns nameValue
        // on each Name or ID. EndElement (0x005077F0) uses the last assignment.
        let xml = br#"<MaterialObject Name="test">
            <Texture Name="old" ID="mml_tDiffuse" ResName="cloth.dds"/>
        </MaterialObject>"#;
        assert_eq!(read(xml).unwrap().textures[0].slot, "mml_tDiffuse");
    }

    const ARMOUR: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<!-- dc:source=file:///C:/materials/arm.mmp   -->
<MaterialObject Name="arm_mash">
    <Material Name="Character.mat"/>
    <DefaultSemantic Name="EmissiveNoTint"/>
    <texture Name='mml_tDiffuse' ResName='pn_arm_masi_0d.dds' />
    <Texture Name="lightmap" ResName="lm.dds" RequiresID="TRUE"/>
    <Texture Name="no_resource"/>
    <Vector4f Name="vTint" value="1 0.5 +0.25"/>
    <Float Name="fGloss" Value="2.5 junk"></Float>
    <SoundType Name="sound" Value=" -7x"/>
    <Int Name="ignored" Value="3"/>
    <Float Value="1"/>
</MaterialObject>"#;

    /// A material object shall give its name, its definition, its semantic and its exporter's source; its textures
    /// in order, an element name in any case, a texture without a ResName left out; and each parameter of a kind the
    /// engine files with its value read as the engine reads it, another kind or one without a name filed nowhere.
    #[test]
    fn a_material_object_reads_as_the_engine_files_it() {
        let mao = read(ARMOUR.as_bytes()).unwrap();
        assert_eq!(
            (mao.name.as_str(), mao.material.as_str(), mao.default_semantic.as_str()),
            ("arm_mash", "Character.mat", "EmissiveNoTint")
        );
        assert_eq!(mao.source, "C:/materials/arm.mmp");
        assert_eq!(mao.textures.len(), 2);
        let textures: Vec<_> = mao
            .textures
            .iter()
            .map(|t| (t.slot.as_str(), t.resource.as_str(), t.requires_id))
            .collect();
        assert_eq!(
            textures,
            [
                ("mml_tDiffuse", "pn_arm_masi_0d.dds", false),
                ("lightmap", "lm.dds", true)
            ]
        );
        let values: Vec<_> = mao
            .parameters
            .iter()
            .map(|p| (p.name.as_str(), p.value.clone()))
            .collect();
        assert_eq!(
            values,
            vec![
                ("vTint", Value::Vector4([1.0, 0.5, 0.25, 0.0])),
                ("fGloss", Value::Float(2.5)),
                ("sound", Value::SoundType(-7)),
            ]
        );
    }

    /// A vector array shall be read four at a time until its text ends, a text that ends in white space giving one
    /// more vector of zeros; a matrix shall take its sixteen floats, those missing 0.
    #[test]
    fn arrays_and_matrices_read_as_the_stream_does() {
        assert_eq!(vector4s("1 2 3 4"), vec![[1.0, 2.0, 3.0, 4.0]]);
        assert_eq!(vector4s("1 2 3 4 "), vec![[1.0, 2.0, 3.0, 4.0], [0.0; 4]]);
        assert_eq!(vector4s("1 2"), vec![[1.0, 2.0, 0.0, 0.0]]);
        assert_eq!(vector4s(""), vec![[0.0; 4]]);
        let m: [f32; 16] = floats("1 2 3");
        assert_eq!(m[..4], [1.0, 2.0, 3.0, 0.0]);
        assert_eq!(int_of("99999999999"), i32::MAX);
    }

    /// Without an open MaterialObject, TakeMaterialObject (0x00507700) returns null.
    #[test]
    fn no_material_object_is_refused() {
        assert!(read(b"<Material Name='x'/>").is_err());
        assert!(read(b"<Other/></MaterialObject>").is_err());
    }

    /// Expat (registered at 0x00508110) stops before delivering the mismatched end tag. No
    /// EndElement (0x005077F0) has set hasObject, so TakeMaterialObject returns null.
    #[test]
    fn mismatched_first_close_does_not_produce_a_material() {
        assert!(read(b"<MaterialObject Name='m'><Material Name='a.mat'></Wrong></MaterialObject>").is_err());
    }
}
