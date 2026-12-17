//! Static collision classification and arrow stops.

use crate::game::combat::attack::reach;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

/// The mask of an arrow's or bolt's static ray (0x007E8C10, DAOLib dev/COMBAT.md, "An arrow's flight, and where BLOCKED
/// comes from"): Placeables 0x4, StaticGeometry 0x20, or 0x1000. prj_base rows 1 and 3 have StaticCollisions 1 and
/// DynamicCollisions 0, so no other test runs.
pub const ARROW_MASK: u32 = 0x1024;

/// What an arrow's ray met under [`ARROW_MASK`], as the classifier (0x00648B70) splits it: a wall (static geometry), or
/// an object (a placeable shape with an actor id). A wall's `surface` is the row of `sound_geometry_mat_types` whose
/// impact the sweep plays there (0x007E67F0, from 0x007E8CCE): the hit record's +0x28, which the world's ray
/// (0x00648C60) copies from 0x0081C4F0 (the level actor record's fourth word); none when the shape's mask has 0x1000
/// (the record's +0x24, the shape's groups mask), which plays nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Struck {
    Wall { surface: Option<i32> },
    Object(u32),
}

/// The group bit of a shape whose wall plays no surface sound (the record's +0x24, tested by 0x007E67F0).
pub const SILENT_SURFACE: u32 = 0x1000;

/// What an arrow's static ray (0x007E8C10) makes of the shape it met, `bits0` its groups, `owner` its object's id and
/// `sound` its surface row: `World::ClassifyHit` (0x00648B70, [`crate::input::pick::classify`]) kinds it, an object
/// (kind
/// 2) is struck as that object, the ground (kind 1) is a wall, and a hit of neither kind is no stop: SweepCollision
///    takes only kinds 1 and 2. A wall's surface is none for a shape with [`SILENT_SURFACE`].
pub fn struck_by_static_ray(bits0: u32, owner: Option<u32>, sound: i32) -> Option<Struck> {
    use crate::input::pick::{Met, classify};
    match classify(bits0, owner, [0.0; 3]) {
        Met::Object(id) => Some(Struck::Object(id)),
        Met::Ground { .. } => Some(Struck::Wall {
            surface: (bits0 & SILENT_SURFACE == 0).then_some(sound),
        }),
        Met::Other { .. } => None,
    }
}

/// Where an arrow stopped, the game's coordinates, and what it stuck in: the host draws it there for `ImpactTimeout` (3
/// s). `object` is none for a wall. Deliberate departure: the engine's wall hit writes no id, so the projectile's
/// target becomes the float bits of the step's length (0x007E94AB); here a wall strikes no object and the target is
/// kept. `surface` is the wall's sound row when it plays one ([`Struck::Wall`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ArrowStop {
    /// Where the ray met the shape: the surface sound's place (0x007E8CCE).
    pub point: Vec3,
    /// Where the projectile sits: the contact moved along its forward axis by part of its model's length
    /// ([`stuck_depth`]).
    pub stuck: Vec3,
    pub object: Option<u32>,
    pub surface: Option<i32>,
}

/// The seam for shields: whether a thing the ray met stops the arrow. The engine's rule (0x007E8CF9 compares with the
/// id at +0x4C0, the target's, and its JZ 0x007E8CFF skips the stop; 0x007E8D01 the same with the caster's at +0x4BC):
/// a wall does; an object does when its id is neither the target's nor the shooter's. What makes a vanilla shield
/// hittable is UNREAD: every shield's `.phy` is a lone GOB with no shapes and a body's capsules are outside the mask
/// (COMBAT.md). The leads: whether a held item's `CrustHook1` enters the wearer's crust map (0x00562E00, 0x00544CB0),
/// moving the arrow's aim from the chest to the shield; and who calls `PhysicsActor` slots 22 to 24 (0x0081E5F0), which
/// rewrite a shape's mask. Whatever the answer is, it lands here (the aim point) and in the host's classification of
/// what the ray met.
pub fn arrow_stopped_by(struck: Struck, shooter: u32, target: u32) -> bool {
    match struck {
        Struck::Wall { .. } => true,
        Struck::Object(id) => id != target && id != shooter,
    }
}

/// The 1.2 m past the caster's personal space an arrow flies before its static test runs (the double at 0xAFEBC0, added
/// at 0x007E6A4D).
pub const ARROW_SWEEP_BEYOND_SPACE: f32 = 1.2;

/// The distance an arrow must have flown before its static test runs (`CProjectile::IsInsideCasterSpace` 0x007E6A10,
/// DAOLib dev/COMBAT.md:154), asked at each sweep (0x007E8C10): the caster (+0x4BC) found as a creature
/// (`GetCreatureById` at 0x007E6A38), its personal space now (slot 0x9C, apr_base `PerSpace`, read at each call:
/// 0x007E6A45, compared at 0x007E6A68) plus 1.2 m; none (0) where the caster is gone or not a creature (`JZ`
/// 0x007E6A3F: not inside, so the sweep runs from the first step). A `Simulation` row never skips
/// ([`super::Flying::update`]).
pub fn arrow_sweep_skip(world: &World, tables: &dyn Data, caster: u32) -> f32 {
    if crate::game::combat::is_creature(world, caster) {
        reach::per_space(world, tables, caster) + ARROW_SWEEP_BEYOND_SPACE
    } else {
        0.0
    }
}

pub(super) type Ray<'a> = &'a mut dyn FnMut(Vec3, Vec3, u32) -> Option<(Vec3, Struck)>;

/// The C runtime's `rand()` (0x008E6A8E, `Randoms::crt_rand`), which a stop draws once (0x007E6A90); [`stuck_depth`]
/// takes it modulo 100, so the script's `Random` stream is left where it stood.
pub type Roll<'a> = &'a mut dyn FnMut() -> u32;

/// How far into what it hit a stopped projectile sits, along its forward axis (`CProjectile::ComputeStuckPosition`,
/// 0x007E6A80): `length` (+0x46C, the model's length, `LoadModel` 0x007E7390) x (0.75 - 0.25 x `roll` / 100), `roll`
/// being `rand() % 100`: half to three quarters of the model, a little different each time. The x87 works the part held
/// back in extended precision, `roll` / 100 x 0.25 x `length` + 0.25 x `length`, rounding it to a float once
/// (0x007E6AD5) before the subtraction (0x007E6AE3).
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
/// The share of the length both terms of [`stuck_depth`]'s held-back part take (the double 0.25 at 0x00AE7FE8, loaded
/// at 0x007E6ABD).
const STUCK_SHARE: f64 = 0.25;
