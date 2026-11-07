//! A face (FaceFX, core's `facefx::`, DAOLib #206): a spoken line's animation set (`.fxe`) and an actor (`.fxa`),
//! evaluated at a time into the transforms of the bones the face moves and the face material's emotion weights
//! (native/daolib_shim.h, "Faces").

use crate::{Result, ffi, last_error, text};

/// A line's animation set: the animations of its groups, in order.
pub struct FaceSet(*mut ffi::FaceSet);

// Read only after it is parsed.
unsafe impl Send for FaceSet {}
unsafe impl Sync for FaceSet {}

impl Drop for FaceSet {
    fn drop(&mut self) {
        unsafe { ffi::dl_face_set_free(self.0) }
    }
}

impl FaceSet {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let raw = unsafe { ffi::dl_face_set_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            Err(last_error())
        } else {
            Ok(Self(raw))
        }
    }

    pub fn anim_count(&self) -> u32 {
        unsafe { ffi::dl_face_set_anim_count(self.0) }
    }

    pub fn anim_name(&self, anim: u32) -> String {
        text(unsafe { ffi::dl_face_set_anim_name(self.0, anim) })
    }

    /// The latest key's time over an animation's curves, seconds.
    pub fn anim_end(&self, anim: u32) -> f32 {
        unsafe { ffi::dl_face_set_anim_end(self.0, anim) }
    }

    /// The earliest key's time over an animation's curves, seconds: negative where the face begins before its voice.
    pub fn anim_start(&self, anim: u32) -> f32 {
        unsafe { ffi::dl_face_set_anim_start(self.0, anim) }
    }

    /// The animation of exactly that name (`FxActorInstance::PlayAnim` 0x00A0C0A0 compares the interned names, equal only for the same
    /// bytes, 0x00A0C304); none when no animation has it, and then no face plays (0x00A0C30E).
    pub fn find(&self, name: &str) -> Option<u32> {
        (0..self.anim_count()).find(|&a| self.anim_name(a) == name)
    }
}

/// A bone's transform after the face graph.
pub type FaceBone = ffi::dl_face_bone;

/// What a time of an animation makes of an actor's face.
#[derive(Clone, Debug, Default)]
pub struct Face {
    /// By master bone ([`FaceActor::bone_names`]).
    pub bones: Vec<FaceBone>,
    /// mml_fEmotionsMapWeight's eight slots.
    pub emotions: [f32; 8],
}

/// An actor: the bones the face moves, the face graph.
pub struct FaceActor {
    raw: *mut ffi::FaceActor,
    names: Vec<String>,
}

unsafe impl Send for FaceActor {}
unsafe impl Sync for FaceActor {}

impl Drop for FaceActor {
    fn drop(&mut self) {
        unsafe { ffi::dl_face_actor_free(self.raw) }
    }
}

impl FaceActor {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let raw = unsafe { ffi::dl_face_actor_parse(bytes.as_ptr(), bytes.len()) };
        if raw.is_null() {
            return Err(last_error());
        }
        let names = (0..unsafe { ffi::dl_face_actor_bone_count(raw) })
            .map(|b| text(unsafe { ffi::dl_face_actor_bone_name(raw, b) }))
            .collect();
        Ok(Self { raw, names })
    }

    /// The master bones' names, as the actor's file has them.
    pub fn bone_names(&self) -> &[String] {
        &self.names
    }

    /// The face at a time (seconds) of an animation of the set.
    pub fn evaluate(&self, set: &FaceSet, anim: u32, time: f32) -> Option<Face> {
        let mut face = Face {
            bones: vec![FaceBone::default(); self.names.len()],
            emotions: [0.0; 8],
        };
        let ok = unsafe {
            ffi::dl_face_evaluate(
                self.raw,
                set.0,
                anim,
                time,
                face.bones.as_mut_ptr(),
                face.emotions.as_mut_ptr(),
            )
        };
        (ok != 0).then_some(face)
    }
}
