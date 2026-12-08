//! The oracle for paragon-formats' readers of models and their animation (#565, stage 8): every file of each kind in
//! the player's install read both ways, by DAOLib (through paragon-assets) and by `paragon_formats`, and every value
//! paragon-assets gives compared, the first files and fields that differ named. A vertex element's values, a chunk's
//! indices and a cloth's mesh at rest are compared by a hash of their bits. Skipped where there is no install
//! (PARAGON_GAME names another). The counts are printed (`-- --nocapture`).

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use paragon_assets::Index;
use paragon_data::tables::Tables;
use paragon_formats::{anb, clip, gad, mao, mesh, model};

fn install() -> Option<Index> {
    let game = std::env::var("PARAGON_GAME").map_or_else(
        |_| PathBuf::from(r"C:\Program Files (x86)\GOG Galaxy\Games\Dragon Age Origins"),
        PathBuf::from,
    );
    if !game.join("bin_ship").exists() {
        return None;
    }
    let cache = std::env::temp_dir().join("paragon-index");
    Some(Index::build(&game, None, Some(&cache)).expect("index"))
}

/// The resources of an extension, each name once.
fn names(index: &Index, extension: &str) -> BTreeSet<String> {
    index
        .names()
        .filter(|n| {
            n.rsplit_once('.')
                .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
        })
        .collect()
}

/// FNV-1a over a run of 32-bit words: the bits of a vertex element's floats, a chunk's indices, a channel's keys.
fn hash(words: impl IntoIterator<Item = u32>) -> u64 {
    /// FNV-1a's 64-bit offset basis and prime.
    const BASIS: u64 = 0xCBF2_9CE4_8422_2325;
    const PRIME: u64 = 0x0000_0100_0000_01B3;
    let mut h = BASIS;
    for word in words {
        for byte in word.to_le_bytes() {
            h = (h ^ u64::from(byte)).wrapping_mul(PRIME);
        }
    }
    h
}

fn float_bits(values: &[[f32; 4]]) -> u64 {
    hash(values.iter().flatten().map(|f| f.to_bits()))
}

/// What one kind's comparison found: files read both ways, files neither reads, faults.
#[derive(Default)]
struct Tally {
    files: usize,
    unread: usize,
    refused_both: usize,
    compared: usize,
    faults: Vec<String>,
}

impl Tally {
    fn fault(&mut self, file: &str, what: String) {
        self.faults.push(format!("{file}: {what}"));
    }

    /// Prints the counts and fails on the first faults, after at least `least` files compared.
    fn finish(self, kind: &str, least: usize) {
        println!(
            "{kind}: {} files, {} not readable from the install, {} refused by both, {} values compared, {} faults",
            self.files,
            self.unread,
            self.refused_both,
            self.compared,
            self.faults.len()
        );
        assert!(
            self.faults.is_empty(),
            "{kind}: {} faults, the first: {:#?}",
            self.faults.len(),
            &self.faults[..self.faults.len().min(12)]
        );
        assert!(self.files >= least, "{kind}: only {} files read", self.files);
    }
}

/// The usages paragon-assets asks of a chunk, as both readers number them.
const USAGES: [(paragon_assets::Usage, mesh::Usage); 8] = [
    (paragon_assets::Usage::Position, mesh::Usage::Position),
    (paragon_assets::Usage::BlendWeight, mesh::Usage::BlendWeight),
    (paragon_assets::Usage::BlendIndices, mesh::Usage::BlendIndices),
    (paragon_assets::Usage::Normal, mesh::Usage::Normal),
    (paragon_assets::Usage::TexCoord, mesh::Usage::TexCoord),
    (paragon_assets::Usage::Tangent, mesh::Usage::Tangent),
    (paragon_assets::Usage::Binormal, mesh::Usage::Binormal),
    (paragon_assets::Usage::Color, mesh::Usage::Color),
];

/// The usage indices asked of each usage: the game's meshes use 0 to 3 (texture coordinates), past them none.
const USAGE_INDICES: u8 = 8;

/// The `.msh` files the install reads, at the least (DAOLib's survey: 12,139 the game takes).
const MESHES_AT_LEAST: usize = 10_000;

/// Every mesh the install reads shall be read alike by both readers: the same chunks with the same names, vertex
/// counts and boxes; for each usage paragon-assets asks, the same format and the same values for every vertex; the same
/// blend indices; the same indices. A file one refuses the other shall refuse.
#[test]
fn the_installs_meshes_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    for name in names(&index, "msh") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (paragon_assets::Mesh::parse(&bytes), mesh::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(
                    &name,
                    format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                );
                continue;
            }
        };
        if theirs.chunk_count() as usize != ours.chunks.len() {
            t.fault(
                &name,
                format!("{} chunks, ours {}", theirs.chunk_count(), ours.chunks.len()),
            );
            continue;
        }
        for (at, chunk) in ours.chunks.iter().enumerate() {
            let c = at as u32;
            let mut differs = |field: &str| t.fault(&name, format!("chunk {at} ({}): {field}", chunk.name));
            if theirs.chunk_name(c) != chunk.name {
                differs("name");
            }
            if theirs.vertex_count(c) != chunk.vertex_count {
                differs("vertex count");
            }
            let bounds = chunk.bounds.map(|b| (b.box_min, b.box_max));
            if theirs.bounds(c) != bounds {
                differs("bounds");
            }
            let indices = theirs.indices(c).ok();
            if indices.as_deref().map(|i| hash(i.iter().copied())) != Some(hash(chunk.indices())) {
                differs("indices");
            }
            for (their_usage, our_usage) in USAGES {
                for usage_index in 0..USAGE_INDICES {
                    let element = chunk.find(our_usage, usage_index);
                    let their_format = theirs.format(c, their_usage, usage_index);
                    if their_format != element.map(|e| e.format as u8) {
                        differs(&format!("{our_usage:?} {usage_index}'s format"));
                    }
                    // Neither has the element: no values to ask for (paragon-assets makes room for them before it asks).
                    if their_format.is_none() && element.is_none() {
                        continue;
                    }
                    let their_values = theirs.floats(c, their_usage, usage_index);
                    let our_values = element.and_then(|e| chunk.floats(e));
                    let same = match (&their_values, &our_values) {
                        (Some(a), Some(b)) => float_bits(a) == float_bits(b),
                        (None, None) => true,
                        // A chunk of no vertices gives no values either way.
                        (Some(a), None) | (None, Some(a)) => chunk.vertex_count == 0 && a.is_empty(),
                    };
                    if !same {
                        differs(&format!("{our_usage:?} {usage_index}'s values"));
                    }
                }
            }
            let blend = chunk.find(mesh::Usage::BlendIndices, 0).and_then(|e| chunk.shorts(e));
            let their_blend = theirs.blend_indices(c);
            let blend_hash = |v: &[[i16; 4]]| hash(v.iter().flatten().map(|s| *s as u16 as u32));
            if their_blend.as_deref().map(blend_hash) != blend.as_deref().map(blend_hash)
                && !(chunk.vertex_count == 0 && their_blend.is_some_and(|b| b.is_empty()))
            {
                differs("blend indices");
            }
            t.compared += 1;
        }
    }
    t.finish("meshes", MESHES_AT_LEAST);
}

/// The `.mmh` files the install reads, at the least: every mesh has one.
const MODELS_AT_LEAST: usize = 10_000;

/// A model's node as paragon-assets gives it, from ours: its scale 1 where the file has none, its mesh's flags as the shim
/// passes them.
fn their_view_of(node: &model::Node) -> String {
    let mesh = node.mesh.as_ref().map(|m| {
        (
            &m.chunk,
            &m.material,
            &m.part,
            &m.bones_used,
            m.cut_away,
            m.use_variation_tint,
            m.casts_runtime_shadow,
        )
    });
    let trail = node.trail.as_ref().map(|t| {
        (
            &t.material,
            t.segment_length.to_bits(),
            t.duration.to_bits(),
            t.use_variation_tint,
        )
    });
    format!(
        "{} {} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        node.name,
        node.kind,
        node.parent,
        node.translation.map(f32::to_bits),
        node.rotation.map(f32::to_bits),
        node.scale.unwrap_or(1.0).to_bits(),
        node.bone,
        mesh,
        trail
    )
}

fn their_node(node: &paragon_assets::Node) -> String {
    let mesh = node.mesh.as_ref().map(|m| {
        (
            &m.chunk,
            &m.material,
            &m.part,
            &m.bones_used,
            m.cut_away,
            m.use_variation_tint,
            m.casts_shadow,
        )
    });
    let trail = node.trail.as_ref().map(|t| {
        (
            &t.material,
            t.segment_length.to_bits(),
            t.duration.to_bits(),
            t.use_variation_tint,
        )
    });
    format!(
        "{} {} {:?} {:?} {:?} {:?} {:?} {:?} {:?}",
        node.name,
        node.kind,
        node.parent,
        node.translation.map(f32::to_bits),
        node.rotation.map(f32::to_bits),
        node.scale.to_bits(),
        node.bone,
        mesh,
        trail
    )
}

/// Our cloth as paragon-assets passes one: only with a mesh at rest that has places and whole indices; its places, its
/// first texture coordinates (0 where it has none) and indices; an attachment's vertex none for the file's null.
fn our_cloth(cloth: &model::Cloth) -> Option<String> {
    let rest = cloth.rest.as_ref()?;
    let places = rest.floats(rest.find(mesh::Usage::Position, 0)?)?;
    let uvs = rest
        .find(mesh::Usage::TexCoord, 0)
        .and_then(|e| rest.floats(e))
        .unwrap_or_default();
    let uvs: Vec<[f32; 2]> = (0..places.len())
        .map(|i| uvs.get(i).map_or([0.0; 2], |uv| [uv[0], uv[1]]))
        .collect();
    let attachments: Vec<_> = cloth
        .attachments
        .iter()
        .map(|a| {
            (
                a.kind,
                (a.vertex != u32::MAX).then_some(a.vertex),
                a.two_way,
                a.tearable,
                &a.shape,
                a.local_position.map(|p| p.map(f32::to_bits)),
            )
        })
        .collect();
    Some(format!(
        "{} {:?} {} {:?} {:x} {:x} {:x} {:x} {:x} {:x}",
        cloth.material,
        [
            cloth.stretching_stiffness,
            cloth.bending_stiffness,
            cloth.damping_coefficient,
            cloth.density
        ]
        .map(f32::to_bits),
        cloth.solver_iterations,
        cloth.external_acceleration.map(f32::to_bits),
        cloth.flags,
        hash(places.iter().flat_map(|p| [p[0], p[1], p[2]]).map(f32::to_bits)),
        hash(uvs.iter().flatten().map(|f| f.to_bits())),
        hash(rest.indices()),
        hash(
            attachments
                .iter()
                .map(|a| format!("{a:?}"))
                .flat_map(String::into_bytes)
                .map(u32::from)
        ),
        attachments.len()
    ))
}

fn their_cloth(cloth: &paragon_assets::Cloth) -> String {
    let attachments: Vec<_> = cloth
        .attachments
        .iter()
        .map(|a| {
            (
                a.kind,
                a.vertex,
                a.two_way,
                a.tearable,
                &a.shape,
                a.local_position.map(|p| p.map(f32::to_bits)),
            )
        })
        .collect();
    format!(
        "{} {:?} {} {:?} {:x} {:x} {:x} {:x} {:x} {:x}",
        cloth.material,
        [
            cloth.stretching_stiffness,
            cloth.bending_stiffness,
            cloth.damping,
            cloth.density
        ]
        .map(f32::to_bits),
        cloth.solver_iterations,
        cloth.external_acceleration.map(f32::to_bits),
        cloth.flags,
        hash(cloth.positions.iter().flatten().map(|f| f.to_bits())),
        hash(cloth.uvs.iter().flatten().map(|f| f.to_bits())),
        hash(cloth.indices.iter().copied()),
        hash(
            attachments
                .iter()
                .map(|a| format!("{a:?}"))
                .flat_map(String::into_bytes)
                .map(u32::from)
        ),
        attachments.len()
    )
}

/// Every model hierarchy the install reads shall be read alike by both readers: the same name and mesh file; the
/// same nodes in the same order, each with its name, kind, parent, transform, bone, mesh (chunk, material, id, bones
/// used, flags) and weapon trail; the same cloths, with their parameters, flags, mesh at rest (by hash) and
/// attachments; the same node for each bone. A file one refuses the other shall refuse.
#[test]
fn the_installs_models_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    let mut cloths = 0usize;
    for name in names(&index, "mmh") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (paragon_assets::Model::parse(&bytes), model::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(
                    &name,
                    format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                );
                continue;
            }
        };
        if (theirs.name(), theirs.mesh_file()) != (ours.name.clone(), ours.mesh_file.clone()) {
            t.fault(&name, "name or mesh file".into());
        }
        let nodes = theirs.nodes();
        if nodes.len() != ours.nodes.len() {
            t.fault(&name, format!("{} nodes, ours {}", nodes.len(), ours.nodes.len()));
            continue;
        }
        for (at, (their, our)) in nodes.iter().zip(&ours.nodes).enumerate() {
            let (a, b) = (their_node(their), their_view_of(our));
            if a != b {
                t.fault(&name, format!("node {at}: DAOLib {a}, ours {b}"));
            }
            let (a, b) = (
                theirs.cloth(at).map(|c| their_cloth(&c)),
                our.cloth.as_ref().and_then(our_cloth),
            );
            if a != b {
                t.fault(&name, format!("node {at}'s cloth: DAOLib {a:?}, ours {b:?}"));
            }
            cloths += usize::from(b.is_some());
            t.compared += 1;
        }
        if theirs.bones() != ours.bones().collect::<Vec<_>>() {
            t.fault(&name, "bones".into());
        }
    }
    println!("{cloths} cloths compared");
    t.finish("models", MODELS_AT_LEAST);
}

/// The `.mao` files the install reads, at the least (DAOLib's reading with DAOElgaraShaders': 2,632).
const MATERIALS_AT_LEAST: usize = 2_000;

/// A value's floats as paragon-assets writes them (`%.9g`, which gives a float back whole), each its bits; a NaN, which
/// the C library writes in words of its own, as the one NaN.
fn their_numbers(text: &str) -> Vec<u32> {
    text.split_whitespace()
        .map(|n| {
            if n.to_ascii_lowercase().contains("nan") {
                f32::NAN.to_bits()
            } else {
                n.parse::<f32>().map_or(u32::MAX, f32::to_bits)
            }
        })
        .collect()
}

fn our_numbers(value: &mao::Value) -> Vec<u32> {
    let bits = |f: &f32| if f.is_nan() { f32::NAN.to_bits() } else { f.to_bits() };
    match value {
        mao::Value::Float(f) => vec![bits(f)],
        mao::Value::Vector4(v) => v.iter().map(bits).collect(),
        mao::Value::Vector4Array(v) => v.iter().flatten().map(bits).collect(),
        mao::Value::Matrix4x4(m) => m.iter().map(bits).collect(),
        mao::Value::SoundType(n) => vec![(*n as f32).to_bits()],
    }
}

/// Every material object the install reads shall be read alike by both readers: the same definition and semantic,
/// the same textures (slot, resource, request) in order, and the same parameters (element, name, every number) in
/// order. A file one refuses the other shall refuse.
#[test]
fn the_installs_material_objects_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    for name in names(&index, "mao") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (paragon_assets::Mao::parse(&bytes), mao::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(
                    &name,
                    format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                );
                continue;
            }
        };
        if (theirs.material(), theirs.semantic()) != (ours.material.clone(), ours.default_semantic.clone()) {
            t.fault(&name, "material or semantic".into());
        }
        let their_textures: Vec<_> = theirs
            .textures()
            .into_iter()
            .map(|x| (x.slot, x.resource, x.requires_id))
            .collect();
        let our_textures: Vec<_> = ours
            .textures
            .iter()
            .map(|x| (x.slot.clone(), x.resource.clone(), x.requires_id))
            .collect();
        if their_textures != our_textures {
            t.fault(
                &name,
                format!("textures: DAOLib {their_textures:?}, ours {our_textures:?}"),
            );
        }
        let their_parameters: Vec<_> = theirs
            .parameters()
            .into_iter()
            .map(|p| (p.kind, p.name, their_numbers(&p.value)))
            .collect();
        let our_parameters: Vec<_> = ours
            .parameters
            .iter()
            .map(|p| (p.value.element().to_owned(), p.name.clone(), our_numbers(&p.value)))
            .collect();
        if their_parameters != our_parameters {
            t.fault(
                &name,
                format!("parameters: DAOLib {their_parameters:?}, ours {our_parameters:?}"),
            );
        }
        t.compared += their_textures.len() + their_parameters.len();
    }
    t.finish("material objects", MATERIALS_AT_LEAST);
}

/// The `.ani` files the install reads, at the least (DAOLib's reading: 4,518 the game takes).
const CLIPS_AT_LEAST: usize = 4_000;
/// The `.evt` files, at the least (DAOLib's reading: 3,161).
const EVENT_FILES_AT_LEAST: usize = 1_000;

/// How far apart a rotation key's parts may be: the exe's step and order of sums, which paragon-formats follows, and
/// DAOLib's may differ in a float's last places.
const ROTATION_TOLERANCE: f32 = 1e-6;

/// Every clip the install reads shall be read alike by both readers: the same length and flags, the same channels
/// (node, what, whether a rotation) and the same keys: each time bit for bit, each rotation within
/// [`ROTATION_TOLERANCE`], each other value bit for bit. A file one refuses the other shall refuse.
#[test]
fn the_installs_clips_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    for name in names(&index, "ani") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (paragon_assets::Clip::parse(&bytes), clip::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(
                    &name,
                    format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                );
                continue;
            }
        };
        let flags = |length: f32, a: bool, o: bool, i: bool| (length.to_bits(), a, o, i);
        if flags(theirs.length, theirs.additive, theirs.is_override, theirs.ignore_scale)
            != flags(ours.length, ours.additive, ours.is_override, ours.ignore_scale)
        {
            t.fault(&name, "length or flags".into());
        }
        if theirs.channels.len() != ours.channels.len() {
            t.fault(
                &name,
                format!("{} channels, ours {}", theirs.channels.len(), ours.channels.len()),
            );
            continue;
        }
        for (at, (their, our)) in theirs.channels.iter().zip(&ours.channels).enumerate() {
            let mut differs = |what: String| t.fault(&name, format!("channel {at} ({}): {what}", our.name));
            if (&their.node, &their.what, their.is_rotation) != (&our.node, &our.what, our.is_rotation()) {
                differs("node, what or kind".into());
            }
            if their.keys.len() != our.keys.len() {
                differs(format!("{} keys, ours {}", their.keys.len(), our.keys.len()));
                continue;
            }
            for (k, ((time, value), key)) in their.keys.iter().zip(&our.keys).enumerate() {
                let same_value = if our.is_rotation() {
                    value
                        .iter()
                        .zip(key.value)
                        .all(|(a, b)| (a - b).abs() <= ROTATION_TOLERANCE)
                } else {
                    value.map(f32::to_bits) == key.value.map(f32::to_bits)
                };
                if time.to_bits() != key.time.to_bits() || !same_value {
                    differs(format!(
                        "key {k}: DAOLib ({time}, {value:?}), ours ({}, {:?})",
                        key.time, key.value
                    ));
                    break;
                }
            }
            t.compared += 1;
        }
    }
    t.finish("clips", CLIPS_AT_LEAST);
}

/// Every clip's events file the install reads shall be read alike by both readers: the same events in the same order,
/// each its time bit for bit, its id, target and text. A file one refuses the other shall refuse.
#[test]
fn the_installs_clip_events_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    for name in names(&index, "evt") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (paragon_assets::clip_events(&bytes), clip::events(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(
                    &name,
                    format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                );
                continue;
            }
        };
        let theirs: Vec<_> = theirs
            .iter()
            .map(|e| (e.time.to_bits(), e.id, e.target, e.text.clone()))
            .collect();
        let ours: Vec<_> = ours
            .iter()
            .map(|e| (e.time.to_bits(), e.id, e.target, e.text.clone()))
            .collect();
        if theirs != ours {
            t.fault(&name, format!("DAOLib {theirs:?}, ours {ours:?}"));
        }
        t.compared += ours.len();
    }
    t.finish("clip events", EVENT_FILES_AT_LEAST);
}

/// The `.gad` files the install reads, at the least: one beside most creatures' clips.
const ROOT_MOTIONS_AT_LEAST: usize = 1_000;

/// How far DAOLib's turn at a key's time may be from the key: its slerp at a fraction of 0 weighs the key by a sine's
/// ratio, which is 1 to a float's last places.
const SLERP_TOLERANCE: f32 = 1e-5;

/// The key DAOLib's sampler stands on at a key's time (`KeysAround` in its Gad.cpp, 0x00A38DE0): the first key up to
/// its time, else the last key before the first one past the time, else the last.
fn key_at(times: &[f32], time: f32) -> usize {
    if times.first().is_none_or(|first| time <= *first) {
        return 0;
    }
    times.iter().skip(1).position(|t| *t > time).unwrap_or(times.len() - 1)
}

/// Every root motion the install reads shall be read alike by both readers: the same length, the same flag, the same
/// travel (the last translation key less the first), and at each key's time the same place, bit for bit, and the
/// same turn, within [`SLERP_TOLERANCE`]; none where there are no keys. A file one refuses the other shall refuse.
#[test]
fn the_installs_root_motions_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut t = Tally::default();
    for name in names(&index, "gad") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        let (theirs, ours) = match (paragon_assets::Gad::parse(&bytes), gad::read(&bytes)) {
            (Ok(theirs), Ok(ours)) => (theirs, ours),
            (Err(_), Err(_)) => {
                t.refused_both += 1;
                continue;
            }
            (theirs, ours) => {
                t.fault(
                    &name,
                    format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                );
                continue;
            }
        };
        if (theirs.length().to_bits(), theirs.has_gob_anim()) != (ours.length.to_bits(), ours.has_gob_anim) {
            t.fault(&name, "length or flag".into());
        }
        let travel = match (ours.translation.first(), ours.translation.last()) {
            (Some(first), Some(last)) => [0, 1, 2].map(|i| last.position[i] - first.position[i]),
            _ => [0.0; 3],
        };
        if theirs.travel().map(f32::to_bits) != travel.map(f32::to_bits) {
            t.fault(&name, format!("travel: DAOLib {:?}, ours {travel:?}", theirs.travel()));
        }
        let times: Vec<f32> = ours.translation.iter().map(|k| k.time).collect();
        for key in &ours.translation {
            let expected = ours.translation[key_at(&times, key.time)].position;
            if theirs.position_at(key.time).map(|p| p.map(f32::to_bits)) != Some(expected.map(f32::to_bits)) {
                t.fault(&name, format!("place at {}", key.time));
                break;
            }
        }
        let times: Vec<f32> = ours.rotation.iter().map(|k| k.time).collect();
        for key in &ours.rotation {
            let expected = ours.rotation[key_at(&times, key.time)].orientation;
            let near = theirs.orientation_at(key.time).is_some_and(|q| {
                // The slerp may give the key's opposite, the same turn.
                let sign = if q.iter().zip(expected).map(|(a, b)| a * b).sum::<f32>() < 0.0 {
                    -1.0
                } else {
                    1.0
                };
                q.iter()
                    .zip(expected)
                    .all(|(a, b)| (a * sign - b).abs() <= SLERP_TOLERANCE)
            });
            if !near {
                t.fault(&name, format!("turn at {}", key.time));
                break;
            }
        }
        if ours.translation.is_empty() != theirs.position_at(0.0).is_none()
            || ours.rotation.is_empty() != theirs.orientation_at(0.0).is_none()
        {
            t.fault(&name, "keys where the other has none".into());
        }
        t.compared += ours.translation.len() + ours.rotation.len();
    }
    t.finish("root motions", ROOT_MOTIONS_AT_LEAST);
}

/// The creature trees the install reads, at the least (DAOLib's reading: 1,112 the game takes).
const TREES_AT_LEAST: usize = 1_000;
/// The animation tables' worksheet in m2da_base, whose AnimName names a tree's node.
const ANIMATIONS: i32 = 0;
/// The first bytes of a GFF file: a creature's tree; a room's is XML.
const GFF: &[u8] = b"GFF ";

/// Every blend tree the install reads shall be read alike by both readers. A creature's: read by both or by neither;
/// each node's name finding the same clip (the first node of the name, in any case; none for a node without a clip);
/// and for each node's name an animation row names, the same flags. A room's: the same nodes, each found by its name
/// with the same clip, speed and NoLoop. A name no node has shall find none in either.
#[test]
fn the_installs_blend_trees_read_as_daolib_reads_them() {
    let Some(index) = install() else { return };
    let mut rows: HashMap<String, i32> = HashMap::new();
    for id in index.worksheet_rows(ANIMATIONS).expect("the animation tables") {
        if let Ok(paragon_data::tables::Cell::Text(name)) = index.worksheet_cell(ANIMATIONS, id, "AnimName") {
            rows.entry(name.to_ascii_lowercase()).or_insert(id);
        }
    }
    let any_row = *rows.values().min().expect("an animation row");
    let mut t = Tally::default();
    let mut rooms = 0usize;
    for name in names(&index, "anb") {
        let Ok(bytes) = index.read(&name) else {
            t.unread += 1;
            continue;
        };
        t.files += 1;
        if !bytes.starts_with(GFF) {
            rooms += 1;
            let (theirs, ours) = match (paragon_assets::RoomAnimTree::parse(&bytes), anb::read_room(&bytes)) {
                (Ok(theirs), Ok(ours)) => (theirs, ours),
                (Err(_), Err(_)) => {
                    t.refused_both += 1;
                    continue;
                }
                (theirs, ours) => {
                    t.fault(
                        &name,
                        format!("DAOLib read: {}, ours: {:?}", theirs.is_ok(), ours.err()),
                    );
                    continue;
                }
            };
            for node in ours.nodes.iter().map(|n| n.name.as_str()).chain(["no such node"]) {
                let mine = ours.find(node).map(|n| (n.file.clone(), n.speed.to_bits(), n.no_loop));
                let their = theirs.find(node).map(|n| (n.clip, n.speed.to_bits(), n.no_loop));
                if mine != their {
                    t.fault(&name, format!("room node {node}: DAOLib {their:?}, ours {mine:?}"));
                }
                t.compared += 1;
            }
            continue;
        }
        let ours = anb::read(&bytes);
        let their_read = index.anim_clip_flags_in_tree(&name, any_row).is_some();
        let ours = match ours {
            Ok(ours) if their_read => ours,
            Err(_) if !their_read => {
                t.refused_both += 1;
                continue;
            }
            ours => {
                t.fault(&name, format!("DAOLib read: {their_read}, ours: {:?}", ours.err()));
                continue;
            }
        };
        let mut seen = BTreeSet::new();
        for node in ours.nodes.iter().map(|n| n.name.as_str()).chain(["no such node"]) {
            if !seen.insert(node.to_ascii_lowercase()) {
                continue;
            }
            let found = ours.find(node);
            let mine = found.filter(|n| !n.file.is_empty()).map(|n| n.file.clone());
            if index.tree_node_clip(&name, node) != mine {
                t.fault(&name, format!("node {node}'s clip: ours {mine:?}"));
            }
            if let (Some(found), Some(&row)) = (found, rows.get(&node.to_ascii_lowercase()))
                && index.anim_clip_flags_in_tree(&name, row) != Some(Some(found.flags))
            {
                t.fault(&name, format!("node {node}'s flags: ours {}", found.flags));
            }
            t.compared += 1;
        }
    }
    println!("{rooms} of the blend trees are rooms'");
    t.finish("blend trees", TREES_AT_LEAST);
}
