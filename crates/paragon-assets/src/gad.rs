//! A clip's root motion (`.gad`, core's `gad::GadOf`, DAOLib #287): the gob's translation and rotation keyed through
//! the clip, which the engine moves a creature by while the clip plays with root motion (native/daolib_shim.h, "A
//! clip's root motion").

use crate::{Error, Result};
use paragon_formats::gad as fmt;
use paragon_math::math::Quat;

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
            // The turn from the first key to the last, its `Quaternion::Yaw` (0x004EE310).
            (Quat::from_array(first.orientation).conjugate() * Quat::from_array(last.orientation)).yaw()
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
        sample_vector_keys(&self.gad.translation, time, |k| (k.time, k.position))
    }

    /// The gob's rotation at a time (seconds), x, y, z, w; none where it has no keys.
    pub fn orientation_at(&self, time: f32) -> Option<[f32; 4]> {
        sample_rotation_keys(&self.gad.rotation, time, |k| (k.time, k.orientation))
    }
}

/// The two keys about a time, as `AnimClip::SampleVectorKeys` (0x00A38DE0) and `SampleRotationKeys` (0x00A38D20) find
/// them: the first alone for a time before it or a single key, else the last key before the first one strictly later
/// than the time and that one, else the last alone. None for no keys.
fn keys_around<K>(keys: &[K], time: f32, key_time: impl Fn(&K) -> f32) -> Option<(&K, Option<&K>)> {
    let first = keys.first()?;
    if time < key_time(first) || keys.len() == 1 {
        return Some((first, None));
    }
    match keys.iter().position(|k| key_time(k) > time) {
        Some(next) => Some((&keys[next - 1], Some(&keys[next]))),
        None => Some((keys.last()?, None)),
    }
}

/// `AnimClip::SampleVectorKeys` (0x00A38DE0) over keys read as (time, value) by `key`; between two keys
/// `InterpolateVectorKeys` (0x00A38C60): each value weighted by the time to the other key, summed, then scaled by the
/// float reciprocal of the span.
pub(crate) fn sample_vector_keys<K>(keys: &[K], time: f32, key: impl Fn(&K) -> (f32, [f32; 3])) -> Option<[f32; 3]> {
    let (from, to) = keys_around(keys, time, |k| key(k).0)?;
    let (t0, v0) = key(from);
    let Some((t1, v1)) = to.map(&key) else {
        return Some(v0);
    };
    let inverse = 1.0 / (t1 - t0);
    Some(std::array::from_fn(|i| {
        (v1[i] * (time - t0) + v0[i] * (t1 - time)) * inverse
    }))
}

/// `AnimClip::SampleRotationKeys` (0x00A38D20) over keys read as (time, x, y, z, w) by `key`; between two keys
/// `InterpolateRotationKeys` (0x00A38BF0): the second negated where their four-component dot is below 0, then
/// `Quaternion::Slerp` (0x004CBC10, [`Quat::slerp`]) at the fraction of the span.
pub(crate) fn sample_rotation_keys<K>(keys: &[K], time: f32, key: impl Fn(&K) -> (f32, [f32; 4])) -> Option<[f32; 4]> {
    let (from, to) = keys_around(keys, time, |k| key(k).0)?;
    let (t0, q0) = key(from);
    let Some((t1, q1)) = to.map(&key) else {
        return Some(q0);
    };
    let (q0, mut q1) = (Quat::from_array(q0), Quat::from_array(q1));
    if q0.dot(q1) < 0.0 {
        q1 = Quat::from_array(q1.to_array().map(|c| -c));
    }
    Some(q0.slerp(q1, (time - t0) / (t1 - t0)).to_array())
}

#[cfg(test)]
mod tests {
    use super::{Gad, fmt};

    fn clip(positions: &[[f32; 4]], rotations: &[[f32; 5]]) -> Gad {
        Gad {
            gad: fmt::Gad {
                translation: positions
                    .iter()
                    .map(|&[time, x, y, z]| fmt::PositionKey {
                        time,
                        position: [x, y, z],
                    })
                    .collect(),
                rotation: rotations
                    .iter()
                    .map(|&[time, x, y, z, w]| fmt::OrientationKey {
                        time,
                        orientation: [x, y, z, w],
                    })
                    .collect(),
                ..Default::default()
            },
            travel: [0.0; 3],
            yaw_degrees: 0.0,
        }
    }

    /// SampleVectorKeys (0x00A38DE0) and SampleRotationKeys (0x00A38D20) stop at the first
    /// strictly later key. At 1s the second key at that time wins. SlerpImpl (0x004CBAA0)
    /// blends straight above the dot threshold and follows the arc below it.
    #[test]
    fn both_key_formats_sample_the_last_equal_key_and_interpolate_between_keys() {
        let positions = [
            [0.0, -0.0, 1.0, 2.0],
            [1.0, 4.0, 0.5, 3.0],
            [1.0, -2.0, 1.0, 0.0],
            [2.0, 1.0, 2.0, -1.0],
        ];
        let rotations = [
            [0.0, 0.0, 0.0, 0.0, 1.0],
            [1.0, 0.0, 1.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0, 1.0],
            [2.0, 0.0014, 0.0, 0.0, 0.999_999_05],
            [3.0, 0.0, 0.0, 0.0, 1.0],
            [4.0, 0.00142, 0.0, 0.0, 0.999_999],
        ];
        let clip = clip(&positions, &rotations);
        let identity = [0.0, 0.0, 0.0, 1.0];
        let half = std::f32::consts::FRAC_1_SQRT_2;
        let last = [0.00142, 0.0, 0.0, 0.999_999];
        let end = [1.0, 2.0, -1.0];
        for (time, position, rotation) in [
            (-1.0, [0.0, 1.0, 2.0], identity),
            (0.0, [0.0, 1.0, 2.0], identity),
            (0.5, [2.0, 0.75, 2.5], [0.0, half, 0.0, half]),
            (1.0, [-2.0, 1.0, 0.0], identity),
            (1.3, [-1.1, 1.3, -0.3], [0.00042, 0.0, 0.0, 0.999_999_7]),
            (2.0, end, [0.0014, 0.0, 0.0, 0.999_999_05]),
            (3.3, end, [0.000426, 0.0, 0.0, 0.999_999_9]),
            (4.0, end, last),
            (5.0, end, last),
        ] {
            let p = clip.position_at(time).unwrap();
            let q = clip.orientation_at(time).unwrap();
            assert!(
                p.iter().zip(position).all(|(a, b)| (a - b).abs() < 1e-6),
                "{time}: {p:?}"
            );
            assert!(
                q.iter().zip(rotation).all(|(a, b)| (a - b).abs() < 1e-6),
                "{time}: {q:?}"
            );
            // The flat cutscene tracks must sample identically to the structured clip.
            assert_eq!(
                crate::gad_keys_position_at(&positions, time).unwrap().map(f32::to_bits),
                p.map(f32::to_bits),
                "{time}"
            );
            assert_eq!(
                crate::gad_keys_orientation_at(&rotations, time)
                    .unwrap()
                    .map(f32::to_bits),
                q.map(f32::to_bits),
                "{time}"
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

    /// Only a time strictly before the first key skips the scan in both samplers.
    #[test]
    fn coincident_start_keys_use_the_last_at_that_time() {
        let positions = [[0.0, 1.0, 2.0, 3.0], [0.0, 4.0, 5.0, 6.0]];
        let rotations = [[0.0, 0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 0.0, 0.0]];
        let clip = clip(&positions, &rotations);
        let expected = (Some([4.0, 5.0, 6.0]), Some([0.0, 1.0, 0.0, 0.0]));
        assert_eq!((clip.position_at(0.0), clip.orientation_at(0.0)), expected);
        assert_eq!(
            (
                crate::gad_keys_position_at(&positions, 0.0),
                crate::gad_keys_orientation_at(&rotations, 0.0)
            ),
            expected
        );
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
        let yaw = paragon_math::math::Quat::from_xyzw(0.0, 0.0, 1.0, 0.0).yaw();
        let expected = (f64::from(std::f32::consts::PI) * 57.295_825_958_251_95) as f32;
        assert_eq!(yaw.abs(), expected);
    }
}
