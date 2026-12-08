//! A FaceFX file out of the game's files, over bytes: a spoken line's face (`.fxe`, an animation set of curves) and an
//! actor (`.fxa`: the bones the face moves, the face graph, the phoneme map).
//!
//! Sources: DAOLib's reading (`src/dao/core/FaceFx.h`, `FaceFx.cpp`, DAOLib #206, #252), from all 797 `.fxe` and the
//! `.fxa` actors in the game's archives (OC3 Entertainment FaceFX SDK 1.7, archive version 1710), and the exe's own
//! serializers and evaluators (`FxActor::Serialize` 0x00A0AD00, `FxAnimSet` 0x00A0B640, `FxAnim` 0x00A0D330,
//! `FxAnimCurve::Evaluate` 0x00A16890, `FxFaceGraph::Update` 0x00A19B60, bone update 0x0084F550).

mod actor;
mod animation;
mod archive;
mod evaluation;

pub use actor::{
    Actor, Bone, BonePose, FaceGraphLink, FaceGraphNode, FaceGraphUserProperty, MasterBone, PhonemeMapEntry,
};
pub use animation::{Anim, AnimBoneWeight, AnimCurve, AnimGroup, AnimKey, AnimSet, Interpolation};
pub use archive::{read_actor, read_anim_set};
pub use evaluation::{BoneTransform, FaceState, evaluate, evaluate_bones, evaluate_graph, link_function};

const ARCHIVE_VERSION: u32 = 1710;

/// The archive's header: the licensee, the class versions the objects are laid out by, and the name table.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Header {
    /// 1710 in the game's files.
    pub archive_version: u32,
    /// `"Bioware Edmonton"`.
    pub licensee: String,
    pub licensee_project: String,
    pub licensee_version: u32,
    /// Always 1.
    pub unknown_word: u16,
    pub class_versions: Vec<(String, u16)>,
    pub names: Vec<String>,
}

impl Header {
    /// Returns a class's version in the file, or `None`.
    pub fn class_version(&self, class_name: &str) -> Option<u16> {
        self.class_versions
            .iter()
            .find(|(name, _)| name == class_name)
            .map(|(_, ver)| *ver)
    }
}

#[cfg(test)]
mod tests;
