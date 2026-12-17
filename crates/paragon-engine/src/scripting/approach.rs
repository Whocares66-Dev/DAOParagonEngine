//! What an approach (the walks' sub-actions 4, 14 and 15, paragon-core's `game::carry_out::step`) reads of the drawn
//! creature: its clips' travel and its trees.

/// The trees an object's animations are looked up by, from the world where its body gives none: its appearance and
/// gender, no weapon set.
pub(super) fn clip_tree_of(world: &paragon_core::world::World, object: u32) -> Option<crate::world::level::ClipTree> {
    world.get(object)?;
    Some(crate::world::level::ClipTree {
        appearance: world.model_state(object)?.appearance,
        gender: paragon_core::world::creature::appearance::gender(world.creature(object)),
    })
}

/// The stop clip's travel still to come for the creature (core's `MovementController::stop_clip_travel_left`, which
/// the approach's goal tests take, `ApproachGoalMoved` 0x007A50F0 and the ranged band), its clips answered by its
/// performer's trees and its root motion record ([`crate::movement::transition::StopClips`]); `tree` is its body's
/// where it has one, else the world's.
pub(super) fn stop_left(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    object: u32,
    tree: Option<crate::world::level::ClipTree>,
    walker: &crate::world::level::Walker,
    performer: Option<&super::performer::Performer>,
) -> f32 {
    walker.stop_clip_travel_left(&crate::movement::transition::StopClips {
        install: Some(install),
        tree: tree.or_else(|| clip_tree_of(world, object)),
        performer,
        record: world.creature(object).map(|c| &c.root_motion),
    })
}
