//! `CProjectile`: an arrow's ray and stop, the flight, the launch angle, a miss's scatter.

use crate::game::combat::ability::Flight;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Swing;
use crate::game::combat::attack::reach::per_space;
use crate::math::Quat;
use crate::math::Vec3;
use crate::scripting::commands::Functions;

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
pub fn arrow_sweep_skip(f: &Functions<'_>, caster: u32) -> f32 {
    match f.world.get(caster) {
        Some(o) if o.kind == crate::world::state::object::ObjectType::Creature => {
            per_space(f, caster) + ARROW_SWEEP_BEYOND_SPACE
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
        Self::new(node + turn.rotate(crate::game::effects::projectiles::attach_to_hold_node(offset))).held_in(turn)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::swing::swing_results;
    use crate::game::combat::attack::swing::swing_timing;
    use crate::game::combat::attack::tests_support::Appearances;
    use crate::game::combat::attack::tests_support::swing_of;
    use crate::game::swing::SWING_SECONDS;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// An arrow's static ray (0x007E8C10) over `World::ClassifyHit` (0x00648B70): a placeable with an owner is struck as
    /// that object; static geometry is a wall sounding its surface, none with [`SILENT_SURFACE`]; a placeable with no
    /// owner, or a shape of neither kind (0x1000 alone), is no stop, since SweepCollision takes only kinds 1 and 2.
    #[test]
    fn classify_hit_0x00648b70_the_arrow_ray_stops_only_on_its_kinds() {
        assert_eq!(struck_by_static_ray(0x4, Some(7), 3), Some(Struck::Object(7)));
        assert_eq!(
            struck_by_static_ray(0x20, None, 3),
            Some(Struck::Wall { surface: Some(3) })
        );
        assert_eq!(
            struck_by_static_ray(0x20 | SILENT_SURFACE, None, 3),
            Some(Struck::Wall { surface: None })
        );
        assert_eq!(struck_by_static_ray(0x4, None, 3), None);
        assert_eq!(struck_by_static_ray(0x4 | 0x20, None, 3), None);
        assert_eq!(struck_by_static_ray(SILENT_SURFACE, None, 3), None);
        assert_eq!(struck_by_static_ray(SILENT_SURFACE, Some(7), 3), None);
    }

    /// prj_base's Arrow row: 60 m/s, swept against the level.
    const ARROW: Flight = Flight {
        initial: 60.0,
        acceleration: 0.0,
        min: 60.0,
        top: 60.0,
        simulation: false,
        mass: 0.0,
        static_collisions: true,
        dynamic_collisions: false,
        length: 0.0,
        width: 0.0,
    };

    /// A projectile launched by its first update (nothing moves on it) at `aim`.
    fn launched(at: Vec3, flight: &Flight, aim: Vec3) -> Flying {
        let mut flying = Flying::new(at);
        assert_eq!(
            flying.update(flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept")),
            (None, false)
        );
        assert_eq!(flying.at, at);
        flying
    }

    /// Fixture: a caster's personal space (apr_base `PerSpace`).
    const CASTER_SPACE: f32 = 0.4;

    /// The launch's way is the y axis of `GetLaunchRotation`'s quaternion (0x007E7F20), whose yaw passes through degrees
    /// (`ToAngle`'s factor at 0x00AF0E50, `FromYawPitchRoll`'s at 0x00AF14C0, not exact inverses): a launch along an axis
    /// is within this of it, per metre.
    const LAUNCH_SLACK: f32 = 1e-6;

    #[track_caller]
    fn assert_near(got: Vec3, wanted: Vec3, scale: f32) {
        assert!(
            got.distance(wanted) <= LAUNCH_SLACK * scale,
            "{got:?}, wanted {wanted:?}"
        );
    }

    /// The model is turned along its flight (0x007E95E0 to 0x007E95FA, `GetLaunchRotation` 0x007E7F20 at the launch): the
    /// rotation's Y axis is the heading, climbing as the way to the aim does; before the launch there is none.
    #[test]
    fn the_models_turn_points_its_y_axis_along_the_flight() {
        assert_eq!(Flying::new(Vec3::ZERO).rotation(), None);
        let aim = Vec3::new(-3.0, 4.0, 2.0);
        let arrow = launched(Vec3::ZERO, &ARROW, aim);
        let turn = arrow.rotation().expect("launched");
        assert_near(turn.y_axis(), arrow.heading(), 1.0);
        // Through degrees twice, at the launch and here.
        assert_near(turn.y_axis(), aim.normalized(), 2.0);
    }

    /// `GetModelRotation` (0x007E6D80) after the launch is `GetLaunchRotation`'s turn toward the aim (0x007E7F20), and Launch
    /// (0x007E80E0) takes the velocity from its Y axis (`GetYAxis` 0x004CBD30) times the initial speed.
    #[test]
    fn get_model_rotation_0x007e6d80_the_launch_turns_the_model_toward_the_aim() {
        let aim = Vec3::new(0.0, 6.0, 8.0);
        let arrow = launched(Vec3::ZERO, &ARROW, aim);
        let turn = arrow.rotation().expect("launched");
        assert_near(turn.y_axis(), Vec3::new(0.0, 0.6, 0.8), 1.0);
        assert_near(arrow.velocity, turn.y_axis() * ARROW.initial, ARROW.initial);
    }

    /// Each update that flies on turns the model along the velocity (0x007E95E0 to 0x007E95FA): with the aim moved, the next
    /// read answers the new way, not the launch's.
    #[test]
    fn get_model_rotation_0x007e6d80_follows_the_velocity_after_each_update() {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        assert_near(arrow.heading(), Vec3::new(1.0, 0.0, 0.0), 1.0);
        let aim = Vec3::new(0.0, 10.0, 0.0);
        let (stop, arrived) = arrow.update(&ARROW, 1.0 / 60.0, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        assert_eq!((stop, arrived), (None, false));
        assert_eq!(arrow.heading(), Vec3::new(0.0, 1.0, 0.0));
        assert_near(
            arrow.rotation().expect("launched").y_axis(),
            Vec3::new(0.0, 1.0, 0.0),
            2.0,
        );
    }

    /// The turn is `FromYawPitchRoll` with no roll (0x007E95FA, `GetLaunchRotation` 0x007E7F20): a climbing flight's X axis stays
    /// level, across the Y axis.
    #[test]
    fn get_model_rotation_0x007e6d80_has_no_roll() {
        let arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(3.0, 4.0, 5.0));
        let turn = arrow.rotation().expect("launched");
        assert!(turn.x_axis().z.abs() < LAUNCH_SLACK, "{:?}", turn.x_axis());
        assert!(turn.x_axis().dot(turn.y_axis()).abs() < LAUNCH_SLACK);
    }

    /// Before the launch nothing has turned the model (Launch 0x007E80E0 is the first `SetModelRotation`): no turn of the
    /// flight's, and no heading.
    #[test]
    fn get_model_rotation_0x007e6d80_before_the_launch_is_the_models_own() {
        let arrow = Flying::new(Vec3::new(1.0, 2.0, 3.0));
        assert_eq!((arrow.rotation(), arrow.heading()), (None, Vec3::ZERO));
    }

    /// `GetLaunchRotation` (0x007E7F20): the yaw is `ToAngle` of the unit way to the aim (0x007E7FA4), so the launch faces it
    /// across the ground.
    #[test]
    fn get_launch_rotation_0x007e7f20_yaws_toward_the_aim() {
        for flight in [ARROW, trap()] {
            let aim = Vec3::new(-6.0, 8.0, 0.0);
            let arrow = launched(Vec3::ZERO, &flight, aim);
            let got = arrow.heading().to_angle();
            assert!((got - aim.to_angle()).abs() < 1e-3, "{got} {}", aim.to_angle());
        }
    }

    /// A row without `Simulation` (+0x3A clear, 0x007E7F73) is pitched by the way's `Elevation` (0x007E7F7A): it leaves along
    /// the way to the aim, climbing with it.
    #[test]
    fn get_launch_rotation_0x007e7f20_a_straight_row_pitches_by_the_ways_elevation() {
        let arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(3.0, 0.0, 4.0));
        assert_near(arrow.heading(), Vec3::new(0.6, 0.0, 0.8), 2.0);
    }

    /// A `Simulation` row is pitched by `ComputeLaunchAngle` (0x007E7F86): a level aim is launched up its arc, the low one,
    /// or the high one with the wide flag.
    #[test]
    fn get_launch_rotation_0x007e7f20_a_simulation_row_pitches_by_its_arc() {
        let aim = Vec3::new(30.0, 0.0, 0.0);
        for wide in [false, true] {
            let mut arrow = Flying::new(Vec3::ZERO).with_wide_angle(wide);
            arrow.update(&trap(), 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            let want = launch_angle(30.0, 2.0, 30.0, 0.0, wide).unwrap();
            let got = arrow.heading().elevation();
            assert!(want > 1.0 && (got - want).abs() < 1e-2, "{wide}: {got} {want}");
        }
    }

    /// No roll (the 0 at 0x007E7F92): the launch turn's X axis is level, for a climbing arc too.
    #[test]
    fn get_launch_rotation_0x007e7f20_has_no_roll() {
        for flight in [ARROW, trap()] {
            let arrow = launched(Vec3::ZERO, &flight, Vec3::new(10.0, 10.0, 2.0));
            let turn = arrow.rotation().expect("launched");
            assert!(turn.x_axis().z.abs() < LAUNCH_SLACK, "{:?}", turn.x_axis());
        }
    }

    /// Straight above, the yaw is 0 and the launch goes up; on the projectile itself, `Normalized`'s (1, 0, 0) (0x007E7F56):
    /// level along +x.
    #[test]
    fn get_launch_rotation_0x007e7f20_above_is_up_and_on_itself_is_along_x() {
        let up = launched(Vec3::ZERO, &ARROW, Vec3::new(0.0, 0.0, 5.0));
        assert_near(up.heading(), Vec3::Z, 2.0);
        let at = Vec3::new(1.0, 2.0, 3.0);
        let still = launched(at, &ARROW, at);
        assert_near(still.heading(), Vec3::new(1.0, 0.0, 0.0), 2.0);
    }

    #[test]
    fn an_arrow_is_blocked_by_a_wall_but_a_miss_stays() {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        assert_near(arrow.velocity, Vec3::new(60.0, 0.0, 0.0), 60.0);
        arrow.flown = 2.0;
        let (stop, _) = arrow.update(
            &ARROW,
            5.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            CASTER_SPACE + ARROW_SWEEP_BEYOND_SPACE,
            1,
            2,
            &mut || 0,
            &mut |_, _, mask| {
                assert_eq!(mask, 0x1024);
                Some((Vec3::new(3.0, 0.0, 0.0), Struck::Wall { surface: Some(5) }))
            },
        );
        // A wall writes no object; its surface's sound row rides the stop (0x007E67F0 plays it there).
        assert_eq!((stop.unwrap().object, stop.unwrap().surface), (None, Some(5)));
        assert_eq!(arrow.at, Vec3::new(3.0, 0.0, 0.0));
        let mut hit = swing_of(1);
        block_arrow(&mut hit);
        assert_eq!(hit.hands[0].result, RESULT_BLOCKED);
        let mut miss = swing_of(RESULT_MISS);
        block_arrow(&mut miss);
        assert_eq!(miss.hands[0].result, RESULT_MISS);
        let mut none = swing_of(0);
        block_arrow(&mut none);
        assert_eq!(none.hands[0].result, 0);
    }

    #[test]
    fn the_caster_and_the_target_never_block_and_the_start_is_skipped() {
        for id in [1, 2] {
            let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
            arrow.flown = 5.0;
            let (stop, _) = arrow.update(
                &ARROW,
                1.0 / 60.0,
                Vec3::new(10.0, 0.0, 0.0),
                1.6,
                1,
                2,
                &mut || 0,
                &mut |_, _, _| Some((Vec3::new(5.0, 5.0, 5.0), Struck::Object(id))),
            );
            assert_eq!(stop, None);
            assert!((arrow.flown - 6.0).abs() < 1e-4);
        }
        // Another object blocks and is the one struck.
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        arrow.flown = 5.0;
        let (stop, _) = arrow.update(
            &ARROW,
            1.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            1.6,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| Some((Vec3::new(0.5, 0.5, 0.5), Struck::Object(9))),
        );
        assert_eq!((stop.unwrap().object, stop.unwrap().surface), (Some(9), None));
        // Under the skip nothing is swept at all (the ray is never asked), and the distance flown grows.
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(1.0, 0.0, 0.0));
        let (stop, arrived) = arrow.update(
            &ARROW,
            5.0 / 60.0,
            Vec3::new(1.0, 0.0, 0.0),
            1.6,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!((stop, arrived, arrow.flown), (None, true, 1.0));
        // A row without StaticCollisions is never swept.
        let spell = Flight {
            static_collisions: false,
            dynamic_collisions: false,
            ..ARROW
        };
        let mut bolt = launched(Vec3::ZERO, &spell, Vec3::new(10.0, 0.0, 0.0));
        bolt.flown = 5.0;
        let (stop, _) = bolt.update(
            &spell,
            1.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            1.6,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(stop, None);
    }

    /// The model is turned along the way to the destination (`SetModelRotation` 0x007E79BC, FromYawPitchRoll of ToAngle and
    /// Elevation) and the launch takes its velocity from that turn: a ballistic row's miss leaves straight along the way, not on
    /// its arc.
    #[test]
    fn scatter_miss_aim_0x007e76d0_turns_the_model_and_the_launch_keeps_the_turn() {
        let (p, a) = (Vec3::new(0.0, 0.0, 1.0), Vec3::new(20.0, 5.0, 1.0));
        for flight in [ARROW, trap()] {
            let mut random = crate::random::Randoms::default();
            let mut arrow = Flying::new(p);
            let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&flight), a);
            let way = (dest - p).normalized();
            let turn = arrow.rotation().expect("turned by the scatter");
            assert_near(turn.y_axis(), way, 2.0);
            let (stop, ended) = arrow.update(&flight, 0.1, dest, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            assert_eq!((stop, ended, arrow.at), (None, false, p));
            assert_near(arrow.velocity, turn.y_axis() * flight.initial, flight.initial);
        }
    }

    /// `GetLaunchRotation` (0x007E7F20) has solved the arc toward the usual aim before the scatter: out of a ballistic row's
    /// reach, the arrow is marked for removal (0x007E6850) and never flies, the two draws made all the same; in reach, it
    /// flies although its 1000 m destination is past any arc.
    #[test]
    fn scatter_miss_aim_0x007e76d0_checks_the_arc_toward_the_usual_aim() {
        let p = Vec3::ZERO;
        let mut random = crate::random::Randoms::default();
        let mut far = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut far, Some(&trap()), Vec3::new(80.0, 0.0, 0.0));
        assert!(far.lost());
        let mut by_hand = crate::random::Randoms::default();
        by_hand.crt_rand();
        by_hand.crt_rand();
        assert_eq!(random.crt_rand(), by_hand.crt_rand());
        assert_eq!(
            far.update(&trap(), 0.1, dest, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None),
            (None, true)
        );
        assert_eq!(far.velocity, Vec3::ZERO);
        let mut near = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut near, Some(&trap()), Vec3::new(20.0, 0.0, 0.0));
        assert!(!near.lost());
        assert_eq!(
            near.update(&trap(), 0.1, dest, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None),
            (None, false)
        );
        assert!(near.speed() > 0.0);
    }

    /// The target the arrow ignores is cleared (+0x4C0 = -1, 0x007E79C1): flown at its destination with none, the arrow is
    /// stopped by its former target.
    #[test]
    fn scatter_miss_aim_0x007e76d0_clears_the_target_so_it_stops_the_arrow() {
        let (p, a) = (Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(p);
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        arrow.update(&ARROW, 0.1, dest, 0.0, 1, OBJECT_INVALID, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        let former = 2;
        let (stop, _) = arrow.update(&ARROW, 0.1, dest, 0.0, 1, OBJECT_INVALID, &mut || 0, &mut |_, _, _| {
            Some((Vec3::new(5.0, 0.0, 0.0), Struck::Object(former)))
        });
        assert_eq!(stop.map(|s| s.object), Some(Some(former)));
        assert!(!arrow_stopped_by(Struck::Object(former), 1, former));
    }

    /// `CProjectile::Update` (0x007E9630) ends a projectile only flown strictly over 1000 m (`TEST AH,0x41 / JNZ` at
    /// 0x007E9641), and `UpdateFlying` (0x007E9170) never tests the distance: the step that takes it over does not end the
    /// flight, and it is [`Flying::lost`] after it.
    #[test]
    fn update_0x007e9630_a_step_past_1000_m_does_not_end_the_flight() {
        let aim = Vec3::new(100.0, 0.0, 0.0);
        let mut arrow = launched(Vec3::ZERO, &ARROW, aim);
        arrow.flown = LONGEST_FLIGHT;
        assert!(!arrow.flown_too_far() && !arrow.lost(), "a tie is not over");
        arrow.flown = f32::NAN;
        assert!(!arrow.flown_too_far(), "nor is a NaN");
        arrow.flown = LONGEST_FLIGHT - 1.0;
        let (stop, arrived) = arrow.update(&ARROW, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
        assert_eq!((stop, arrived), (None, false));
        assert!(
            arrow.flown > LONGEST_FLIGHT && arrow.flown_too_far() && arrow.lost(),
            "{}",
            arrow.flown
        );
        assert!(!arrow.unreachable());
    }

    #[test]
    fn a_straight_flight_homes_on_its_moving_aim_and_arrives_within_a_centimetre() {
        let mut bolt = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        // The aim moves each update: the velocity turns to it, its length the row's.
        bolt.update(
            &ARROW,
            0.01,
            Vec3::new(0.0, 10.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert!(bolt.at.x.abs() < 1e-6 && (bolt.at.y - 0.6).abs() < 1e-5);
        assert!((bolt.speed() - 60.0).abs() < 1e-3);
        // Within a step of the aim it is put there and has arrived.
        let (_, arrived) = bolt.update(
            &ARROW,
            1.0,
            Vec3::new(0.0, 10.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert!(arrived && bolt.at == Vec3::new(0.0, 10.0, 0.0));
    }

    /// A straight row at `speed` m/s, neither accelerating nor swept.
    fn straight_at(speed: f32) -> Flight {
        Flight {
            initial: speed,
            min: speed,
            top: speed,
            static_collisions: false,
            ..ARROW
        }
    }

    /// The first update of a projectile not yet launched (+0x440 clear) is `Launch` (0x007E918A): the velocity is the
    /// initial speed along the launch turn, nothing moves, nothing is swept and the flight goes on.
    #[test]
    fn update_flying_0x007e9170_launches_on_the_first_update_and_moves_nothing() {
        let mut arrow = Flying::new(Vec3::new(1.0, 2.0, 3.0));
        let got = arrow.update(
            &ARROW,
            0.5,
            Vec3::new(11.0, 2.0, 3.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(got, (None, false));
        assert_eq!((arrow.at, arrow.flown), (Vec3::new(1.0, 2.0, 3.0), 0.0));
        assert_near(arrow.velocity, Vec3::new(ARROW.initial, 0.0, 0.0), ARROW.initial);
    }

    /// A straight row's speed is |v| + Acceleration x dt, floored at MinSpeed, then cut to TopSpeed (0x007E9216 to
    /// 0x007E92E1), and the velocity is that speed along the way from the old position to the destination (0x007E92EF).
    #[test]
    fn update_flying_0x007e9170_a_straight_row_flies_its_stepped_speed_at_the_destination() {
        let flight = Flight {
            initial: 5.0,
            acceleration: 10.0,
            min: 15.0,
            top: 100.0,
            static_collisions: false,
            ..ARROW
        };
        let aim = Vec3::new(100.0, 0.0, 0.0);
        let mut bolt = launched(Vec3::ZERO, &flight, aim);
        bolt.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
        assert_eq!(bolt.velocity, Vec3::new(15.0, 0.0, 0.0));
        assert_eq!(bolt.at, Vec3::new(1.5, 0.0, 0.0));
        // Cut to the top, and the top taken even where the floor is above it.
        assert_eq!(flight.step(150.0, 0.1), 100.0);
        assert_eq!(
            Flight {
                min: 20.0,
                top: 10.0,
                ..flight
            }
            .step(0.0, 0.1),
            10.0
        );
    }

    /// The floor lifts the running speed once and the acceleration is added on top of it frame after frame (the speed is
    /// the velocity's length, kept from the last update: 0x007E91F6): InitialSpeed 5, MinSpeed 15, Acceleration 10 flies
    /// 15, 16, 17, not max(15, 5 + 10 t).
    #[test]
    fn update_flying_0x007e9170_the_floor_lifts_the_speed_once_and_the_acceleration_adds_to_it() {
        let flight = Flight {
            initial: 5.0,
            acceleration: 10.0,
            min: 15.0,
            top: 100.0,
            static_collisions: false,
            ..ARROW
        };
        let aim = Vec3::new(100.0, 0.0, 0.0);
        let mut bolt = launched(Vec3::ZERO, &flight, aim);
        for want in [15.0, 16.0, 17.0] {
            bolt.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            assert!((bolt.speed() - want).abs() < 1e-4, "{} {want}", bolt.speed());
        }
    }

    /// |v| + Acceleration x dt is summed by the float unit wide and rounded to a float once (0x007E923B to 0x007E924E): a
    /// product a float would round down onto half a unit of 1 leaves the sum over it, so it rounds up.
    #[test]
    fn update_flying_0x007e9170_the_speed_step_is_rounded_once() {
        let flight = Flight {
            acceleration: 1.0 + 2f32.powi(-9),
            min: 0.0,
            top: 10.0,
            ..ARROW
        };
        // Acceleration x dt is 2^-24 x (1 + 2^-27): a float's product is 2^-24, the tie that rounds 1 + 2^-24 to 1.
        let dt = (1.0 - 2f32.powi(-9) + 2f32.powi(-18)) * 2f32.powi(-24);
        assert_eq!(flight.step(1.0, dt), 1.0 + f32::EPSILON);
    }

    /// A ballistic row's velocity gains (0, 0, -9.81) x Mass x dt (0x007E9321 to 0x007E937E) and is not re-aimed: a
    /// destination moved aside leaves its level components as they were.
    #[test]
    fn update_flying_0x007e9170_a_ballistic_row_gains_the_fall_and_is_not_re_aimed() {
        let flight = trap();
        let mut shot = launched(Vec3::ZERO, &flight, Vec3::new(20.0, 0.0, 0.0));
        let before = shot.velocity;
        shot.update(
            &flight,
            0.1,
            Vec3::new(0.0, 20.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert_eq!(shot.velocity, before + GRAVITY * flight.mass * 0.1);
        assert_eq!((shot.velocity.x, shot.velocity.y), (before.x, before.y));
    }

    /// The step's end is the old position + v x dt, or the destination where that is strictly nearer than the step
    /// (0x007E93A6 to 0x007E9446), for a ballistic row too; a tie keeps the step's end. A ballistic row put on its
    /// destination flies on: no nearness ends it (the test at 0x007E954B is a straight row's alone).
    #[test]
    fn update_flying_0x007e9170_the_step_ends_on_a_nearer_destination_and_a_tie_keeps_it() {
        let weightless = Flight { mass: 0.0, ..trap() };
        let fly = |aim: Vec3| {
            let mut shot = launched(Vec3::ZERO, &trap(), Vec3::new(20.0, 0.0, 0.0));
            shot.velocity = Vec3::new(10.0, 0.0, 0.0);
            let got = shot.update(&weightless, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
            (got, shot.at)
        };
        assert_eq!(fly(Vec3::new(0.0, 0.5, 0.0)), ((None, false), Vec3::new(0.0, 0.5, 0.0)));
        assert_eq!(fly(Vec3::new(0.0, 1.0, 0.0)), ((None, false), Vec3::new(1.0, 0.0, 0.0)));
    }

    /// The distance flown (+0x468) gains the length from the old position to the new one wherever `SetPosition` put it, the
    /// stuck position of a stop included (0x007E94BF to 0x007E9516).
    #[test]
    fn update_flying_0x007e9170_a_stop_adds_the_way_to_where_it_sticks_to_the_distance_flown() {
        let (stop, arrow, _) = stopped_at(0.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), 0);
        assert_eq!(stop.stuck, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!((arrow.at, arrow.flown), (Vec3::new(3.0, 0.0, 0.0), 5.0));
    }

    /// A swept stop (0x007E946F) puts the projectile at the hit point moved on along the heading it had going into the step
    /// by `ComputeStuckPosition`'s depth (0x007E9488), and the stop turns the attack BLOCKED unless it is a miss (0x007E94AB).
    #[test]
    fn update_flying_0x007e9170_a_stop_sticks_along_the_heading_and_blocks_all_but_a_miss() {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let (stop, arrow, drawn) = stopped_at(2.0, aim, Vec3::new(3.0, 0.0, 0.0), 0);
        let heading = arrow.heading();
        assert_eq!(drawn, 1);
        assert_eq!(stop.point, Vec3::new(3.0, 0.0, 0.0));
        assert_eq!(stop.stuck, Vec3::new(3.0, 0.0, 0.0) + heading * stuck_depth(2.0, 0));
        assert_eq!(arrow.at, stop.stuck);
        let mut hit = swing_of(1);
        block_arrow(&mut hit);
        assert_eq!(hit.hands[0].result, RESULT_BLOCKED);
        let mut miss = swing_of(RESULT_MISS);
        block_arrow(&mut miss);
        assert_eq!(miss.hands[0].result, RESULT_MISS);
    }

    /// A move shorter than 1e-6 m ends the flight (0x007E9530 to 0x007E9546), where the destination is still far.
    #[test]
    fn update_flying_0x007e9170_a_step_under_a_micron_ends_the_flight() {
        let crawl = Flight {
            initial: SHORTEST_STEP,
            min: 0.0,
            top: SHORTEST_STEP,
            static_collisions: false,
            ..ARROW
        };
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut shot = launched(Vec3::ZERO, &crawl, aim);
        assert_eq!(
            shot.update(&crawl, 0.5, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept")),
            (None, true)
        );
        assert!(shot.at.x > 0.0);
    }

    /// A straight row ends within 0.01 m of its destination (0x007E954B to 0x007E95B2) without being put on it; 2 cm short
    /// flies on.
    #[test]
    fn update_flying_0x007e9170_a_straight_row_ends_within_a_centimetre_of_its_destination() {
        let flight = straight_at(10.0);
        for (aim_x, ends) in [(1.005, true), (1.02, false)] {
            let aim = Vec3::new(aim_x, 0.0, 0.0);
            let mut bolt = launched(Vec3::ZERO, &flight, aim);
            let got = bolt.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
            assert_eq!(got, (None, ends), "{aim_x}");
            assert!(bolt.at.x < aim_x && aim.distance(bolt.at) > 0.0);
            assert_eq!(aim.distance(bolt.at) < ARRIVED_WITHIN, ends);
        }
    }

    /// Only a step that ends nothing turns the model along the velocity (0x007E95C8 to 0x007E9609); an arriving one goes to
    /// `Arrive` (0x007E961E) and leaves the heading it had.
    #[test]
    fn update_flying_0x007e9170_an_arriving_step_keeps_the_heading() {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        let before = arrow.heading();
        let aim = Vec3::new(0.0, 0.5, 0.0);
        let got = arrow.update(&ARROW, 0.1, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"));
        assert_eq!((got, arrow.at), ((None, true), aim));
        assert_eq!(arrow.heading(), before);
        assert!(arrow.velocity.y > 59.0, "{:?}", arrow.velocity);
    }

    fn trap() -> Flight {
        Flight {
            initial: 30.0,
            simulation: true,
            mass: 2.0,
            ..ARROW
        }
    }

    /// `CProjectile::ComputeLaunchAngle` (0x007E7CF0) marks a ballistic launch whose arc cannot reach the aim for removal
    /// (`MarkForRemoval` 0x007E6850): 80 m is past a 30 m/s, mass 2 arc's reach, so the flight ends at the launch with no
    /// stop and the projectile is lost, never moved.
    #[test]
    fn mark_for_removal_0x007e6850_an_unreachable_launch_is_lost() {
        let mut far = Flying::new(Vec3::ZERO);
        let ended = far.update(
            &trap(),
            0.1,
            Vec3::new(80.0, 0.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(ended, (None, true));
        assert!(far.lost());
        assert_eq!(far.at, Vec3::ZERO);
    }

    /// A hold node's world turn: a quarter turn about +x, so its y axis points up (+z) and its z axis along -y.
    fn hold_turn() -> Quat {
        Quat::from_axis_angle(Vec3::X, std::f32::consts::FRAC_PI_2)
    }

    /// The first update of `p` toward `aim`: the launch.
    fn launch(p: &mut Flying, flight: &Flight, aim: Vec3) -> (Option<ArrowStop>, bool) {
        p.update(flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| panic!("swept"))
    }

    /// `Launch` (0x007E80E0) with an owner and a model: the model's own world turn (slot 0x38 at 0x007E81AB, set at
    /// 0x007E81D9), not `GetLaunchRotation`'s; the velocity is InitialSpeed x its y axis (0x007E82A6 to 0x007E82F3), away from
    /// an aim along +x.
    #[test]
    fn launch_0x007e80e0_a_held_projectile_leaves_along_its_models_turn() {
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        assert_eq!(launch(&mut arrow, &ARROW, Vec3::new(10.0, 0.0, 0.0)), (None, false));
        assert_near(arrow.velocity, Vec3::Z * ARROW.initial, ARROW.initial);
        assert_near(arrow.heading(), Vec3::Z, 1.0);
    }

    /// A held ballistic projectile solves no arc (no `ComputeLaunchAngle` on the held path, 0x007E8178 to 0x007E81DE): an aim
    /// past the arc's reach does not mark it for removal, and it leaves along its turn.
    #[test]
    fn launch_0x007e80e0_a_held_ballistic_projectile_is_not_lost_out_of_reach() {
        let mut far = Flying::new(Vec3::ZERO).held_in(hold_turn());
        assert_eq!(launch(&mut far, &trap(), Vec3::new(80.0, 0.0, 0.0)), (None, false));
        assert!(!far.lost() && !far.unreachable());
        assert_near(far.velocity, Vec3::Z * trap().initial, trap().initial);
    }

    /// With no owner (a script's: `GetObjectById` of -1 answers 0 at 0x007E816F), `GetLaunchRotation` (0x007E81FD): it leaves
    /// toward its aim at InitialSpeed.
    #[test]
    fn launch_0x007e80e0_without_an_owner_leaves_toward_the_aim() {
        let mut bolt = Flying::new(Vec3::ZERO);
        assert_eq!(launch(&mut bolt, &ARROW, Vec3::new(0.0, 3.0, 4.0)), (None, false));
        assert_near(
            bolt.velocity,
            Vec3::new(0.0, 0.6, 0.8) * ARROW.initial,
            2.0 * ARROW.initial,
        );
    }

    /// With no owner, a ballistic arc out of reach is found by `GetLaunchRotation` (ComputeLaunchAngle into MarkForRemoval
    /// 0x007E6850): lost at the launch, never flown.
    #[test]
    fn launch_0x007e80e0_without_an_owner_an_arc_out_of_reach_is_lost() {
        let mut far = Flying::new(Vec3::ZERO);
        assert_eq!(launch(&mut far, &trap(), Vec3::new(80.0, 0.0, 0.0)), (None, true));
        assert!(far.unreachable() && far.lost());
        assert_eq!(far.velocity, Vec3::ZERO);
    }

    /// The launch moves nothing (no step in 0x007E80E0): held or not, the projectile is where it was released.
    #[test]
    fn launch_0x007e80e0_moves_nothing() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        for mut p in [Flying::new(at), Flying::new(at).held_in(hold_turn())] {
            launch(&mut p, &ARROW, Vec3::new(20.0, 2.0, 3.0));
            assert_eq!((p.at, p.flown), (at, 0.0));
            assert!(p.launched());
        }
    }

    /// A miss's `ScatterMissAim` runs after the launch's own turn (0x007E822A): its turn is the one the velocity is taken
    /// from, for a held arrow too.
    #[test]
    fn launch_0x007e80e0_a_miss_scatter_turns_a_held_arrow_after_its_hold() {
        let (p, a) = (Vec3::ZERO, Vec3::new(20.0, 0.0, 0.0));
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(p).held_in(hold_turn());
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        launch(&mut arrow, &ARROW, dest);
        assert_near(
            arrow.velocity,
            (dest - p).normalized() * ARROW.initial,
            4.0 * ARROW.initial,
        );
    }

    /// No `GetLaunchRotation` runs on the held path, so a miss's scatter toward an aim past a ballistic arc's reach does not
    /// mark a held arrow for removal (as it does an unheld one, 0x007E6850).
    #[test]
    fn launch_0x007e80e0_a_held_misss_scatter_solves_no_arc() {
        let a = Vec3::new(80.0, 0.0, 0.0);
        let mut random = crate::random::Randoms::default();
        let mut held = Flying::new(Vec3::ZERO).held_in(hold_turn());
        let dest = scatter_miss_aim(&mut random, &mut held, Some(&trap()), a);
        assert!(!held.lost());
        assert_eq!(launch(&mut held, &trap(), dest), (None, false));
        let mut loose = Flying::new(Vec3::ZERO);
        scatter_miss_aim(&mut random, &mut loose, Some(&trap()), a);
        assert!(loose.lost());
    }

    /// +0x440 set at the launch (0x007E83C7): the next update flies (UpdateFlying 0x007E918A), along the way to the aim
    /// for a straight row, held or not, and the velocity's speed is the launch's.
    #[test]
    fn launch_0x007e80e0_the_next_update_flies_and_does_not_launch_again() {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        launch(&mut arrow, &ARROW, aim);
        let (stop, arrived) = arrow.update(&ARROW, 1.0 / 60.0, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        assert_eq!((stop, arrived), (None, false));
        assert!(
            (arrow.at.x - 1.0).abs() < 1e-4 && arrow.at.y.abs() < 1e-4 && arrow.at.z.abs() < 1e-4,
            "{:?}",
            arrow.at
        );
        assert_eq!(arrow.heading(), Vec3::X);
    }

    /// The turn set at 0x007E81D9 is the held model's own quaternion, roll and all: `GetModelRotation` (0x007E6D80) answers
    /// it after the launch, not a yaw and pitch made from the heading, until an update that flies on turns the model along
    /// its velocity (0x007E95E0 to 0x007E95FA). Before the launch the flight has given the model no turn.
    #[test]
    fn launch_0x007e80e0_a_held_launch_keeps_the_models_own_turn_until_it_flies_on() {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        assert_eq!(arrow.rotation(), None);
        launch(&mut arrow, &ARROW, aim);
        assert_eq!(arrow.rotation(), Some(hold_turn()));
        arrow.update(&ARROW, 1.0 / 60.0, aim, 100.0, 1, 2, &mut || 0, &mut |_, _, _| {
            panic!("swept")
        });
        assert_eq!(
            arrow.rotation(),
            Some(Quat::from_yaw_pitch_roll(Vec3::X.to_angle(), Vec3::X.elevation(), 0.0))
        );
    }

    /// A miss's scatter sets the model's turn over the hold's (`SetModelRotation` 0x007E79BC, after 0x007E81D9): the turn
    /// after the launch is the scatter's, whose y axis is the way to the miss's destination.
    #[test]
    fn launch_0x007e80e0_a_scattered_held_arrow_has_the_scatters_turn() {
        let a = Vec3::new(20.0, 0.0, 0.0);
        let mut random = crate::random::Randoms::default();
        let mut arrow = Flying::new(Vec3::ZERO).held_in(hold_turn());
        let dest = scatter_miss_aim(&mut random, &mut arrow, Some(&ARROW), a);
        launch(&mut arrow, &ARROW, dest);
        let turn = arrow.rotation().expect("turned by the scatter");
        assert_ne!(turn, hold_turn());
        assert_near(turn.y_axis(), dest.normalized(), 4.0);
    }

    /// The held model's world place (slot 0x34 at 0x007E819D): the hold node's place plus the node's turn of (0, 0,
    /// ProjectileOffset), where `AttachToHoldNode` (0x007E6F70) put it in the node's frame; it leaves with the node's turn.
    #[test]
    fn launch_0x007e80e0_a_held_arrow_leaves_from_its_models_place_in_the_node() {
        let node = Vec3::new(1.0, 2.0, 3.0);
        let mut arrow = Flying::released_from(node, hold_turn(), 0.5);
        assert_near(arrow.at, Vec3::new(1.0, 1.5, 3.0), 4.0);
        let at = arrow.at;
        launch(&mut arrow, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(arrow.at, at);
        assert_near(arrow.heading(), Vec3::Z, 1.0);
        assert_eq!(Flying::released_from(node, hold_turn(), 0.0).at, node);
    }

    /// `CProjectile::MarkForRemoval` (0x007E6850) is called only for an arc that cannot reach: a launch 10 m away is not
    /// marked, its flight goes on and it is not lost.
    #[test]
    fn mark_for_removal_0x007e6850_a_reachable_launch_flies_on() {
        let mut near = Flying::new(Vec3::ZERO);
        let ended = near.update(
            &trap(),
            0.1,
            Vec3::new(10.0, 0.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| panic!("swept"),
        );
        assert_eq!(ended, (None, false));
        assert!(!near.lost());
    }

    /// An arrow of model length `length` launched from the origin toward `aim`, stopped by a wall at `point` on its next update
    /// with each `rand()` answering `roll`. Answers the stop, the arrow and how many rolls were drawn.
    fn stopped_at(length: f32, aim: Vec3, point: Vec3, roll: u32) -> (ArrowStop, Flying, u32) {
        let flight = Flight { length, ..ARROW };
        let mut arrow = launched(Vec3::ZERO, &flight, aim);
        arrow.flown = 2.0;
        let mut drawn = 0;
        let (stop, _) = arrow.update(
            &flight,
            5.0 / 60.0,
            aim,
            1.6,
            1,
            2,
            &mut || {
                drawn += 1;
                roll
            },
            &mut |_, _, _| Some((point, Struck::Wall { surface: None })),
        );
        (stop.expect("stopped"), arrow, drawn)
    }

    /// The stop of an arrow flown from the origin toward (10, 0, 0) whose ray meets a wall of `surface` at (3, 0, 0).
    fn wall_stop(surface: Option<i32>) -> ArrowStop {
        let mut arrow = launched(Vec3::ZERO, &ARROW, Vec3::new(10.0, 0.0, 0.0));
        arrow.flown = 2.0;
        let (stop, _) = arrow.update(
            &ARROW,
            5.0 / 60.0,
            Vec3::new(10.0, 0.0, 0.0),
            CASTER_SPACE + ARROW_SWEEP_BEYOND_SPACE,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| Some((Vec3::new(3.0, 0.0, 0.0), Struck::Wall { surface })),
        );
        stop.expect("stopped by the wall")
    }

    /// `CProjectile::PlaySurfaceHitSound` (0x007E67F0): a wall whose shape mask has 0x1000 (hit +0x24, 0x007E6825) plays
    /// nothing; the ray gives it no surface, and the arrow's stop carries none for the host to sound.
    #[test]
    fn play_surface_hit_sound_0x007e67f0_a_0x1000_shape_carries_no_surface() {
        let stop = wall_stop(None);
        assert_eq!(stop.surface, None);
        assert_eq!(stop.object, None);
    }

    /// `CProjectile::PlaySurfaceHitSound` (0x007E67F0): a wall's surface row (hit +0x28, 0x007E6827) is sounded at the hit
    /// point (the hit passed as the position, 0x007E682A): the stop carries both.
    #[test]
    fn play_surface_hit_sound_0x007e67f0_the_surface_rides_the_stop_at_the_hit_point() {
        let stop = wall_stop(Some(5));
        assert_eq!(stop.surface, Some(5));
        assert_eq!(stop.point, Vec3::new(3.0, 0.0, 0.0));
    }

    /// `CProjectile::ComputeStuckPosition` (0x007E6A80): the hit point plus the forward axis times the depth, on x, y and z.
    #[test]
    fn compute_stuck_position_is_the_hit_point_moved_along_the_forward_axis_by_the_depth() {
        let (stop, arrow, _) = stopped_at(2.0, Vec3::new(0.0, 10.0, 0.0), Vec3::new(0.5, 3.0, -0.25), 0);
        assert_eq!(arrow.heading(), Vec3::new(0.0, 1.0, 0.0));
        // Depth 1.5 (0.75 of 2 m) along +y.
        assert_eq!(stop.point, Vec3::new(0.5, 3.0, -0.25));
        assert_eq!(stop.stuck, Vec3::new(0.5, 4.5, -0.25));
        assert_eq!(arrow.at, stop.stuck);
        // Along a slanted axis each component moves by its share.
        let (stop, arrow, _) = stopped_at(2.0, Vec3::new(3.0, 4.0, 0.0), Vec3::new(1.0, 1.0, 1.0), 0);
        let h = arrow.heading();
        for ((s, p), h) in stop
            .stuck
            .to_array()
            .iter()
            .zip(stop.point.to_array())
            .zip(h.to_array())
        {
            assert!((s - (p + h * 1.5)).abs() < 1e-6, "{:?}", stop.stuck);
        }
    }

    /// The axis is the model's orientation's Y (GetOrientation 0x00A5CD00, GetYAxis 0x004CBD30), not the way to the hit point.
    #[test]
    fn compute_stuck_position_follows_the_models_facing_not_the_hit_points_direction() {
        // Flying along +x, the hit point off to the side at +y: the arrow moves on along +x only.
        let (stop, arrow, _) = stopped_at(2.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 1.0, 0.0), 0);
        assert_near(arrow.heading(), Vec3::new(1.0, 0.0, 0.0), 1.0);
        assert_near(stop.stuck, Vec3::new(4.5, 1.0, 0.0), 4.5);
    }

    /// At a roll of 0 the depth is 0.75 of the model's length (+0x46C): len - (0.25 x len + 0).
    #[test]
    fn compute_stuck_position_at_roll_0_sits_three_quarters_of_the_length_in() {
        assert_eq!(stuck_depth(2.0, 0), 1.5);
        assert_eq!(stuck_depth(0.9126, 0), 0.9126 - 0.9126 * 0.25);
        let (stop, _, _) = stopped_at(0.8, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), 0);
        assert_near(stop.stuck, Vec3::new(3.0 + stuck_depth(0.8, 0), 0.0, 0.0), 3.6);
    }

    /// depth = len - (0.25 x len + 0.25 x len x roll / 100): 0.0025 x len less per roll unit, 0.5025 x len at roll 99.
    #[test]
    fn compute_stuck_position_depth_falls_a_quarter_of_the_length_over_the_roll() {
        for roll in [1, 25, 50, 99] {
            let want = 2.0 - (0.5 + 0.5 * roll as f32 / 100.0);
            assert!((stuck_depth(2.0, roll) - want).abs() < 1e-6, "{roll}");
        }
        assert!((stuck_depth(2.0, 99) - 1.005).abs() < 1e-6);
        assert!((stuck_depth(0.9126, 99) - 0.9126 * 0.5025).abs() < 1e-6);
        assert_eq!(stuck_depth(2.0, 0), 1.5);
        for roll in 0..100 {
            let depth = stuck_depth(2.0, roll);
            assert!(depth > 1.0 && depth <= 1.5, "{roll}: {depth}");
            if roll > 0 {
                assert!(depth < stuck_depth(2.0, roll - 1), "deeper at the higher roll {roll}");
            }
        }
    }

    /// The part held back, 0.25 x (roll / 100) x length + 0.25 x length, is worked wide and rounded to a float once (`FSTP` at
    /// 0x007E6AD5); the length less it is rounded once more (0x007E6AE3). No step before the sum is rounded to a float.
    #[test]
    fn compute_stuck_position_rounds_the_held_back_part_once_and_then_the_difference() {
        // Length 1, roll 57: the part held back is 0.3925, which lies above the middle of two floats and goes to the upper.
        // 1 less that is exactly between two floats and goes to the even one, the float below 0.6075. With 0.57 rounded to
        // a float first, the sum is itself a tie that goes down, and the depth comes out 0.6075.
        let depth = stuck_depth(1.0, 57);
        assert_eq!(depth.to_bits(), 0.6075f32.to_bits() - 1);
        let (length, roll) = (1.0f32, 57.0f32);
        let each_step_rounded = length - (length * 0.25 + length * roll / 100.0 * 0.25);
        assert_ne!(depth, each_step_rounded);
        for length in [0.37f32, 0.9126, 1.0, 2.0] {
            let wide = f64::from(length);
            for roll in 0..100 {
                let held_back = (STUCK_SHARE * (f64::from(roll) / STUCK_ROLL_SCALE) * wide + STUCK_SHARE * wide) as f32;
                let want = (wide - f64::from(held_back)) as f32;
                assert_eq!(stuck_depth(length, roll), want, "{length} {roll}");
            }
        }
    }

    /// The roll is rand() % 100 (0x007E6A90-0x007E6A9B), drawn once per stop: 150 acts as 50.
    #[test]
    fn compute_stuck_position_draws_one_roll_and_takes_it_modulo_100() {
        assert_eq!(stuck_depth(2.0, 150), stuck_depth(2.0, 50));
        assert_eq!(stuck_depth(2.0, 100), stuck_depth(2.0, 0));
        assert_eq!(stuck_depth(2.0, 32767), stuck_depth(2.0, 67));
        let (stop, _, drawn) = stopped_at(2.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0), 150);
        assert_eq!(drawn, 1);
        assert!((stop.stuck.x - (3.0 + 1.25)).abs() < 1e-6);
    }

    /// The axis is the model's rotation as `UpdateFlying` (0x007E9170) last set it, before the stopping step: a falling shot is
    /// moved on along the heading it flew the step in with, not along the velocity that gravity has bent during the step.
    #[test]
    fn compute_stuck_position_takes_the_heading_the_model_had_going_into_the_step() {
        let flight = Flight { length: 2.0, ..trap() };
        let aim = Vec3::new(30.0, 0.0, 0.0);
        let mut arrow = launched(Vec3::ZERO, &flight, aim);
        let clear = arrow.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
        assert_eq!(clear, (None, false));
        let before = arrow.heading();
        let (stop, _) = arrow.update(&flight, 0.1, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| {
            Some((Vec3::new(5.0, 0.0, 1.0), Struck::Wall { surface: None }))
        });
        let stop = stop.expect("stopped");
        let bent = divided(arrow.velocity, arrow.speed());
        assert!(
            (bent.z - before.z).abs() > 1e-3,
            "gravity bent the step: {before:?} {bent:?}"
        );
        let want = Vec3::new(5.0, 0.0, 1.0) + before * 1.5;
        assert_eq!(stop.stuck, want);
    }

    /// A model of length 0 sits at the hit point itself, whatever the roll.
    #[test]
    fn compute_stuck_position_with_no_length_stays_at_the_hit_point() {
        for roll in [0, 37, 99] {
            assert_eq!(stuck_depth(0.0, roll), 0.0);
            let (stop, arrow, _) = stopped_at(0.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(3.0, 0.5, 0.0), roll);
            assert_eq!(stop.stuck, stop.point);
            assert_eq!(arrow.at, Vec3::new(3.0, 0.5, 0.0));
        }
    }

    /// `ComputeLaunchAngle` (0x007E7CF0): 1e-6 m across or less (the float at 0x00B23A64, `JNZ` at 0x007E7D9A), or a
    /// distance not a number, answers 0 with no removal, before the discriminant: an aim above out of reach included, and
    /// a launch straight up is flown, not removed.
    #[test]
    fn compute_launch_angle_0x007e7cf0_within_1e_6_across_is_0_with_no_removal() {
        assert_eq!(launch_angle(30.0, 2.0, LAUNCH_MIN_HORIZONTAL, 500.0, false), Some(0.0));
        assert_eq!(launch_angle(30.0, 2.0, 0.0, 500.0, true), Some(0.0));
        assert_eq!(launch_angle(30.0, 2.0, f32::NAN, 5.0, true), Some(0.0));
        let past = launch_angle(30.0, 2.0, LAUNCH_MIN_HORIZONTAL * 2.0, 5.0, false).unwrap();
        assert!(past > 0.0, "{past}");
        let above = launched(Vec3::ZERO, &trap(), Vec3::new(0.0, 0.0, 500.0));
        assert!(!above.lost());
    }

    /// Where the compare of the two roots is unordered the minus root is answered under either flag (0x007E7E9F,
    /// `JNP` at 0x007E7EC1): with g x of 0 the plus root is a quarter turn and the minus 0/0, and neither flag answers
    /// the quarter turn.
    #[test]
    fn compute_launch_angle_0x007e7cf0_an_unordered_compare_answers_the_minus_root() {
        for wide in [false, true] {
            let angle = launch_angle(30.0, 0.0, 10.0, 0.0, wide).unwrap();
            assert!(angle.is_nan(), "{wide}: {angle}");
        }
    }

    /// The float unit's widths are kept. v^2 stays a double (0x007E7E29): a speed whose square is past a float's range
    /// still has both roots a quarter turn, where a float's infinite square less the infinite root would be no number.
    /// g x stays a double (0x007E7DBE): one under a float's range still divides the minus root's 0 to 0, the flat arc,
    /// where a float's 0 would make it 0/0; the wide arc is then the quarter turn.
    #[test]
    fn compute_launch_angle_0x007e7cf0_keeps_the_float_units_widths() {
        for wide in [false, true] {
            let fast = launch_angle(1e20, 2.0, 10.0, 0.0, wide).unwrap();
            assert!((fast - 90.0).abs() < 1e-3, "{wide}: {fast}");
        }
        assert_eq!(launch_angle(30.0, 1e-41, 2e-6, 0.0, false), Some(0.0));
        let lobbed = launch_angle(30.0, 1e-41, 2e-6, 0.0, true).unwrap();
        assert!((lobbed - 90.0).abs() < 1e-3, "{lobbed}");
    }

    /// A discriminant <= 0 or not a number (`JNZ` at 0x007E7E0C on the unordered compare too) marks the projectile for
    /// removal: none, and the launch ends the flight.
    #[test]
    fn compute_launch_angle_0x007e7cf0_no_arc_marks_the_projectile_for_removal() {
        assert_eq!(launch_angle(30.0, 2.0, 50.0, 0.0, false), None);
        assert_eq!(launch_angle(30.0, 2.0, 50.0, 0.0, true), None);
        // v^4 infinite less an infinite term: not a number.
        assert_eq!(launch_angle(f32::INFINITY, 2.0, 10.0, 5.0, false), None);
        let mut far = Flying::new(Vec3::ZERO);
        let ended = far.update(
            &trap(),
            0.1,
            Vec3::new(30.0, 40.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert_eq!(ended, (None, true));
        assert!(far.lost());
    }

    /// Without the wide flag (+0x4B9) the smaller root: the flat arc, under 45 degrees.
    #[test]
    fn compute_launch_angle_0x007e7cf0_takes_the_low_arc_unless_wide() {
        let low = launch_angle(30.0, 2.0, 30.0, 0.0, false).unwrap();
        let high = launch_angle(30.0, 2.0, 30.0, 0.0, true).unwrap();
        assert!(low < 45.0 && low < high, "{low} {high}");
    }

    /// With the wide flag the larger root, the lobbed arc over 45 degrees (`JNP` at 0x007E7EC1), for an aim above or
    /// below as for a level one.
    #[test]
    fn compute_launch_angle_0x007e7cf0_wide_takes_the_high_arc() {
        for rise in [0.0, 5.0, -5.0] {
            let low = launch_angle(30.0, 2.0, 30.0, rise, false).unwrap();
            let high = launch_angle(30.0, 2.0, 30.0, rise, true).unwrap();
            assert!(high > 45.0 && high > low, "{rise}: {low} {high}");
        }
    }

    /// The answer is the radians x the double at 0x00AF0E50 ([`LAUNCH_DEGREES`]), rounded to a float: 30 m/s, mass 2, a level
    /// aim 30 m off, half of asin(g x / v^2) and its complement.
    #[test]
    fn compute_launch_angle_0x007e7cf0_answers_degrees() {
        let g = 2.0 * -LAUNCH_GRAVITY;
        let low = 0.5 * (g * 30.0 / 900.0).asin();
        let high = std::f64::consts::FRAC_PI_2 - low;
        for (wide, radians) in [(false, low), (true, high)] {
            let want = radians * LAUNCH_DEGREES;
            let got = f64::from(launch_angle(30.0, 2.0, 30.0, 0.0, wide).unwrap());
            assert!((got - want).abs() < 1e-3, "{wide}: {got} {want}");
        }
    }

    /// The height is the destination's z less the projectile's (0x007E7D2A), the distance across x and y alone: a higher aim
    /// is a steeper low arc, one too high is none, and the launch pitches the model by the angle of the aim's own x, y and z.
    #[test]
    fn compute_launch_angle_0x007e7cf0_takes_the_height_apart_from_the_distance() {
        let level = launch_angle(30.0, 2.0, 20.0, 0.0, false).unwrap();
        let higher = launch_angle(30.0, 2.0, 20.0, 5.0, false).unwrap();
        assert!(higher > level, "{level} {higher}");
        assert_eq!(launch_angle(30.0, 2.0, 10.0, 60.0, false), None);
        let from = Vec3::new(1.0, 1.0, 2.0);
        let arrow = launched(from, &trap(), from + Vec3::new(12.0, 16.0, 3.0));
        let want = launch_angle(30.0, 2.0, 20.0, 3.0, false).unwrap();
        assert!(
            (arrow.heading().elevation() - want).abs() < 1e-2,
            "{:?} {want}",
            arrow.heading()
        );
    }

    /// A row of no mass is not guarded (0x007E7E31, 0x007E7E60): the discriminant is v^4, over 0, so there is no removal
    /// and no early 0, and the minus root's 0/0 is answered, whatever the aim's height.
    #[test]
    fn compute_launch_angle_0x007e7cf0_no_mass_divides_by_0() {
        for rise in [0.0, 5.0, -5.0] {
            let angle = launch_angle(30.0, 0.0, 10.0, rise, false);
            assert!(angle.is_some_and(f32::is_nan), "{rise}: {angle:?}");
        }
    }

    #[test]
    fn a_ballistic_flight_lands_on_its_aim_and_ends_there() {
        for (aim, wide) in [
            (Vec3::new(30.0, 0.0, 0.0), false),
            (Vec3::new(20.0, 20.0, 3.0), true),
            (Vec3::new(25.0, 0.0, -6.0), false),
        ] {
            let mut shot = Flying {
                wide_angle: wide,
                ..Flying::new(Vec3::ZERO)
            };
            assert_eq!(
                shot.update(&trap(), 0.0, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None),
                (None, false)
            );
            assert!((shot.speed() - 30.0).abs() < 1e-3);
            let (mut peak, mut ended) = (0.0f32, false);
            for _ in 0..4000 {
                let (stop, arrived) = shot.update(&trap(), 0.002, aim, 0.0, 1, 2, &mut || 0, &mut |_, _, _| None);
                assert_eq!(stop, None);
                peak = peak.max(shot.at.z);
                if arrived {
                    ended = true;
                    break;
                }
            }
            // Integrated by velocity (not exactly), the path ends clamped on the aim, within a step of the true arc.
            assert!(ended && !shot.lost());
            assert!(shot.at.distance(aim) < 1e-4, "{:?}", shot.at);
            assert!(peak > 0.0);
        }
    }

    /// A world with a creature of appearance `appearance` (the caster) and a placeable.
    fn caster_world(appearance: i32) -> (World, u32, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let caster = world.add(ObjectType::Creature, "caster", "caster", area, Vec3::ZERO);
        world.get_mut(caster).unwrap().appearance = appearance;
        let door = world.add(ObjectType::Placeable, "door", "door", area, Vec3::ZERO);
        (world, caster, door)
    }

    /// The caster's skip as `IsInsideCasterSpace` (0x007E6A10) answers it over [`Appearances`].
    fn skip_of(world: &mut World, caster: u32) -> f32 {
        let mut f = Functions::new(world);
        f.data = Some(&Appearances);
        arrow_sweep_skip(&f, caster)
    }

    /// Whether one update of an arrow under `flight` that has flown `flown`, 1 m a step toward 10 m off, asks the sweep.
    fn sweeps(flight: &Flight, flown: f32, skip: f32) -> bool {
        let aim = Vec3::new(10.0, 0.0, 0.0);
        let mut arrow = launched(Vec3::ZERO, flight, aim);
        arrow.flown = flown;
        let mut asked = false;
        arrow.update(flight, 1.0 / 60.0, aim, skip, 1, 2, &mut || 0, &mut |_, _, _| {
            asked = true;
            None
        });
        asked
    }

    /// A Simulation row (+0x3A non-zero, `JNZ` at 0x007E6A29) is never inside its caster's space: its first step is swept
    /// although a live creature caster's space plus 1.2 m is far over the distance flown.
    #[test]
    fn is_inside_caster_space_0x007e6a10_a_simulation_row_is_never_inside() {
        let (mut world, caster, _) = caster_world(7);
        let skip = skip_of(&mut world, caster);
        assert!(skip > 1.0);
        let simulation = Flight {
            simulation: true,
            mass: 1.0,
            ..ARROW
        };
        assert!(sweeps(&simulation, 0.0, skip));
        // The same caster's arrow on a row without the flag is inside there.
        assert!(!sweeps(&ARROW, 0.0, skip));
    }

    /// The caster id names no creature (`GetCreatureById` null, `JZ` at 0x007E6A3F): gone or a placeable, not inside, so the
    /// sweep runs from the first step.
    #[test]
    fn is_inside_caster_space_0x007e6a10_without_a_creature_caster_is_not_inside() {
        let (mut world, _, door) = caster_world(7);
        for id in [door, 999, OBJECT_INVALID] {
            let skip = skip_of(&mut world, id);
            assert_eq!(skip, 0.0, "{id}");
            assert!(sweeps(&ARROW, 0.0, skip), "{id}");
        }
    }

    /// Inside while the caster's `PerSpace` (slot 0x9C) plus 1.2 m (the double at 0xAFEBC0) is over the distance flown: the
    /// sweep is skipped just under it.
    #[test]
    fn is_inside_caster_space_0x007e6a10_is_inside_under_per_space_and_1_2() {
        let (mut world, caster, _) = caster_world(7);
        let skip = skip_of(&mut world, caster);
        assert_eq!(skip, 0.7 + ARROW_SWEEP_BEYOND_SPACE);
        assert!(!sweeps(&ARROW, 0.0, skip));
        assert!(!sweeps(&ARROW, skip - 0.01, skip));
        assert!(sweeps(&ARROW, skip + 0.01, skip));
    }

    /// A tie is outside (`FCOMPP`, `TEST AH, 0x41` / `JNZ` at 0x007E6A61 to 0x007E6A68): flown exactly the space plus 1.2 m,
    /// the sweep runs.
    #[test]
    fn is_inside_caster_space_0x007e6a10_a_tie_is_outside() {
        let (mut world, caster, _) = caster_world(1);
        let skip = skip_of(&mut world, caster);
        assert_eq!(skip, 0.35 + ARROW_SWEEP_BEYOND_SPACE);
        assert!(sweeps(&ARROW, skip, skip));
    }

    /// The caster's space is asked at each call (the virtual call at 0x007E6A4B): its appearance changed, the next skip is the
    /// new radius's.
    #[test]
    fn is_inside_caster_space_0x007e6a10_reads_the_space_at_each_call() {
        let (mut world, caster, _) = caster_world(1);
        let before = skip_of(&mut world, caster);
        world.get_mut(caster).unwrap().appearance = 7;
        let after = skip_of(&mut world, caster);
        assert_eq!(
            (before, after),
            (0.35 + ARROW_SWEEP_BEYOND_SPACE, 0.7 + ARROW_SWEEP_BEYOND_SPACE)
        );
        // Flown between the two: inside under the new space, not under the old.
        assert!(sweeps(&ARROW, 1.7, before));
        assert!(!sweeps(&ARROW, 1.7, after));
    }

    #[test]
    fn a_ballistic_flight_falls_by_its_mass_and_is_swept_from_its_first_step() {
        let aim = Vec3::new(30.0, 0.0, 0.0);
        let mut shot = launched(Vec3::ZERO, &trap(), aim);
        let v0 = shot.velocity;
        // The velocity gains Mass x (0, 0, -9.81) x dt each update, and nothing re-aims it.
        for _ in 0..5 {
            shot.update(&trap(), 0.1, aim, 1.6, 1, 2, &mut || 0, &mut |_, _, _| None);
        }
        assert!((shot.velocity.z - (v0.z - 9.81)).abs() < 1e-3);
        assert_eq!(shot.velocity.x, v0.x);
        // The sweep never skips: the first step is swept.
        let mut shot = launched(Vec3::ZERO, &trap(), aim);
        let mut asked = 0;
        let (stop, _) = shot.update(&trap(), 0.1, aim, 1.6, 1, 2, &mut || 0, &mut |_, _, _| {
            asked += 1;
            Some((Vec3::new(2.0, 0.0, -0.1), Struck::Wall { surface: None }))
        });
        assert!(stop.is_some() && asked == 1);
        // Out of range it is removed at the launch and never flies.
        let mut far = Flying::new(Vec3::ZERO);
        let (_, arrived) = far.update(
            &trap(),
            0.1,
            Vec3::new(80.0, 0.0, 0.0),
            0.0,
            1,
            2,
            &mut || 0,
            &mut |_, _, _| None,
        );
        assert!(arrived && far.lost() && far.velocity == Vec3::ZERO);
    }

    /// 0x006A41A0 without the scripts' time (0x006A41F2 / 0x006A41FE): speed 1.0, the fade BlendLength(L, -2.0) and the
    /// swing L less that fade.
    #[test]
    fn a_swing_without_a_duration_plays_at_speed_one_for_the_clip_less_its_fifth() {
        let t = swing_timing(0, Some(2.5), SWING_SECONDS);
        assert_eq!(t.speed, 1.0);
        assert!((t.fade.unwrap() - 0.5).abs() < 1e-6, "{t:?}");
        assert!((t.seconds - 2.0).abs() < 1e-6, "{t:?}");
    }

    /// 0x006A41A0 with the scripts' time D above 0: the fade is BlendLength(D), the speed (L - BlendLength(D)) / D, and the
    /// swing lasts D whatever the clip's length, a clip shorter than D slowed to fit.
    #[test]
    fn a_swing_with_a_duration_lasts_it_and_fits_the_clip_to_it() {
        let t = swing_timing(1500, Some(0.5), SWING_SECONDS);
        assert!((t.seconds - 1.5).abs() < 1e-6, "{t:?}");
        assert!((t.fade.unwrap() - 0.3).abs() < 1e-6, "{t:?}");
        assert!((t.speed - 200.0 / 1500.0).abs() < 1e-6, "{t:?}");
        let long = swing_timing(1500, Some(4.0), SWING_SECONDS);
        assert!((long.seconds - 1.5).abs() < 1e-6, "{long:?}");
        assert!((long.speed - 3700.0 / 1500.0).abs() < 1e-6, "{long:?}");
    }

    /// 0x006A4135-0x006A4171, weapon style 2: bit 0 for a main hand of 1, 2, 3 or 9, bit 1 for an off hand so; any other
    /// result sets no bit, and the mask can be 0.
    #[test]
    fn get_swing_results_0x006a40d0_dual_weapons_mask_names_the_hands_that_landed() {
        let mask = |main: i32, off: i32| {
            swing_results(main, off, crate::game::combat::combat_data::WeaponStyle::of_number(2)).map(|(_, mask)| mask)
        };
        for landed in [1, 2, RESULT_MISS, 9] {
            assert_eq!(mask(landed, 0), Some(1), "main {landed}");
            assert_eq!(mask(0, landed), Some(2), "off {landed}");
            assert_eq!(mask(landed, RESULT_MISS), Some(3), "main {landed}, off 3");
            assert_eq!(mask(RESULT_BLOCKED, landed), Some(2), "main 5, off {landed}");
        }
        assert_eq!(mask(RESULT_BLOCKED, 0), Some(0));
        assert_eq!(mask(RESULT_BLOCKED, 7), Some(0));
        assert_eq!(mask(6, RESULT_BLOCKED), Some(0));
    }
}
