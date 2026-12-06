//! A creature's character controller (#72): the capsule the engine walks each creature by, what it asks of each frame's
//! move, and what the move leaves.
//!
//! **What DAOrigins.exe asks of it** \[C\]: the capsule is made by `CCCreature::CreatePhysicsController` 0x006B1ED0 through
//! `Physics::PhysicsScene::CreateController` 0x00821B40 (slope limit 0.5000017, skin 0.1 m, step 0.5 m, z up,
//! constrained climbing; other creatures met while their interaction is on, [`obstacles`]), and moved each frame by
//! 0x006B6880 ([`displacement`], then the controller's move); 0x006B2220 reads its place back into the creature.
//!
//! Here too what decides whether it is met: the interaction count and flag (`ApplyControllerInteraction` 0x0069EB60 and
//! its callers), the collision turned off and on by the death and flight clips' events, the plain placement of a creature
//! without its capsule, and the move of one with no controller ([`no_capsule_move`]).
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
use crate::world::World;
use crate::world::game::Data;
use crate::world::placement;
use crate::world::state::object::ObjectType;
use std::collections::HashMap;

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
/// Not here: the branch for a creature with no controller (0x006B6B1D, [`no_capsule_move`]). Not ported: the placement
/// by `CCObject::SetPosition` when the controller's slot 0x18 answers false (0x006B68B8) and the debug byte 0x00C353B5
/// (0x006B689E).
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

/// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the byte argument is not 0 (0x0069EB6E) and the visible
/// byte (+0x1AC, 0x0069EB77) is set, else EXCLUDE; stored as the controller's flag ([`Controller::included`](crate::world::creature::records::Controller::included)). The exe writes it
/// into the NxController only when the function runs (from `SetControllerInteractionCount` 0x0069EBB0,
/// `AdjustControllerInteractionCount` 0x006A0E30 and `RefreshControllerInteraction` 0x0069EBD0, which `SetVisible` 0x006AA890 calls
/// at 0x006AA8DD and the controller's creation at 0x006B21A4), so a later change of the visible byte does not move it until the
/// next call. The argument is the caller's:
/// `SetControllerInteractionCount` passes the count's low byte, `RefreshControllerInteraction` and
/// `AdjustControllerInteractionCount` whether the count is above 0.
pub fn apply_controller_interaction(world: &mut World, creature: u32, argument: u8) {
    let shown = world.model_state(creature).is_some_and(|m| m.scene.shown());
    if let Some(c) = world.creature_mut(creature) {
        c.controller.included = Some(argument != 0 && shown);
    }
}

/// `CCCreature::SetControllerInteractionCount` (0x0069EBB0): the count's low byte written (+0x778, `MOVZX EDX, AL` at 0x0069EBB4)
/// and passed on to [`apply_controller_interaction`].
pub fn set_controller_interaction_count(world: &mut World, creature: u32, count: i32) {
    let low = count as u8;
    if let Some(o) = world.creature_mut(creature) {
        o.controller.interaction_count = i32::from(low);
    }
    apply_controller_interaction(world, creature, low);
}

/// `CCCreature::RefreshControllerInteraction` (0x0069EBD0): [`apply_controller_interaction`] with whether the count is above 0
/// (`SETG` at 0x0069EBD7).
pub fn refresh_controller_interaction(world: &mut World, creature: u32) {
    if world.get(creature).is_none() {
        return;
    }
    let above = interaction_count(world, creature) > 0;
    apply_controller_interaction(world, creature, u8::from(above));
}

/// The creature's interaction count (+0x778, [`Controller::interaction_count`](crate::world::creature::records::Controller::interaction_count)); 0
/// for an object of another class, which has no controller to include.
pub fn interaction_count(world: &World, creature: u32) -> i32 {
    world.creature(creature).map_or(0, |c| c.controller.interaction_count)
}

/// What the controller's creation applies (`RefreshControllerInteraction` 0x0069EBD0 at 0x006B21A4): the count above 0 and the
/// creature shown (+0x1AC, 0x0069EB77).
fn controller_included_now(world: &World, creature: u32) -> bool {
    interaction_count(world, creature) > 0 && world.model_state(creature).is_some_and(|m| m.scene.shown())
}

/// The controller's flag as last applied ([`Controller::included`](crate::world::creature::records::Controller::included)), or, before any call, what the controller's creation
/// applies (`RefreshControllerInteraction` at 0x006B21A4).
/// An object of another class has no controller: not included.
pub fn controller_included(world: &World, creature: u32) -> bool {
    let Some(c) = world.creature(creature) else {
        return false;
    };
    c.controller
        .included
        .unwrap_or_else(|| controller_included_now(world, creature))
}

impl World {
    /// `CCCreature::EndManualPlacement` (0x006BA870, the creature's slot +0x178): where +0x420 is set it is cleared and the creature
    /// snapped to the ground inside the call (`SnapToGround(this, 0)`, 0x006B1790): put on the ground under it where that is
    /// elsewhere ([`placement::snap_placement`], over `tables`' walk grid). Nothing where +0x420 is clear.
    pub fn end_manual_placement(&mut self, tables: &dyn Data, creature: u32) {
        let Some(o) = self.place_mut(creature) else { return };
        if !std::mem::take(&mut o.placement.manual) {
            return;
        }
        let at = o.position;
        let snapped = placement::snap_placement(self, tables, creature, at);
        if snapped != at {
            if let Some(o) = self.place_mut(creature) {
                o.position = snapped;
            }
            self.after_set_location(creature);
        }
    }
}

/// `CCCreature::DisableControllerCollision` (0x006A0DF0), from the animation event 0x23 (`OnAnimationEvent` 0x006C0BF0, a death
/// clip's) and from the `Fly` sub-action: `SetControllerInteractionCount(this, 0)` (0x0069EBB0: the count to 0, the controller
/// EXCLUDEd from every other's sweep, [`Controller::interaction_count`](crate::world::creature::records::Controller::interaction_count)) and the manual placement flag set (0x006A0E07, [`Placement::manual`](crate::world::state::object::Placement::manual)).
/// Before them the animation base's (+0x154) byte +0xEA is set to 1 (0x006A0DFB): the root motion's no-clip byte
/// (+0x6A), which `IsRootMotionLunging` (0x006A3CB0) reads ([`crate::ai::movement::root_motion::RootMotion::is_lunging`]). Nothing for an object
/// that is no creature.
pub fn disable_controller_collision(world: &mut World, creature: u32) {
    let Some(_) = world.get(creature) else {
        return;
    };
    let Some(c) = world.creature_mut(creature) else {
        return;
    };
    c.root_motion.run_without_clip();
    if let Some(at) = world.place_mut(creature) {
        at.placement.manual = true;
    }
    set_controller_interaction_count(world, creature, 0);
}

/// `CCCreature::EnableControllerCollision` (0x006A0E10), from the animation event 0x24 (36, a flight clip's impact, which
/// `CSSubActionHandler::Fly` 0x007A2B60 reads the time of at 0x007A2F9D: case 0x24 of `CCCreature::OnAnimationEvent`
/// 0x006C0BF0, switched on the id less one at 0x006C0C29, whose byte table at 0x006C0DB0 sends it to the CALL at
/// 0x006C0CCF) and from `Commands::FlyEnd` (0x00747330): `SetControllerInteractionCount(this, 1)` (0x0069EBB0 at 0x006A0E15: the count to 1, whatever
/// it was) and the creature's slot +0x178 (`EndManualPlacement` 0x006BA870, the JMP at 0x006A0E25), which gives back what
/// [`disable_controller_collision`] took. The function is a CCCreature's: nothing for an object that is no creature.
pub fn enable_controller_collision(world: &mut World, tables: &dyn Data, creature: u32) {
    if world
        .get(creature)
        .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
    {
        return;
    }
    set_controller_interaction_count(world, creature, 1);
    world.end_manual_placement(tables, creature);
}

/// Whether a dead creature's root motion places it plainly, by `CCObject::SetPosition`
/// ([`plain_placement`](super::plain_placement)), instead of stepping a capsule: its manual placement flag is set
/// ([`Placement::manual`](crate::world::state::object::Placement::manual), +0x420, by
/// [`disable_controller_collision`]), or it has no capsule. `CreatePhysicsController` (0x006B1ED0) builds one unless
/// the creature is not active (slot 0x6C, 0x006B1F11), is dead with a `DecayBehaviour` other than 2 (`IsDead` slot
/// 0x1D0 at 0x006B1F29, `CMP EAX, 2` at 0x006B1F36 keeping the refusal), holds `SimulateDeath` (0x006B1F49), has script
/// local int 11 set (0x006B1F5F, 0x006B1F6E), has no area (0x006B1F94) or has its ghost byte +0xC90 set (0x006B1FBE,
/// the `ghost` state). `placement::has_controller` is that test, and a creature without a capsule is moved by
/// `UpdateController` (0x006B6880) through `CCObject::SetPosition`. A creature that is not dead is never placed plainly
/// here.
pub fn plain_placed(world: &World, tables: &dyn Data, creature: u32) -> bool {
    // `ApplyRootMotion` (0x006A3150) tests +0x420 alone (CMP byte ptr [ESI + 0x420], 0 at 0x006A3492, the JNZ at 0x006A349D to the
    // plain `SetPosition`): a creature that is not dead too, a deathblow's attacker (`DeathblowStart` sets it, 0x007463D9) among them.
    if world.place(creature).is_some_and(|o| o.placement.manual) {
        return true;
    }
    if !world.creature_dead(creature) {
        return false;
    }
    !placement::has_controller(world, tables, creature)
}

/// `CCCreature::UpdateController` (0x006B6880)'s last branch (`CCCreature.cpp`, the move after the controller's tests), for
/// a creature with no physics controller (a ghost, one playing dead, one whose script turned its physics off, a corpse
/// after its DEATH: [`placement::controller_stands`]) that is in an area: the creature is moved toward `target` only where
/// `CCArea::WalkLine` (0x00685920) from its place (+0x120, the rules' [`Place`](crate::world::state::object::place::Place))
/// answers 1, asked with its appearance's radius (`CAppearance` +0x60, the personal space) and its `GetHeight(0)` as the
/// lift (0x006B6B55 `push 0`, the collision out; 0x006B6B5A `push 0` and the `call eax` at 0x006B6B69, slot 0x1B0
/// `GetHeight`, its answer stored as the fourth argument; `call 0x685920` at 0x006B6B8E), WalkLine handing that height to
/// each `WalkSegment` (0x00685790) as the segments' lift while the climb is the area grid's clearance
/// ([`World::grid_clearance`]). Where it answers 1, the target is put on the ground (`SnapToGround(float*)` 0x006A5DE0:
/// GroundHeight under it asked from the creature's own z) and the creature set there (`CCObject::SetPosition`, unforced:
/// [`World::move_place`]): no capsule, so no wall slide and no other creature stops it. The answer is the creature's place
/// after the branch, its own where the line is refused; none for a creature that has its controller or is in no area,
/// which this branch does not move. The test at 0x006B6B1D is of the creature's appearance (+0x7B0), which every
/// creature has.
///
/// Left: `SnapToGround(float*)`'s far-ground guard (a ground more than the creature's height from the one cached under
/// it is taken only where a ray from the creature reaches it, else the cached ground's height stays).
pub fn no_capsule_move(
    world: &mut World,
    tables: &dyn Data,
    scene: &dyn crate::ai::pathfinding::placement::Scene,
    creature: u32,
    target: Vec3,
) -> Option<Vec3> {
    let o = world.get(creature)?;
    let model = world.model_state(creature)?;
    let area = world.area(creature)?;
    if o.kind != ObjectType::Creature || placement::controller_stands(world, tables, creature) {
        return None;
    }
    let from = world.place(creature)?.position;
    let radius = crate::game::combat::attack::reach::per_space_of(tables, model.appearance);
    let lift = crate::world::objects::get_height(world, tables, creature, true);
    if !scene.walk_line(from, target, radius, lift, world.grid_clearance(area)) {
        return Some(from);
    }
    // SnapToGround(float*) (0x006A5DE0): the target's z made the creature's, then GroundHeight there.
    let placed = Vec3::new(
        target.x,
        target.y,
        scene.ground_height(Vec3::new(target.x, target.y, from.z)),
    );
    world.move_place(creature, Some(placed), None);
    Some(placed)
}

/// How far from a step's target another creature can be and still be met by the controller's sweep (its fall is
/// straight down): the most a frame's slide adds (20 m/s for a frame of a tenth of a second), two of the widest capsules
/// (a bronto's 0.9 m) and the skin, with room to spare.
const OBSTACLE_REACH: f32 = 6.0;

/// The other creatures' controllers a walker's moves meet (PhysX's `Controller::move` takes every other controller its
/// filter keeps; the game's keeps those whose interaction flag is not EXCLUDE, DAOLib dev/PATHFINDING.md, "The
/// controller's descriptor and its move"): the creatures of its area, at their places this frame, with
/// their capsules. A creature's flag is INCLUDE while its `+0x778` count is above 0 and its `+0x1AC` byte is set
/// (`ApplyControllerInteraction` 0x0069EB60; the count starts at 1, 0x006BA3A4), else EXCLUDE. The `+0x1AC` byte is the
/// visible byte `CCObject::SetVisible` (vfunction 80, 0x0069A950) writes at 0x0069A985 ([`crate::world::objects::scene::Scene::shown`]),
/// which `SetActive` 0x00698CD0 sets through it, not the active flag; and nothing reads health here: a dead creature is
/// EXCLUDEd by the count's drop to 0 (`DisableControllerCollision` 0x006A0DF0, from the animation event 0x23 in
/// `OnAnimationEvent` 0x006C0BF0, [`disable_controller_collision`]), which its death clip reaches. The count's other changes (sub-actions 37 and
/// 51, the CCCreature vfunctions 29 and 30, SetObjectProperty and 0x0069EBB0's other callers; DAOLib dev/PATHFINDING.md,
/// "The controller's descriptor and its move") are not modelled; nor are the two sub-actions that take the count down while
/// they play (`AdjustControllerInteractionCount` 0x006A0E30, read from `PlayAnimation` 0x007A4390 at 0x007A462F/0x007A467E when
/// its flag 5 is set, and from `ExecuteEffect` 0x007AAC10 at 0x007AAFEB, 0x007AB2B7 and 0x007AB7AE for an effect's animation
/// with its flag set: the creature then blocks no other controller until the animation ends). The rule itself, that each
/// controller whose flag is not EXCLUDE is an obstacle of every other's sweep and no other test (no group, no team), is
/// `Controller::move` 0x10005FC0's in nxcharacter.dll (DAOLib dev/PATHFINDING.md), read. The creatures farther than
/// [`OBSTACLE_REACH`] from the step's target are left out: the sweep cannot reach them. Only a creature that has a
/// controller is one of them ([`placement::controller_stands`]): a ghost, a creature playing dead, one whose script
/// turned its physics off, an inactive one and a corpse after its DEATH have none.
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
    // The area's scene's creatures as the frame's rebuild found them (perception.rs's `SceneCreatures`), not a walk over the
    // world: `Controller::move` meets the controllers of the mover's own scene.
    world
        .scene_creatures
        .of(area)
        .iter()
        .copied()
        .filter(|&id| id != object)
        .filter_map(|id| {
            let o = world.get(id)?;
            let place = world.place(id)?;
            // The controller's flag as last applied (ApplyControllerInteraction 0x0069EB60), not the creature's state now: an
            // EXCLUDEd controller (a count with a low byte of 0, or hidden when applied) is met by no sweep.
            if o.kind != ObjectType::Creature || place.area != area || !controller_included(world, id) {
                return None;
            }
            // A creature with no physics controller has no capsule for a sweep to meet, whatever its count
            // (`CreatePhysicsController` 0x006B1ED0 builds none, `SetGhost` 0x006BBFC0 and DEATH destroy it).
            if !placement::controller_stands(world, tables, id) {
                return None;
            }
            let feet = positions.get(&id).copied().unwrap_or(place.position);
            ((feet.x - toward.x).hypot(feet.y - toward.y) <= OBSTACLE_REACH)
                .then(|| (feet, placement::controller_of(world, tables, id)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::ai::movement::{
        apply_controller_interaction, controller_included, disable_controller_collision, enable_controller_collision,
        obstacles, plain_placed, refresh_controller_interaction, set_controller_interaction_count,
    };
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::test_support::{GROUNDED, creature, snapped, world};
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;

    /// `Controller::move` (0x10005FC0) meets the controllers of the mover's own scene: the area's creatures (`SceneCreatures`,
    /// kept by the frame's rebuild and joined by a creature made since), and no other object of the world.
    #[test]
    fn obstacles_are_the_scenes_creatures() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let met = |w: &mut crate::world::World| {
            let f = crate::scripting::delivery::functions(w);
            obstacles(
                f.game.world,
                f.game.tables(),
                walker,
                &HashMap::new(),
                Vec2::new(1.0, 0.0),
            )
            .iter()
            .map(|(at, _)| *at)
            .collect::<Vec<_>>()
        };
        // A creature made in the area is in its scene at once, before any rebuild.
        creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        assert!(met(&mut w).contains(&Vec3::new(1.0, 0.0, 0.0)));
        // A placeable beside it is no creature of the scene.
        /// Fixture: where the placeable stands, within the walker's reach.
        const PLACEABLE_AT: Vec3 = Vec3::new(1.5, 0.0, 0.0);
        w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            PLACEABLE_AT,
        );
        crate::world::area::creature_tree::rebuild_creature_trees(&mut w, &|_, _, _| true, &|_, _| {
            crate::world::rooms::RoomMask::ALL
        });
        let after = met(&mut w);
        assert!(after.contains(&Vec3::new(1.0, 0.0, 0.0)));
        assert!(!after.contains(&PLACEABLE_AT));
    }

    /// The death clip's event 0x23 (and `Fly`) set the interaction count to 0 (0x0069EBB0: the controller is EXCLUDEd) and the
    /// manual placement flag (0x006A0E07): the creature is no obstacle in another's sweep, and is placed plainly.
    #[test]
    fn disable_controller_collision_0x006a0df0_takes_the_creature_out_of_the_others_sweeps() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let blocking = |w: &mut crate::world::World| {
            crate::world::area::creature_tree::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
                crate::world::rooms::RoomMask::ALL
            });
            let f = crate::scripting::delivery::functions(w);
            obstacles(
                f.game.world,
                f.game.tables(),
                walker,
                &HashMap::new(),
                Vec2::new(1.0, 0.0),
            )
            .len()
        };
        crate::test_support::set_health(&mut w, other, 10.0);
        // The world's own hero is not active here, so it has no controller: the other creature alone is met.
        let before = blocking(&mut w);
        assert_eq!(before, 1);
        assert!(!w.place(other).unwrap().placement.manual);
        disable_controller_collision(&mut w, other);
        assert_eq!(w.creature_data(other).controller.interaction_count, 0);
        assert_eq!(i32::from(w.place(other).unwrap().placement.manual), 1);
        assert_eq!(blocking(&mut w), before - 1);
        // A placeable has no controller: nothing is set.
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
        disable_controller_collision(&mut w, door);
        assert!(!w.place(door).unwrap().placement.manual);
    }

    /// The function is a CCCreature's (its callers, `OnAnimationEvent` 0x006C0BF0 and `Fly` 0x007A2B60, pass one): an object
    /// that is no creature keeps its state, with no no-clip byte, no count and no manual placement.
    #[test]
    fn disable_controller_collision_0x006a0df0_does_nothing_for_an_object_that_is_no_creature() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
        disable_controller_collision(&mut w, door);
        let place = w.place(door).unwrap();
        assert!(w.creature(door).is_none());
        assert!(!place.placement.manual);
    }

    /// 0x006A0DFB: the animation base's +0xEA, the root motion's no-clip byte `IsRootMotionLunging` (0x006A3CB0) reads, set to 1.
    #[test]
    fn disable_controller_collision_0x006a0df0_sets_the_root_motions_no_clip_byte() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(!w.creature_data(c).root_motion.is_lunging());
        disable_controller_collision(&mut w, c);
        assert!(w.creature_data(c).root_motion.is_lunging());
    }

    /// 0x006A0E07: the manual placement byte (+0x420) set to 1, so `ApplyRootMotion` places the creature plainly.
    #[test]
    fn disable_controller_collision_0x006a0df0_sets_manual_placement() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::set_health(&mut w, c, 10.0);
        disable_controller_collision(&mut w, c);
        assert_eq!(i32::from(w.place(c).unwrap().placement.manual), 1);
        assert!(
            plain_placed(&w, &crate::game::NoTables, c),
            "+0x420 alone places it plainly, alive or not"
        );
    }

    /// `SetControllerInteractionCount(0)` (CALL at 0x006A0E02) sets the count, not a decrement: a count of 2 goes to 0 and the
    /// controller is EXCLUDEd.
    #[test]
    fn disable_controller_collision_0x006a0df0_sets_the_count_to_zero_whatever_it_was() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_controller_interaction_count(&mut w, c, 2);
        assert!(controller_included(&w, c));
        disable_controller_collision(&mut w, c);
        assert_eq!(w.creature_data(c).controller.interaction_count, 0);
        assert!(!controller_included(&w, c));
    }

    /// `CCCreature::OnAnimationEvent` 0x006C0BF0, case 0x24 (CALL 0x006A0E10 at 0x006C0CCF): `SetControllerInteractionCount(1)`
    /// (0x006A0E15) puts the count at exactly 1, from 0 as from 2, and the controller is INCLUDEd again.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_sets_the_count_to_one_whatever_it_was() {
        for before in [0, 2] {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            set_controller_interaction_count(&mut w, c, before);
            enable_controller_collision(&mut w, &crate::game::NoTables, c);
            assert_eq!(w.creature_data(c).controller.interaction_count, 1, "{before}");
            assert!(controller_included(&w, c), "{before}");
        }
    }

    /// Case 0x24 after case 0x23: the JMP to slot +0x178 (0x006A0E25, `EndManualPlacement` 0x006BA870) clears the manual
    /// placement `DisableControllerCollision` set and snaps the creature to the ground inside the call (`SnapToGround(0)`
    /// 0x006B1790, called by 0x006BA870 itself).
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_ends_the_manual_placement_of_case_0x23() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        disable_controller_collision(&mut w, c);
        assert_eq!(i32::from(w.place(c).unwrap().placement.manual), 1);
        enable_controller_collision(&mut w, &GROUNDED, c);
        assert!(!w.place(c).unwrap().placement.manual);
        assert_eq!(w.creature_data(c).controller.interaction_count, 1);
        assert!(snapped(&w, c), "on the ground when the call returns");
        // A second event finds +0x420 clear: no second snap.
        w.place_mut(c).unwrap().position = Vec3::ZERO;
        enable_controller_collision(&mut w, &GROUNDED, c);
        assert!(!snapped(&w, c), "no second snap");
    }

    /// Case 0x24 on a creature with no manual placement: the count goes to 1 and `EndManualPlacement` (0x006BA870), which
    /// acts only where +0x420 is set, snaps nothing.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_snaps_nothing_without_a_manual_placement() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_controller_interaction_count(&mut w, c, 0);
        enable_controller_collision(&mut w, &GROUNDED, c);
        assert_eq!(w.creature_data(c).controller.interaction_count, 1);
        assert!(!snapped(&w, c));
    }

    /// The handler is a CCCreature's (`MOV ESI, ECX` at 0x006C0C16, the CALL at 0x006C0CCF on it): an object that is no creature
    /// keeps its state, with no count and no manual placement written and no snap.
    #[test]
    fn on_animation_event_0x006c0bf0_case_0x24_does_nothing_for_an_object_that_is_no_creature() {
        let (mut w, area) = world();
        let door = w.add(ObjectType::Placeable, "d", "d", area, Vec3::new(2.0, 0.0, 0.0));
        w.place_mut(door).unwrap().placement.manual = true;
        enable_controller_collision(&mut w, &GROUNDED, door);
        let place = w.place(door).unwrap();
        assert!(w.creature(door).is_none());
        assert!(place.placement.manual);
        assert!(!snapped(&w, door));
    }

    /// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the count's low byte is not 0 (the byte
    /// `SetControllerInteractionCount` 0x0069EBB0 passes, tested at 0x0069EB6E) and the creature is shown (+0x1AC, 0x0069EB77),
    /// applied when the count is set and when `SetVisible` refreshes it (0x006AA8DD); each sweep reads the flag so applied.
    #[test]
    fn apply_controller_interaction_0x0069eb60_takes_the_counts_low_byte_and_the_shown_byte_when_applied() {
        /// Fixture: a count whose low byte is 0.
        const LOW_BYTE_ZERO: i32 = 0x100;
        /// Fixture: a count below 0, whose low byte is 0xFF.
        const NEGATIVE: i32 = -1;
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let meets_other = |w: &mut crate::world::World| {
            let f = crate::scripting::delivery::functions(w);
            let at = f.game.world.place(other).unwrap().position;
            obstacles(
                f.game.world,
                f.game.tables(),
                walker,
                &HashMap::new(),
                Vec2::new(1.0, 0.0),
            )
            .iter()
            .any(|(feet, _)| *feet == at)
        };
        assert!(meets_other(&mut w));
        set_controller_interaction_count(&mut w, other, LOW_BYTE_ZERO);
        assert!(!meets_other(&mut w));
        set_controller_interaction_count(&mut w, other, NEGATIVE);
        assert!(meets_other(&mut w));
        // Hidden through SetVisible, the flag is applied again: EXCLUDE; shown again, INCLUDE.
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            other,
            false,
            0.0,
            0.0,
        );
        assert!(!meets_other(&mut w));
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            other,
            true,
            0.0,
            0.0,
        );
        assert!(meets_other(&mut w));
    }

    /// While a creature has no physics controller (a ghost, an inactive creature, a corpse whose DEATH was raised), another
    /// creature's move shall not meet it; a creature that is still dying shall be met until its DEATH.
    /// [CCCreature::CreatePhysicsController 0x006B1ED0: 0x006B1F11, 0x006B1F29, 0x006B1FBE; SetGhost 0x006BBFC0;
    /// sub-action 51 0x007AAC10's DestroyPhysicsController after DEATH]
    #[test]
    fn a_creature_with_no_physics_controller_is_no_obstacle() {
        let (mut w, area) = world();
        let walker = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        crate::test_support::set_health(&mut w, other, 10.0);
        let meets_other = |w: &mut crate::world::World| {
            let f = crate::scripting::delivery::functions(w);
            let at = f.game.world.place(other).unwrap().position;
            obstacles(
                f.game.world,
                f.game.tables(),
                walker,
                &HashMap::new(),
                Vec2::new(1.0, 0.0),
            )
            .iter()
            .any(|(feet, _)| *feet == at)
        };
        assert!(meets_other(&mut w));
        // A ghost.
        w.creature_data_mut(other).controller.ghost = 1;
        assert!(!meets_other(&mut w));
        w.creature_data_mut(other).controller.ghost = 0;
        // An inactive creature.
        w.activity_mut(other).unwrap().active = false;
        assert!(!meets_other(&mut w));
        w.activity_mut(other).unwrap().active = true;
        assert!(meets_other(&mut w));
        // Dying, its DEATH not yet raised: the controller it had still stands.
        crate::test_support::set_health(&mut w, other, 0.0);
        w.deaths_mut().dying.push(crate::world::state::death_effect::Dying {
            creature: other,
            killer: walker,
            due: None,
        });
        assert!(meets_other(&mut w));
        // Its DEATH raised (the entry gone): a corpse, with no controller.
        w.deaths_mut().dying.clear();
        assert!(!meets_other(&mut w));
    }

    /// A shown creature (with its controller flag as applied, as each test below reads it).
    fn shown_creature() -> (crate::world::World, u32) {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.model_state(c).unwrap().scene.shown());
        (w, c)
    }

    fn included(w: &crate::world::World, c: u32) -> bool {
        crate::ai::movement::controller_included(w, c)
    }

    /// 0x0069EB70/0x0069EB84: a non-zero argument and the visible byte set call slot +0x2c with 0, INCLUDE.
    #[test]
    fn apply_controller_interaction_0x0069eb60_includes_a_shown_creature_given_a_non_zero_byte() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 0);
        apply_controller_interaction(&mut w, c, 1);
        assert!(included(&w, c));
        apply_controller_interaction(&mut w, c, 0);
        apply_controller_interaction(&mut w, c, 0xFF);
        assert!(included(&w, c));
    }

    /// The JZ at 0x0069EB6E: a zero argument goes to the call with 1 (0x0069EB99), EXCLUDE, the creature shown or not.
    #[test]
    fn apply_controller_interaction_0x0069eb60_excludes_on_a_zero_byte_though_shown() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 1);
        apply_controller_interaction(&mut w, c, 0);
        assert!(!included(&w, c));
    }

    /// The JZ at 0x0069EB77: the visible byte (+0x1AC) clear goes to the call with 1, EXCLUDE, whatever the argument.
    #[test]
    fn apply_controller_interaction_0x0069eb60_excludes_a_hidden_creature_whatever_the_byte() {
        let (mut w, c) = shown_creature();
        crate::world::objects::scene::set_visibility_target(&mut w, c, false);
        apply_controller_interaction(&mut w, c, 1);
        assert!(!included(&w, c));
    }

    /// `SetControllerInteractionCount` (0x0069EBB0) stores and passes the count's low byte (`MOVZX` at 0x0069EBB4), and the
    /// test at 0x0069EB69 reads that byte alone: a count of 256 is 0, EXCLUDE; -1 is 255, INCLUDE.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_applies_and_keeps_only_the_counts_low_byte() {
        let (mut w, c) = shown_creature();
        set_controller_interaction_count(&mut w, c, 256);
        assert_eq!(w.creature_data(c).controller.interaction_count, 0);
        assert!(!included(&w, c));
        set_controller_interaction_count(&mut w, c, -1);
        assert_eq!(w.creature_data(c).controller.interaction_count, 255);
        assert!(included(&w, c));
    }

    /// `SetControllerInteractionCount` (0x0069EBB0) ends in `ApplyControllerInteraction` (JMP at 0x0069EBC1): the flag is applied by
    /// the set itself, from the byte just stored.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_applies_the_flag_from_the_byte_it_stores() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 0);
        set_controller_interaction_count(&mut w, c, 2);
        assert_eq!(w.creature_data(c).controller.interaction_count, 2);
        assert!(included(&w, c));
    }

    /// A count of 0 switches the controller off (EXCLUDE) and 1 switches it on again (INCLUDE), as sub-action 53 and the
    /// interact end handler (0x007472E0) use it.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_zero_excludes_and_one_includes_again() {
        let (mut w, c) = shown_creature();
        set_controller_interaction_count(&mut w, c, 0);
        assert_eq!(w.creature_data(c).controller.interaction_count, 0);
        assert!(!included(&w, c));
        set_controller_interaction_count(&mut w, c, 1);
        assert_eq!(w.creature_data(c).controller.interaction_count, 1);
        assert!(included(&w, c));
    }

    /// A hidden creature (+0x1AC clear, 0x0069EB77) is EXCLUDEd by a count of 1, which is stored all the same.
    #[test]
    fn set_controller_interaction_count_0x0069ebb0_stores_but_excludes_a_hidden_creature() {
        let (mut w, c) = shown_creature();
        crate::world::objects::scene::set_visibility_target(&mut w, c, false);
        set_controller_interaction_count(&mut w, c, 1);
        assert_eq!(w.creature_data(c).controller.interaction_count, 1);
        assert!(!included(&w, c));
    }

    /// The flag is written only when the function runs: a later hide leaves it INCLUDE until the next call.
    #[test]
    fn apply_controller_interaction_0x0069eb60_flag_stays_until_the_next_call() {
        let (mut w, c) = shown_creature();
        apply_controller_interaction(&mut w, c, 1);
        crate::world::objects::scene::set_visibility_target(&mut w, c, false);
        assert!(included(&w, c));
        apply_controller_interaction(&mut w, c, 1);
        assert!(!included(&w, c));
    }

    /// `RefreshControllerInteraction` (0x0069EBD0) passes whether the whole count is above 0 (`SETG` at 0x0069EBD7), not its low
    /// byte: a count of -1 (written whole by `AdjustControllerInteractionCount`, 0x006A0E4D) is EXCLUDE.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_passes_the_count_above_zero() {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = -1;
        apply_controller_interaction(&mut w, c, 1);
        refresh_controller_interaction(&mut w, c);
        assert!(!included(&w, c));
        w.creature_data_mut(c).controller.interaction_count = 2;
        refresh_controller_interaction(&mut w, c);
        assert!(included(&w, c));
    }

    /// A count above 0 on a shown creature: `SETG` (0x0069EBD7) gives 1, INCLUDE.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_includes_a_shown_creature_with_a_count_above_zero() {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = 1;
        apply_controller_interaction(&mut w, c, 0);
        refresh_controller_interaction(&mut w, c);
        assert!(included(&w, c));
    }

    /// The whole dword is compared (CMP dword at 0x0069EBD0): a count of 256, whose low byte is 0, is INCLUDE; 0 is EXCLUDE.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_compares_the_whole_count_not_its_low_byte() {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = 256;
        apply_controller_interaction(&mut w, c, 0);
        refresh_controller_interaction(&mut w, c);
        assert!(included(&w, c));
        w.creature_data_mut(c).controller.interaction_count = 0;
        refresh_controller_interaction(&mut w, c);
        assert!(!included(&w, c));
    }

    /// A hidden creature (+0x1AC clear, 0x0069EB77 inside the call) is EXCLUDE whatever its count.
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_excludes_a_hidden_creature() {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = 3;
        apply_controller_interaction(&mut w, c, 1);
        crate::world::objects::scene::set_visibility_target(&mut w, c, false);
        refresh_controller_interaction(&mut w, c);
        assert!(!included(&w, c));
    }

    /// The count is read, never written (0x0069EBD0 only CMPs it).
    #[test]
    fn refresh_controller_interaction_0x0069ebd0_leaves_the_count_as_it_is() {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = -3;
        refresh_controller_interaction(&mut w, c);
        assert_eq!(w.creature_data(c).controller.interaction_count, -3);
        w.creature_data_mut(c).controller.interaction_count = 300;
        refresh_controller_interaction(&mut w, c);
        assert_eq!(w.creature_data(c).controller.interaction_count, 300);
    }

    /// `SetVisible` (0x006AA890) refreshes through it (CALL at 0x006AA8DD): a hide is EXCLUDE; a show is INCLUDE for a count above
    /// 0, and EXCLUDE still for a count of -1 (the signed compare, not the low byte 0xFF).
    #[test]
    fn set_visible_refreshes_controller_interaction_0x0069ebd0_from_the_count_as_it_stands() {
        let (mut w, c) = shown_creature();
        w.creature_data_mut(c).controller.interaction_count = 1;
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            false,
            0.0,
            0.0,
        );
        assert!(!included(&w, c));
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            true,
            0.0,
            0.0,
        );
        assert!(included(&w, c));
        w.creature_data_mut(c).controller.interaction_count = -1;
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            false,
            0.0,
            0.0,
        );
        crate::world::objects::scene::set_visible(
            &mut crate::scripting::delivery::functions(&mut w).game,
            c,
            true,
            0.0,
            0.0,
        );
        assert!(!included(&w, c));
    }

    /// `AdjustControllerInteractionCount` (0x006A0E30) writes the count whole and applies whether it is above 0, only where that
    /// changed (the JZ at 0x006A0E5D): 1 to 0 applies EXCLUDE; 0 to -1 applies nothing; back up to 1 applies INCLUDE; 1 to 2
    /// applies nothing.
    #[test]
    fn adjust_controller_interaction_count_0x006a0e30_applies_only_when_the_count_crosses_zero() {
        use crate::game::combat::deathblow::adjust_controller_interaction_count;
        let (mut w, c) = shown_creature();
        adjust_controller_interaction_count(&mut w, c, false);
        assert_eq!(w.creature_data(c).controller.interaction_count, 0);
        assert!(!included(&w, c));
        // A flag forced to INCLUDE shows whether the next adjust applies.
        apply_controller_interaction(&mut w, c, 1);
        adjust_controller_interaction_count(&mut w, c, false);
        assert_eq!(w.creature_data(c).controller.interaction_count, -1);
        assert!(included(&w, c), "0 to -1 does not cross: nothing applied");
        apply_controller_interaction(&mut w, c, 0);
        adjust_controller_interaction_count(&mut w, c, true);
        adjust_controller_interaction_count(&mut w, c, true);
        assert_eq!(w.creature_data(c).controller.interaction_count, 1);
        assert!(included(&w, c));
        apply_controller_interaction(&mut w, c, 0);
        adjust_controller_interaction_count(&mut w, c, true);
        assert!(!included(&w, c), "1 to 2 does not cross: nothing applied");
    }

    /// apr_base rows for the decay behaviour of an appearance: 2 for appearance 2, else 0.
    struct Decay;

    impl crate::world::game::Data for Decay {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn decay_behaviour(&self, appearance: i32) -> Option<i32> {
            Some(if appearance == 2 { 2 } else { 0 })
        }
    }

    /// A dead creature is placed plainly where `CreatePhysicsController` builds no capsule (0x006B1ED0: dead with a decay behaviour
    /// other than 2, `CMP EAX, 2` at 0x006B1F36) or once its event set the manual placement flag (0x006A0E02); one of decay behaviour 2
    /// keeps its capsule until then, and one alive is never placed plainly.
    #[test]
    fn plain_placed_follows_the_capsule_condition_0x006b1f36() {
        let (mut w, area) = world();
        let corpse = creature(&mut w, area, 0, Vec3::new(3.0, 0.0, 0.0));
        let kept = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        let alive = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        for c in [corpse, kept, alive] {
            crate::test_support::set_health(&mut w, c, if c == alive { 10.0 } else { 0.0 });
        }
        w.model_state_mut(kept).unwrap().appearance = 2;
        let d = Decay;
        assert!(crate::ai::movement::plain_placed(&w, &d, corpse));
        assert!(
            !crate::ai::movement::plain_placed(&w, &d, kept),
            "decay 2: the capsule stays"
        );
        assert!(!crate::ai::movement::plain_placed(&w, &d, alive));
        disable_controller_collision(&mut w, kept);
        assert!(crate::ai::movement::plain_placed(&w, &d, kept), "+0x420 set");
    }

    /// A scene whose walk line answers `clear`, writing down each line's ends, width, lift and climb, and whose ground is
    /// [`Self::BELOW`] under the point it is asked at.
    struct Line {
        clear: bool,
        lines: std::cell::RefCell<Vec<(Vec3, Vec3, f32, f32, f32)>>,
        asked: std::cell::RefCell<Vec<Vec3>>,
    }

    impl Line {
        /// Fixture: how far under the point asked the ground is met.
        const BELOW: f32 = 0.25;

        fn new(clear: bool) -> Self {
            Self {
                clear,
                lines: Default::default(),
                asked: Default::default(),
            }
        }
    }

    impl crate::ai::pathfinding::placement::Scene for Line {
        fn ground_height(&self, at: Vec3) -> f32 {
            self.asked.borrow_mut().push(at);
            at.z - Self::BELOW
        }
        fn segment_clear_except_creatures(&self, _: Vec3, _: Vec3) -> bool {
            true
        }
        fn walk_line(&self, from: Vec3, to: Vec3, radius: f32, lift: f32, clearance: f32) -> bool {
            self.lines.borrow_mut().push((from, to, radius, lift, clearance));
            self.clear
        }
        fn location_ray_clear(&self, _: &crate::world::placement::SafeProbe, _: Vec3) -> bool {
            true
        }
        fn sphere_clear(&self, _: Vec3, _: f32, _: u32) -> bool {
            true
        }
    }

    /// When a creature with no physics controller (here a ghost) is moved, the controller update shall cast the walk line
    /// from the creature's place to the target with its personal space as the width, its height as the segments' lift
    /// and the area grid's clearance as the climb (1.0 with no grid), and only where the line is clear shall it stand at
    /// the target on the ground asked from its own z; a refused line leaves it where it is, and a creature with its
    /// controller is not moved by this branch. [UpdateController 0x006B6880: 0x006B6B55-0x006B6B8E, GetHeight(0) pushed as
    /// WalkLine 0x00685920's fourth argument; GetGridClearance 0x0067C950 -> World::GetClearance 0x00A46830's 1.0f;
    /// SnapToGround 0x006A5DE0]
    #[test]
    fn a_creature_with_no_controller_walks_the_line_lifted_by_its_height() {
        use crate::ai::pathfinding::placement::WALK_SEGMENT_LIFT;
        use crate::game::NoTables;
        let (mut w, area) = world();
        /// Fixture: where the creature stands and where it is sent.
        const FROM: Vec3 = Vec3::new(1.0, 2.0, 3.0);
        const TARGET: Vec3 = Vec3::new(4.0, 2.0, 7.0);
        let c = creature(&mut w, area, 0, FROM);
        let mover = creature(&mut w, area, 0, FROM);
        for alive in [c, mover] {
            crate::test_support::set_health(&mut w, alive, 10.0);
        }
        let move_ = |w: &mut crate::world::World, c: u32, scene: &Line| {
            crate::ai::movement::no_capsule_move(w, &NoTables, scene, c, TARGET)
        };
        let scene = Line::new(true);
        assert_eq!(move_(&mut w, mover, &scene), None, "a creature with its controller");
        assert!(scene.lines.borrow().is_empty());
        w.creature_data_mut(c).controller.ghost = 1;
        let refused = Line::new(false);
        assert_eq!(move_(&mut w, c, &refused), Some(FROM), "a refused line");
        assert_eq!(w.place(c).unwrap().position, FROM);
        let height = crate::world::objects::get_height(&w, &NoTables, c, true);
        assert_ne!(
            height, WALK_SEGMENT_LIFT,
            "the fixture tells the height from RequestPath's lift"
        );
        let radius = crate::game::combat::attack::reach::per_space_of(&NoTables, w.model_state(c).unwrap().appearance);
        let expected_line = (
            FROM,
            TARGET,
            radius,
            height,
            crate::ai::pathfinding::area_grids::NO_GRID_CLEARANCE,
        );
        assert_eq!(*refused.lines.borrow(), [expected_line]);
        let placed = Vec3::new(TARGET.x, TARGET.y, FROM.z - Line::BELOW);
        assert_eq!(move_(&mut w, c, &scene), Some(placed), "a clear line");
        assert_eq!(*scene.lines.borrow(), [expected_line]);
        assert_eq!(
            *scene.asked.borrow(),
            [Vec3::new(TARGET.x, TARGET.y, FROM.z)],
            "the ground asked from its own z"
        );
        assert_eq!(w.place(c).unwrap().position, placed, "set where it went");
    }
}
