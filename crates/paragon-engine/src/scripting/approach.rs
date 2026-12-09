//! An approach: the walk a command makes to where it is done from. An attack (sub-actions 4 and 15,
//! `Commands::AttackStep` 0x00742FD0) and the use of an ability (sub-actions 4, 14 and 15, 0x00743F50) run the same
//! move update (`CSSubActionHandler::MoveUpdate` 0x007A9130; DAOLib dev/TURN_BASED.md, "What ends an approach
//! otherwise"), so they share one state and step: the command's timeout, the goal it walks to, a ranged approach's
//! band, a path search under way and the standing counter. What differs is theirs: where the approach is made to (a
//! ring place, a reach, a band), the flag 1 it runs by, and what the walk plays.
//!
//! The state, its rules and the step are paragon-core's (`paragon_core::game::approach`,
//! `paragon_core::ai::move_update::walk`); this is what the step reads of the drawn creature: its clips' travel and its
//! trees.

use super::route::Area;
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::game::approach::clamp_range;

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

/// A ranged approach's goal (SetApproachGoal 0x007A6CA0 into PlainApproachGoal 0x007A31C0:
/// `paragon_core::ai::move_update::plain_goal`): the target's `place` with the least distance toward the walker, made
/// safe where the level has a walk grid; for a rule of core's asking its host, the script functions in hand.
pub(super) fn ranged_goal_in(
    f: &paragon_core::scripting::commands::Functions<'_>,
    object: u32,
    here: Vec2,
    place: Vec3,
    most: f32,
    least: f32,
) -> Vec2 {
    let (most, least) = clamp_range(most, least);
    if f.game.world.walk_grid_of(object).is_none() {
        return place.truncate() + (here - place.truncate()).normalize_or_zero() * least;
    }
    let probe = paragon_core::world::placement::safe_probe(f.game.world, f.game.tables(), object, false);
    let area = Area::new();
    let scene = area.scene();
    // Plain-goal placement only uses the scene and safe-spot search, not the movement far-goal focus.
    let ctx = super::route::Area::context(&scene, None);
    let Some(grid) = f.game.world.walk_grid_of(object) else {
        return place.truncate() + (here - place.truncate()).normalize_or_zero() * least;
    };
    let goal = paragon_core::ai::move_update::plain_goal(&ctx, grid, &probe, place.core(), here.core(), (most, least));
    Vec2::new(goal.x, goal.y)
}
