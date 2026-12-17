//! Engine-facing model and animation data against the fields of the installed game files.
//! Compare floating-point data by its bits and sample the root motion at every key.
//! Skipped where there is no install (PARAGON_GAME names another).

use std::collections::{BTreeSet, HashMap};

use paragon_assets::Index;
use paragon_data::tables::Tables;
use paragon_formats::{anb, clip, gad, mao, mesh, model};

fn install() -> Option<Index> {
    let game = paragon_assets::game_install();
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
        let read = self.files - self.refused_both;
        assert!(read >= least, "{kind}: only {read} files read");
        assert!(self.compared > 0, "{kind}: no values compared");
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
fn installed_meshes_retain_their_authored_fields() {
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
                t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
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

/// Compare the MMH fields the renderer consumes, including hooks, shadow casting and VFX meshes.
fn same_node(asset: &paragon_assets::Node, file: &model::Node) -> bool {
    let mesh = match (&asset.mesh, &file.mesh) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.chunk == b.chunk
                && a.material == b.material
                && a.part == b.part
                && a.bones_used == b.bones_used
                && a.cut_away == b.cut_away
                && a.use_variation_tint == b.use_variation_tint
                && a.casts_shadow == b.casts_runtime_shadow
                && a.is_vfx_mesh == b.is_vfx_mesh
        }
        _ => false,
    };
    let trail = match (&asset.trail, &file.trail) {
        (None, None) => true,
        (Some(a), Some(b)) => {
            a.material == b.material
                && a.segment_length.to_bits() == b.segment_length.to_bits()
                && a.duration.to_bits() == b.duration.to_bits()
                && a.use_variation_tint == b.use_variation_tint
        }
        _ => false,
    };
    asset.name == file.name
        && asset.kind == file.kind
        && asset.parent == file.parent
        && asset.translation.map(f32::to_bits) == file.translation.map(f32::to_bits)
        && asset.rotation.map(f32::to_bits) == file.rotation.map(f32::to_bits)
        && asset.scale.to_bits() == file.scale.unwrap_or(1.0).to_bits()
        && asset.bone == file.bone
        && asset.crust_hook == file.crust_hook
        && mesh
        && trail
}

/// PhysicsCloth::AttachToShapes (0x008304F0) uses each vertex, attachment flag, shape and local point.
/// The rest mesh uses XYZ and the first pair of texture coordinates for each vertex.
fn same_cloth(asset: Option<&paragon_assets::Cloth>, file: Option<&model::Cloth>) -> bool {
    let Some((file, rest, places)) = file.and_then(|c| {
        let rest = c.rest.as_ref()?;
        Some((c, rest, rest.floats(rest.find(mesh::Usage::Position, 0)?)?))
    }) else {
        return asset.is_none();
    };
    let Some(asset) = asset else { return false };
    let coords = rest
        .find(mesh::Usage::TexCoord, 0)
        .and_then(|e| rest.floats(e))
        .unwrap_or_default();
    asset.material == file.material
        && asset.stretching_stiffness.to_bits() == file.stretching_stiffness.to_bits()
        && asset.bending_stiffness.to_bits() == file.bending_stiffness.to_bits()
        && asset.damping.to_bits() == file.damping_coefficient.to_bits()
        && asset.density.to_bits() == file.density.to_bits()
        && asset.solver_iterations == file.solver_iterations
        && asset.external_acceleration.map(f32::to_bits) == file.external_acceleration.map(f32::to_bits)
        && asset.flags == file.flags
        && asset.positions.len() == places.len()
        && asset.uvs.len() == places.len()
        && asset.indices == rest.indices()
        && places.iter().enumerate().all(|(i, p)| {
            let uv = coords.get(i).map_or([0.0; 2], |v| [v[0], v[1]]);
            asset.positions[i].map(f32::to_bits) == [p[0], p[1], p[2]].map(f32::to_bits)
                && asset.uvs[i].map(f32::to_bits) == uv.map(f32::to_bits)
        })
        && asset.attachments.len() == file.attachments.len()
        && asset.attachments.iter().zip(&file.attachments).all(|(a, b)| {
            a.kind == b.kind
                && a.vertex == (b.vertex != u32::MAX).then_some(b.vertex)
                && a.two_way == b.two_way
                && a.tearable == b.tearable
                && a.shape == b.shape
                && a.local_position.map(|p| p.map(f32::to_bits)) == b.local_position.map(|p| p.map(f32::to_bits))
        })
}

/// Every model hierarchy the install reads shall be read alike by both readers: the same name and mesh file; the
/// same nodes in the same order, each with its name, kind, parent, transform, bone, mesh (chunk, material, id, bones
/// used, flags) and weapon trail; the same cloths, with their parameters, flags, mesh at rest and
/// attachments; the same node for each bone. A file one refuses the other shall refuse.
#[test]
fn installed_models_retain_their_authored_fields() {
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
                t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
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
            if !same_node(their, our) {
                t.fault(&name, format!("node {at} differs from the MMH"));
            }
            let cloth = theirs.cloth(at);
            if !same_cloth(cloth.as_ref(), our.cloth.as_ref()) {
                t.fault(&name, format!("node {at}'s cloth differs from the MMH"));
            }
            cloths += usize::from(cloth.is_some());
            t.compared += 1;
        }
        if theirs.bones() != ours.bones().collect::<Vec<_>>() {
            t.fault(&name, "bones".into());
        }
    }
    assert!(cloths > 0, "no banner or flag cloth was loaded");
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
fn installed_material_objects_retain_their_authored_fields() {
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
                t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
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
                format!("textures: asset {their_textures:?}, ours {our_textures:?}"),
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
                format!("parameters: asset {their_parameters:?}, ours {our_parameters:?}"),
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

/// Every clip the install reads shall be read alike by both readers: the same length and flags, the same channels
/// (node, what, whether a rotation) and the same keys: each time bit for bit, each value bit for bit. A file one refuses the other shall refuse.
#[test]
fn installed_clips_retain_their_authored_fields() {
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
                t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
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
                let same_value = value.map(f32::to_bits) == key.value.map(f32::to_bits);
                if time.to_bits() != key.time.to_bits() || !same_value {
                    differs(format!(
                        "key {k}: asset ({time}, {value:?}), ours ({}, {:?})",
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
fn installed_clip_events_retain_their_authored_fields() {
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
                t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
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
        // AnimationEventTarget (4018) is 1 throughout the shipped EVT files.
        if theirs != ours || theirs.iter().any(|event| event.2 != 1) {
            t.fault(&name, format!("asset {theirs:?}, file {ours:?}"));
        }
        t.compared += ours.len();
    }
    t.finish("clip events", EVENT_FILES_AT_LEAST);
}

/// The `.gad` files the install reads, at the least: one beside most creatures' clips.
const ROOT_MOTIONS_AT_LEAST: usize = 1_000;

/// How far the sampled value at a key's time may be from the key, relative to its size where that is past 1: slerp at a
/// fraction of 0 weighs the key by a sine's ratio, and `InterpolateVectorKeys` (0x00A38C60) by the span times its
/// reciprocal, each 1 to a float's last places.
const SLERP_TOLERANCE: f32 = 1e-5;

/// The key at a sample time (0x00A38DE0): the last key at or before the time, the first before it.
fn key_at(times: &[f32], time: f32) -> usize {
    times.iter().rposition(|t| *t <= time).unwrap_or(0)
}

/// Every root motion the install reads shall be read alike by both readers: the same length, the same flag, the same
/// travel (the last translation key less the first), and at each key's time the same place and the same turn, within
/// [`SLERP_TOLERANCE`]; none where there are no keys. A file one refuses the other shall refuse.
#[test]
fn installed_root_motions_retain_their_authored_fields() {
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
                t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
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
            t.fault(&name, format!("travel: asset {:?}, ours {travel:?}", theirs.travel()));
        }
        let times: Vec<f32> = ours.translation.iter().map(|k| k.time).collect();
        for key in &ours.translation {
            let expected = ours.translation[key_at(&times, key.time)].position;
            let near = theirs.position_at(key.time).is_some_and(|p| {
                p.iter()
                    .zip(expected)
                    .all(|(a, b)| (a - b).abs() <= SLERP_TOLERANCE * b.abs().max(1.0))
            });
            if !near {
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
fn installed_blend_trees_retain_their_authored_fields() {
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
                    t.fault(&name, format!("asset read: {}, ours: {:?}", theirs.is_ok(), ours.err()));
                    continue;
                }
            };
            for node in ours.nodes.iter().map(|n| n.name.as_str()).chain(["no such node"]) {
                let mine = ours
                    .nodes
                    .iter()
                    .find(|n| n.name.eq_ignore_ascii_case(node))
                    .map(|n| (n.file.clone(), n.speed.to_bits(), n.no_loop));
                let their = theirs.find(node).map(|n| (n.clip, n.speed.to_bits(), n.no_loop));
                if mine != their {
                    t.fault(&name, format!("room node {node}: asset {their:?}, ours {mine:?}"));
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
                t.fault(&name, format!("asset read: {their_read}, ours: {:?}", ours.err()));
                continue;
            }
        };
        let mut seen = BTreeSet::new();
        for node in ours.nodes.iter().map(|n| n.name.as_str()).chain(["no such node"]) {
            if !seen.insert(node.to_ascii_lowercase()) {
                continue;
            }
            let found = ours.nodes.iter().find(|n| n.name.eq_ignore_ascii_case(node));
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
