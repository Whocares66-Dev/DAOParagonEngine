/// The level's room graph: for each room, the rooms it sees and the rooms it connects to (none for a room the level
/// does not have).
pub trait RoomGraph {
    fn sees(&self, room: i32) -> Option<&[i32]>;
    fn connects(&self, room: i32) -> Option<&[i32]>;

    /// CRoom slot 21 (0x005D22E0): the room itself or one in its `sees`.
    fn can_see(&self, origin: i32, id: i32) -> bool {
        origin == id || self.sees(origin).is_some_and(|s| s.contains(&id))
    }
}

/// The test of two rooms (0x00687EC0): `blocked(a, b)` says every door registered between them blocks sight.
pub fn room_test(graph: &dyn RoomGraph, blocked: &dyn Fn(i32, i32) -> bool, origin: i32, target: i32) -> bool {
    let mut visited = Vec::new();
    room_test_with(graph, blocked, &mut visited, origin, target)
}

fn room_test_with(
    graph: &dyn RoomGraph,
    blocked: &dyn Fn(i32, i32) -> bool,
    visited: &mut Vec<i32>,
    origin: i32,
    target: i32,
) -> bool {
    if graph.sees(target).is_some()
        && graph.connects(target).is_none_or(<[i32]>::is_empty)
        && graph.can_see(origin, target)
    {
        return true;
    }
    visited.clear();
    walk(graph, blocked, visited, origin, origin, target)
}

/// The walk (0x00686A70): depth first over `connects`, every room passed through one the origin sees.
fn walk(
    graph: &dyn RoomGraph,
    blocked: &dyn Fn(i32, i32) -> bool,
    visited: &mut Vec<i32>,
    room: i32,
    origin: i32,
    target: i32,
) -> bool {
    visited.push(room);
    if room != origin && !graph.can_see(origin, room) {
        return false;
    }
    for &next in graph.connects(room).into_iter().flatten() {
        if visited.contains(&next) || blocked(room, next) {
            continue;
        }
        if next == target {
            return true;
        }
        if graph.sees(next).is_some() && walk(graph, blocked, visited, next, origin, target) {
            return true;
        }
    }
    false
}

/// RoomsSeen's first half (0x006886F0): the rooms in view of the party's rooms, in the order they are met.
pub fn rooms_in_view(graph: &dyn RoomGraph, blocked: &dyn Fn(i32, i32) -> bool, party: &[i32]) -> Vec<i32> {
    let mut view: Vec<i32> = Vec::new();
    let mut visited: Vec<i32> = Vec::new();
    for &p in party {
        let Some(sees) = graph.sees(p) else { continue };
        if !view.contains(&p) {
            view.push(p);
        }
        for &n in sees {
            if !view.contains(&n) && room_test_with(graph, blocked, &mut visited, p, n) {
                view.push(n);
            }
        }
    }
    view
}
