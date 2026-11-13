//! A level's rooms' rules as plain data (issue #392), moved out of the app's world/rooms.rs: which rooms are in view of the party
//! through the doors between them, a room's darkness fade, and which placeable is a door between two rooms. The app keeps the
//! room entities, the visibility resource and the materials; the install's reads (a state's BlockVis) come in as closures.

use crate::world::Object;

/// The script object state keys of a placeable's RoomIDs (-1 for none).
pub const ROOM_1: &str = "room_id_1";
pub const ROOM_2: &str = "room_id_2";

pub const NEVER_SEEN: u8 = 0;
pub const IN_VIEW: u8 = 1;
pub const SEEN_BEFORE: u8 = 2;

/// A room's darkness once seen before (0xB58750) and the time it takes to fade (0xAFFFAC).
pub const DARK_SEEN_BEFORE: f32 = 0.7;
pub const FADE_SECONDS: f32 = 0.7;

/// A room's darkness fade, `Math::SineFade` (CRoom +0x328): from +0, to +4, `Advance` (0x005CC4D0) adds the time to
/// the elapsed (+0x14) up to the length (+8) and sets the level (+0xC) to `SineEase` (0x005CBC90) of t = elapsed over
/// length: from + (to - from) * (sin(pi t - pi/2) + 1) * 0.5, that is (1 - cos(pi t)) / 2 along the way.
#[derive(Clone, Copy)]
pub struct SineFade {
    pub from: f32,
    pub to: f32,
    pub elapsed: f32,
    /// The level now (+0xC).
    pub level: f32,
}

impl SineFade {
    /// A fade that has arrived at `level`.
    pub fn settled(level: f32) -> Self {
        Self {
            from: level,
            to: level,
            elapsed: FADE_SECONDS,
            level,
        }
    }

    /// The level at `t` of the way (0x005CBC90; the constants pi, pi/2, 1.0, 0.5 at 0x00AF14C8, 0x00AFFE90,
    /// 0x00ADE218, 0x00AE70F8).
    pub fn ease(from: f32, to: f32, t: f32) -> f32 {
        let s = (t * std::f32::consts::PI - std::f32::consts::FRAC_PI_2).sin();
        (s + 1.0) * 0.5 * (to - from) + from
    }

    /// A new target (`CRoom::StartDarknessFade` 0x005D2150: the fade starts again from the level it has reached, over 0.7 s, or at
    /// once when asked to be immediate or while the game loads, mode 9: the call site's `settled`). The exe restarts it even to the
    /// same target; here that is no change but for a fade interrupted half way.
    pub fn retarget(&mut self, to: f32) {
        if self.to != to {
            *self = Self {
                from: self.level,
                to,
                elapsed: 0.0,
                level: self.level,
            };
        }
    }

    /// Advance by `dt` seconds (0x005CC4D0, as `CRoom::UpdateDarkness` 0x005D2DF0 does each frame for a loaded room): nothing once
    /// the elapsed has reached the length.
    pub fn advance(&mut self, dt: f32) {
        if self.elapsed < FADE_SECONDS {
            self.elapsed = (self.elapsed + dt).min(FADE_SECONDS);
            self.level = Self::ease(self.from, self.to, self.elapsed / FADE_SECONDS);
        }
    }
}

/// The darkness at which a room is hidden: fully dark (`CRoom::ApplyDarknessLevel` 0x005D2800, the FLD1 at 0x005D2843).
pub const DARK_HIDDEN: f32 = 1.0;

/// Whether a room is drawn at `darkness`: `CRoom::UpdateDarkness` (0x005D2DF0), each frame for a loaded room, advances the
/// fade ([`SineFade::advance`]) and, when its level differs from the one last applied (+0x36C), gives it to
/// `CRoom::ApplyDarknessLevel` (0x005D2800), which keeps it as the room's darkness (+0x364) and calls `Show` (slot +0x7C,
/// 0x005D2360) with it not [`DARK_HIDDEN`]. So a room is hidden only once its darkness is exactly 1: a never-seen room
/// fading toward black stays drawn until the fade ends, and one fading out of black is drawn from its first step. The
/// room's fade switch (+0x2F4, 0 making the darkness 0) is set by the constructor (0x005D370B) and nothing here clears it.
pub fn room_shown(darkness: f32) -> bool {
    darkness != DARK_HIDDEN
}

/// A room's darkness it fades toward by its state: black never seen, [`DARK_SEEN_BEFORE`] seen before, none in view.
pub fn dark_target(state: Option<u8>) -> f32 {
    match state {
        Some(NEVER_SEEN) => 1.0,
        Some(SEEN_BEFORE) => DARK_SEEN_BEFORE,
        _ => 0.0,
    }
}

/// The level's room graph: for each room, the rooms it sees and the rooms it connects to (none for a room the level does not have).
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
    if graph.sees(target).is_some()
        && graph.connects(target).is_none_or(<[i32]>::is_empty)
        && graph.can_see(origin, target)
    {
        return true;
    }
    let mut visited = Vec::new();
    walk(graph, blocked, &mut visited, origin, origin, target)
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
    for &p in party {
        let Some(sees) = graph.sees(p) else { continue };
        if !view.contains(&p) {
            view.push(p);
        }
        for &n in sees {
            if room_test(graph, blocked, p, n) && !view.contains(&n) {
                view.push(n);
            }
        }
    }
    view
}

/// A door of the area: the pair of rooms it stands between, and whether it blocks sight now.
pub struct Door {
    pub pair: (i32, i32),
    pub blocks: bool,
}

/// The door a placeable is, if registered (`CCPlaceable::SetLocation` 0x00750B10 into `CCArea::RegisterDoorBetweenRooms`, 0x0068C190):
/// RoomIDs (+0x6A8, +0x6AC; -1 where unset) that are not both -1 and not equal (0x00750C19: one of them may be -1), and a state
/// of the controller with BlockVis (DAOLib dev/COMBAT.md), found by the walk over all the table's states (0x00750BE5 `index <
/// [table + 0x20]`); it blocks while active and its state has BlockVis (0x0074BCC0). `blocks_in(appearance, state)` is that state's
/// BlockVis, none past the table's last state (the app keeps each (appearance, state)'s from the install).
pub fn door_of(o: &Object, mut blocks_in: impl FnMut(i32, i32) -> Option<bool>) -> Option<Door> {
    let a = o.state.get(ROOM_1).copied().unwrap_or(-1);
    let b = o.state.get(ROOM_2).copied().unwrap_or(-1);
    if (a == -1 && b == -1) || a == b || o.appearance <= 0 {
        return None;
    }
    let state = o.state.get(crate::PLACEABLE_STATE).copied().unwrap_or(0);
    let mut registered = false;
    for s in 0.. {
        match blocks_in(o.appearance, s) {
            Some(true) => {
                registered = true;
                break;
            }
            Some(false) => {}
            None => break,
        }
    }
    registered.then(|| Door {
        pair: (a.min(b), a.max(b)),
        blocks: o.active && blocks_in(o.appearance, state) == Some(true),
    })
}

/// Whether the doors registered between rooms `a` and `b` all block (0x00686A70's step: taken when no door is
/// registered for the pair, or when any registered door does not block). The doors between the pair are
/// `CCArea::GetDoorsBetweenRooms` (0x00685100, called at 0x00686B48): keyed on the lower room then the higher, so either order
/// asks the same, and an id that names no placeable now is left out, here by `doors` holding the placeables there are.
pub fn pair_blocked(doors: &[Door], a: i32, b: i32) -> bool {
    let pair = (a.min(b), a.max(b));
    let mut between = doors.iter().filter(|d| d.pair == pair).peekable();
    between.peek().is_some() && between.all(|d| d.blocks)
}

/// The layout chunk's room id: the `CExteriorChunk` `LoadLayoutChunk` (0x005C83C8) makes with id 0xFFFFFFFD (-3), which
/// `IAreaLayout::RoomAt` answers for a place over no room's static geometry (0x005D1F76).
pub const LAYOUT_CHUNK: i32 = -3;

/// The room a point's hits give (`IAreaLayout::RoomAt` 0x005D1E00): the first hit the room list holds (`GetRoomById`
/// 0x005CFAF0), else the layout chunk (`GetLayoutChunk` 0x005CA100); a level with no room list (`known` none) takes its
/// first hit.
pub fn room_from_hits(hits: &[i32], known: Option<&dyn Fn(i32) -> bool>) -> i32 {
    hits.iter()
        .copied()
        .find(|room| known.is_none_or(|known| known(*room)))
        .unwrap_or(LAYOUT_CHUNK)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::ObjectType;
    use std::collections::HashMap;

    struct Graph {
        sees: HashMap<i32, Vec<i32>>,
        connects: HashMap<i32, Vec<i32>>,
    }

    impl RoomGraph for Graph {
        fn sees(&self, room: i32) -> Option<&[i32]> {
            self.sees.get(&room).map(Vec::as_slice)
        }
        fn connects(&self, room: i32) -> Option<&[i32]> {
            self.connects.get(&room).map(Vec::as_slice)
        }
    }

    fn graph(sees: &[(i32, &[i32])], connects: &[(i32, &[i32])]) -> Graph {
        Graph {
            sees: sees.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
            connects: connects.iter().map(|(r, s)| (*r, s.to_vec())).collect(),
        }
    }

    #[test]
    fn the_sine_fade_eases_from_one_end_to_the_other() {
        assert_eq!(SineFade::ease(1.0, 0.0, 0.0), 1.0);
        assert!((SineFade::ease(1.0, 0.0, 0.5) - 0.5).abs() < 1e-6);
        assert!(SineFade::ease(1.0, 0.0, 1.0).abs() < 1e-6);
        // Slower at the ends than a straight line.
        assert!(SineFade::ease(0.0, 1.0, 0.1) < 0.1);
    }

    #[test]
    fn a_fade_retargeted_starts_again_from_its_level_and_ends_on_the_target() {
        let mut fade = SineFade::settled(1.0);
        fade.retarget(0.0);
        fade.advance(FADE_SECONDS / 2.0);
        assert!((fade.level - 0.5).abs() < 1e-6);
        fade.advance(FADE_SECONDS);
        assert_eq!(fade.level, 0.0);
        let level = fade.level;
        fade.advance(1.0);
        assert_eq!(fade.level, level);
    }

    /// 0x005D2E0A: a loaded room's fade advances by the frame's seconds, easing toward its target and arriving after
    /// [`FADE_SECONDS`].
    #[test]
    fn update_darkness_advances_the_fade_by_the_frames_seconds() {
        let mut fade = SineFade::settled(0.0);
        fade.retarget(DARK_SEEN_BEFORE);
        fade.advance(FADE_SECONDS / 2.0);
        assert!((fade.level - DARK_SEEN_BEFORE / 2.0).abs() < 1e-6);
        fade.advance(FADE_SECONDS / 2.0);
        assert_eq!(fade.level, DARK_SEEN_BEFORE);
    }

    /// 0x005D2E0F, 0x005D2835: the darkness given to the room is the fade's level, and the room is shown by that level.
    #[test]
    fn update_darkness_gives_the_room_its_fades_level() {
        let mut fade = SineFade::settled(0.0);
        fade.retarget(1.0);
        fade.advance(FADE_SECONDS / 2.0);
        assert!((fade.level - 0.5).abs() < 1e-6);
        assert!(room_shown(fade.level));
    }

    /// 0x005D2843-0x005D285B: Show(darkness != 1.0): a room fully dark is hidden.
    #[test]
    fn update_darkness_hides_a_room_fully_dark() {
        assert!(!room_shown(DARK_HIDDEN));
        assert!(!room_shown(SineFade::settled(1.0).level));
    }

    /// Show(darkness != 1.0): any darkness below 1 is shown, seen before's 0.7 too; a room fading to black is drawn until its
    /// fade ends, and one fading out of black is drawn from its first step.
    #[test]
    fn update_darkness_shows_a_room_below_fully_dark() {
        assert!(room_shown(0.0));
        assert!(room_shown(DARK_SEEN_BEFORE));
        assert!(room_shown(0.999));
        let mut fade = SineFade::settled(0.0);
        fade.retarget(1.0);
        fade.advance(FADE_SECONDS * 0.99);
        assert!(room_shown(fade.level), "still fading toward black");
        fade.advance(FADE_SECONDS);
        assert!(!room_shown(fade.level), "the fade ended at exactly 1");
        fade.retarget(0.0);
        fade.advance(0.01);
        assert!(room_shown(fade.level), "out of black from the first step");
    }

    #[test]
    fn a_room_fades_toward_black_unseen_dim_seen_before_and_clear_in_view() {
        assert_eq!(dark_target(Some(NEVER_SEEN)), 1.0);
        assert_eq!(dark_target(Some(SEEN_BEFORE)), DARK_SEEN_BEFORE);
        assert_eq!(dark_target(Some(IN_VIEW)), 0.0);
        assert_eq!(dark_target(None), 0.0);
    }

    #[test]
    fn a_neighbour_without_connections_is_seen_through_any_door() {
        let g = graph(&[(1, &[2]), (2, &[])], &[]);
        assert_eq!(rooms_in_view(&g, &|_, _| true, &[1]), vec![1, 2]);
    }

    #[test]
    fn a_walk_over_connections_stops_at_a_door_that_blocks() {
        // 1 sees 2 and 3; 2 connects to 3 and 1: 3 is behind 2.
        let g = graph(
            &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])],
            &[(1, &[2]), (2, &[1, 3]), (3, &[2])],
        );
        let shut = |a: i32, b: i32| (a.min(b), a.max(b)) == (2, 3);
        assert_eq!(rooms_in_view(&g, &shut, &[1]), vec![1, 2]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1, 2, 3]);
    }

    #[test]
    fn a_room_passed_through_must_be_seen_by_the_origin() {
        // 3 is reached only through 2, which 1 does not see.
        let g = graph(&[(1, &[3]), (2, &[]), (3, &[])], &[(1, &[2]), (2, &[3]), (3, &[2])]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1]);
    }

    /// The perception's room walk (#213): a hostile in a room behind a closed registered door is not reached; the same
    /// door open, or a second door of the pair open, lets the walk through (0x00686A70's step).
    #[test]
    fn a_closed_registered_door_stops_the_hostiles_room_walk() {
        // The tower basement's 1291 and 1278: each sees the other, connected through a door of the pair (1278, 1291).
        let g = graph(&[(1291, &[1278]), (1278, &[1291])], &[(1291, &[1278]), (1278, &[1291])]);
        let closed = [Door {
            pair: (1278, 1291),
            blocks: true,
        }];
        assert!(!room_test(&g, &|a, b| pair_blocked(&closed, a, b), 1291, 1278));
        let open = [Door {
            pair: (1278, 1291),
            blocks: false,
        }];
        assert!(room_test(&g, &|a, b| pair_blocked(&open, a, b), 1291, 1278));
        let one_open = [
            Door {
                pair: (1278, 1291),
                blocks: true,
            },
            Door {
                pair: (1278, 1291),
                blocks: false,
            },
        ];
        assert!(room_test(&g, &|a, b| pair_blocked(&one_open, a, b), 1291, 1278));
        // No door registered for the pair: the step is taken.
        assert!(room_test(&g, &|a, b| pair_blocked(&[], a, b), 1291, 1278));
    }

    /// `CCArea::GetRoomById` (0x0067B430): an area with no room list (+0x658 null, 0x0067B43B) finds no room for any id.
    #[test]
    fn an_area_without_rooms_finds_no_room_for_any_id() {
        let g = graph(&[], &[]);
        assert!(g.sees(1).is_none());
        assert!(g.sees(0).is_none());
        assert!(!room_test(&g, &|_, _| false, 1, 2));
        assert!(rooms_in_view(&g, &|_, _| false, &[1]).is_empty());
    }

    /// 0x0067B48E-0x0067B491: the room whose id (+0x14) is the one asked for is found, and its callers take it as there.
    #[test]
    fn a_room_with_the_id_asked_for_is_found() {
        let g = graph(&[(1, &[2]), (2, &[])], &[]);
        assert_eq!(g.sees(1), Some(&[2][..]));
        assert_eq!(g.sees(2), Some(&[][..]));
        assert!(room_test(&g, &|_, _| false, 1, 2));
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[1]), vec![1, 2]);
    }

    /// 0x0067B4A3: an id no room has finds none. A party room with no entry adds nothing to the view, and the walk
    /// (0x00686A70) does not go into a connected room that has no entry, though the target lies past it.
    #[test]
    fn an_id_no_room_has_finds_none() {
        let mut g = graph(&[(1, &[3, 4]), (3, &[1])], &[(1, &[4]), (4, &[3]), (3, &[4])]);
        assert!(g.sees(4).is_none());
        assert!(g.sees(5).is_none());
        assert!(rooms_in_view(&g, &|_, _| false, &[5]).is_empty());
        assert!(!room_test(&g, &|_, _| false, 1, 3));
        // Room 4 there: the walk goes through it to 3.
        g.sees.insert(4, vec![]);
        assert!(room_test(&g, &|_, _| false, 1, 3));
    }

    /// CMP [EAX+0x14],EBX: the id is compared exactly, so -1 (no room) finds a room only where one has that id.
    #[test]
    fn the_id_is_compared_exactly_and_minus_one_finds_no_numbered_room() {
        let g = graph(&[(0, &[1]), (1, &[0])], &[(0, &[1])]);
        assert!(g.sees(-1).is_none());
        assert!(rooms_in_view(&g, &|_, _| false, &[-1]).is_empty());
        assert!(!room_test(&g, &|_, _| false, 0, -1));
        let g = graph(&[(-1, &[0]), (0, &[])], &[]);
        assert_eq!(rooms_in_view(&g, &|_, _| false, &[-1]), vec![-1, 0]);
    }

    #[test]
    fn a_placeable_between_two_rooms_is_a_door_when_one_of_its_states_blocks_sight() {
        let mut world = crate::World::default();
        let id = world.add(ObjectType::Placeable, "d", "d", 0, [0.0; 3]);
        let o = world.get_mut(id).unwrap();
        o.appearance = 90;
        o.state.insert(ROOM_1, 7);
        o.state.insert(ROOM_2, 3);
        // State 2 blocks (a shut door's); the door stands in state 0.
        let blocks = |_: i32, s: i32| (s < 12).then_some(s == 2);
        let door = door_of(world.get(id).unwrap(), blocks).unwrap();
        assert_eq!((door.pair, door.blocks), ((3, 7), false));
        world.get_mut(id).unwrap().state.insert(crate::PLACEABLE_STATE, 2);
        assert!(door_of(world.get(id).unwrap(), blocks).unwrap().blocks);
        world.get_mut(id).unwrap().active = false;
        assert!(!door_of(world.get(id).unwrap(), blocks).unwrap().blocks);
        // No state blocks: not a door; a room of -1: not a door.
        assert!(door_of(world.get(id).unwrap(), |_, s| (s < 12).then_some(false)).is_none());
        // One room of -1 still registers (0x00750C19); both -1, or both the same, do not.
        world.get_mut(id).unwrap().state.insert(ROOM_2, -1);
        assert!(door_of(world.get(id).unwrap(), blocks).is_some());
        world.get_mut(id).unwrap().state.insert(ROOM_1, -1);
        assert!(door_of(world.get(id).unwrap(), blocks).is_none());
    }
}

/// A set of up to 128 rooms (`RoomMask`: four u32, bit `index` of the whole). An area holds rooms numbered from 0; an
/// index of -1 (no room) or 128 and over is no bit (`RoomMask::FromIndex` 0x0067A440).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoomMask(pub u128);

impl RoomMask {
    /// Every room: what `IRoomLayout::BuildVisibilityMasks` (0x00A28FC0) writes for a room with no layout to look its
    /// list up in (-1 over the whole mask, 0x00A29097), a terrain chunk's and the layout chunk's.
    pub const ALL: Self = Self(u128::MAX);

    /// `RoomMask::FromIndex` (0x0067A440): the one room's bit; none for -1 or an index outside 0..128.
    pub fn from_index(index: i32) -> Self {
        if (0..128).contains(&index) {
            Self(1u128 << index)
        } else {
            Self(0)
        }
    }

    /// The pair `RoomMask::SetOwn` (0x0067B890) makes: the object's own room (+0x0) and the rooms it counts as in (+0x10),
    /// which start as the own room and are zero for -1 (the exe ORs the own mask into a cleared pair).
    pub fn set_own(index: i32) -> (Self, Self) {
        let own = Self::from_index(index);
        (own, if index == -1 { Self(0) } else { own })
    }
}

#[cfg(test)]
mod room_mask_tests {
    use super::RoomMask;

    /// A room's bit is its number, across the whole 128; "no room" and numbers past the end are the empty set.
    #[test]
    fn a_room_is_its_own_bit_and_no_room_is_empty() {
        assert_eq!(RoomMask::from_index(0).0, 1);
        assert_eq!(RoomMask::from_index(127).0, 1u128 << 127);
        assert_eq!(RoomMask::from_index(-1), RoomMask::default());
        assert_eq!(RoomMask::from_index(128), RoomMask::default());
        assert_eq!(RoomMask::set_own(5), (RoomMask::from_index(5), RoomMask::from_index(5)));
        assert_eq!(RoomMask::set_own(-1), (RoomMask::default(), RoomMask::default()));
    }

    /// `IAreaLayout::RoomAt` 0x005D1E00: the first hit the room list holds (`GetRoomById` 0x005CFAF0), else the layout chunk
    /// (`GetLayoutChunk` 0x005CA100).
    #[test]
    fn area_layout_room_at_takes_the_first_known_hit_else_the_layout_chunk() {
        let known = |room: i32| [7, 9].contains(&room);
        assert_eq!(
            super::room_from_hits(&[3, 9, 7], Some(&known)),
            9,
            "3 is not in the list: the next hit"
        );
        assert_eq!(super::room_from_hits(&[3], Some(&known)), super::LAYOUT_CHUNK);
        assert_eq!(
            super::room_from_hits(&[], Some(&known)),
            super::LAYOUT_CHUNK,
            "a miss answers the layout chunk, not none"
        );
        // A level with no room list here takes its first hit.
        assert_eq!(super::room_from_hits(&[3, 9], None), 3);
    }
}
