//! `Commands::EndShared`'s movement and animation half (0x00746900), applied to the creatures' components: the rules
//! are `paragon_core::game::end_shared`'s, the script world keeps what each command's end asks on the creature (its
//! `CommandEnds`, `World::command_ends`), and the creature's step gives it to the walker right after, or else this
//! system, run in the client pass before the movement controller.
//!
//! - A move that did not succeed first drops its walk (`Commands::MoveToLocationEnd` 0x00746D60, `CCCreature::DropWalk`
//!   0x006A2A20), so the stop after finds the state 0 and asks no stop clip; a turn's end (`Commands::TurnEnd`
//!   0x00746E10) first zeroes the desired facing and sets the state 0
//!   (`paragon_core::game::end_shared::end_controller`).
//! - The walker is stopped unless the keys drive it (`RequestStop` 0x00A63AC0 through [`Walker::stop`]), its move
//!   target dropped in the same branch (the inline `ClearMoveTarget` stores, 0x00746A0C-0x00746A4C);
//!   `SelectPrimaryPath` (0x00A632C0) always, which is nothing here: a walker has one path.
//!
//! The root motion's flags are cleared by core where the end runs (the record is the creature's,
//! `CreatureData::root_motion`).

use crate::scripting::Draws;
use crate::world::level::hero::Walker;
use bevy::prelude::*;
use paragon_core::game::end_shared::{CommandEnd, CommandEnds};

/// One creature's pending command ends applied (`EndShared` 0x00746900): the walker stopped unless driven, its move
/// target dropped. The commands' system calls it right after `start_next` and before the next command's start is
/// carried out, as the exe ends a command before the next begins; the system below takes the rest.
pub(crate) fn apply_ends_of(world: &mut paragon_core::world::World, object: u32, walker: &mut Walker) {
    let ends = world.take_command_ends(object);
    end_walker(&ends, walker);
}

/// The ends no creature's step took, given to their walkers in the client pass, before the walk; those of a creature
/// with no walker here (not drawn) are let go, as the walker they were for is.
pub(crate) fn apply_command_ends(
    mut commands: Commands,
    mut creatures: Query<(&Draws, &mut Walker)>,
    ends: Query<(Entity, &CommandEnds)>,
) {
    if ends.is_empty() {
        return;
    }
    for (drawn, mut walker) in &mut creatures {
        if let Ok((_, waiting)) = ends.get(drawn.0) {
            end_walker(&waiting.0, &mut walker);
        }
    }
    for (object, _) in &ends {
        commands.entity(object).try_remove::<CommandEnds>();
    }
}

/// `ends`, a creature's, given to its walker: a turn's end or a failed move's dropped walk where any asks it, and the
/// stop. Nothing where there are none.
fn end_walker(ends: &[CommandEnd], walker: &mut Walker) {
    if ends.is_empty() {
        return;
    }
    let (drop_walk, turn) = ends.iter().fold((false, false), |(drop_walk, turn), end| {
        (drop_walk || end.drop_walk, turn || end.turn_end)
    });
    paragon_core::game::end_shared::end_controller(&mut walker.controller, drop_walk, turn);
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::ai::movement::movement_controller::MovementController;
    use paragon_core::math::Vec3;
    use paragon_core::world::state::object::ObjectType;

    /// When a creature's command ends (`EndShared` 0x00746900's movement half, kept on the creature) and no step of the
    /// creature's gives the end to its walker, the client pass that follows shall stop the walker and drop its move
    /// target before the walk, and let the end go.
    #[test]
    fn a_command_end_no_step_took_stops_the_walker_in_the_next_client_pass() {
        /// Fixture: the object the walker was moving to.
        const TARGET: u32 = 77;
        let mut made = paragon_core::world::World::default();
        let area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
        let id = made.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let mut app = App::new();
        crate::scripting::rules::rules_into(app.world_mut(), made);
        app.add_systems(Update, apply_command_ends);
        let walker = Walker {
            controller: MovementController {
                path: vec![Vec3::ZERO],
                move_target: Some(TARGET),
                ..Default::default()
            },
            ..Default::default()
        };
        let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, walker);
        let object = app
            .world()
            .resource::<paragon_core::world::state::object_table::Objects>()
            .entity(id)
            .unwrap();
        app.world_mut().entity_mut(object).insert(CommandEnds(vec![CommandEnd {
            object: id,
            turn_end: false,
            drop_walk: false,
            kind: paragon_core::game::commands::WAIT,
            status: paragon_core::game::commands::CLEARED,
        }]));
        app.update();
        let walker = app.world().get::<Walker>(creature).unwrap();
        assert!(walker.path.is_empty(), "its path dropped by the stop");
        assert_eq!(walker.move_target, None, "its move target dropped");
        assert!(
            crate::scripting::rules::rules(app.world()).command_ends(id).is_empty(),
            "the end let go"
        );
    }
}
