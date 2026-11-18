//! `CProjectile`: an arrow's ray and stop, the flight, the launch angle, a miss's scatter.

use crate::game::combat::ability::Flight;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::combat::attack::reach;
use crate::game::effects::projectiles;
use crate::math::Quat;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

/// script.ldf's `COMBAT_RESULT_BLOCKED`: the only writer is an arrow's sweep (0x007E94AB).
pub const RESULT_BLOCKED: i32 = 5;

/// The fourth of the results `CProjectile`'s arrival (0x007E90B0) strikes no target for, beside none (0), a miss
/// ([`RESULT_MISS`]) and a block ([`RESULT_BLOCKED`]); an impact sounds nothing for it either
/// (`crate::audio::materials`).
pub const RESULT_NO_TARGET: i32 = 8;

/// The mask of an arrow's or bolt's static ray (0x007E8C10, DAOLib dev/COMBAT.md, "An arrow's flight, and where BLOCKED
/// comes from"): Placeables 0x4, StaticGeometry 0x20, or 0x1000. prj_base rows 1 and 3 have StaticCollisions 1 and
/// DynamicCollisions 0, so no other test runs.
pub const ARROW_MASK: u32 = 0x1024;

/// What an arrow's ray met under [`ARROW_MASK`], as the classifier (0x00648B70) splits it: a wall (static geometry), or an
/// object (a placeable shape with an actor id). A wall's `surface` is the row of `sound_geometry_mat_types` whose impact the
/// sweep plays there (0x007E67F0, from 0x007E8CCE): the hit record's +0x28, which the world's ray (0x00648C60) copies from
/// 0x0081C4F0 (the level actor record's fourth word); none when the shape's mask has 0x1000 (the record's +0x24, the
/// shape's groups mask), which plays nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Struck {
    Wall { surface: Option<i32> },
    Object(u32),
}

/// The group bit of a shape whose wall plays no surface sound (the record's +0x24, tested by 0x007E67F0).
pub const SILENT_SURFACE: u32 = 0x1000;

/// What an arrow's static ray (0x007E8C10) makes of the shape it met, `bits0` its groups, `owner` its object's id and
/// `sound` its surface row: `World::ClassifyHit` (0x00648B70, [`crate::input::pick::classify`]) kinds it, an object (kind
/// 2) is struck as that object, the ground (kind 1) is a wall, and a hit of neither kind is no stop: SweepCollision takes
/// only kinds 1 and 2. A wall's surface is none for a shape with [`SILENT_SURFACE`].
pub fn struck_by_static_ray(bits0: u32, owner: Option<u32>, sound: i32) -> Option<Struck> {
    use crate::input::pick::{Met, classify};
    match classify(bits0, owner, [0.0; 3]) {
        Met::Object(id) => Some(Struck::Object(id)),
        Met::Ground { .. } => Some(Struck::Wall {
            surface: (bits0 & SILENT_SURFACE == 0).then_some(sound),
        }),
        Met::Other => None,
    }
}

/// Where an arrow stopped, the game's coordinates, and what it stuck in: the host draws it there for `ImpactTimeout` (3 s).
/// `object` is none for a wall: the engine's wall hit writes no id (a defect, see [`block_arrow`]). `surface` is the wall's
/// sound row when it plays one ([`Struck::Wall`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowStop {
    /// Where the ray met the shape: the surface sound's place (0x007E8CCE).
    pub point: Vec3,
    /// Where the projectile sits: the contact moved along its forward axis by part of its model's length ([`stuck_depth`]).
    pub stuck: Vec3,
    pub object: Option<u32>,
    pub surface: Option<i32>,
}

/// The seam for shields: whether a thing the ray met stops the arrow. The engine's rule (0x007E8CF9 compares with the id at +0x4C0, the target's,
/// and its JZ 0x007E8CFF skips the stop; 0x007E8D01 the same with the caster's at +0x4BC): a wall
/// does; an object does when its id is neither the target's nor the shooter's. What makes a vanilla shield hittable is
/// UNREAD: every shield's `.phy` is a lone GOB with no shapes and a body's capsules are outside the mask (COMBAT.md). The
/// leads: whether a held item's `CrustHook1` enters the wearer's crust map (0x00562E00, 0x00544CB0), moving the arrow's aim
/// from the chest to the shield; and who calls `PhysicsActor` slots 22 to 24 (0x0081E5F0), which rewrite a shape's mask.
/// Whatever the answer is, it lands here (the aim point) and in the host's classification of what the ray met.
pub fn arrow_stopped_by(struck: Struck, shooter: u32, target: u32) -> bool {
    match struck {
        Struck::Wall { .. } => true,
        Struck::Object(id) => id != target && id != shooter,
    }
}

/// The 1.2 m past the caster's personal space an arrow flies before its static test runs (the double at 0xAFEBC0, added at
/// 0x007E6A4D).
pub const ARROW_SWEEP_BEYOND_SPACE: f32 = 1.2;

/// The distance an arrow must have flown before its static test runs (`CProjectile::IsInsideCasterSpace` 0x007E6A10, DAOLib
/// dev/COMBAT.md:154), asked at each sweep (0x007E8C10): the caster (+0x4BC) found as a creature (`GetCreatureById` at
/// 0x007E6A38), its personal space now (slot 0x9C, apr_base `PerSpace`, read at each call: 0x007E6A45, compared at 0x007E6A68)
/// plus 1.2 m; none (0) where
/// the caster is gone or not a creature (`JZ` 0x007E6A3F: not inside, so the sweep runs from the first step). A `Simulation` row
/// never skips ([`Flying::update`]).
pub fn arrow_sweep_skip(world: &World, tables: Option<&dyn Data>, caster: u32) -> f32 {
    match world.get(caster) {
        Some(o) if o.kind == crate::world::state::object::ObjectType::Creature => {
            reach::per_space(world, tables, caster) + ARROW_SWEEP_BEYOND_SPACE
        }
        _ => 0.0,
    }
}

/// The ground a ballistic flight falls on, the three floats at 0x00C11840 (0, 0, -9.81: read 2026-11-02), m/s². A `Simulation`
/// row's velocity gains `Mass` x this x dt (0x007E9170); the mass scales the fall, it is not a force.
const GRAVITY: Vec3 = Vec3::new(0.0, 0.0, -9.81);

/// A flight ends within this of its destination (0x00B23A4C, 0.01 m), and a step shorter than [`SHORTEST_STEP`] ends it too.
const ARRIVED_WITHIN: f32 = 0.01;
const SHORTEST_STEP: f32 = 1e-6;

/// The most a projectile flies (+0x468 over 1000 m, 0x00AEBC00): it is then removed with no impact (0x007E9630).
pub const LONGEST_FLIGHT: f32 = 1000.0;

/// A projectile in flight, the one model of every `CProjectile` (0x007E9170, DAOLib dev/EFFECTS.md, "Flight integration"):
/// a bow's arrow, a spell's bolt, a trap's or a ballista's shot, a script's. The first update after the release launches it
/// (0x007E80E0: the velocity is `InitialSpeed` x the way to the aim, or the held model's forward axis for one its owner held,
/// [`Flying::held_in`]; nothing moves). Each later one sets the velocity, moves
/// the position by it x dt (to the aim where that is nearer than the step), sweeps the step against the level and ends the
/// flight on a hit, a step under a micron, or, for a straight flight, within 1 cm of its aim. A straight flight (`Simulation`
/// 0) re-reads its aim each update and runs at the row's speed ([`Flight::step`]), a homing polyline; a ballistic one
/// (`Simulation` 1) flies the arc solved at its launch (`launch_angle`), gaining the fall; it ends clamped onto its aim or
/// swept. One flown over 1000 m the host removes before its next update ([`Flying::flown_too_far`], 0x007E9630). The host supplies
/// the aim and the ray.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flying {
    pub at: Vec3,
    /// The velocity (+0x450), m/s: its length is the running speed, its direction the model's.
    pub velocity: Vec3,
    /// The distance flown (+0x468), added after a step's sweep.
    pub flown: f32,
    /// `FireProjectile`'s `bWideAngle` (+0x4B9): a ballistic launch takes the high arc. The constructor clears it (0x007E8550).
    pub wide_angle: bool,
    /// The model's forward axis (its orientation's Y): the velocity's direction at the launch and after each update that does
    /// not end the flight (0x007E9170 turns the model along it), zero until launched unless a miss has turned it
    /// ([`scatter_miss_aim`]), which the launch then keeps.
    heading: Vec3,
    launched: bool,
    /// A ballistic launch whose arc cannot reach the aim: marked for removal at the launch (0x007E6850), never flown.
    unreachable: bool,
    /// The world turn of the model its owner held it in, at the release ([`Self::held_in`]): `Launch` (0x007E80E0) takes it
    /// for the model's in place of `GetLaunchRotation`'s, and it stays the model's ([`Self::rotation`]) until a miss's scatter
    /// or an update that flies on turns the model again, which clears it.
    held: Option<Quat>,
}

/// Gravity as the double `ComputeLaunchAngle` multiplies the mass by (0xC0239EB860000000 at 0x00B23A80, -9.81 as a float
/// widened).
const LAUNCH_GRAVITY: f64 = -9.810_000_419_616_7;
/// The factor to degrees `ComputeLaunchAngle` ends with (the FMUL at 0x007E7EAB by the double 0x404CA5DDA0000000 at 0x00AF0E50: the float 57.295826,
/// not exactly 180/pi).
const LAUNCH_DEGREES: f64 = 57.29582595825195;
/// The horizontal distance at or under which `ComputeLaunchAngle` gives up on an arc, tested before the discriminant (0x007E7D9A; the float 0x358637BD at 0x00B23A64).
const LAUNCH_MIN_HORIZONTAL: f32 = 1e-6;

/// The launch angle of a ballistic shot, in degrees (`CProjectile::ComputeLaunchAngle`, 0x007E7CF0; DAOLib dev/EFFECTS.md,
/// "Flight integration"): `speed` is `InitialSpeed`, `mass` the row's, `x` the horizontal distance to the aim and `y` its height
/// above the projectile. A horizontal distance of 1e-6 or less is tested first (`JNZ` 0x007E7D9A to 0x007E7F00) and answers the
/// angle's starting 0 (`FLDZ / FSTP [ESP+0x14]` at 0x007E7CF9) with no removal, as does a distance not a number (the
/// unordered compare takes the `JNZ`). Then disc = v^4 - g (g x^2 - 2 y v^2) with g = -9.81 `mass` rounded to a float
/// (0x007E7DB6), worked by the float unit wide: v^4 `pow`'s (0x007E7DCC) as a float, g x and v^2 kept as doubles (0x007E7DBE,
/// 0x007E7E29), the whole rounded to a float once (0x007E7DF9). None where disc <= 0 or is not a number (`JNZ` 0x007E7E0C: the
/// aim is out of range, the projectile marked for removal). The two angles are |atan((v^2 + sqrt(disc)) / (g x))| and
/// |atan((v^2 - sqrt(disc)) / (g x))|, each quotient rounded to a float before its `atan` (0x007E7E35, 0x007E7E64), the divide
/// by 0 of a row of no mass left to the float unit (0x007E7E31), the smaller
/// answered unless `wide` (+0x4B9), the larger then; the compare's unordered answer is the minus root's either way
/// (0x007E7E9A; for `wide`, 0x007E7EBE's `TEST AH,0x5 / JNP` at 0x007E7EC1 takes the plus root only when the minus is strictly
/// below it).
pub fn launch_angle(speed: f32, mass: f32, x: f32, y: f32, wide: bool) -> Option<f32> {
    if x <= LAUNCH_MIN_HORIZONTAL || x.is_nan() {
        return Some(0.0);
    }
    // No guard for a mass of 0: the divides by g x below are the float unit's (0x007E7E31).
    let g = (f64::from(mass) * LAUNCH_GRAVITY) as f32;
    let gx = f64::from(x) * f64::from(g);
    let v = f64::from(speed);
    let v2 = v * v;
    let v4 = v.powi(4) as f32;
    // The rise is doubled by `FADD ST0, ST0` (0x007E7DE5).
    let rise = f64::from(y) + f64::from(y);
    let disc = (f64::from(v4) - (f64::from(x) * gx - rise * v2) * f64::from(g)) as f32;
    if disc <= 0.0 || disc.is_nan() {
        return None;
    }
    let root = f64::from(disc.sqrt());
    // `_CIatan` works the rounded quotient wide and its answer is rounded to a float (0x007E7E42, 0x007E7E71).
    let angle = |quotient: f64| (f64::from(quotient as f32).atan() as f32).abs();
    let plus = angle((v2 + root) / gx);
    let minus = angle((v2 - root) / gx);
    let chosen = if wide {
        if minus < plus { plus } else { minus }
    } else if minus <= plus || plus.is_nan() || minus.is_nan() {
        minus
    } else {
        plus
    };
    Some((f64::from(chosen) * LAUNCH_DEGREES) as f32)
}

type Ray<'a> = &'a mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>;

/// The C runtime's `rand()` (0x008E6A8E, `Randoms::crt_rand`), which a stop draws once (0x007E6A90); [`stuck_depth`] takes
/// it modulo 100, so the script's `Random` stream is left where it stood.
pub type Roll<'a> = &'a mut dyn FnMut() -> u32;

/// How far into what it hit a stopped projectile sits, along its forward axis (`CProjectile::ComputeStuckPosition`,
/// 0x007E6A80): `length` (+0x46C, the model's length, `LoadModel` 0x007E7390) x (0.75 - 0.25 x `roll` / 100), `roll` being
/// `rand() % 100`: half to three quarters of the model, a little different each time. The x87 works the part held back in
/// extended precision, `roll` / 100 x 0.25 x `length` + 0.25 x `length`, rounding it to a float once (0x007E6AD5) before the
/// subtraction (0x007E6AE3).
pub fn stuck_depth(length: f32, roll: u32) -> f32 {
    let length64 = f64::from(length);
    let fraction = f64::from(roll % STUCK_ROLL_RANGE) / STUCK_ROLL_SCALE;
    let held_back = (STUCK_SHARE * fraction * length64 + STUCK_SHARE * length64) as f32;
    (length64 - f64::from(held_back)) as f32
}

/// What `rand()` is taken modulo in [`stuck_depth`] (the immediate 0x64 moved into ECX at 0x007E6A96 for the `IDIV` at
/// 0x007E6A9B).
const STUCK_ROLL_RANGE: u32 = 100;
/// What `rand() % 100` is divided by in [`stuck_depth`] (the double 100.0 at 0x00AED110, `FDIV` at 0x007E6AB3).
const STUCK_ROLL_SCALE: f64 = 100.0;
/// The share of the length both terms of [`stuck_depth`]'s held-back part take (the double 0.25 at 0x00AE7FE8, loaded at
/// 0x007E6ABD).
const STUCK_SHARE: f64 = 0.25;

/// `v` with each component divided by `s`: a division of each, not `Vector3::DivideScalar`'s product with the reciprocal.
fn divided(v: Vec3, s: f32) -> Vec3 {
    Vec3::new(v.x / s, v.y / s, v.z / s)
}

impl Flying {
    /// A projectile held at `at`, to be launched by its first update.
    pub fn new(at: Vec3) -> Self {
        Self {
            at,
            velocity: Vec3::ZERO,
            flown: 0.0,
            wide_angle: false,
            heading: Vec3::ZERO,
            launched: false,
            unreachable: false,
            held: None,
        }
    }

    /// The same, released from a model its owner held, whose world turn is `turn` (the hold node's: `AttachToHoldNode`
    /// 0x007E6F70 makes the model the node's child with no turn of its own). `CProjectile::Launch` (0x007E80E0) with an owner
    /// found (+0x4BC, `GetObjectById` at 0x007E816F) and a model reads the model's world place and turn (its slots 0x34 and
    /// 0x38, 0x007E819D and 0x007E81AB), detaches it from the hold node (slot 0xF8, 0x007E81B8) and sets both as its own
    /// (0x007E81CD, 0x007E81D9): `GetLaunchRotation` (0x007E7F20) is not run, so the flight leaves along the turn's y axis
    /// and a ballistic arc is neither solved nor found out of reach. With no owner (a script's projectile) the launch
    /// takes the source and `GetLaunchRotation` instead (0x007E81E0 to 0x007E8217).
    ///
    /// Left: an owner whose model has no hold node (`GetCasterHoldNode` 0x007E6DA0 answers 0, which the branch at
    /// 0x007E818F does not test: it tests the projectile's own model). The exe takes that model's place and turn all the
    /// same, where `AttachToHoldNode` left it unattached: at its source (+0x4D0, 0x007E705D) with the turn it was made
    /// with, neither of which this function writes or Paragon keeps. The hosts fly such a one from a place above its
    /// owner's feet by `GetLaunchRotation` (`crate::game::swing::ARROW_LAUNCH_HEIGHT`, a cast's start); a straight flight is turned to its aim by
    /// its next update either way.
    pub fn held_in(mut self, turn: Quat) -> Self {
        self.held = Some(turn);
        self
    }

    /// A projectile released from a hold node at `node` turned by `turn` (the node's world place and rotation), its model
    /// put `offset` along the node's z (`AttachToHoldNode` 0x007E6F70, [`crate::game::effects::projectiles::attach_to_hold_node`]):
    /// `Launch` (0x007E80E0) takes the model's world place (slot 0x34, 0x007E819D; `SetPosition` 0x007E81CD) and turn
    /// ([`Self::held_in`]).
    pub fn released_from(node: Vec3, turn: Quat, offset: f32) -> Self {
        Self::new(node + turn.rotate(projectiles::attach_to_hold_node(offset))).held_in(turn)
    }

    /// The same, asking for the high arc where a ballistic launch has two (`FireProjectile`'s `bWideAngle`).
    pub fn with_wide_angle(mut self, wide_angle: bool) -> Self {
        self.wide_angle = wide_angle;
        self
    }

    /// The model's forward axis (its orientation's Y, `GetYAxis` of `GetModelRotation` 0x007E6D80): the flight's direction, zero
    /// before the launch unless a miss's scatter has turned it ([`scatter_miss_aim`]).
    pub fn heading(&self) -> Vec3 {
        self.heading
    }

    /// The model's turn (`GetModelRotation` 0x007E6D80, the orientation the flight gives it): `Quaternion::FromYawPitchRoll`
    /// of the heading's `ToAngle` and `Elevation`, no roll, as each update that flies on sets it (0x007E95E0 to 0x007E95FA) and
    /// the launch sets it from the way to the aim (`GetLaunchRotation` 0x007E7F20) or a miss's scatter from the way to its
    /// destination (`ScatterMissAim` 0x007E79BC), so its Y axis is [`Self::heading`]. One launched from its owner's hold with
    /// no scatter has the held model's own turn, roll and all (`SetModelRotation` at 0x007E81D9, [`Self::held_in`]), until an
    /// update that flies on turns it. None before the launch and any scatter, when the model keeps the turn it was made with.
    pub fn rotation(&self) -> Option<Quat> {
        if self.launched
            && let Some(held) = self.held
        {
            return Some(held);
        }
        (self.heading != Vec3::ZERO)
            .then(|| Quat::from_yaw_pitch_roll(self.heading.to_angle(), self.heading.elevation(), 0.0))
    }

    /// Whether its first update has launched it (+0x440, which `UpdateFlying` tests at its start: unset, it calls `Launch`
    /// 0x007E80E0 and returns, 0x007E918A).
    pub fn launched(&self) -> bool {
        self.launched
    }

    /// The running speed (the velocity's length).
    pub fn speed(&self) -> f32 {
        Vec3::ZERO.distance(self.velocity)
    }

    /// Whether it is to be removed with no impact: a ballistic launch out of range ([`Self::unreachable`]), or flown over
    /// [`LONGEST_FLIGHT`] ([`Self::flown_too_far`]).
    pub fn lost(&self) -> bool {
        self.unreachable || self.flown_too_far()
    }

    /// The test `CProjectile::Update` (0x007E9630) makes at its start, before the state's update: the distance flown
    /// (+0x468) over [`LONGEST_FLIGHT`] (0x007E9633..0x007E9644: `FCOMP` with the double at 0x00AEBC00, `TEST AH,0x41 /
    /// JNZ` skipping on a tie, below or a NaN). The exe then begins the cessation (`BeginCessation` 0x007E6B40, state 4)
    /// and runs that state in place of the flight (the jump table at 0x007E9659): no step, no sweep and no `Arrive`, so no
    /// impact. The host asks this before each update of a projectile in flight and removes it, so the step that carries
    /// it past 1000 m is flown, swept and may arrive as any other.
    ///
    /// Left to the drawing: the exe's projectile is not gone at once but fades over its cessation (state 4,
    /// `UpdateCessation` 0x007E6CB0, the case at 0x007E9686), and one that arrived on the step past 1000 m (state 3,
    /// `UpdateImpactTimer` 0x007E6C60, the case at 0x007E9673) has its stay cut short by the same test. Neither raises an
    /// event, and both play on a model 1000 m of flight from where it left; the hosts remove the one in flight at once and
    /// let an arrived one stay its `ImpactTimeout`.
    pub fn flown_too_far(&self) -> bool {
        self.flown > LONGEST_FLIGHT
    }

    /// Whether its launch found no arc to its aim and marked it for removal (`MarkForRemoval` 0x007E6850 from `Launch`
    /// 0x007E80E0, or from [`scatter_miss_aim`]): the launch's update answers it arrived, and the host removes it with no
    /// impact.
    pub fn unreachable(&self) -> bool {
        self.unreachable
    }

    /// One update of `dt` seconds toward `aim`: the launch on the first, then the velocity, the move and the sweep. `skip` is the
    /// caster's `PerSpace` + 1.2 ([`arrow_sweep_skip`]), the distance flown before the static test runs, which a ballistic
    /// row never skips (0x007E6A10); the sweep runs only for a row with `StaticCollisions`. Answers where it stopped and what it
    /// stuck in, and whether the flight has ended (a stop does not say so itself: the engine ends it there). A paused frame
    /// (`dt` 0) does nothing once launched: the engine does not update a held world's projectiles.
    pub fn update(
        &mut self,
        flight: &Flight,
        dt: f32,
        aim: Vec3,
        skip: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, bool) {
        // The unit direction to the aim, `Vector3::Normalized` (0x00451A30) as `GetLaunchRotation` (the call at 0x007E7F56) and
        // `UpdateFlying` (0x007E92EF) take it: (1, 0, 0) within a millimetre of it.
        let toward = |from: Vec3| (aim - from).normalized();
        if !self.launched {
            self.launched = true;
            // `Launch` (0x007E80E0) turns the model by the held model's own world turn ([`Self::held_in`], 0x007E81D9) or, with
            // none, by `GetLaunchRotation` (0x007E7F20, 0x007E8205), and, for a miss, by `ScatterMissAim`'s turn after it
            // (0x007E822A, [`scatter_miss_aim`], the heading it left): no arc is then flown. An arc out of reach of the usual
            // aim, which only `GetLaunchRotation` solves, marks it for removal either way (0x007E6850).
            let turn = if self.unreachable {
                None
            } else if self.heading != Vec3::ZERO {
                // The scatter's turn was set over the hold's (0x007E79BC after 0x007E81D9).
                self.held = None;
                self.rotation()
            } else if let Some(held) = self.held {
                Some(held)
            } else {
                self.launch_rotation(flight, aim)
            };
            let Some(turn) = turn else {
                self.unreachable = true;
                return (None, true);
            };
            // The model leaves along its turn's y axis (`Quaternion::GetYAxis` 0x004CBD30 of `GetModelRotation` 0x007E6D80),
            // whatever its speed.
            let forward = turn.y_axis();
            self.velocity = forward * flight.initial;
            self.heading = forward;
            return (None, false);
        }
        if dt <= 0.0 {
            return (None, false);
        }
        if flight.simulation {
            self.velocity += GRAVITY * flight.mass * dt;
        } else {
            let speed = flight.step(self.speed(), dt);
            self.velocity = toward(self.at) * speed;
        }
        // The step is v x dt added to the position (`ADDPS` 0x007E93A6) and its length taken back off it (`SUBPS`
        // 0x007E93AE); the step's end is the aim where the aim is nearer than that (`FCOMPP` 0x007E9438, `JNZ` 0x007E943F
        // keeping the step on a tie or a NaN).
        let stepped = self.at + self.velocity * dt;
        let to = if self.at.distance(aim) < stepped.distance(self.at) {
            aim
        } else {
            stepped
        };
        let sweep = flight
            .static_collisions
            .then_some(if flight.simulation { 0.0 } else { skip });
        let (stop, moved) = self.travel(to, sweep, flight.length, shooter, target, roll, ray);
        // The distance flown does not end it here: `CProjectile::Update` (0x007E9630) tests it before the next update.
        let arrived = moved < SHORTEST_STEP || (!flight.simulation && self.at.distance(aim) < ARRIVED_WITHIN);
        if stop.is_none() && !arrived {
            // The model's turn is the yaw and pitch of the velocity made unit (`Vector3::Normalized`, the call at 0x007E95CE,
            // then `Elevation`, `ToAngle` and `FromYawPitchRoll`, 0x007E95E0 to 0x007E95FA).
            self.heading = self.velocity.normalized();
            self.held = None;
        }
        (stop, arrived)
    }

    /// `CProjectile::GetLaunchRotation` (0x007E7F20) toward `aim`: `Quaternion::FromYawPitchRoll` of two angles in degrees,
    /// the yaw `ToAngle` of the normalized direction to the aim (`Vector3::Normalized` 0x00451A30, the call at 0x007E7F56: one
    /// straight above or below answers 0, along +y) and the pitch `ComputeLaunchAngle`'s for a solved arc, else the
    /// direction's `Elevation`. None where a ballistic arc cannot reach the aim.
    fn launch_rotation(&self, flight: &Flight, aim: Vec3) -> Option<Quat> {
        let d = aim - self.at;
        let n = d.normalized();
        let pitch = if flight.simulation {
            // The horizontal distance as `ComputeLaunchAngle` takes it: the squares summed wide and rounded to a float, then
            // its root (0x007E7D52 to 0x007E7D7B).
            let x = ((f64::from(d.x) * f64::from(d.x) + f64::from(d.y) * f64::from(d.y)) as f32).sqrt();
            launch_angle(flight.initial, flight.mass, x, d.z, self.wide_angle)?
        } else {
            n.elevation()
        };
        Some(Quat::from_yaw_pitch_roll(n.to_angle(), pitch, 0.0))
    }

    /// The rest of the path in one step, to `aim`, swept as an update's is (`sweep`: the skip, none for no sweep): the planned
    /// impact's finish of a shot, and a row not read. Answers as [`Flying::update`] does.
    pub fn finish(
        &mut self,
        aim: Vec3,
        sweep: Option<f32>,
        length: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, bool) {
        self.launched = true;
        let (stop, _) = self.travel(aim, sweep, length, shooter, target, roll, ray);
        (stop, true)
    }

    /// The position moved to `to`, the step's old to new position swept once the distance flown before it has reached the
    /// skip (0x007E8C10, the ray under [`ARROW_MASK`]); a stop that counts ([`arrow_stopped_by`]) leaves it at the hit point
    /// moved forward by [`stuck_depth`] of the model's `length` (0x007E9474). The distance flown gains the length from the old
    /// position to the new one, wherever it was set, a stuck one too (`SUBPS` 0x007E94C7 after `SetPosition` 0x007E94BA,
    /// added at 0x007E9512). Answers the stop and that length.
    fn travel(
        &mut self,
        to: Vec3,
        sweep: Option<f32>,
        length: f32,
        shooter: u32,
        target: u32,
        roll: Roll<'_>,
        ray: Ray<'_>,
    ) -> (Option<ArrowStop>, f32) {
        let moved = self.at.distance(to);
        let swept = sweep
            .filter(|skip| self.flown >= *skip && moved > 0.0)
            .and_then(|_| ray(self.at, to, ARROW_MASK))
            .filter(|(_, struck)| arrow_stopped_by(*struck, shooter, target));
        if let Some((point, struck)) = swept {
            let forward = if self.heading == Vec3::ZERO {
                divided(to - self.at, moved)
            } else {
                self.heading
            };
            let depth = stuck_depth(length, roll());
            let stuck = point + forward * depth;
            let moved = stuck.distance(self.at);
            self.at = stuck;
            self.flown += moved;
            let (object, surface) = match struck {
                Struck::Wall { surface } => (None, surface),
                Struck::Object(id) => (Some(id), None),
            };
            return (
                Some(ArrowStop {
                    point,
                    stuck,
                    object,
                    surface,
                }),
                moved,
            );
        }
        self.at = to;
        self.flown += moved;
        (None, moved)
    }
}

/// The distance over which a miss's scatter grows to its full size (the double 10.0 at 0x00AE7D48, divided at 0x007E785D).
const MISS_SCATTER_SPAN: f32 = 10.0;
/// The least a miss's scatter is, in metres (compared with the double at 0x00AF7608 at 0x007E78DE, the float 0.2 at 0x00B23A44
/// put in its place at 0x007E78ED).
const MISS_SCATTER_LEAST: f32 = 0.2;
/// How far out a miss's destination is put (the double 1000.0 at 0x00AEBC00, multiplied at 0x007E794A): the flight's own longest.
const MISS_DISTANCE: f32 = LONGEST_FLIGHT;

/// The unit way from `p` to a miss's destination, normalize(a + offset - p) (0x007E7941), which the
/// model is also turned along (0x007E798D to 0x007E79BC).
fn miss_way(p: Vec3, a: Vec3, angle_degrees: f32, unit: f32) -> Vec3 {
    let d = a - p;
    let dn = d.normalized();
    let back = -dn;
    let across = back.cross(Vec3::Z).normalized();
    // About -dn by -angle, the degrees negated before they are made radians (the `NEG` at 0x007E77D1, the `FMUL` at
    // 0x007E77DF), by the exe's own two calls (0x007E77F1, 0x007E780B).
    let turn = Quat::from_axis_angle(back, crate::math::angle::degrees_to_radians(-angle_degrees));
    let offset = turn.rotate(across);
    let length = d.length();
    let size = (unit * (length / MISS_SCATTER_SPAN).min(1.0)).max(MISS_SCATTER_LEAST);
    // The offset is added to the aim before the place is taken off (`ADDPS` 0x007E7934, `SUBPS` 0x007E7939).
    let aim = offset * size + a;
    (aim - p).normalized()
}

/// The degrees a miss's scatter is turned by are drawn below this (`MOV ECX, 0xb4` at 0x007E77C0, the `IDIV` at 0x007E77C5).
const MISS_SCATTER_TURN: u32 = 180;
/// The C runtime's greatest `rand()`, which the scatter's size is drawn over (the double 32767.0 at 0x00AF7078, the
/// `FDIV` at 0x007E78C4).
const RAND_MAX: f32 = 32767.0;

/// `CProjectile::ScatterMissAim` (0x007E76D0), run within `Launch` (0x007E822A) for an attack of result 3, on `arrow` not yet
/// launched, `a` the usual aim (`GetDestination` 0x007E76E4): its draws, the turn `rand() % 180` (the call at 0x007E77BA)
/// and then the size `rand() / 32767` (the call at 0x007E78B7), both the C runtime's `rand` (0x008E6A8E), into
/// the miss's destination, which it answers (+0x4E0, 0x007E7985). The model is turned along the way there,
/// `FromYawPitchRoll(ToAngle, Elevation, 0)` (`SetModelRotation` 0x007E79BC, after the launch's own turn), and the launch
/// takes its velocity from that turn ([`Flying::update`]). For an arrow not held ([`Flying::held_in`]), `GetLaunchRotation`
/// (0x007E7F20, 0x007E8205) has run first toward `a`: a ballistic `flight` whose arc cannot reach it marks the arrow for
/// removal (0x007E6850), and the draws are made all the same; a held one took its model's turn instead (0x007E81D9) and
/// solves no arc. The target the arrow ignores (+0x4C0) is cleared (0x007E79C1): the caller flies it at the destination with none.
pub fn scatter_miss_aim(
    random: &mut crate::random::Randoms,
    arrow: &mut Flying,
    flight: Option<&Flight>,
    a: Vec3,
) -> Vec3 {
    if arrow.held.is_none() && flight.is_some_and(|flight| arrow.launch_rotation(flight, a).is_none()) {
        arrow.unreachable = true;
    }
    let angle = (random.crt_rand() % MISS_SCATTER_TURN) as f32;
    let unit = random.crt_rand() as f32 / RAND_MAX;
    let way = miss_way(arrow.at, a, angle, unit);
    arrow.heading = way;
    arrow.at + way * MISS_DISTANCE
}

/// A stop applied to the swing the arrow carries (0x007E94AB): each hand's result becomes BLOCKED unless it is a miss (3); a
/// roll of 0 (no attack with that hand) stays 0. So only a would-be hit turns BLOCKED, and the scripts then turn it into a
/// miss with the floating "Blocked" (combat_h.nss:1062-1079). No facing or stance test exists.
/// Deliberate departure: the engine's wall hit writes no id, so the projectile's target becomes the float bits of the
/// step's length; here a wall strikes no object (`ArrowStop::object` none) and the target is kept.
pub fn block_arrow(swing: &mut Swing) {
    for h in swing
        .hands
        .iter_mut()
        .filter(|h| h.result != 0 && h.result != RESULT_MISS)
    {
        h.result = RESULT_BLOCKED;
    }
}
