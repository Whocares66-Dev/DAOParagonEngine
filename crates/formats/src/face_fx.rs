//! A FaceFX file out of the game's files, over bytes: a spoken line's face (`.fxe`, an animation set of curves) and an
//! actor (`.fxa`: the bones the face moves, the face graph, the phoneme map).
//!
//! Sources: DAOLib's reading (`src/dao/core/FaceFx.h`, `FaceFx.cpp`, DAOLib #206, #252), from all 797 `.fxe` and the
//! `.fxa` actors in the game's archives (OC3 Entertainment FaceFX SDK 1.7, archive version 1710), and the exe's own
//! serializers and evaluators (`FxActor::Serialize` 0x00A0AD00, `FxAnimSet` 0x00A0B640, `FxAnim` 0x00A0D330,
//! `FxAnimCurve::Evaluate` 0x00A16890, `FxFaceGraph::Update` 0x00A19B60, bone update 0x0084F550).

use std::collections::HashMap;

use crate::bytes::ReadError;

const ARCHIVE_VERSION: u32 = 1710;
const EPSILON: f32 = f32::EPSILON; // 1.1920929e-7, the exe's 0xB2B574
const CORRECTIVE: u32 = 9;
const MATERIAL_TARGET: u32 = 8;

/// The archive's header: the licensee, the class versions the objects are laid out by, and the name table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// 1710 in the game's files.
    pub archive_version: u32,
    /// `"Bioware Edmonton"`.
    pub licensee: String,
    pub licensee_project: String,
    pub licensee_version: u32,
    /// Always 1.
    pub unknown_word: u16,
    pub class_versions: Vec<(String, u16)>,
    pub names: Vec<String>,
}

impl Header {
    /// Returns a class's version in the file, or `None`.
    pub fn class_version(&self, class_name: &str) -> Option<u16> {
        self.class_versions
            .iter()
            .find(|(name, _)| name == class_name)
            .map(|(_, ver)| *ver)
    }
}

/// One key of a curve.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct AnimKey {
    /// Seconds, from before the line's start.
    pub time: f32,
    /// About 0 to 1.
    pub value: f32,
    /// Value per second.
    pub slope_in: f32,
    /// Value per second.
    pub slope_out: f32,
}

/// Curve interpolation mode.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u32)]
pub enum Interpolation {
    /// Cubic Hermite, by the keys' slopes.
    #[default]
    Hermite = 0,
    Linear = 1,
}

/// A curve over one face graph node, named by it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimCurve {
    pub node_name: String,
    /// An [`Interpolation`] value, kept as read.
    pub interpolation: u32,
    pub keys: Vec<AnimKey>,
}

impl AnimCurve {
    /// Returns the curve's value at a time as `FxAnimCurve::Evaluate` (0x00A16890) does: 0 with no keys, the first
    /// value before the first key, the last after the last.
    pub fn evaluate(&self, time: f32) -> f32 {
        if self.keys.is_empty() {
            return 0.0;
        }
        if time <= self.keys[0].time || self.keys.len() == 1 {
            return self.keys[0].value;
        }
        if time >= self.keys[self.keys.len() - 1].time {
            return self.keys[self.keys.len() - 1].value;
        }
        // The first key past the time, so the one before it has time[i] <= t < time[i + 1].
        let after = self.keys.partition_point(|k| k.time <= time);
        if after == 0 {
            return self.keys[0].value;
        }
        if after >= self.keys.len() {
            return self.keys[self.keys.len() - 1].value;
        }
        let k0 = &self.keys[after - 1];
        let k1 = &self.keys[after];
        let dt = k1.time - k0.time;
        if dt <= 0.0 || dt.is_nan() {
            return k0.value;
        }
        let s = (time - k0.time) / dt;
        let d = k1.value - k0.value;
        if self.interpolation == Interpolation::Linear as u32 {
            return k0.value + (s * d);
        }
        // Any type other than Hermite (0) or Linear (1) gives 0 between keys.
        if self.interpolation != Interpolation::Hermite as u32 {
            return 0.0;
        }
        let m0 = k0.slope_out * dt;
        let m1 = k1.slope_in * dt;
        let cubic = (m0 + m1) - (2.0 * d);
        let quadratic = ((3.0 * d) - (2.0 * m0)) - m1;
        k0.value + (s * (m0 + (s * (quadratic + (s * cubic)))))
    }
}

/// A bone's weight in an animation; none are in the game's files.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimBoneWeight {
    pub bone: String,
    pub weight: f32,
}

/// An animation: the curves of one line.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anim {
    pub name: String,
    pub curves: Vec<AnimCurve>,
    /// Seconds.
    pub blend_in: f32,
    /// Seconds.
    pub blend_out: f32,
    pub bone_weights: Vec<AnimBoneWeight>,
    /// Empty in every file.
    pub reserved1: String,
    pub reserved2: String,
    /// `0xFFFFFFFF` in every file.
    pub tail: u32,
}

impl Anim {
    /// Returns the latest key's time over the curves, 0 with none.
    pub fn end_time(&self) -> f32 {
        let mut end = 0.0_f32;
        for c in &self.curves {
            if let Some(last) = c.keys.last() {
                end = end.max(last.time);
            }
        }
        end
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimGroup {
    pub name: String,
    pub anims: Vec<Anim>,
}

/// What an `.fxe` holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AnimSet {
    pub header: Header,
    /// The line, e.g. `"100007_m"`.
    pub name: String,
    pub second_slot: u32,
    pub groups: Vec<AnimGroup>,
}

/// A bone's transform: the reference pose, and a pose a node gives it.
#[derive(Clone, Debug, PartialEq)]
pub struct Bone {
    pub name: String,
    pub position: [f32; 3],
    /// `w, x, y, z`.
    pub rotation: [f32; 4],
    /// A pose's is a delta.
    pub scale: [f32; 3],
}

impl Default for Bone {
    fn default() -> Self {
        Self {
            name: String::new(),
            position: [0.0; 3],
            rotation: [1.0, 0.0, 0.0, 0.0],
            scale: [1.0; 3],
        }
    }
}

/// A pose a node gives a bone: scaled by the node's value, added to the reference.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BonePose {
    pub node_index: u32,
    pub pose: Bone,
}

/// A bone the face moves, with the poses the nodes give it.
#[derive(Clone, Debug, PartialEq)]
pub struct MasterBone {
    pub reference: Bone,
    /// The reference rotation's conjugate, `w, x, y, z`.
    pub conjugate: [f32; 4],
    pub unknown_index: u32,
    pub unknown_float: f32,
    pub poses: Vec<BonePose>,
}

impl Default for MasterBone {
    fn default() -> Self {
        Self {
            reference: Bone::default(),
            conjugate: [1.0, 0.0, 0.0, 0.0],
            unknown_index: 0,
            unknown_float: 1.0,
            poses: Vec::new(),
        }
    }
}

/// A link into a node from another, by a link function (1 linear, 2 quadratic, 3 cubic, 4 sqrt, 5 negate, 6 inverse, 7
/// one-clamp, 8 constant, 9 corrective, 10 clamped linear, 0 null).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceGraphLink {
    pub input_node: u32,
    pub function_id: u32,
    pub parameters: Vec<f32>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceGraphUserProperty {
    pub name: String,
    pub a: u32,
    pub b: u32,
    pub c: f32,
    pub strings: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceGraphNode {
    /// 0 combiner, 4 bone target, 8 material target.
    pub kind: u32,
    pub name: String,
    pub min: f32,
    pub min_reciprocal: f32,
    pub max: f32,
    pub max_reciprocal: f32,
    /// 0 sum, 1 multiply.
    pub input_operation: u32,
    pub links: Vec<FaceGraphLink>,
    pub user_properties: Vec<FaceGraphUserProperty>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PhonemeMapEntry {
    pub phoneme: u32,
    pub node: String,
    pub weight: f32,
}

/// What an `.fxa` holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Actor {
    pub header: Header,
    pub name: String,
    pub second_slot: u32,
    pub bones: Vec<MasterBone>,
    pub nodes: Vec<FaceGraphNode>,
    /// As the file's map holds it.
    pub node_index_by_name: Vec<(String, u32)>,
    pub default_group: AnimGroup,
    pub groups: Vec<AnimGroup>,
    pub phoneme_map: Vec<PhonemeMapEntry>,
    pub phoneme_names: Vec<String>,
}

impl Actor {
    /// Returns a node's index by its name from the file's map, or `None`.
    pub fn node_index(&self, node_name: &str) -> Option<u32> {
        self.node_index_by_name
            .iter()
            .find(|(name, _)| name == node_name)
            .map(|(_, idx)| *idx)
    }
}

/// A bone's transform after the face graph, as the bone update computes it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BoneTransform {
    pub position: [f32; 3],
    /// `w, x, y, z`: the turn on the reference, `rotation_delta` times it.
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    /// `w, x, y, z`: the turn from the reference, as the engine works it out.
    pub rotation_delta: [f32; 4],
    /// `x, y, z, w`: `rotation_delta` as the engine hands it to the node, `[x, z, y, -w]`.
    pub node_rotation: [f32; 4],
    /// `(position - reference) / 100` with y and z swapped, as the engine hands it to the node.
    pub position_delta: [f32; 3],
}

impl Default for BoneTransform {
    fn default() -> Self {
        Self {
            position: [0.0; 3],
            rotation: [1.0, 0.0, 0.0, 0.0],
            scale: [1.0; 3],
            rotation_delta: [1.0, 0.0, 0.0, 0.0],
            node_rotation: [0.0, 0.0, 0.0, -1.0],
            position_delta: [0.0; 3],
        }
    }
}

/// What a time of an animation makes of an actor's face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FaceState {
    /// By node index.
    pub node_values: Vec<f32>,
    /// `mml_fEmotionsMapWeight`'s slots, from the type 8 nodes by their `"Material parameter index"`.
    pub emotion_weights: [f32; 8],
    /// By master bone.
    pub bones: Vec<BoneTransform>,
}

/// Returns a link function's value for an input `x` and the link's parameters, by its id; ids above 10 give 0, and so
/// does the corrective (9), which the node handles.
pub fn link_function(function_id: u32, p: &[f32], x: f32) -> f32 {
    match function_id {
        1 => {
            // Linear: m * x + b
            if p.len() == 2 {
                (p[0] * x) + p[1]
            } else if p.len() == 1 {
                p[0] * x
            } else {
                x
            }
        }
        2 => param(p, 0, 1.0) * (x * x.abs()),
        3 => param(p, 0, 1.0) * (x * x * x),
        4 => {
            if x == 0.0 {
                0.0
            } else {
                param(p, 0, 1.0) * x.abs().sqrt().copysign(x)
            }
        }
        5 => -x,
        6 => {
            if x.abs() < EPSILON {
                0.0
            } else {
                1.0 / x
            }
        }
        7 => {
            if x <= 1.0 {
                1.0
            } else {
                1.0 / x
            }
        }
        8 => param(p, 0, 1.0),
        10 => {
            // ClampedLinear: m, clampx, clampy, clampdir
            if p.len() == 4 {
                let beyond = if p[3] > 0.0 { x > p[1] } else { x < p[1] };
                if beyond { (p[0] * (x - p[1])) + p[2] } else { p[2] }
            } else if p.len() == 1 {
                if x > 0.0 { p[0] * x } else { 0.0 }
            } else {
                x
            }
        }
        _ => 0.0,
    }
}

/// Returns every node's value at a time: the animation's curves set their nodes (found by name), then one pass in the
/// file's node order.
pub fn evaluate_graph(actor: &Actor, anim: &Anim, time: f32) -> Vec<f32> {
    let mut by_name: HashMap<&str, usize> = HashMap::with_capacity(actor.nodes.len());
    for (i, node) in actor.nodes.iter().enumerate() {
        by_name.entry(node.name.as_str()).or_insert(i);
    }
    let mut pending = vec![0.0_f32; actor.nodes.len()];
    for curve in &anim.curves {
        if let Some(&idx) = by_name.get(curve.node_name.as_str()) {
            pending[idx] = curve.evaluate(time);
        }
    }
    let mut values = vec![0.0_f32; actor.nodes.len()];
    for i in 0..actor.nodes.len() {
        values[i] = node_value(&actor.nodes[i], &actor.nodes, &values, pending[i]);
    }
    values
}

/// Returns the master bones' transforms for node values (from [`evaluate_graph`]).
pub fn evaluate_bones(actor: &Actor, node_values: &[f32]) -> Vec<BoneTransform> {
    actor.bones.iter().map(|bone| bone_at(bone, node_values)).collect()
}

/// Returns the face at a time of an animation, in seconds as the curves' keys are.
pub fn evaluate(actor: &Actor, anim: &Anim, time: f32) -> FaceState {
    let node_values = evaluate_graph(actor, anim, time);
    let bones = evaluate_bones(actor, &node_values);
    let mut emotion_weights = [0.0_f32; 8];
    for (i, node) in actor.nodes.iter().enumerate() {
        if node.kind != MATERIAL_TARGET {
            continue;
        }
        for property in &node.user_properties {
            if property.name == "Material parameter index"
                && let Some(slot) = emotion_weights.get_mut(property.b as usize)
            {
                *slot = node_values[i];
            }
        }
    }
    FaceState {
        node_values,
        emotion_weights,
        bones,
    }
}

/// Reads an `.fxe`, or returns [`ReadError`] on bytes that are not one or are cut or damaged.
pub fn read_anim_set(bytes: &[u8]) -> Result<AnimSet, ReadError> {
    let mut c = Cursor::new(bytes);
    let header = read_header(&mut c)?;
    if !has_versions(
        &header,
        &[
            ("FxAnimSet", 0),
            ("FxAnim", 6),
            ("FxAnimCurve", 1),
            ("FxAnimGroup", 0),
            ("FxName", 1),
        ],
    ) {
        return Err(c.err("FaceFX anim set class versions"));
    }
    let name = read_name(&mut c, &header)?;
    let second_slot = c.u32("FaceFX anim set second slot")?;
    let group_count = c.count(4, "FaceFX anim set groups")?;
    let mut groups = Vec::with_capacity(group_count);
    for _ in 0..group_count {
        groups.push(read_group(&mut c, &header)?);
    }
    if !c.at_end() {
        return Err(c.err("FaceFX anim set trailing bytes"));
    }
    Ok(AnimSet {
        header,
        name,
        second_slot,
        groups,
    })
}

/// Reads an `.fxa`, or returns [`ReadError`] on bytes that are not one or are cut or damaged.
pub fn read_actor(bytes: &[u8]) -> Result<Actor, ReadError> {
    let mut c = Cursor::new(bytes);
    let header = read_header(&mut c)?;
    if !has_versions(
        &header,
        &[
            ("FxActor", 3),
            ("FxMasterBoneList", 2),
            ("FxBone", 0),
            ("FxCompiledFaceGraph", 0),
            ("FxAnimGroup", 0),
            ("FxName", 1),
            ("FxLinkFnParameters", 1),
        ],
    ) {
        return Err(c.err("FaceFX actor class versions"));
    }
    let name = read_name(&mut c, &header)?;
    let second_slot = c.u32("FaceFX actor second slot")?;
    let bone_count = c.count(4, "FaceFX master bones")?;
    let mut bones = Vec::with_capacity(bone_count);
    for _ in 0..bone_count {
        bones.push(read_master_bone(&mut c, &header)?);
    }
    let node_count = c.count(4, "FaceFX face graph nodes")?;
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        nodes.push(read_node(&mut c, &header)?);
    }
    let node_index_by_name = read_node_map(&mut c, nodes.len())?;
    let default_group = read_group(&mut c, &header)?;
    let group_count = c.count(4, "FaceFX actor groups")?;
    let mut groups = Vec::with_capacity(group_count);
    for _ in 0..group_count {
        groups.push(read_group(&mut c, &header)?);
    }
    let (phoneme_map, phoneme_names) = read_phonemes(&mut c, &header)?;
    if !c.at_end() {
        return Err(c.err("FaceFX actor trailing bytes"));
    }
    Ok(Actor {
        header,
        name,
        second_slot,
        bones,
        nodes,
        node_index_by_name,
        default_group,
        groups,
        phoneme_map,
        phoneme_names,
    })
}

struct Cursor<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }

    fn at_end(&self) -> bool {
        self.pos == self.bytes.len()
    }

    fn remaining(&self) -> usize {
        self.bytes.len() - self.pos
    }

    fn err(&self, what: &'static str) -> ReadError {
        ReadError { at: self.pos, what }
    }

    fn magic(&mut self) -> Result<(), ReadError> {
        let Some(head) = self.bytes.get(0..4) else {
            return Err(self.err("FaceFX magic"));
        };
        if head != b"BIOE" && head != b"FACE" {
            return Err(self.err("FaceFX magic"));
        }
        self.pos = 4;
        Ok(())
    }

    fn take(&mut self, len: usize, what: &'static str) -> Result<&'a [u8], ReadError> {
        let at = self.pos;
        let end = at.checked_add(len).ok_or(ReadError { at, what })?;
        let slice = self.bytes.get(at..end).ok_or(ReadError { at, what })?;
        self.pos = end;
        Ok(slice)
    }

    fn u32(&mut self, what: &'static str) -> Result<u32, ReadError> {
        let s = self.take(4, what)?;
        Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn u16(&mut self, what: &'static str) -> Result<u16, ReadError> {
        let s = self.take(2, what)?;
        Ok(u16::from_le_bytes([s[0], s[1]]))
    }

    fn f32(&mut self, what: &'static str) -> Result<f32, ReadError> {
        let s = self.take(4, what)?;
        Ok(f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
    }

    fn count(&mut self, min_element_size: usize, what: &'static str) -> Result<usize, ReadError> {
        let at = self.pos;
        let n = self.u32(what)? as usize;
        if n > self.remaining() / min_element_size {
            return Err(ReadError { at, what });
        }
        Ok(n)
    }

    fn string(&mut self, what: &'static str) -> Result<String, ReadError> {
        let at = self.pos;
        let n = self.u32(what)? as usize;
        if n > self.remaining() {
            return Err(ReadError { at, what });
        }
        let raw = self.take(n, what)?;
        Ok(String::from_utf8_lossy(raw).into_owned())
    }

    fn floats<const N: usize>(&mut self, what: &'static str) -> Result<[f32; N], ReadError> {
        let mut out = [0.0_f32; N];
        for f in &mut out {
            *f = self.f32(what)?;
        }
        Ok(out)
    }
}

fn read_header(c: &mut Cursor<'_>) -> Result<Header, ReadError> {
    c.magic()?;
    let archive_version = c.u32("FaceFX archive version")?;
    if archive_version != ARCHIVE_VERSION {
        return Err(ReadError {
            at: 4,
            what: "FaceFX unsupported archive version",
        });
    }
    let licensee = c.string("FaceFX licensee")?;
    let licensee_project = c.string("FaceFX licensee project")?;
    let licensee_version = c.u32("FaceFX licensee version")?;
    let unknown_word = c.u16("FaceFX header unknown word")?;
    let buckets = c.count(8, "FaceFX class version buckets")?;
    let mut class_versions = Vec::new();
    for _ in 0..buckets {
        let _bucket = c.u32("FaceFX class version bucket")?;
        let entries = c.count(6, "FaceFX class version entries")?;
        for _ in 0..entries {
            let name = c.string("FaceFX class name")?;
            let ver = c.u16("FaceFX class version")?;
            class_versions.push((name, ver));
        }
    }
    let name_count = c.count(4, "FaceFX name table")?;
    let mut names = Vec::with_capacity(name_count);
    for _ in 0..name_count {
        names.push(c.string("FaceFX name entry")?);
    }
    Ok(Header {
        archive_version,
        licensee,
        licensee_project,
        licensee_version,
        unknown_word,
        class_versions,
        names,
    })
}

fn has_versions(h: &Header, wanted: &[(&str, u16)]) -> bool {
    wanted.iter().all(|(name, ver)| h.class_version(name) == Some(*ver))
}

fn read_name(c: &mut Cursor<'_>, h: &Header) -> Result<String, ReadError> {
    let at = c.pos;
    let i = c.u32("FaceFX name index")? as usize;
    h.names.get(i).cloned().ok_or(ReadError {
        at,
        what: "FaceFX name index out of range",
    })
}

fn cut_keys(c: &mut Cursor<'_>, curves: &mut [AnimCurve], pool: &[AnimKey]) -> Result<(), ReadError> {
    let at = c.pos;
    let counts = c.count(4, "FaceFX key counts")?;
    if counts != curves.len() {
        return Err(ReadError {
            at,
            what: "FaceFX key count mismatch",
        });
    }
    let mut next = 0;
    for curve in curves {
        let key_at = c.pos;
        let n = c.u32("FaceFX curve key count")? as usize;
        if n > pool.len() - next {
            return Err(ReadError {
                at: key_at,
                what: "FaceFX curve key slice past pool",
            });
        }
        curve.keys = pool[next..next + n].to_vec();
        next += n;
    }
    if next != pool.len() {
        return Err(c.err("FaceFX unused keys in pool"));
    }
    Ok(())
}

fn read_anim(c: &mut Cursor<'_>, h: &Header) -> Result<Anim, ReadError> {
    let name = read_name(c, h)?;
    let curve_count = c.count(8, "FaceFX anim curves")?;
    let mut curves = Vec::with_capacity(curve_count);
    for _ in 0..curve_count {
        let node_name = read_name(c, h)?;
        let interpolation = c.u32("FaceFX curve interpolation")?;
        curves.push(AnimCurve {
            node_name,
            interpolation,
            keys: Vec::new(),
        });
    }
    let total_keys = c.count(16, "FaceFX anim keys")?;
    let mut pool = Vec::with_capacity(total_keys);
    for _ in 0..total_keys {
        pool.push(AnimKey {
            time: c.f32("FaceFX key time")?,
            value: c.f32("FaceFX key value")?,
            slope_in: c.f32("FaceFX key slope_in")?,
            slope_out: c.f32("FaceFX key slope_out")?,
        });
    }
    cut_keys(c, &mut curves, &pool)?;
    let blend_in = c.f32("FaceFX anim blend_in")?;
    let blend_out = c.f32("FaceFX anim blend_out")?;
    let weight_count = c.count(8, "FaceFX anim bone weights")?;
    let mut bone_weights = Vec::with_capacity(weight_count);
    for _ in 0..weight_count {
        bone_weights.push(AnimBoneWeight {
            bone: read_name(c, h)?,
            weight: c.f32("FaceFX anim bone weight")?,
        });
    }
    let reserved1 = c.string("FaceFX anim reserved1")?;
    let reserved2 = c.string("FaceFX anim reserved2")?;
    let tail = c.u32("FaceFX anim tail")?;
    Ok(Anim {
        name,
        curves,
        blend_in,
        blend_out,
        bone_weights,
        reserved1,
        reserved2,
        tail,
    })
}

fn read_group(c: &mut Cursor<'_>, h: &Header) -> Result<AnimGroup, ReadError> {
    let name = read_name(c, h)?;
    let anim_count = c.count(4, "FaceFX group anims")?;
    let mut anims = Vec::with_capacity(anim_count);
    for _ in 0..anim_count {
        anims.push(read_anim(c, h)?);
    }
    Ok(AnimGroup { name, anims })
}

fn read_bone(c: &mut Cursor<'_>, h: &Header) -> Result<Bone, ReadError> {
    Ok(Bone {
        name: read_name(c, h)?,
        position: c.floats::<3>("FaceFX bone position")?,
        rotation: c.floats::<4>("FaceFX bone rotation")?,
        scale: c.floats::<3>("FaceFX bone scale")?,
    })
}

fn read_master_bone(c: &mut Cursor<'_>, h: &Header) -> Result<MasterBone, ReadError> {
    let reference = read_bone(c, h)?;
    let conjugate = c.floats::<4>("FaceFX master bone conjugate")?;
    let unknown_index = c.u32("FaceFX master bone unknown_index")?;
    let unknown_float = c.f32("FaceFX master bone unknown_float")?;
    let pose_count = c.count(4 + 4 + 40, "FaceFX master bone poses")?;
    let mut poses = Vec::with_capacity(pose_count);
    for _ in 0..pose_count {
        poses.push(BonePose {
            node_index: c.u32("FaceFX bone pose node_index")?,
            pose: read_bone(c, h)?,
        });
    }
    Ok(MasterBone {
        reference,
        conjugate,
        unknown_index,
        unknown_float,
        poses,
    })
}

fn read_user_property(c: &mut Cursor<'_>, h: &Header) -> Result<FaceGraphUserProperty, ReadError> {
    let name = read_name(c, h)?;
    let a = c.u32("FaceFX user property a")?;
    let b = c.u32("FaceFX user property b")?;
    let c_val = c.f32("FaceFX user property c")?;
    let string_count = c.count(4, "FaceFX user property strings")?;
    let mut strings = Vec::with_capacity(string_count);
    for _ in 0..string_count {
        strings.push(c.string("FaceFX user property string")?);
    }
    Ok(FaceGraphUserProperty {
        name,
        a,
        b,
        c: c_val,
        strings,
    })
}

fn read_node(c: &mut Cursor<'_>, h: &Header) -> Result<FaceGraphNode, ReadError> {
    let kind = c.u32("FaceFX node type")?;
    let name = read_name(c, h)?;
    let min = c.f32("FaceFX node min")?;
    let min_reciprocal = c.f32("FaceFX node min_reciprocal")?;
    let max = c.f32("FaceFX node max")?;
    let max_reciprocal = c.f32("FaceFX node max_reciprocal")?;
    let input_operation = c.u32("FaceFX node input_operation")?;
    let link_count = c.count(12, "FaceFX node links")?;
    let mut links = Vec::with_capacity(link_count);
    for _ in 0..link_count {
        let input_node = c.u32("FaceFX link input_node")?;
        let function_id = c.u32("FaceFX link function_id")?;
        let param_count = c.count(4, "FaceFX link parameters")?;
        let mut parameters = Vec::with_capacity(param_count);
        for _ in 0..param_count {
            parameters.push(c.f32("FaceFX link parameter")?);
        }
        links.push(FaceGraphLink {
            input_node,
            function_id,
            parameters,
        });
    }
    let prop_count = c.count(20, "FaceFX node user properties")?;
    let mut user_properties = Vec::with_capacity(prop_count);
    for _ in 0..prop_count {
        user_properties.push(read_user_property(c, h)?);
    }
    Ok(FaceGraphNode {
        kind,
        name,
        min,
        min_reciprocal,
        max,
        max_reciprocal,
        input_operation,
        links,
        user_properties,
    })
}

fn read_node_map(c: &mut Cursor<'_>, node_count: usize) -> Result<Vec<(String, u32)>, ReadError> {
    let buckets = c.count(8, "FaceFX node map buckets")?;
    let mut map = Vec::new();
    for _ in 0..buckets {
        let _bucket = c.u32("FaceFX node map bucket")?;
        let n = c.count(8, "FaceFX node map entries")?;
        for _ in 0..n {
            let name = c.string("FaceFX node map name")?;
            let at = c.pos;
            let index = c.u32("FaceFX node map index")?;
            if index as usize >= node_count {
                return Err(ReadError {
                    at,
                    what: "FaceFX node map index out of range",
                });
            }
            map.push((name, index));
        }
    }
    Ok(map)
}

fn read_phonemes(c: &mut Cursor<'_>, h: &Header) -> Result<(Vec<PhonemeMapEntry>, Vec<String>), ReadError> {
    let phoneme_count = c.count(12, "FaceFX phoneme map")?;
    let mut phoneme_map = Vec::with_capacity(phoneme_count);
    for _ in 0..phoneme_count {
        phoneme_map.push(PhonemeMapEntry {
            phoneme: c.u32("FaceFX phoneme id")?,
            node: read_name(c, h)?,
            weight: c.f32("FaceFX phoneme weight")?,
        });
    }
    let name_count = c.count(4, "FaceFX phoneme names")?;
    let mut phoneme_names = Vec::with_capacity(name_count);
    for _ in 0..name_count {
        phoneme_names.push(read_name(c, h)?);
    }
    Ok((phoneme_map, phoneme_names))
}

fn param(p: &[f32], i: usize, fallback: f32) -> f32 {
    p.get(i).copied().unwrap_or(fallback)
}

fn corrected(corrective: f32, input: &FaceGraphNode, input_value: f32, factor: f32) -> f32 {
    let activity = (input.max_reciprocal * input_value).max(-input.min_reciprocal * input_value);
    (corrective + (factor * activity)).min(1.0)
}

fn initial_accumulator(node: &FaceGraphNode) -> f32 {
    if node.links.is_empty() || node.input_operation == 0 {
        0.0
    } else {
        1.0
    }
}

fn node_value(node: &FaceGraphNode, nodes: &[FaceGraphNode], values: &[f32], pending: f32) -> f32 {
    let mut acc = initial_accumulator(node);
    let mut corrective = 0.0_f32;
    for link in &node.links {
        let idx = link.input_node as usize;
        if idx >= nodes.len() {
            continue;
        }
        let x = values[idx];
        if link.function_id == CORRECTIVE {
            corrective = corrected(corrective, &nodes[idx], x, param(&link.parameters, 0, 1.0));
            continue;
        }
        let y = link_function(link.function_id, &link.parameters, x);
        acc = if node.input_operation == 0 { acc + y } else { acc * y };
    }
    let v = (acc + pending) * (1.0 - corrective);
    v.min(node.max).max(node.min)
}

type Quat = [f32; 4]; // w, x, y, z

fn multiply(a: Quat, b: Quat) -> Quat {
    let w = ((a[0] * b[0]) - (a[1] * b[1])) - ((a[2] * b[2]) + (a[3] * b[3]));
    let x = ((a[0] * b[1]) + (a[1] * b[0])) + ((a[2] * b[3]) - (a[3] * b[2]));
    let y = ((a[0] * b[2]) - (a[1] * b[3])) + ((a[2] * b[0]) + (a[3] * b[1]));
    let z = ((a[0] * b[3]) + (a[1] * b[2])) - ((a[2] * b[1]) - (a[3] * b[0]));
    [w, x, y, z]
}

fn dot(a: Quat, b: Quat) -> f32 {
    ((a[0] * b[0]) + (a[1] * b[1])) + ((a[2] * b[2]) + (a[3] * b[3]))
}

fn mix(a: f32, from: Quat, b: f32, to: Quat) -> Quat {
    [
        (a * from[0]) + (b * to[0]),
        (a * from[1]) + (b * to[1]),
        (a * from[2]) + (b * to[2]),
        (a * from[3]) + (b * to[3]),
    ]
}

fn blend(from: Quat, mut to: Quat, v: f32) -> Quat {
    let mut d = dot(from, to);
    if d < 0.0 {
        for c in &mut to {
            *c = -*c;
        }
        d = -d;
    }
    let mut a = 1.0 - v;
    let mut b = v;
    if d <= 0.55 {
        let angle = d.min(1.0).acos();
        let sine = angle.sin();
        if sine > EPSILON {
            a = ((1.0 - v) * angle).sin() / sine;
            b = (v * angle).sin() / sine;
        }
    }
    mix(a, from, b, to)
}

fn bone_at(master: &MasterBone, values: &[f32]) -> BoneTransform {
    let mut rotation: Quat = [1.0, 0.0, 0.0, 0.0];
    let mut position = master.reference.position;
    let mut scale = master.reference.scale;
    for pose in &master.poses {
        let v = values.get(pose.node_index as usize).copied().unwrap_or(0.0);
        if v.abs() < EPSILON {
            continue;
        }
        for i in 0..3 {
            position[i] += v * pose.pose.position[i];
            scale[i] += v * pose.pose.scale[i];
        }
        rotation = multiply(
            rotation,
            multiply(
                blend(master.reference.rotation, pose.pose.rotation, v),
                master.conjugate,
            ),
        );
    }
    let length = dot(rotation, rotation).sqrt();
    if length < EPSILON {
        rotation = [1.0, 0.0, 0.0, 0.0];
    } else {
        for c in &mut rotation {
            *c /= length;
        }
    }
    BoneTransform {
        position,
        rotation: multiply(rotation, master.reference.rotation),
        scale,
        rotation_delta: rotation,
        node_rotation: [rotation[1], rotation[3], rotation[2], -rotation[0]],
        position_delta: [
            (position[0] - master.reference.position[0]) / 100.0,
            (position[2] - master.reference.position[2]) / 100.0,
            (position[1] - master.reference.position[1]) / 100.0,
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Writer {
        buf: Vec<u8>,
    }

    impl Writer {
        fn new(magic: [u8; 4]) -> Self {
            Self { buf: magic.to_vec() }
        }

        fn u16(&mut self, v: u16) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }

        fn u32(&mut self, v: u32) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }

        fn f32(&mut self, v: f32) {
            self.buf.extend_from_slice(&v.to_le_bytes());
        }

        fn string(&mut self, s: &str) {
            self.u32(s.len() as u32);
            self.buf.extend_from_slice(s.as_bytes());
        }

        fn header(&mut self, versions: &[(&str, u16)], names: &[&str]) {
            self.u32(ARCHIVE_VERSION);
            self.string("Bioware Edmonton");
            self.string("Dragon Age");
            self.u32(1);
            self.u16(1);
            self.u32(1); // 1 bucket
            self.u32(0); // bucket hash
            self.u32(versions.len() as u32);
            for &(class, ver) in versions {
                self.string(class);
                self.u16(ver);
            }
            self.u32(names.len() as u32);
            for &name in names {
                self.string(name);
            }
        }
    }

    #[test]
    fn reads_anim_set_and_evaluates_curves() {
        let mut w = Writer::new(*b"BIOE");
        w.header(
            &[
                ("FxAnimSet", 0),
                ("FxAnim", 6),
                ("FxAnimCurve", 1),
                ("FxAnimGroup", 0),
                ("FxName", 1),
            ],
            &["100007_m", "Default", "line1", "open"],
        );
        w.u32(0); // set name
        w.u32(0); // second_slot
        w.u32(1); // 1 group
        w.u32(1); // group name
        w.u32(1); // 1 anim
        w.u32(2); // anim name
        w.u32(1); // 1 curve
        w.u32(3); // curve nodeName = "open"
        w.u32(Interpolation::Linear as u32);
        w.u32(2); // total keys
        // key 0: t=0, v=0
        w.f32(0.0);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(0.0);
        // key 1: t=1, v=1
        w.f32(1.0);
        w.f32(1.0);
        w.f32(0.0);
        w.f32(0.0);
        w.u32(1); // counts len
        w.u32(2); // curve 0 has 2 keys
        w.f32(0.1); // blendIn
        w.f32(0.2); // blendOut
        w.u32(0); // boneWeights
        w.string("");
        w.string("");
        w.u32(0xFFFF_FFFF);

        let set = read_anim_set(&w.buf).expect("anim set");
        assert_eq!(set.name, "100007_m");
        assert_eq!(set.groups.len(), 1);
        let anim = &set.groups[0].anims[0];
        assert_eq!(anim.end_time(), 1.0);
        assert_eq!(anim.curves[0].evaluate(-1.0), 0.0);
        assert_eq!(anim.curves[0].evaluate(0.5), 0.5);
        assert_eq!(anim.curves[0].evaluate(2.0), 1.0);

        // Trailing bytes must be refused.
        let mut bad = w.buf;
        bad.push(0);
        assert!(read_anim_set(&bad).is_err());
    }

    #[test]
    fn reads_actor_with_face_magic_and_evaluates_graph_and_bones() {
        let mut w = Writer::new(*b"FACE");
        w.header(
            &[
                ("FxActor", 3),
                ("FxMasterBoneList", 2),
                ("FxBone", 0),
                ("FxCompiledFaceGraph", 0),
                ("FxAnimGroup", 0),
                ("FxName", 1),
                ("FxLinkFnParameters", 1),
            ],
            &[
                "humanmale",
                "Jaw",
                "open",
                "jaw_bone",
                "emo",
                "Material parameter index",
                "Default",
            ],
        );
        w.u32(0); // actor name
        w.u32(0); // second_slot
        // 1 master bone
        w.u32(1);
        w.u32(1); // bone name "Jaw"
        for f in [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0] {
            w.f32(f);
        }
        for f in [1.0, 0.0, 0.0, 0.0] {
            w.f32(f); // conjugate
        }
        w.u32(0); // unknown_index
        w.f32(1.0); // unknown_float
        w.u32(1); // 1 pose
        w.u32(1); // node_index = 1 ("jaw_bone")
        w.u32(1); // pose bone name "Jaw"
        for f in [10.0, 20.0, 30.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0] {
            w.f32(f);
        }
        // 3 nodes: 0 = "open" (combiner), 1 = "jaw_bone" (bone target), 2 = "emo" (material target)
        w.u32(3);
        // node 0: open
        w.u32(0);
        w.u32(2);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(1.0);
        w.f32(1.0);
        w.u32(0); // sum
        w.u32(0); // links
        w.u32(0); // props
        // node 1: jaw_bone <- linear(2.0) from node 0
        w.u32(4);
        w.u32(3);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(1.0);
        w.f32(1.0);
        w.u32(0); // sum
        w.u32(1); // 1 link
        w.u32(0); // input_node = 0
        w.u32(1); // linear
        w.u32(1); // 1 param
        w.f32(2.0);
        w.u32(0); // props
        // node 2: emo (type 8) <- linear(1.0) from node 0, user property "Material parameter index" b=3
        w.u32(8);
        w.u32(4);
        w.f32(0.0);
        w.f32(0.0);
        w.f32(1.0);
        w.f32(1.0);
        w.u32(0);
        w.u32(1);
        w.u32(0);
        w.u32(1);
        w.u32(0);
        w.u32(1); // 1 user prop
        w.u32(5); // "Material parameter index"
        w.u32(0);
        w.u32(3); // slot 3
        w.f32(0.0);
        w.u32(0); // strings
        // node map: 1 bucket with 1 entry
        w.u32(1);
        w.u32(0);
        w.u32(1);
        w.string("open");
        w.u32(0);
        // default group
        w.u32(6);
        w.u32(0);
        // groups
        w.u32(0);
        // phonemes
        w.u32(0);
        w.u32(0);

        let actor = read_actor(&w.buf).expect("actor");
        assert_eq!(actor.name, "humanmale");
        assert_eq!(actor.node_index("open"), Some(0));

        let anim = Anim {
            curves: vec![AnimCurve {
                node_name: "open".into(),
                interpolation: Interpolation::Linear as u32,
                keys: vec![AnimKey {
                    time: 0.0,
                    value: 0.25,
                    slope_in: 0.0,
                    slope_out: 0.0,
                }],
            }],
            ..Anim::default()
        };

        let state = evaluate(&actor, &anim, 0.0);
        assert_eq!(state.node_values, vec![0.25, 0.5, 0.25]);
        assert_eq!(state.emotion_weights[3], 0.25);
        assert_eq!(state.bones.len(), 1);
        assert_eq!(state.bones[0].position, [5.0, 10.0, 15.0]);
        assert_eq!(state.bones[0].position_delta, [0.05, 0.15, 0.10]);
    }

    #[test]
    fn link_functions_match_facefx_definitions() {
        assert_eq!(link_function(1, &[2.0, 3.0], 4.0), 11.0);
        assert_eq!(link_function(2, &[1.0], -2.0), -4.0);
        assert_eq!(link_function(3, &[2.0], -2.0), -16.0);
        assert_eq!(link_function(4, &[1.0], -4.0), -2.0);
        assert_eq!(link_function(5, &[], 3.0), -3.0);
        assert_eq!(link_function(6, &[], 0.0), 0.0);
        assert_eq!(link_function(6, &[], 4.0), 0.25);
        assert_eq!(link_function(7, &[], 0.5), 1.0);
        assert_eq!(link_function(7, &[], 2.0), 0.5);
        assert_eq!(link_function(8, &[0.7], 99.0), 0.7);
        assert_eq!(link_function(10, &[2.0, 1.0, 0.5, 1.0], 3.0), 4.5);
        assert_eq!(link_function(10, &[2.0, 1.0, 0.5, 1.0], 0.0), 0.5);
        assert_eq!(link_function(9, &[], 1.0), 0.0);
        assert_eq!(link_function(99, &[], 1.0), 0.0);
    }
}
