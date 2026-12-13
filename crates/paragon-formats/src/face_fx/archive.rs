use crate::bytes::{Cursor, ReadError};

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
    let groups = c.fx_list(4, "FaceFX anim set groups", |c| read_group(c, &header))?;
    if c.remaining() != 0 {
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
    let bones = c.fx_list(4, "FaceFX master bones", |c| read_master_bone(c, &header))?;
    let nodes = c.fx_list(4, "FaceFX face graph nodes", |c| read_node(c, &header))?;
    let node_index_by_name = read_node_map(&mut c, nodes.len())?;
    let default_group = read_group(&mut c, &header)?;
    let groups = c.fx_list(4, "FaceFX actor groups", |c| read_group(c, &header))?;
    let (phoneme_map, phoneme_names) = read_phonemes(&mut c, &header)?;
    if c.remaining() != 0 {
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

impl Cursor<'_> {
    fn fx_string(&mut self, what: &'static str) -> Result<String, ReadError> {
        let len = self.count(1, what)?;
        Ok(String::from_utf8_lossy(self.take(len, what)?).into_owned())
    }

    fn fx_list<T>(
        &mut self,
        each: usize,
        what: &'static str,
        mut read: impl FnMut(&mut Self) -> Result<T, ReadError>,
    ) -> Result<Vec<T>, ReadError> {
        let count = self.count(each, what)?;
        let mut entries = Vec::with_capacity(count);
        for _ in 0..count {
            entries.push(read(self)?);
        }
        Ok(entries)
    }
}

fn read_header(c: &mut Cursor<'_>) -> Result<Header, ReadError> {
    if !c.rest().starts_with(b"BIOE") && !c.rest().starts_with(b"FACE") {
        return Err(c.err("FaceFX magic"));
    }
    c.take(4, "FaceFX magic")?;
    let archive_version = c.u32("FaceFX archive version")?;
    if archive_version != ARCHIVE_VERSION {
        return Err(ReadError {
            at: 4,
            what: "FaceFX unsupported archive version",
        });
    }
    let licensee = c.fx_string("FaceFX licensee")?;
    let licensee_project = c.fx_string("FaceFX licensee project")?;
    let licensee_version = c.u32("FaceFX licensee version")?;
    let unknown_word = c.u16("FaceFX header unknown word")?;
    let buckets = c.count(8, "FaceFX class version buckets")?;
    let mut class_versions = Vec::new();
    for _ in 0..buckets {
        let _bucket = c.u32("FaceFX class version bucket")?;
        let entries = c.count(6, "FaceFX class version entries")?;
        for _ in 0..entries {
            let name = c.fx_string("FaceFX class name")?;
            let ver = c.u16("FaceFX class version")?;
            class_versions.push((name, ver));
        }
    }
    let names = c.fx_list(4, "FaceFX name table", |c| c.fx_string("FaceFX name entry"))?;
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
    let at = c.position();
    let i = c.u32("FaceFX name index")? as usize;
    h.names.get(i).cloned().ok_or(ReadError {
        at,
        what: "FaceFX name index out of range",
    })
}

const KEY_SIZE: usize = 16;

fn read_curve_keys(c: &mut Cursor<'_>, curves: &mut [AnimCurve], mut pool: Cursor<'_>) -> Result<(), ReadError> {
    let at = c.position();
    let counts = c.count(4, "FaceFX key counts")?;
    if counts != curves.len() {
        return Err(ReadError {
            at,
            what: "FaceFX key count mismatch",
        });
    }
    for curve in curves {
        let key_at = c.position();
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
    if pool.remaining() != 0 {
        return Err(c.err("FaceFX unused keys in pool"));
    }
    Ok(())
}

fn read_anim(c: &mut Cursor<'_>, h: &Header) -> Result<Anim, ReadError> {
    let name = read_name(c, h)?;
    let mut curves = c.fx_list(8, "FaceFX anim curves", |c| {
        let node_name = read_name(c, h)?;
        let interpolation = c.u32("FaceFX curve interpolation")?;
        Ok(AnimCurve {
            node_name,
            interpolation,
            keys: Vec::new(),
        })
    })?;
    let total_keys = c.count(KEY_SIZE, "FaceFX anim keys")?;
    // The key counts follow the shared pool. Borrow the pool until its per-curve ranges are known.
    let pool = c.take(total_keys * KEY_SIZE, "FaceFX anim keys")?;
    read_curve_keys(c, &mut curves, Cursor::new(pool))?;
    let blend_in = c.f32("FaceFX anim blend_in")?;
    let blend_out = c.f32("FaceFX anim blend_out")?;
    let bone_weights = c.fx_list(8, "FaceFX anim bone weights", |c| {
        Ok(AnimBoneWeight {
            bone: read_name(c, h)?,
            weight: c.f32("FaceFX anim bone weight")?,
        })
    })?;
    let reserved1 = c.fx_string("FaceFX anim reserved1")?;
    let reserved2 = c.fx_string("FaceFX anim reserved2")?;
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
    let anims = c.fx_list(4, "FaceFX group anims", |c| read_anim(c, h))?;
    Ok(AnimGroup { name, anims })
}

fn read_bone(c: &mut Cursor<'_>, h: &Header) -> Result<Bone, ReadError> {
    Ok(Bone {
        name: read_name(c, h)?,
        position: c.f32s::<3>("FaceFX bone position")?,
        rotation: c.f32s::<4>("FaceFX bone rotation")?,
        scale: c.f32s::<3>("FaceFX bone scale")?,
    })
}

fn read_master_bone(c: &mut Cursor<'_>, h: &Header) -> Result<MasterBone, ReadError> {
    let reference = read_bone(c, h)?;
    let conjugate = c.f32s::<4>("FaceFX master bone conjugate")?;
    let unknown_index = c.u32("FaceFX master bone unknown_index")?;
    let unknown_float = c.f32("FaceFX master bone unknown_float")?;
    let poses = c.fx_list(4 + 4 + 40, "FaceFX master bone poses", |c| {
        Ok(BonePose {
            node_index: c.u32("FaceFX bone pose node_index")?,
            pose: read_bone(c, h)?,
        })
    })?;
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
    let strings = c.fx_list(4, "FaceFX user property strings", |c| {
        c.fx_string("FaceFX user property string")
    })?;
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
    let links = c.fx_list(12, "FaceFX node links", |c| {
        let input_node = c.u32("FaceFX link input_node")?;
        let function_id = c.u32("FaceFX link function_id")?;
        let parameters = c.fx_list(4, "FaceFX link parameters", |c| c.f32("FaceFX link parameter"))?;
        Ok(FaceGraphLink {
            input_node,
            function_id,
            parameters,
        })
    })?;
    let user_properties = c.fx_list(20, "FaceFX node user properties", |c| read_user_property(c, h))?;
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
            let name = c.fx_string("FaceFX node map name")?;
            let at = c.position();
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
    let phoneme_map = c.fx_list(12, "FaceFX phoneme map", |c| {
        Ok(PhonemeMapEntry {
            phoneme: c.u32("FaceFX phoneme id")?,
            node: read_name(c, h)?,
            weight: c.f32("FaceFX phoneme weight")?,
        })
    })?;
    let phoneme_names = c.fx_list(4, "FaceFX phoneme names", |c| read_name(c, h))?;
    Ok((phoneme_map, phoneme_names))
}
