//! Using the world's rules as plain data (issue #392), moved out of the app's world/interact.rs: whether an object can be used, the use
//! order a click or E gives, and a trigger's outline test. Positions are arrays in the game's x and y.

use crate::commands::CommandData;
use crate::vm::events::{EventData, Queued};
use crate::world::{Object, World};

/// Whether a point is inside an outline (the crossing rule: an even-odd count of the outline's edges a ray along +x crosses,
/// `CCTrigger` 0x00799130). A trigger's height is not looked at.
pub fn inside<P: Copy + Into<[f32; 2]>>(p: [f32; 2], outline: &[P]) -> bool {
    let mut odd = false;
    let n = outline.len();
    for i in 0..n {
        let (a, b): ([f32; 2], [f32; 2]) = (outline[i].into(), outline[(i + n - 1) % n].into());
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// Whether an object can be used or selected: SetObjectInteractive (676) off makes it neither, as
/// a placeable's state with no actions does (a door's Dead row), but leaves it drawn (lib-agent-2,
/// SetPlaceableState at 0x0074F9D0).
pub fn interactive(o: &Object) -> bool {
    o.state.get("interactive").copied().unwrap_or(1) != 0
}

/// A placeable used by `user`: a use-object order, as a click gives it (what the user was doing cleared), carried out by its walk to
/// the placeable and EVENT_TYPE_USE to its script. The order's `action` (the command's int 0, which GetPlaceableAction reads as
/// the use begins) is the one the placeable's state controller offers for its state (the app reads it from the install). The caller
/// has checked [`interactive`].
///
/// The order runs EVENT_TYPE_PLACEABLE_ONCLICK (78) at once on the user's own script (lib-agent-2's reading of Orders::UseObject),
/// the event's target the placeable and its creator the user: player_core passes it on to its target
/// (SignalEvent(GetEventTarget(ev), ev)).
pub fn use_order(world: &mut World, object: u32, user: u32, action: i32) {
    let mut click = EventData::new(78);
    click.target = object;
    click.creator = user;
    click.objects = vec![object];
    let at = world.now;
    world.queue_to(
        user,
        Queued {
            at,
            event: click,
            script: None,
        },
    );
    world.clear_all_commands(user);
    world.add_command(
        user,
        CommandData {
            kind: crate::commands::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..CommandData::default()
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;

    #[test]
    fn a_point_is_inside_an_outline_by_the_crossing_count() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert!(inside([2.0, 2.0], &square));
        assert!(!inside([5.0, 2.0], &square));
        assert!(!inside([2.0, -1.0], &square));
        // A concave outline: the notch is outside.
        let notch = [
            [0.0, 0.0],
            [6.0, 0.0],
            [6.0, 6.0],
            [4.0, 6.0],
            [4.0, 2.0],
            [2.0, 2.0],
            [2.0, 6.0],
            [0.0, 6.0],
        ];
        assert!(inside([1.0, 5.0], &notch));
        assert!(!inside([3.0, 5.0], &notch));
        assert!(!inside([1.0, 1.0], &[] as &[[f32; 2]]));
    }

    #[test]
    fn an_object_is_interactive_unless_the_script_turned_it_off() {
        let mut world = World::default();
        let id = world.add(ObjectType::Placeable, "p", "p", 0, [0.0; 3]);
        assert!(interactive(world.get(id).unwrap()));
        world.get_mut(id).unwrap().state.insert("interactive", 0);
        assert!(!interactive(world.get(id).unwrap()));
    }

    #[test]
    fn a_use_order_clears_the_users_commands_and_gives_a_use_object_with_the_action() {
        let mut world = World::default();
        let user = world.add(ObjectType::Creature, "u", "u", 0, [0.0; 3]);
        let door = world.add(ObjectType::Placeable, "d", "d", 0, [1.0, 0.0, 0.0]);
        world.add_command(
            user,
            CommandData {
                kind: crate::commands::USE_OBJECT,
                ..CommandData::default()
            },
        );
        use_order(&mut world, door, user, 3);
        let commands = &world.get(user).unwrap().commands;
        assert_eq!(commands.len(), 1);
        let command = commands.back().unwrap();
        assert_eq!(command.kind, crate::commands::USE_OBJECT);
        assert_eq!(command.ints, vec![3]);
        assert_eq!(command.objects, vec![door]);
    }
}
