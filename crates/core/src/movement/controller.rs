//! A creature's character controller (#72): the capsule the engine walks each creature by, what it asks of each frame's
//! move, and what the move leaves.
//!
//! **What DAOrigins.exe asks of it** [C]: the capsule is made by `CCCreature::CreatePhysicsController` 0x006B1ED0 through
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
        let share = if share > SLIDE_KEPT_MOST {
            SLIDE_KEPT_MOST
        } else if share < SLIDE_KEPT_LEAST {
            SLIDE_KEPT_LEAST
        } else {
            share
        };
        slide.0 *= share;
    }
    way
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CreatePhysicsController` (0x006B1ED0) fills the descriptor with the slope limit cos(the double at 0x00AF70A8, 60
    /// degrees as 1.0471967458724976) stored as a float (0x006B203D) plus the double 1e-6 at 0x00AE09B0, a float's 1e-6
    /// widened, stored as a float (0x006B204B) at +0x24; the skin width 0.1 (the float at 0x00B0F290, +0x28 at
    /// 0x006B20EA) and the step offset 0.5 (the float at 0x00B0F28C, +0x2C at 0x006B20FB). `CreateController`
    /// (0x00821B40) copies the three unchanged into PhysX's descriptor (0x00821E45, 0x00821E66, 0x00821E56). The float
    /// 1e-6 at 0x00B0F2A4 is the radius and height the capsule is made with (0x006B2118, 0x006B211F), not the step.
    #[test]
    fn the_descriptor_has_the_slope_limit_of_sixty_degrees_and_a_millionth_the_skin_and_the_step() {
        let cos = 1.047_196_745_872_497_6_f64.cos() as f32;
        assert_eq!((f64::from(cos) + f64::from(1e-6_f32)) as f32, SLOPE_LIMIT);
        assert_eq!(SKIN, 0.1);
        assert_eq!(STEP_OFFSET, 0.5);
    }

    const LEVEL: Vec3 = Vec3::new(0.0, 0.0, 1.0);

    #[test]
    fn on_level_ground_the_way_is_the_step_and_the_fall() {
        let mut slide = Slide::default();
        let way = displacement(
            Vec3::new(1.0, 2.0, 3.0),
            Vec2::new(1.5, 1.75),
            LEVEL,
            &mut slide,
            1.0 / 30.0,
        );
        assert_eq!(way, Vec3::new(0.5, -0.25, FALL));
        assert_eq!(slide, Slide(0.0));
    }

    #[test]
    fn on_steep_ground_the_slide_grows_and_pushes_downhill() {
        let mut slide = Slide::default();
        // Ground leaning toward +x (its level part points downhill), its z under the slope limit.
        let n = Vec3::new(0.9, 0.0, 0.3).normalized();
        let way = displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), n, &mut slide, 0.1);
        // 5 a second for 0.1 s: 0.5, past the least, so the way is pushed 0.5 x 0.1 downhill.
        assert!((slide.0 - 0.5).abs() < 1e-6);
        assert!((way.x - 0.05).abs() < 1e-6 && way.y.abs() < 1e-6, "{way:?}");
        // On level ground it is kept at 1 - 3 dt of itself (0.7 at 0.1 s).
        displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), LEVEL, &mut slide, 0.1);
        assert!((slide.0 - 0.35).abs() < 1e-6);
    }

    #[test]
    fn the_slide_is_held_to_twenty_and_its_share_kept_to_a_tenth_at_least() {
        let steep = Vec3::new(1.0, 0.0, 0.1).normalized();
        let mut slide = Slide(19.9);
        displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), steep, &mut slide, 1.0);
        assert_eq!(slide, Slide(SLIDE_MOST));
        // A long frame on level ground keeps a tenth, not less (1 - 3 dt is below 0.1).
        displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), LEVEL, &mut slide, 1.0);
        assert!((slide.0 - SLIDE_MOST * SLIDE_KEPT_LEAST).abs() < 1e-5);
    }

    #[test]
    fn a_slide_under_its_least_does_not_move_the_creature() {
        let steep = Vec3::new(1.0, 0.0, 0.1).normalized();
        let mut slide = Slide::default();
        // 5 a second for a thousandth of a second: 0.005, under 0.01.
        let way = displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), steep, &mut slide, 0.001);
        assert!(slide.0 > 0.0 && slide.0 < SLIDE_LEAST);
        assert_eq!(way, Vec3::new(0.0, 0.0, FALL));
    }

    /// 0x006B68D6 and 0x006B6A47: the way is the target's x and y less the creature's, and its z is the fall, whatever
    /// the creature's z, on steep ground too.
    #[test]
    fn the_way_is_the_level_step_with_the_fall_whatever_the_feet_z() {
        let mut slide = Slide::default();
        let high = displacement(Vec3::new(1.0, 1.0, 50.0), Vec2::new(2.0, 3.0), LEVEL, &mut slide, 0.1);
        assert_eq!(high, Vec3::new(1.0, 2.0, FALL));
        let steep = Vec3::new(1.0, 0.0, 0.1).normalized();
        let mut slide = Slide(5.0);
        let way = displacement(Vec3::new(1.0, 1.0, -7.0), Vec2::new(2.0, 3.0), steep, &mut slide, 0.1);
        assert_eq!(way.z, FALL);
    }

    /// 0x006B690D..0x006B693A: a normal whose z is exactly the slope limit is ground stood on (the slide decays), and one
    /// a float under it is too steep (the slide grows).
    #[test]
    fn a_normal_at_the_slope_limit_is_stood_on_and_one_under_it_is_too_steep() {
        let at = Vec3::new(0.866, 0.0, SLOPE_LIMIT);
        let mut slide = Slide(1.0);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), at, &mut slide, 0.1);
        assert!(slide.0 < 1.0, "decays at the limit: {slide:?}");
        let under = Vec3::new(0.866, 0.0, f32::from_bits(SLOPE_LIMIT.to_bits() - 1));
        let mut slide = Slide(1.0);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), under, &mut slide, 0.1);
        assert!(slide.0 > 1.0, "grows under the limit: {slide:?}");
    }

    /// 0x006B6993..0x006B69DE: the push is the normal's level part made a unit by `Vector3::Normalized`, scaled by dt and
    /// then by the slide after its growth (two `Scale3`, each rounded to a float), added to the way's x and y.
    #[test]
    fn the_push_is_the_unit_level_normal_times_dt_then_the_grown_slide() {
        let n = Vec3::new(0.3, -0.7, 0.2);
        let dt = 1.0 / 30.0;
        let mut slide = Slide(2.0);
        let way = displacement(Vec3::new(1.0, 1.0, 0.0), Vec2::new(1.25, 0.5), n, &mut slide, dt);
        let grown = (f64::from(dt) * 5.0 + 2.0) as f32;
        assert_eq!(slide, Slide(grown));
        let unit = Vec3::new(0.3, -0.7, 0.0).normalized();
        let push = unit * dt * grown;
        assert_eq!(way, Vec3::new(0.25 + push.x, -0.5 + push.y, FALL));
    }

    /// 0x006B6975..0x006B6986: a slide of exactly 0.01 after its growth does not push; the compare is "above".
    #[test]
    fn a_slide_of_exactly_its_least_does_not_push() {
        let steep = Vec3::new(1.0, 0.0, 0.1).normalized();
        let mut slide = Slide(SLIDE_LEAST);
        let way = displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), steep, &mut slide, 0.0);
        assert_eq!(slide, Slide(SLIDE_LEAST));
        assert_eq!(way, Vec3::new(0.0, 0.0, FALL));
    }

    /// 0x006B69FD..0x006B6A0C: on ground stood on, a short frame's share (1 - 3 dt above 0.9) is held to 0.9, and a
    /// middling one is 1 - 3 dt itself.
    #[test]
    fn the_decay_share_is_held_to_nine_tenths_at_most() {
        let mut slide = Slide(10.0);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), LEVEL, &mut slide, 0.01);
        assert_eq!(slide, Slide(10.0 * SLIDE_KEPT_MOST));
        let mut slide = Slide(10.0);
        let way = displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), LEVEL, &mut slide, 0.2);
        let share = (1.0 - f64::from(0.2_f32) * 3.0) as f32;
        assert_eq!(slide, Slide(10.0 * share));
        assert_eq!(way, Vec3::new(0.0, 0.0, FALL), "no push where the ground is stood on");
    }

    /// 0x006B6A9D..0x006B6B0C: a first move that hit something overhead is made again with a step offset of 0. One that
    /// met only the sides or the ground below, or met nothing, is made once.
    #[test]
    fn a_move_that_hit_overhead_is_made_again_without_a_step() {
        assert_eq!(retry_step_offset(Flags::from_bits(2)), Some(0.0));
        assert_eq!(retry_step_offset(Flags::from_bits(1 | 2 | 4)), Some(0.0));
        assert_eq!(retry_step_offset(Flags::from_bits(1)), None);
        assert_eq!(retry_step_offset(Flags::from_bits(4)), None);
        assert_eq!(retry_step_offset(Flags::from_bits(1 | 4)), None);
        assert_eq!(retry_step_offset(Flags::default()), None);
        assert_eq!(
            Flags::from_bits(1 | 4),
            Flags {
                sides: true,
                up: false,
                down: true
            }
        );
    }

    /// 0x006B6A79 and 0x006B6A84: the move asks for the groups 0x02011134 and a least distance of 0.001.
    #[test]
    fn the_move_asks_for_its_groups_and_least_distance() {
        assert_eq!(MOVE_MASK, 0x0201_1134);
        assert_eq!(MIN_DIST, 0.001);
        assert_eq!(FALL, -9.81);
    }

    /// 0x006B6940..0x006B696B: the slide becomes dt * 5.0 + slide, taken in double and rounded to a float once, and is
    /// made 20 only when above it.
    #[test]
    fn the_slide_grows_by_five_dt_in_double_and_is_twenty_only_above_it() {
        let steep = Vec3::new(1.0, 0.0, 0.1).normalized();
        let dt = 0.1_f32;
        let mut slide = Slide(0.3);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), steep, &mut slide, dt);
        assert_eq!(slide, Slide((f64::from(dt) * 5.0 + f64::from(0.3_f32)) as f32));
        let mut slide = Slide(25.0);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), steep, &mut slide, 0.0);
        assert_eq!(slide, Slide(20.0));
        let mut slide = Slide(19.5);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), steep, &mut slide, 0.0);
        assert_eq!(slide, Slide(19.5));
    }

    /// 0x006B699C: `Vector3::Normalized` (0x00451A30) answers (1, 0, 0) for a level part with no length, so a steep
    /// normal with no x or y pushes along +x.
    #[test]
    fn a_steep_normal_with_no_level_part_pushes_along_x() {
        let mut slide = Slide(2.0);
        let way = displacement(
            Vec3::ZERO,
            Vec2::new(0.0, 0.0),
            Vec3::new(0.0, 0.0, 0.2),
            &mut slide,
            0.5,
        );
        assert_eq!(slide, Slide(4.5));
        assert_eq!(way, Vec3::new(2.25, 0.0, FALL));
    }

    /// 0x006B6A14..0x006B6A27: a share under 0.1 is 0.1 (a long frame), and one between is itself.
    #[test]
    fn the_decay_share_is_a_tenth_at_least() {
        let mut slide = Slide(10.0);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), LEVEL, &mut slide, 1.0);
        assert_eq!(slide, Slide(10.0 * 0.1_f32));
    }

    /// 0x006B6A08 and 0x006B6A1F: a share that is not a number is neither above 0.9 nor under 0.1 (both jumps are taken
    /// on an unordered compare), so it is kept and the slide becomes not a number; it is not held to 0.9.
    #[test]
    fn a_share_that_is_not_a_number_is_kept() {
        let mut slide = Slide(10.0);
        displacement(Vec3::ZERO, Vec2::new(0.0, 0.0), LEVEL, &mut slide, f32::NAN);
        assert!(slide.0.is_nan(), "{slide:?}");
    }

    /// `Move` (0x00838240) keeps of its flags the bit 1 as the sides (+0xD, 0x008382DE), 2 as overhead (+0xE, 0x008382EB)
    /// and 4 as below (+0xC, 0x008382D6).
    #[test]
    fn the_flags_bits_are_the_sides_overhead_and_below() {
        let only = |sides, up, down| Flags { sides, up, down };
        assert_eq!(Flags::from_bits(1), only(true, false, false));
        assert_eq!(Flags::from_bits(2), only(false, true, false));
        assert_eq!(Flags::from_bits(4), only(false, false, true));
        assert_eq!(Flags::from_bits(0), Flags::default());
        assert_eq!(Flags::from_bits(8), Flags::default());
    }
}
