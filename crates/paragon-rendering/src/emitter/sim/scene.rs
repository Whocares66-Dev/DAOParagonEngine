//! Scene frames, physics-scene trait, bound attachment shapes, and the shared MSVC LCG stream.

use super::super::blueprint::{Emitter, ShapeKind};
use super::super::spawn_count::SpawnDraws;
use paragon_math::math::{Mat4, Quat, Vec3};
use paragon_math::random::{random_signed_unit_float, random_unit_float};

/// An emitter node's place in the level: its world matrix (scale and all) and its orientation, which the exe keeps
/// beside the matrix and reads for the node's turned axes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NodeFrame {
    pub matrix: Mat4,
    pub orientation: Quat,
}

impl NodeFrame {
    /// The node's own place and orientation as a carrying frame (inheritance 1, `UpdateMotionFrames` 0x00542440).
    pub fn pose(&self) -> Pose {
        Pose {
            position: self.matrix.translation(),
            orientation: self.orientation,
        }
    }
}

impl Default for NodeFrame {
    /// At the origin, unturned and unscaled.
    fn default() -> Self {
        Self {
            matrix: Mat4::IDENTITY,
            orientation: Quat::IDENTITY,
        }
    }
}

/// The frame an emitter's particles are carried with (`UpdateMotionFrames` 0x00542440, by its ParticleInheritance: the
/// node, its parent or the model's root): a place and an orientation, no scale.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: Vec3,
    pub orientation: Quat,
}

impl Default for Pose {
    /// At the origin, unturned.
    fn default() -> Self {
        Self {
            position: Vec3::ZERO,
            orientation: Quat::IDENTITY,
        }
    }
}

/// What a physics particle and a splat ask of the level's collision, which the host answers from its physics scene.
pub trait ParticleScene {
    /// A sphere of `radius` swept from `from` to `to` over the level's statics: its centre at the touch and the touch's
    /// outward normal, or none where it goes clear.
    fn particle_sweep(&self, from: Vec3, to: Vec3, radius: f32) -> Option<(Vec3, Vec3)>;
    /// Whether a sphere of `radius` at `at` touches the level's statics where it stands.
    fn particle_touches(&self, at: Vec3, radius: f32) -> bool;
    /// The ground's height under `at` for a splat's sample, or none where there is no ground.
    fn splat_ground(&self, at: Vec3) -> Option<f32>;
}

/// The attachment type bound to the actor the owner follows (0x00548BD6).
pub const FOLLOWED_ACTOR_ATTACHMENT: u32 = 4;

/// A bound shape in the level's space this frame: what the physics scene's world getters give the sampler.
#[derive(Clone, Copy, Debug)]
pub struct WorldShape {
    pub kind: ShapeKind,
    /// A capsule's segment ends, a sphere's or box's centre in `a`.
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
    pub half: Vec3,
    /// The shape's local x, y and z in the level: a box's surface normals.
    pub axes: [Vec3; 3],
    pub volume: f32,
}

/// The shapes an emitter with an attachment and no spawn volume is born on this frame, none where its binding stays as
/// it was: any type but 4 the owner's own (`BindEmittersToPhysics` 0x0054DD80); type 4 a crust effect's bone's
/// (`crust_bone`, 0x0054B760), else the shapes of the actor the owner follows (`followed`, 0x00548A70).
pub fn attachment_shapes(
    emitter: &Emitter,
    owner: &[WorldShape],
    crust_bone: impl FnOnce() -> Option<Vec<WorldShape>>,
    followed: &[WorldShape],
) -> Option<Vec<WorldShape>> {
    let a = emitter.attachment.filter(|_| emitter.spawn_volume.is_none())?;
    if a.kind != FOLLOWED_ACTOR_ATTACHMENT {
        return Some(owner.to_vec());
    }
    crust_bone().or_else(|| (!followed.is_empty()).then(|| followed.to_vec()))
}

/// MSVC's `rand` ([`paragon_math::random::lcg_draw`]) on the particles' state (`g_randomState`, a static never seeded,
/// so 0 at the start: `Random15` in daodecomp `AgeMapKey.cpp`), for every draw of the area: the exe's several streams
/// give the same distributions, and their sequences cannot be matched (they are stepped from several threads).
#[derive(Default)]
pub struct Lcg(pub u32);

impl Lcg {
    /// The next 15 bits, 0 to 32767, for a choice by `%`.
    pub fn raw(&mut self) -> u32 {
        paragon_math::random::lcg_draw(&mut self.0)
    }

    /// A draw from -1 to 1 (`RandomSignedUnitFloat` 0x0053DF30).
    pub fn signed_unit(&mut self) -> f32 {
        random_signed_unit_float(self.raw())
    }

    /// A draw from 0 to 1 (`RandomUnitFloat` 0x0053DEF0).
    pub fn unit(&mut self) -> f32 {
        random_unit_float(self.raw())
    }
}

impl SpawnDraws for Lcg {
    fn signed_unit(&mut self) -> f32 {
        Self::signed_unit(self)
    }

    fn unit(&mut self) -> f32 {
        Self::unit(self)
    }
}
