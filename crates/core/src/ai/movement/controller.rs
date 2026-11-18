//! A creature's character controller (#72): the capsule the engine walks each creature by, what it asks of each frame's
//! move, and what the move leaves.
//!
//! **What DAOrigins.exe asks of it** \[C\]: the capsule is made by `CCCreature::CreatePhysicsController` 0x006B1ED0 through
//! `Physics::PhysicsScene::CreateController` 0x00821B40 (slope limit 0.5000017, skin 0.1 m, step 0.5 m, z up,
//! constrained climbing; other creatures met while their interaction is on, walk.rs `obstacles`), and moved each frame by
//! 0x006B6880 ([`displacement`], then the controller's move); 0x006B2220 reads its place back into the creature.
//!
//! `CreateController` only copies the caller's descriptor into PhysX's: the place widened to doubles, the up axis (2, z),
//! the slope limit, skin and step ([`SLOPE_LIMIT`], [`SKIN`], [`STEP_OFFSET`]), the capsule's radius and height, with
//! the descriptor's own constrained climbing (1 at 0x00821DCA) left as made. Paragon's native side makes the capsule so
//! (native/physx_queries.cpp `Controller`: z up, constrained) and takes the three values with each move (ground.rs
//! `controller_step`). Not ported: the box controller (kind 1, 0x00821BC9) and the null for any other kind (0x00821BAE),
//! since the one caller, 0x006B1ED0, passes a capsule descriptor (vtable 0x00B0F418 at 0x006B20A5); the scene's lock, the
//! hit report and the wrapper object, which are the exe's threads and object model.
//!
//! The move itself is the exe's PhysX 2.8 `NxController::move`, whose counterpart is PhysX 5's `PxController::move`
//! (native/physx_queries.cpp, the app's movement/ground.rs `controller_step`; dev/PHYSX.md). Where the game's PhysX
//! behaves otherwise than PhysX 5 is recorded in DAOLib dev/PATHFINDING.md, "The controller's descriptor and its move".

use crate::math::Vec2;
use crate::math::Vec3;
/// The step a capsule climbs: the float 0.5 at 0x00B0F28C, which 0x006B1ED0 stores at its descriptor's +0x2C
/// (0x006B20FB) and `CreateController` 0x00821B40 copies to the NxCapsuleControllerDesc's step offset (0x00821E56).
pub const STEP_OFFSET: f32 = 0.5;
/// How far short of what it meets the capsule stops (PhysX 5's contact offset): the float 0.1 at 0x00B0F290, which
/// 0x006B1ED0 stores at its descriptor's +0x28 (0x006B20EA) and `CreateController` copies to the skin width (0x00821E66).
pub const SKIN: f32 = 0.1;
/// The slope limit as the cosine of the steepest ground stood on: cos 60 degrees plus a millionth, the float 0.5000017
/// (0x006B1ED0, its descriptor's +0x24 at 0x006B20DE, copied by `CreateController` at 0x00821E45); ground whose
/// normal's z is under it is too steep.
pub const SLOPE_LIMIT: f32 = 0.500_001_7;
/// The least distance 0x006B6880 asks for.
pub const MIN_DIST: f32 = 0.001;
/// The fall of each frame's move: a distance, not a speed (0x006B6880).
pub const FALL: f32 = -9.81;
/// The groups the move meets (0x006B6880).
pub const MOVE_MASK: u32 = 0x0201_1134;
/// The slide on steep ground (0x006B6880): it grows by 5 a second up to 20, moves the creature once past 0.01, and on
/// ground it may stand on it is kept at 1 - 3 dt of itself, that share held to 0.1..0.9. The growth a second: the double 5.0 at 0x00B02CD0 (`FMUL` at 0x006B6940).
const SLIDE_GROWTH: f64 = 5.0;
/// The most the slide grows to: the float 20.0 at 0x00AE72FC (0x006B695A).
const SLIDE_MOST: f32 = 20.0;
/// The slide past which it moves the creature: the float 0.01 at 0x00AF7498 (0x006B6975).
const SLIDE_LEAST: f32 = 0.01;
/// The share lost a second on ground stood on: the double 3.0 at 0x00AF0C38 (`FMUL` at 0x006B69EB).
const SLIDE_DECAY: f64 = 3.0;
/// The least share kept: the double 0.1 at 0x00AE7D70 compared (0x006B6A14), the float 0.1 at 0x00B0F290 stored; no
/// float lies between the two, so the float compares the same.
const SLIDE_KEPT_LEAST: f32 = 0.1;
/// The most share kept: the double 0.9 at 0x00B0E1F8 compared (0x006B69FD), the float 0.9 at 0x00AF91D0 stored; no
/// float lies between the two, so the float compares the same.
const SLIDE_KEPT_MOST: f32 = 0.9;

/// `PxControllerCollisionFlags`: which ways a move met something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub sides: bool,
    pub up: bool,
    pub down: bool,
}

impl Flags {
    /// The flags from `PxControllerCollisionFlags`' bits: 1 the sides, 2 overhead, 4 below.
    pub fn from_bits(bits: u32) -> Self {
        Self {
            sides: bits & 1 != 0,
            up: bits & 2 != 0,
            down: bits & 4 != 0,
        }
    }
}

/// The step offset of the second move `UpdateController` (0x006B6880) makes after a first that hit something overhead
/// (the controller's slot 0x40 true, 0x006B6A9D: `IsCollidingUp` 0x00838230, the byte +0xE that `Move` 0x00838240 keeps
/// of its flags' bit 2): from where the first began (slot 0x1C with the place saved before it,
/// 0x006B6AB1), with a step offset of 0 (0x006B6AC4), after which the offset is set back to [`STEP_OFFSET`] (the float 0.5
/// at 0x00B0F28C, loaded at 0x006B6AF7). None when the first hit nothing overhead: one move only.
pub fn retry_step_offset(first: Flags) -> Option<f32> {
    first.up.then_some(0.0)
}

/// The slide a creature carries on a slope too steep to stand on (`creature+0x788`).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slide(pub f32);

/// What one frame's move left: the capsule's feet, and whether it stands on something.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stepped {
    pub feet: Vec3,
    pub grounded: bool,
    pub flags: Flags,
}

/// The way one frame of a walking creature's controller is moved (0x006B6880), before the controller's move: from the
/// capsule's feet at `feet` toward `to` (the step's x and y) and the fall, with the ground's normal under the creature
/// (its cached GroundHeight, 0x006954C0), `dt` seconds. On ground steeper than the slope limit the slide grows and, once
/// it moves, pushes the step down the slope: along the normal's level part, made a unit, at the slide times dt; elsewhere
/// it dies away.
///
/// The arithmetic is the exe's: the growth `dt * 5 + slide` and the share `1 - dt * 3` are each taken on the x87 stack
/// and rounded to a float once (0x006B6940..0x006B694C, 0x006B69EB..0x006B69F5); the level part is made a unit by
/// `Vector3::Normalized` (CALL 0x00451A30 at 0x006B699C, [`Vec3::normalized`]), then scaled by dt and that by the slide,
/// each a float (`Scale3` 0x008D8B00 at 0x006B69C3 and 0x006B69D1). The clamps are the exe's compares: a slide that is
/// not above 20 is kept (0x006B6966), and a share is 0.9 only when above it (`TEST AH, 0x41` at 0x006B6A05, whose `JNZ`
/// an unordered compare takes too) and 0.1 only when under it (0x006B6A1C).
///
/// Not here, and not ported: the placement by `CCObject::SetPosition` when the controller's slot 0x18 answers false
/// (0x006B68B8), the branch for a creature with no controller (0x006B6B1D) and the debug byte 0x00C353B5 (0x006B689E).
/// The slot's one-argument byte getter in the wrapper is `GetCollision` (0x00837D20, the byte +0xF that the constructor
/// 0x00837D60 sets to 1 and `Move` 0x00838240 tests before it moves); no creature function read writes it through
/// `SetCollision` (0x00837D00), so the capsule is always stepped.
pub fn displacement(feet: Vec3, to: Vec2, ground_normal: Vec3, slide: &mut Slide, dt: f32) -> Vec3 {
    let mut way = Vec3::new(to.x - feet.x, to.y - feet.y, FALL);
    if ground_normal.z < SLOPE_LIMIT {
        slide.0 = (f64::from(dt) * SLIDE_GROWTH + f64::from(slide.0)) as f32;
        if slide.0 > SLIDE_MOST {
            slide.0 = SLIDE_MOST;
        }
        if slide.0 > SLIDE_LEAST {
            let downhill = Vec3::new(ground_normal.x, ground_normal.y, 0.0).normalized();
            let push = downhill * dt * slide.0;
            way.x += push.x;
            way.y += push.y;
        }
    } else {
        let share = (1.0 - f64::from(dt) * SLIDE_DECAY) as f32;
        // `f32::clamp` keeps a share that is not a number, as the exe's two compares do.
        slide.0 *= share.clamp(SLIDE_KEPT_LEAST, SLIDE_KEPT_MOST);
    }
    way
}
