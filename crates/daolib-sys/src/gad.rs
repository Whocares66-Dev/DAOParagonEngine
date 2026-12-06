//! A clip's root motion (`.gad`, core's `gad::GadOf`, DAOLib #287): the gob's translation and rotation keyed through
//! the clip, which the engine moves a creature by while the clip plays with root motion (native/daolib_shim.h, "A
//! clip's root motion").

use crate::{Result, ffi, last_error};

/// A clip's `.gad`, sampled through core as the engine samples it.
pub struct Gad(*mut ffi::Gad);

// Read only after it is parsed.
unsafe impl Send for Gad {}
unsafe impl Sync for Gad {}

impl Drop for Gad {
    fn drop(&mut self) {
        unsafe { ffi::dl_gad_free(self.0) }
    }
}

impl Gad {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let raw = unsafe { ffi::dl_gad_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    /// Its length, seconds.
    pub fn length(&self) -> f32 {
        unsafe { ffi::dl_gad_length(self.0) }
    }

    /// AnimationHasGobAnim (4008): whether it moves the creature at all.
    pub fn has_gob_anim(&self) -> bool {
        unsafe { ffi::dl_gad_has_gob_anim(self.0) != 0 }
    }

    /// The last translation key less the first (metres, the clip's own axes).
    pub fn travel(&self) -> [f32; 3] {
        let mut xyz = [0.0; 3];
        unsafe { ffi::dl_gad_travel(self.0, xyz.as_mut_ptr()) };
        xyz
    }

    /// The turn from the first rotation key to the last, degrees (Quaternion::Yaw: +y's heading, toward -x positive).
    pub fn yaw_degrees(&self) -> f32 {
        unsafe { ffi::dl_gad_yaw_degrees(self.0) }
    }

    /// The gob's translation at a time (seconds), none where it has no keys.
    pub fn position_at(&self, time: f32) -> Option<[f32; 3]> {
        let mut xyz = [0.0; 3];
        (unsafe { ffi::dl_gad_position_at(self.0, time, xyz.as_mut_ptr()) } != 0).then_some(xyz)
    }

    /// The gob's rotation at a time (seconds), x, y, z, w; none where it has no keys.
    pub fn orientation_at(&self, time: f32) -> Option<[f32; 4]> {
        let mut xyzw = [0.0; 4];
        (unsafe { ffi::dl_gad_orientation_at(self.0, time, xyzw.as_mut_ptr()) } != 0).then_some(xyzw)
    }
}

#[cfg(test)]
mod tests {
    use super::Gad;

    /// AnimationHasGobAnim, the root struct's field `AnimClip::HasGobAnim` (0x00A38F20) reads (`PUSH 0xfa8` at
    /// 0x00A38F33).
    const HAS_GOB_ANIM: u32 = 4008;
    /// AnimationAnimLength, another field of a clip's root struct (`AnimClip::GetLengthMs` 0x00A38ED0).
    const ANIM_LENGTH: u32 = 4009;
    /// A GFF4 field's type: an unsigned byte (`Element::U8`), as `Gff4::StructReader::ReadByte` (0x004EBFC0) reads.
    const U8: u32 = crate::Element::U8 as u32;
    /// A GFF4 field's type: a 32-bit float (`Element::F32`).
    const F32: u32 = crate::Element::F32 as u32;

    /// A `.gad` whose root struct (template `gad `) holds the length, 1.0 s, then field 4008 as a byte, or lacks 4008.
    fn gad_file(gob_anim: Option<u8>) -> Vec<u8> {
        let mut fields: Vec<(u32, u32, u32)> = vec![(ANIM_LENGTH, F32, 0)];
        if gob_anim.is_some() {
            fields.push((HAS_GOB_ANIM, U8, 4));
        }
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
}
