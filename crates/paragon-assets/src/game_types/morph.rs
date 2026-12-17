//! Head morphs (`.mor`), head presets (`.mop`), and character creation's `chargenmorphcfg.xml`, read and composed in
//! pure Rust over `paragon_formats`.

use crate::{Error, Index, Result, profile};
use paragon_formats::{gff4, gff4_writer, head_preset, mesh, model, morph};
use std::borrow::Cow;

/// A head's morph (`.mor`): the head models it is made for, and its mesh nodes' vertices placed
/// again (in their chunk's order; x, y, z, w).
#[derive(Clone, Debug)]
pub struct Morph {
    pub parts: Vec<String>,
    /// Its tint files by slot: [0] skin, [2] eyes, [3] hair, [10] and [11] stubble; "" for none.
    pub tints: Vec<String>,
    pub meshes: Vec<(String, Vec<[f32; 4]>)>,
    /// Its face bones' offsets, added to each bone's rest translation (the engine's
    /// ObjectNode, lib-agent-2): the nodes with no vertices of their own.
    pub bones: Vec<(String, [f32; 3])>,
    /// Its nodes' material parameters, in place of their meshes' .mao's, by node name.
    pub parameters: Vec<(String, MorphParameters)>,
}

/// A morph node's material parameters by name: textures (no extension), Vector4 lists, floats.
#[derive(Clone, Debug, Default)]
pub struct MorphParameters {
    pub textures: Vec<(String, String)>,
    pub vectors: Vec<(String, Vec<[f32; 4]>)>,
    pub floats: Vec<(String, f32)>,
}

impl Morph {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Morph::parse");
        let parsed = morph::read(bytes).map_err(|e| Error(format!("not a morph file: {e}")))?;
        Ok(Self::from_parsed(parsed))
    }

    /// The head a preset (`.mop`) makes (core's preset::ComposeHead): its parts, tints and the
    /// face's, eyes' and lashes' vertices blended from its morph targets; no bones.
    pub fn compose(index: &Index, preset: &[u8]) -> Result<Self> {
        let parsed = head_preset::read(preset).map_err(|e| Error(format!("not a head preset: {e}")))?;
        Ok(Self::from_parsed(compose_with_index(index, &parsed)))
    }

    fn from_parsed(parsed: morph::Morph) -> Self {
        let mut meshes = Vec::new();
        let mut bones = Vec::new();
        let mut parameters = Vec::new();
        for node in parsed.nodes {
            let has_parameters = !(node.textures.is_empty() && node.vectors.is_empty() && node.floats.is_empty());
            let mut name = node.name;
            let mut geometry_name = || {
                if has_parameters {
                    name.clone()
                } else {
                    std::mem::take(&mut name)
                }
            };
            if !node.places.is_empty() {
                meshes.push((geometry_name(), node.places));
            } else if node.position.iter().all(|v| v.is_finite()) && node.position.iter().any(|&v| v != 0.0) {
                bones.push((geometry_name(), node.position));
            }
            if has_parameters {
                parameters.push((
                    name,
                    MorphParameters {
                        textures: node.textures.into_iter().map(|t| (t.name, t.texture)).collect(),
                        vectors: node.vectors.into_iter().map(|v| (v.name, v.values)).collect(),
                        floats: node.floats.into_iter().map(|f| (f.name, f.value)).collect(),
                    },
                ));
            }
        }
        Self {
            parts: parsed.parts,
            tints: parsed.tints,
            meshes,
            bones,
            parameters,
        }
    }
}

fn head_mesh_of(index: &Index, model_name: &str) -> Option<head_preset::MeshVertices> {
    let mmh_bytes = index.read(&format!("{model_name}.mmh")).ok()?;
    let hierarchy = model::read(&mmh_bytes).ok()?;
    let mut mesh_name = hierarchy.mesh_file;
    if !mesh_name.contains('.') {
        mesh_name.push_str(".msh");
    }
    let msh_bytes = index.read(&mesh_name).ok()?;
    let msh = mesh::read(&msh_bytes).ok()?;
    let chunk = msh.chunks.first()?;
    let pos_decl = chunk.find(mesh::Usage::Position, 0)?;
    let uv_decl = chunk.find(mesh::Usage::TexCoord, 0)?;
    let positions: Vec<[f32; 3]> = chunk
        .floats(pos_decl)?
        .into_iter()
        .map(|p| [p[0], p[1], p[2]])
        .collect();
    let uvs: Vec<[f32; 2]> = chunk.floats(uv_decl)?.into_iter().map(|t| [t[0], t[1]]).collect();
    if uvs.len() != positions.len() {
        return None;
    }
    Some(head_preset::MeshVertices { positions, uvs })
}

fn compose_with_index(index: &Index, preset: &head_preset::Preset) -> morph::Morph {
    head_preset::compose_head(preset, |model_name| head_mesh_of(index, model_name))
}

/// Writes a [`morph::Morph`] as a standalone GFF4 `"MORP"` file matching DAOLib's `morph::Write`.
fn write_morph(m: &morph::Morph) -> Vec<u8> {
    use gff4::Type;
    use gff4_writer::{FieldSpec, Writer};

    let mut w = Writer::new("MORP", "V0.1");
    let tex_t = w.add_template(
        "TEXP",
        &[
            FieldSpec::scalar(2, Type::String),
            FieldSpec::scalar(23003, Type::String),
        ],
    );
    let vec_t = w.add_template(
        "VECP",
        &[
            FieldSpec::scalar(2, Type::String),
            FieldSpec::typed(17, Type::Vector4, gff4::LIST),
        ],
    );
    let flt_t = w.add_template(
        "FLTP",
        &[FieldSpec::scalar(2, Type::String), FieldSpec::scalar(23007, Type::F32)],
    );
    let node_t = w.add_template(
        "NODE",
        &[
            FieldSpec::scalar(2, Type::String),
            FieldSpec::scalar(4, Type::Vector3),
            FieldSpec::scalar(8013, Type::U32),
            FieldSpec::typed(8024, Type::F32, gff4::LIST),
            FieldSpec::of_struct(23004, tex_t, gff4::LIST),
            FieldSpec::of_struct(23005, vec_t, gff4::LIST),
            FieldSpec::of_struct(23006, flt_t, gff4::LIST),
        ],
    );
    let root = w.root(
        "MORP",
        &[
            FieldSpec::scalar(2, Type::String),
            FieldSpec::typed(23000, Type::String, gff4::LIST),
            FieldSpec::typed(23001, Type::String, gff4::LIST),
            FieldSpec::of_struct(23002, node_t, gff4::LIST),
        ],
    );
    w.string(root, 2, &m.name);
    w.strings(root, 23000, &m.parts);
    w.strings(root, 23001, &m.tints);

    let node_slots = w.structs(root, 23002, m.nodes.len());
    for (slot, node) in node_slots.into_iter().zip(&m.nodes) {
        w.string(slot, 2, &node.name);
        w.vector3(slot, 4, node.position);
        w.u32(slot, 8013, node.places.len() as u32);
        if !node.places.is_empty() {
            w.floats(slot, 8024, node.places.as_flattened());
        }
        let tex_slots = w.structs(slot, 23004, node.textures.len());
        for (ts, t) in tex_slots.into_iter().zip(&node.textures) {
            w.string(ts, 2, &t.name);
            w.string(ts, 23003, &t.texture);
        }
        let vec_slots = w.structs(slot, 23005, node.vectors.len());
        for (vs, v) in vec_slots.into_iter().zip(&node.vectors) {
            w.string(vs, 2, &v.name);
            if !v.values.is_empty() {
                w.vector4s(vs, 17, &v.values);
            }
        }
        let flt_slots = w.structs(slot, 23006, node.floats.len());
        for (fs, f) in flt_slots.into_iter().zip(&node.floats) {
            w.string(fs, 2, &f.name);
            w.f32(fs, 23007, f.value);
        }
    }
    w.save()
}

/// A head preset (`.mop`, core's preset::PresetOf) as the appearance scene's editor changes it, then composed into the
/// head it makes (core's preset::ComposeHead).
pub struct HeadPreset {
    preset: head_preset::Preset,
}

impl HeadPreset {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        // LoadHeadFromCharFile (0x007B4210) supplies the embedded MOP to the same editor as a preset.
        let file = gff4::File::parse(bytes).map_err(|e| Error(format!("not a head preset: {e}")))?;
        let preset = file
            .root()
            .and_then(|root| root.child(0x3D0F4))
            .map(|head| head_preset::Preset::of(&head))
            .or_else(|| head_preset::from_file(&file))
            .ok_or_else(|| Error("missing head preset".into()))?;
        Ok(Self { preset })
    }

    /// Its morph targets: each model's name, as written, and its weight.
    pub fn models(&mut self) -> Vec<(String, f32)> {
        self.preset.models.iter().map(|m| (m.model.clone(), m.weight)).collect()
    }

    /// A target's weight by its model's name (no case), replaced or added; one within 0.001 of 0 is left out.
    pub fn set_model(&mut self, model: &str, weight: f32) {
        self.preset.models.retain(|m| !m.model.eq_ignore_ascii_case(model));
        if weight.abs() > 0.001 {
            self.preset.models.push(head_preset::ModelWeight {
                model: model.to_owned(),
                weight,
            });
        }
    }

    /// A part's model by its slot (0 face, 1 eyes, 2 hair, 3 beard, 4 neck, 5 lashes; "" for none).
    pub fn set_part(&mut self, slot: u32, model: &str) {
        let slot = slot as usize;
        if self.preset.parts.len() <= slot {
            self.preset.parts.resize(slot + 1, String::new());
        }
        model.clone_into(&mut self.preset.parts[slot]);
    }

    /// A tint file by its slot ("" for none).
    pub fn set_tint(&mut self, slot: u32, tint: &str) {
        let slot = slot as usize;
        if self.preset.tints.len() <= slot {
            self.preset.tints.resize(slot + 1, String::new());
        }
        tint.clone_into(&mut self.preset.tints[slot]);
    }

    /// A material value, a component of a node's parameter's vectors (`index / 4` the vector).
    pub fn set_value(&mut self, node: &str, parameter: &str, index: i32, value: f32) {
        if let Some(existing) = self
            .preset
            .values
            .iter_mut()
            .find(|v| v.node == node && v.parameter == parameter && v.index == index)
        {
            existing.value = value;
        } else {
            self.preset.values.push(head_preset::MaterialValue {
                node: node.to_owned(),
                parameter: parameter.to_owned(),
                index,
                value,
            });
        }
    }

    /// A texture a node's material takes in place of its own.
    pub fn set_texture(&mut self, node: &str, parameter: &str, texture: &str) {
        if let Some(existing) = self
            .preset
            .textures
            .iter_mut()
            .find(|t| t.node == node && t.parameter == parameter)
        {
            texture.clone_into(&mut existing.texture);
        } else {
            self.preset.textures.push(head_preset::Texture {
                node: node.to_owned(),
                parameter: parameter.to_owned(),
                texture: texture.to_owned(),
            });
        }
    }

    /// The head it makes, as [`Morph::compose`]'s.
    pub fn compose(&self, index: &Index) -> Result<Morph> {
        let _phase = profile::phase("core preset::ComposeHead");
        Ok(Morph::from_parsed(compose_with_index(index, &self.preset)))
    }

    /// The head it makes, and that head as a morph file (`.mor`) named `name`: a copy of `base`, any of the game's .mor
    /// files, with the head in it (core's morph::Write), which [`Morph::parse`] reads back as the head.
    pub fn compose_file(&self, index: &Index, base: &[u8], name: &str) -> Result<(Morph, Vec<u8>)> {
        let _phase = profile::phase("core preset::ComposeHead");
        morph::read(base).map_err(|e| Error(format!("not a morph to write over: {e}")))?;
        let mut composed = compose_with_index(index, &self.preset);
        composed.name = name.to_owned();
        let file = write_morph(&composed);
        let morph = Morph::from_parsed(composed);
        Ok((morph, file))
    }
}

/// What character creation's appearance scene offers, as `chargenmorphcfg.xml` lists it: the head presets, hairs,
/// beards, colours, tattoos and skins, whose counts are the appearance sliders' ranges.
#[derive(Clone, Debug, Default)]
pub struct MorphConfig {
    /// Each list's entries by its kind and its race and gender (core's RaceGender, 0 human male to 5
    /// elf female; none for a list for all). The hairs are the Hair slider's choices (a hair once per
    /// digit of its cut).
    pub lists: Vec<(String, Option<u8>, Vec<String>)>,
}

impl MorphConfig {
    pub const BY_RACE: [&str; 4] = ["heads", "hairs", "hair_cuts", "beards"];
    pub const FOR_ALL: [&str; 11] = [
        "hair_colors",
        "skin_colors",
        "eyes_colors",
        "eyes_makeup_colors",
        "blush_makeup_colors",
        "lip_makeup_colors",
        "brow_stubble_colors",
        "crew_cut_colors",
        "tattoo_colors",
        "tattoos",
        "skins",
    ];

    pub const RACES: [&str; 6] = [
        "human_male",
        "human_female",
        "dwarf_male",
        "dwarf_female",
        "elf_male",
        "elf_female",
    ];

    pub fn load(text: &[u8]) -> Self {
        let text = morph_config_text(text);
        let mut reader = MorphConfigReader::default();
        let _ = xml_elements(&text, &mut reader);
        let one_empty = |names: &mut Vec<String>| {
            if names.is_empty() {
                names.push(String::new());
            }
        };
        for r in 0..Self::RACES.len() {
            one_empty(&mut reader.heads[r]);
            one_empty(&mut reader.hairs[r]);
            reader.cuts[r].resize(reader.hairs[r].len(), 0);
        }
        reader.for_all.iter_mut().for_each(one_empty);
        let mut lists = Vec::with_capacity(Self::RACES.len() * Self::BY_RACE.len() + Self::FOR_ALL.len());
        for race_gender in 0..6u8 {
            let r = usize::from(race_gender);
            lists.push((
                "heads".to_owned(),
                Some(race_gender),
                std::mem::take(&mut reader.heads[r]),
            ));
            lists.push((
                "hairs".to_owned(),
                Some(race_gender),
                std::mem::take(&mut reader.hairs[r]),
            ));
            let cuts = reader.cuts[r].iter().map(u32::to_string).collect();
            lists.push(("hair_cuts".to_owned(), Some(race_gender), cuts));
            lists.push((
                "beards".to_owned(),
                Some(race_gender),
                std::mem::take(&mut reader.beards[r]),
            ));
        }
        for (kind, names) in Self::FOR_ALL.into_iter().zip(reader.for_all) {
            lists.push((kind.to_owned(), None, names));
        }
        Self { lists }
    }

    pub fn list(&self, kind: &str, race_gender: u8) -> &[String] {
        self.lists
            .iter()
            .find(|(k, g, _)| k == kind && g.is_none_or(|g| g == race_gender))
            .map_or(&[], |(_, _, names)| names.as_slice())
    }
}

const MORPH_ROOT: u32 = 6;
const MORPH_RESOURCE: u32 = 7;
const MORPH_HEADS: u32 = 8;
const MORPH_HAIRS: u32 = 9;
const MORPH_BEARDS: u32 = 10;
const MORPH_FOR_ALL: u32 = 0xB;
const MORPH_LAST_LIST: u32 = 0x15;
const MORPH_LAST_RACE: u32 = 5;
const MORPH_OTHER: u32 = 0x16;
const MORPH_CUT_DIGITS: std::ops::RangeInclusive<char> = '0'..='4';

#[derive(Default)]
struct MorphConfigReader {
    stack: Vec<u32>,
    heads: [Vec<String>; 6],
    hairs: [Vec<String>; 6],
    cuts: [Vec<u32>; 6],
    beards: [Vec<String>; 6],
    for_all: [Vec<String>; 11],
}

impl MorphConfigReader {
    fn handle_element(&mut self, name: &str, resource_name: Option<&str>, hair_cut: Option<&str>) {
        let before = self.stack.len();
        let top = self.stack.last().copied();
        let is = |keyword: &str| name.eq_ignore_ascii_case(keyword);
        let is_list = |k: u32| (MORPH_HEADS..=MORPH_LAST_LIST).contains(&k);
        let kind = if is("resource") {
            top.filter(|&t| t <= MORPH_LAST_RACE || is_list(t))
                .map(|_| MORPH_RESOURCE)
        } else if let Some(race) = MorphConfig::RACES.iter().position(|r| is(r)) {
            top.filter(|&t| is_list(t)).map(|_| race as u32)
        } else {
            let list = ["heads", "hairs", "beards"]
                .iter()
                .position(|l| is(l))
                .map(|i| MORPH_HEADS + i as u32)
                .or_else(|| {
                    MorphConfig::FOR_ALL
                        .iter()
                        .position(|l| is(l))
                        .map(|i| MORPH_FOR_ALL + i as u32)
                });
            list.filter(|_| top == Some(MORPH_ROOT))
        };
        if let Some(kind) = kind {
            self.stack.push(kind);
        }
        if is("morph_config") && self.stack.is_empty() {
            self.stack.push(MORPH_ROOT);
        }
        if self.stack.len() == before {
            self.stack.push(MORPH_OTHER);
        }
        if self.stack.last() != Some(&MORPH_RESOURCE) {
            return;
        }
        let Some(name) = resource_name else {
            return;
        };
        let mut above = self.stack.iter().rev().skip(1).copied();
        let parent = above.next().unwrap_or(MORPH_OTHER);
        let grandparent = above.next().unwrap_or(MORPH_OTHER);
        if parent <= MORPH_LAST_RACE {
            let race = parent as usize;
            match grandparent {
                MORPH_HEADS => self.heads[race].push(xml_unescape(name).into_owned()),
                MORPH_BEARDS => self.beards[race].push(xml_unescape(name).into_owned()),
                MORPH_HAIRS => {
                    let cut = xml_unescape(hair_cut.unwrap_or_default());
                    if cut.is_empty() {
                        self.hairs[race].push(xml_unescape(name).into_owned());
                    }
                    let mut digits = cut.chars().filter(|c| MORPH_CUT_DIGITS.contains(c));
                    if let Some(last) = digits.next_back() {
                        let name = xml_unescape(name);
                        for digit in digits {
                            self.hairs[race].push(name.as_ref().to_owned());
                            self.cuts[race].push(u32::from(digit) - u32::from('0'));
                        }
                        self.hairs[race].push(name.into_owned());
                        self.cuts[race].push(u32::from(last) - u32::from('0'));
                    }
                }
                _ => {}
            }
        } else if (MORPH_FOR_ALL..=MORPH_LAST_LIST).contains(&parent) {
            self.for_all[(parent - MORPH_FOR_ALL) as usize].push(xml_unescape(name).into_owned());
        }
    }

    fn handle_end_element(&mut self) {
        self.stack.pop();
    }
}

fn morph_config_text(bytes: &[u8]) -> Cow<'_, str> {
    let utf16 = |little: bool, body: &[u8]| {
        let read_unit = if little { u16::from_le_bytes } else { u16::from_be_bytes };
        let units = body.as_chunks::<2>().0;
        let mut text = String::with_capacity(units.len());
        text.extend(
            char::decode_utf16(units.iter().copied().map(read_unit)).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)),
        );
        Cow::Owned(text)
    };
    if let Some(rest) = bytes.strip_prefix(b"\xFF\xFE") {
        return utf16(true, rest);
    }
    if let Some(rest) = bytes.strip_prefix(b"\xFE\xFF") {
        return utf16(false, rest);
    }
    match bytes {
        [_, 0, ..] => utf16(true, bytes),
        [0, _, ..] => utf16(false, bytes),
        _ => String::from_utf8_lossy(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes)),
    }
}

const XML_HEX_RADIX: u32 = 16;

fn xml_unescape(raw: &str) -> Cow<'_, str> {
    if !raw.contains('&') {
        return Cow::Borrowed(raw);
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let Some(end) = rest.find(';') else { break };
        let entity = &rest[1..end];
        let c = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => entity
                .strip_prefix("#x")
                .or_else(|| entity.strip_prefix("#X"))
                .map(|h| u32::from_str_radix(h, XML_HEX_RADIX))
                .or_else(|| entity.strip_prefix('#').map(str::parse::<u32>))
                .and_then(std::result::Result::ok)
                .and_then(char::from_u32),
        };
        if let Some(c) = c {
            out.push(c);
            rest = &rest[end + 1..];
        } else {
            out.push('&');
            rest = &rest[1..];
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

fn xml_elements(text: &str, reader: &mut MorphConfigReader) -> Result<()> {
    let bad = |what: &str| Error(format!("chargenmorphcfg.xml: {what}"));
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        rest = &rest[at..];
        let skip = |rest: &str, close: &str| rest.find(close).map(|e| e + close.len());
        if rest.starts_with("<?") {
            rest = &rest[skip(rest, "?>").ok_or_else(|| bad("an unclosed declaration"))?..];
            continue;
        }
        if rest.starts_with("<!--") {
            rest = &rest[skip(rest, "-->").ok_or_else(|| bad("an unclosed comment"))?..];
            continue;
        }
        if rest.starts_with("<![CDATA[") {
            rest = &rest[skip(rest, "]]>").ok_or_else(|| bad("an unclosed CDATA section"))?..];
            continue;
        }
        if rest.starts_with("<!") {
            rest = &rest[skip(rest, ">").ok_or_else(|| bad("an unclosed doctype"))?..];
            continue;
        }
        if let Some(tail) = rest.strip_prefix("</") {
            let end = tail.find('>').ok_or_else(|| bad("an unclosed closing tag"))?;
            reader.handle_end_element();
            rest = &tail[end + 1..];
            continue;
        }
        let mut s = &rest[1..];
        let name_end = s
            .find(|c: char| c.is_whitespace() || c == '>' || c == '/')
            .ok_or_else(|| bad("an unclosed tag"))?;
        let name = &s[..name_end];
        if name.is_empty() {
            return Err(bad("a tag without a name"));
        }
        s = &s[name_end..];
        let mut resource_name = None;
        let mut hair_cut = None;
        let closed = loop {
            s = s.trim_start();
            if let Some(after) = s.strip_prefix("/>") {
                s = after;
                break true;
            }
            if let Some(after) = s.strip_prefix('>') {
                s = after;
                break false;
            }
            let eq = s.find('=').ok_or_else(|| bad("an attribute without a value"))?;
            let key = s[..eq].trim();
            let value = s[eq + 1..].trim_start();
            let quote = value.chars().next().filter(|q| *q == '"' || *q == '\'');
            let quote = quote.ok_or_else(|| bad("an attribute value without quotes"))?;
            let body = &value[1..];
            let close = body.find(quote).ok_or_else(|| bad("an unclosed attribute value"))?;
            if resource_name.is_none() && key.eq_ignore_ascii_case("name") {
                resource_name = Some(&body[..close]);
            } else if hair_cut.is_none() && key.eq_ignore_ascii_case("cut") {
                hair_cut = Some(&body[..close]);
            }
            s = &body[close + 1..];
        };
        reader.handle_element(name, resource_name, hair_cut);
        if closed {
            reader.handle_end_element();
        }
        rest = s;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn write_morph_roundtrips_positions_and_vector4_lists() {
        let original = morph::Morph {
            name: "Head_Morph".to_owned(),
            parts: vec![
                "EM_UHM_BASa_0".to_owned(),
                "em_uem_basa_0".to_owned(),
                "em_har_ha1a_0".to_owned(),
            ],
            tints: vec!["t1_skn_002".to_owned(), String::new(), "t3_har_red".to_owned()],
            nodes: vec![
                morph::Node {
                    name: "FaceM1".to_owned(),
                    position: [0.0, 0.0, 0.0],
                    places: vec![[0.1, 0.2, 1.65, 1.0], [-0.1, 0.2, 1.66, 1.0]],
                    textures: vec![morph::TextureParameter {
                        name: "mml_tDiffuse".to_owned(),
                        texture: "uh_hed_masa_0d".to_owned(),
                    }],
                    vectors: vec![
                        morph::VectorParameter {
                            name: "mml_vTintMaskColours".to_owned(),
                            values: vec![[1.0, 0.5, 0.25, 1.0], [0.8, 0.7, 0.6, 1.0]],
                        },
                        morph::VectorParameter {
                            name: "g_vFacialHairWeights".to_owned(),
                            values: vec![[0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]],
                        },
                    ],
                    floats: vec![morph::FloatParameter {
                        name: "mml_fOpacityMultiplier".to_owned(),
                        value: 1.0,
                    }],
                },
                morph::Node {
                    name: "HairM1".to_owned(),
                    position: [0.01, -0.02, 0.03],
                    places: Vec::new(),
                    textures: Vec::new(),
                    vectors: vec![morph::VectorParameter {
                        name: "mml_vTintMaskColours".to_owned(),
                        values: vec![[1.0, 0.543, 1.0, 1.0]; 10],
                    }],
                    floats: Vec::new(),
                },
            ],
        };

        let bytes = write_morph(&original);
        let decoded = morph::read(&bytes).expect("written morph should parse cleanly");
        assert_eq!(decoded, original);
    }
}
