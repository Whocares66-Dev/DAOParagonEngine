//! The death clip event that disables the creature's controller.

use crate::scripting::Draws;
use bevy::prelude::*;
use paragon_core::game::combat::CreatureData;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::timer::WorldClock;

/// The animation event that turns the controller off (`CCCreature::OnAnimationEvent` 0x006C0BF0, case 0x23, dispatched
/// by the JMP at 0x006C0C3E, handler 0x006C0CC6).
pub(super) const CONTROLLER_OFF_EVENT: u32 = 0x23;

/// The time at which a death clip's animation event 0x23 turns its creature's controller off
/// (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 0x23, `paragon_core::ai::movement::disable_controller_collision`),
/// on the world's creature clock.
#[derive(Component, Clone, Copy)]
pub(crate) struct ControllerOffAt(pub f32);

/// The death clips' event 0x23 reached: the creature's controller is turned off (0x006A0DF0), and it is placed plainly
/// from then.
pub(in crate::scripting) fn controller_off(
    clock: Option<Res<WorldClock>>,
    mut commands: Commands,
    creatures: Query<(Entity, &Draws, &ControllerOffAt)>,
    mut objects: Query<(&mut CreatureData, Option<&mut Place>), With<Object>>,
) {
    let Some(clock) = clock else {
        return;
    };
    let now = clock.now as f32;
    for (entity, draws, at) in &creatures {
        if now >= at.0 {
            // DisableControllerCollision: no clip, manual placement and no controller interaction.
            if let Ok((mut creature, place)) = objects.get_mut(draws.0) {
                creature.root_motion.run_without_clip();
                if let Some(mut place) = place {
                    place.placement.manual = true;
                }
                creature.controller.interaction_count = 0;
                creature.controller.included = Some(false);
            }
            commands.entity(entity).remove::<ControllerOffAt>();
        }
    }
}

#[cfg(test)]
mod controller_off_tests {
    use super::{ControllerOffAt, CreatureData, Place, WorldClock, controller_off};
    use crate::scripting::objects::spawn_drawing;
    use bevy::prelude::*;
    use paragon_core::world::state::object::ObjectType;
    use paragon_core::world::state::object_table::Objects;

    /// The animation event must wait for its timestamp, then make the same controller and placement changes as core.
    #[test]
    fn the_controller_off_event_waits_until_due_and_matches_the_rule() {
        let mut made = paragon_core::world::World::default();
        let area = made.place(made.hero()).unwrap().area;
        let creature = made.add(ObjectType::Creature, "dying", "", area, Default::default());
        let reference = made.add(ObjectType::Creature, "reference", "", area, Default::default());
        for id in [creature, reference] {
            let c = made.creature_mut(id).unwrap();
            c.controller.interaction_count = 7;
            c.controller.included = Some(true);
        }
        paragon_core::ai::movement::disable_controller_collision(&mut made, reference);
        let mut app = App::new();
        made.move_into(app.world_mut());
        app.add_systems(Update, controller_off);
        let creature_entity = app.world().resource::<Objects>().entity(creature).unwrap();
        let reference_entity = app.world().resource::<Objects>().entity(reference).unwrap();
        let drawing = spawn_drawing(app.world_mut(), creature, ControllerOffAt(2.0));
        app.update();
        assert!(app.world().get::<ControllerOffAt>(drawing).is_some());
        assert_eq!(
            app.world()
                .get::<CreatureData>(creature_entity)
                .unwrap()
                .controller
                .interaction_count,
            7
        );
        app.world_mut().resource_mut::<WorldClock>().now = 2.0;
        app.update();
        assert!(app.world().get::<ControllerOffAt>(drawing).is_none());
        let actual = app.world().get::<CreatureData>(creature_entity).unwrap();
        let expected = app.world().get::<CreatureData>(reference_entity).unwrap();
        assert_eq!(actual.root_motion.is_lunging(), expected.root_motion.is_lunging());
        assert_eq!(
            actual.controller.interaction_count,
            expected.controller.interaction_count
        );
        assert_eq!(actual.controller.included, expected.controller.included);
        assert_eq!(
            app.world().get::<Place>(creature_entity).unwrap().placement.manual,
            app.world().get::<Place>(reference_entity).unwrap().placement.manual
        );
    }
}
