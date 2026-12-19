//! A level's wind (`.wnd`, named by a layout's EnvAreaGlobalwindResRef or a local wind; `oth000d_193.wnd` is the
//! Fade's): the strength and direction the level's trees and cloth are blown with, the gusts, and the tree and cloth
//! parameters the toolset lets a designer set.
//!
//! Sources: the game's files (DAOLib read all 115 of the game's, core and add-ins: every one the same template of 0xC0
//! bytes holding every field, 592 bytes; DAOLib #196); DAOLib's reading (`wind::WindOf`, `src/dao/core/Wind.cpp` at
//! daa5266, and dev/TREES.md), whose fields and defaults this follows; and the exe's users it cites:
//! `SpeedTreeLibrary::LoadWinds` (0x005369C0), which hands each tree's CSpeedWind the strength, the direction, the
//! gusts' strengths and durations and their frequency a second (the file's is a minute), and `SampleWorldWind`
//! (0x005865F0), whose cloth takes the cloth block.
//!
//! # The file
//!
//! A GFF4 `"WND"` of one struct, `WIND`:
//!
//! | Label | Name | Type |
//! |---|---|---|
//! | 3730 | LvlWindSptGustFrequency | F32, gusts a minute; 0 for none |
//! | 22003, 22004 | WndStrength, WndDirection | F32, floats |
//! | 22005 | WndRadiusFalloff | F32 |
//! | 22010 to 22013 | WndGustMinStrength, WndGustMaxStrength, WndGustMinDuration, WndGustMaxDuration | F32 (seconds) |
//! | 22020, 22021 | WndTreeNumWindMatrices, WndTreeNumLeafAngles | S8 |
//! | 22022, 22023, 22025, 22026 | WndTreeResponse, WndTreeResponseLimit, WndTreeBranchExponent, WndTreeLeafExponent | F32 |
//! | 22027 to 22030 | WndTreeBranchOscillationX, Y, WndTreeLeafRocking, WndTreeLeafRustling | floats, four |
//! | 22031 to 22040 | the cloth's response, response limit, strength, gust strengths, durations and intervals (min, max), gust direction change | F32 |
//! | 22041 | WndClothGustAxisRatio | floats, three |
//!
//! Only the strength, the direction and the gusts reach the engine's tree wind: the trees' five CSpeedWinds are loaded
//! from a text built into the exe, so the file's matrix count, leaf angles, response, exponents, oscillations, rocking
//! and rustling are never used (DAOLib dev/TREES.md); they are read as the file holds them. A number the struct lacks,
//! or holds as another type, is 0 (DAOLib's; no file lacks one).

use crate::bytes::ReadError;
use crate::gff4;

const GUST_FREQUENCY: u32 = 3730;
const STRENGTH: u32 = 22003;
const DIRECTION: u32 = 22004;
const RADIUS_FALLOFF: u32 = 22005;
const GUST_MIN_STRENGTH: u32 = 22010;
const GUST_MAX_STRENGTH: u32 = 22011;
const GUST_MIN_DURATION: u32 = 22012;
const GUST_MAX_DURATION: u32 = 22013;
const TREE_NUM_WIND_MATRICES: u32 = 22020;
const TREE_NUM_LEAF_ANGLES: u32 = 22021;
const TREE_RESPONSE: u32 = 22022;
const TREE_RESPONSE_LIMIT: u32 = 22023;
const TREE_BRANCH_EXPONENT: u32 = 22025;
const TREE_LEAF_EXPONENT: u32 = 22026;
const TREE_BRANCH_OSCILLATION_X: u32 = 22027;
const TREE_BRANCH_OSCILLATION_Y: u32 = 22028;
const TREE_LEAF_ROCKING: u32 = 22029;
const TREE_LEAF_RUSTLING: u32 = 22030;
const CLOTH_RESPONSE: u32 = 22031;
const CLOTH_RESPONSE_LIMIT: u32 = 22032;
const CLOTH_STRENGTH: u32 = 22033;
const CLOTH_GUST_STRENGTH_MIN: u32 = 22034;
const CLOTH_GUST_STRENGTH_MAX: u32 = 22035;
const CLOTH_GUST_DURATION_MIN: u32 = 22036;
const CLOTH_GUST_DURATION_MAX: u32 = 22037;
const CLOTH_GUST_INTERVAL_MIN: u32 = 22038;
const CLOTH_GUST_INTERVAL_MAX: u32 = 22039;
const CLOTH_GUST_DIRECTION_CHANGE: u32 = 22040;
const CLOTH_GUST_AXIS_RATIO: u32 = 22041;

/// The file's type.
const WIND_TYPE: &str = "WND";

/// What a `.wnd` gives the cloth (WndCloth*).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClothWind {
    pub response: f32,
    pub response_limit: f32,
    pub strength: f32,
    pub gust_strength_min: f32,
    pub gust_strength_max: f32,
    pub gust_duration_min: f32,
    pub gust_duration_max: f32,
    pub gust_interval_min: f32,
    pub gust_interval_max: f32,
    pub gust_direction_change: f32,
    pub gust_axis_ratio: [f32; 3],
}

/// A level's wind.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Wind {
    /// WndStrength: what reaches the engine's wind, with the direction and the gusts.
    pub strength: f32,
    pub direction: [f32; 3],
    pub gust_min_strength: f32,
    pub gust_max_strength: f32,
    /// Seconds.
    pub gust_min_duration: f32,
    pub gust_max_duration: f32,
    /// LvlWindSptGustFrequency: gusts a minute, as the file has it; 0 for none.
    pub gust_frequency: f32,
    /// Read, and not used by the engine.
    pub radius_falloff: f32,
    pub tree_num_wind_matrices: i8,
    pub tree_num_leaf_angles: i8,
    pub tree_response: f32,
    pub tree_response_limit: f32,
    pub tree_branch_exponent: f32,
    pub tree_leaf_exponent: f32,
    pub tree_branch_oscillation_x: [f32; 4],
    pub tree_branch_oscillation_y: [f32; 4],
    pub tree_leaf_rocking: [f32; 4],
    pub tree_leaf_rustling: [f32; 4],
    pub cloth: ClothWind,
}

impl Wind {
    /// The wind a `WIND` struct holds.
    pub fn of(s: &gff4::Struct<'_>) -> Self {
        let one = |label| s.f32(label).unwrap_or(0.0);
        Self {
            strength: one(STRENGTH),
            direction: several(s, DIRECTION),
            gust_min_strength: one(GUST_MIN_STRENGTH),
            gust_max_strength: one(GUST_MAX_STRENGTH),
            gust_min_duration: one(GUST_MIN_DURATION),
            gust_max_duration: one(GUST_MAX_DURATION),
            gust_frequency: one(GUST_FREQUENCY),
            radius_falloff: one(RADIUS_FALLOFF),
            tree_num_wind_matrices: s.i8(TREE_NUM_WIND_MATRICES).unwrap_or(0),
            tree_num_leaf_angles: s.i8(TREE_NUM_LEAF_ANGLES).unwrap_or(0),
            tree_response: one(TREE_RESPONSE),
            tree_response_limit: one(TREE_RESPONSE_LIMIT),
            tree_branch_exponent: one(TREE_BRANCH_EXPONENT),
            tree_leaf_exponent: one(TREE_LEAF_EXPONENT),
            tree_branch_oscillation_x: several(s, TREE_BRANCH_OSCILLATION_X),
            tree_branch_oscillation_y: several(s, TREE_BRANCH_OSCILLATION_Y),
            tree_leaf_rocking: several(s, TREE_LEAF_ROCKING),
            tree_leaf_rustling: several(s, TREE_LEAF_RUSTLING),
            cloth: ClothWind {
                response: one(CLOTH_RESPONSE),
                response_limit: one(CLOTH_RESPONSE_LIMIT),
                strength: one(CLOTH_STRENGTH),
                gust_strength_min: one(CLOTH_GUST_STRENGTH_MIN),
                gust_strength_max: one(CLOTH_GUST_STRENGTH_MAX),
                gust_duration_min: one(CLOTH_GUST_DURATION_MIN),
                gust_duration_max: one(CLOTH_GUST_DURATION_MAX),
                gust_interval_min: one(CLOTH_GUST_INTERVAL_MIN),
                gust_interval_max: one(CLOTH_GUST_INTERVAL_MAX),
                gust_direction_change: one(CLOTH_GUST_DIRECTION_CHANGE),
                gust_axis_ratio: several(s, CLOTH_GUST_AXIS_RATIO),
            },
        }
    }
}

/// A wind file's wind. An error for bytes that are no GFF4, for a GFF4 of another type than `"WND"`, and for one with
/// no struct.
pub fn read(bytes: &[u8]) -> Result<Wind, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let not_wind = || ReadError {
        at: 0,
        what: "a GFF4 that is no wind file",
    };
    if file.file_type() != WIND_TYPE {
        return Err(not_wind());
    }
    Ok(Wind::of(&file.root().ok_or_else(not_wind)?))
}

/// A field's first `N` floats, a float it lacks 0.
fn several<const N: usize>(s: &gff4::Struct<'_>, label: u32) -> [f32; N] {
    let mut out = [0.0; N];
    if let Some(floats) = s.floats(label) {
        for (o, f) in out.iter_mut().zip(floats.iter()) {
            *o = *f;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{F32, Gff4, S8, VECTOR3, VECTOR4};

    fn wind(file_type: [u8; 4]) -> Vec<u8> {
        let mut b = Gff4::new(file_type, *b"V1.0");
        let t = b.template(
            *b"WIND",
            &[
                (STRENGTH, F32, 0),
                (DIRECTION, VECTOR3, 0),
                (GUST_FREQUENCY, F32, 0),
                (TREE_NUM_WIND_MATRICES, S8, 0),
                (TREE_LEAF_ROCKING, VECTOR4, 0),
                (CLOTH_GUST_AXIS_RATIO, VECTOR4, 0),
                (CLOTH_STRENGTH, F32, 0),
            ],
        );
        let w = b.add_unset(t);
        b.f32(w, STRENGTH, 0.25);
        b.floats(w, DIRECTION, &[0.0, 1.0, 0.0]);
        b.f32(w, GUST_FREQUENCY, 6.0);
        b.u8(w, TREE_NUM_WIND_MATRICES, 4);
        b.floats(w, TREE_LEAF_ROCKING, &[1.0, 2.0, 3.0, 4.0]);
        b.floats(w, CLOTH_GUST_AXIS_RATIO, &[0.5, 0.25, 0.125, 9.0]);
        b.f32(w, CLOTH_STRENGTH, 2.0);
        b.bytes()
    }

    /// A wind's fields shall read as written, a field the struct lacks 0, a list of floats cut to its count.
    #[test]
    fn a_wind_reads_its_fields() {
        let w = read(&wind(*b"WND ")).expect("a wind");
        assert_eq!(w.strength, 0.25);
        assert_eq!(w.direction, [0.0, 1.0, 0.0]);
        assert_eq!(w.gust_frequency, 6.0);
        assert_eq!(w.gust_min_strength, 0.0);
        assert_eq!(w.tree_num_wind_matrices, 4);
        assert_eq!(w.tree_leaf_rocking, [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(w.tree_branch_oscillation_x, [0.0; 4]);
        assert_eq!(w.cloth.strength, 2.0);
        assert_eq!(w.cloth.gust_axis_ratio, [0.5, 0.25, 0.125]);
    }

    /// A GFF4 of another type, and bytes cut short, shall be refused.
    #[test]
    fn what_is_no_wind_is_refused() {
        assert!(read(&wind(*b"ARL ")).is_err());
        assert!(read(&wind(*b"WND ")[..16]).is_err());
    }
}
