//! An emitter as it runs (`GraphicsStructures::ObjectNodeEmitter` and its kinds: the sprite's `Update` 0x00552CF0, the
//! mesh emitter's 0x00583F80): its live values, its particles, its spawn carry and burst, its motion frames, the shapes
//! it is bound to, its splats and its distance fade, all private to the area. The host gives it each frame a [`Frame`]
//! and asks two things of it, in order:
//!
//! 1. [`EmitterSim::update`]: the gate (no opacity, or updated only when seen and not seen: nothing ages or is born,
//!    and the carry restarts from 0); the presimulation, at its first update that passes the gate; its motion frames
//!    (where it and its carrying frame were at its last update, or now after a teleport); then one step of the frame's
//!    time, a step of no time included: the particles are turned again and a burst or a move still bears.
//! 2. [`EmitterSim::fill`]: its quads asked of the frame's particle pools, which every sprite and ribbon emitter with
//!    an opacity and its Object's emit bit does, seen or not, faded or not; and given back to be drawn only where it is
//!    shown.
//!
//! A mesh emitter has no gate and no emit bit, and draws its particles as models, not quads.

mod live;
mod scene;

#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod presimulate_tests;
#[cfg(test)]
mod update_tests;

use super::blueprint::{Emitter, NodeKind};
use super::fade::{DistanceFade, EmitterBounds};
use super::fill::{
    LinkedFill, Quad, QuadBudget, fill_bounds, grant_quads, ribbon_quads_capped, sprite_quads_and_bounds,
};
use super::instancing::Target;
use super::particle::Particle;
use super::spawn_count::{PRESIMULATE_STEP, presimulate_steps};
use super::splats::SplatRecord;
use super::step::Step;
use crate::emitter::orientation::Eye;
use paragon_math::math::{Quat, Vec3};

pub use live::Live;
pub use scene::{FOLLOWED_ACTOR_ATTACHMENT, Lcg, NodeFrame, ParticleScene, Pose, WorldShape};

/// What the host gives an emitter each frame (part 6 of the area's page): where its node and its carrying frame are,
/// the step, its Object's emit bit, whether it was seen, its opacity, the camera.
#[derive(Clone, Copy, Debug)]
pub struct Frame {
    /// The Object's step of animation time: 0 while the game is paused and the Object does not animate in pause.
    pub step: f32,
    /// The render clock's step, the graphics' frame seconds (`IGraphicsInternal::AdvanceApplicationTime` 0x0052AE80,
    /// given the render timer's delta by `EclipseGame::UpdateRenderTimer` 0x00402690): real time, neither paused nor
    /// scaled with the Object's animation.
    pub real_seconds: f32,
    /// The time the physics scene stepped by this frame (its substeps, `paragon_physics::physics_scene::SceneClock`): a
    /// physics particle's body moves by it alone.
    pub physics_seconds: f32,
    /// The node's world matrix and orientation now.
    pub node: NodeFrame,
    /// The frame its particles are carried with, now.
    pub carrier: Pose,
    /// The Object's orientation, which an object-space world-axis acceleration is turned by (`Object::GetOrientation`
    /// 0x0054F720).
    pub orientation: Quat,
    /// Where its target is now, for an emitter with one ([`Target`]).
    pub target: Option<Vec3>,
    /// The Object's emit bit (its flags' bit 0): clear, a sprite emitter bears nothing and draws nothing.
    pub emit: bool,
    /// Whether its Object was seen (its flags' bit 0x20).
    pub seen: bool,
    /// Its opacity (+0x4E0), the cutoff's included and the distance fade not.
    pub opacity: f32,
    /// Placed by a teleport or re-attached since its last update (`SetPlaceTeleport` 0x00547940, `AttachToObjectNode`
    /// 0x0054D860): its motion frames start again here.
    pub teleported: bool,
    /// Its Object's presimulate time.
    pub presimulate: f32,
    /// The camera.
    pub eye: Eye,
    /// The Object's scale.
    pub scale: f32,
}

/// A ribbon's own state (`ObjectNodeEmitterSpriteLinked`, 0x00586090): its frame, one for the whole ribbon (+0x52C),
/// and its UV counter (+0x528, -1 at first).
#[derive(Clone, Copy, Debug)]
pub struct Ribbon {
    pub frame: f32,
    pub uv_count: i64,
}

/// An emitter as it runs.
pub struct EmitterSim {
    /// Its model's node, and which copy of a crust hook's subtree it is (0 for any other).
    pub(super) item: usize,
    pub(super) copy: usize,
    /// The node its blueprint's maker built.
    pub(super) kind: NodeKind,
    /// Its quads take the tangent vertex (the distortion's material) rather than the plain one.
    pub(super) tangents: bool,
    pub(super) target: Target,
    pub(super) live: Live,
    pub(super) particles: Vec<Particle>,
    /// The spawn count's carry (+0x398).
    pub(super) carry: f32,
    /// A burst's arming by an event (+0x410).
    pub(super) armed: bool,
    /// Its node's frame and its carrying frame at its last update; none before its first.
    pub(super) previous: Option<(NodeFrame, Pose)>,
    /// A ribbon's own state, made at its first step.
    pub(super) ribbon: Option<Ribbon>,
    pub(super) fade: DistanceFade,
    pub(super) bounds: EmitterBounds,
    /// The shapes its particles are born on this frame, and each one's carry of births not yet whole.
    pub(super) shapes: Vec<WorldShape>,
    pub(super) shares: Vec<f32>,
    /// Its splats, at most [`super::splats::MOST_SPLATS`].
    pub(super) splats: Vec<SplatRecord>,
}

/// Whether a sprite emitter's update runs (0x00552D00-0x00552D57): not for one updated only when seen whose Object was
/// not seen, nor for an opacity of 0 or less (or NaN).
pub fn update_runs(update_only_when_visible: bool, seen: bool, opacity: f32) -> bool {
    (seen || !update_only_when_visible) && opacity > 0.0
}

impl EmitterSim {
    /// The emitter of model node `item` (copy `copy` of a crust hook's subtree) as its node is made: its live values
    /// the blueprint's, nothing born, not armed, never updated. `tangents` says its material's vertex; `target` is what
    /// its maker resolved.
    pub fn new(item: usize, copy: usize, emitter: &Emitter, tangents: bool, target: Target) -> Self {
        Self {
            item,
            copy,
            kind: emitter.node_kind(),
            tangents,
            target,
            live: Live::of(emitter),
            particles: Vec::new(),
            carry: 0.0,
            armed: false,
            previous: None,
            ribbon: None,
            fade: DistanceFade::default(),
            bounds: EmitterBounds::default(),
            shapes: Vec::new(),
            shares: Vec::new(),
            splats: Vec::new(),
        }
    }

    /// An emitter of no target and the plain vertex, as the tests begin.
    #[cfg(test)]
    pub fn bare(emitter: &Emitter) -> Self {
        Self::new(0, 0, emitter, false, Target::Untargeted)
    }

    pub fn item(&self) -> usize {
        self.item
    }

    pub fn copy(&self) -> usize {
        self.copy
    }

    pub fn kind(&self) -> NodeKind {
        self.kind
    }

    pub fn target(&self) -> Target {
        self.target
    }

    pub fn live(&self) -> &Live {
        &self.live
    }

    pub fn particles(&self) -> &[Particle] {
        &self.particles
    }

    pub fn splats(&self) -> &[SplatRecord] {
        &self.splats
    }

    pub fn is_armed(&self) -> bool {
        self.armed
    }

    /// Armed by an animation's burst event (`TriggerEmitterBurst` 0x00549800 picks which): its next count that reaches
    /// the births bears the burst.
    pub fn arm_burst(&mut self) {
        self.armed = true;
    }

    /// A clip's key written to its live value (see [`Live::set`]).
    pub fn set_live(&mut self, parameter: u32, value: [f32; 4]) {
        self.live.set(parameter, value);
    }

    /// Bound to these shapes (`BindToPhysicsShapes` 0x005420F0): its births are shared among them by volume, each
    /// shape's carry kept while the binding has as many shapes.
    pub fn bind_shapes(&mut self, shapes: impl IntoIterator<Item = WorldShape>) {
        self.shapes.clear();
        self.shapes.extend(shapes);
        self.shares.resize(self.shapes.len(), 0.0);
    }

    /// Refresh the bound shapes in place. Type 4 uses its crust bone (0x0054B760) or
    /// the followed actor (0x00548A70). A missing binding leaves the previous one intact.
    pub fn bind_attachment_shapes(
        &mut self,
        emitter: &Emitter,
        owner: &[WorldShape],
        crust_bone: Option<impl IntoIterator<Item = WorldShape>>,
        followed: &[WorldShape],
    ) {
        let Some(attachment) = emitter.attachment.filter(|_| emitter.spawn_volume.is_none()) else {
            return;
        };
        if attachment.kind != FOLLOWED_ACTOR_ATTACHMENT {
            self.bind_shapes(owner.iter().copied());
        } else if let Some(shapes) = crust_bone {
            self.bind_shapes(shapes);
        } else if !followed.is_empty() {
            self.bind_shapes(followed.iter().copied());
        }
    }

    /// How far its particles lie from where it last was, in metres: the reach its visibility is judged by.
    pub fn reach(&self) -> f32 {
        let Some((at, _)) = self.previous else { return 0.0 };
        let at = at.matrix.translation();
        self.particles
            .iter()
            .map(|p| p.position.distance(at))
            .fold(0.0, f32::max)
    }

    /// One frame's update (`Update` 0x00552CF0 with no presimulation; the mesh emitter's 0x00583F80): the gate, the
    /// presimulation at its first update, its motion frames, and one step of the frame's time, whatever it is.
    pub fn update(&mut self, emitter: &Emitter, frame: &Frame, scene: Option<&dyn ParticleScene>, random: &mut Lcg) {
        let mesh = self.kind == NodeKind::Mesh;
        if !mesh && !update_runs(emitter.update_only_when_visible, frame.seen, frame.opacity) {
            // Gated: nothing runs, and the carry restarts (0x0055349C). The motion frames stay those of its last
            // update, so its next births lie along the whole move since; a teleport is taken all the same.
            self.carry = 0.0;
            if frame.teleported || self.previous.is_none() {
                self.previous = Some((frame.node, frame.carrier));
            }
            return;
        }
        self.presimulate(emitter, frame, scene, random);
        let (before, carrier_before) = self
            .previous
            .filter(|_| !frame.teleported)
            .unwrap_or((frame.node, frame.carrier));
        let step = Step {
            dt: frame.step,
            physics: frame.physics_seconds,
            before,
            carrier_before,
            frame,
            // A mesh emitter does not test the emit bit (0x00583F80).
            emit: frame.emit || mesh,
        };
        self.step(emitter, &step, scene, random, None);
        self.previous = Some((frame.node, frame.carrier));
    }

    /// `Object::PresimulateEmitters` (0x00548320) for this emitter, before its first step: with a presimulate time
    /// above 0, [`presimulate_steps`] steps of [`PRESIMULATE_STEP`] where it stands, with its values as they are,
    /// nothing drawn. A mesh emitter has no minimum step, and its steps age only the particles it had before
    /// them (the count it reads once, 0x005841D8), so what they bear is not aged by them. A sprite emitter's steps are
    /// its update's own (`Update` 0x00552CF0 with `presimulate` true), so each tests the Object's emit bit after its
    /// particles' update (0x00552CF0's test of the flags' bit 0): with the bit clear the first step bears nothing and
    /// the update returns there, no step after it run. A mesh emitter tests no emit bit (0x00583F80).
    ///
    /// Departure: Paragon runs it at the emitter's first update that passes the gate, where the exe runs it at the
    /// scene's add; an emitter updated only when seen is not presimulated (inferred, #169: the exe tests the graphics
    /// switch at slot 0xF8 and the Object's flag at the add, 0x0053A260, which DAOLib's reading has and Paragon has
    /// not).
    pub(super) fn presimulate(
        &mut self,
        emitter: &Emitter,
        frame: &Frame,
        scene: Option<&dyn ParticleScene>,
        random: &mut Lcg,
    ) {
        let mesh = self.kind == NodeKind::Mesh;
        // A NaN time is not above 0 (0x0054833E).
        if self.previous.is_some() || frame.presimulate.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
            return;
        }
        if !mesh && emitter.update_only_when_visible {
            return;
        }
        let emit = frame.emit || mesh;
        let mut updated = self.particles.len();
        for _ in 0..presimulate_steps(frame.presimulate, !mesh) {
            let step = Step {
                dt: PRESIMULATE_STEP,
                // The scene is not stepped inside a presimulation.
                physics: 0.0,
                before: frame.node,
                carrier_before: frame.carrier,
                frame,
                emit,
            };
            self.step(emitter, &step, scene, random, mesh.then_some(&mut updated));
            if !emit {
                break;
            }
        }
    }

    /// Its quads for this frame (`Render`'s fill 0x00550260, from the end of `Update`): asked of the frame's pools by
    /// every sprite and ribbon emitter with an opacity above 0 and its Object's emit bit (or gated, which skips the
    /// emit bit's test), seen or not, faded or not, so that the share each emitter is granted is the exe's; then given
    /// back only where it is shown: not faded out by distance, and seen where it is updated only when seen. None draws
    /// nothing. A mesh emitter has none (`mesh`).
    pub fn fill(&mut self, emitter: &Emitter, frame: &Frame, budget: &mut QuadBudget) -> Option<Vec<Quad>> {
        if self.kind == NodeKind::Mesh {
            return None;
        }
        let gated = !update_runs(emitter.update_only_when_visible, frame.seen, frame.opacity);
        // A NaN opacity fills nothing (0x00550277).
        if frame.opacity.is_nan() || frame.opacity <= 0.0 || !(gated || frame.emit) {
            return None;
        }
        let at = frame.node.matrix.translation();
        let linked = LinkedFill {
            emitter_opacity: frame.opacity,
            seen: frame.seen,
            frame_delta: frame.step,
        };
        let opacity = frame.opacity * self.fade.amount;
        let tangents = self.tangents;
        let granted = grant_quads(self, emitter, tangents, linked, budget);
        let shown = !self.fade.hidden && (frame.seen || !emitter.update_only_when_visible);
        if self.kind == NodeKind::Ribbon {
            return granted
                .filter(|_| shown)
                .map(|limit| ribbon_quads_capped(self, emitter, at, opacity, limit));
        }
        if let Some(limit) = granted.filter(|_| shown) {
            Some(sprite_quads_and_bounds(
                self,
                emitter,
                frame.scale,
                opacity,
                tangents,
                limit,
            ))
        } else {
            fill_bounds(self, emitter, frame.scale, tangents, granted.unwrap_or(0));
            None
        }
    }

    /// Its distance fade for the frame (`EclipseUmbraScene::UpdateEmitters` 0x00467380): `step` real seconds, the eye,
    /// and the reach of its LOD.
    pub fn fade_by_distance(&mut self, step: f32, eye: Vec3, reach: f32) {
        self.bounds.update_emitters(&mut self.fade, step, eye, reach);
    }
}
