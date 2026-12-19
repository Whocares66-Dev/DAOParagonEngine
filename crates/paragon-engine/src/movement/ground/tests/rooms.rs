use super::*;

#[test]
fn no_room_list_passes_everyone() {
    let (w, a, b) = two();
    assert!(scene(&[]).views(&w, a, b));
}

/// #240: in a chunked area every chunk's masks are all ones (0x005C8EFE), so a creature in one chunk views a
/// creature in any other, though a chunk's `.rml` lists no room it sees; one in no room (out of every area) is not
/// viewed.
#[test]
fn a_chunk_views_every_chunk() {
    let (mut w, a, b) = two();
    let g = scene_of(true, &[(65546, &[]), (65547, &[])]);
    put(&g, &w, &[(a, 65546), (b, 65547)]);
    assert!(g.views(&w, a, b));
    assert!(g.views(&w, b, a));
    w.put_in_area(b, OBJECT_INVALID);
    assert!(!g.views(&w, a, b), "a candidate in no room");
    assert!(!g.views(&w, b, a), "a perceiver in no room");
}

/// `CRoom::SeesRoom` 0x00A285D0 answers false for no other room before any mask is read (0x00A285D6, 0x00A285EC): a
/// creature in no room is viewed by no one, not even from the layout chunk, whose seen half is every bit.
#[test]
fn sees_room_answers_false_for_no_other_room() {
    let (mut w, a, b) = two();
    let area = w.place(b).unwrap().area;
    let g = scene_of(false, &[(1101, &[1103]), (1103, &[])]);
    put(&g, &w, &[(a, LAYOUT_CHUNK), (b, 1103)]);
    w.put_in_area(b, OBJECT_INVALID);
    assert!(!g.views(&w, a, b));
    put(&g, &w, &[(a, 1101)]);
    assert!(!g.views(&w, a, b));
    w.put_in_area(b, area);
    assert!(g.views(&w, a, b), "the same pair with the other in a listed room");
}

/// Indoors the masks are the layout's: a room views its own and those its `.rml` lists (0x005C87F0).
#[test]
fn a_room_views_its_own_and_those_it_lists() {
    let (w, a, b) = two();
    let g = scene_of(false, &[(1101, &[1103]), (1103, &[]), (1325, &[])]);
    put(&g, &w, &[(a, 1101), (b, 1325)]);
    assert!(!g.views(&w, a, b));
    put(&g, &w, &[(b, 1103)]);
    assert!(g.views(&w, a, b));
    assert!(!g.views(&w, b, a), "1103 lists no room");
    put(&g, &w, &[(b, 1101)]);
    assert!(g.views(&w, b, a));
}

#[test]
fn install_data_reads_seen_and_own_masks_from_the_worlds_ground() {
    use paragon_core::world::game::Data;

    let Some(install) = crate::test_support::install() else {
        return;
    };
    let data = InstallData::new(&install, None);
    let (mut w, a, b) = two();
    let ground = scene_of(false, &[(1101, &[1103]), (1103, &[])]);
    put(&ground, &w, &[(a, 1101), (b, 1103)]);
    w.ecs_mut().insert_resource(ground);

    // Room 1101 sees both rooms, but an occupant belongs only to its own room.
    assert_eq!(data.room_masks(&w, a).own, RoomMask(0b01));
    assert_eq!(data.room_masks(&w, b).own, RoomMask(0b10));
    assert_eq!(data.room_masks(&w, a).seen, RoomMask(0b11));
    assert_eq!(data.room_masks(&w, b).seen, RoomMask(0b10));
}

/// An empty room array builds no masks (0x005C87FF); with static physics loaded in an interior
/// (`LoadInteriorRooms` 0x005C8F90 clears `layoutChunk` to null), `RoomAt` answers no room so the area query refuses
/// every pair (0x00685B50). On a chunked exterior (or in degraded no-physics mode such as `PARAGON_NO_GROUND`),
/// `RoomAt` falls back to the layout chunk whose masks are all ones.
#[test]
fn build_room_masks_builds_nothing_for_no_rooms() {
    let (w, a, b) = two();
    let interior_static = Ground::empty_static();
    assert_eq!(interior_static.room_at([0.0; 3]), None);
    assert!(!interior_static.views(&w, a, b));
    assert!(!interior_static.views(&w, b, a));

    let exterior_static = Ground::of(Collision::new(), true, true, &[], Default::default(), None);
    assert_eq!(exterior_static.room_at([0.0; 3]), Some(LAYOUT_CHUNK));
    assert!(exterior_static.views(&w, a, b));
    assert!(exterior_static.views(&w, b, a));

    // Degraded no-physics mode (`!static_physics`, e.g. `PARAGON_NO_GROUND`) keeps perception open.
    let interior_degraded = scene_of(false, &[]);
    assert_eq!(interior_degraded.room_at([0.0; 3]), Some(LAYOUT_CHUNK));
    assert!(interior_degraded.views(&w, a, b));
    assert!(interior_degraded.views(&w, b, a));
}

/// A layout of no rooms makes none, builds no masks, and sets `layoutChunk = 0` (`LoadInteriorRooms` 0x005C8F90 at
/// 0x005C9018): with static physics loaded, `RoomAt` answers no room, `rooms_seen` is empty, and `views` refuses every
/// pair. When static physics is unavailable (`!static_physics`, e.g. `PARAGON_NO_GROUND`), `RoomAt` degrades to
/// `LAYOUT_CHUNK` so perception and combat stay functional.
#[test]
fn load_interior_rooms_makes_nothing_for_a_layout_of_no_rooms() {
    let (w, a, b) = two();
    let g = Ground::empty_static();
    assert_eq!(g.room_of(&w, a), None);
    assert!(!g.views(&w, a, b));
    assert_eq!(g.rooms_seen(&w, a), RoomMask::default());

    let degraded = interior(&[], &[]);
    assert_eq!(degraded.room_of(&w, a), Some(LAYOUT_CHUNK));
    assert!(degraded.views(&w, a, b));
    assert_eq!(degraded.rooms_seen(&w, a), RoomMask::ALL);
}

/// A room whose `.rml` is missing keeps its place (after `LoadRml` the caller tests the room's load state alone
/// and stores the room, 0x005C90CE-0x005C90F3): it has
/// its own bit and sees itself alone, a room listing it sees it, and the rooms after it keep their places.
#[test]
fn load_interior_rooms_keeps_a_room_whose_file_is_not_read() {
    let (w, a, b) = two();
    let g = interior(&[1101, 1200, 1103], &[(1101, &[1200]), (1103, &[])]);
    assert_eq!(g.own_of(1200), RoomMask::from_index(1));
    assert_eq!(g.seen_from(1200), RoomMask::from_index(1));
    assert_eq!(
        g.own_of(1103),
        RoomMask::from_index(2),
        "the next room's place is unchanged"
    );
    put(&g, &w, &[(a, 1101), (b, 1200)]);
    assert!(g.views(&w, a, b), "1101 lists it");
    assert!(!g.views(&w, b, a), "it lists no room");
    put(&g, &w, &[(a, 1200)]);
    assert!(g.views(&w, a, b), "two in the room view each other");
}

/// `Stub::ReturnTrue_4` 0x00722AE0 (`mov al, 1`) is a terrain chunk's slot 0x54, the room walk's test of its origin
/// (0x00687EE8-0x00687EEE): a creature in one chunk walks to a creature in any other, though the two chunks list no
/// room they see or connect to and every door between them blocks. The same two rooms indoors are refused.
#[test]
fn return_true_4_lets_the_room_walk_pass_from_any_chunk() {
    let (w, a, b) = two();
    let blocked = |_: i32, _: i32| true;
    let chunks = scene_of(true, &[(65546, &[]), (65547, &[])]);
    put(&chunks, &w, &[(a, 65546), (b, 65547)]);
    assert!(chunks.walks(&w, a, b, &blocked));
    assert!(chunks.walks(&w, b, a, &blocked));
    let rooms = scene_of(false, &[(65546, &[]), (65547, &[])]);
    put(&rooms, &w, &[(a, 65546), (b, 65547)]);
    assert!(!rooms.walks(&w, a, b, &blocked), "indoors the walk finds no way");
}

#[test]
fn creatures_over_no_room_share_the_layout_chunk() {
    // An empty scene puts no creature over a room's geometry: `IAreaLayout::RoomAt` (0x005D1E00) answers the layout
    // chunk for both (`GetLayoutChunk` 0x005CA100), so each is in the other's room (the same chunk) and has one at
    // all.
    let (w, a, b) = two();
    let ground = scene(&[(1101, &[1102])]);
    assert_eq!(ground.room_of(&w, a), Some(LAYOUT_CHUNK));
    assert!(ground.views(&w, a, b));
}

/// `CRoom::SeesRoom` 0x00A285D0 tests the seen room's own bit (+0x278) against the viewer room's seen half
/// (+0x288): a room on the viewer's list that the layout gives no index has no bit, so it is not viewed though
/// listed.
#[test]
fn a_listed_room_is_viewed_by_its_own_bit() {
    let (w, a, b) = two();
    let g = scene_of(false, &[(1101, &[1103, 1200]), (1103, &[])]);
    put(&g, &w, &[(a, 1101), (b, 1103)]);
    assert!(g.views(&w, a, b));
    assert!(g.seen_from(1101).intersects(g.own_of(1103)));
    put(&g, &w, &[(b, 1200)]);
    assert!(!g.views(&w, a, b), "1200 is listed but holds no index");
}

/// The layout chunk's masks are every bit on both halves (0x00A29097): from it every indexed room is viewed, and a
/// creature in it is viewed from every room, listed or not.
#[test]
fn the_layout_chunk_views_and_is_viewed_by_every_room() {
    let (w, a, b) = two();
    let g = scene_of(false, &[(1101, &[]), (1103, &[])]);
    let chunk = LAYOUT_CHUNK;
    put(&g, &w, &[(a, chunk), (b, 1103)]);
    assert!(g.views(&w, a, b));
    assert!(g.views(&w, b, a));
    assert_eq!(g.own_of(chunk), RoomMask::ALL);
}

/// A room the layout gives no index has no own bit (`RoomMask::SetOwn` 0x0067B890 of -1): no room views a creature
/// in it, not even a creature in the same room.
#[test]
fn a_room_with_no_index_is_viewed_by_no_one() {
    let (w, a, b) = two();
    let g = scene_of(false, &[(1101, &[1400])]);
    put(&g, &w, &[(a, 1400), (b, 1400)]);
    assert_eq!(g.own_of(1400), RoomMask::default());
    assert!(!g.views(&w, a, b));
    put(&g, &w, &[(a, 1101)]);
    assert!(!g.views(&w, a, b), "1101 lists 1400, which has no bit");
}

/// `IRoomLayout::BuildVisibilityMasks` 0x00A28FC0 with no layout (0x00A28FC3 to 0x00A29097) writes -1 over both
/// halves: a terrain chunk and an exterior's layout chunk see every room and are seen by every one.
/// With static physics loaded, an interior has no layout chunk (`LoadInteriorRooms` 0x005C8F90 clears `layoutChunk` to
/// null), so `RoomAt` answers `None` on a miss or empty room list whereas a chunked exterior answers `LAYOUT_CHUNK`.
/// In degraded no-physics mode (`!static_physics`, e.g. `PARAGON_NO_GROUND`), `RoomAt` falls back to `LAYOUT_CHUNK`.
#[test]
fn build_visibility_masks_with_no_layout_sets_every_bit_on_both_halves() {
    let chunks = Ground::of(Collision::new(), true, true, &[65546, 65547], Default::default(), None);
    assert_eq!(chunks.own_of(65546), RoomMask::ALL);
    assert_eq!(chunks.seen_from(65546), RoomMask::ALL);
    assert_eq!(
        chunks.room_at([0.0; 3]),
        Some(LAYOUT_CHUNK),
        "a chunked exterior whose ray misses static physics falls back to the layout chunk"
    );
    let rooms = Ground::of(Collision::new(), true, false, &[1101, 1103], Default::default(), None);
    let chunk = LAYOUT_CHUNK;
    assert_eq!(rooms.own_of(chunk), RoomMask::ALL);
    assert_eq!(rooms.seen_from(chunk), RoomMask::ALL);
    assert_eq!(
        rooms.room_at([0.0; 3]),
        None,
        "an interior with static physics has no layout chunk when the ray misses"
    );
    let none = Ground::empty_static();
    assert_eq!(
        none.room_at([0.0; 3]),
        None,
        "an interior with static physics and an empty room list has no layout chunk"
    );
    assert_eq!(
        none.own_of(1101),
        RoomMask::default(),
        "a room the layout does not hold"
    );
    let exterior_none = Ground::of(Collision::new(), true, true, &[], Default::default(), None);
    assert_eq!(
        exterior_none.room_at([0.0; 3]),
        Some(chunk),
        "a chunked exterior with static physics and no rooms falls back to the layout chunk"
    );
    let degraded = scene_of(false, &[(1101, &[]), (1103, &[])]);
    assert_eq!(
        degraded.room_at([0.0; 3]),
        Some(chunk),
        "degraded no-physics mode (`!static_physics`) falls back to the layout chunk"
    );
}

/// `CCObject::UpdateRoom` 0x00695D8C: an object `GetArea` (0x00695CD0) finds no area for (its area id naming
/// nothing, the module or an object that is not an area) is given no room (`SetRoom(0)` at 0x00695DD0); one in an
/// area is given the one `RoomAt` finds, here the layout chunk an empty scene answers.
#[test]
fn update_room_gives_no_room_to_an_object_in_no_area() {
    let (mut w, a, _) = two();
    let g = scene(&[]);
    assert_eq!(g.room_of(&w, a), Some(LAYOUT_CHUNK), "in its area");
    let module = w.module();
    let other = w.add(ObjectType::Creature, "o", "o", module, Vec3::ZERO.core());
    for (area, why) in [
        (OBJECT_INVALID, "an area id naming nothing"),
        (module, "the module is not an area"),
        (other, "a creature is not an area"),
    ] {
        w.put_in_area(a, area);
        let g = scene(&[]);
        assert_eq!(g.room_of(&w, a), None, "{why}");
    }
}

/// 0x00695DCD: the area is asked each time, before any room kept for the place: an object that stays where it is
/// but leaves its area has no room any more, and has one again once back in it.
#[test]
fn update_room_drops_the_room_of_an_object_that_leaves_its_area_where_it_stands() {
    let (mut w, a, _) = two();
    let area = w.place(a).unwrap().area;
    let g = scene(&[]);
    assert_eq!(g.room_of(&w, a), Some(LAYOUT_CHUNK));
    w.put_in_area(a, OBJECT_INVALID);
    assert_eq!(g.room_of(&w, a), None);
    w.put_in_area(a, area);
    assert_eq!(g.room_of(&w, a), Some(LAYOUT_CHUNK));
}

/// 0x00695DBB: only z is raised; the room is `RoomAt` (0x0067B3A0, at 0x00695DC6) of the object's own x and y. An
/// object with no height (a waypoint, `CCObject::GetHeight` 0x0069A030) on the tower's floor is in the room a point
/// there finds. Moving 30 m along x must change the result.
#[test]
fn update_room_finds_the_room_at_the_objects_own_x_and_y() {
    let Some((_, g)) = tower() else { return };
    let [x, y] = TOWER_FLOOR;
    let floor = g.height([x, y, 1.0]);
    let here = [x, y, floor];
    let away = [x + 30.0, y, floor];
    let room = g.room_at(here).expect("the tower floor");
    assert_ne!(room, LAYOUT_CHUNK, "a room of the tower");
    assert_ne!(Some(room), g.room_at(away));
    let (mut w, _, waypoint) = creature_and_waypoint(here);
    assert_eq!(g.room_of(&w, waypoint), Some(room));
    w.place_mut(waypoint).unwrap().position = CoreVec3::from_array(away);
    assert_eq!(g.room_of(&w, waypoint), g.room_at(away));
}

/// 0x00695DA5-0x00695DBB: the point is raised by the object's `GetHeight(0)`, by class: a creature's appearance
/// height (`CCCreature::GetHeight` 0x006A1A30); nothing for a waypoint (`CCObject::GetHeight` 0x0069A030) or a
/// placeable with no model (`CCPlaceable::GetHeight` 0x00750F80, its +0x6C8 never set). Under the tower's floor,
/// where a raise of the creature's height lifts the point over it, the creature is in the raised point's room and
/// the others in the unraised one's.
#[test]
fn update_room_raises_the_point_by_the_objects_height() {
    let Some((install, g)) = tower() else { return };
    let (mut probe, creature, _) = creature_and_waypoint([0.0; 3]);
    let h = creature_height(&install, &mut probe, creature);
    assert!(h > 0.0, "a creature's height: {h}");
    let z = where_a_raise_of(&g, h);
    let [x, y] = TOWER_FLOOR;
    let at = [x, y, z];
    let (mut w, creature, waypoint) = creature_and_waypoint(at);
    assert_eq!(creature_height(&install, &mut w, creature), h);
    let area = w.place(creature).unwrap().area;
    let placeable = w.add(ObjectType::Placeable, "p", "", area, CoreVec3::from_array(at));
    let raised = g
        .room_at([x, y, z + h])
        .expect("the raised point reaches the tower floor");
    assert_eq!(g.room_of(&w, creature), Some(raised), "the creature: raised by {h}");
    assert_eq!(g.room_of(&w, waypoint), g.room_at(at), "the waypoint: not raised");
    assert_eq!(
        g.room_of(&w, placeable),
        g.room_at(at),
        "a placeable with no model: not raised"
    );
}

/// `SetRoom` (0x00695D10, at 0x00695DD0) is given the room of where the object stands at the call: a creature on
/// the tower's floor, moved under it (where its raise no longer reaches the floor's room), then back, is given each
/// place's room in turn, not the one it had.
#[test]
fn update_room_follows_the_object_where_it_moves() {
    let Some((install, g)) = tower() else { return };
    let [x, y] = TOWER_FLOOR;
    let floor = g.height([x, y, 1.0]);
    let (mut w, creature, _) = creature_and_waypoint([x, y, floor]);
    let h = creature_height(&install, &mut w, creature);
    let on = g.room_at([x, y, floor + h]).expect("the tower floor");
    assert_eq!(g.room_of(&w, creature), Some(on));
    // Far enough under the floor that even the raised point is under it.
    let deep = floor - 30.0;
    w.place_mut(creature).unwrap().position = Vec3::new(x, y, deep).core();
    let under = g.room_of(&w, creature);
    assert_eq!(under, g.room_at([x, y, deep + h]));
    assert_ne!(under, Some(on), "under the floor is not the floor's room");
    w.place_mut(creature).unwrap().position = Vec3::new(x, y, floor).core();
    assert_eq!(g.room_of(&w, creature), Some(on));
}

/// `SetRoom` (0x00695D10): given the room it already has (the same room and id, the compares at 0x00695D23 and
/// 0x00695D2B), nothing changes (0x00695D31 to the return). An object asked again where it stands, and one moved to
/// another place of the same room (an empty scene's layout chunk everywhere), reads that room each time.
#[test]
fn set_room_keeps_the_room_an_object_is_given_again() {
    let (mut w, a, _) = two();
    let g = scene(&[]);
    let room = Some(LAYOUT_CHUNK);
    assert_eq!(g.room_of(&w, a), room);
    assert_eq!(g.room_of(&w, a), room, "asked again where it stands");
    w.place_mut(a).unwrap().position = Vec3::new(3.0, 4.0, 0.0).core();
    assert_eq!(g.room_of(&w, a), room, "moved within the same room");
}

/// `CCPlaceable::Update` (0x0074DA40) calls `UpdateRoom` (0x00695D70, at 0x0074DA64) only while the placeable has
/// no room (+0x150 == -1, the JNZ at 0x0074DA60 skips it): a placeable with none is given the room of where it
/// stands, here the layout chunk an empty scene answers, and asked again where it stands it keeps that room.
#[test]
fn update_0x0074da40_a_placeable_with_no_room_is_given_one_and_keeps_it() {
    let (mut w, a, _) = two();
    let area = w.place(a).unwrap().area;
    let placeable = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO.core());
    let g = scene(&[]);
    let room = Some(LAYOUT_CHUNK);
    assert_eq!(g.room_of(&w, placeable), room, "none yet: found");
    assert_eq!(g.room_of(&w, placeable), room, "it has one: kept");
}

#[test]
fn stationary_resize_invalidates_both_room_lookups() {
    let Some((_, g)) = tower() else { return };
    let [x, y] = TOWER_FLOOR;
    let z = where_a_raise_of(&g, 1.0);
    let (mut w, id, _) = creature_and_waypoint([x, y, z - 1.0]);
    let parts = |w: &World| {
        g.room_of_parts(
            id,
            w.get(id).unwrap(),
            w.place(id).unwrap(),
            true,
            w.model_state(id),
            w.creature(id),
            None,
        )
    };
    let low = g.room_at([x, y, z]);
    let high = g.room_at([x, y, z + 1.0]);
    assert!(high.is_some(), "the raised point reaches the tower floor");
    assert_ne!(low, high);
    w.creature_mut(id).unwrap().appearance_height = Some(1.0);
    assert_eq!(g.room_of(&w, id), low);
    w.creature_mut(id).unwrap().appearance_height = Some(2.0);
    assert_eq!(parts(&w), high);
    w.creature_mut(id).unwrap().appearance_height = Some(1.0);
    assert_eq!(g.room_of(&w, id), low);
}

#[test]
fn proof_room_probe_uses_zero_height_for_modelless_placeables() {
    // CCObject::UpdateRoom 0x00695D70 adds exactly GetHeight(0) before RoomAt 0x005D1E00.
    let install = Arc::new(Index::build(&std::env::temp_dir().join("empty-rooms"), None, None).unwrap());
    let g = Ground::of(Collision::new(), true, false, &[], Default::default(), Some(install));
    let (mut w, a, _) = two();
    let area = w.place(a).unwrap().area;
    let id = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO.core());
    assert_eq!(g.room_of(&w, id), None);
    let probe = g.0.rooms.lock().unwrap()[&id].0;
    assert_eq!(
        g.room_of_parts(
            id,
            w.get(id).unwrap(),
            w.place(id).unwrap(),
            true,
            w.model_state(id),
            None,
            w.placeable(id),
        ),
        None,
    );
    assert_eq!(g.0.rooms.lock().unwrap()[&id].0.z, probe.z);
    assert_eq!(probe.z, 0.0);
}

/// A49's case (`157201bf2`): a body bag (`gen_ip_bodybag`, whose type names no model) snapped exactly onto the floor,
/// fresh or decayed, probed by the room lookups. `CCObject::UpdateRoom` (0x00695D70) adds its `GetHeight(0)`: a fresh
/// bag loads no model, 0; a decayed one has loaded its creature's corpse model (`InitBodyBagFromCreature` 0x007526F0
/// over `GetBodyBagModelName` 0x0074CB80, the bone pile for apr_base row 1, which names none), so the top of that
/// model's box (`GetModelTopHeight` 0x0074CC80) raises its probe. `IAreaLayout::RoomAt` (0x005D1E00) casts from 2 m
/// above the probe down, so the floor under it is met and the bag is in the floor's room: the same room a point a
/// metre above the floor finds, a room of the level's list. The 0.25 m floor the typed probe took before stood in for
/// the missing box branch and a ray that could lose a floor it started on; with both ported, the exe's own rule finds
/// the room and the floor is gone.
#[test]
fn a_body_bag_snapped_to_the_floor_is_in_the_floors_room() {
    let Some(ground) = crate::test_support::shared_ground("lak303d") else {
        return;
    };
    let (mut w, a, _) = two();
    let area = w.place(a).unwrap().area;
    for (x, y) in [(4.017, 3.053), (5.51, 4.92), (7.151, 6.859)] {
        let floor = ground.ground_height([x, y, 10.0]).expect("the floor").point[2];
        let room = ground.room_at([x, y, floor + 1.0]).expect("a room above the floor");
        assert_ne!(room, LAYOUT_CHUNK, "a room of the level at ({x}, {y})");
        for decayed in [false, true] {
            let bag = w.add(
                ObjectType::Placeable,
                "gen_ip_bodybag",
                "gen_ip_bodybag",
                area,
                CoreVec3::new(x, y, floor),
            );
            w.model_state_mut(bag).unwrap().appearance = 16;
            let container = &mut w.placeable_mut(bag).unwrap().container;
            container.is_body_bag = i32::from(!decayed);
            container.body_bag_appearance = i32::from(decayed);
            let typed = ground.room_of_parts(
                bag,
                w.get(bag).unwrap(),
                w.place(bag).unwrap(),
                true,
                w.model_state(bag),
                None,
                w.placeable(bag),
            );
            assert_eq!(typed, Some(room), "decayed {decayed} at ({x}, {y})");
            let probe = ground.0.rooms.lock().unwrap()[&bag].0.z;
            if decayed {
                assert!(probe > floor, "raised by the corpse model's box: {probe} over {floor}");
            } else {
                assert_eq!(probe, floor, "a fresh bag probed at the floor itself");
            }
            assert_eq!(ground.room_of(&w, bag), Some(room));
        }
    }
}

/// In lak405d the archer is buried about 19 m below the hero. The indoor room ray
/// misses there, so the archer cannot see or be seen through the layout chunk.
#[test]
fn a_buried_archer_has_no_room_or_visibility_in_lak405d() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let ground = Ground::scene_with_collision_arl(&install, "lak405d", true, None, None);
    let (mut w, hero, archer) = two();
    let floor = CoreVec3::new(-89.9958, 294.99384, 25.060686);
    w.place_mut(hero).unwrap().position = floor;
    w.place_mut(archer).unwrap().position = CoreVec3::new(-89.19277, 298.13052, 6.000689);

    assert_eq!(ground.room_of(&w, hero), Some(679));
    assert!(ground.views(&w, hero, hero));
    assert_eq!(ground.room_of(&w, archer), None);
    assert_eq!(ground.room_masks(&w, archer), None);
    assert!(!ground.views(&w, hero, archer));
    assert!(!ground.views(&w, archer, hero));
    assert_eq!(ground.0.rooms.lock().unwrap()[&archer].1, None);

    w.place_mut(archer).unwrap().position = floor;
    assert_eq!(ground.room_of(&w, archer), Some(679));
    assert_eq!(ground.0.rooms.lock().unwrap()[&archer].1, Some(679));
    assert!(ground.views(&w, hero, archer));
}

#[test]
fn the_mod_room_query_uses_layout_bits_for_noncontiguous_room_ids() {
    use crate::movement::walk::room_shown;

    let (mut world, seen, hidden) = two();
    let hero = world.hero();
    world.put_in_area(hero, world.place(seen).unwrap().area);
    let ground = scene_of(false, &[(1101, &[1103]), (1103, &[]), (1325, &[])]);
    put(&ground, &world, &[(hero, 1101), (seen, 1103), (hidden, 1325)]);
    world.ecs_mut().insert_resource(ground);
    assert_eq!(room_shown(&world, seen), Some(true));
    assert_eq!(room_shown(&world, hidden), Some(false));
    world.put_in_area(seen, OBJECT_INVALID);
    assert_eq!(room_shown(&world, seen), None);
}
