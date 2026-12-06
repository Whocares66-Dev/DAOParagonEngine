//! The tests' emitter frames: a node's frame or an inheritance frame from a scale, a turn and a place, whichever the
//! call takes.

use super::blueprint::{Emitter, NodeKind};
use super::orientation::Eye;
use super::sim::{EmitterSim, Frame, Lcg, NodeFrame, ParticleScene, Pose};
use super::spawn_count::SpawnDraws;
use super::step::Step;
use crate::math::{Mat4, Quat, Vec3};

/// A frame the tests can place: [`NodeFrame`] (its matrix by `FromQuaternionTranslationScale` 0x004D3E30) or [`Pose`]
/// (which has no scale).
pub trait Placed {
    fn placed(scale: Vec3, rotation: Quat, translation: Vec3) -> Self;
}

impl Placed for NodeFrame {
    fn placed(scale: Vec3, rotation: Quat, translation: Vec3) -> Self {
        Self {
            matrix: Mat4::from_quaternion_translation_scale(rotation, translation, scale),
            orientation: rotation,
        }
    }
}

impl Placed for Pose {
    fn placed(_scale: Vec3, rotation: Quat, translation: Vec3) -> Self {
        Self {
            position: translation,
            orientation: rotation,
        }
    }
}

const UNSCALED: Vec3 = Vec3::new(1.0, 1.0, 1.0);

pub fn from_translation<T: Placed>(translation: Vec3) -> T {
    T::placed(UNSCALED, Quat::IDENTITY, translation)
}

pub fn from_rotation_z<T: Placed>(angle: f32) -> T {
    T::placed(UNSCALED, Quat::from_rotation_z(angle), Vec3::ZERO)
}

pub fn from_rotation_translation<T: Placed>(rotation: Quat, translation: Vec3) -> T {
    T::placed(UNSCALED, rotation, translation)
}

pub fn from_scale<T: Placed>(scale: Vec3) -> T {
    T::placed(scale, Quat::IDENTITY, Vec3::ZERO)
}

pub fn from_scale_rotation_translation<T: Placed>(scale: Vec3, rotation: Quat, translation: Vec3) -> T {
    T::placed(scale, rotation, translation)
}

/// A vector's components, for a test's tolerance: the tests' own arithmetic, in a trait a test module brings in, so
/// the vector types themselves hold nothing but the exe's operations.
#[allow(clippy::wrong_self_convention)]
pub trait Components {
    fn abs(self) -> Self;
    fn max_element(self) -> f32;
    fn is_nan(self) -> bool;
}

impl Components for Vec3 {
    fn abs(self) -> Self {
        Self::new(self.x.abs(), self.y.abs(), self.z.abs())
    }
    fn max_element(self) -> f32 {
        self.x.max(self.y).max(self.z)
    }
    fn is_nan(self) -> bool {
        self.x.is_nan() || self.y.is_nan() || self.z.is_nan()
    }
}

/// The draws given in order, and how many of each were made.
#[derive(Default)]
pub struct Draws {
    pub signed: Vec<f32>,
    pub unit: Vec<f32>,
    pub signed_made: usize,
    pub unit_made: usize,
}

impl SpawnDraws for Draws {
    fn signed_unit(&mut self) -> f32 {
        self.signed_made += 1;
        self.signed[self.signed_made - 1]
    }

    fn unit(&mut self) -> f32 {
        self.unit_made += 1;
        self.unit[self.unit_made - 1]
    }
}

/// Whether the maker builds a ribbon of this blueprint.
pub fn is_ribbon(emitter: &Emitter) -> bool {
    emitter.node_kind() == NodeKind::Ribbon
}

/// Whether the maker builds a mesh emitter of this blueprint.
pub fn is_mesh_emitter(emitter: &Emitter) -> bool {
    emitter.node_kind() == NodeKind::Mesh
}

/// The frame of a seen, opaque, emitting Object whose node is `now`, carried with `carrier`.
fn frame_of(
    dt: f32,
    now: NodeFrame,
    carrier: Pose,
    orientation: Quat,
    target: Option<Vec3>,
    emit: bool,
    scale: f32,
    eye: &Eye,
) -> Frame {
    Frame {
        step: dt,
        real_seconds: dt,
        physics_seconds: dt,
        node: now,
        carrier,
        orientation,
        target,
        emit,
        seen: true,
        opacity: 1.0,
        teleported: false,
        presimulate: 0.0,
        eye: *eye,
        scale,
    }
}

/// One step of `dt` from `previous` to `now` (the carrying frame from `previous_frame` to `frame`), as the emitter's
/// update takes it once its gate and motion frames are passed. `scale` is the scale a physics particle's body takes.
pub fn step_emitter(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    dt: f32,
    previous: NodeFrame,
    now: NodeFrame,
    previous_frame: Pose,
    frame: Pose,
    orientation: Quat,
    target: Option<Vec3>,
    emit: bool,
    ground: Option<&dyn ParticleScene>,
    scale: f32,
    random: &mut Lcg,
    eye: &Eye,
) {
    step_emitter_over(
        sim,
        emitter,
        dt,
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
        None,
        eye,
    );
}

/// [`step_emitter`] that steps only the first `updated` particles, as a mesh emitter's presimulation does.
pub fn step_emitter_over(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    dt: f32,
    previous: NodeFrame,
    now: NodeFrame,
    previous_frame: Pose,
    frame: Pose,
    orientation: Quat,
    target: Option<Vec3>,
    emit: bool,
    ground: Option<&dyn ParticleScene>,
    scale: f32,
    random: &mut Lcg,
    updated: Option<&mut usize>,
    eye: &Eye,
) {
    let frame = frame_of(dt, now, frame, orientation, target, emit, scale, eye);
    let step = Step {
        dt,
        physics: dt,
        before: previous,
        carrier_before: previous_frame,
        frame: &frame,
        emit,
    };
    sim.step(emitter, &step, ground, random, updated);
}

/// The presimulation an emitter runs before its first step, of `time` seconds where it stands.
pub fn presimulate_emitter(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    time: f32,
    _mesh: bool,
    now: NodeFrame,
    frame: Pose,
    orientation: Quat,
    target: Option<Vec3>,
    ground: Option<&dyn ParticleScene>,
    scale: f32,
    random: &mut Lcg,
    eye: &Eye,
) {
    let mut frame = frame_of(
        super::spawn_count::PRESIMULATE_STEP,
        now,
        frame,
        orientation,
        target,
        true,
        scale,
        eye,
    );
    frame.presimulate = time;
    sim.presimulate(emitter, &frame, ground, random);
}

/// A frame's inputs as the tests write them.
#[derive(Clone, Copy, Debug)]
pub struct UpdateInput {
    pub presimulate: f32,
    pub seen: bool,
    pub opacity: f32,
    pub step: f32,
    pub now: NodeFrame,
    pub frame: Pose,
    pub orientation: Quat,
    pub target: Option<Vec3>,
    pub emit: bool,
    pub teleported: bool,
}

/// One frame's update of these inputs.
pub fn update(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    input: UpdateInput,
    ground: Option<&dyn ParticleScene>,
    scale: f32,
    random: &mut Lcg,
    eye: &Eye,
) {
    let frame = Frame {
        step: input.step,
        real_seconds: input.step,
        physics_seconds: input.step,
        node: input.now,
        carrier: input.frame,
        orientation: input.orientation,
        target: input.target,
        emit: input.emit,
        seen: input.seen,
        opacity: input.opacity,
        teleported: input.teleported,
        presimulate: input.presimulate,
        eye: *eye,
        scale,
    };
    sim.update(emitter, &frame, ground, random);
}

pub use super::particle::Pull as MeshParticleTarget;
pub use super::physics::{landing, on_contact, set_actor_radius};

/// The radius of a target that reaches everywhere, and the age of a particle that hit a target that kills.
pub const MESH_PARTICLE_EVERYWHERE: f32 = super::particle::REACHES_EVERYWHERE;
/// The fall's acceleration the gravity multiplier scales.
pub const MESH_PARTICLE_FALL: f32 = super::particle::FALL;
/// Half the step's change the position takes.
pub const MESH_PARTICLE_HALF: f32 = 0.5;
/// The least step a particle is carried with its frame over.
pub const MESH_PARTICLE_CARRY_STEP: f32 = 1e-6;
pub const SPRITE_CARRY_STEP: f32 = 1e-6;

/// One step of a particle's motion at `position` with `velocity` and `age` (the one particle rule,
/// [`Particle::advance`]).
pub fn sprite_particle_update(
    position: &mut Vec3,
    velocity: &mut Vec3,
    age: &mut f32,
    acceleration: f32,
    world_acceleration: Vec3,
    gravity: f32,
    target: Option<MeshParticleTarget>,
    dt: f32,
) {
    let mut p = super::particle::Particle {
        position: *position,
        velocity: *velocity,
        body: *velocity,
        falls: None,
        age: *age,
        inv_life: 1.0,
        size: 1.0,
        spin: 0.0,
        angle: 0.0,
        frame: 0.0,
        axes: Default::default(),
    };
    p.advance(acceleration, world_acceleration, gravity, target, dt);
    (*position, *velocity, *age) = (p.position, p.velocity, p.age);
}

/// Two values equal to a float's tolerance (a part in a million, or a millionth near 0): the area's continuous values
/// are the exe's to a tolerance, not to the bit.
pub trait Close: std::fmt::Debug {
    fn close(&self, other: &Self) -> bool;
}

impl Close for f32 {
    fn close(&self, other: &Self) -> bool {
        (self - other).abs() <= 1e-6 * self.abs().max(other.abs()).max(1.0)
    }
}

impl Close for Vec3 {
    fn close(&self, other: &Self) -> bool {
        self.x.close(&other.x) && self.y.close(&other.y) && self.z.close(&other.z)
    }
}

/// `assert_eq!` to [`Close`]'s tolerance.
macro_rules! assert_close {
    ($a:expr, $b:expr $(,)?) => {{
        let (a, b) = (&$a, &$b);
        assert!($crate::rendering::emitter::test_frames::Close::close(a, b), "{a:?} is not {b:?}");
    }};
    ($a:expr, $b:expr, $($message:tt)+) => {{
        let (a, b) = (&$a, &$b);
        assert!(
            $crate::rendering::emitter::test_frames::Close::close(a, b),
            "{a:?} is not {b:?}: {}",
            format!($($message)+)
        );
    }};
}
pub(crate) use assert_close;

/// A particle at rest at the origin, aged `age`, of inverse life `inv_life`, size 1, its axes the world's.
pub fn particle(age: f32, inv_life: f32) -> super::particle::Particle {
    super::particle::Particle {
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
        axes: super::orientation::WORLD_AXES,
    }
}

/// The generator's state whose next state is `next`: `(next - 0x269EC3)` times the inverse of 0x343FD modulo 2^32 (odd,
/// so it has one; Newton's iteration finds it).
pub fn state_before(next: u32) -> u32 {
    let mut inverse: u32 = 0x343FD;
    for _ in 0..5 {
        inverse = inverse.wrapping_mul(2u32.wrapping_sub(0x343FD_u32.wrapping_mul(inverse)));
    }
    next.wrapping_sub(0x269EC3).wrapping_mul(inverse)
}

/// The generator from the state `seed` after `draws` draws.
pub fn after_draws(seed: u32, draws: usize) -> Lcg {
    let mut random = Lcg(seed);
    for _ in 0..draws {
        random.raw();
    }
    random
}
