//! The emitters of the effects (`ObjectNodeEmitterSprite`, 0x00552CF0): an emitter as it runs, its particles and live
//! values, and the system that runs them all each frame (`simulate_emitters`); below it, the steps, births and quads of
//! the particles, and the splats and mesh particles they leave.

pub(crate) mod birth;
pub(crate) mod fill;
pub(crate) mod mesh_particles;
pub(crate) mod splats;
pub(crate) mod step;

use crate::render::material::DaoVfxMesh;
use crate::render::render_path::PathCamera;
use crate::render::vfx::asset::tag;
use crate::render::vfx::emitter::fill::{QuadBudget, fill};
use crate::render::vfx::emitter::mesh_particles::draw_mesh_particles;
use crate::render::vfx::emitter::splats::{SplatRecord, draw_splats};
use crate::render::vfx::emitter::step::{step_emitter, step_emitter_over};
use crate::render::vfx::materials::VfxMaterial;
use crate::render::vfx::playing::{MOST_STEP, VisualEffect, node_of};
use crate::render::vfx::start::BoundShape;
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::LevelRoot;
use bevy::camera::primitives::{Aabb, Frustum, Sphere};
use bevy::math::Affine3A;
use bevy::prelude::*;
use daolib_sys::Emitter;
use paragon_core::particle_orientation::{Axes, Eye};

/// A bound shape in the level's space this frame: what PhysX's world getters give the sampler.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WorldShape {
    kind: daolib_sys::ShapeKind,
    /// A capsule's segment ends, a sphere's or box's centre in `a`.
    a: Vec3,
    b: Vec3,
    radius: f32,
    half: Vec3,
    /// The shape's turn's columns, its local x, y and z in the level (`getGlobalOrientation` +0x48): a box's surface
    /// normals (0x0081D284).
    axes: Mat3,
    volume: f32,
}

/// A presimulation's step (0x00AF8A3C).
const PRESIMULATE_STEP: f32 = 0.0666;

/// 2 / 32767, the double at 0x00AF7EB8 a signed draw's 15 bits are scaled by (0x0053DF54).
const SIGNED_SCALE: f64 = 6.103_701_895_199_438e-5;

/// MSVC's `rand` (`s = s * 0x343FD + 0x269EC3; r = (s >> 16) & 0x7FFF`), which every emitter
/// shares, never seeded (0x0053DF30): the distributions match the game's, not the sequence.
#[derive(Resource)]
pub(crate) struct Lcg(u32);

impl Default for Lcg {
    fn default() -> Self {
        Self(1)
    }
}

impl Lcg {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        ((self.0 >> 16) & 0x7FFF) as f32
    }

    /// In [0, 1).
    fn unit(&mut self) -> f32 {
        self.next() / 32768.0
    }

    /// `RandomSignedUnitFloat` (0x0053DF30): one draw in [-1, 1], `r * 2 / 32767 - 1` in doubles, rounded once to a float.
    fn signed(&mut self) -> f32 {
        (f64::from(self.raw()) * SIGNED_SCALE - 1.0) as f32
    }

    /// In [0, 1], as the spawn volumes and the ribbon draw it (rand / 32767).
    fn u(&mut self) -> f32 {
        self.next() / 32767.0
    }

    /// The draw itself, 0 to 32767, for a choice by `%`.
    fn raw(&mut self) -> u32 {
        self.next() as u32
    }
}

/// The spawn count's draws (0x0053EC80): `RandomSignedUnitFloat` (0x0053DF30) and `RandomUnitFloat` (0x0053DEF0, rand / 32767).
impl paragon_core::emitter::SpawnDraws for Lcg {
    fn signed_unit(&mut self) -> f32 {
        paragon_core::emitter::random_signed_unit_float(self.raw())
    }

    fn unit(&mut self) -> f32 {
        paragon_core::emitter::random_unit_float(self.raw())
    }
}

/// An emitter's live values: the blueprint's, as the clips' channels set them (a key replaces
/// the value: the wisp's duration keys its model's own). Angles in radians.
#[derive(Clone, Debug)]
pub(crate) struct Live {
    birth_rate: f32,
    birth_rate_range: f32,
    life: f32,
    life_range: f32,
    scale_range: f32,
    speed: f32,
    speed_range: f32,
    acceleration: f32,
    gravity: f32,
    spin: f32,
    spin_range: f32,
    spin_acceleration: f32,
    spawn_spread: Vec2,
    movement_spread: Vec2,
    movement_delay: f32,
    pub(crate) colour: Vec4,
    scale_x: f32,
    scale_y: f32,
    world_acceleration: Vec3,
    /// The splat's colour multiplier (+0x260; that clip tag 37 drives it is inferred).
    splat_colour: Vec4,
    /// TargetAttraction and TargetRadius (live +0x390, +0x394; clip tags 22 and 23).
    attraction: f32,
    radius: f32,
}

impl Live {
    /// The maker's copy (0x00560A0E): the physics maker (0x00560E10) copies no acceleration or rotational acceleration
    /// and forces the movement spread to 0 (0x00560F33-0x00560F39).
    pub(crate) fn of(e: &Emitter) -> Self {
        let mut live = Self::blueprint(e);
        if e.is_physics_emitter {
            live.acceleration = 0.0;
            live.spin_acceleration = 0.0;
            live.movement_spread = Vec2::ZERO;
        }
        live
    }

    fn blueprint(e: &Emitter) -> Self {
        Self {
            birth_rate: e.birth_rate,
            birth_rate_range: e.birth_rate_range,
            life: e.life,
            life_range: e.life_range,
            scale_range: e.scale_range,
            speed: e.initial_speed,
            speed_range: e.initial_speed_range,
            acceleration: e.acceleration,
            gravity: e.gravity_multiplier,
            spin: e.initial_rotation_speed,
            spin_range: e.initial_rotation_speed_range,
            spin_acceleration: e.rotational_acceleration,
            // The spreads are degrees in the file, made radians (0x00592C60).
            spawn_spread: Vec2::new(e.spawn_spread_x, e.spawn_spread_y) * std::f32::consts::PI / 180.0,
            movement_spread: Vec2::new(e.movement_spread_x, e.movement_spread_y) * std::f32::consts::PI / 180.0,
            movement_delay: e.inv_movement_spread_update_delay,
            colour: Vec4::from_array(e.age_map_colour_multiplier),
            scale_x: e.age_map_scale_x_multiplier,
            scale_y: e.age_map_scale_y_multiplier,
            world_acceleration: Vec3::from_array(e.world_axis_acceleration),
            splat_colour: e
                .splat
                .as_ref()
                .map_or(Vec4::ONE, |s| Vec4::from_array(s.colour_multiplier)),
            attraction: e.target_attraction,
            radius: e.target_radius,
        }
    }

    /// What `set` writes, as a key gives it: a channel's rest for the clips that do not key it.
    pub(crate) fn value(&self, parameter: u32) -> [f32; 4] {
        let radians = 180.0 / std::f32::consts::PI;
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
            tag::SPAWN_SPREAD_X => one(self.spawn_spread.x * radians),
            tag::SPAWN_SPREAD_Y => one(self.spawn_spread.y * radians),
            tag::MOVEMENT_SPREAD_X => one(self.movement_spread.x * radians),
            tag::MOVEMENT_SPREAD_Y => one(self.movement_spread.y * radians),
            tag::MOVEMENT_DELAY => one(self.movement_delay),
            tag::SCALE_RANGE => one(self.scale_range),
            tag::COLOUR_MULTIPLIER => self.colour.to_array(),
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour.to_array(),
            tag::SCALE_X_MULTIPLIER => one(self.scale_x),
            tag::SCALE_Y_MULTIPLIER => one(self.scale_y),
            tag::ROTATIONAL_ACCELERATION => one(self.spin_acceleration),
            tag::WORLD_AXIS_ACCELERATION => self.world_acceleration.extend(0.0).to_array(),
            tag::TARGET_ATTRACTION => one(self.attraction),
            tag::TARGET_RADIUS => one(self.radius),
            _ => [0.0; 4],
        }
    }

    pub(crate) fn set(&mut self, parameter: u32, v: [f32; 4]) {
        let degrees = std::f32::consts::PI / 180.0;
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
            tag::SPAWN_SPREAD_X => self.spawn_spread.x = v[0] * degrees,
            tag::SPAWN_SPREAD_Y => self.spawn_spread.y = v[0] * degrees,
            tag::MOVEMENT_SPREAD_X => self.movement_spread.x = v[0] * degrees,
            tag::MOVEMENT_SPREAD_Y => self.movement_spread.y = v[0] * degrees,
            tag::MOVEMENT_DELAY => self.movement_delay = v[0],
            tag::SCALE_RANGE => self.scale_range = v[0],
            tag::COLOUR_MULTIPLIER => self.colour = Vec4::from_array(v),
            tag::SPLAT_COLOUR_MULTIPLIER => self.splat_colour = Vec4::from_array(v),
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

/// A particle (0x80 bytes in the engine): in the level's space.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Particle {
    position: Vec3,
    velocity: Vec3,
    /// A physics particle's body velocity: the exe reads only the body's position back (0x00554220), so `velocity`
    /// keeps its birth value, which the facing modes read.
    body: Vec3,
    age: f32,
    /// 1 / its life; -1 for one that never ages out.
    inv_life: f32,
    size: f32,
    /// Revolutions a second.
    spin: f32,
    angle: f32,
    frame: f32,
    /// Its axes A and B and their normal (+0x40, +0x50, +0x60): set at its birth (`InitOrientation` 0x0057C520) and each
    /// step (`UpdateOrientation` 0x0057C7B0) by its facing; a mesh particle's A is its roll axis (`InitRoll` 0x005AC9A0).
    axes: Axes,
}

/// An emitter as it runs: its particles, its live values, its place last step and now.
pub(crate) struct EmitterSim {
    pub(crate) item: usize,
    /// Which copy of a crust hook's subtree it is (0 for any other): its node is `node_of(item, copy)`.
    pub(crate) copy: usize,
    pub(crate) live: Live,
    /// Its live values at rest: what a channel falls back to with no clip keying it.
    pub(crate) rest: Live,
    pub(crate) particles: Vec<Particle>,
    /// The spawn count's carry (0x0053EC80).
    pub(crate) carry: f32,
    /// A burst's arming by an event (+0x410).
    pub(crate) armed: bool,
    /// Its world place and turn, and its inheritance frame's, the step before.
    pub(crate) previous: Option<(Affine3A, Affine3A)>,
    /// A ribbon's own state, made at its first step.
    pub(crate) ribbon: Option<Ribbon>,
    /// Its distance fade: a second from shown to gone.
    pub(crate) fade: DistanceFade,
    /// The shapes its particles are born on, in the level's space this frame, and each one's carry of the births
    /// not yet whole (0x005420F0's per-record accumulator).
    pub(crate) shapes: Vec<WorldShape>,
    pub(crate) shares: Vec<f32>,
    /// A mesh emitter's particles as drawn, one entity each with a material of its own for its colour.
    pub(crate) chunky: Vec<(Entity, Handle<DaoVfxMesh>)>,
    /// Its splats, at most [`MOST_SPLATS`], and the entity drawing them.
    pub(crate) splats: Vec<SplatRecord>,
    pub(crate) splat_mesh: Option<(Entity, Handle<Mesh>)>,
    /// The entity drawing its quads, under the level's root.
    pub(crate) mesh_entity: Entity,
    pub(crate) mesh: Handle<Mesh>,
}

impl EmitterSim {
    /// How far its particles lie from where it last was, in the level's metres.
    fn reach(&self) -> f32 {
        let Some((at, _)) = self.previous else { return 0.0 };
        let at = Vec3::from(at.translation);
        self.particles
            .iter()
            .map(|p| p.position.distance(at))
            .fold(0.0, f32::max)
    }
}

#[cfg(test)]
impl EmitterSim {
    /// An emitter's sim with nothing born from it yet, as the tests begin: no particles, not armed.
    pub(crate) fn bare(emitter: &Emitter) -> Self {
        Self {
            item: 0,
            copy: 0,
            live: Live::of(emitter),
            rest: Live::of(emitter),
            chunky: Vec::new(),
            splats: Vec::new(),
            splat_mesh: None,
            particles: Vec::new(),
            carry: 0.0,
            armed: false,
            previous: None,
            ribbon: None,
            fade: DistanceFade::default(),
            shapes: Vec::new(),
            shares: Vec::new(),
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
        }
    }
}

/// An object placed with its emitters' motion frames reset (`SetPlaceTeleport`, Object slot 6, 0x00547940: the place, then
/// `UpdateMotionFrames(1)` on every emitter, so an emitter's previous frame is the new one and no particle is born along the
/// move; plain `SetPlace` leaves them). Sent for the object a script placed, which the level loader's placed models do at
/// their first step; that a script's SetPosition places by this and not by `SetPlace` is inferred.
#[derive(Message, Clone, Copy, Debug)]
pub struct PlaceTeleport(pub Entity);

/// What an emitter's drawing writes, and what moves it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct EmitterDraw<'w, 's> {
    budget: ResMut<'w, QuadBudget>,
    mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    /// The emitters' sort centres (#380).
    bounds: Query<'w, 's, &'static mut Aabb>,
    teleports: MessageReader<'w, 's, PlaceTeleport>,
    /// The graphics detail the emitters' distances follow (`SetGraphicsDetailLevel` 0x00458EB0).
    quality: Option<Res<'w, crate::render::shadow::Quality>>,
}

/// An emitter's place and inheritance frame the step before: its own where it has been stepped, else where it now is, and
/// where it now is again after a teleport (`UpdateMotionFrames(1)`).
fn motion_frames(
    previous: Option<(Affine3A, Affine3A)>,
    now: Affine3A,
    frame: Affine3A,
    teleported: bool,
) -> (Affine3A, Affine3A) {
    previous.filter(|_| !teleported).unwrap_or((now, frame))
}

/// `GraphicsStructures::Object::PresimulateEmitters` 0x00548320, for one of the effect's emitters before its first step: with
/// a blueprint presimulate time above 0 (`+0xD0`; 0, a negative time or a NaN runs nothing, 0x00548331-0x0054833E), each
/// emitter is presimulated with it (slot +0x88 with (1, -1.0), 0x0054839C): max(1, trunc(T / 0.0666)) steps of 0.0666 s
/// where it is, with the blueprint's values, emitting, no clip and no vertices. A mesh emitter has no visibility, emit-bit
/// or opacity gate on its update, so it ages and spawns culled or faded (0x00583F80), and its presimulation has no minimum
/// step and updates only the particles it had before its first step (`ObjectNodeEmitterMesh<MeshParticle>::Update`
/// 0x00583F80, the count read at 0x005841D8), so what its steps bear is born and not aged by them; an emitter updated only
/// when seen is not run (not yet seen then). The steps' count is `presimulate_steps`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn presimulate_emitter(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    time: f32,
    chunky: bool,
    now: Affine3A,
    frame: Affine3A,
    orientation: Quat,
    target: Option<Vec3>,
    ground: Option<&crate::movement::ground::Ground>,
    scale: f32,
    random: &mut Lcg,
    eye: &Eye,
) {
    // `time > 0.0` is false for a NaN, as the exe's unordered compare skips (JP 0x0054833E).
    if sim.previous.is_some() || time.partial_cmp(&0.0) != Some(std::cmp::Ordering::Greater) {
        return;
    }
    if !chunky && emitter.update_only_when_visible {
        return;
    }
    let steps = paragon_core::emitter_update::presimulate_steps(time, !chunky);
    // A mesh emitter's update reads the count of particles it updates once, before its steps (`+0x504` at 0x005841D8,
    // the steps' loop coming back to 0x005841EA), less one for each death (0x005843CC).
    let mut updated = sim.particles.len();
    for _ in 0..steps {
        step_emitter_over(
            sim,
            emitter,
            PRESIMULATE_STEP,
            now,
            now,
            frame,
            frame,
            orientation,
            target,
            true,
            ground,
            scale,
            random,
            chunky.then_some(&mut updated),
            eye,
        );
    }
}

/// What an emitter's update reads of its frame (see [`update`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct UpdateInput {
    /// The effect's presimulate time (blueprint +0xD0).
    pub(crate) presimulate: f32,
    /// A mesh emitter, whose own update has no gate (0x00583F80).
    pub(crate) chunky: bool,
    /// Whether the emitter's object was seen (the graphics singleton's slot 0xF8 off, or the object's flag 0x20).
    pub(crate) seen: bool,
    /// The emitter's opacity (+0x4E0).
    pub(crate) opacity: f32,
    /// This frame's step (the object's frame delta, 0x00552E02-0x00552E3B).
    pub(crate) step: f32,
    pub(crate) now: Affine3A,
    pub(crate) frame: Affine3A,
    /// The object's orientation (`Object::GetOrientation` 0x0054F720).
    pub(crate) orientation: Quat,
    pub(crate) target: Option<Vec3>,
    /// The owner's emit bit (0x005530EF).
    pub(crate) emit: bool,
    /// Placed by a teleport this frame (`SetPlaceTeleport` 0x00547940).
    pub(crate) teleported: bool,
}

/// `ObjectNodeEmitterSprite<SpriteParticle>::Update` 0x00552CF0 for one emitter's frame: its presimulation (the call with
/// (1, -1) from `PresimulateEmitters`, [`presimulate_emitter`]), then its one step of the frame's delta from its motion
/// frames ([`step_emitter`]).
///
/// An update that does not run (`update_runs`: unseen where it is updated only when seen, or an opacity of 0 or less;
/// 0x00552D40-0x00552D57) does nothing of it, the presimulation's call included, which is the only one the exe makes: an
/// emitter gated then is not presimulated when its opacity rises. `UpdateMotionFrames(0)` (0x00552D7F) comes after the
/// gate, so the emitter's previous place stays what its last update left, and its next update is born along the whole move
/// since; a teleport's reset (`UpdateMotionFrames(1)` from `SetPlaceTeleport` 0x00547940, outside the update) is taken
/// gated or not. A mesh emitter's update has no gate (0x00583F80). What follows the gate in the exe, the draw preparation
/// (slot 0xAC, 0x005534B2), is the caller's, gated or not.
///
/// Left out: the float at +0x398 written 0 where the update is gated or the emit bit clear (0x0055349C, 0x0055348D), which
/// Paragon does not keep; the one-time reset while +0x4DC is set (slot 0xA4, 0x00552D72), the state an `EmitterSim` is made
/// in; `SetCapacity(0x100)` (0x00553142), storage only; and the camera vectors gathered for `BuildUpdateContext`
/// (0x00552E41-0x00552F84), which the fill reads as its `Eye`.
pub(crate) fn update(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    input: UpdateInput,
    ground: Option<&crate::movement::ground::Ground>,
    scale: f32,
    random: &mut Lcg,
    eye: &Eye,
) {
    let UpdateInput {
        presimulate,
        chunky,
        seen,
        opacity,
        step,
        now,
        frame,
        orientation,
        target,
        emit,
        teleported,
    } = input;
    if !chunky && !paragon_core::emitter_update::update_runs(emitter.update_only_when_visible, seen, opacity) {
        if teleported || sim.previous.is_none() {
            sim.previous = Some((now, frame));
        }
        return;
    }
    presimulate_emitter(
        sim,
        emitter,
        presimulate,
        chunky,
        now,
        frame,
        orientation,
        target,
        ground,
        scale,
        random,
        eye,
    );
    let (previous, previous_frame) = motion_frames(sim.previous, now, frame, teleported);
    step_emitter(
        sim,
        emitter,
        step,
        previous,
        now,
        previous_frame,
        frame,
        orientation,
        target,
        emit,
        ground,
        scale,
        random,
        eye,
    );
    sim.previous = Some((now, frame));
}

/// The shapes an emitter with an attachment and no spawn volume is born on this frame, None where its binding stays as it
/// was (see `simulate_emitters`): any type but 4 the owner's own; type 4 a crust effect's bone's (`crust_bone`, 0x0054B760),
/// else the shapes of the actor the owner follows (`followed`, `BindEmittersToFollowedActorShapes` 0x00548A70, every type-4
/// emitter of the effect, 0x00548BD6), none of those leaving it as it was.
pub(crate) fn attachment_shapes(
    emitter: &Emitter,
    owner: &[WorldShape],
    crust_bone: impl FnOnce() -> Option<Vec<WorldShape>>,
    followed: &[WorldShape],
) -> Option<Vec<WorldShape>> {
    let a = emitter.attachment.filter(|_| emitter.spawn_volume.is_none())?;
    if a.kind != crate::render::vfx::start::FOLLOWED_ACTOR_ATTACHMENT {
        return Some(owner.to_vec());
    }
    crust_bone().or_else(|| (!followed.is_empty()).then(|| followed.to_vec()))
}

/// Each emitter's step and its quads, after the frame's transforms are propagated: particles in
/// the level's space, the emitter's place read from its node.
#[allow(clippy::too_many_arguments)]
pub(crate) fn simulate_emitters(
    mut commands: Commands,
    mut effects: Query<(Entity, &mut VisualEffect)>,
    globals: Query<&GlobalTransform>,
    parents: Query<&ChildOf>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut draw: EmitterDraw,
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    frusta: Query<&Frustum, With<PathCamera>>,
    mut visibility: Query<&mut Visibility>,
    mut random: ResMut<Lcg>,
    real: Res<Time<Real>>,
    cutoff: Res<crate::camera::cutoff::RoofFade>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    world: Res<ScriptWorld>,
    objects: Query<&ScriptObject>,
) {
    let (Ok((root_entity, root)), Ok(camera)) = (roots.single(), cameras.single()) else {
        return;
    };
    let EmitterDraw {
        budget,
        mesh_materials,
        meshes,
        bounds,
        teleports,
        quality,
    } = &mut draw;
    let lod_distances = paragon_core::shadow_maps::emitter_lod_distances(
        quality
            .as_ref()
            .map_or(paragon_core::shadow_maps::DETAIL_MOST, |q| q.0.detail()),
    );
    let teleported: Vec<Entity> = teleports.read().map(|t| t.0).collect();
    budget.next_frame();
    let ground = ground.as_deref();
    // The party's effects stop their births in a cut, but for the cut's own actors (SuspendForCutscene 0x0067C980: slot
    // 0x134 with 0 and +0x23D = 0 for party members, 1 for the rest; then 1 for each of the cut's bound objects,
    // 0x007E3FD9-0x007E4037), and go on when it is let go (ResumeAfterCutscene 0x0067CAD0): the emit bit, tested before
    // the spawn count (0x005530DC; DAOLib EFFECTS.md, "The emit bit"). What is alive goes on ageing.
    let silent = cutscenes
        .playing
        .as_ref()
        .map(|p| silenced_in_cut(paragon_core::party_members(&world.0), &p.bound_objects()))
        .unwrap_or_default();
    let real_step = real.delta_secs();
    let to_level = root.affine().inverse();
    let eye_affine = to_level * camera.affine();
    let eye = Eye {
        at: Vec3::from(eye_affine.translation).to_array(),
        forward: eye_affine.transform_vector3(Vec3::NEG_Z).normalize_or_zero().to_array(),
        up: eye_affine.transform_vector3(Vec3::Y).normalize_or_zero().to_array(),
        right: eye_affine.transform_vector3(Vec3::X).normalize_or_zero().to_array(),
    };
    for (effect_entity, mut effect) in &mut effects {
        let effect = &mut *effect;
        let step = effect.step;
        let teleported = teleported.contains(&effect.owner);
        let asset = effect.asset.clone();
        let holder = effect
            .key
            .map(|(holder, _)| holder)
            .or_else(|| objects.get(effect.owner).ok().map(|o| o.0));
        let emit = !holder.is_some_and(|h| silent.contains(&h));
        // The bound shapes where the owner's nodes are now (the sampler reads PhysX's world getters).
        let world_shape = |b: &BoundShape| -> Option<WorldShape> {
            let at = to_level * globals.get(b.node).ok()?.affine() * b.local;
            let s = &b.shape;
            Some(match s.kind {
                daolib_sys::ShapeKind::Capsule => WorldShape {
                    kind: s.kind,
                    a: at.transform_point3(Vec3::new(0.0, -s.height * 0.5, 0.0)),
                    b: at.transform_point3(Vec3::new(0.0, s.height * 0.5, 0.0)),
                    radius: s.radius * at.matrix3.y_axis.length(),
                    half: Vec3::ZERO,
                    axes: Mat3::from(at.matrix3),
                    volume: s.volume,
                },
                _ => WorldShape {
                    kind: s.kind,
                    a: Vec3::from(at.translation),
                    b: Vec3::from(at.translation),
                    radius: s.radius * at.matrix3.y_axis.length(),
                    half: Vec3::from_array(s.dimensions),
                    axes: Mat3::from(at.matrix3),
                    volume: s.volume,
                },
            })
        };
        let world_shapes: Vec<WorldShape> = effect.shapes.iter().filter_map(world_shape).collect();
        let followed_shapes: Vec<WorldShape> = effect.followed.iter().filter_map(world_shape).collect();
        let seen = effect_seen(effect, frusta.single().ok(), &globals);
        for sim in &mut effect.emitters {
            let item = &asset.effect.items[sim.item];
            let Some(emitter) = item.emitter.as_ref() else { continue };
            // Type 1 is the owner's own shapes. Type 4 binds by two routes: a non-crust effect's takes the shapes of the
            // skeleton parent of the node its owner is attached to (0x00548A70: the first ObjectAttachDependency's node's
            // parent's physics actor; lib-agent-2's emat4 note), so an item in hand's are born over its hand's bone
            // (`followed`, start.rs); a crust effect's takes those of the parent bone of its owner's
            // hook node (0x0054B760, called from BindEmittersToPhysics 0x0054DD80 before its emitter loop; render-39), so the
            // fire, ice and stealth crusts are born over the body part's shapes. That the owner's bones carry live actors is
            // inferred (`bones`, start.rs); a bone with no spawn shape binds nothing and the emitter emits at its node (hooks
            // 2, 3, 4 and 9's parents; 5, 19, 20, 22 and 23's are unread).
            let crust_bone = || {
                let bone = effect.bones.get(sim.item)?.get(sim.copy)?.as_ref()?;
                Some(
                    effect
                        .shapes
                        .iter()
                        .filter(|b| b.shape.node.eq_ignore_ascii_case(bone))
                        .filter_map(world_shape)
                        .collect(),
                )
            };
            if let Some(shapes) = attachment_shapes(emitter, &world_shapes, crust_bone, &followed_shapes) {
                sim.shapes = shapes;
                sim.shares.resize(sim.shapes.len(), 0.0);
            }
            let Some(node) = node_of(&effect.nodes, &effect.extra_nodes, sim.item, sim.copy) else {
                continue;
            };
            // A node that is gone (a hook on a part taken off) leaves nothing to draw from: its last quads are hidden.
            let Ok(global) = globals.get(node) else {
                if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                    v.set_if_neq(Visibility::Hidden);
                }
                continue;
            };
            let chunky = matches!(asset.materials.get(sim.item), Some(Some(VfxMaterial::Mesh(..))));
            // The cutoff's walk (0x004670C0) sets the emitter nodes' opacity (+0x4E0) to the scene's cutoff for an owner with
            // Object flag bit 8; at 0 they are drawn at 0 (DAOLib dev/CAMERA.md, "The cutoff").
            let cut = emitter_cutoff_opacity(effect.cut_away, cutoff.shown);
            let now = to_level * global.affine();
            // The inheritance frame: 1 the emitter, 2 its parent, 3 the model's root.
            let frame_entity = match emitter.particle_inheritance {
                2 => parents.get(node).map_or(node, ChildOf::parent),
                3 => effect.root,
                _ => node,
            };
            let frame = globals.get(frame_entity).map_or(now, |g| to_level * g.affine());
            // The emitter's target (`resolve_target_node` 0x00560370; written each update, 0x00542440): the world place of
            // the node of its own effect it resolves to, else the world's origin; none without a name.
            let target = (!emitter.target_name.is_empty()).then(|| {
                let items = &asset.effect.items;
                let names: Vec<&str> = items.iter().map(|i| i.name.as_str()).collect();
                let parents: Vec<Option<usize>> = items.iter().map(|i| i.parent).collect();
                paragon_core::emitter_update::resolve_target_node(
                    &names,
                    &parents,
                    |i| items[i].kind == "emtg",
                    &emitter.target_name,
                )
                .and_then(|i| node_of(&effect.nodes, &effect.extra_nodes, i, sim.copy))
                .and_then(|n| globals.get(n).ok())
                .map_or(Vec3::ZERO, |g| Vec3::from((to_level * g.affine()).translation))
            });
            let material = asset.materials.get(sim.item).and_then(Option::as_ref);
            // A material whose vertices take tangents (a vertex stream of kind 6, D3DDECLUSAGE_TANGENT: 0x00553D4D): the
            // distortion's, DistortionVFX.vsh, the only such family of the emitters drawn. The physics emitters' two fills
            // (FillQuadsStandardVertex 0x00551450, FillQuadsTangentVertex 0x00551990) are the sprite emitters' (0x00550860,
            // 0x00550D80) over a bigger particle: the one `fill` below.
            let tangents = matches!(material, Some(VfxMaterial::Distortion(_)));
            // The physics sphere's radius is the fill's (SetActorRadius 0x00553FB0), by the fill the material takes.
            let radius_scale = step::actor_radius_scale(tangents, effect.scale);
            // The object's orientation (`Object::GetOrientation` 0x0054F720, read at 0x0055309A): its model's root's turn in
            // the level.
            let orientation = globals.get(effect.root).map_or(Quat::IDENTITY, |g| {
                (to_level * g.affine()).to_scale_rotation_translation().1
            });
            // Update 0x00552CF0: gated whole while its object is unseen (one updated only when seen) or its opacity (+0x4E0)
            // is 0 or less (0x00552D00-0x00552D57; `effect_seen`, `update_runs`).
            update(
                sim,
                emitter,
                UpdateInput {
                    presimulate: effect.presimulate,
                    chunky,
                    seen,
                    opacity: effect.opacity * cut,
                    step,
                    now,
                    frame,
                    orientation,
                    target,
                    emit: emit || chunky,
                    teleported,
                },
                ground,
                radius_scale,
                &mut random,
                &eye,
            );
            // An emitter updated only when seen (all but the mesh emitters', 0x00583F80) does not draw either while its
            // object was not seen.
            if emitter.update_only_when_visible && !seen && !chunky {
                if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                    v.set_if_neq(Visibility::Hidden);
                }
                continue;
            }
            let at = Vec3::from(now.translation);
            // The distance fade (UpdateEmitters 0x00467380): the fade first moves by the frame's seconds, at most 0.1, the
            // way the frame before turned it (UpdateDistanceFade 0x0053F070, called at 0x00467420); then it is turned toward
            // 1 within its LOD's distance of the eye (FadeIn 0x0053DCD0, 0x0046748E) and toward 0 past it (FadeOut
            // 0x0053DCB0, 0x00467576).
            // The level's distances are set by SetGraphicsDetailLevel, which the start-up and a changed option both call.
            let reach = lod_distances
                .get(emitter.lod as usize)
                .or(lod_distances.last())
                .copied()
                .unwrap_or_default();
            sim.fade.update_distance_fade(real_step.min(MOST_STEP));
            if at.distance_squared(Vec3::from_array(eye.at)) < reach * reach {
                sim.fade.fade_in();
            } else {
                sim.fade.fade_out();
            }
            let opacity = effect.opacity * sim.fade.amount * cut;
            draw_splats(sim, emitter, &mut *meshes, &mut visibility);
            if let Some(VfxMaterial::Mesh(chunks, base)) = material {
                draw_mesh_particles(
                    &mut commands,
                    sim,
                    emitter,
                    chunks,
                    base,
                    // The emitter's opacity alone (+0x4E0; no LOD fade, 0x00583807).
                    effect.opacity * cut,
                    asset.tint.filter(|_| emitter.use_variation_tint),
                    root_entity,
                    effect_entity,
                    mesh_materials,
                );
                continue;
            }
            // A cleared emit bit skips the fill, so nothing of the emitter draws (0x00553C69, render's filled byte 0x0055012A).
            // An emitter faded out is hidden until it is turned back in (node flag 0x400, UpdateDistanceFade 0x0053F070).
            let filled = if emit && !sim.fade.hidden && cut > 0.0 {
                fill(sim, emitter, at, effect.scale, opacity, tangents, budget, meshes)
            } else {
                None
            };
            let shown = filled.is_some();
            // The emitter sorts as one, by the centre of its quads (#380); an Aabb set only when it moves, or Bevy extracts
            // the mesh anew each frame.
            if let Some(aabb) = filled
                && let Ok(mut current) = bounds.get_mut(sim.mesh_entity)
            {
                current.set_if_neq(aabb);
            }
            if let Ok(mut v) = visibility.get_mut(sim.mesh_entity) {
                let want = if shown {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *v != want {
                    *v = want;
                }
            }
        }
    }
}

/// The cutoff opacity (+0x4E0) of an effect's emitters, the emitters of its emitter groups among them
/// (`ObjectNodeEmitterGroup::SetEmitterCutoffOpacity` 0x0053D790 writes the opacity it is given into each emitter of
/// the group's list, +0x240, as the visitor 0x00466F40 writes it into a lone emitter's): for an effect whose owner has
/// Object flag bit 8 (`cut_away`) the scene's cutoff (`scene`, EclipseUmbraScene +0x48, which 0x004670C0 holds at 1
/// while the level's cutoff system is off), whatever it is; for any other the opacity is never written, 1. An effect's
/// emitters are one list here, a group's with the rest, so every emitter of the effect takes the one value.
pub(crate) fn emitter_cutoff_opacity(cut_away: bool, scene: f32) -> f32 {
    if cut_away { scene } else { 1.0 }
}

/// Whether an effect's object was seen this frame: the flag 0x20 of the owner's flags (+0x260) that the emitters' update tests.
/// Each frame the scene clears it on every object (`ClearObjectsVisibleFlag` 0x00467000, in `ResolveVisibilityAndDraw` 0x00467050)
/// and Umbra's visibility query, through the commander (`EclipseUmbraCommander::command` 0x0045C8E0, command 0x30), sets it on the
/// owner of each node it reports visible (one without the flag already and whose kind, slot 0x1C, is not 0x15; an emitter
/// node's is 6, `GetKind` 0x00550030). The query is the camera's frustum and Umbra's occlusion; Paragon has the frustum
/// alone (inferred, #169), over a sphere about each emitter's node reaching its particles and a metre more (the node's bounds,
/// set from the record at the object's setup, are not read). Without a camera it is seen.
fn effect_seen(effect: &VisualEffect, frustum: Option<&Frustum>, globals: &Query<&GlobalTransform>) -> bool {
    let Some(frustum) = frustum else { return true };
    effect.emitters.iter().any(|sim| {
        let Some(node) =
            node_of(&effect.nodes, &effect.extra_nodes, sim.item, sim.copy).and_then(|n| globals.get(n).ok())
        else {
            return false;
        };
        let reach = sim.reach();
        let sphere = Sphere {
            center: node.translation_vec3a(),
            radius: reach + 1.0,
        };
        frustum.intersects_sphere(&sphere, false)
    })
}

/// The party members whose effects a cut stops: those it has not bound.
fn silenced_in_cut(party: impl IntoIterator<Item = u32>, bound: &[u32]) -> Vec<u32> {
    party.into_iter().filter(|m| !bound.contains(m)).collect()
}

/// A ribbon's own state (`ObjectNodeEmitterSpriteLinked`, 0x00586090): its frame, one for the
/// whole ribbon (+0x52C), and its UV counter (+0x528, -1 at first).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Ribbon {
    frame: f32,
    uv_count: i64,
}

/// Whether an emitter is a ribbon: linked, and not a mesh emitter ([`is_mesh_emitter`]: the instance maker 0x005609E0
/// takes a mesh emitter over the link).
pub(crate) fn is_ribbon(emitter: &Emitter) -> bool {
    emitter.link_particles_together && !is_mesh_emitter(emitter)
}

/// Whether an emitter's particles are meshes: a mesh particle model, built by the standard maker
/// (`CreateStandardEmitter` 0x005609E0, `CMP dword ptr [ESI + 0x2c0], 0x0` at 0x00560A0E). The physics maker
/// (`ObjectNodeEmitterBlueprint::CreatePhysicsEmitter` 0x00560E10) never looks at the model: it builds a physics sprite
/// node, linked where +0x130 has bit 0x20 (`TEST byte ptr [ESI + 0x130], 0x20` at 0x00560E3E, 0x005601A0) and plain
/// otherwise (0x00560200), and copies no mesh axes.
pub(crate) fn is_mesh_emitter(emitter: &Emitter) -> bool {
    !emitter.is_physics_emitter && !emitter.mesh_particle_model.is_empty()
}

/// A particle's place in its life, for its age map.
pub(crate) fn life_share(p: &Particle) -> f32 {
    // `GetPercentLifeElapsed` (0x0053F380): 0 for an inverse life of exactly -1 (never ages out, tested first, 0x0053F391), then
    // 1 for an age below 0; else the age's share, whatever the inverse life's sign.
    if p.inv_life == -1.0 {
        0.0
    } else if p.age < 0.0 {
        1.0
    } else {
        (p.age * p.inv_life).min(1.0)
    }
}

/// The fade's direction while it fades in (the `FLD1` FadeIn stores, 0x0053DCD0).
const FADING_IN: f32 = 1.0;

/// The fade's direction while it fades out (the float at 0x00AE2E00, stored by FadeOut at 0x0053DCC5).
const FADING_OUT: f32 = -1.0;

/// The fade at its full (the `FLD1` at 0x0053F0A6), which is also its start (0x00542010).
const FULL_FADE: f32 = 1.0;

/// An emitter's distance fade: its amount (+0x4F4), its direction (+0x4F8) and whether the emitter is hidden for it (the
/// node's flag 0x400). The constructor (0x00541E00) starts it full and still (0x00542024, 0x00542037), and shown
/// (0x00541E77).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct DistanceFade {
    pub(crate) amount: f32,
    direction: f32,
    pub(crate) hidden: bool,
}

impl Default for DistanceFade {
    fn default() -> Self {
        Self {
            amount: FULL_FADE,
            direction: 0.0,
            hidden: false,
        }
    }
}

impl DistanceFade {
    /// `GraphicsStructures::ObjectNodeEmitter::FadeIn` (0x0053DCD0): turned toward full while below it.
    pub(crate) fn fade_in(&mut self) {
        if self.amount < FULL_FADE {
            self.direction = FADING_IN;
        }
    }

    /// `GraphicsStructures::ObjectNodeEmitter::FadeOut` (0x0053DCB0): turned toward 0 while above it.
    pub(crate) fn fade_out(&mut self) {
        if self.amount > 0.0 {
            self.direction = FADING_OUT;
        }
    }

    /// `GraphicsStructures::ObjectNodeEmitter::UpdateDistanceFade` (0x0053F070): `dt` seconds of the fade the way it is
    /// turned. Fading in, the emitter is shown, the fade gains `dt` while below full, and at full or past it it is set to
    /// full and is still. Fading out, it loses `dt` while above 0, and at 0 or below it is set to 0, is still and the
    /// emitter is hidden. Still, nothing changes.
    ///
    /// Left: the exe passes a changed flag word on to Umbra's culler (SyncUmbraProperties 0x0053AD40, at 0x0053F09F and
    /// 0x0053F143). Paragon has no Umbra: `simulate_emitters` reads `hidden` each frame to fill and show the mesh.
    pub(crate) fn update_distance_fade(&mut self, dt: f32) {
        if self.direction > 0.0 {
            self.hidden = false;
            if self.amount < FULL_FADE {
                self.amount += dt;
            }
            if self.amount >= FULL_FADE {
                self.direction = 0.0;
                self.amount = FULL_FADE;
            }
        } else if self.direction < 0.0 {
            if self.amount > 0.0 {
                self.amount -= dt;
            }
            if self.amount <= 0.0 {
                self.direction = 0.0;
                self.amount = 0.0;
                self.hidden = true;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `SetEmitterCutoffOpacity` (0x0053D790) stores the opacity it is given into each emitter's +0x4E0 as it is
    /// (0x0053D7DC): no clamp and no scale, at 0, between, at 1 and past either end.
    #[test]
    fn a_cut_away_effects_emitters_take_the_scenes_cutoff_as_given() {
        for scene in [0.0, 0.12, 0.5, 1.0, 1.5, -0.25] {
            assert_eq!(emitter_cutoff_opacity(true, scene), scene);
        }
    }

    /// The loop (0x0053D7D7-0x0053D7E4) stores the one float loaded at 0x0053D7D3 into every emitter of the group's
    /// list: each emitter of the effect, however many, has the same value.
    #[test]
    fn every_emitter_of_a_cut_away_effect_takes_the_same_cutoff() {
        let scene = 0.3;
        let emitters: Vec<f32> = (0..5).map(|_| emitter_cutoff_opacity(true, scene)).collect();
        assert_eq!(emitters, vec![scene; 5]);
    }

    /// The visitor calls it only for an owner whose flags have bit 8 (TEST AL, 0x8 at 0x00466FBD): any other
    /// effect's emitters are never written and stay at 1 whatever the scene's cutoff.
    #[test]
    fn an_effect_not_cut_away_keeps_its_emitters_at_one() {
        for scene in [0.0, 0.5, 1.0] {
            assert_eq!(emitter_cutoff_opacity(false, scene), 1.0);
        }
    }

    /// The opacity the visitor hands on is the scene's own (+0x48, FLD at 0x00466FC1), which `SetCutoff` (0x004670C0)
    /// holds at 1 while the cutoff system is off: the value the roof fade keeps as `shown`, 1 until it is given another.
    #[test]
    fn the_scenes_cutoff_starts_at_one_so_cut_away_emitters_start_whole() {
        let fade = crate::camera::cutoff::RoofFade::default();
        assert_eq!(emitter_cutoff_opacity(true, fade.shown), 1.0);
    }

    /// A fade of `amount`, turned `direction`, shown.
    fn fade_at(amount: f32, direction: f32) -> DistanceFade {
        DistanceFade {
            amount,
            direction,
            hidden: false,
        }
    }

    /// A sphere at `x` of volume 1.
    fn world_sphere(x: f32) -> WorldShape {
        WorldShape {
            kind: daolib_sys::ShapeKind::Sphere,
            a: Vec3::new(x, 0.0, 0.0),
            b: Vec3::new(x, 0.0, 0.0),
            radius: 1.0,
            half: Vec3::ZERO,
            axes: Mat3::IDENTITY,
            volume: 1.0,
        }
    }

    fn attached(kind: u32) -> Emitter {
        Emitter {
            attachment: Some(daolib_sys::Attachment {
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
        assert_ne!(live.movement_spread, Vec2::ZERO);
        assert_eq!(live.gravity, 2.0);
    }

    /// 0x00548B66-0x00548C0E: every type-4 emitter of a non-crust effect is born on the followed actor's shapes.
    #[test]
    fn bind_emitters_to_followed_actor_shapes_binds_every_type_4_emitter() {
        let owner = [world_sphere(1.0)];
        let followed = [world_sphere(2.0), world_sphere(3.0)];
        let emitter = attached(crate::render::vfx::start::FOLLOWED_ACTOR_ATTACHMENT);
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
        let emitter = attached(crate::render::vfx::start::FOLLOWED_ACTOR_ATTACHMENT);
        assert_eq!(
            places(attachment_shapes(&emitter, &[], || Some(vec![world_sphere(5.0)]), &[])),
            Some(vec![5.0])
        );
        assert_eq!(
            places(attachment_shapes(&emitter, &[world_sphere(1.0)], || None, &[])),
            None
        );
    }

    #[test]
    fn an_emitter_past_its_reach_fades_out_by_the_frame_step() {
        let mut fade = fade_at(1.0, 0.0);
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.9375, FADING_OUT));
        fade.update_distance_fade(0.03125);
        assert_eq!(fade, fade_at(0.90625, FADING_OUT));
    }

    #[test]
    fn an_emitter_past_its_reach_already_faded_out_stays_at_0() {
        let mut fade = fade_at(0.0, 0.0);
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.0, 0.0));
    }

    /// The effect of the object `object` with two sprite emitters, items 0 and 1, on the nodes `nodes`.
    fn two_sprites(object: Entity, nodes: Vec<Entity>) -> VisualEffect {
        let emitter = Emitter::default();
        let asset = crate::render::vfx::asset::EffectAsset {
            row: daolib_sys::EffectRow::default(),
            priority: 0,
            tint: None,
            effect: daolib_sys::Effect {
                items: vec![
                    daolib_sys::EffectItem {
                        emitter: Some(emitter.clone()),
                        ..Default::default()
                    },
                    daolib_sys::EffectItem {
                        emitter: Some(emitter.clone()),
                        ..Default::default()
                    },
                ],
                ..Default::default()
            },
            phases: [None, None, None, None],
            materials: Vec::new(),
            splat_materials: Vec::new(),
            meshes: Vec::new(),
        };
        let mut first = EmitterSim::bare(&emitter);
        first.item = 0;
        let mut second = EmitterSim::bare(&emitter);
        second.item = 1;
        VisualEffect {
            asset: std::sync::Arc::new(asset),
            phase: 0,
            presimulate: 0.0,
            time: 0.0,
            weight: 0.0,
            leaving: None,
            bound: Vec::new(),
            stop_after: None,
            removed: false,
            remote_attached: false,
            remote_removed: false,
            key: None,
            held: false,
            hold: false,
            stopping: false,
            nodes,
            extra_nodes: Vec::new(),
            rest: Vec::new(),
            root: object,
            emitters: vec![first, second],
            step: 0.0,
            owner: object,
            scale: 1.0,
            opacity: 1.0,
            cut_away: false,
            lights: Vec::new(),
            shapes: Vec::new(),
            bones: Vec::new(),
            followed: Vec::new(),
            anchor: None,
            remote: None,
        }
    }

    /// A sprite emitter's node is of kind 6 (`GetKind` 0x00550030), not the 0x15 Umbra's visibility pass skips
    /// (0x0045C8E0, command 0x30), so any one of the effect's emitter nodes in view marks its object seen; with none in
    /// view it is not, and without a camera it is.
    #[test]
    fn get_kind_0x00550030_a_sprite_emitter_in_view_marks_its_object_seen() {
        let mut world = World::new();
        let near = world
            .spawn(GlobalTransform::from_translation(Vec3::new(0.0, 0.0, 0.5)))
            .id();
        let far = world
            .spawn(GlobalTransform::from_translation(Vec3::new(100.0, 0.0, 0.5)))
            .id();
        let away = world
            .spawn(GlobalTransform::from_translation(Vec3::new(-100.0, 0.0, 0.5)))
            .id();
        let object = world.spawn(GlobalTransform::IDENTITY).id();
        // The view whose clip space is the world's: x and y within 1 of the origin.
        let frustum = Frustum(bevy::shape::ViewFrustum::from_clip_from_world(&Mat4::IDENTITY));
        let mut state: bevy::ecs::system::SystemState<Query<&GlobalTransform>> =
            bevy::ecs::system::SystemState::new(&mut world);
        let globals = state.get(&world).expect("the query reads the world");
        assert!(effect_seen(
            &two_sprites(object, vec![far, near]),
            Some(&frustum),
            &globals
        ));
        assert!(effect_seen(
            &two_sprites(object, vec![near, far]),
            Some(&frustum),
            &globals
        ));
        assert!(!effect_seen(
            &two_sprites(object, vec![far, away]),
            Some(&frustum),
            &globals
        ));
        assert!(effect_seen(&two_sprites(object, vec![far, away]), None, &globals));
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
        random.signed();
        assert_eq!(random.0, 0x269EC3);
        random.signed();
        assert_eq!(random.0, 0x269EC3_u32.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
        // The state wraps.
        let mut random = Lcg(u32::MAX);
        random.signed();
        assert_eq!(random.0, u32::MAX.wrapping_mul(0x343FD).wrapping_add(0x269EC3));
    }

    #[test]
    fn a_signed_draw_scales_bits_16_to_30_in_doubles_and_rounds_once() {
        // From 0 the state is 0x269EC3: its draw is 0x26.
        assert_eq!(Lcg(0).signed(), (38.0 * SIGNED_SCALE - 1.0) as f32);
        // Bit 31 is not drawn: 0x8123_0000 draws 0x0123.
        assert_eq!(state_before(0x8123_0000).signed(), (291.0 * SIGNED_SCALE - 1.0) as f32);
        // The low 16 bits are not drawn.
        assert_eq!(
            state_before(0x4000_FFFF).signed(),
            (16384.0 * SIGNED_SCALE - 1.0) as f32
        );
        for r in [1_u32, 7, 12345, 16383, 32766] {
            assert_eq!(
                state_before(r << 16).signed(),
                (f64::from(r) * SIGNED_SCALE - 1.0) as f32
            );
        }
    }

    #[test]
    fn a_signed_draw_spans_minus_1_to_1() {
        assert_eq!(state_before(0).signed(), -1.0);
        assert_eq!(state_before(0x8000_0000).signed(), -1.0);
        assert_eq!(state_before(0x7FFF_0000).signed(), 1.0);
        assert_eq!(state_before(u32::MAX).signed(), 1.0);
    }

    #[test]
    fn an_emitter_within_its_reach_fades_in_by_the_frame_step() {
        let mut fade = fade_at(0.0, 0.0);
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(0.0625, FADING_IN));
        fade.update_distance_fade(0.03125);
        assert_eq!(fade, fade_at(0.09375, FADING_IN));
    }

    #[test]
    fn an_emitter_within_its_reach_already_faded_in_stays_at_1() {
        let mut fade = fade_at(1.0, 0.0);
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(1.0, 0.0));
    }

    #[test]
    fn a_fade_in_past_1_ends_at_exactly_1() {
        let mut fade = fade_at(0.984375, FADING_IN);
        fade.update_distance_fade(0.0625);
        assert_eq!(fade, fade_at(1.0, 0.0));
        // Then it is let back out from 1, not from above it.
        fade.fade_out();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade.amount, 0.9375);
    }

    #[test]
    fn a_fade_out_past_0_ends_at_exactly_0() {
        let mut fade = fade_at(0.015625, FADING_OUT);
        fade.update_distance_fade(0.0625);
        assert_eq!((fade.amount, fade.direction), (0.0, 0.0));
        // Then it is let back in from 0, not from below it.
        fade.fade_in();
        fade.update_distance_fade(0.0625);
        assert_eq!(fade.amount, 0.0625);
    }

    /// A fade of `amount`, turned `direction`, hidden.
    fn hidden_at(amount: f32, direction: f32) -> DistanceFade {
        DistanceFade {
            hidden: true,
            ..fade_at(amount, direction)
        }
    }

    #[test]
    fn a_fade_turned_in_gains_the_step_below_full() {
        let mut fade = fade_at(0.25, FADING_IN);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(0.75, FADING_IN));
    }

    #[test]
    fn a_fade_turned_in_stops_at_full_and_is_still() {
        let mut fade = fade_at(0.75, FADING_IN);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "past full it is full");
        let mut fade = fade_at(0.5, FADING_IN);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "at full exactly");
        let mut fade = fade_at(FULL_FADE, FADING_IN);
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "already full, it gains nothing");
    }

    #[test]
    fn a_fade_turned_in_shows_the_emitter_on_every_step() {
        let mut fade = hidden_at(0.0, FADING_IN);
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(0.25, FADING_IN));
        let mut fade = hidden_at(FULL_FADE, FADING_IN);
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "shown even when already full");
        let mut fade = hidden_at(0.0, FADING_IN);
        fade.update_distance_fade(0.0);
        assert_eq!(fade, fade_at(0.0, FADING_IN), "shown with no time gone");
    }

    #[test]
    fn a_fade_turned_out_loses_the_step_above_zero() {
        let mut fade = fade_at(0.75, FADING_OUT);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, fade_at(0.25, FADING_OUT), "still shown and still turned out");
    }

    #[test]
    fn a_fade_turned_out_stops_at_zero_still_and_hidden() {
        let mut fade = fade_at(0.25, FADING_OUT);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, hidden_at(0.0, 0.0), "past 0 it is 0");
        let mut fade = fade_at(0.5, FADING_OUT);
        fade.update_distance_fade(0.5);
        assert_eq!(fade, hidden_at(0.0, 0.0), "at 0 exactly");
        let mut fade = fade_at(0.0, FADING_OUT);
        fade.update_distance_fade(0.25);
        assert_eq!(
            fade,
            hidden_at(0.0, 0.0),
            "already at 0, it loses nothing and is hidden"
        );
    }

    #[test]
    fn a_still_fade_changes_nothing() {
        for fade in [
            fade_at(0.5, 0.0),
            fade_at(0.0, 0.0),
            fade_at(FULL_FADE, 0.0),
            hidden_at(0.0, 0.0),
            hidden_at(0.5, 0.0),
        ] {
            let mut stepped = fade;
            stepped.update_distance_fade(0.25);
            assert_eq!(stepped, fade);
        }
    }

    #[test]
    fn each_frame_steps_the_way_the_frame_before_turned_the_fade() {
        // UpdateEmitters steps, then turns (0x00467420 before 0x0046748E or 0x00467576).
        let mut fade = DistanceFade::default();
        assert_eq!(fade, fade_at(FULL_FADE, 0.0), "a new emitter is full, still and shown");
        // Frame 1, far: the step finds it still, then it is turned out.
        fade.update_distance_fade(0.25);
        fade.fade_out();
        assert_eq!(
            fade,
            fade_at(FULL_FADE, FADING_OUT),
            "not moved on the frame it is turned"
        );
        // Frame 2, near: the step follows frame 1's turn, then it is turned in.
        fade.update_distance_fade(0.25);
        fade.fade_in();
        assert_eq!(fade, fade_at(0.75, FADING_IN));
        // Frame 3, near: it gains, stops at full, and a fade in leaves it still.
        fade.update_distance_fade(0.25);
        fade.fade_in();
        assert_eq!(fade, fade_at(FULL_FADE, 0.0));
    }

    #[test]
    fn a_hidden_emitter_stays_hidden_until_the_step_after_it_is_turned_in() {
        // Faded out: hidden and still, so a fade out no longer turns it (FadeOut 0x0053DCB0 needs a fade above 0).
        let mut fade = fade_at(0.25, FADING_OUT);
        fade.update_distance_fade(0.25);
        fade.fade_out();
        assert_eq!(fade, hidden_at(0.0, 0.0));
        // The frame it comes near: the step finds it still, so it is hidden yet; then it is turned in.
        fade.update_distance_fade(0.25);
        fade.fade_in();
        assert_eq!(fade, hidden_at(0.0, FADING_IN));
        // The next frame's step shows it.
        fade.update_distance_fade(0.25);
        assert_eq!(fade, fade_at(0.25, FADING_IN));
    }

    #[test]
    fn a_teleport_gives_the_emitter_its_new_place_as_the_one_before() {
        let (old, new) = (
            Affine3A::from_translation(Vec3::X),
            Affine3A::from_translation(Vec3::Y * 9.0),
        );
        let was = Some((old, old));
        assert_eq!(
            motion_frames(was, new, new, false),
            (old, old),
            "a plain place leaves the frames"
        );
        assert_eq!(motion_frames(was, new, new, true), (new, new));
        assert_eq!(motion_frames(None, new, new, false), (new, new));
    }

    #[test]
    fn a_cut_silences_the_party_but_its_own_actors_and_a_silent_emitter_keeps_its_burst() {
        assert_eq!(silenced_in_cut([1, 2, 3], &[2, 9]), vec![1, 3]);
        let emitter = Emitter {
            kind: 1,
            life: 1.0,
            ..Emitter::default()
        };
        let mut sim = EmitterSim::bare(&emitter);
        sim.armed = true;
        let a = Affine3A::IDENTITY;
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a,
            a,
            Quat::IDENTITY,
            None,
            false,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(sim.armed);
        step_emitter(
            &mut sim,
            &emitter,
            0.1,
            a,
            a,
            a,
            a,
            Quat::IDENTITY,
            None,
            true,
            None,
            1.0,
            &mut Lcg::default(),
            &Eye::default(),
        );
        assert!(!sim.armed);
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
        assert_eq!(live.movement_spread, Vec2::ZERO);
        assert_eq!(live.gravity, 2.0);
    }

    fn presimulated(time: f32, emitter: &Emitter) -> EmitterSim {
        let mut sim = EmitterSim::bare(emitter);
        let a = Affine3A::IDENTITY;
        presimulate_emitter(
            &mut sim,
            emitter,
            time,
            false,
            a,
            a,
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
        let a = Affine3A::IDENTITY;
        sim.previous = Some((a, a));
        presimulate_emitter(
            &mut sim,
            &emitter,
            1.0,
            false,
            a,
            a,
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
                age: 0.0,
                inv_life: 0.01,
                size: 1.0,
                spin: 0.0,
                angle: 0.0,
                frame: 0.0,
                axes: paragon_core::particle_orientation::WORLD_AXES,
            });
            let a = Affine3A::IDENTITY;
            presimulate_emitter(
                &mut sim,
                &emitter,
                time,
                false,
                a,
                a,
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
                age: 0.0,
                inv_life: 0.01,
                size: 1.0,
                spin: 0.0,
                angle: 0.0,
                frame: 0.0,
                axes: paragon_core::particle_orientation::WORLD_AXES,
            });
            let a = Affine3A::IDENTITY;
            presimulate_emitter(
                &mut sim,
                &emitter,
                time,
                true,
                a,
                a,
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
        sim.previous = Some((at(0.0), at(0.0)));
        let unseen = UpdateInput {
            chunky: true,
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
            chunky: true,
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
        sim.previous = Some((at(0.0), at(0.0)));
        sim.particles.push(Particle {
            position: Vec3::ZERO,
            velocity: Vec3::ZERO,
            body: Vec3::ZERO,
            age: 0.5,
            inv_life: 0.01,
            size: 1.0,
            spin: 0.0,
            angle: 0.0,
            frame: 0.0,
            axes: paragon_core::particle_orientation::WORLD_AXES,
        });
        let frame = UpdateInput {
            chunky: true,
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
            let a = Affine3A::IDENTITY;
            presimulate_emitter(
                &mut sim,
                &emitter,
                1.0,
                chunky,
                a,
                a,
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

    fn at(x: f32) -> Affine3A {
        Affine3A::from_translation(Vec3::new(x, 0.0, 0.0))
    }

    /// A seen emitter's frame at `now`, nothing to presimulate, emitting.
    fn input(opacity: f32, step: f32, now: Affine3A) -> UpdateInput {
        UpdateInput {
            presimulate: 0.0,
            chunky: false,
            seen: true,
            opacity,
            step,
            now,
            frame: now,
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
        sim.previous = Some((at(0.0), at(0.0)));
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
        assert_eq!(sim.previous.map(|(p, _)| p.translation.x), Some(0.0));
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
        assert_eq!(sim.previous.map(|(p, _)| p.translation.x), Some(10.0));
    }

    /// `SetPlaceTeleport` 0x00547940 resets the motion frames outside the update (`UpdateMotionFrames(1)`, 0x00547A96), so
    /// a teleport while the update is gated still makes the new place the previous one.
    #[test]
    fn a_gated_update_takes_a_teleport() {
        let emitter = emitting();
        let mut sim = EmitterSim::bare(&emitter);
        sim.previous = Some((at(0.0), at(0.0)));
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
        assert_eq!(sim.previous.map(|(p, _)| p.translation.x), Some(5.0));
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
                age: 0.0,
                inv_life: 0.01,
                size: 1.0,
                spin: 0.0,
                angle: 0.0,
                frame: 0.0,
                axes: paragon_core::particle_orientation::WORLD_AXES,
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
}
