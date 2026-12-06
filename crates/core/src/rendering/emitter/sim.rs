//! An emitter as it runs (`GraphicsStructures::ObjectNodeEmitter` and its kinds: the sprite's `Update` 0x00552CF0, the
//! mesh emitter's 0x00583F80): its live values, its particles, its spawn carry and burst, its motion frames, the shapes
//! it is bound to, its splats and its distance fade, all private to the area. The host gives it each frame a [`Frame`]
//! and asks two things of it, in order:
//!
//! 1. [`EmitterSim::update`]: the gate (no opacity, or updated only when seen and not seen: nothing ages or is born, and
//!    the carry restarts from 0); the presimulation, at its first update that passes the gate; its motion frames (where
//!    it and its carrying frame were at its last update, or now after a teleport); then one step of the frame's time,
//!    a step of no time included: the particles are turned again and a burst or a move still bears.
//! 2. [`EmitterSim::fill`]: its quads asked of the frame's particle pools, which every sprite and ribbon emitter with an
//!    opacity and its Object's emit bit does, seen or not, faded or not; and given back to be drawn only where it is
//!    shown.
//!
//! A mesh emitter has no gate and no emit bit, and draws its particles as models, not quads.

use super::blueprint::{Emitter, NodeKind, ShapeKind};
use super::fade::{DistanceFade, EmitterBounds};
use super::fill::{LinkedFill, Quad, QuadBudget, fill_bounds, quads};
use super::instancing::Target;
use super::particle::Particle;
use super::spawn_count::{
    PRESIMULATE_STEP, SpawnDraws, presimulate_steps, random_signed_unit_float, random_unit_float,
};
use super::splats::SplatRecord;
use super::step::Step;
use super::tag;
use crate::math::{Mat4, Quat, Vec3};
use crate::rendering::emitter::orientation::Eye;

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

/// MSVC's `rand` (`s = s * 0x343FD + 0x269EC3; r = (s >> 16) & 0x7FFF`), never seeded, for every draw of the area: the
/// exe's several streams give the same distributions, and their sequences cannot be matched (they are stepped from
/// several threads).
pub struct Lcg(pub u32);

impl Default for Lcg {
    fn default() -> Self {
        Self(1)
    }
}

impl Lcg {
    /// The next 15 bits, 0 to 32767, for a choice by `%`.
    pub fn raw(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        (self.0 >> 16) & 0x7FFF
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
        Lcg::signed_unit(self)
    }

    fn unit(&mut self) -> f32 {
        Lcg::unit(self)
    }
}

/// An emitter's live values (the node's block from +0x33C, copied from the blueprint by
/// `LoadLiveParametersFromBlueprint` 0x0053EEB0): what a clip writes through its export tag, and what the steps read.
/// Angles in radians.
#[derive(Clone, Debug)]
pub struct Live {
    pub birth_rate: f32,
    pub birth_rate_range: f32,
    pub life: f32,
    pub life_range: f32,
    pub scale_range: f32,
    pub speed: f32,
    pub speed_range: f32,
    pub acceleration: f32,
    pub gravity: f32,
    pub spin: f32,
    pub spin_range: f32,
    pub spin_acceleration: f32,
    pub spawn_spread: [f32; 2],
    pub movement_spread: [f32; 2],
    pub movement_delay: f32,
    pub colour: [f32; 4],
    pub scale_x: f32,
    pub scale_y: f32,
    pub world_acceleration: Vec3,
    /// The splat's colour multiplier (tag 37): its splat's, where it has one (0x0053DAD0).
    pub splat_colour: [f32; 4],
    pub attraction: f32,
    pub radius: f32,
}

impl Live {
    /// The blueprint's values as the maker copies them (0x00560A0E): a physics emitter (0x00560E10) copies no
    /// acceleration or rotational acceleration and has no movement spread (0x00560F33-0x00560F39). The spreads are
    /// degrees in the file, radians from the loader (0x00592C60).
    pub fn of(e: &Emitter) -> Self {
        let physics = e.is_physics_emitter;
        let unless_physics = |x: f32| if physics { 0.0 } else { x };
        let radians = crate::math::angle::degrees_to_radians;
        Self {
            birth_rate: e.birth_rate,
            birth_rate_range: e.birth_rate_range,
            life: e.life,
            life_range: e.life_range,
            scale_range: e.scale_range,
            speed: e.initial_speed,
            speed_range: e.initial_speed_range,
            acceleration: unless_physics(e.acceleration),
            gravity: e.gravity_multiplier,
            spin: e.initial_rotation_speed,
            spin_range: e.initial_rotation_speed_range,
            spin_acceleration: unless_physics(e.rotational_acceleration),
            spawn_spread: [e.spawn_spread_x, e.spawn_spread_y].map(radians),
            movement_spread: [e.movement_spread_x, e.movement_spread_y].map(|s| unless_physics(radians(s))),
            movement_delay: e.inv_movement_spread_update_delay,
            colour: e.age_map_colour_multiplier,
            scale_x: e.age_map_scale_x_multiplier,
            scale_y: e.age_map_scale_y_multiplier,
            world_acceleration: Vec3::from_array(e.world_axis_acceleration),
            splat_colour: e.splat.as_ref().map_or([1.0; 4], |s| s.colour_multiplier),
            attraction: e.target_attraction,
            radius: e.target_radius,
        }
    }

    /// The value its export tag reads (`ObjectNodeEmitter::GetExportValue` 0x0053DAD0), as a clip's key holds it; a
    /// tag that is not an emitter's reads zeros.
    pub fn value(&self, parameter: u32) -> [f32; 4] {
        let one = |x: f32| [x, 0.0, 0.0, 0.0];
        match parameter {
            tag::LIFE => one(self.life),
            tag::LIFE_RANGE => one(self.life_range),
            tag::BIRTH_RATE => one(self.birth_rate),
            tag::BIRTH_RATE_RANGE => one(self.birth_rate_range),
            tag::INITIAL_SPEED => one(self.speed),
            tag::INITIAL_SPEED_RANGE => one(self.speed_range),
            tag::ACCELERATION => one(self.acceleration),
            tag::GRAVITY => one(self.gravity),
            tag::ROTATION_SPEED => one(self.spin),
            tag::ROTATION_SPEED_RANGE => one(self.spin_range),
            tag::SPAWN_SPREAD_X => one(self.spawn_spread[0]),
            tag::SPAWN_SPREAD_Y => one(self.spawn_spread[1]),
            tag::MOVEMENT_SPREAD_X => one(self.movement_spread[0]),
            tag::MOVEMENT_SPREAD_Y => one(self.movement_spread[1]),
            tag::MOVEMENT_DELAY => one(self.movement_delay),
            tag::SCALE_RANGE => one(self.scale_range),
            tag::COLOUR_MULTIPLIER => self.colour,
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour,
            tag::SCALE_X_MULTIPLIER => one(self.scale_x),
            tag::SCALE_Y_MULTIPLIER => one(self.scale_y),
            tag::ROTATIONAL_ACCELERATION => one(self.spin_acceleration),
            tag::WORLD_AXIS_ACCELERATION => {
                let Vec3 { x, y, z } = self.world_acceleration;
                [x, y, z, 0.0]
            }
            tag::TARGET_ATTRACTION => one(self.attraction),
            tag::TARGET_RADIUS => one(self.radius),
            _ => [0.0; 4],
        }
    }

    /// A clip's key written to the value its tag names, as it is keyed, with no conversion: a keyed spread is taken in
    /// radians, the unit the live value holds.
    pub fn set(&mut self, parameter: u32, v: [f32; 4]) {
        match parameter {
            tag::LIFE => self.life = v[0],
            tag::LIFE_RANGE => self.life_range = v[0],
            tag::BIRTH_RATE => self.birth_rate = v[0],
            tag::BIRTH_RATE_RANGE => self.birth_rate_range = v[0],
            tag::INITIAL_SPEED => self.speed = v[0],
            tag::INITIAL_SPEED_RANGE => self.speed_range = v[0],
            tag::ACCELERATION => self.acceleration = v[0],
            tag::GRAVITY => self.gravity = v[0],
            tag::ROTATION_SPEED => self.spin = v[0],
            tag::ROTATION_SPEED_RANGE => self.spin_range = v[0],
            tag::SPAWN_SPREAD_X => self.spawn_spread[0] = v[0],
            tag::SPAWN_SPREAD_Y => self.spawn_spread[1] = v[0],
            tag::MOVEMENT_SPREAD_X => self.movement_spread[0] = v[0],
            tag::MOVEMENT_SPREAD_Y => self.movement_spread[1] = v[0],
            tag::MOVEMENT_DELAY => self.movement_delay = v[0],
            tag::SCALE_RANGE => self.scale_range = v[0],
            tag::COLOUR_MULTIPLIER => self.colour = v,
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour = v,
            tag::SCALE_X_MULTIPLIER => self.scale_x = v[0],
            tag::SCALE_Y_MULTIPLIER => self.scale_y = v[0],
            tag::ROTATIONAL_ACCELERATION => self.spin_acceleration = v[0],
            tag::WORLD_AXIS_ACCELERATION => self.world_acceleration = Vec3::new(v[0], v[1], v[2]),
            tag::TARGET_ATTRACTION => self.attraction = v[0],
            tag::TARGET_RADIUS => self.radius = v[0],
            _ => {}
        }
    }
}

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
    /// The time the physics scene stepped by this frame (its substeps, `crate::physics::physics_scene::SceneClock`): a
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
    /// The emitter of model node `item` (copy `copy` of a crust hook's subtree) as its node is made: its live values the
    /// blueprint's, nothing born, not armed, never updated. `tangents` says its material's vertex; `target` is what its
    /// maker resolved.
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

    /// Its distance fade's amount, which its quads' alpha takes.
    pub fn fade_amount(&self) -> f32 {
        self.fade.amount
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
    pub fn bind_shapes(&mut self, shapes: Vec<WorldShape>) {
        self.shares.resize(shapes.len(), 0.0);
        self.shapes = shapes;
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
    /// switch at slot 0xF8 and the Object's flag at the add, 0x0053A260, which DAOLib's reading has and Paragon has not).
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
    /// every sprite and ribbon emitter with an opacity above 0 and its Object's emit bit (or gated, which skips the emit
    /// bit's test), seen or not, faded or not, so that the share each emitter is granted is the exe's; then given back
    /// only where it is shown: not faded out by distance, and seen where it is updated only when seen. None draws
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
        let quads = quads(self, emitter, at, frame.scale, opacity, tangents, linked, budget);
        let granted = quads.as_ref().map_or(0, Vec::len);
        fill_bounds(self, emitter, frame.scale, tangents, granted);
        let shown = !self.fade.hidden && (frame.seen || !emitter.update_only_when_visible);
        quads.filter(|_| shown)
    }

    /// Its distance fade for the frame (`EclipseUmbraScene::UpdateEmitters` 0x00467380): `step` real seconds, the eye,
    /// and the reach of its LOD.
    pub fn fade_by_distance(&mut self, step: f32, eye: Vec3, reach: f32) {
        self.bounds.update_emitters(&mut self.fade, step, eye, reach);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::math::{Quat, Vec2, Vec3};
    #[allow(unused_imports)]
    use crate::rendering::emitter::blueprint::*;
    use crate::rendering::emitter::particle::{Particle, life_share};
    #[allow(unused_imports)]
    use crate::rendering::emitter::sim::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::test_frames::*;

    /// A sphere at `x` of volume 1.
    fn world_sphere(x: f32) -> WorldShape {
        WorldShape {
            kind: ShapeKind::Sphere,
            a: Vec3::new(x, 0.0, 0.0),
            b: Vec3::new(x, 0.0, 0.0),
            radius: 1.0,
            half: Vec3::ZERO,
            axes: [Vec3::X, Vec3::Y, Vec3::Z],
            volume: 1.0,
        }
    }

    fn attached(kind: u32) -> Emitter {
        Emitter {
            attachment: Some(Attachment {
                kind,
                ..Default::default()
            }),
            ..Default::default()
        }
    }

    fn places(shapes: Option<Vec<WorldShape>>) -> Option<Vec<f32>> {
        shapes.map(|s| s.iter().map(|w| w.a.x).collect())
    }

    /// CreateStandardEmitter 0x005609E0: a blueprint with a mesh particle model (+0x2C0, 0x00560A0E) is a mesh emitter
    /// (0x00560080), its link bit (+0x130 bit 0x20) not looked at: linked and meshed is no ribbon.
    #[test]
    fn create_standard_emitter_0x005609e0_a_mesh_model_wins_over_the_link() {
        let mut emitter = Emitter {
            link_particles_together: true,
            mesh_particle_model: "fx_rock".into(),
            ..Default::default()
        };
        assert!(!is_ribbon(&emitter));
        emitter.link_particles_together = false;
        assert!(!is_ribbon(&emitter));
    }

    /// CreateStandardEmitter 0x005609E0: with no mesh model, the link bit (0x00560A29) makes a linked sprite node
    /// (0x005600E0), and its absence a plain sprite node (0x00560140).
    #[test]
    fn create_standard_emitter_0x005609e0_without_a_mesh_the_link_makes_a_ribbon() {
        let mut emitter = Emitter {
            link_particles_together: true,
            ..Default::default()
        };
        assert!(is_ribbon(&emitter));
        emitter.link_particles_together = false;
        assert!(!is_ribbon(&emitter));
    }

    /// CreatePhysicsEmitter 0x00560E10: the physics maker builds a physics sprite node whatever the mesh particle model
    /// (its only branch on the node kind is `TEST byte ptr [ESI + 0x130], 0x20` at 0x00560E3E, choosing 0x005601A0 or
    /// 0x00560200, both physics sprite nodes): a physics emitter with a model is no mesh emitter,
    /// while a standard one with the same model is.
    #[test]
    fn create_physics_emitter_0x00560e10_a_mesh_model_makes_no_mesh_emitter() {
        let mut emitter = Emitter {
            mesh_particle_model: "fx_rock".into(),
            is_physics_emitter: true,
            ..Default::default()
        };
        assert!(!is_mesh_emitter(&emitter));
        emitter.is_physics_emitter = false;
        assert!(is_mesh_emitter(&emitter));
        emitter.mesh_particle_model.clear();
        assert!(!is_mesh_emitter(&emitter));
    }

    /// CreatePhysicsEmitter 0x00560E10: the link bit (+0x130 bit 0x20, 0x00560E3E) alone picks the linked physics node
    /// (0x005601A0) over the plain one (0x00560200): linked and physics is a ribbon even with a mesh model.
    #[test]
    fn create_physics_emitter_0x00560e10_the_link_alone_makes_a_ribbon() {
        let mut emitter = Emitter {
            link_particles_together: true,
            mesh_particle_model: "fx_rock".into(),
            is_physics_emitter: true,
            ..Default::default()
        };
        assert!(is_ribbon(&emitter));
        emitter.mesh_particle_model.clear();
        assert!(is_ribbon(&emitter));
        emitter.link_particles_together = false;
        assert!(!is_ribbon(&emitter));
        emitter.mesh_particle_model = "fx_rock".into();
        assert!(!is_ribbon(&emitter));
    }

    /// CreatePhysicsEmitter 0x00560E10: a standard emitter keeps the numbers the physics maker drops, so the drop is the
    /// physics flag's alone (the standard maker copies +0x194, +0x1AC and +0x1C8/+0x1CC at 0x00560ACD-0x00560B41).
    #[test]
    fn create_physics_emitter_0x00560e10_a_standard_emitter_keeps_acceleration() {
        let emitter = Emitter {
            acceleration: 5.0,
            rotational_acceleration: 5.0,
            movement_spread_x: 30.0,
            gravity_multiplier: 2.0,
            is_physics_emitter: false,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        assert_ne!(live.acceleration, 0.0);
        assert_ne!(live.spin_acceleration, 0.0);
        assert_ne!(live.movement_spread, [0.0; 2]);
        assert_eq!(live.gravity, 2.0);
    }

    /// 0x00548B66-0x00548C0E: every type-4 emitter of a non-crust effect is born on the followed actor's shapes.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_every_type_4_emitter() {
        let owner = [world_sphere(1.0)];
        let followed = [world_sphere(2.0), world_sphere(3.0)];
        let emitter = attached(FOLLOWED_ACTOR_ATTACHMENT);
        for _ in 0..2 {
            assert_eq!(
                places(attachment_shapes(&emitter, &owner, || None, &followed)),
                Some(vec![2.0, 3.0])
            );
        }
    }

    /// 0x00548BD6: an emitter whose attachment is not type 4 is not bound to the followed actor: it keeps the owner's own.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_leaves_other_types_their_owners_shapes() {
        let owner = [world_sphere(1.0)];
        let followed = [world_sphere(2.0)];
        assert_eq!(
            places(attachment_shapes(&attached(1), &owner, || None, &followed)),
            Some(vec![1.0])
        );
    }

    /// 0x0054DE56 then 0x0054DF0C: a crust effect's type-4 emitters take their bone's shapes (the followed route binds
    /// none for an effect with a crust map, 0x00548A95); with neither, an emitter's binding is left as it was.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_yields_to_the_crust_route() {
        let emitter = attached(FOLLOWED_ACTOR_ATTACHMENT);
        assert_eq!(
            places(attachment_shapes(&emitter, &[], || Some(vec![world_sphere(5.0)]), &[])),
            Some(vec![5.0])
        );
        assert_eq!(
            places(attachment_shapes(&emitter, &[world_sphere(1.0)], || None, &[])),
            None
        );
    }

    /// The generator state whose next state is `next` (0x343FD is odd, so it has an inverse mod 2^32).
    fn state_before(next: u32) -> Lcg {
        let mut inverse: u32 = 0x343FD;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(0x343FD_u32.wrapping_mul(inverse)));
        }
        Lcg(next.wrapping_sub(0x269EC3).wrapping_mul(inverse))
    }

    #[test]
    fn a_signed_draw_advances_the_shared_state_once() {
        let mut random = Lcg(0);
        random.signed_unit();
        assert_eq!(random.0, 0x269EC3);
        random.signed_unit();
        assert_eq!(random.0, 0x269EC3_u32.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
        // The state wraps.
        let mut random = Lcg(u32::MAX);
        random.signed_unit();
        assert_eq!(random.0, u32::MAX.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
    }

    /// GetExportValue 0x0053DAD0 hands the animation the live float itself: a keyed spread is written as it is keyed, into
    /// the float the loader's radians are in (0x0053EF84 to 0x0053EFAE), where the blueprint's own degrees were made
    /// radians once at the load (0x00593178).
    #[test]
    fn a_keyed_spread_is_written_as_it_is_keyed() {
        let blueprint = Emitter {
            spawn_spread_x: 90.0,
            ..Emitter::default()
        };
        let mut live = Live::of(&blueprint);
        assert_eq!(
            live.spawn_spread[0],
            crate::math::angle::degrees_to_radians(90.0),
            "the file's degrees, once"
        );
        assert_eq!(live.value(tag::SPAWN_SPREAD_X)[0], live.spawn_spread[0]);
        for (parameter, key) in [
            (tag::SPAWN_SPREAD_X, 0.5),
            (tag::SPAWN_SPREAD_Y, 0.25),
            (tag::MOVEMENT_SPREAD_X, 1.5),
            (tag::MOVEMENT_SPREAD_Y, -0.75),
        ] {
            live.set(parameter, [key, 0.0, 0.0, 0.0]);
            assert_eq!(live.value(parameter)[0], key);
        }
        assert_eq!((live.spawn_spread, live.movement_spread), ([0.5, 0.25], [1.5, -0.75]));
    }

    #[test]
    fn a_signed_draw_spans_minus_1_to_1() {
        assert_eq!(state_before(0).signed_unit(), -1.0);
        assert_eq!(state_before(0x8000_0000).signed_unit(), -1.0);
        assert_eq!(state_before(0x7FFF_0000).signed_unit(), 1.0);
        assert_eq!(state_before(u32::MAX).signed_unit(), 1.0);
    }

    /// A physics emitter has no blueprint acceleration or movement spread (0x00560E10).
    #[test]
    fn a_physics_emitter_ignores_acceleration() {
        let emitter = Emitter {
            acceleration: 5.0,
            rotational_acceleration: 5.0,
            movement_spread_x: 30.0,
            gravity_multiplier: 2.0,
            is_physics_emitter: true,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        assert_eq!(live.acceleration, 0.0);
        assert_eq!(live.spin_acceleration, 0.0);
        assert_eq!(live.movement_spread, [0.0; 2]);
        assert_eq!(live.gravity, 2.0);
    }

    fn presimulated(time: f32, emitter: &Emitter) -> EmitterSim {
        let mut sim = EmitterSim::bare(emitter);
        let a = NodeFrame::default();
        presimulate_emitter(
            &mut sim,
            emitter,
            time,
            false,
            a,
            a.pose(),
            Quat::IDENTITY,
            None,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        sim
    }

    fn steady() -> Emitter {
        Emitter {
            birth_rate: 30.0,
            life: 10.0,
            ..Emitter::default()
        }
    }

    #[test]
    fn an_effect_with_a_presimulate_time_starts_its_emitters_already_running() {
        assert!(!presimulated(1.0, &steady()).particles.is_empty());
    }

    #[test]
    fn an_effect_with_no_presimulate_time_starts_its_emitters_bare() {
        for time in [0.0, -1.0] {
            let sim = presimulated(time, &steady());
            assert!(sim.particles.is_empty(), "time {time}");
            assert_eq!(sim.carry, 0.0, "time {time}");
        }
    }

    #[test]
    fn a_nan_presimulate_time_presimulates_nothing() {
        let sim = presimulated(f32::NAN, &steady());
        assert!(sim.particles.is_empty());
        assert_eq!(sim.carry, 0.0);
    }

    #[test]
    fn every_emitter_of_the_effect_is_presimulated() {
        let emitters = [steady(), steady(), steady()];
        for e in &emitters {
            assert!(!presimulated(1.0, e).particles.is_empty());
        }
    }

    #[test]
    fn an_emitter_already_stepped_is_not_presimulated_again() {
        let emitter = steady();
        let mut sim = EmitterSim::bare(&emitter);
        let a = NodeFrame::default();
        sim.previous = Some((a, a.pose()));
        presimulate_emitter(
            &mut sim,
            &emitter,
            1.0,
            false,
            a,
            a.pose(),
            Quat::IDENTITY,
            None,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(sim.particles.is_empty());
    }

    /// Update 0x00552CF0 with (1, T), 0x00552D8A-0x00552DFC: max(1, trunc(T / 0.0666)) steps of 0.0666 s.
    #[test]
    fn a_presimulation_runs_its_whole_steps_and_at_least_one() {
        let emitter = Emitter {
            life: 100.0,
            ..Emitter::default()
        };
        for (time, steps) in [(0.01, 1.0), (0.2, 3.0), (1.0, 15.0)] {
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles.push(Particle {
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
                body: Vec3::ZERO,
                falls: None,
                age: 0.0,
                inv_life: 0.01,
                size: 1.0,
                spin: 0.0,
                angle: 0.0,
                frame: 0.0,
                axes: crate::rendering::emitter::orientation::WORLD_AXES,
            });
            let a = NodeFrame::default();
            presimulate_emitter(
                &mut sim,
                &emitter,
                time,
                false,
                a,
                a.pose(),
                Quat::IDENTITY,
                None,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            let age = sim.particles[0].age;
            assert!((age - steps * PRESIMULATE_STEP).abs() < 1e-5, "time {time}: age {age}");
        }
    }

    /// A mesh emitter: a mesh particle model, not physics.
    fn meshed(emitter: Emitter) -> Emitter {
        Emitter {
            mesh_particle_model: "chunk.mmh".to_owned(),
            ..emitter
        }
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 with (1, T), 0x00584008-0x00584024: trunc(T / 0.0666) steps
    /// of 0.0666 s, with no minimum of one: a time below one step runs none.
    #[test]
    fn object_node_emitter_mesh_update_presimulates_whole_steps_with_no_minimum() {
        let emitter = meshed(Emitter {
            life: 100.0,
            ..Emitter::default()
        });
        for (time, steps) in [(0.01, 0.0), (0.2, 3.0), (1.0, 15.0)] {
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles.push(Particle {
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
                body: Vec3::ZERO,
                falls: None,
                age: 0.0,
                inv_life: 0.01,
                size: 1.0,
                spin: 0.0,
                angle: 0.0,
                frame: 0.0,
                axes: crate::rendering::emitter::orientation::WORLD_AXES,
            });
            let a = NodeFrame::default();
            presimulate_emitter(
                &mut sim,
                &emitter,
                time,
                true,
                a,
                a.pose(),
                Quat::IDENTITY,
                None,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            let age = sim.particles[0].age;
            assert!((age - steps * PRESIMULATE_STEP).abs() < 1e-5, "time {time}: age {age}");
        }
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: no visibility, opacity or emit-bit test before its work
    /// (0x00583F91 on; ComputeSpawnCount at 0x00584451 with no emit bit read), so unseen where it is updated only when
    /// seen and at opacity 0 a mesh emitter still ages and births.
    #[test]
    fn object_node_emitter_mesh_update_has_no_gate() {
        let emitter = meshed(Emitter {
            update_only_when_visible: true,
            ..emitting()
        });
        let mut sim = EmitterSim::bare(&emitter);
        sim.previous = Some((at(0.0), at(0.0).pose()));
        let unseen = UpdateInput {
            seen: false,
            ..input(0.0, 0.5, at(0.0))
        };
        update(
            &mut sim,
            &emitter,
            unseen,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert_eq!(sim.particles.len(), 5);
        update(
            &mut sim,
            &emitter,
            unseen,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!((sim.particles[0].age - 0.5).abs() < 1e-6);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 with (1, -1): a time below 0 is the blueprint's (+0xD0,
    /// 0x00583FE1-0x00584000), which an effect's first update carries as its presimulate time: 1 s is 15 steps of
    /// 0.0666 s, one birth each at 30 a second.
    #[test]
    fn object_node_emitter_mesh_update_presimulates_the_blueprints_time() {
        let emitter = meshed(steady());
        let mut sim = EmitterSim::bare(&emitter);
        let frame = UpdateInput {
            presimulate: 1.0,
            ..input(1.0, 0.0, at(0.0))
        };
        update(
            &mut sim,
            &emitter,
            frame,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert_eq!(sim.particles.len(), 15);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80 with presimulate 0 (0x00584045-0x0058407C): one step of the
    /// frame's delta, which ages a particle by it once.
    #[test]
    fn object_node_emitter_mesh_update_is_one_step_of_the_frames_delta() {
        let emitter = meshed(Emitter {
            life: 100.0,
            ..Emitter::default()
        });
        let mut sim = EmitterSim::bare(&emitter);
        sim.previous = Some((at(0.0), at(0.0).pose()));
        sim.particles.push(Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            falls: None,
            age: 0.5,
            inv_life: 0.01,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::emitter::orientation::WORLD_AXES,
        });
        let frame = UpdateInput {
            ..input(1.0, 0.25, at(0.0))
        };
        update(
            &mut sim,
            &emitter,
            frame,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert_eq!(sim.particles.len(), 1);
        assert_eq!(sim.particles[0].age, 0.75);
    }

    /// ObjectNodeEmitterMesh<MeshParticle>::Update 0x00583F80: the count of particles to update is read once before the
    /// steps (+0x504 at 0x005841D8, the loop coming back to 0x005841EA), so what a mesh emitter's presimulation bears is
    /// never aged by its later steps; the sprite's update ages every particle each step, so its first-born is 14 steps old
    /// after 15.
    #[test]
    fn object_node_emitter_mesh_update_does_not_age_what_its_presimulation_bears() {
        let run = |chunky: bool| {
            let emitter = if chunky { meshed(steady()) } else { steady() };
            let mut sim = EmitterSim::bare(&emitter);
            let a = NodeFrame::default();
            presimulate_emitter(
                &mut sim,
                &emitter,
                1.0,
                chunky,
                a,
                a.pose(),
                Quat::IDENTITY,
                None,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            sim.particles.iter().map(|p| p.age).collect::<Vec<f32>>()
        };
        let mesh = run(true);
        assert_eq!(mesh.len(), 15);
        assert!(mesh.iter().all(|&age| age == 0.0), "{mesh:?}");
        let sprite = run(false);
        let oldest = sprite.iter().copied().fold(0.0, f32::max);
        assert!((oldest - 14.0 * PRESIMULATE_STEP).abs() < 1e-5, "{sprite:?}");
    }

    fn at(x: f32) -> NodeFrame {
        from_translation(Vec3::new(x, 0.0, 0.0))
    }

    /// A seen emitter's frame at `now`, nothing to presimulate, emitting.
    fn input(opacity: f32, step: f32, now: NodeFrame) -> UpdateInput {
        UpdateInput {
            presimulate: 0.0,
            seen: true,
            opacity,
            step,
            now,
            frame: now.pose(),
            orientation: Quat::IDENTITY,
            target: None,
            emit: true,
            teleported: false,
        }
    }

    /// Ten births a second, each living ten seconds.
    fn emitting() -> Emitter {
        Emitter {
            birth_rate: 10.0,
            life: 10.0,
            ..Emitter::default()
        }
    }

    /// Update 0x00552CF0: `UpdateMotionFrames(0)` (0x00552D7F) comes after the gate (0x00552D57), so a gated update leaves
    /// the previous place, and the next update that runs is born along the whole move since, a draw over 32767 of it.
    #[test]
    fn a_gated_update_keeps_the_place_before() {
        let emitter = emitting();
        let mut sim = EmitterSim::bare(&emitter);
        sim.previous = Some((at(0.0), at(0.0).pose()));
        update(
            &mut sim,
            &emitter,
            input(0.0, 0.5, at(5.0)),
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(sim.particles.is_empty());
        assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(0.0));
        update(
            &mut sim,
            &emitter,
            input(1.0, 0.5, at(10.0)),
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        // The first draw of a state of 1 is 41: born 41 / 32767 of the way from 0 to 10.
        assert_eq!(sim.particles.len(), 5);
        let first = sim.particles[0].position.x;
        assert!((first - 10.0 * 41.0 / 32767.0).abs() < 1e-5, "{first}");
        assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(10.0));
    }

    /// `SetPlaceTeleport` 0x00547940 resets the motion frames outside the update (`UpdateMotionFrames(1)`, 0x00547A96), so
    /// a teleport while the update is gated still makes the new place the previous one.
    #[test]
    fn a_gated_update_takes_a_teleport() {
        let emitter = emitting();
        let mut sim = EmitterSim::bare(&emitter);
        sim.previous = Some((at(0.0), at(0.0).pose()));
        let teleport = UpdateInput {
            teleported: true,
            ..input(0.0, 0.5, at(5.0))
        };
        update(
            &mut sim,
            &emitter,
            teleport,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(5.0));
    }

    /// Update 0x00552CF0 with (1, -1): the gate (0x00552D57) comes before the presimulation's branch (0x00552D84), so an
    /// emitter gated at its presimulation runs none of it, and none later when its opacity rises.
    #[test]
    fn a_gated_presimulation_is_not_run_later() {
        let emitter = emitting();
        let mut sim = EmitterSim::bare(&emitter);
        let gated = UpdateInput {
            presimulate: 1.0,
            ..input(0.0, 0.0, at(0.0))
        };
        update(
            &mut sim,
            &emitter,
            gated,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(sim.particles.is_empty());
        let open = UpdateInput {
            presimulate: 1.0,
            ..input(1.0, 0.0, at(0.0))
        };
        update(
            &mut sim,
            &emitter,
            open,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(sim.particles.is_empty());
        // Not gated, the same emitter is presimulated at its first update.
        let mut sim = EmitterSim::bare(&emitter);
        update(
            &mut sim,
            &emitter,
            open,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(!sim.particles.is_empty());
    }

    /// Update 0x00552CF0 through its gate (0x00552D40-0x00552D57): unseen where it is updated only when seen, or at an
    /// opacity of 0 or less or a NaN, nothing ages and nothing is born; else the frame's one step runs.
    #[test]
    fn a_gated_update_neither_ages_nor_births() {
        let aged = |only_seen: bool, seen: bool, opacity: f32| {
            let emitter = Emitter {
                update_only_when_visible: only_seen,
                ..emitting()
            };
            let mut sim = EmitterSim::bare(&emitter);
            sim.particles.push(Particle {
                position: Vec3::ZERO,
                velocity: Vec3::ZERO,
                body: Vec3::ZERO,
                falls: None,
                age: 0.0,
                inv_life: 0.01,
                size: 1.0,
                spin: 0.0,
                angle: 0.0,
                frame: 0.0,
                axes: crate::rendering::emitter::orientation::WORLD_AXES,
            });
            let frame = UpdateInput {
                seen,
                ..input(opacity, 0.5, at(0.0))
            };
            update(
                &mut sim,
                &emitter,
                frame,
                None,
                1.0,
                &mut Lcg::default(),
                &Eye::default(),
            );
            (sim.particles[0].age, sim.particles.len())
        };
        assert_eq!(aged(true, false, 1.0), (0.0, 1));
        for opacity in [0.0, -0.5, f32::NAN] {
            assert_eq!(aged(false, true, opacity), (0.0, 1), "opacity {opacity}");
        }
        assert_eq!(aged(true, true, 0.25), (0.5, 6));
        assert_eq!(aged(false, false, 0.25), (0.5, 6));
    }

    /// An emitter carried with its own frame (inheritance 1), born nothing.
    fn inheriting() -> Emitter {
        Emitter {
            life: 10.0,
            particle_inheritance: 1,
            ..Emitter::default()
        }
    }

    /// A still particle at `x` on the x axis, young and long lived.
    fn still_at(x: f32) -> Particle {
        aged_particle(0.0, 0.1).at(Vec3::new(x, 0.0, 0.0))
    }

    trait At {
        fn at(self, position: Vec3) -> Self;
    }

    impl At for Particle {
        fn at(mut self, position: Vec3) -> Self {
            self.position = position;
            self
        }
    }

    /// One running update of `emitter` at `now`, of a half second, with a fresh draw state.
    fn run(sim: &mut EmitterSim, emitter: &Emitter, input: UpdateInput) {
        update(sim, emitter, input, None, 1.0, &mut Lcg::default(), &Eye::default());
    }

    /// UpdateMotionFrames 0x00542440 with no reset (from Update 0x00552D7F): the place before (+0x460) is the one the last
    /// update left (0x0054245B), so a step's births are laid along the whole move since it, a draw over 32767 of the way,
    /// and the place now is kept for the next.
    #[test]
    fn update_motion_frames_without_a_reset_spans_the_move_since_the_last_update() {
        let emitter = emitting();
        let mut sim = EmitterSim::bare(&emitter);
        run(&mut sim, &emitter, input(1.0, 0.5, at(0.0)));
        assert_eq!(sim.particles.len(), 5);
        run(&mut sim, &emitter, input(1.0, 0.5, at(10.0)));
        assert_eq!(sim.particles.len(), 10);
        let first = sim.particles[5].position.x;
        assert!((first - 10.0 * 41.0 / 32767.0).abs() < 1e-5, "{first}");
        for p in &sim.particles[5..] {
            assert!((0.0..=10.0).contains(&p.position.x), "{:?}", p.position);
        }
        assert_eq!(
            sim.previous.map(|(p, f)| (p.matrix.translation().x, f.position.x)),
            Some((10.0, 10.0))
        );
    }

    /// UpdateMotionFrames 0x00542440 with a reset (`SetPlaceTeleport` 0x00547940): the frames before are made the new ones
    /// (0x005425A0-0x005425E5), so the step spans no move: every birth is on the new place and nothing is carried.
    #[test]
    fn update_motion_frames_with_a_reset_spans_no_move_and_carries_nothing() {
        let emitter = Emitter {
            particle_inheritance: 1,
            ..emitting()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.previous = Some((at(0.0), at(0.0).pose()));
        sim.particles.push(still_at(1.0));
        let teleport = UpdateInput {
            teleported: true,
            ..input(1.0, 0.5, at(10.0))
        };
        run(&mut sim, &emitter, teleport);
        assert_eq!(sim.particles[0].position.x, 1.0, "not carried");
        assert_eq!(sim.particles.len(), 6);
        for p in &sim.particles[1..] {
            assert_eq!(p.position.x, 10.0);
        }
        // The same move without the teleport carries the particle with the frame.
        let mut sim = EmitterSim::bare(&inheriting());
        sim.previous = Some((at(0.0), at(0.0).pose()));
        sim.particles.push(still_at(1.0));
        run(&mut sim, &inheriting(), input(1.0, 0.5, at(10.0)));
        assert!(
            (sim.particles[0].position.x - 11.0).abs() < 1e-5,
            "{:?}",
            sim.particles[0].position
        );
    }

    /// An emitter's first update has no frames before it: it takes the ones now, as a reset does, so it is born on its
    /// place and carries nothing.
    #[test]
    fn update_motion_frames_at_the_first_update_takes_the_frames_now() {
        let emitter = Emitter {
            particle_inheritance: 1,
            ..emitting()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.particles.push(still_at(1.0));
        run(&mut sim, &emitter, input(1.0, 0.5, at(10.0)));
        assert_eq!(sim.particles[0].position.x, 1.0, "not carried");
        assert_eq!(sim.particles.len(), 6);
        for p in &sim.particles[1..] {
            assert_eq!(p.position.x, 10.0);
        }
        assert_eq!(sim.previous.map(|(p, _)| p.matrix.translation().x), Some(10.0));
    }

    /// UpdateMotionFrames 0x00542440 keeps the conjugate of the frame's orientation before (`Quaternion::Conjugate`
    /// 0x004CBCB0 into +0x4B0), and a particle goes to R_now conj(R_before) (p - place before) + place now: turned back out
    /// of the old frame, then into the new.
    #[test]
    fn update_motion_frames_carries_by_the_conjugate_of_the_orientation_before() {
        let emitter = inheriting();
        let mut sim = EmitterSim::bare(&emitter);
        let turned: NodeFrame = from_rotation_z(std::f32::consts::FRAC_PI_2);
        sim.previous = Some((turned, turned.pose()));
        sim.particles.push(still_at(1.0));
        run(
            &mut sim,
            &emitter,
            UpdateInput {
                emit: false,
                ..input(1.0, 0.5, at(10.0))
            },
        );
        // (1, 0, 0) turned back a quarter about z is (0, -1, 0), then placed at 10.
        let p = sim.particles[0].position;
        assert!((p - Vec3::new(10.0, -1.0, 0.0)).abs().max_element() < 1e-5, "{p:?}");
        assert_eq!(sim.previous.map(|(_, f)| f.orientation), Some(Quat::IDENTITY));
    }

    /// UpdateMotionFrames 0x00542440, inheritance 1 (0x00542504-0x00542525): the frame is the node's own place (+0x450
    /// into +0x470) and orientation (+0x490 into +0x4A0), and no scale of its matrix.
    #[test]
    fn update_motion_frames_inheritance_1_takes_the_nodes_own_place_and_orientation() {
        let turn = Quat::from_rotation_z(0.5);
        let node: NodeFrame = from_scale_rotation_translation(Vec3::new(2.0, 3.0, 4.0), turn, Vec3::new(3.0, 4.0, 5.0));
        let frame = node.pose();
        assert!(
            (frame.position - Vec3::new(3.0, 4.0, 5.0)).abs().max_element() < 1e-5,
            "{frame:?}"
        );
        assert_eq!(frame.orientation, turn);
    }

    /// ReadEmitterBlueprint 0x00592C60: the spawn and movement spreads are the file's degrees times the double at
    /// 0x00AF14C0 ([`crate::math::angle::RADIANS_PER_DEGREE`]), rounded to a float (FMUL at 0x00593178-0x0059321D); the
    /// floats beside them are kept as the file has them.
    #[test]
    fn read_emitter_blueprint_turns_only_the_spreads_to_radians() {
        let emitter = Emitter {
            spawn_spread_x: 180.0,
            spawn_spread_y: 90.0,
            movement_spread_x: 45.0,
            movement_spread_y: -30.0,
            initial_rotation_speed: 2.0,
            initial_rotation_speed_range: 1.0,
            rotational_acceleration: 3.0,
            inv_movement_spread_update_delay: 4.0,
            ..Default::default()
        };
        let live = Live::of(&emitter);
        let radians = |degrees: f32| (f64::from(degrees) * crate::math::angle::RADIANS_PER_DEGREE) as f32;
        assert_eq!(live.spawn_spread, [radians(180.0), radians(90.0)]);
        assert_eq!(live.movement_spread, [radians(45.0), radians(-30.0)]);
        assert_ne!(live.spawn_spread[0], std::f32::consts::PI, "not pi / 180");
        assert_eq!((live.spin, live.spin_range, live.spin_acceleration), (2.0, 1.0, 3.0));
        assert_eq!(live.movement_delay, 4.0);
    }

    /// ReadEmitterBlueprint 0x00592C60 (0x00593902-0x00593996): a mesh particle model's name makes a mesh emitter
    /// ("ChunkyParticle_" and the name); none, a sprite emitter.
    #[test]
    fn read_emitter_blueprint_a_mesh_model_name_makes_a_mesh_emitter() {
        let named = Emitter {
            mesh_particle_model: "fx_rock".into(),
            ..Default::default()
        };
        assert!(is_mesh_emitter(&named));
        assert!(!is_mesh_emitter(&Emitter::default()));
    }

    /// A particle at rest at the origin, at `age` with the inverse life `inv_life`.
    fn aged_particle(age: f32, inv_life: f32) -> Particle {
        Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            falls: None,
            age,
            inv_life,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: crate::rendering::emitter::orientation::WORLD_AXES,
        }
    }

    /// GetPercentLifeElapsed 0x0053F380: an inverse life of exactly -1 gives 0 before the age is looked at
    /// (0x0053F387, JNP at 0x0053F391), so a negative age or one long past gives 0 too.
    #[test]
    fn get_percent_life_elapsed_an_inverse_life_of_minus_1_gives_0() {
        for age in [0.0, 0.5, 5.0, 1000.0, -0.5, f32::NAN] {
            assert_eq!(life_share(&aged_particle(age, -1.0)), 0.0, "age {age}");
        }
    }

    /// GetPercentLifeElapsed 0x0053F380: an age below 0 gives 1 (JZ at 0x0053F39B to FLD1), whatever the inverse life.
    #[test]
    fn get_percent_life_elapsed_a_negative_age_gives_1() {
        for inv_life in [0.5, 0.0, -0.5, f32::INFINITY, f32::NAN] {
            assert_eq!(
                life_share(&aged_particle(-0.25, inv_life)),
                1.0,
                "inverse life {inv_life}"
            );
        }
        assert_eq!(life_share(&aged_particle(-0.0, 0.5)), 0.0, "-0 is not below 0");
    }

    /// GetPercentLifeElapsed 0x0053F380: an age of 0 or more gives age x inverse life while that is below 1
    /// (FMUL at 0x0053F3A0, JP at 0x0053F3AC), a negative share from a negative inverse life included.
    #[test]
    fn get_percent_life_elapsed_a_share_below_1_is_age_times_inverse_life() {
        assert_eq!(life_share(&aged_particle(0.25, 2.0)), 0.5);
        assert_eq!(life_share(&aged_particle(0.0, 2.0)), 0.0);
        assert_eq!(life_share(&aged_particle(3.0, 0.0)), 0.0);
        assert_eq!(life_share(&aged_particle(2.0, -0.5)), -1.0);
        assert_eq!(life_share(&aged_particle(4.0, -2.0)), -8.0);
    }

    /// GetPercentLifeElapsed 0x0053F380: a share of 1 or more gives exactly 1 (0x0053F3AE).
    #[test]
    fn get_percent_life_elapsed_a_share_of_1_or_more_gives_1() {
        assert_eq!(life_share(&aged_particle(2.0, 0.5)), 1.0);
        assert_eq!(life_share(&aged_particle(3.0, 0.5)), 1.0);
        assert_eq!(life_share(&aged_particle(1.0, f32::INFINITY)), 1.0);
    }

    /// GetPercentLifeElapsed 0x0053F380: a share that is not a number compares unordered at 0x0053F3A9 and is
    /// returned as it is (JP at 0x0053F3AC), not held at 1.
    #[test]
    fn get_percent_life_elapsed_a_nan_share_is_returned_as_nan() {
        assert!(life_share(&aged_particle(0.0, f32::INFINITY)).is_nan(), "0 x infinity");
        assert!(life_share(&aged_particle(f32::NAN, 0.5)).is_nan(), "a NaN age");
    }

    /// GetPercentLifeElapsed 0x0053F380: a NaN inverse life is not the -1 sentinel (unordered, the JNP at 0x0053F391
    /// is not taken): a negative age gives 1, any other age a NaN share.
    #[test]
    fn get_percent_life_elapsed_a_nan_inverse_life_is_not_the_sentinel() {
        assert_eq!(life_share(&aged_particle(-0.25, f32::NAN)), 1.0);
        assert!(life_share(&aged_particle(0.0, f32::NAN)).is_nan());
        assert!(life_share(&aged_particle(0.5, f32::NAN)).is_nan());
    }

    /// 0x00552D44-0x00552D46: limited to updates when seen and not seen, the update runs nothing.
    #[test]
    fn an_emitter_updated_only_when_seen_does_not_run_unseen() {
        assert!(!update_runs(true, false, 1.0));
        assert!(update_runs(true, true, 1.0));
    }

    /// 0x00552D4C-0x00552D57: an opacity of 0 or less, or a NaN, runs nothing, even when seen.
    #[test]
    fn an_emitter_with_no_opacity_does_not_run() {
        for opacity in [0.0, -0.5, f32::NAN] {
            assert!(!update_runs(false, true, opacity), "opacity {opacity}");
            assert!(!update_runs(true, true, opacity), "opacity {opacity}");
        }
        assert!(update_runs(false, true, 0.01));
    }

    /// 0x00552D40-0x00552D57: not limited to updates when seen, it runs whether or not it is seen.
    #[test]
    fn an_emitter_not_limited_to_being_seen_runs_unseen() {
        assert!(update_runs(false, false, 1.0));
    }
}
