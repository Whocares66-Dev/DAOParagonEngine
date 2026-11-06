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

/// The unsigned angle between two vectors in the plane (`Vector3::AngleBetweenRadians` 0x004D4C20: both taken with z 0 and
/// normalised, a vector too short to normalise (squared length below 1e-6, `Vector3::Normalized`) becoming (1, 0); then
/// `AngleBetweenUnit` 0x004D4B80: acos of the dot, 0 or pi when its magnitude is 1 or more).
fn angle_between(a: [f32; 2], b: [f32; 2]) -> f32 {
    fn unit(v: [f32; 2]) -> [f32; 2] {
        let l2 = v[0] * v[0] + v[1] * v[1];
        if l2 < 1e-6 {
            return [1.0, 0.0];
        }
        let k = 1.0 / l2.sqrt();
        [k * v[0], k * v[1]]
    }
    let (a, b) = (unit(a), unit(b));
    let dot = a[0] * b[0] + a[1] * b[1];
    if dot.abs() >= 1.0 {
        return if dot < 0.0 { std::f32::consts::PI } else { 0.0 };
    }
    dot.acos()
}

/// Whether a point is inside a polygon by the angles it subtends (`Geometry::PointInPolygon2D` 0x004EB100): the angles between
/// the vectors from the point to each pair of successive vertices (the last to the first) are summed, and the point is inside
/// when the sum reaches pi. The angles are unsigned (acos), so the sum is the angle round the point for a point inside a convex
/// polygon (2 pi) and twice the polygon's width as seen from outside it (below pi only for a point far enough away: one close outside is taken for inside). Under three vertices: outside. Its only caller is
/// `CCPlaceable::Covers` 0x0074DC40 (0x0074DF66); a trigger's outline is tested by the crossing rule, [`inside`].
pub fn point_in_polygon_2d(point: [f32; 2], polygon: &[[f32; 2]]) -> bool {
    let n = polygon.len();
    if n < 3 {
        return false;
    }
    let sum: f32 = (0..n)
        .map(|i| {
            let (a, b) = (polygon[i], polygon[(i + 1) % n]);
            angle_between([a[0] - point[0], a[1] - point[1]], [b[0] - point[0], b[1] - point[1]])
        })
        .sum();
    sum.abs() >= std::f32::consts::PI
}

/// Whether an object can be used or selected: SetObjectInteractive (676) off makes it neither, as
/// a placeable's state with no actions does (a door's Dead row), but leaves it drawn (lib-agent-2,
/// SetPlaceableState at 0x0074F9D0).
pub fn interactive(o: &Object) -> bool {
    o.state.get("interactive").copied().unwrap_or(1) != 0
}

/// A placeable used by `user`: `Orders::UseObject` (0x007F6550), as a click gives it. Nothing for no object (-1, here also the
/// script's invalid id) or a user that is not a creature (`GetCreatureById` 0x005D58C0). Action 4 is an attack, `Orders::Attack`
/// (0x007F6410: [`crate::interface::explore_actions::attack_order`]). Any other: a use-object command of the player's
/// (`QueuePlayerCommand(0x1f, object 0, int 0 the action & 0xFFFF)` 0x0073D060, so PLAYER_COMMAND_ADDED is raised, with row 31's
/// add behaviour clearing what the user was doing), carried out by its walk to the placeable and EVENT_TYPE_USE to its script; then EVENT_TYPE_PLACEABLE_ONCLICK
/// (78) at once on the user's own script (lib-agent-2's reading), the event's target the placeable and its creator the user, int 0
/// the action (INFERRED: the exe sets the integer on the data array it then runs the event with, 0x007F6605-0x007F6625; no
/// script is known to read it): player_core passes it on to its target (SignalEvent(GetEventTarget(ev), ev)). Last
/// `Orders::OrderReceived` (0x007F6370): EVENT_TYPE_ORDER_RECEIVED (90) to the user, the object its target; no script handles it
/// (DAOLib dev/PARTY.md), it is queued for the ones an add-in may. The order's `action` (which GetPlaceableAction reads as the use
/// begins) is the one the placeable's state controller offers for its state (the app reads it from the install). The caller has
/// checked [`interactive`].
pub fn use_order(world: &mut World, object: u32, user: u32, action: i32) {
    if object == u32::MAX || object == crate::vm::value::OBJECT_INVALID {
        return;
    }
    if !world
        .get(user)
        .is_some_and(|u| u.kind == crate::world::ObjectType::Creature)
    {
        return;
    }
    let action = action & 0xFFFF;
    if action == 4 {
        crate::interface::explore_actions::attack_order(world, user, object);
        return;
    }
    // Override -1: commands.gda's row 31 (hard clear, or a soft one behind a use already under way), which `queue_player_command`
    // carries.
    crate::commands::queue::queue_player_command(
        world,
        user,
        CommandData {
            kind: crate::commands::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..CommandData::default()
        },
    );
    let at = world.now;
    let mut click = EventData::new(78);
    click.target = object;
    click.creator = user;
    click.objects = vec![object];
    click.ints = vec![action];
    world.queue_to(
        user,
        Queued {
            at,
            event: click,
            script: None,
        },
    );
    let mut received = EventData::new(ORDER_RECEIVED);
    received.target = object;
    received.creator = user;
    world.queue_to(
        user,
        Queued {
            at,
            event: received,
            script: None,
        },
    );
}

/// EVENT_TYPE_ORDER_RECEIVED (`Orders::OrderReceived` 0x007F6370 makes the event 0x5A).
const ORDER_RECEIVED: i32 = 90;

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

    /// `Geometry::PointInPolygon2D` 0x004EB100: a point in a convex polygon is inside, one out of it is not, a polygon under three
    /// vertices holds nothing.
    #[test]
    fn a_point_is_in_a_convex_polygon_by_the_angles_it_subtends() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert!(point_in_polygon_2d([2.0, 2.0], &square));
        assert!(point_in_polygon_2d([0.5, 3.5], &square));
        assert!(!point_in_polygon_2d([50.0, 2.0], &square));
        assert!(!point_in_polygon_2d([-30.0, -30.0], &square));
        // The angles are unsigned, so a point close outside sees more than a half turn go there and back: the exe's test
        // holds it too (the sum of the angles, not their winding).
        assert!(point_in_polygon_2d([5.0, 2.0], &square));
        assert!(!point_in_polygon_2d([2.0, 2.0], &square[..2]));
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
        // The player's order raises PLAYER_COMMAND_ADDED and the use goes on to ORDER_RECEIVED after its click (0x007F6370).
        assert!(command.flag(crate::commands::FLAG_PLAYER));
    }

    /// `Orders::UseObject` 0x007F6550 gives nothing to a missing object or a user that is no creature.
    #[test]
    fn a_use_order_needs_an_object_and_a_creature_user() {
        let mut world = World::default();
        let user = world.add(ObjectType::Creature, "u", "u", 0, [0.0; 3]);
        let door = world.add(ObjectType::Placeable, "d", "d", 0, [1.0, 0.0, 0.0]);
        use_order(&mut world, u32::MAX, user, 3);
        use_order(&mut world, door, door, 3);
        assert!(world.get(user).unwrap().commands.is_empty());
        assert!(world.get(door).unwrap().commands.is_empty());
    }
}
