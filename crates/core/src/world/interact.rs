//! Using the world's rules as plain data (issue #392), moved out of the app's world/interact.rs: whether an object can be used, the use
//! order a click or E gives, and a trigger's outline test. Positions are arrays in the game's x and y.

use crate::commands::CommandData;
use crate::vm::events::EventData;
use crate::vm::functions::Functions;
use crate::world::Object;

/// Whether a point is inside a trigger's outline (`CCTrigger::ContainsPoint` 0x00799130): the count of the outline's edges
/// above the point, a ray along +y at the point's x, is odd. A trigger's height is not looked at. Each edge runs from vertex i
/// to the next (the last to the first). The arithmetic is single precision, as the exe stores each intermediate (`FSTP float`).
pub fn contains_point<P: Copy + Into<[f32; 2]>>(p: [f32; 2], outline: &[P]) -> bool {
    let mut count = 0u32;
    let n = outline.len();
    for i in 0..n {
        let (cur, next): ([f32; 2], [f32; 2]) = (outline[i].into(), outline[(i + 1) % n].into());
        // A vertical edge is passed over (0x0079918E, FUCOMPP of the two x with JNP to 0x007992DD).
        if cur[0] != next[0] {
            // The edge's y at the point's x (0x007991A6 to 0x007991BA).
            let slope = (next[1] - cur[1]) / (next[0] - cur[0]);
            let y_at_px = cur[1] - slope * (cur[0] - p[0]);
            // Only an edge the point lies below counts (0x007991D3: JP past it for py >= yint).
            if p[1] < y_at_px {
                let dx = (next[0] - cur[0]).abs();
                let dy = (next[1] - cur[1]).abs();
                if dx >= dy {
                    // The x range, half open at the end the edge runs to (0x00799299, 0x007992A5, 0x007992BD, 0x007992CD).
                    if cur[0] < next[0] {
                        if cur[0] <= p[0] && next[0] > p[0] {
                            count += 1;
                        }
                    } else if next[0] < cur[0] && next[0] < p[0] && cur[0] >= p[0] {
                        count += 1;
                    }
                } else if cur[1] < next[1] {
                    // The y range of a steep edge running up (0x00799236, 0x00799240 to 0x007992A5).
                    if cur[1] <= y_at_px && next[1] > y_at_px {
                        count += 1;
                    }
                } else if next[1] < cur[1] && next[1] < y_at_px && cur[1] >= y_at_px {
                    // Running down (0x00799253, 0x00799264, 0x00799271).
                    count += 1;
                }
            }
        }
        // The extra count when the point is level with the next vertex's x (0x007992EA, 0x007992FA, 0x0079930A).
        if p[0] == next[0] && (p[1] < next[1] || p[1] <= cur[1]) {
            count += 1;
        }
    }
    count & 1 == 1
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
/// `CCPlaceable::Covers` 0x0074DC40 (0x0074DF66); a trigger's outline is tested by the crossing rule, [`contains_point`].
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

/// A placeable used by `user`: `Orders::UseObject` (0x007F6550), as a click gives it. Nothing for no object (`007f6578 CMP
/// EBP,-0x1 / JZ 0x007f666e`; -1 alone). An action of 4, as a short (`007f6586 CMP BX,0x4 / JNZ
/// 0x007f659c`), is an attack, `Orders::Attack` (0x007F6410: [`crate::interface::explore_actions::attack_order`], which makes its
/// own creature test). Any other, for a creature user (`GetCreatureById` 0x005D58C0, `007f65b0 CMP EDI,ESI / JZ 0x007f666e`): a
/// use-object command of the player's (`QueuePlayerCommand(0x1f, object 0, int 0 the action & 0xFFFF, front 0)`, `007f65f6 PUSH
/// 0x0 / PUSH ESI / PUSH 0x1f / CALL 0x0073d060`, so PLAYER_COMMAND_ADDED is raised, with row 31's add behaviour clearing what the
/// user was doing), carried out by its walk to the placeable and EVENT_TYPE_USE to its script; then EVENT_TYPE_PLACEABLE_ONCLICK
/// (78, `007f662b MOV dword ptr [EAX+0x20],0x4e`) run at once on the user's own script (`007f665f CALL 0x00698960`), its creator
/// the user (+0x24), its target the placeable (+0x28), int 0 the action (`007f6641 PUSH EBX / ... / CALL 0x00a5b710` on the
/// event, ECX the event at `007f6645`): player_core passes it on to its target (SignalEvent(GetEventTarget(ev), ev)). Last
/// `Orders::OrderReceived` (0x007F6370, `007f6666 CALL 0x007f6370`). The order's `action` (kept for GetPlaceableAction only by
/// the use itself, once sub-action 21 has checked it against the state's: `carry_out::use_object`) is the one the placeable's
/// state controller offers for its state (the app reads it from the install). The caller has checked [`interactive`].
pub fn use_order(f: &mut Functions<'_>, object: u32, user: u32, action: i32) {
    // Only -1 skips the order (`007f6578 CMP EBP,-0x1 / JZ 0x007f666e`; the message handler, 0x0070BC83, tests nothing before it):
    // OBJECT_INVALID is -1, so it is skipped.
    if object == u32::MAX {
        return;
    }
    let action = action & 0xFFFF;
    // 0x007F6550: `007f6586 CMP BX,0x4 / JNZ 0x007f659c`, before the user's creature test.
    if action == 4 {
        crate::interface::explore_actions::attack_order(f, user, object);
        return;
    }
    if !f
        .world
        .get(user)
        .is_some_and(|u| u.kind == crate::world::ObjectType::Creature)
    {
        return;
    }
    // Override -1: commands.gda's add behaviour of row 31, read through `f.data` (`queue_player_command`).
    crate::commands::queue::queue_player_command(
        f,
        user,
        CommandData {
            kind: crate::commands::USE_OBJECT,
            ints: vec![action],
            objects: vec![object],
            ..CommandData::default()
        },
        false,
    );
    let mut click = EventData::new(PLACEABLE_ONCLICK);
    click.target = object;
    click.creator = user;
    click.ints = vec![action];
    f.run_event_script(user, click);
    crate::interface::explore_actions::order_received(f, user, object);
}

/// EVENT_TYPE_PLACEABLE_ONCLICK (`Orders::UseObject` 0x007F6550 makes the event 0x4E).
const PLACEABLE_ONCLICK: i32 = 78;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{ObjectType, World};

    #[test]
    fn contains_point_counts_the_edges_above_the_point() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        assert!(contains_point([2.0, 2.0], &square));
        assert!(!contains_point([5.0, 2.0], &square));
        assert!(!contains_point([2.0, -1.0], &square));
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
        assert!(contains_point([1.0, 5.0], &notch));
        assert!(!contains_point([3.0, 5.0], &notch));
        assert!(!contains_point([1.0, 1.0], &[] as &[[f32; 2]]));
    }

    /// `CCTrigger::ContainsPoint` 0x00799130: the ray runs along +y, so a point level with a vertex's x gets the extra count
    /// of 0x007992EA to 0x0079930C, and a vertical edge adds none of its own (0x0079918E).
    #[test]
    fn contains_point_ties_at_a_vertex_and_a_vertical_edge() {
        let square = [[0.0, 0.0], [4.0, 0.0], [4.0, 4.0], [0.0, 4.0]];
        // On the left side (x = 0): the top edge is not counted (the point is not past next.x = 0) but the vertex corrections
        // at (0, 4) and (0, 0) each add one, so the count is even: outside.
        assert!(!contains_point([0.0, 2.0], &square));
        // On the right side (x = 4): the correction at (4, 4) and the top edge's closed end (cur.x >= px) count: outside.
        assert!(!contains_point([4.0, 2.0], &square));
        assert!(contains_point([2.0, 2.0], &square));
        // A point above the square is below no edge.
        assert!(!contains_point([2.0, 5.0], &square));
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
        let mut f = Functions::new(&mut world);
        f.data = Some(&crate::commands::queue::CommandsGda);
        use_order(&mut f, door, user, 3);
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
        use_order(&mut Functions::new(&mut world), u32::MAX, user, 3);
        use_order(&mut Functions::new(&mut world), door, door, 3);
        assert!(world.get(user).unwrap().commands.is_empty());
        assert!(world.get(door).unwrap().commands.is_empty());
    }

    /// `Orders::UseObject` 0x007F6550 (0x007F6578 `CMP EBP,-0x1`): only -1 is no object, which OBJECT_INVALID is; any other id is
    /// queued.
    #[test]
    fn use_order_0x007f6550_skips_only_minus_one() {
        let mut world = World::default();
        let user = world.add(ObjectType::Creature, "u", "u", 0, [0.0; 3]);
        let mut f = Functions::new(&mut world);
        f.data = Some(&crate::commands::queue::CommandsGda);
        use_order(&mut f, crate::vm::value::OBJECT_INVALID, user, 0);
        assert!(f.world.get(user).unwrap().commands.is_empty());
        /// Fixture: an object id other than -1 (any is ordered, a high one as much as another).
        const ANY_OTHER: u32 = 0x7F00_0000;
        use_order(&mut f, ANY_OTHER, user, 0);
        let commands = &world.get(user).unwrap().commands;
        assert_eq!(commands.back().map(|c| c.objects.clone()), Some(vec![ANY_OTHER]));
    }
}
