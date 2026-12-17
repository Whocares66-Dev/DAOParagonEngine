//! A clip's root motion (`.gad`, core's `gad::GadOf`, DAOLib #287): the gob's translation and rotation keyed through
//! the clip, which the engine moves a creature by while the clip plays with root motion (native/daolib_shim.h, "A
//! clip's root motion").

use crate::{Error, Result};
use paragon_formats::gad as fmt;

/// The slerp's own cut-off (0x004CBAA0): two keys this close are blended straight.
const NEARLY_ONE: f32 = 1e-6;

/// A clip's `.gad`, sampled as the engine samples it.
pub struct Gad {
    gad: fmt::Gad,
    travel: [f32; 3],
    yaw_degrees: f32,
}

impl Gad {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let gad = fmt::read(bytes).map_err(|e| Error(e.to_string()))?;
        let travel = if let (Some(first), Some(last)) = (gad.translation.first(), gad.translation.last()) {
            [
                last.position[0] - first.position[0],
                last.position[1] - first.position[1],
                last.position[2] - first.position[2],
            ]
        } else {
            [0.0; 3]
        };
        let yaw_degrees = if let (Some(first), Some(last)) = (gad.rotation.first(), gad.rotation.last()) {
            yaw_degrees(turn_from(first.orientation, last.orientation))
        } else {
            0.0
        };
        Ok(Self {
            gad,
            travel,
            yaw_degrees,
        })
    }

    /// Its length, seconds.
    pub fn length(&self) -> f32 {
        self.gad.length
    }

    /// AnimationHasGobAnim (4008): whether it moves the creature at all.
    pub fn has_gob_anim(&self) -> bool {
        self.gad.has_gob_anim
    }

    /// The last translation key less the first (metres, the clip's own axes).
    pub fn travel(&self) -> [f32; 3] {
        self.travel
    }

    /// The turn from the first rotation key to the last, degrees (Quaternion::Yaw: +y's heading, toward -x positive).
    pub fn yaw_degrees(&self) -> f32 {
        self.yaw_degrees
    }

    /// The gob's translation at a time (seconds), none where it has no keys.
    pub fn position_at(&self, time: f32) -> Option<[f32; 3]> {
        let (from, to, fraction) = keys_around(&self.gad.translation, time, |k| k.time)?;
        Some(std::array::from_fn(|i| {
            let a = from.position[i];
            a + ((to.position[i] - a) * fraction)
        }))
    }

    /// The gob's rotation at a time (seconds), x, y, z, w; none where it has no keys.
    pub fn orientation_at(&self, time: f32) -> Option<[f32; 4]> {
        let (from, to, fraction) = keys_around(&self.gad.rotation, time, |k| k.time)?;
        Some(slerp(from.orientation, to.orientation, fraction))
    }
}

/// The two keys about a time and how far between them it is, as the readers find them (0x00A38DE0, 0x00A38D20): the
/// first key until its time, the last from its, and otherwise the last key at or before the time and the next. None
/// for no keys.
pub(crate) fn keys_around<K>(keys: &[K], time: f32, key_time: impl Fn(&K) -> f32) -> Option<(&K, &K, f32)> {
    let first = keys.first()?;
    if time <= key_time(first) {
        return Some((first, first, 0.0));
    }
    for next in 1..keys.len() {
        let to_time = key_time(&keys[next]);
        if to_time > time {
            let from = &keys[next - 1];
            let from_time = key_time(from);
            return Some((from, &keys[next], (time - from_time) / (to_time - from_time)));
        }
    }
    let last = keys.last()?;
    Some((last, last, 0.0))
}

/// Two rotations' blend (0x00A38BF0, core's gad::Slerp): the second turned round where they are more than half a turn
/// apart, then slerped (0x004CBC10 -> 0x004CBAA0), straight where they are all but one.
pub(crate) fn slerp(a: [f32; 4], mut b: [f32; 4], fraction: f32) -> [f32; 4] {
    let mut dot = (a[0] * b[0]) + (a[1] * b[1]) + (a[2] * b[2]) + (a[3] * b[3]);
    if dot < 0.0 {
        for part in &mut b {
            *part = -*part;
        }
        dot = -dot;
    }
    let mut first = 1.0 - fraction;
    let mut second = fraction;
    if 1.0 - dot > NEARLY_ONE {
        let sine = (1.0 - (dot * dot)).sqrt();
        let angle = sine.atan2(dot);
        first = (first * angle).sin() / sine;
        second = (second * angle).sin() / sine;
    }
    [
        (first * a[0]) + (second * b[0]),
        (first * a[1]) + (second * b[1]),
        (first * a[2]) + (second * b[2]),
        (first * a[3]) + (second * b[3]),
    ]
}

fn turn_from(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let [ax, ay, az, aw] = a;
    let [bx, by, bz, bw] = b;
    [
        (aw * bx) - (ax * bw) - (ay * bz) + (az * by),
        (aw * by) + (ax * bz) - (ay * bw) - (az * bx),
        (aw * bz) - (ax * by) + (ay * bx) - (az * bw),
        (aw * bw) + (ax * bx) + (ay * by) + (az * bz),
    ]
}

fn yaw_degrees([x, y, z, w]: [f32; 4]) -> f32 {
    (-2.0 * ((x * y) - (w * z))).atan2(1.0 - (2.0 * ((x * x) + (z * z)))) * (180.0 / std::f32::consts::PI)
}

#[cfg(test)]
mod tests {
    use super::{Gad, fmt};

    #[test]
    fn flat_and_structured_keys_sample_identical_bits() {
        let positions = [
            [0.0, -0.0, 1.0, 2.0],
            [1.0, 4.0, 0.5, 3.0],
            [1.0, -2.0, 1.0, 0.0],
            [2.0, 1.0, 2.0, -1.0],
        ];
        // Zero dot, then keys on either side of the straight-blend threshold.
        let rotations = [
            [0.0, 0.0, 0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0, 1.0],
            [2.0, 0.0014, 0.0, 0.0, 0.999_999_05],
            [3.0, 0.0, 0.0, 0.0, 1.0],
            [4.0, 0.00142, 0.0, 0.0, 0.999_999],
        ];
        let clip = Gad {
            gad: fmt::Gad {
                translation: positions
                    .map(|[time, x, y, z]| fmt::PositionKey {
                        time,
                        position: [x, y, z],
                    })
                    .into(),
                rotation: rotations
                    .map(|[time, x, y, z, w]| fmt::OrientationKey {
                        time,
                        orientation: [x, y, z, w],
                    })
                    .into(),
                ..Default::default()
            },
            travel: [0.0; 3],
            yaw_degrees: 0.0,
        };
        for time in [-1.0, 0.0, 0.5, 1.0, 1.3, 2.0, 3.3, 4.0, 5.0] {
            let position = crate::gad_keys_position_at(&positions, time).unwrap();
            let rotation = crate::gad_keys_orientation_at(&rotations, time).unwrap();
            assert_eq!(
                position.map(f32::to_bits),
                clip.position_at(time).unwrap().map(f32::to_bits)
            );
            assert_eq!(
                rotation.map(f32::to_bits),
                clip.orientation_at(time).unwrap().map(f32::to_bits)
            );
        }
    }

    /// AnimationHasGobAnim, the root struct's field `AnimClip::HasGobAnim` (0x00A38F20) reads (`PUSH 0xfa8` at
    /// 0x00A38F33).
    const HAS_GOB_ANIM: u32 = 4008;
    /// AnimationAnimLength, another field of a clip's root struct (`AnimClip::GetLengthMs` 0x00A38ED0).
    const ANIM_LENGTH: u32 = 4009;
    /// A GFF4 field's type: an unsigned byte (`gff4::Type::U8`), as `Gff4::StructReader::ReadByte` (0x004EBFC0) reads.
    const U8: u32 = paragon_formats::gff4::Type::U8 as u32;
    /// A GFF4 field's type: a 32-bit float (`gff4::Type::F32`).
    const F32: u32 = paragon_formats::gff4::Type::F32 as u32;

    /// A `.gad` whose root struct (template `gad `) holds the length, 1.0 s, then field 4008 as a byte, or lacks 4008.
    fn gad_file(gob_anim: Option<u8>) -> Vec<u8> {
        // Listed by label, as the exe's writer lists a template's fields (`MakeSortedStruct` 0x00A2B720).
        let mut fields: Vec<(u32, u32, u32)> = Vec::new();
        if gob_anim.is_some() {
            fields.push((HAS_GOB_ANIM, U8, 4));
        }
        fields.push((ANIM_LENGTH, F32, 0));
        let mut b = b"GFF V4.0PC  GAD V4.0".to_vec();
        b.extend_from_slice(&1u32.to_le_bytes());
        b.extend_from_slice(&0u32.to_le_bytes());
        b.extend_from_slice(b"gad ");
        b.extend_from_slice(&(fields.len() as u32).to_le_bytes());
        b.extend_from_slice(&(28u32 + 16).to_le_bytes());
        b.extend_from_slice(&8u32.to_le_bytes());
        for (id, kind, offset) in &fields {
            for v in [id, kind, offset] {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        let data_at = b.len() as u32;
        b[24..28].copy_from_slice(&data_at.to_le_bytes());
        b.extend_from_slice(&1.0f32.to_le_bytes());
        b.extend_from_slice(&[gob_anim.unwrap_or(0), 0, 0, 0]);
        b
    }

    fn has_gob_anim(gob_anim: Option<u8>) -> bool {
        Gad::parse(&gad_file(gob_anim)).expect("a .gad").has_gob_anim()
    }

    /// 0x00A38F20: a nonzero byte in field 4008 is a gob track; NEG/SBB/NEG (0x00A38F5A-0x00A38F5F) makes any nonzero
    /// byte 1, not only 1 itself.
    #[test]
    fn has_gob_anim_0x00a38f20_a_nonzero_byte_has_a_gob_track() {
        for byte in [1, 2, 0x80, 0xFF] {
            assert!(has_gob_anim(Some(byte)), "byte {byte}");
        }
    }

    /// 0x00A38F20: a byte of 0 in field 4008 is no gob track.
    #[test]
    fn has_gob_anim_0x00a38f20_a_zero_byte_has_none() {
        assert!(!has_gob_anim(Some(0)));
    }

    /// 0x00A38F20: a root struct without field 4008 has no gob track; the byte read into keeps its 0
    /// (`MOV byte ptr [ESP + 0xb], 0x0` at 0x00A38F29), whatever the struct's other fields hold.
    #[test]
    fn has_gob_anim_0x00a38f20_a_missing_field_has_none() {
        let gad = Gad::parse(&gad_file(None)).expect("a .gad");
        assert_eq!(gad.length(), 1.0);
        assert!(!gad.has_gob_anim());
    }

    /// SampleVectorKeys 0x00A38DE0 and SampleRotationKeys 0x00A38D20 advance past all keys at time zero.
    #[test]
    fn geometry_proof_equal_first_keys_select_the_last_of_the_ties() {
        let positions = [[0.0, 1.0, 0.0, 0.0], [0.0, 2.0, 0.0, 0.0]];
        let turns = [[0.0, 0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0, 0.0]];
        let position = crate::gad_keys_position_at(&positions, 0.0).unwrap();
        let rotation = crate::gad_keys_orientation_at(&turns, 0.0).unwrap();
        assert_eq!((position[0], rotation[2]), (2.0, 1.0));
    }

    /// InterpolateVectorKeys 0x00A38C60 scales the weighted sum by the reciprocal of the span.
    #[test]
    fn geometry_proof_translation_weights_before_dividing() {
        let keys = [[0.0, 1.0, 0.0, 0.0], [3.0, 0.0, 0.0, 0.0]];
        assert_eq!(crate::gad_keys_position_at(&keys, 2.0).unwrap()[0], 1.0 / 3.0);
    }

    /// InterpolateRotationKeys 0x00A38BF0 calls SlerpImpl 0x004CBAA0. At dot zero FastAtan2
    /// 0x004CB930 returns 1.57079506. Allow for RSQRTSS refinement and FastSin 0x004CB3E0 rounding.
    #[test]
    fn geometry_proof_orthogonal_keys_use_the_fast_quarter_turn() {
        let keys = [[0.0, 0.0, 0.0, 0.0, 1.0], [1.0, 0.0, 0.0, 1.0, 0.0]];
        let z = crate::gad_keys_orientation_at(&keys, 0.5).unwrap()[2];
        let expected = (1.570_795_f32 * 0.5).sin();
        assert!((z - expected).abs() < 2.5e-7, "z={z}, expected {expected}");
    }

    /// Quaternion::Yaw 0x004EE310 converts the stored angle with the exe's degrees-per-radian constant.
    #[test]
    fn geometry_proof_gad_yaw_uses_the_exes_degree_scale() {
        let yaw = super::yaw_degrees([0.0, 0.0, 1.0, 0.0]);
        let expected = (f64::from(std::f32::consts::PI) * 57.295_825_958_251_95) as f32;
        assert_eq!(yaw.abs(), expected);
    }
}
