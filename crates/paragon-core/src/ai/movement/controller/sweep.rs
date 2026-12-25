use super::interaction::capsule_included_with;
use crate::game::combat::CreatureData;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;
use crate::world::state::object::model_state::ModelState;
use crate::world::state::object::place::Place;
use std::collections::HashMap;

/// The step a capsule climbs: the float 0.5 at 0x00B0F28C, which 0x006B1ED0 stores at its descriptor's +0x2C
/// (0x006B20FB) and `CreateController` 0x00821B40 copies to the NxCapsuleControllerDesc's step offset (0x00821E56).
pub const STEP_OFFSET: f32 = 0.5;
/// How far short of what it meets the capsule stops (PhysX 5's contact offset): the float 0.1 at 0x00B0F290, which
/// 0x006B1ED0 stores at its descriptor's +0x28 (0x006B20EA) and `CreateController` copies to the skin width
/// (0x00821E66).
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
/// ground it may stand on it is kept at 1 - 3 dt of itself, that share held to 0.1..0.9. The growth a second: the
/// double 5.0 at 0x00B02CD0 (`FMUL` at 0x006B6940).
const SLIDE_GROWTH: f32 = 5.0;
/// The most the slide grows to: the float 20.0 at 0x00AE72FC (0x006B695A).
const SLIDE_MOST: f32 = 20.0;
/// The slide past which it moves the creature: the float 0.01 at 0x00AF7498 (0x006B6975).
const SLIDE_LEAST: f32 = 0.01;
/// The share lost a second on ground stood on: the double 3.0 at 0x00AF0C38 (`FMUL` at 0x006B69EB).
const SLIDE_DECAY: f32 = 3.0;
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
/// of its flags' bit 2): from where the first began (slot 0x1C with the place saved before it, 0x006B6AB1), with a step
/// offset of 0 (0x006B6AC4), after which the offset is set back to [`STEP_OFFSET`] (the float 0.5 at 0x00B0F28C, loaded
/// at 0x006B6AF7). None when the first hit nothing overhead: one move only.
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
/// (its cached GroundHeight, 0x006954C0), `dt` seconds. On ground steeper than the slope limit the slide grows and,
/// once it moves, pushes the step down the slope: along the normal's level part, made a unit, at the slide times dt;
/// elsewhere it dies away.
///
/// The arithmetic is the exe's: the growth `dt * 5 + slide` and the share `1 - dt * 3` are each taken on the x87 stack
/// at 24-bit precision (0x006B6940..0x006B694C, 0x006B69EB..0x006B69F5); the level part is made a unit by
/// `Vector3::Normalized` (CALL 0x00451A30 at 0x006B699C, [`Vec3::normalized`]), then scaled by dt and that by the
/// slide, each a float (`Scale3` 0x008D8B00 at 0x006B69C3 and 0x006B69D1). The clamps are the exe's compares: a slide
/// that is not above 20 is kept (0x006B6966), and a share is 0.9 only when above it (`TEST AH, 0x41` at 0x006B6A05,
/// whose `JNZ` an unordered compare takes too) and 0.1 only when under it (0x006B6A1C).
///
/// Not here: the branch for a creature with no controller (0x006B6B1D, [`super::no_capsule_move`]). Not ported: the placement
/// by `CCObject::SetPosition` when the controller's slot 0x18 answers false (0x006B68B8) and the debug byte 0x00C353B5
/// (0x006B689E).
/// The slot's one-argument byte getter in the wrapper is `GetCollision` (0x00837D20, the byte +0xF that the constructor
/// 0x00837D60 sets to 1 and `Move` 0x00838240 tests before it moves); no creature function read writes it through
/// `SetCollision` (0x00837D00), so the capsule is always stepped.
pub fn displacement(feet: Vec3, to: Vec2, ground_normal: Vec3, slide: &mut Slide, dt: f32) -> Vec3 {
    let mut way = Vec3::new(to.x - feet.x, to.y - feet.y, FALL);
    if ground_normal.z < SLOPE_LIMIT {
        slide.0 += dt * SLIDE_GROWTH;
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
        let share = 1.0 - dt * SLIDE_DECAY;
        // `f32::clamp` keeps a share that is not a number, as the exe's two compares do.
        slide.0 *= share.clamp(SLIDE_KEPT_LEAST, SLIDE_KEPT_MOST);
    }
    way
}

/// The feet's z a move starts from: `z`, or for a move with nothing level (a turn in place) the walkable `floor` over
/// the feet, where that is higher than the skin holds the capsule from ([`SKIN`]) and no higher than the step a walking
/// capsule is raised by ([`STEP_OFFSET`]).
///
/// INTENTIONAL IMPROVEMENT OVER VANILLA (#638, documented in `docs/DIFFERENCES.md` — do not revert for vanilla
/// parity): the exe starts every move at the creature's own z, and PhysX raises the capsule only for a move with a
/// level part and sweeps down through a box it starts inside, so a creature placed a little under its floor falls
/// through it where its first move is a turn.
pub fn start_height(z: f32, way: Vec3, floor: impl FnOnce() -> f32) -> f32 {
    if way.x != 0.0 || way.y != 0.0 {
        return z;
    }
    let floor = floor();
    if (SKIN..=STEP_OFFSET).contains(&(floor - z)) {
        floor
    } else {
        z
    }
}

/// How far from a step's target another creature can be and still be met by the controller's sweep (its fall is
/// straight down): the most a frame's slide adds (20 m/s for a frame of a tenth of a second), two of the widest
/// capsules (a bronto's 0.9 m) and the skin, with room to spare.
pub const OBSTACLE_REACH: f32 = 6.0;

/// The other creatures' controllers a walker's moves meet (PhysX's `Controller::move` takes every other controller its
/// filter keeps; the game's keeps those whose interaction flag is not EXCLUDE, DAOLib dev/PATHFINDING.md, "The
/// controller's descriptor and its move"): the creatures of its area, at their places this frame, with their capsules.
/// A creature's flag is INCLUDE while its `+0x778` count is above 0 and its `+0x1AC` byte is set
/// (`ApplyControllerInteraction` 0x0069EB60; the count starts at 1, 0x006BA3A4), else EXCLUDE. The `+0x1AC` byte is the
/// visible byte `CCObject::SetVisible` (vfunction 80, 0x0069A950) writes at 0x0069A985
/// ([`crate::world::objects::scene::Scene::shown`]), which `SetActive` 0x00698CD0 sets through it, not the active flag;
/// and nothing reads health here: a dead creature is EXCLUDEd by the count's drop to 0 (`DisableControllerCollision`
/// 0x006A0DF0, from the animation event 0x23 in `OnAnimationEvent` 0x006C0BF0, [`super::disable_controller_collision`]), which
/// its death clip reaches. The count's other changes (sub-actions 37 and 51, the CCCreature vfunctions 29 and 30,
/// SetObjectProperty and 0x0069EBB0's other callers; DAOLib dev/PATHFINDING.md, "The controller's descriptor and its
/// move") are not modelled; nor are the two sub-actions that take the count down while they play
/// (`AdjustControllerInteractionCount` 0x006A0E30, read from `PlayAnimation` 0x007A4390 at 0x007A462F/0x007A467E when
/// its flag 5 is set, and from `ExecuteEffect` 0x007AAC10 at 0x007AAFEB, 0x007AB2B7 and 0x007AB7AE for an effect's
/// animation with its flag set: the creature then blocks no other controller until the animation ends). The rule
/// itself, that each controller whose flag is not EXCLUDE is an obstacle of every other's sweep and no other test (no
/// group, no team), is `Controller::move` 0x10005FC0's in nxcharacter.dll (DAOLib dev/PATHFINDING.md), read. The
/// creatures farther than [`OBSTACLE_REACH`] from the step's target are left out: the sweep cannot reach them. Only a
/// creature that has a controller is one of them ([`placement::controller_stands`]): a ghost, a creature playing dead,
/// one whose script turned its physics off, an inactive one and a corpse after its DEATH have none.
pub fn obstacles(
    world: &World,
    tables: &dyn Data,
    object: u32,
    positions: &HashMap<u32, Vec3>,
    toward: Vec2,
) -> Vec<(Vec3, placement::Controller)> {
    let Some(area) = world.place(object).map(|o| o.area) else {
        return Vec::new();
    };
    // The area's scene's creatures as the frame's rebuild found them (perception.rs's `SceneCreatures`), not a walk
    // over the world: `Controller::move` meets the controllers of the mover's own scene.
    world
        .scene_creatures()
        .of(area)
        .iter()
        .copied()
        .filter(|&id| id != object)
        .filter_map(|id| {
            let entity = world.ecs().get_entity(world.entity_of(id)?).ok()?;
            let place = entity.get::<Place>()?;
            if place.area != area {
                return None;
            }
            let feet = positions.get(&id).copied().unwrap_or(place.position);
            let within_reach = (feet.x - toward.x).hypot(feet.y - toward.y) <= OBSTACLE_REACH;
            if !within_reach {
                return None;
            }
            let c = entity.get::<CreatureData>()?;
            // The controller's flag as last applied (ApplyControllerInteraction 0x0069EB60), not the creature's state
            // now: an EXCLUDEd controller (a count with a low byte of 0, or hidden when applied) is met by no sweep.
            if !capsule_included_with(&c.controller, || {
                entity.get::<ModelState>().is_some_and(|m| m.scene.shown())
            }) {
                return None;
            }
            // A creature with no physics controller has no capsule for a sweep to meet, whatever its count
            // (`CreatePhysicsController` 0x006B1ED0 builds none, `SetGhost` 0x006BBFC0 and DEATH destroy it).
            if !placement::controller_stands(world, tables, id) {
                return None;
            }
            Some((feet, placement::controller_of(world, tables, id)))
        })
        .collect()
}
