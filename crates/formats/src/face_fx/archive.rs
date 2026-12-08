use crate::bytes::ReadError;

use super::{
    ARCHIVE_VERSION, Actor, Anim, AnimBoneWeight, AnimCurve, AnimGroup, AnimKey, AnimSet, Bone, BonePose,
    FaceGraphLink, FaceGraphNode, FaceGraphUserProperty, Header, MasterBone, PhonemeMapEntry,
};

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

const KEY_SIZE: usize = 16;

fn read_curve_keys(c: &mut Cursor<'_>, curves: &mut [AnimCurve], mut pool: Cursor<'_>) -> Result<(), ReadError> {
    let at = c.pos;
    let counts = c.count(4, "FaceFX key counts")?;
    if counts != curves.len() {
        return Err(ReadError {
            at,
            what: "FaceFX key count mismatch",
        });
    }
    for curve in curves {
        let key_at = c.pos;
        let n = c.u32("FaceFX curve key count")? as usize;
        if n > pool.remaining() / KEY_SIZE {
            return Err(ReadError {
                at: key_at,
                what: "FaceFX curve key slice past pool",
            });
        }
        curve.keys.reserve_exact(n);
        for _ in 0..n {
            curve.keys.push(AnimKey {
                time: pool.f32("FaceFX key time")?,
                value: pool.f32("FaceFX key value")?,
                slope_in: pool.f32("FaceFX key slope_in")?,
                slope_out: pool.f32("FaceFX key slope_out")?,
            });
        }
    }
    if !pool.at_end() {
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
    let total_keys = c.count(KEY_SIZE, "FaceFX anim keys")?;
    // The key counts follow the shared pool. Borrow the pool until its per-curve ranges are known.
    let pool = c.take(total_keys * KEY_SIZE, "FaceFX anim keys")?;
    read_curve_keys(c, &mut curves, Cursor::new(pool))?;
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
