//! A face (FaceFX, core's `facefx::`, DAOLib #206): a spoken line's animation set (`.fxe`) and an actor (`.fxa`),
//! evaluated at a time into the transforms of the bones the face moves and the face material's emotion weights
//! (native/daolib_shim.h, "Faces").

use crate::{Error, Result};
use paragon_formats::face_fx;

/// A line's animation set: the animations of its groups, in order.
pub struct FaceSet {
    anims: Vec<face_fx::Anim>,
}

impl FaceSet {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let set = face_fx::read_anim_set(bytes).map_err(|e| Error(e.to_string()))?;
        let anims = set.groups.into_iter().flat_map(|g| g.anims).collect();
        Ok(Self { anims })
    }

    pub fn anim_count(&self) -> u32 {
        self.anims.len() as u32
    }

    pub fn anim_name(&self, anim: u32) -> String {
        self.anims
            .get(anim as usize)
            .map_or_else(String::new, |a| a.name.clone())
    }

    /// The latest key's time over an animation's curves, seconds.
    pub fn anim_end(&self, anim: u32) -> f32 {
        self.anims.get(anim as usize).map_or(0.0, face_fx::Anim::end_time)
    }

    /// The earliest key's time over an animation's curves, seconds: negative where the face begins before its voice.
    pub fn anim_start(&self, anim: u32) -> f32 {
        let Some(a) = self.anims.get(anim as usize) else {
            return 0.0;
        };
        let mut start: Option<f32> = None;
        for c in &a.curves {
            if let Some(first) = c.keys.first() {
                start = Some(match start {
                    Some(cur) if cur <= first.time => cur,
                    _ => first.time,
                });
            }
        }
        start.unwrap_or(0.0)
    }

    /// The animation of exactly that name (`FxActorInstance::PlayAnim` 0x00A0C0A0 compares the interned names, equal
    /// only for the same bytes, 0x00A0C304); none when no animation has it, and then no face plays (0x00A0C30E).
    pub fn find(&self, name: &str) -> Option<u32> {
        self.anims.iter().position(|a| a.name == name).map(|i| i as u32)
    }
}

/// A bone's transform after the face graph.
#[derive(Clone, Copy, Debug, Default)]
pub struct FaceBone {
    pub position: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: [f32; 3],
    pub rotation_delta: [f32; 4],
    pub node_rotation: [f32; 4],
    pub position_delta: [f32; 3],
}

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
    actor: face_fx::Actor,
    names: Vec<String>,
}

impl FaceActor {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let actor = face_fx::read_actor(bytes).map_err(|e| Error(e.to_string()))?;
        let names = actor.bones.iter().map(|b| b.reference.name.clone()).collect();
        Ok(Self { actor, names })
    }

    /// The master bones' names, as the actor's file has them.
    pub fn bone_names(&self) -> &[String] {
        &self.names
    }

    /// The face at a time (seconds) of an animation of the set.
    pub fn evaluate(&self, set: &FaceSet, anim: u32, time: f32) -> Option<Face> {
        let anim = set.anims.get(anim as usize)?;
        let state = face_fx::evaluate(&self.actor, anim, time);
        let wxyz_to_xyzw = |[w, x, y, z]: [f32; 4]| [x, y, z, w];
        let bones = state
            .bones
            .into_iter()
            .take(self.actor.bones.len())
            .map(|b| FaceBone {
                position: b.position,
                rotation: wxyz_to_xyzw(b.rotation),
                scale: b.scale,
                rotation_delta: wxyz_to_xyzw(b.rotation_delta),
                node_rotation: b.node_rotation,
                position_delta: b.position_delta,
            })
            .collect();
        Some(Face {
            bones,
            emotions: state.emotion_weights,
        })
    }
}
