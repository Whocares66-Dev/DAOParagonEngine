//! A placeable placed in its area and kept there: its placing (`SetLocation` 0x00750B10: SPAWN, the door between its
//! rooms), the pick (`IsPickable` 0x00750ED0), the frame update's rooms (`AIUpdate` 0x0074D8C0), its update level
//! (0x0074D840) and its turn (`SetFacingAngle` 0x0074BB10, `UpdateTurn` 0x0074CE50).

use super::*;
use crate::world::objects::placeables::{
    chosen_ai_level, is_pickable, placeable_ai_update_parts, placeable_set_facing_angle, placeable_update_turn,
};
use crate::world::rooms::RoomSeen::{InView, NeverSeen, SeenBefore};
use crate::world::rooms::{RoomSeen, RoomVisibility, SineFade, door_of, placeable_room_in_view, room_seen_state};

/// When a placeable is placed, the placeable shall be the door between its two rooms exactly when they are not both -1
/// and differ and some state of its whole table blocks sight. [CCPlaceable::SetLocation 0x00750B10: 0x00750BD8,
/// 0x00750BE5, 0x00750C0E, 0x00750C19]
#[test]
fn a_placeable_is_the_door_between_two_different_rooms_when_a_state_blocks() {
    // State 10 lies beyond the eight states the first port scanned.
    let cases = [
        ([7, 3], Some(10), Some((3, 7))),
        ([7, -1], Some(10), Some((-1, 7))),
        ([-1, -1], Some(10), None),
        ([4, 4], Some(10), None),
        ([7, 3], None, None),
    ];
    for (rooms, blocking, expected) in cases {
        let (mut w, p) = made_of(90);
        words(&mut w, p).rooms.room_1 = rooms[0];
        words(&mut w, p).rooms.room_2 = rooms[1];
        let blocks =
            |appearance, state| (appearance == 90 && (0..12).contains(&state)).then_some(Some(state) == blocking);
        assert_eq!(
            door_of(w.placeable(p), w.model_state(p).unwrap(), blocks),
            expected,
            "rooms {rooms:?}, blocking state {blocking:?}"
        );
    }
    let (mut w, p) = made_of(90);
    words(&mut w, p).rooms.room_1 = 7;
    words(&mut w, p).rooms.room_2 = 3;
    assert!(
        door_of(w.placeable(p), w.model_state(p).unwrap(), |_, _| None).is_none(),
        "no state table"
    );
}

/// SetLocation (0x00750B10) registers by the room pair and BlockVis alone once the state
/// table exists. ReadFields (0x00750370) looks up a controller even for appearance zero.
#[test]
fn a_blocking_controller_at_appearance_zero_registers_a_door() {
    let (mut w, p) = made_of(0);
    words(&mut w, p).rooms.room_1 = 7;
    words(&mut w, p).rooms.room_2 = 3;
    let blocks = |appearance, state| (appearance == 0 && (0..12).contains(&state)).then_some(state == 10);
    assert_eq!(door_of(w.placeable(p), w.model_state(p).unwrap(), blocks), Some((3, 7)));
}

/// When a placeable is first placed in an area, the placeable shall immediately mark its first entry and queue one
/// SPAWN to itself if event 3 is enabled. [CCPlaceable::SetLocation 0x00750B10: 0x00750B3C, 0x00750B8D..0x00750BB1,
/// 0x00750BBB]
#[test]
fn a_placeables_first_placing_queues_spawn_once() {
    let spawned = |w: &World, p: u32| w.lifecycle(p).map(|l| l.spawned);
    let (mut w, p) = made_of(1);
    let area = w.place(p).unwrap().area;
    let other = area_of(&mut w);
    place(&mut w, p, OBJECT_INVALID);
    assert_eq!((spawns(&w), spawned(&w, p)), (vec![], Some(false)), "no area");
    place(&mut w, p, area);
    assert_eq!(spawns(&w), [p], "into the area it is in already");
    assert_eq!(spawned(&w, p), Some(true));
    place(&mut w, p, other);
    assert_eq!(spawns(&w), [p], "one SPAWN for two entries");
    let off = made_in(&mut w, area);
    w.script_state_mut(off).unwrap().disabled_events.insert(3);
    place(&mut w, off, other);
    assert_eq!(spawned(&w, off), Some(true), "marked though nothing was queued");
    w.script_state_mut(off).unwrap().disabled_events.clear();
    place(&mut w, off, area);
    assert_eq!(spawns(&w), [p], "the one switched off never spawns");
}

/// Whenever the pick asks a placeable, the placeable shall answer pickable exactly when it is interactive and its
/// rooms' state is in view; before its first update, the placeable's rooms' state shall be in view.
/// [CCPlaceable::IsPickable 0x00750ED0: 0x00750ED7, 0x00750EDE, 0x00750EE4, 0x00750EE6; InitFields 0x0074EA90:
/// 0x0074EFB2]
#[test]
fn a_placeable_is_pickable_interactive_and_in_view() {
    #[rustfmt::skip]
    let cases = [("in view", 1, Some(InView), true), ("seen before", 1, Some(SeenBefore), false), ("never seen", 1, Some(NeverSeen), false), ("never updated", 1, None, true), ("never updated, not interactive", 0, None, false), ("not interactive, in view", 0, Some(InView), false), ("not interactive, seen before", 0, Some(SeenBefore), false), ("not interactive, never seen", 0, Some(NeverSeen), false)];
    for (case, interactive, seen_state, pickable) in cases {
        let (mut w, p) = made_of(1);
        standing_of(&mut w, p).interaction.interactive = interactive != 0;
        // Never updated: the state as made, which `InitFields` (0x0074EA90) stores as 1, in view (0x0074EFB2).
        if let Some(state) = seen_state {
            w.placeable_mut(p).unwrap().rooms.seen = state;
        }
        assert_eq!(is_pickable(w.placeable(p), seen_standing(&w, p)), pickable, "{case}");
    }
}

/// The rooms a requirement names, and a number no room of the area has.
const A: i32 = 1;
const B: i32 = 2;
const NO_ROOM: i32 = 9;

/// A placeable whose RoomIDs are `ids` (-1 none), as made in an area of its own.
fn in_rooms(ids: [i32; 2]) -> (World, u32) {
    let (mut w, p) = made();
    words(&mut w, p).rooms.room_1 = ids[0];
    words(&mut w, p).rooms.room_2 = ids[1];
    (w, p)
}

/// An area's rooms in their states and darknesses.
fn rooms(states: &[(i32, RoomSeen)], dark: &[(i32, f32)]) -> RoomVisibility {
    let mut vis = RoomVisibility {
        engaged: true,
        ..Default::default()
    };
    vis.state.extend(states.iter().copied());
    for &(room, d) in dark {
        vis.dark.insert(room, SineFade::settled(d));
    }
    vis
}

/// The component update called by the engine's world::rooms::placeables system.
fn update_rooms(w: &mut World, vis: &RoomVisibility, p: u32, door: bool, room: Option<i32>) -> Option<f32> {
    use crate::world::objects::placeable::Placeable;
    use crate::world::state::object::model_state::ModelState;
    let entity = w.entity_of(p).unwrap();
    let in_area = w
        .get(w.place(p).unwrap().area)
        .is_some_and(|o| o.kind == ObjectType::Area);
    let ecs = w.ecs_mut();
    let mut parts = ecs.query::<(&mut ModelState, &mut Placeable)>();
    let (mut model, mut placeable) = parts.get_mut(ecs, entity).unwrap();
    placeable_ai_update_parts(vis, in_area, door, room, true, Some(&mut model), Some(&mut placeable))
}

/// When a placeable's frame update runs, the placeable shall immediately store its rooms' seen state: a door's the
/// better of its two rooms', any other's its own room's. [CCPlaceable::AIUpdate 0x0074D8C0: 0x0074D8DD, 0x0074D8EB,
/// 0x0074D8FF, 0x0074D968..0x0074D9C2, 0x0074DA19; SetRoomSeenState 0x0074BDE0]
#[test]
fn a_placeables_frame_update_stores_its_rooms_seen_state() {
    struct Case {
        name: &'static str,
        ids: [i32; 2],
        door: bool,
        states: &'static [(i32, RoomSeen)],
        stands_in: Option<i32>,
        stored: RoomSeen,
    }
    #[rustfmt::skip]
    const fn row(name: &'static str, ids: [i32; 2], door: bool, states: &'static [(i32, RoomSeen)], stands_in: Option<i32>, stored: RoomSeen) -> Case {
        Case { name, ids, door, states, stands_in, stored }
    }
    #[rustfmt::skip]
    let cases = [
        row("a door, its first room in view", [A, B], true, &[(A, InView), (B, NeverSeen)], None, InView),
        row("a door, its second room in view", [A, B], true, &[(A, SeenBefore), (B, InView)], None, InView),
        row("a door, the second of -1", [A, -1], true, &[(A, InView)], None, InView),
        row("a door, the first of -1", [-1, B], true, &[(B, InView)], None, InView),
        row("a door, the second seen before", [A, B], true, &[(A, NeverSeen), (B, SeenBefore)], None, SeenBefore),
        row("a door, the first seen before", [A, B], true, &[(A, SeenBefore), (B, NeverSeen)], None, SeenBefore),
        row("a door, neither seen", [A, B], true, &[(A, NeverSeen), (B, NeverSeen)], None, NeverSeen),
        row("a door, -1 adds nothing", [A, -1], true, &[(A, NeverSeen), (B, InView)], None, NeverSeen),
        row("a door, a RoomID of no room: the other", [A, NO_ROOM], true, &[(A, SeenBefore)], None, SeenBefore),
        row("a door, the first of no room", [NO_ROOM, A], true, &[(A, InView)], None, InView),
        row("a door standing in a room in view is not shown by it", [NO_ROOM, A], true, &[(A, NeverSeen), (B, InView)], Some(B), NeverSeen),
        row("no door: its room in view, its RoomIDs aside", [B, B], false, &[(A, InView), (B, NeverSeen)], Some(A), InView),
        row("no door: its room seen before", [-1, -1], false, &[(A, SeenBefore), (B, InView)], Some(A), SeenBefore),
        row("no door: its room never seen", [B, -1], false, &[(A, NeverSeen), (B, InView)], Some(A), NeverSeen),
        row("no door, in no room", [A, -1], false, &[(A, InView)], None, NeverSeen),
    ];
    for case in cases {
        let (mut w, p) = in_rooms(case.ids);
        update_rooms(&mut w, &rooms(case.states, &[]), p, case.door, case.stands_in);
        assert_eq!(room_seen_state(w.placeable(p)), case.stored, "{}", case.name);
    }
    // In no area (its area the module): never seen, not shown, no darkness asked.
    for door in [true, false] {
        let mut w = World::default();
        let module = w.module();
        let p = made_in(&mut w, module);
        words(&mut w, p).rooms.room_1 = A;
        words(&mut w, p).rooms.room_2 = B;
        w.model_state_mut(p).unwrap().shown_in_room = true;
        let vis = rooms(&[(A, InView), (B, InView)], &[(A, 0.5)]);
        assert_eq!(update_rooms(&mut w, &vis, p, door, Some(A)), None);
        assert_eq!(
            (room_seen_state(w.placeable(p)), w.model_state(p).unwrap().shown_in_room),
            (NeverSeen, false),
            "door {door}"
        );
    }
}

/// When a placeable's frame update runs, the placeable shall immediately be shown for rooms in view or seen before and
/// hidden for never seen, whatever a cut set, answering in view for in view alone. [CCPlaceable::AIUpdate 0x0074D8C0:
/// 0x0074D9CB..0x0074DA10, 0x0074DA19; slot 0x1A4 0x0074CA70; SuspendForCutscene 0x0067C980]
#[test]
fn a_placeable_is_shown_for_rooms_in_view_or_seen_before() {
    use crate::world::creature::room_visibility::{holder_emits, shown_in_its_room, suspend_for_cutscene};
    for door in [true, false] {
        for (state, shown) in [(InView, true), (SeenBefore, true), (NeverSeen, false)] {
            let (mut w, p) = in_rooms([A, B]);
            w.model_state_mut(p).unwrap().shown_in_room = !shown;
            let vis = rooms(&[(A, state), (B, NeverSeen)], &[]);
            update_rooms(&mut w, &vis, p, door, Some(A));
            assert_eq!(w.model_state(p).unwrap().shown_in_room, shown, "door {door}, {state:?}");
            assert_eq!(
                (shown_in_its_room(&w, &vis, p), holder_emits(&w, Some(p))),
                (shown, shown),
                "drawn and emitting, {state:?}"
            );
            assert_eq!(placeable_room_in_view(w.placeable(p)), state == InView, "{state:?}");
        }
    }
    let (mut w, p) = in_rooms([-1, -1]);
    w.model_state_mut(p).unwrap().shown_in_room = true;
    update_rooms(&mut w, &rooms(&[(A, InView)], &[]), p, false, None);
    assert!(!w.model_state(p).unwrap().shown_in_room, "no door and no room");
    let (mut w, p) = in_rooms([A, B]);
    update_rooms(&mut w, &rooms(&[(A, InView)], &[]), p, true, None);
    assert!(
        w.model_state(p).unwrap().shown_in_room,
        "a door needs no room of its own"
    );
    // A cut's suspension is replaced by the next update.
    let (mut w, p) = in_rooms([A, B]);
    let area = w.place(p).unwrap().area;
    suspend_for_cutscene(&mut w, area, true);
    assert!(w.model_state(p).unwrap().shown_in_room);
    update_rooms(&mut w, &rooms(&[(A, NeverSeen), (B, NeverSeen)], &[]), p, true, None);
    assert!(!w.model_state(p).unwrap().shown_in_room);
    suspend_for_cutscene(&mut w, area, false);
    update_rooms(&mut w, &rooms(&[(A, InView)], &[]), p, true, None);
    assert!(w.model_state(p).unwrap().shown_in_room);
}

/// When a placeable that is no door has its frame update, the placeable shall immediately keep its room's darkness and
/// answer it for its tint when it moved by more than 1e-6. [CCPlaceable::AIUpdate 0x0074D8C0: 0x0074D905..0x0074D95A;
/// InitFields 0x0074EE0C; 0x00B1BC9C; Object::SetTintAlpha 0x00546970]
#[test]
fn a_placeables_tint_follows_its_rooms_darkness_on_a_change() {
    let (mut w, p) = in_rooms([-1, -1]);
    assert_eq!(w.placeable(p).unwrap().room_darkness, 0.0);
    let at = |d: f32| rooms(&[(A, InView)], &[(A, d)]);
    let seen = || rooms(&[(A, SeenBefore)], &[(A, 0.7)]);
    let steps = [
        ("0 from 0", at(0.0), Some(A), None, 0.0),
        ("within tolerance", at(0.5e-6), Some(A), None, 0.0),
        ("at tolerance", at(1e-6), Some(A), None, 0.0),
        ("past tolerance", at(1.1e-6), Some(A), Some(1.1e-6), 1.1e-6),
        ("seen before", seen(), Some(A), Some(0.7), 0.7),
        ("unchanged", seen(), Some(A), None, 0.7),
        ("fading", at(0.35), Some(A), Some(0.35), 0.35),
        ("lit", at(0.0), Some(A), Some(0.0), 0.0),
        ("a move", at(0.5), Some(A), Some(0.5), 0.5),
        ("in no room", at(0.25), None, None, 0.5),
    ];
    for (step, vis, room, tint, kept) in steps {
        assert_eq!(update_rooms(&mut w, &vis, p, false, room), tint, "{step}");
        assert_eq!(w.placeable(p).unwrap().room_darkness, kept, "{step}");
    }
    let (mut w, p) = in_rooms([A, -1]);
    assert_eq!(update_rooms(&mut w, &at(0.5), p, true, Some(A)), None, "a door");
    assert_eq!(w.placeable(p).unwrap().room_darkness, 0.0);
}

/// Whenever a placeable's update level is chosen, the placeable shall take -1 inactive, 1 active, alive and in the
/// controlled creature's area, and 0 otherwise. [CCPlaceable 0x0074D840]
#[test]
fn a_placeables_update_level_follows_its_activity_life_and_area() {
    #[rustfmt::skip]
    let cases = [((false, false, true), -1), ((true, false, true), 1), ((true, true, true), 0), ((true, false, false), 0)];
    for ((active, dead, in_controlled_area), level) in cases {
        assert_eq!(
            chosen_ai_level(active, dead, in_controlled_area),
            level,
            "active {active}, dead {dead}, controlled area {in_controlled_area}"
        );
    }
}

/// A placeable facing `from`, told by SetFacingAngle to turn to `to`.
fn turned(from: f32, to: f32) -> (World, u32) {
    let (mut w, p) = made();
    w.place_mut(p).unwrap().set_facing(from);
    placeable_set_facing_angle(&mut w, p, to);
    (w, p)
}

/// When SetFacingAngle is called, the placeable shall immediately keep the angle as its target, a later one replacing
/// it, and begin turning, its facing unchanged until an update. [CCPlaceable::SetFacingAngle 0x0074BB10: 0x0074BB14,
/// 0x0074BB1B]
#[test]
fn set_facing_angle_keeps_the_target_and_begins_the_turn() {
    let (mut w, p) = made();
    w.place_mut(p).unwrap().set_facing(30.0);
    let before = w.place(p).unwrap().facing();
    assert!(!turning(&w, p));
    placeable_set_facing_angle(&mut w, p, 100.0);
    assert!(turning(&w, p));
    assert_eq!(w.place(p).unwrap().facing(), before, "unchanged until an update");
    let (mut w, p) = turned(10.0, 50.0);
    placeable_set_facing_angle(&mut w, p, 120.0);
    placeable_update_turn(&mut w, &turn_rate(0.0), p, 0.1);
    assert!(
        (w.place(p).unwrap().facing() - 120.0).abs() < 1e-3,
        "the later target replaces the earlier"
    );
}

/// When a turning placeable's update runs, the placeable shall turn by its TurnRate times the time toward its target
/// the nearer way, landing on it. [CCPlaceable::UpdateTurn 0x0074CE50: 0x0074CE64, 0x0074CEDE, 0x0074CEF0, 0x0074CEF2,
/// 0x0074CEFB, 0x0074CF14, 0x0074CF37; Angle::Wrap 0x004EDD70; ReadFields 0x007508B9]
#[test]
fn a_placeable_turns_at_its_rate_the_nearer_way_to_its_target() {
    struct Case {
        name: &'static str,
        from: f32,
        to: Option<f32>,
        rate: Option<f32>,
        dt: f32,
        facing: f32,
        still: bool,
    }
    const fn row(
        name: &'static str,
        from: f32,
        to: Option<f32>,
        rate: Option<f32>,
        dt: f32,
        facing: f32,
        still: bool,
    ) -> Case {
        Case {
            name,
            from,
            to,
            rate,
            dt,
            facing,
            still,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("not turning: left alone", 30.0, None, Some(90.0), 0.1, 30.0, false),
        row("at its rate", 10.0, Some(50.0), Some(90.0), 0.1, 19.0, true),
        row("across north, the nearer way", 350.0, Some(20.0), Some(90.0), 0.1, -1.0, true),
        row("never past the target, still turning", 0.0, Some(5.0), Some(90.0), 1.0, 5.0, true),
        row("nothing left ends the turn", 0.0, Some(0.0), Some(90.0), 0.1, 0.0, false),
        row("no TurnRate cell: at once", 0.0, Some(135.0), None, 0.016, 135.0, false),
        row("a rate below 0: at once", 0.0, Some(-60.0), Some(-5.0), 0.016, -60.0, false),
        row("a half turn of 180 turns positive", 0.0, Some(180.0), Some(90.0), 0.1, 9.0, true),
        row("a half turn of -180 turns negative", 0.0, Some(-180.0), Some(90.0), 0.1, -9.0, true),
    ];
    for case in cases {
        let (mut w, p) = made();
        w.place_mut(p).unwrap().set_facing(case.from);
        if let Some(to) = case.to {
            placeable_set_facing_angle(&mut w, p, to);
        }
        let table = case.rate.map(turn_rate);
        placeable_update_turn(
            &mut w,
            table.as_ref().map_or(&crate::game::NO_TABLES as &dyn Data, |t| t),
            p,
            case.dt,
        );
        assert!(
            (w.place(p).unwrap().facing() - case.facing).abs() < 1e-3,
            "{}: {}",
            case.name,
            w.place(p).unwrap().facing()
        );
        assert_eq!(turning(&w, p), case.still, "{}", case.name);
    }
    let (mut w, p) = turned(0.0, f32::NAN);
    placeable_update_turn(&mut w, &turn_rate(90.0), p, 0.1);
    assert!(!turning(&w, p), "a NaN angle left ends the turn");
}

/// Whenever a placeable's facing in the game's degrees is turned into a direction on the ground, the placeable shall
/// take 0 along +y. [Vector3::FromAngle 0x004EAE30]
#[test]
fn a_facing_of_0_is_along_plus_y() {
    let Vec2 { x, y } = crate::world::doors::facing_direction(0.0);
    assert!(x.abs() < 1e-6 && (y - 1.0).abs() < 1e-6);
}
