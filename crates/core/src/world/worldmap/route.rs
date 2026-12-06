//! The route a journey travels: the chain of trails of least total length between the party's pin and the destination,
//! as the points the movie animates, cut at a random encounter.
//!
//! In order (`MapObject::BuildTravelPath` 0x007C7720):
//! 1. Both route lists are emptied.
//! 2. The start is the pin the script gave, else the map's player pin; it is found on the map by its tag.
//! 3. The trails are searched from the destination back to the start ([`least_cost_trails`], `MapPathSearch`
//!    0x007C70B0), a trail's length its count of points; each trail is then walked from the end the route has reached,
//!    its points appended to the list after the encounter.
//! 4. With an encounter, the first k of the route's n points move to the list before it, k = rand() % (n - 2(n/3)) +
//!    n/3 + 1, so the encounter is met past the route's first third; a journey with no route meets it halfway between
//!    the player's pin and the destination.

use crate::world::World;
use crate::world::worldmap::maps::TrailDef;
use crate::world::worldmap::{Map, Pin};
use std::collections::BTreeMap;

/// One end of a trail as a pin holds it (`MapLocationConnection`, 0x10 bytes): the pin at the other end, the trail, and
/// the trail's length in points.
#[derive(Clone, Copy)]
struct Connection {
    to: usize,
    trail: usize,
    cost: u32,
}

impl World {
    /// Builds the primary map's route to the pin at `destination` (an index into its pins) from `start`, else the map's
    /// player pin, cut at a random encounter when `encounter` (`MapObject::BuildTravelPath` 0x007C7720). The
    /// encounter's split takes one draw of the C runtime's `rand()` (0x007C7AE3).
    pub(super) fn build_travel_path(&mut self, destination: u32, encounter: bool, start: Option<u32>) {
        let wm = self.world_map();
        let Some((primary, map)) = wm.primary() else { return };
        let destination = destination as usize;
        let start = start.filter(|p| wm.pins.contains_key(p)).or(map.player);
        let mut after = start
            .and_then(|s| trail_points(map, &wm.pins, s, destination))
            .unwrap_or_default();
        let mut before = Vec::new();
        if encounter {
            if after.is_empty() {
                before.extend(halfway(map, &wm.pins, destination));
            } else {
                let n = after.len();
                let k = (self.random_mut().crt_rand() as usize) % (n - 2 * (n / 3)) + n / 3 + 1;
                before = after.drain(..k).collect();
            }
        }
        let map = self.world_map_mut().maps.get_mut(&primary).expect("the primary map");
        map.before = before;
        map.after = after;
    }
}

/// An encounter on a journey with no route is met halfway between the map's player pin and the destination (0x007C7B91,
/// the two places times the shared 0.5 at 0x00AE70F8); with either missing, nowhere.
fn halfway(map: &Map, pins: &BTreeMap<u32, Pin>, destination: usize) -> Option<(f32, f32)> {
    let place = |id: &u32| pins.get(id).map(|p| (p.def.x as f32, p.def.y as f32));
    let (ax, ay) = map.player.as_ref().and_then(place)?;
    let (bx, by) = map.pins.get(destination).and_then(place)?;
    Some(((ax + bx) * 0.5, (ay + by) * 0.5))
}

/// The route's points from `start` to the pin at index `destination`: the trails of [`least_cost_trails`], each walked
/// forward when the tag the walk stands on is the trail's first tag, else backward, the walk then standing on the
/// trail's other end (0x007C7899, the wide-string `==`; the second tag is never compared). The start is the first pin
/// of its tag on the map (`FindPinIndexByTag` 0x007C5F40). None where the start's tag is not on the map or no trails
/// join the two; empty where the start is the destination. A pin is found by its index (`MapObject::PinAt` 0x007C5EE0,
/// none past the map's pins), so a destination past the map's pins has no route (the exe's search writes past its
/// arrays there; no script or movie sends such an index).
fn trail_points(map: &Map, pins: &BTreeMap<u32, Pin>, start: u32, destination: usize) -> Option<Vec<(f32, f32)>> {
    let tag = |id: &u32| pins.get(id).map(|p| p.def.tag.as_str());
    let mut standing = tag(&start)?.to_owned();
    let start = map.pins.iter().position(|p| tag(p) == Some(standing.as_str()))?;
    if destination >= map.pins.len() {
        return None;
    }
    let trails = least_cost_trails(&connections(map, pins), destination, start)?;
    let mut points = Vec::new();
    for trail in trails {
        let TrailDef {
            pins: (first, second),
            points: along,
        } = &map.trails[trail];
        let as_float = |&(x, y): &(i32, i32)| (x as f32, y as f32);
        if standing == *first {
            points.extend(along.iter().map(as_float));
            standing.clone_from(second);
        } else {
            points.extend(along.iter().rev().map(as_float));
            standing.clone_from(first);
        }
    }
    Some(points)
}

/// Each pin's connections, in the trails' order (`MapObject::ResolveRouteConnections` 0x007C5FF0): a trail whose two
/// tags are pins of the map (the first pin of each tag, compared exactly) links both ends, its cost its count of
/// points.
fn connections(map: &Map, pins: &BTreeMap<u32, Pin>) -> Vec<Vec<Connection>> {
    let index_of = |tag: &str| {
        map.pins
            .iter()
            .position(|p| pins.get(p).is_some_and(|p| p.def.tag == tag))
    };
    let mut links = vec![Vec::new(); map.pins.len()];
    for (trail, t) in map.trails.iter().enumerate() {
        if let (Some(a), Some(b)) = (index_of(&t.pins.0), index_of(&t.pins.1)) {
            let cost = t.points.len() as u32;
            links[a].push(Connection { to: b, trail, cost });
            links[b].push(Connection { to: a, trail, cost });
        }
    }
    links
}

/// The trails of least total cost from `goal` to `from`, in the order a traveller at `goal` takes them (`MapPathSearch`
/// 0x007C70B0). The search starts at `from` (the destination: read back from the goal, the predecessors give the travel
/// order). Each round takes the open pin of least cost, of equal costs the one of lowest index (`PopLowestCost`
/// 0x007C57E0), and stops when it is the goal; its connections, in order, open each pin not yet taken at this cost plus
/// the trail's, unless the pin is open at a cost not above it (`RelaxNeighbours` 0x007C6480: an equal cost keeps the
/// first route). The search begins with every pin closed at cost 0 and the start open (`MapPathSearch::Initialize`
/// 0x007C6F00). None where no trails join the two; empty where they are one pin.
fn least_cost_trails(links: &[Vec<Connection>], from: usize, goal: usize) -> Option<Vec<usize>> {
    let count = links.len();
    let mut cost = vec![0u32; count];
    let mut open = vec![false; count];
    let mut taken = vec![false; count];
    let mut reached_from = vec![(0usize, 0usize); count];
    open[from] = true;
    loop {
        let at = (0..count).filter(|&i| open[i]).min_by_key(|&i| cost[i])?;
        open[at] = false;
        taken[at] = true;
        if at == goal {
            break;
        }
        for link in &links[at] {
            let through = cost[at] + link.cost;
            if taken[link.to] || (open[link.to] && through >= cost[link.to]) {
                continue;
            }
            (cost[link.to], open[link.to], reached_from[link.to]) = (through, true, (at, link.trail));
        }
    }
    let mut trails = Vec::new();
    let mut at = goal;
    while at != from {
        let (previous, trail) = reached_from[at];
        trails.push(trail);
        at = previous;
    }
    Some(trails)
}
