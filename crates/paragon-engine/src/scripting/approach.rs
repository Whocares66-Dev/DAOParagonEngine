//! What an approach (the walks' sub-actions 4, 14 and 15, paragon-core's `game::carry_out::step`) reads of the drawn
//! creature: its clips' travel and its trees.

use bevy::prelude::*;

/// The trees an object's animations are looked up by, from the world where its body gives none: its appearance and
/// gender, no weapon set.
pub(super) fn clip_tree_of(world: &paragon_core::world::World, object: u32) -> Option<crate::world::level::ClipTree> {
    world.get(object)?;
    Some(crate::world::level::ClipTree {
        appearance: world.model_state(object)?.appearance,
        gender: paragon_core::world::creature::appearance::gender(world.creature(object)),
    })
}

/// The stop clip's travel still to come for the creature (`MovementController::StopClipTravelLeft` 0x00A636B0, which
/// the approach's goal tests take, `ApproachGoalMoved` 0x007A50F0 and the ranged band): from its walker's state and its
/// player's ([`crate::movement::transition::stop_travel_left`]); `tree` is its body's where it has one, else the
/// world's.
pub(super) fn stop_left(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    object: u32,
    tree: Option<crate::world::level::ClipTree>,
    walker: &crate::world::level::Walker,
    performer: Option<&super::performer::Performer>,
    player: Option<&AnimationPlayer>,
) -> f32 {
    let tree = tree.or_else(|| clip_tree_of(world, object));
    crate::movement::transition::stop_clip_travel_left(
        install,
        tree.as_ref(),
        performer.is_some_and(crate::scripting::performer::Performer::in_combat),
        walker,
        player,
    )
}
