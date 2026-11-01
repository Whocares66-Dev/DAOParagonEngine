//! A clip's root motion (`.gad`, core's `gad::GadOf`, DAOLib #287): the gob's translation and rotation keyed through the
//! clip, which the engine moves a creature by while the clip plays with root motion (native/daolib_shim.h, "A clip's
//! root motion").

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
