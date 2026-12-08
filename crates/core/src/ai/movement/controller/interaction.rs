use crate::world::World;
use crate::world::creature::records::Controller;
use crate::world::game::Data;
use crate::world::state::object::model_state::ModelState;

/// `CCCreature::ApplyControllerInteraction` (0x0069EB60): INCLUDE where the byte argument is not 0 (0x0069EB6E) and the
/// visible byte (+0x1AC, 0x0069EB77) is set, else EXCLUDE; stored as the controller's flag
/// ([`Controller::included`](crate::world::creature::records::Controller::included)). The exe writes it into the
/// NxController only when the function runs (from `SetControllerInteractionCount` 0x0069EBB0,
/// `AdjustControllerInteractionCount` 0x006A0E30 and `RefreshControllerInteraction` 0x0069EBD0, which `SetVisible`
/// 0x006AA890 calls at 0x006AA8DD and the controller's creation at 0x006B21A4), so a later change of the visible byte
/// does not move it until the next call. The argument is the caller's: `SetControllerInteractionCount` passes the
/// count's low byte, `RefreshControllerInteraction` and `AdjustControllerInteractionCount` whether the count is
/// above 0.
pub fn apply_controller_interaction(world: &mut World, creature: u32, argument: u8) {
    let shown = world.model_state(creature).is_some_and(|m| m.scene.shown());
    if let Some(c) = world.creature_mut(creature) {
        apply_capsule_interaction(&mut c.controller, shown, argument);
    }
}

/// Apply the interaction flag to the creature's capsule record using its model's current visibility.
pub fn apply_capsule_interaction(controller: &mut Controller, shown: bool, argument: u8) {
    controller.included = Some(argument != 0 && shown);
}

/// `CCCreature::SetControllerInteractionCount` (0x0069EBB0): the count's low byte written (+0x778, `MOVZX EDX, AL` at
/// 0x0069EBB4) and passed on to [`apply_controller_interaction`].
pub fn set_controller_interaction_count(world: &mut World, creature: u32, count: i32) {
    let shown = world.model_state(creature).is_some_and(|m| m.scene.shown());
    if let Some(o) = world.creature_mut(creature) {
        set_capsule_interaction_count(&mut o.controller, shown, count);
    }
}

/// Set the capsule's interaction count and apply its low byte to collision inclusion.
pub fn set_capsule_interaction_count(controller: &mut Controller, shown: bool, count: i32) {
    let low = count as u8;
    controller.interaction_count = i32::from(low);
    apply_capsule_interaction(controller, shown, low);
}

/// `CCCreature::RefreshControllerInteraction` (0x0069EBD0): [`apply_controller_interaction`] with whether the count is
/// above 0 (`SETG` at 0x0069EBD7).
pub fn refresh_controller_interaction(world: &mut World, creature: u32) {
    if world.get(creature).is_none() {
        return;
    }
    let above = interaction_count(world, creature) > 0;
    apply_controller_interaction(world, creature, u8::from(above));
}

/// The creature's interaction count (+0x778,
/// [`Controller::interaction_count`](crate::world::creature::records::Controller::interaction_count)); 0 for an object
/// of another class, which has no controller to include.
pub fn interaction_count(world: &World, creature: u32) -> i32 {
    world.creature(creature).map_or(0, |c| c.controller.interaction_count)
}

/// The capsule's last applied inclusion flag, or its initial value based on its count and visibility.
pub fn capsule_included(controller: &Controller, model: Option<&ModelState>) -> bool {
    capsule_included_with(controller, || model.is_some_and(|m| m.scene.shown()))
}

pub(super) fn capsule_included_with(controller: &Controller, shown: impl FnOnce() -> bool) -> bool {
    controller
        .included
        .unwrap_or_else(|| controller.interaction_count > 0 && shown())
}

/// Whether the creature's capsule participates in other creatures' sweeps.
pub fn controller_included(world: &World, creature: u32) -> bool {
    world.creature(creature).is_some_and(|c| {
        capsule_included_with(&c.controller, || {
            world.model_state(creature).is_some_and(|m| m.scene.shown())
        })
    })
}

/// `CCCreature::DisableControllerCollision` (0x006A0DF0), from the animation event 0x23 (`OnAnimationEvent` 0x006C0BF0,
/// a death clip's) and from the `Fly` sub-action: `SetControllerInteractionCount(this, 0)` (0x0069EBB0: the count to 0,
/// the controller EXCLUDEd from every other's sweep,
/// [`Controller::interaction_count`](crate::world::creature::records::Controller::interaction_count)) and the manual
/// placement flag set (0x006A0E07, [`Placement::manual`](crate::world::state::object::Placement::manual)). Before them
/// the animation base's (+0x154) byte +0xEA is set to 1 (0x006A0DFB): the root motion's no-clip byte (+0x6A), which
/// `IsRootMotionLunging` (0x006A3CB0) reads ([`crate::ai::movement::root_motion::RootMotion::is_lunging`]). Nothing for
/// an object that is no creature.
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

/// `CCCreature::EnableControllerCollision` (0x006A0E10), from the animation event 0x24 (36, a flight clip's impact,
/// which `CSSubActionHandler::Fly` 0x007A2B60 reads the time of at 0x007A2F9D: case 0x24 of
/// `CCCreature::OnAnimationEvent` 0x006C0BF0, switched on the id less one at 0x006C0C29, whose byte table at 0x006C0DB0
/// sends it to the CALL at 0x006C0CCF) and from `Commands::FlyEnd` (0x00747330): `SetControllerInteractionCount(this,
/// 1)` (0x0069EBB0 at 0x006A0E15: the count to 1, whatever it was) and the creature's slot +0x178 (`EndManualPlacement`
/// 0x006BA870, the JMP at 0x006A0E25), which gives back what [`disable_controller_collision`] took. The function is a
/// CCCreature's: nothing for an object that is no creature.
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
