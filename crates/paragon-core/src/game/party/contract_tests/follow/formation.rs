//! Formation slots and placement around the leader.

use super::*;
use crate::game::party::follow::slot_of;

/// GetSafeLocation's reach for a slot past the formation (0x00ADEF1C) and for an arrival slot (0x00AE7308).
const PAST_SLOTS_SAFE_REACH: f32 = 4.0;

const ARRIVAL_SAFE_REACH: f32 = 5.0;

/// `would_be_location` over `w` with `grid` as the host, the hero leading.
fn would_be_with(
    w: &mut World,
    grid: &dyn crate::world::game::Data,
    follower: u32,
    slot: i32,
    arrival: bool,
) -> Option<Vec3> {
    let leader = w.hero();
    would_be_location(&mut functions_with(w, grid).game, follower, leader, slot, arrival)
}

/// When asked a follower's slot, the party shall immediately answer its active-party index less one (the head: the
/// leader's index less one), a non-party follower's after the party's, none for others. [GetFollowerSlot 0x00631D90:
/// 0x00631DAF, 0x00631DB3, 0x00631DBA, 0x00631DE4]
#[test]
fn a_followers_slot_is_its_place_in_the_lists() {
    /// A creature far off in the hero's area made a pool member out of the active party.
    fn camp(w: &mut World) -> u32 {
        let c = stranger(w, "camp");
        put(w, c, Vec3::new(50.0, 0.0, 0.0));
        set_follower_state(w, c, AVAILABLE);
        c
    }

    // (case, followers, the setup giving the follower and the leader asked about, the slot: -1 and below none)
    #[rustfmt::skip]
    let cases: [(&str, usize, fn(&mut World, &[u32]) -> (u32, u32), i32); 14] = [
        ("the first member", 3, |w, f| (f[0], w.hero()), 0),
        ("the third member", 3, |w, f| (f[2], w.hero()), 2),
        ("the head, the third leading", 2, |w, f| (w.hero(), f[1]), 1),
        ("the head, the second leading", 2, |w, f| (w.hero(), f[0]), 0),
        ("a member, another leading", 3, |_, f| (f[0], f[1]), 0),
        ("a later member, another leading", 3, |_, f| (f[2], f[1]), 2),
        ("the head about itself", 1, |w, _| (w.hero(), w.hero()), -1),
        ("the head about a leader outside the party", 1, |w, _| (w.hero(), stranger(w, "stranger")), -2),
        ("a non-party follower after three members", 3, |w, _| (non_party(w, "mouse", Vec3::ZERO), w.hero()), 3),
        ("a non-party follower after a destroyed one", 1, |w, _| {
            let gone = non_party(w, "gone", Vec3::ZERO);
            let dog = non_party(w, "dog", Vec3::ZERO);
            w.destroy(gone);
            (dog, w.hero())
        }, 2),
        ("a destroyed id in the non-party list", 1, |w, _| {
            let gone = non_party(w, "gone", Vec3::ZERO);
            non_party(w, "dog", Vec3::ZERO);
            w.destroy(gone);
            (gone, w.hero())
        }, 1),
        ("a pool member out of the active party", 0, |w, _| (camp(w), w.hero()), -1),
        ("an active member joined after a pool member", 0, |w, _| {
            camp(w);
            let a = stranger(w, "a");
            put(w, a, BEHIND);
            set_follower_state(w, a, ACTIVE);
            (a, w.hero())
        }, 0),
        ("a stranger", 1, |w, _| (stranger(w, "stranger"), w.hero()), -1),
    ];
    for (case, n, setup, slot) in cases {
        let (mut w, f) = party(n, BEHIND);
        let (follower, leader) = setup(&mut w, &f);
        assert_eq!(slot_raw(&w, follower, leader), slot, "{case}");
        assert_eq!(slot_of(&w, follower, leader), usize::try_from(slot).ok(), "{case}");
    }
}

/// When asked a follower's would-be location, the party shall immediately answer, to within 1e-4 m, the leader's place
/// plus its walking slot offset turned by the leader's bearing, at the leader's height. [GetFollowerWouldBeLocation
/// 0x00632640, WouldBeLocation 0x00760810: 0x007608A1, 0x007608D6; SlotLocation 0x007605B0: 0x007605E2]
#[test]
fn a_followers_walking_spot_is_its_slot_about_the_leader() {
    // (case, followers, the setup giving the creature asked about and its leader, the answer)
    #[rustfmt::skip]
    let cases: [(&str, usize, fn(&mut World, &[u32]) -> (u32, u32), Option<Vec3>); 10] = [
        ("slot 0, the leader standing facing +y", 1, |w, f| (f[0], w.hero()), Some(Vec3::new(-1.5, -1.0, 0.0))),
        ("slot 1", 2, |w, f| (f[1], w.hero()), Some(Vec3::new(1.5, -1.0, 0.0))),
        ("slot 2, the leader facing 90 (ahead -x)", 3, |w, f| {
            let h = w.hero();
            w.place_mut(h).unwrap().set_facing(90.0);
            (f[2], h)
        }, Some(Vec3::new(2.5, 0.0, 0.0))),
        ("the leader walking along +x: its place and height", 1, |w, f| {
            let h = w.hero();
            put(w, h, Vec3::new(10.0, 20.0, 1.0));
            walk_to(w, h, Vec3::new(30.0, 20.0, 0.0), Vec2::new(1.0, 0.0));
            (f[0], h)
        }, Some(Vec3::new(9.0, 21.5, 1.0))),
        ("a way of 0.99 turns it, not the orientation", 1, |w, f| {
            let h = w.hero();
            w.place_mut(h).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
            walk_to(w, h, Vec3::new(0.0, 30.0, 0.0), Vec2::new(0.0, 0.99));
            (f[0], h)
        }, Some(Vec3::new(-1.5, -1.0, 0.0))),
        ("a way of 0.98 gives way to the orientation +x", 1, |w, f| {
            let h = w.hero();
            w.place_mut(h).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
            walk_to(w, h, Vec3::new(0.0, 30.0, 0.0), Vec2::new(0.0, 0.98));
            (f[0], h)
        }, Some(Vec3::new(-1.0, 1.5, 0.0))),
        ("the sides swapped: slot 0 takes slot 1's", 1, |w, f| {
            w.party_state_mut().follow.since_flip = 1.0;
            flip_sides(w);
            (f[0], w.hero())
        }, Some(Vec3::new(1.5, -1.0, 0.0))),
        ("a non-party follower after two members: slot 2", 2, |w, _| {
            (non_party(w, "dog", Vec3::ZERO), w.hero())
        }, Some(Vec3::new(0.0, -2.5, 0.0))),
        ("the leader about itself", 1, |w, _| (w.hero(), w.hero()), None),
        ("a member in no area: the slot itself", 1, |w, f| {
            w.put_in_area(f[0], OBJECT_INVALID);
            (f[0], w.hero())
        }, Some(Vec3::new(-1.5, -1.0, 0.0))),
    ];
    for (case, n, setup, want) in cases {
        let (mut w, f) = party(n, Vec3::ZERO);
        let (o, leader) = setup(&mut w, &f);
        let found = |_| SafeSearch::Found(Vec3::new(7.0, -2.0, 0.0));
        let ground = FreeGround::new(&found);
        let in_area = w.place(o).unwrap().area != OBJECT_INVALID;
        let got = would_be_of(&mut w, o, leader);
        match (got, want) {
            (Some(got), Some(want)) => assert!(near(got, want), "{case}: {got:?}"),
            (got, want) => assert_eq!(got, want, "{case}"),
        }
        // The walk grid's free ground, for a follower in an area.
        let free = get_follower_would_be_location(&mut functions_with(&mut w, &ground).game, o, leader);
        if want.is_some() && in_area {
            assert_eq!(free, Some(Vec3::new(7.0, -2.0, 0.0)), "{case}: the free ground");
        } else {
            assert_eq!(free, got, "{case}: no free ground asked");
        }
    }
    // The head member about the third: the third's slot 1 (2 - 1) about it.
    let (mut w, f) = party(2, Vec3::ZERO);
    let hero = w.hero();
    assert_eq!(would_be_of(&mut w, hero, f[1]), would_be(&mut w, hero, f[1], 1, false));
    // A walking slot asks no straight walk and no safe place.
    let (mut w, f) = party(1, BEHIND);
    let hero = w.hero();
    let grid = SlotGrid::new(None, false, SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)));
    follow_with(&mut w, &grid);
    let (kind, at, _) = goal(&w, f[0]).expect("a move to its slot");
    assert_eq!(kind, MOVE_TO_LOCATION);
    assert!(near(at, would_be(&mut w, f[0], hero, 0, false).unwrap()), "{at:?}");
    assert_eq!((grid.asked.get(), grid.walked.get()), (None, None));
}

/// When the party turns a slot offset by a way, it shall immediately turn it by the way's bearing alone (x to the
/// right, y ahead), keeping its ground length and the place's height, to within 1e-4 m. [SlotOffsetLocation 0x00A38A40]
#[test]
fn a_slot_offset_turns_by_the_ways_bearing_alone() {
    let at = Vec3::new(10.0, 20.0, 3.0);
    // (case, the offset, the way, the spot)
    #[rustfmt::skip]
    let cases = [
        ("along +y: as it stands", (1.5, -1.0), Vec3::new(0.0, 1.0, 0.0), Vec3::new(11.5, 19.0, 3.0)),
        ("along +x: its right is -y", (1.5, -1.0), Vec3::new(1.0, 0.0, 0.0), Vec3::new(9.0, 18.5, 3.0)),
        ("along -y", (1.5, -1.0), Vec3::new(0.0, -1.0, 0.0), Vec3::new(8.5, 21.0, 3.0)),
        ("a way 5 long", (1.5, -1.0), Vec3::new(5.0, 0.0, 0.0), Vec3::new(9.0, 18.5, 3.0)),
        ("a way 0.2 long", (1.5, -1.0), Vec3::new(0.2, 0.0, 0.0), Vec3::new(9.0, 18.5, 3.0)),
        ("a way tilted up", (1.5, -1.0), Vec3::new(1.0, 0.0, 3.0), Vec3::new(9.0, 18.5, 3.0)),
        ("tilted up along +y: the height kept", (1.5, -1.0), Vec3::new(0.0, 1.0, 5.0), Vec3::new(11.5, 19.0, 3.0)),
    ];
    for (case, offset, way, want) in cases {
        let spot = slot_offset_location(offset, at, way);
        assert!(near(spot, want), "{case}: {spot:?}");
    }
    for way in [
        Vec3::new(1.0, 1.0, 0.0),
        Vec3::new(-2.0, 0.5, 0.0),
        Vec3::new(0.3, -0.7, 0.0),
    ] {
        let spot = slot_offset_location((3.0, -4.0), at, way);
        let length = (spot.x - at.x).hypot(spot.y - at.y);
        assert!(
            (length - 5.0).abs() < 1e-4,
            "the offset's length along {way:?}: {length}"
        );
    }
}

/// If a follower's slot is past the formation (past 10, or none), then the party shall immediately answer a safe place
/// within 4 m of the leader, or the leader's place where none is found. [WouldBeLocation 0x00760810: 0x00760819,
/// 0x00760826, 0x0076092B; 0x00ADEF1C]
#[test]
fn a_slot_past_the_formation_is_a_safe_place_about_the_leader() {
    let (mut w, f) = party(1, Vec3::ZERO);
    let hero = w.hero();
    let leader_at = Vec3::new(2.0, 5.0, 1.0);
    put(&mut w, hero, leader_at);
    let safe = Vec3::new(3.0, 6.0, 0.0);
    let past = SLOTS as i32;
    // (case, what the search writes, the slot, arrival, the spot or (none) not the safe place, whether it was asked)
    #[rustfmt::skip]
    let cases: [(&str, SafeSearch, i32, bool, Option<Vec3>, Option<bool>); 5] = [
        ("slot 11, a place found", SafeSearch::Found(safe), past, false, Some(safe), Some(true)),
        ("no slot, a place found", SafeSearch::Found(safe), -1, false, Some(safe), Some(true)),
        ("slot 11 arriving, the search stopped", SafeSearch::Stopped(safe), past, true, Some(safe), None),
        ("slot 11, nothing written", SafeSearch::Nothing, past, false, Some(leader_at), Some(true)),
        ("slot 10 is the formation's", SafeSearch::Found(safe), past - 1, false, None, Some(false)),
    ];
    for (case, search, slot, arrival, want, asked) in cases {
        let grid = SlotGrid::new(None, true, search);
        let at = would_be_with(&mut w, &grid, f[0], slot, arrival).unwrap();
        match want {
            Some(want) => assert_eq!(at, want, "{case}"),
            None => assert_ne!(at, safe, "{case}"),
        }
        if let Some(asked) = asked {
            let expected = asked.then_some((leader_at, 0.0, PAST_SLOTS_SAFE_REACH));
            assert_eq!(grid.asked.get(), expected, "{case}");
        }
    }
    let no_grid = would_be_with(&mut w, &crate::game::commands::queue::CommandsGda, f[0], -1, false);
    assert_eq!(no_grid, Some(leader_at), "no walk grid: the leader's place");
    // A stranger has no slot: the same rule, asked as a script asks it.
    let area = w.place(hero).unwrap().area;
    let stranger = w.add(ObjectType::Creature, "s", "", area, Vec3::ZERO);
    assert_eq!(would_be_of(&mut w, stranger, hero), Some(leader_at));
    let grid = SlotGrid::new(None, true, SafeSearch::Found(safe));
    let mut fns = functions(&mut w);
    fns.game.tables = &grid;
    assert_eq!(
        get_follower_would_be_location(&mut fns.game, stranger, hero),
        Some(safe)
    );
    assert_eq!(grid.asked.get(), Some((leader_at, 0.0, PAST_SLOTS_SAFE_REACH)));
}

/// When the party places a member on its arrival slot, it shall immediately give, to within 1e-4 m, the controlled
/// creature's place plus the arrival offset turned by its orientation's bearing, at its height. [PlaceInPartyFormation
/// 0x006AA440, SlotLocation 0x007605B0: 0x00760699; the arrival formation 0x00C0D2F0]
#[test]
fn an_arrival_spot_is_the_arrival_slot_about_the_controlled_creature() {
    // (case, the setup giving the member placed, its spot)
    let cases: [(&str, fn(&mut World, &[u32]) -> u32, Vec3); 7] = [
        (
            "slot 0 about (10, 20)",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(10.0, 20.0, 0.0));
                f[0]
            },
            Vec3::new(9.0, 19.5, 0.0),
        ),
        (
            "slot 1 about (10, 20)",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(10.0, 20.0, 0.0));
                f[1]
            },
            Vec3::new(11.0, 19.5, 0.0),
        ),
        (
            "turned by the orientation +x, not the walk along +y",
            |w, f| {
                let h = w.hero();
                w.place_mut(h).unwrap().orientation = Vec3::new(1.0, 0.0, 0.0);
                walk_to(w, h, Vec3::new(0.0, 30.0, 0.0), Vec2::new(0.0, 1.0));
                f[0]
            },
            Vec3::new(-0.5, 1.0, 0.0),
        ),
        (
            "by the bearing alone of a vector tilted and long",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(2.0, 3.0, 4.0));
                w.place_mut(h).unwrap().orientation = Vec3::new(3.0, 0.0, 2.0);
                f[0]
            },
            Vec3::new(1.5, 4.0, 4.0),
        ),
        (
            "the sides swapped: slot 1's offset",
            |w, f| {
                w.party_state_mut().follow.swapped = true;
                f[0]
            },
            Vec3::new(1.0, -0.5, 0.0),
        ),
        (
            "the height kept",
            |w, f| {
                let h = w.hero();
                put(w, h, Vec3::new(0.0, 0.0, 3.0));
                f[0]
            },
            Vec3::new(-1.0, -0.5, 3.0),
        ),
        (
            "a non-party follower after two members: slot 2",
            |w, _| non_party(w, "dog", Vec3::new(5.0, 5.0, 0.0)),
            Vec3::new(0.0, -1.0, 0.0),
        ),
    ];
    for (case, setup, want) in cases {
        let (mut w, f) = party(2, BEHIND);
        let hero = w.hero();
        let o = setup(&mut w, &f);
        party_byte(&mut w, o);
        let got = place_in_party_formation(&mut functions(&mut w).game, o, hero);
        assert!(got.is_some_and(|g| near(g, want)), "{case}: {got:?}");
    }
}

/// If a creature's party byte is clear, or it is the controlled creature, then the party shall immediately give it no
/// arrival spot. [PlaceInPartyFormation 0x006AA440]
#[test]
fn no_arrival_spot_without_the_party_byte_or_for_the_controlled_creature() {
    let (mut w, f) = party(1, BEHIND);
    let hero = w.hero();
    party_byte(&mut w, hero);
    // (case, the creature)
    for (case, o) in [("the party byte clear", f[0]), ("the controlled creature", hero)] {
        assert_eq!(
            place_in_party_formation(&mut functions(&mut w).game, o, hero),
            None,
            "{case}"
        );
    }
}

/// When a script's SetPosition or JumpToLocation sends a member under 0.1 m on the ground from the controlled creature,
/// the party shall immediately put it on its arrival slot instead. [SETPOSITION 0x006555F9, JumpToLocation 0x007A426A]
#[test]
fn a_spot_on_the_controlled_creature_is_replaced_by_the_arrival_slot() {
    let (mut w, f) = party(2, BEHIND);
    let hero = w.hero();
    party_byte(&mut w, f[0]);
    party_byte(&mut w, hero);
    let on = Vec3::new(0.05, 0.0, 7.0);
    let off = Vec3::new(0.1, 0.0, 0.0);
    // (case, the creature, the spot asked, the spot kept)
    let cases = [
        ("a member on it", f[0], on, Vec3::new(-1.0, -0.5, 0.0)),
        ("a member 0.1 m off", f[0], off, off),
        ("its party byte clear", f[1], on, on),
        ("the controlled creature", hero, on, on),
    ];
    let mut fns = functions(&mut w);
    for (case, o, at, want) in cases {
        assert!(
            near(place_near_controlled_in_formation(&mut fns.game, o, at), want),
            "{case}"
        );
    }
}

/// When a follower's walking slot is not free for its own movement path, the party shall immediately ask NearestFree
/// within 2 m toward the leader for that follower's mover (its radius; the host casts over the area's scene), and take
/// the point it writes, found or where it stopped; a slot free for the path asks nothing. [SlotLocation 0x007605B0:
/// `MovementPath::IsFree` 0x00A62A90 at 0x007606BC, `NearestFree(&position, &direction, 2.0f, path, 0, out)` 0x0073E7F0
/// at 0x00760703]
#[test]
fn a_slots_free_ground_is_asked_for_the_followers_own_mover() {
    let leader_at = Vec3::new(10.0, 10.0, 0.0);
    let slot = Vec3::new(8.5, 9.0, 0.0);
    let stopped = Vec3::new(9.0, 9.5, 0.25);
    for (case, blocked) in [("free for its path", false), ("blocked under it", true)] {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        put(&mut w, hero, leader_at);
        let mut grid = crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0; 80 * 80], 80);
        if blocked {
            let (row, column) = grid.cell_of(slot.xy());
            grid.set_kind(row, column, 8);
        }
        crate::test_support::give_walk_grid(&mut w, f[0], grid);
        let found = |_| SafeSearch::Stopped(stopped);
        let ground = FreeGround::new(&found);
        let got = get_follower_would_be_location(&mut functions_with(&mut w, &ground).game, f[0], hero);
        let radius = crate::world::placement::safe_probe(&w, &crate::game::NoTables, f[0], false).half;
        let asked = ground.asked.into_inner();
        if blocked {
            assert_eq!(got, Some(stopped), "{case}: the point NearestFree wrote");
            let [(at, toward, reach, half)] = asked[..] else {
                panic!("{case}: one search: {asked:?}");
            };
            assert!(
                near(at, slot) && near(toward.extend(0.0), (leader_at - slot).xy().extend(0.0)),
                "{case}"
            );
            assert_eq!(
                (reach, half),
                (2.0, radius),
                "{case}: within 2 m, for the follower's mover"
            );
        } else {
            assert!(near(got.unwrap(), slot), "{case}: {got:?}");
            assert!(asked.is_empty(), "{case}: no search");
        }
    }
}

/// When the party places a member in an area on its arrival slot, it shall immediately move it to free ground toward
/// the controlled creature and, with no straight walk back, to a safe place within 5 m. [SlotLocation 0x007605B0:
/// 0x007606BC, 0x00760703, 0x00760766, 0x007607CD; 0x00AE7308]
#[test]
fn an_arrival_spot_is_moved_to_free_ground_and_a_straight_walk() {
    let leader_at = Vec3::new(4.0, 4.0, 0.0);
    let slot = Vec3::new(3.0, 3.5, 0.0);
    let free = Vec3::new(3.5, 3.75, 0.0);
    let found = Vec3::new(6.0, 4.0, 0.0);
    let elsewhere = Vec3::new(9.0, 9.0, 0.0);
    let spaces = 2.0 * crate::game::combat::attack::reach::APPEARANCE_RADIUS;
    // (case, the free ground, a straight walk, what the search writes, in an area, the spot, the search asked, the walk
    // tested from)
    #[rustfmt::skip]
    let cases: [(&str, Option<Vec3>, bool, SafeSearch, bool, Vec3, bool, Option<Vec3>); 6] = [
        ("free ground, a straight walk", Some(free), true, SafeSearch::Nothing, true, free, false, Some(free)),
        ("its slot, a straight walk", None, true, SafeSearch::Found(elsewhere), true, slot, false, Some(slot)),
        ("no straight walk: a place found", None, false, SafeSearch::Found(found), true, found, true, Some(slot)),
        (
            "no straight walk: the search stopped",
            None,
            false,
            SafeSearch::Stopped(found),
            true,
            found,
            true,
            Some(slot),
        ),
        ("no straight walk: nothing written", None, false, SafeSearch::Nothing, true, slot, true, Some(slot)),
        ("in no area: no grid asked", Some(elsewhere), false, SafeSearch::Found(found), false, slot, false, None),
    ];
    for (case, free, straight, search, in_area, want, asked, walked_from) in cases {
        let (mut w, f) = party(1, BEHIND);
        let hero = w.hero();
        put(&mut w, hero, leader_at);
        party_byte(&mut w, f[0]);
        if !in_area {
            w.put_in_area(f[0], OBJECT_INVALID);
        }
        let grid = SlotGrid::new(free, straight, search);
        let mut fns = functions(&mut w);
        fns.game.tables = &grid;
        let got = place_in_party_formation(&mut fns.game, f[0], hero).unwrap();
        assert!(near(got, want), "{case}: {got:?}");
        assert_eq!(grid.walked.get(), walked_from.map(|from| (from, leader_at)), "{case}");
        match grid.asked.get() {
            Some((at, min, max)) => {
                assert!(asked, "{case}: asked");
                assert_eq!((at, max), (leader_at, ARRIVAL_SAFE_REACH), "{case}");
                assert!((min - spaces).abs() < 1e-6, "{case}: {min}");
            }
            None => assert!(!asked, "{case}: not asked"),
        }
    }
}

/// When a creature is placed in the party's formation, `SlotLocation` with its arrival flag shall make the follower's
/// path target the leader before its straight-walk test, even where the walk is clear. [`PlaceInPartyFormation`
/// 0x006AA440 -> `PartyFollow::SlotLocation` 0x007605B0: `targetId` at 0x0076074F, `Direct(1, 1)` at 0x00760766]
#[test]
fn an_arrival_slot_makes_the_leader_the_followers_path_target() {
    let (mut w, f) = party(1, BEHIND);
    let hero = w.hero();
    party_byte(&mut w, f[0]);
    let grid = SlotGrid::new(None, true, SafeSearch::Nothing);
    let mut fns = functions(&mut w);
    fns.game.tables = &grid;
    place_in_party_formation(&mut fns.game, f[0], hero).unwrap();
    assert!(grid.walked.get().is_some());
    assert_eq!(fns.game.world.path_target(f[0]), Some(hero));
}
