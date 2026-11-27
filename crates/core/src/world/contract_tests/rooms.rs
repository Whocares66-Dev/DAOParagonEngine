//! What the party sees of an area's rooms: the rooms in view and the sight walk through the doors registered between
//! rooms, each room's seen state and darkness fade, when they are worked out again (a change of the party's rooms, a
//! door, a cut), and the rooms ever seen.

use super::*;
use crate::world::rooms::RoomSeen::{InView, NeverSeen, SeenBefore};
use crate::world::rooms::{DARK_HIDDEN, DARK_SEEN_BEFORE};

/// When the area's rooms are worked out, the area shall immediately show a room the party sees through no blocking door
/// at darkness 0, one seen before at 0.7, and hide one never seen. [`CCArea::RoomsSeen` 0x006886F0, the pair test
/// 0x00686A70, `CRoom::SetSeen` 0x005D2210, 0x005D2150]
#[test]
fn rooms_are_in_view_seen_before_or_never_seen_and_a_shut_door_hides_only_what_has_no_other_way() {
    let (mut w, _, a, b) = two_areas();
    let shut = door(&mut w, a, SHUT);
    let mut rooms = three_rooms(false);
    rooms_frame(&mut w, a, &mut rooms, &[1], 0.0);
    assert_eq!(
        seen_states(&rooms),
        [Some(InView), Some(InView), Some(NeverSeen)],
        "behind the shut door"
    );
    active_byte(&mut w, shut, false);
    rooms_frame(&mut w, a, &mut rooms, &[3], 0.0);
    active_byte(&mut w, shut, true);
    rooms_frame(&mut w, a, &mut rooms, &[1], 0.0);
    assert_eq!(
        seen_states(&rooms),
        [Some(InView), Some(InView), Some(SeenBefore)],
        "seen once, behind it again"
    );
    door(&mut w, b, SHUT);
    let mut round = three_rooms(true);
    rooms_frame(&mut w, b, &mut round, &[1], 0.0);
    assert_eq!(
        seen_states(&round),
        [Some(InView), Some(InView), Some(InView)],
        "another way round"
    );
    assert_eq!(
        [Some(InView), Some(SeenBefore), Some(NeverSeen)].map(crate::world::rooms::dark_target),
        [0.0, DARK_SEEN_BEFORE, DARK_HIDDEN]
    );
    assert!(!crate::world::rooms::room_shown(DARK_HIDDEN));
}

/// When a frame of the area's rooms comes, the area shall work the seen states out again only if the party's rooms
/// changed, a door was registered or a room-naming placeable's state was set since. [`CCArea::Update` 0x0068AF30,
/// +0x608 set at 0x0068C190 and 0x0074FAF7]
#[test]
fn rooms_are_worked_out_again_only_when_the_partys_rooms_change_a_door_is_registered_or_its_state_set() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = three_rooms(false);
    assert!(rooms_frame(&mut w, a, &mut rooms, &[1], 0.0), "the area as made");
    assert!(
        !rooms_frame(&mut w, a, &mut rooms, &[1], 0.0),
        "the same rooms, no door"
    );
    let shut = door(&mut w, a, SHUT);
    assert!(rooms_frame(&mut w, a, &mut rooms, &[1], 0.0), "a door registered");
    assert_eq!(
        rooms.state_of(3),
        Some(SeenBefore),
        "seen before the door was, behind it now"
    );
    active_byte(&mut w, shut, false);
    assert!(
        !rooms_frame(&mut w, a, &mut rooms, &[1], 0.0),
        "opened behind the area's back"
    );
    assert_eq!(rooms.state_of(3), Some(SeenBefore));
    active_byte(&mut w, shut, true);
    set_door_state(&mut w, shut, OPEN);
    assert!(rooms_frame(&mut w, a, &mut rooms, &[1], 0.0), "a state set on a door");
    assert_eq!(rooms.state_of(3), Some(InView));
}

/// When an area's layout is let go and another shown, the area shall keep the rooms it has ever seen, and one read from
/// a save shall have its saved ones, so a room seen before shows dimmed at once. [`CCArea` +0x460: written at
/// 0x00683C80 as field 0x3E92, read at 0x0068B1B0]
#[test]
fn the_rooms_ever_seen_are_the_areas_kept_while_another_is_shown_and_restored_with_a_saved_area() {
    let (mut w, _, a, b) = two_areas();
    let mut rooms = three_rooms(false);
    rooms_frame(&mut w, a, &mut rooms, &[3], 0.0);
    let mut other = three_rooms(false);
    door(&mut w, b, SHUT);
    rooms_frame(&mut w, b, &mut other, &[1], 0.0);
    assert_eq!(w.rooms_ever_seen(a), [3, 1, 2]);
    assert_eq!(w.rooms_ever_seen(b), [1, 2]);
    door(&mut w, a, SHUT);
    let mut again = three_rooms(false);
    rooms_frame(&mut w, a, &mut again, &[1], 0.0);
    assert_eq!(again.state_of(3), Some(SeenBefore), "shown again: seen before");
    let read = area(&mut w, "c");
    w.restore_rooms_ever_seen(read, vec![3]);
    door(&mut w, read, SHUT);
    let mut restored = three_rooms(false);
    rooms_frame(&mut w, read, &mut restored, &[1], 0.0);
    assert_eq!(restored.state_of(3), Some(SeenBefore), "read from a save");
}

/// A row of the rooms worked out: the layout, the doors shut, the party's rooms, and the rooms in view in the order met.
struct ViewRow {
    name: &'static str,
    sees: &'static [(i32, &'static [i32])],
    connects: &'static [(i32, &'static [i32])],
    shut: &'static [(i32, i32)],
    party: &'static [i32],
    view: &'static [i32],
}

/// When the area's rooms are worked out, the area shall immediately put in view, in this order, each party room once
/// and each room of its visibility list sight reaches; a room not in the layout, none. [`CCArea::RoomsSeen` 0x006886F0,
/// `RoomsConnectedForSight` 0x00687EC0, `CRoom::CanSeeRoom` 0x005D22E0]
#[test]
fn the_rooms_in_view_are_the_partys_and_those_their_lists_reach() {
    let ring: &[(i32, &[i32])] = &[(1, &[3, 2]), (2, &[1, 4]), (3, &[1]), (4, &[2])];
    #[rustfmt::skip]
    let rows = [
        ViewRow { name: "a party room twice, and one the layout lacks", sees: &[(1, &[]), (2, &[])], connects: &[], shut: &[], party: &[1, 9, 1], view: &[1] },
        ViewRow { name: "a shut door between 1 and 3", sees: ring, connects: ring, shut: &[(1, 3)], party: &[1, 2], view: &[1, 2, 4] },
        ViewRow { name: "the door open: 3 met first in 1's list", sees: ring, connects: ring, shut: &[], party: &[1, 2], view: &[1, 3, 2, 4] },
        ViewRow { name: "a neighbour with no connections, whatever the doors", sees: &[(1, &[2]), (2, &[])], connects: &[], shut: &[(1, 2)], party: &[1], view: &[1, 2] },
        ViewRow { name: "behind a room the origin does not see", sees: &[(1, &[3]), (2, &[]), (3, &[])], connects: &[(1, &[2]), (2, &[3]), (3, &[2])], shut: &[], party: &[1], view: &[1] },
        ViewRow { name: "the same origin twice: each walk afresh", sees: &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])], connects: &[(1, &[2]), (2, &[1, 3]), (3, &[2])], shut: &[], party: &[1, 1], view: &[1, 2, 3] },
        ViewRow { name: "room -1 is a room like any other", sees: &[(-1, &[0]), (0, &[])], connects: &[], shut: &[], party: &[-1], view: &[-1, 0] },
        ViewRow { name: "-1 where no room is -1", sees: &[(0, &[1]), (1, &[0])], connects: &[(0, &[1])], shut: &[], party: &[-1], view: &[] },
    ];
    for row in rows {
        let (mut w, _, a, _) = two_areas();
        for &pair in row.shut {
            door_in(&mut w, a, pair, SHUT);
        }
        let mut rooms = layout(row.sees, row.connects);
        assert_eq!(
            rooms_update(&mut w, a, &mut rooms, row.party, false),
            Some(row.view.to_vec()),
            "{}",
            row.name
        );
        for &room in row.view {
            assert_eq!(seen_of(&rooms, &[room]), [Some(InView)], "{}: {room}", row.name);
        }
    }
}

/// When the area's rooms are worked out, the area shall immediately add each room in view to those ever seen once, in
/// the order met, and make every other one seen before and the rest never seen. [`CCArea::RoomsSeen` 0x006886F0;
/// `CRoom::SetSeen` 0x005D2210; +0x460]
#[test]
fn the_rooms_ever_seen_grow_by_the_rooms_in_view_once_each() {
    let (mut w, _, a, _) = two_areas();
    w.restore_rooms_ever_seen(a, vec![5]);
    let mut rooms = layout(&[(1, &[2]), (2, &[1]), (3, &[]), (5, &[])], &[]);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), Some(vec![1, 2]));
    assert_eq!(w.rooms_ever_seen(a), [5, 1, 2]);
    assert_eq!(
        seen_of(&rooms, &[1, 2, 3, 5]),
        [Some(InView), Some(InView), Some(NeverSeen), Some(SeenBefore)]
    );
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[5], false), Some(vec![5]));
    assert_eq!(w.rooms_ever_seen(a), [5, 1, 2], "5 not added twice, 1 and 2 kept");
    assert_eq!(
        seen_of(&rooms, &[1, 2, 3, 5]),
        [Some(SeenBefore), Some(SeenBefore), Some(NeverSeen), Some(InView)]
    );
    assert!(
        rooms.unseen(None, || Some(3)),
        "an object in a room never seen is not drawn"
    );
    assert!(
        !rooms.unseen(Some((1, 3)), || None),
        "a door between a seen room and another is"
    );
}

/// When the party stands in the same rooms in another member order, the area shall immediately work the rooms out again
/// and keep that order as the party's rooms. [`CCArea::Update` 0x0068AF30: the list compare FUN_00633160, 0x0068AFA5..
/// 0x0068AFD0]
#[test]
fn the_same_rooms_in_another_member_order_are_worked_out_again() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1, 2], false), Some(vec![1, 2]));
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[2, 1], false), Some(vec![2, 1]));
    assert_eq!(
        rooms_update(&mut w, a, &mut rooms, &[2, 1], false),
        None,
        "the new order is the one kept"
    );
}

/// If the area's layout has no rooms, then the area shall never set a room's state or the rooms ever seen, keeping the
/// working-out owed. [`CCArea::RoomsSeen` 0x006886F0: `GetRoomCount` 0 at 0x00688724, +0x608 cleared only past it]
#[test]
fn an_area_whose_layout_has_no_rooms_is_left_alone() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[], &[]);
    for _ in 0..2 {
        assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), None);
    }
    assert!(rooms.state.is_empty());
    assert!(w.rooms_ever_seen(a).is_empty());
    let mut later = layout(&[(1, &[])], &[]);
    assert_eq!(
        rooms_update(&mut w, a, &mut later, &[1], false),
        Some(vec![1]),
        "still owed for the same party"
    );
}

/// A row of a room's fade: the party's rooms after, the room, and the darkness it fades to.
struct Fade {
    name: &'static str,
    party: &'static [i32],
    room: i32,
    to: f32,
}

/// When the area's rooms are worked out after the load, the area shall immediately restart each room's fade toward 1
/// never seen, 0.7 seen before or 0 in view, reached 0.7 s on by a sine ease. [`CRoom::SetSeen` 0x005D2210 at
/// 0x00688944, 0x0068897D; `StartDarknessFade` 0x005D2150; `UpdateDarkness` 0x005D2DF0; 0x00B03AA8]
#[test]
fn every_rooms_fade_restarts_toward_its_states_darkness_over_0_7_seconds() {
    use crate::world::rooms::FADE_SECONDS;
    let rows = [
        Fade {
            name: "into view from black",
            party: &[2],
            room: 2,
            to: 0.0,
        },
        Fade {
            name: "seen before",
            party: &[3],
            room: 1,
            to: DARK_SEEN_BEFORE,
        },
        Fade {
            name: "never seen, black already",
            party: &[3],
            room: 2,
            to: DARK_HIDDEN,
        },
    ];
    for row in rows {
        let (mut w, _, a, _) = two_areas();
        let mut rooms = layout(&[(1, &[]), (2, &[]), (3, &[])], &[]);
        rooms_update(&mut w, a, &mut rooms, &[1], false);
        fades(&mut rooms, 0.0);
        let room = row.room;
        let level = darkness(&rooms, room);
        w.mark_rooms_changed(a);
        rooms_update(&mut w, a, &mut rooms, row.party, false);
        assert_eq!(
            fade_of(&rooms, room),
            (level, row.to, 0.0, level),
            "{}: restarted from its level",
            row.name
        );
        fades(&mut rooms, FADE_SECONDS / 2.0);
        let half = (level + row.to) / 2.0;
        assert!(
            (darkness(&rooms, room) - half).abs() < 1e-6,
            "{}: half way at half the length",
            row.name
        );
        fades(&mut rooms, FADE_SECONDS / 2.0);
        assert!((darkness(&rooms, room) - row.to).abs() < 1e-6, "{}", row.name);
        fades(&mut rooms, 1.0);
        assert!((darkness(&rooms, room) - row.to).abs() < 1e-6, "{}: it stays", row.name);
    }
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut rooms, &[1], false);
    fades(&mut rooms, 0.0);
    rooms_update(&mut w, a, &mut rooms, &[2], false);
    fades(&mut rooms, FADE_SECONDS * 0.1);
    assert!(
        darkness(&rooms, 1) < DARK_SEEN_BEFORE * 0.1,
        "slower than a straight line at its start"
    );
}

/// When the area's rooms are first worked out, as it loads, the area shall immediately set each room at its state's
/// darkness, and fade at the later ones. [`GameModeLoading::AreaLoadSteps` 0x006C8EF0 runs the first `RoomsSeen` in game
/// mode 9; `StartDarknessFade` 0x005D2150]
#[test]
fn the_first_working_out_sets_the_darkness_at_once_and_the_later_ones_fade() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut rooms, &[1], false);
    assert_eq!((fade_of(&rooms, 1).3, fade_of(&rooms, 2).3), (0.0, DARK_HIDDEN));
    fades(&mut rooms, 0.0);
    rooms_update(&mut w, a, &mut rooms, &[2], false);
    assert_eq!(
        (fade_of(&rooms, 1), fade_of(&rooms, 2)),
        ((0.0, DARK_SEEN_BEFORE, 0.0, 0.0), (DARK_HIDDEN, 0.0, 0.0, DARK_HIDDEN))
    );
}

/// While the game mode is loading (9), the area shall immediately set each room it works out at its state's darkness,
/// whichever working-out it is. [`CRoom::StartDarknessFade` 0x005D2150: no fade where `GetGameMode() == 9`]
#[test]
fn a_working_out_while_loading_sets_the_darkness_at_once() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut rooms, &[1], false);
    fades(&mut rooms, 0.0);
    in_mode(&mut w, crate::gui::GameMode::Loading);
    rooms_update(&mut w, a, &mut rooms, &[2], false);
    assert_eq!(
        (fade_of(&rooms, 1).3, fade_of(&rooms, 2).3),
        (DARK_SEEN_BEFORE, 0.0),
        "the second working-out, in mode 9"
    );
}

/// A row of a room shown: its darkness, and whether the host shows it.
struct ShownRow {
    name: &'static str,
    darkness: f32,
    shown: bool,
}

/// Whenever a room's darkness is below 1, the area shall show the room, and hide it only at exactly 1. [`CRoom::Show`
/// 0x005D2360; `CRoom::UpdateDarkness` 0x005D2DF0]
#[test]
fn a_room_is_shown_below_full_darkness_and_hidden_at_it() {
    let rows = [
        ShownRow {
            name: "in view",
            darkness: 0.0,
            shown: true,
        },
        ShownRow {
            name: "seen before",
            darkness: DARK_SEEN_BEFORE,
            shown: true,
        },
        ShownRow {
            name: "fading, near black",
            darkness: 0.999,
            shown: true,
        },
        ShownRow {
            name: "never seen",
            darkness: DARK_HIDDEN,
            shown: false,
        },
    ];
    for row in rows {
        assert_eq!(room_shown(row.darkness), row.shown, "{}", row.name);
    }
    use crate::world::rooms::FADE_SECONDS;
    let (mut w, _, a, _) = two_areas();
    let mut fading = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut fading, &[1], false);
    fades(&mut fading, 0.0);
    rooms_update(&mut w, a, &mut fading, &[1], true);
    rooms_update(&mut w, a, &mut fading, &[1], false);
    fades(&mut fading, FADE_SECONDS * 0.99);
    assert!(room_shown(darkness(&fading, 2)), "still fading toward black");
    fades(&mut fading, FADE_SECONDS);
    assert!(!room_shown(darkness(&fading, 2)), "the fade ended at exactly 1");
    rooms_update(&mut w, a, &mut fading, &[2], false);
    fades(&mut fading, 0.01);
    assert!(room_shown(darkness(&fading, 2)), "out of black from the first step");
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut rooms, &[2], false);
    fades(&mut rooms, 0.0);
    rooms_update(&mut w, a, &mut rooms, &[1], false);
    fades(&mut rooms, 0.0);
    assert_eq!(
        rooms.darkness_of_room(Some(crate::world::rooms::LAYOUT_CHUNK)),
        Some(0.0),
        "the layout chunk is never dark"
    );
    assert_eq!(rooms.darkness_of_room(Some(2)), Some(darkness(&rooms, 2)));
    assert_eq!(rooms.darkness_of_room(None), None, "no room");
    assert_eq!(rooms.state_of(1).map(crate::world::rooms::is_room_in_view), Some(true));
    assert_eq!(
        rooms.state_of(2).map(crate::world::rooms::is_room_in_view),
        Some(false),
        "seen before is not in view"
    );
}

/// When a cut starts, the area shall immediately put every room in view at darkness 0 with no object hidden, once for the
/// cut, keeping the rooms ever seen. [`CCArea::SuspendForCutscene` 0x0067C980: the loop over +0x658 to 0x0067C9F2, +0x3FC at
/// 0x0067C9F9; `CCArea::Update` 0x0068AF30: 0x0068AF68]
#[test]
fn a_cut_shows_every_room_once_and_keeps_the_rooms_ever_seen() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut rooms, &[1], false);
    fades(&mut rooms, 0.0);
    hide_object(&mut rooms, 9);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], true), None);
    for room in [1, 2] {
        assert_eq!(
            (rooms.state_of(room), darkness(&rooms, room)),
            (Some(InView), 0.0),
            "room {room}"
        );
    }
    assert_eq!(hidden_objects(&rooms), 0);
    assert_eq!(w.rooms_ever_seen(a), [1]);
    rooms.state.insert(2, NeverSeen);
    assert_eq!(
        rooms_update(&mut w, a, &mut rooms, &[1], true),
        None,
        "skipped while the cut lasts"
    );
    assert_eq!(rooms.state_of(2), Some(NeverSeen), "suspended once, not each frame");
}

/// When a cut ends, the area shall at the next update work the rooms out again, each room fading from darkness 0.
/// [`CCArea::ResumeAfterCutscene` 0x0067CAD0: +0x3FC at 0x0067CADE, `CRoom::SetFadeEnabled` 0x005D2100; +0x608 set by
/// 0x0067C980]
#[test]
fn after_a_cut_the_rooms_are_worked_out_again_fading_from_zero() {
    use crate::world::rooms::FADE_SECONDS;
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[]), (2, &[])], &[]);
    rooms_update(&mut w, a, &mut rooms, &[1], false);
    fades(&mut rooms, 0.0);
    rooms_update(&mut w, a, &mut rooms, &[1], true);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), Some(vec![1]));
    assert_eq!(seen_of(&rooms, &[1, 2]), [Some(InView), Some(NeverSeen)]);
    assert_eq!(fade_of(&rooms, 2).0, 0.0, "from the cut's 0");
    fades(&mut rooms, FADE_SECONDS / 2.0);
    assert!(darkness(&rooms, 2) > 0.0 && darkness(&rooms, 2) < DARK_HIDDEN);
}

/// A row of sight between two rooms: the layout, the steps blocked, the rooms, and whether sight reaches.
struct Sight {
    name: &'static str,
    sees: &'static [(i32, &'static [i32])],
    connects: &'static [(i32, &'static [i32])],
    blocked: &'static [(i32, i32)],
    from: i32,
    to: i32,
    reaches: bool,
}

/// When sight is tested from one room to another, the area shall answer yes for a room seen with no connections, and
/// else walk the connections through seen rooms and unblocked steps to the target. [`CCArea::RoomsConnectedForSight`
/// 0x00687EC0, `WalkRoomsForSight` 0x00686A70, `CRoom::CanSeeRoom` 0x005D22E0]
#[test]
fn sight_reaches_a_seen_unconnected_room_or_one_the_walk_reaches() {
    let tri: &[(i32, &[i32])] = &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])];
    let line: &[(i32, &[i32])] = &[(1, &[2]), (2, &[1, 3]), (3, &[2])];
    #[rustfmt::skip]
    let rows = [
        Sight { name: "itself", sees: &[(1, &[])], connects: &[], blocked: &[(1, 1)], from: 1, to: 1, reaches: true },
        Sight { name: "seen, unconnected, a shut door", sees: &[(1, &[3]), (3, &[])], connects: &[(1, &[]), (3, &[])], blocked: &[(1, 3)], from: 1, to: 3, reaches: true },
        Sight { name: "one way: 2 sees nothing", sees: &[(1, &[2]), (2, &[])], connects: &[], blocked: &[], from: 2, to: 1, reaches: false },
        Sight { name: "unseen, unconnected", sees: &[(1, &[]), (2, &[])], connects: &[], blocked: &[], from: 1, to: 2, reaches: false },
        Sight { name: "unseen, the first step onto it", sees: &[(1, &[]), (2, &[])], connects: &[(1, &[2])], blocked: &[], from: 1, to: 2, reaches: true },
        Sight { name: "the first step onto it, shut", sees: &[(1, &[]), (2, &[])], connects: &[(1, &[2])], blocked: &[(1, 2)], from: 1, to: 2, reaches: false },
        Sight { name: "seen, connected, nothing leading there", sees: &[(1, &[2]), (2, &[1]), (5, &[])], connects: &[(2, &[5]), (5, &[2])], blocked: &[], from: 1, to: 2, reaches: false },
        Sight { name: "through a room the origin sees", sees: tri, connects: line, blocked: &[], from: 1, to: 3, reaches: true },
        Sight { name: "through a room the origin does not see", sees: &[(1, &[3]), (2, &[1, 3]), (3, &[1, 2])], connects: line, blocked: &[], from: 1, to: 3, reaches: false },
        Sight { name: "the target need not be seen", sees: line, connects: line, blocked: &[], from: 1, to: 3, reaches: true },
        Sight { name: "the last step shut", sees: line, connects: line, blocked: &[(2, 3)], from: 1, to: 3, reaches: false },
        Sight { name: "a step shut, round the other way", sees: tri, connects: tri, blocked: &[(1, 2), (2, 3)], from: 1, to: 2, reaches: false },
        Sight { name: "round by an open third room", sees: tri, connects: &[(1, &[2, 3]), (2, &[1, 3]), (3, &[1, 2])], blocked: &[(1, 2), (2, 3)], from: 1, to: 3, reaches: true },
        Sight { name: "a target the layout lacks, connected", sees: &[(1, &[9])], connects: &[(1, &[9])], blocked: &[], from: 1, to: 9, reaches: true },
        Sight { name: "a target the layout lacks, unconnected", sees: &[(1, &[9])], connects: &[], blocked: &[], from: 1, to: 9, reaches: false },
        Sight { name: "past a room the layout lacks", sees: &[(1, &[3, 4]), (3, &[1])], connects: &[(1, &[4]), (4, &[3]), (3, &[4])], blocked: &[], from: 1, to: 3, reaches: false },
        Sight { name: "a ring and a room off nowhere", sees: &[(1, &[2, 3, 4]), (2, &[1, 3]), (3, &[1, 2]), (4, &[3])], connects: &[(1, &[2, 3]), (2, &[3, 1]), (3, &[1, 2]), (4, &[5])], blocked: &[], from: 1, to: 4, reaches: false },
        Sight { name: "a ring and a room off it", sees: &[(1, &[2, 3, 4]), (2, &[1, 3]), (3, &[1, 2]), (4, &[3])], connects: &[(1, &[3, 2]), (2, &[1, 3]), (3, &[2, 1, 4]), (4, &[3])], blocked: &[], from: 1, to: 4, reaches: true },
        Sight { name: "several rooms off", sees: &[(1, &[2, 3, 4]), (2, &[]), (3, &[]), (4, &[])], connects: &[(1, &[2]), (2, &[1, 3]), (3, &[2, 4]), (4, &[3])], blocked: &[], from: 1, to: 4, reaches: true },
        Sight { name: "several rooms off, the last door shut", sees: &[(1, &[2, 3, 4]), (2, &[]), (3, &[]), (4, &[])], connects: &[(1, &[2]), (2, &[1, 3]), (3, &[2, 4]), (4, &[3])], blocked: &[(3, 4)], from: 1, to: 4, reaches: false },
        Sight { name: "the tower basement's door shut", sees: &[(1291, &[1278]), (1278, &[1291])], connects: &[(1291, &[1278]), (1278, &[1291])], blocked: &[(1278, 1291)], from: 1291, to: 1278, reaches: false },
        Sight { name: "the tower basement's door open", sees: &[(1291, &[1278]), (1278, &[1291])], connects: &[(1291, &[1278]), (1278, &[1291])], blocked: &[], from: 1291, to: 1278, reaches: true },
        Sight { name: "no rooms at all", sees: &[], connects: &[], blocked: &[], from: 1, to: 2, reaches: false },
        Sight { name: "-1 is no numbered room", sees: &[(0, &[1]), (1, &[0])], connects: &[(0, &[1])], blocked: &[], from: 0, to: -1, reaches: false },
    ];
    for row in rows {
        let rooms = layout(row.sees, row.connects);
        let blocked = |a: i32, b: i32| row.blocked.contains(&(a.min(b), a.max(b)));
        assert_eq!(
            sight_reaches(&rooms, &blocked, row.from, row.to),
            row.reaches,
            "{}",
            row.name
        );
    }
}

/// A row of the doors of a pair: each door's rooms and state, and whether the step between rooms 3 and 7 is blocked.
struct Pair {
    name: &'static str,
    doors: &'static [((i32, i32), i32)],
    a: i32,
    b: i32,
    blocked: bool,
}

/// When a step between two rooms is taken, the area shall block it only while the pair has a registered door and every
/// one of them blocks, the rooms in either order. [`CCArea::GetDoorsBetweenRooms` 0x00685100, `RegisterDoorBetweenRooms`
/// 0x0068C190, `CCPlaceable::DoorBlocks` 0x0074BCC0]
#[test]
fn a_step_is_blocked_only_while_every_door_of_its_pair_blocks() {
    #[rustfmt::skip]
    let rows = [
        Pair { name: "one shut door", doors: &[((3, 7), SHUT)], a: 3, b: 7, blocked: true },
        Pair { name: "one shut door, the other way", doors: &[((7, 3), SHUT)], a: 7, b: 3, blocked: true },
        Pair { name: "one open door", doors: &[((3, 7), OPEN)], a: 7, b: 3, blocked: false },
        Pair { name: "no door registered", doors: &[], a: 3, b: 7, blocked: false },
        Pair { name: "other pairs' doors shut", doors: &[((3, 8), SHUT), ((2, 7), SHUT)], a: 3, b: 7, blocked: false },
        Pair { name: "other pairs' doors open", doors: &[((3, 7), SHUT), ((3, 8), OPEN), ((7, 8), OPEN)], a: 3, b: 7, blocked: true },
        Pair { name: "three shut", doors: &[((3, 7), SHUT), ((3, 7), SHUT), ((7, 3), SHUT)], a: 7, b: 3, blocked: true },
        Pair { name: "the last open", doors: &[((3, 7), SHUT), ((3, 7), SHUT), ((3, 7), OPEN)], a: 7, b: 3, blocked: false },
        Pair { name: "the first open, a later shut", doors: &[((3, 7), OPEN), ((7, 3), SHUT)], a: 3, b: 7, blocked: false },
        Pair { name: "a door to no room, from the room", doors: &[((7, -1), SHUT)], a: 7, b: -1, blocked: true },
        Pair { name: "a door to no room, from no room", doors: &[((-1, 7), SHUT)], a: -1, b: 7, blocked: true },
        Pair { name: "a door to no room is no door of (7, 8)", doors: &[((7, -1), SHUT)], a: 7, b: 8, blocked: false },
    ];
    for row in rows {
        let (mut w, _, a, _) = two_areas();
        for &(pair, state) in row.doors {
            door_in(&mut w, a, pair, state);
        }
        assert_eq!(step_blocked(&w, a, row.a, row.b), row.blocked, "{}", row.name);
    }
}

/// When a placeable between two rooms enters an area, the area shall immediately register it as their door, blocking
/// while active in a state that blocks sight, a gone one dropped. [`CCPlaceable::SetLocation` 0x00750B10: 0x00750BE5,
/// 0x00750C19; `CCArea::RegisterDoorBetweenRooms` 0x0068C190; `GetDoorsBetweenRooms` 0x00685100: `GetPlaceableById`
/// null left out]
#[test]
fn a_placeable_between_two_rooms_is_registered_as_their_door() {
    let (mut w, _, a, _) = two_areas();
    let shut = door_in(&mut w, a, (7, 3), SHUT);
    door_in(&mut w, a, (5, 5), SHUT);
    door_in(&mut w, a, (-1, -1), SHUT);
    door_in(&mut w, a, (-1, 4), OPEN);
    assert_eq!(
        doors_of(&w, a),
        [((-1, 4), false), ((3, 7), true)],
        "same rooms or both -1: no door"
    );
    active_byte(&mut w, shut, false);
    assert_eq!(
        doors_of(&w, a),
        [((-1, 4), false), ((3, 7), false)],
        "an inactive door blocks nothing"
    );
    destroyed(&mut w, shut);
    assert_eq!(doors_of(&w, a), [((-1, 4), false)], "a door gone is left out");
    assert!(!step_blocked(&w, a, 3, 7));
}

/// When a door is registered between two rooms, the area shall at its next update work its rooms out again for the same
/// party, through that door. [`CCArea::RegisterDoorBetweenRooms` 0x0068C190 setting +0x608; `CCArea::Update` 0x0068AF30 at
/// 0x0068AFBD]
#[test]
fn a_door_registered_works_the_rooms_out_again_through_it() {
    let (mut w, _, a, _) = two_areas();
    let mut rooms = layout(&[(1, &[2]), (2, &[1])], &[(1, &[2]), (2, &[1])]);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), Some(vec![1, 2]));
    fades(&mut rooms, 0.0);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), None);
    door_in(&mut w, a, (2, 1), SHUT);
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), Some(vec![1]));
    assert_eq!(rooms_update(&mut w, a, &mut rooms, &[1], false), None, "nothing since");
    door_in(&mut w, a, (1, 2), SHUT);
    assert_eq!(
        rooms_update(&mut w, a, &mut rooms, &[1], false),
        Some(vec![1]),
        "a second door of the pair too"
    );
}

/// A row of the party's rooms: each member's room in the party's order, and the rooms gathered.
struct Gathered {
    name: &'static str,
    members: &'static [Option<i32>],
    rooms: &'static [i32],
}

/// When the area gathers the party's rooms, the area shall immediately take each member's room once in the party's order,
/// a dead or inactive member's too, and none for a member in no room. [`CCParty::GatherMemberRooms` 0x00635FD0 at
/// 0x0068AF97]
#[test]
fn the_partys_rooms_are_each_members_once_in_the_partys_order() {
    let rows = [
        Gathered {
            name: "two in one room, one in none",
            members: &[Some(4), Some(4), None],
            rooms: &[4],
        },
        Gathered {
            name: "only one in no room",
            members: &[None],
            rooms: &[],
        },
        Gathered {
            name: "the party's order",
            members: &[Some(2), Some(1), Some(2)],
            rooms: &[2, 1],
        },
    ];
    for row in rows {
        assert_eq!(members_rooms(row.members), row.rooms, "{}", row.name);
    }
}
