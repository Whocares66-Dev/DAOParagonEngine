//! A clip's root motion (`.gad`): how far and which way the clip carries the creature that plays it, as keyed curves.
//!
//! Sources: the game's files (DAOLib's reading of `mh_m.mov_wf_p_lfoot.gad`, 2026-10-31, and of the walk loop
//! `mh_m.mov_wf.gad`); DAOLib's reading (`src/dao/core/Gad.cpp`, `Gad.h` at daa5266), which this follows and which is
//! its oracle; and the exe's readers as DAOLib cites them: `AnimClip::HasGobAnim` (0x00A38F20), the translation's
//! reader (0x00A390F0) and the rotation's (0x00A38F70).
//!
//! # The file
//!
//! GFF4 ([`crate::gff4`]) of type `"GAD "`. Its top struct holds the clip's name (AnimationGeneralAnimName, 4007), its
//! length in seconds (AnimationAnimLength, 4009, an F32), whether it has root motion (AnimationHasGobAnim, 4008, a
//! byte: without it the keys are not played, and the creature is left to its own movement) and a list of nodes
//! (4005). A node is a name (4000), a target (4001), a source type (4002), the values to a key (4003) and its keys as
//! one list of floats (4004), each key its time in seconds and then its values. The engine reads two nodes by name:
//!
//! - `"gob_gobtranslation"` (0x00A390F0): three values to a key, where the clip has carried the creature by then;
//! - `"gob_gobrotation"` (0x00A38F70): four, x, y, z, w, how far it has turned it.
//!
//! Both are cumulative from the clip's start. A list's floats are cut into keys of a time and so many values, a part
//! key at the end left out, as the engine counts them. Where a file has two nodes of a name, the later is taken.
//!
//! Sampling the keys at a time (the readers 0x00A38DE0 and 0x00A38D20, the interpolator 0x00A38C60, the slerp
//! 0x00A38BF0) is the engine's rule, not the format's, and is not here.

use crate::bytes::ReadError;
use crate::gff4;

const NODE_NAME: u32 = 4000;
const NODE_DATA: u32 = 4004;
const NODE_LIST: u32 = 4005;
const NAME: u32 = 4007;
const HAS_GOB_ANIM: u32 = 4008;
const LENGTH: u32 = 4009;

/// The node of the clip's travel.
pub const TRANSLATION: &str = "gob_gobtranslation";
/// The node of the clip's turn.
pub const ROTATION: &str = "gob_gobrotation";

/// A key of a clip's travel: where its root has gone by then, from the clip's start.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PositionKey {
    /// Seconds into the clip.
    pub time: f32,
    pub position: [f32; 3],
}

/// A key of a clip's turn, from the clip's start.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrientationKey {
    /// Seconds into the clip.
    pub time: f32,
    /// x, y, z, w.
    pub orientation: [f32; 4],
}

/// A clip's root motion.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gad {
    /// The clip's: `"mov_wf_p_lfoot"`.
    pub name: String,
    /// Seconds; 0 where absent.
    pub length: f32,
    /// Whether the engine moves the creature by the clip: the byte is not 0. Not where absent (the exe's byte keeps
    /// its 0, 0x00A38F29).
    pub has_gob_anim: bool,
    /// [`TRANSLATION`]'s keys.
    pub translation: Vec<PositionKey>,
    /// [`ROTATION`]'s keys.
    pub rotation: Vec<OrientationKey>,
}

/// A list of floats cut into keys of a time and three values, as a `.gad`'s translation and a cutscene's GadKeysPos
/// hold them; a part key at the end left out.
pub fn position_keys(floats: &[f32]) -> Vec<PositionKey> {
    floats
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[time, x, y, z]| PositionKey {
            time,
            position: [x, y, z],
        })
        .collect()
}

/// A list of floats cut into keys of a time and a rotation's x, y, z and w; a part key at the end left out.
pub fn orientation_keys(floats: &[f32]) -> Vec<OrientationKey> {
    floats
        .as_chunks::<5>()
        .0
        .iter()
        .map(|&[time, x, y, z, w]| OrientationKey {
            time,
            orientation: [x, y, z, w],
        })
        .collect()
}

/// Reads a clip's root motion. Refuses bytes that are no GFF4 or not of type `"GAD "`.
pub fn read(bytes: &[u8]) -> Result<Gad, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().filter(|_| file.file_type() == "GAD").ok_or(ReadError {
        at: 0,
        what: "a clip's root motion: a GFF4 of type GAD",
    })?;
    let mut gad = Gad {
        name: root.string(NAME).unwrap_or_default(),
        length: root.f32(LENGTH).unwrap_or(0.0),
        has_gob_anim: root.u8(HAS_GOB_ANIM).unwrap_or(0) != 0,
        ..Gad::default()
    };
    for node in root.structs(NODE_LIST) {
        match node.string(NODE_NAME).as_deref() {
            Some(TRANSLATION) => gad.translation = position_keys(&node.float_list(NODE_DATA)),
            Some(ROTATION) => gad.rotation = orientation_keys(&node.float_list(NODE_DATA)),
            _ => {}
        }
    }
    Ok(gad)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{At, F32, GENERIC_REFS, Gff4, STRING, U8};
    use crate::gff4::{GENERIC, LIST};

    fn floats(values: &[f32]) -> Vec<u8> {
        values.iter().flat_map(|f| f.to_le_bytes()).collect()
    }

    /// A `.gad` with a byte for HasGobAnim (or none), and nodes each a name and its floats.
    fn gad_file(gob_anim: Option<u8>, nodes: &[(&str, &[f32])]) -> Vec<u8> {
        let mut g = Gff4::new(*b"GAD ", *b"V0.1");
        let mut fields = vec![(NAME, STRING, 0), (LENGTH, F32, 0), (NODE_LIST, GENERIC, GENERIC_REFS)];
        if gob_anim.is_some() {
            fields.push((HAS_GOB_ANIM, U8, 0));
        }
        let top = g.template(*b"gad ", &fields);
        let node = g.template(*b"node", &[(NODE_NAME, STRING, 0), (NODE_DATA, F32, LIST)]);
        let root = g.add(top);
        g.string(root, NAME, "mov_wf_p_lfoot");
        g.floats(root, LENGTH, &[1.0]);
        if let Some(byte) = gob_anim {
            g.put(root, HAS_GOB_ANIM, &[byte]);
        }
        let made: Vec<At> = nodes
            .iter()
            .map(|(name, values)| {
                let n = g.add(node);
                g.string(n, NODE_NAME, name);
                g.list(n, NODE_DATA, values.len() as u32, &floats(values));
                n
            })
            .collect();
        g.generic_structs(root, NODE_LIST, &made);
        g.bytes()
    }

    /// The travel's and the turn's keys shall be read from the nodes of those names, a time and three or four values
    /// a key, a part key at the end left out; another node's shall be left.
    #[test]
    fn the_travel_and_turn_are_read_from_their_nodes() {
        let travel: &[f32] = &[0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 1.0, 0.0, 9.0];
        let turn: &[f32] = &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
        let file = gad_file(
            Some(1),
            &[(TRANSLATION, travel), ("gob_other", &[1.0f32; 4][..]), (ROTATION, turn)],
        );
        let gad = read(&file).unwrap();
        assert_eq!(
            (gad.name.as_str(), gad.length, gad.has_gob_anim),
            ("mov_wf_p_lfoot", 1.0, true)
        );
        assert_eq!(
            gad.translation,
            vec![
                PositionKey {
                    time: 0.0,
                    position: [0.0; 3]
                },
                PositionKey {
                    time: 0.5,
                    position: [0.0, 1.0, 0.0]
                }
            ]
        );
        assert_eq!(gad.rotation.len(), 2);
        assert_eq!(gad.rotation[1].orientation, [0.0, 0.0, 1.0, 0.0]);
    }

    /// HasGobAnim shall be set for any byte not 0 (0x00A38F20 makes any such byte 1), and not for 0 or a file
    /// without the field.
    #[test]
    fn has_gob_anim_is_any_byte_not_zero() {
        for byte in [1, 2, 0x80, 0xFF] {
            assert!(read(&gad_file(Some(byte), &[])).unwrap().has_gob_anim, "byte {byte}");
        }
        assert!(!read(&gad_file(Some(0), &[])).unwrap().has_gob_anim);
        assert!(!read(&gad_file(None, &[])).unwrap().has_gob_anim);
    }

    /// A file of another type, or cut short, shall be refused.
    #[test]
    fn other_files_are_refused() {
        let file = gad_file(Some(1), &[]);
        assert!(read(&file[..24]).is_err());
        let mut other = file;
        other[12..16].copy_from_slice(b"ANI ");
        assert!(read(&other).is_err());
    }
}
