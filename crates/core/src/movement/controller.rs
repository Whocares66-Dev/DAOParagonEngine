//! A creature's character controller (#72): the capsule the engine walks each creature by, what it asks of each frame's
//! move, and what the move leaves.
//!
//! **What DAOrigins.exe asks of it** [C]: the capsule is made by `CCCreature::CreatePhysicsController` 0x006B1ED0 through
//! `Physics::PhysicsScene::CreateController` 0x00821B40 (slope limit 0.5000017, skin 0.1 m, step 0.5 m, z up,
//! constrained climbing; other creatures met while their interaction is on, walk.rs `obstacles`), and moved each frame by
//! 0x006B6880 ([`displacement`], then the controller's move); 0x006B2220 reads its place back into the creature.
//!
//! The move itself is the exe's PhysX 2.8 `NxController::move`, whose counterpart is PhysX 5's `PxController::move`
//! (native/physx_queries.cpp, the app's movement/ground.rs `controller_step`; dev/PHYSX.md). Where the game's PhysX
//! behaves otherwise than PhysX 5 is recorded in DAOLib dev/PATHFINDING.md, "The controller's descriptor and its move".

use crate::math::Vec2;
use crate::math::Vec3;
/// The step a capsule climbs (the step offset, 0x006B1ED0's descriptor).
pub const STEP_OFFSET: f32 = 0.5;
/// How far short of what it meets the capsule stops (the contact offset, the descriptor's skin width).
pub const SKIN: f32 = 0.1;
/// The slope limit as the cosine of the steepest ground stood on: cos 60 degrees plus a millionth, the float 0.5000017
/// (0x006B1ED0); ground whose normal's z is under it is too steep.
pub const SLOPE_LIMIT: f32 = 0.500_001_7;
/// The least distance 0x006B6880 asks for.
pub const MIN_DIST: f32 = 0.001;
/// The fall of each frame's move: a distance, not a speed (0x006B6880).
pub const FALL: f32 = -9.81;
/// The groups the move meets (0x006B6880).
pub const MOVE_MASK: u32 = 0x0201_1134;
/// The slide on steep ground (0x006B6880): it grows by 5 a second up to 20, moves the creature once past 0.01, and on
/// ground it may stand on it is kept at 1 - 3 dt of itself, that share held to 0.1..0.9.
const SLIDE_GROWTH: f32 = 5.0;
const SLIDE_MOST: f32 = 20.0;
const SLIDE_LEAST: f32 = 0.01;
const SLIDE_DECAY: f32 = 3.0;
const SLIDE_KEPT_LEAST: f32 = 0.1;
const SLIDE_KEPT_MOST: f32 = 0.9;

/// `PxControllerCollisionFlags`: which ways a move met something.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Flags {
    pub sides: bool,
    pub up: bool,
    pub down: bool,
}

/// `PxVec3::normalize`: a nil vector stays nil.
fn normalize(a: Vec3) -> Vec3 {
    let l = a.length();
    if l > 0.0 { a * (1.0 / l) } else { a }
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
pub fn displacement(feet: Vec3, to: Vec2, ground_normal: Vec3, slide: &mut Slide, dt: f32) -> Vec3 {
    let mut way = Vec3::new(to.x - feet.x, to.y - feet.y, FALL);
    if ground_normal.z < SLOPE_LIMIT {
        slide.0 = (slide.0 + dt * SLIDE_GROWTH).min(SLIDE_MOST);
        if slide.0 > SLIDE_LEAST {
            let downhill = normalize(Vec3::new(ground_normal.x, ground_normal.y, 0.0));
            way.x += downhill.x * slide.0 * dt;
            way.y += downhill.y * slide.0 * dt;
        }
    } else {
        slide.0 *= (1.0 - dt * SLIDE_DECAY).clamp(SLIDE_KEPT_LEAST, SLIDE_KEPT_MOST);
    }
    way
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `CreatePhysicsController` (0x006B1ED0) fills the descriptor with the slope limit cos(the double at 0x00AF70A8, 60
    /// degrees as 1.0471967458724976) stored as a float (0x006B203D) plus the double 1e-6 at 0x00AE09B0, a float's 1e-6
    /// widened, stored as a float (0x006B204B); the skin width 0.1 (0x00B0F28C) and the step offset 0.5 (0x00B0F2A4).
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
        let n = normalize(Vec3::new(0.9, 0.0, 0.3));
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
        let steep = normalize(Vec3::new(1.0, 0.0, 0.1));
        let mut slide = Slide(19.9);
        displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), steep, &mut slide, 1.0);
        assert_eq!(slide, Slide(SLIDE_MOST));
        // A long frame on level ground keeps a tenth, not less (1 - 3 dt is below 0.1).
        displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), LEVEL, &mut slide, 1.0);
        assert!((slide.0 - SLIDE_MOST * SLIDE_KEPT_LEAST).abs() < 1e-5);
    }

    #[test]
    fn a_slide_under_its_least_does_not_move_the_creature() {
        let steep = normalize(Vec3::new(1.0, 0.0, 0.1));
        let mut slide = Slide::default();
        // 5 a second for a thousandth of a second: 0.005, under 0.01.
        let way = displacement(Vec3::new(0.0, 0.0, 0.0), Vec2::new(0.0, 0.0), steep, &mut slide, 0.001);
        assert!(slide.0 > 0.0 && slide.0 < SLIDE_LEAST);
        assert_eq!(way, Vec3::new(0.0, 0.0, FALL));
    }
}
