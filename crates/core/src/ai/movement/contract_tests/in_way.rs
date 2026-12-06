//! A creature in a walker's way: who is in it (`CCArea::CreaturesInTheWay` 0x0073F230 over the near list 0x0073F0E0,
//! the probe of `HandleCreaturesInTheWay` 0x007A3810's head), what is done with them out of combat (0x007A3810, the push
//! `CCCreature::PushAside` 0x006AC0A0) and in combat (0x007A8FF0), the walker's reaction (`ReactToCreatureInTheWay`
//! 0x007A3A20) and its clock (`CCCreature::UpdateMovement` 0x006BB890).

use super::*;
use crate::ai::in_way::{
    FLAG_FOLLOW, FLAG_PUSHED, Near, SETTLE_MS, in_the_way, length_2d, near, probe, project_on_line, pushable, react,
    segment_meets_sphere,
};
use crate::game::commands::{
    ATTACK, CommandData, FLAG_PLAYER, FLAG_RUN, MOVE_TO_LOCATION, PLAY_ANIMATION, PLAYER_COMMAND_ADDED, USE_ABILITY,
    WAIT,
};

/// A disc in the near list: its id, place and stamp radius.
fn disc(id: u32, at: Vec3, radius: f32) -> Near {
    Near { id, at, radius }
}

/// The walker's stretch in these requirements: from the origin toward a waypoint 2 m along y, so its probe is
/// (0, 0.25, 0).
fn stretch() -> (Vec3, Vec3) {
    (Vec3::ZERO, probe(Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0)))
}

/// A human's stamp radius (0.6 of PerSpace 0.35): wider than 0.2, so its sides count.
const HUMAN: f32 = 0.21;

/// When a walker's way is looked at, the in-the-way handler shall immediately put its probe along the next waypoint's
/// 3-D direction by that waypoint's 2-D distance, cut only when over 0.25 m. [internal; HandleCreaturesInTheWay
/// 0x007A3810: 0x007A3854-0x007A38C7, the compare at 0x007A3876; Length2D 0x00679FB0]
#[test]
fn the_probe_goes_the_waypoints_flat_distance_at_most_a_quarter_metre() {
    struct Case {
        name: &'static str,
        at: Vec3,
        delta: Vec3,
        probe: Vec3,
    }
    let s = 0.1 / 2f32.sqrt();
    #[rustfmt::skip]
    let cases = [
        Case { name: "a far waypoint: a quarter metre", at: Vec3::ZERO, delta: Vec3::new(0.0, 3.0, 0.0), probe: Vec3::new(0.0, 0.25, 0.0) },
        Case { name: "exactly a quarter metre is kept", at: Vec3::ZERO, delta: Vec3::new(0.25, 0.0, 0.0), probe: Vec3::new(0.25, 0.0, 0.0) },
        Case { name: "a near one: its distance", at: Vec3::new(1.0, 1.0, 0.0), delta: Vec3::new(0.1, 0.0, 0.0), probe: Vec3::new(1.1, 1.0, 0.0) },
        Case { name: "up a slope: the flat length along the 3-D way", at: Vec3::ZERO, delta: Vec3::new(0.1, 0.0, 0.1), probe: Vec3::new(s, 0.0, s) },
        Case { name: "steep: a quarter metre along (0, 0.6, 0.8)", at: Vec3::ZERO, delta: Vec3::new(0.0, 3.0, 4.0), probe: Vec3::new(0.0, 0.15, 0.2) },
        Case { name: "on the waypoint: no step", at: Vec3::new(1.0, 2.0, 0.0), delta: Vec3::ZERO, probe: Vec3::new(1.0, 2.0, 0.0) },
    ];
    for case in cases {
        let p = probe(case.at, case.delta);
        assert!((p - case.probe).length() < 1e-6, "{}: {p:?}", case.name);
    }
    assert!(
        probe(Vec3::ZERO, Vec3::new(f32::NAN, 0.0, 0.0)).x.is_nan(),
        "a NaN length is kept, not cut"
    );
}

/// When the creatures in a walker's way are listed, the in-the-way handler shall immediately keep each one ahead whose
/// disc the stretch to the probe meets, or for a walker wider than 0.2 m a side line. [CCArea::CreaturesInTheWay
/// 0x0073F230: the double 0.2 at 0x0073F415, the side lines 0x0073F481, 0x0073F4DC; the stretch runs the walker's
/// radius past the probe]
#[test]
fn a_creature_ahead_whose_disc_the_stretch_meets_is_in_the_way() {
    struct Case {
        name: &'static str,
        walker: f32,
        disc: Near,
        kept: bool,
    }
    let nearest = 0.2f32;
    let below = f32::from_bits(nearest.to_bits() - 1);
    #[rustfmt::skip]
    let cases = [
        Case { name: "on the centre line within the radius past the probe", walker: HUMAN, disc: disc(5, Vec3::new(0.0, 0.6, 0.0), 0.21), kept: true },
        Case { name: "past the stretch's end", walker: HUMAN, disc: disc(5, Vec3::new(0.0, 0.8, 0.0), 0.21), kept: false },
        Case { name: "a wide walker's right side line", walker: HUMAN, disc: disc(5, Vec3::new(0.3, 0.3, 0.0), 0.15), kept: true },
        Case { name: "a wide walker's left side line", walker: HUMAN, disc: disc(5, Vec3::new(-0.3, 0.3, 0.0), 0.15), kept: true },
        Case { name: "the float nearest 0.2 is above the double: sides", walker: nearest, disc: disc(5, Vec3::new(0.3, 0.3, 0.0), 0.15), kept: true },
        Case { name: "the float below it: centre line alone", walker: below, disc: disc(5, Vec3::new(0.3, 0.3, 0.0), 0.15), kept: false },
        Case { name: "square beside the walker counts as ahead", walker: HUMAN, disc: disc(5, Vec3::new(0.3, 0.0, 0.0), 0.15), kept: true },
        Case { name: "a hair behind: no line is tried", walker: HUMAN, disc: disc(5, Vec3::new(0.3, -0.01, 0.0), 0.15), kept: false },
    ];
    let (at, p) = stretch();
    for case in cases {
        let list = in_the_way(at, case.walker, p, &[case.disc]);
        assert_eq!(!list.is_empty(), case.kept, "{}", case.name);
    }
}

/// When the creatures in a walker's way are listed, the in-the-way handler shall immediately keep each one, ahead or
/// behind, on whose disc in x and y the walker or the probe stands, the rim included. [CCArea::CreaturesInTheWay
/// 0x0073F230: 0x0073F4F2-0x0073F579, the JNZ at 0x0073F554]
#[test]
fn a_creature_whose_disc_holds_the_walker_or_the_probe_is_in_the_way() {
    struct Case {
        name: &'static str,
        disc: Near,
        kept: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "over the probe, 5 m up: height not counted", disc: disc(5, Vec3::new(0.0, 0.25, 5.0), 0.2), kept: true },
        Case { name: "over the stretch's end, 5 m up: neither on it", disc: disc(5, Vec3::new(0.0, 0.46, 5.0), 0.2), kept: false },
        Case { name: "behind, the walker on its rim", disc: disc(5, Vec3::new(0.0, -0.2, 0.0), 0.2), kept: true },
        Case { name: "behind, the walker just off its rim", disc: disc(5, Vec3::new(0.0, -0.2, 0.0), 0.19), kept: false },
        Case { name: "behind and overlapping", disc: disc(5, Vec3::new(0.0, -0.1, 0.0), 0.21), kept: true },
        Case { name: "behind and clear", disc: disc(5, Vec3::new(0.0, -0.5, 0.0), 0.21), kept: false },
    ];
    let (at, p) = stretch();
    for case in cases {
        let list = in_the_way(at, HUMAN, p, &[case.disc]);
        assert_eq!(!list.is_empty(), case.kept, "{}", case.name);
    }
}

/// When the creatures in a walker's way are listed, the in-the-way handler shall immediately answer them in the near
/// list's order, those not in the way taken out in place. [CCArea::CreaturesInTheWay 0x0073F230: 0x0073F582]
#[test]
fn the_creatures_in_the_way_keep_the_near_lists_order() {
    let (at, p) = stretch();
    let near = [
        disc(9, Vec3::new(0.0, 0.6, 0.0), 0.21),
        disc(7, Vec3::new(0.0, -0.5, 0.0), 0.21),
        disc(3, Vec3::new(0.0, 0.3, 0.0), 0.21),
    ];
    assert_eq!(in_the_way(at, HUMAN, p, &near), vec![9, 3]);
}

/// When the creatures in a walker's way are listed, the in-the-way handler shall immediately sum the ahead dot and the
/// flat distance in double width and round each once to a float. [internal; CCArea::CreaturesInTheWay 0x0073F230:
/// 0x0073F398-0x0073F3BD, 0x0073F504, 0x0073F545]
#[test]
fn the_in_the_way_tests_round_their_sums_once() {
    let wide = |v: f32| f64::from(v);
    let nudge = |v: f32, k: i32| f32::from_bits(v.to_bits().wrapping_add_signed(k));
    // The dot: a creature almost square beside the walker, nudged until each product rounded would sum to 0 (ahead) but
    // the whole sum is under 0 (behind): it is behind, and the side line meeting its disc does not keep it.
    let at = Vec3::ZERO;
    let p = probe(at, Vec3::new(3.0, 4.0, 0.0));
    let dir = (p - at).normalized();
    let side = Vec3::new(dir.y, -dir.x, 0.0) * 0.3;
    let m = (-200..=200)
        .flat_map(|i| (-200..=200).map(move |j| (i, j)))
        .map(|(i, j)| Vec3::new(nudge(side.x, i), nudge(side.y, j), 0.0))
        .find(|m| {
            m.y * dir.y + m.x * dir.x >= 0.0 && ((wide(m.y) * wide(dir.y) + wide(m.x) * wide(dir.x)) as f32) < 0.0
        })
        .expect("a dot that rounding each product would flip");
    assert!(
        in_the_way(at, HUMAN, p, &[disc(5, m, 0.15)]).is_empty(),
        "the dot rounded once"
    );
    // The flat distance: behind the walker, where the once-rounded distance and the sum of rounded squares differ about
    // a float square, the disc of the lesser keeps it only when the once-rounded one is the lesser.
    let (at, p) = stretch();
    let y = -0.17f32;
    let found = (1..100_000).find_map(|k| {
        let x = nudge(0.1, k);
        let each = x * x + y * y;
        let whole = (wide(y) * wide(y) + wide(x) * wide(x)) as f32;
        let lesser = whole.min(each);
        let r = lesser.sqrt();
        (whole != each && r * r == lesser).then_some((Vec3::new(x, y, 0.0), r, whole == lesser))
    });
    let (b, r, kept) = found.expect("a flat distance whose two roundings differ about a float square");
    assert_eq!(
        !in_the_way(at, HUMAN, p, &[disc(5, b, r)]).is_empty(),
        kept,
        "the flat distance rounded once"
    );
}

/// A world whose controlled creature, the walker, stands at the origin.
fn walker_world() -> (World, u32) {
    let mut w = World::default();
    let a = creature(&mut w, Vec3::ZERO);
    w.party_state_mut().selection.put(&[a]);
    (w, a)
}

/// When the creatures near a walker are asked, the in-the-way handler shall immediately answer those its room sees
/// within its personal space + 1 m in 3-D, inclusive, but itself and the spawned dead. [CCArea::ObjectsNearCreature
/// 0x0073F0E0: 0x0073F156, CREATURE_SPAWN_DEAD of 1 or more at 0x0073F1E1, 0x0073F1FC, the reach 0x0073F2D7]
#[test]
fn the_creatures_near_a_walker_are_those_its_room_sees_within_its_reach() {
    struct Case {
        name: &'static str,
        at: Vec3,
        spawn_dead: Option<i32>,
        hidden: bool,
        near: bool,
    }
    let reach = crate::game::combat::attack::reach::per_space_of(&crate::game::NoTables, 0) + 1.0;
    #[rustfmt::skip]
    let cases = [
        Case { name: "at exactly the reach", at: Vec3::new(0.0, reach, 0.0), spawn_dead: None, hidden: false, near: true },
        Case { name: "past the reach", at: Vec3::new(0.0, -(reach + 0.01), 0.0), spawn_dead: None, hidden: false, near: false },
        Case { name: "past it overhead: 3-D", at: Vec3::new(0.0, 0.0, reach + 0.01), spawn_dead: None, hidden: false, near: false },
        Case { name: "SPAWN_DEAD 0", at: Vec3::new(0.1, 0.2, 0.0), spawn_dead: Some(0), hidden: false, near: true },
        Case { name: "SPAWN_DEAD -1", at: Vec3::new(0.2, 0.2, 0.0), spawn_dead: Some(-1), hidden: false, near: true },
        Case { name: "SPAWN_DEAD 1", at: Vec3::new(0.3, 0.2, 0.0), spawn_dead: Some(1), hidden: false, near: false },
        Case { name: "SPAWN_DEAD 2", at: Vec3::new(0.4, 0.2, 0.0), spawn_dead: Some(2), hidden: false, near: false },
        Case { name: "in a room the walker's does not see", at: Vec3::new(-0.5, 0.0, 0.0), spawn_dead: None, hidden: true, near: false },
    ];
    for case in cases {
        let (mut w, a) = walker_world();
        let b = creature(&mut w, case.at);
        if let Some(v) = case.spawn_dead {
            let ints = &mut w.script_state_mut(b).unwrap().locals.ints;
            ints.insert(crate::game::effects::death::SPAWN_DEAD.into(), v);
        }
        rebuild_trees(&mut w);
        let ids: Vec<u32> = on_game(&mut w, None, |f| {
            near(f.game.world, f.game.tables(), a, &|_, _, o| !(case.hidden && o == b))
        })
        .iter()
        .map(|n| n.id)
        .collect();
        let want: Vec<u32> = if case.near { vec![b] } else { Vec::new() };
        assert_eq!(ids, want, "{}", case.name);
    }
    let (mut w, a) = walker_world();
    rebuild_trees(&mut w);
    assert!(
        on_game(&mut w, None, |f| near(f.game.world, f.game.tables(), a, &|_, _, _| {
            true
        }))
        .is_empty(),
        "never itself"
    );
    let _b = creature(&mut w, Vec3::new(0.0, 0.5, 0.0));
    rebuild_trees(&mut w);
    assert!(
        on_game(&mut w, None, |f| near(f.game.world, f.game.tables(), a, &|_, s, o| s
            != o))
        .is_empty(),
        "a walker in no room has no one near"
    );
}

/// The controlled hero (appearance 1) and an idle member (appearance 2) at `there`, both with their party bytes.
fn hero_and_member(w: &mut World, there: Vec3) -> (u32, u32) {
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    w.model_state_mut(hero).unwrap().appearance = 1;
    let one = member(w, there);
    w.model_state_mut(one).unwrap().appearance = 2;
    crate::game::party::selection::restore_selected(w, hero, hero);
    crate::game::creature_update::refresh_party_byte(w, hero);
    (hero, one)
}

/// The stretch a quarter metre along y the push requirements judge over.
const AHEAD: Vec3 = Vec3::new(0.0, 0.25, 0.0);

/// When a push is asked, the in-the-way handler shall push only a creature with its party byte, none queued and none
/// under way but a Wait or PlayAnimation, never the controlled one in combat. [CanBePushedAside 0x006A8D10]
#[test]
fn only_an_idle_creature_with_the_party_byte_can_be_pushed() {
    #[derive(Clone, Copy)]
    enum Who {
        Hero,
        Member,
        Stranger,
        Escort,
    }
    struct Case {
        name: &'static str,
        who: Who,
        hero_fighting: bool,
        queued: Option<i32>,
        current: Option<i32>,
        pushable: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "an idle member", who: Who::Member, hero_fighting: false, queued: None, current: None, pushable: true },
        Case { name: "the controlled one in combat", who: Who::Hero, hero_fighting: true, queued: None, current: None, pushable: false },
        Case { name: "the controlled one out of combat", who: Who::Hero, hero_fighting: false, queued: None, current: None, pushable: true },
        Case { name: "a member while the controlled one fights", who: Who::Member, hero_fighting: true, queued: None, current: None, pushable: true },
        Case { name: "a stranger: no party byte", who: Who::Stranger, hero_fighting: false, queued: None, current: None, pushable: false },
        Case { name: "a non-party follower has the byte", who: Who::Escort, hero_fighting: false, queued: None, current: None, pushable: true },
        Case { name: "a Wait queued, none under way", who: Who::Member, hero_fighting: false, queued: Some(WAIT), current: None, pushable: false },
        Case { name: "a Wait queued and one under way", who: Who::Member, hero_fighting: false, queued: Some(WAIT), current: Some(WAIT), pushable: false },
        Case { name: "a Wait under way", who: Who::Member, hero_fighting: false, queued: None, current: Some(WAIT), pushable: true },
        Case { name: "a PlayAnimation under way", who: Who::Member, hero_fighting: false, queued: None, current: Some(PLAY_ANIMATION), pushable: true },
        Case { name: "a MoveToLocation under way", who: Who::Member, hero_fighting: false, queued: None, current: Some(MOVE_TO_LOCATION), pushable: false },
        Case { name: "an Attack under way", who: Who::Member, hero_fighting: false, queued: None, current: Some(ATTACK), pushable: false },
        Case { name: "a UseAbility under way", who: Who::Member, hero_fighting: false, queued: None, current: Some(USE_ABILITY), pushable: false },
    ];
    for case in cases {
        let mut w = World::default();
        let (hero, one) = hero_and_member(&mut w, Vec3::ZERO);
        let b = match case.who {
            Who::Hero => hero,
            Who::Member => one,
            Who::Stranger => creature(&mut w, Vec3::ZERO),
            Who::Escort => {
                let e = creature(&mut w, Vec3::ZERO);
                crate::game::party::membership::add_non_party_follower(
                    &mut crate::scripting::delivery::functions(&mut w).game,
                    e,
                );
                e
            }
        };
        crate::game::creature_update::refresh_party_byte(&mut w, b);
        let command = |kind| CommandData {
            kind,
            ..CommandData::default()
        };
        if let Some(kind) = case.queued {
            w.orders_mut(b).unwrap().commands.push_back(command(kind));
        }
        w.orders_mut(b).unwrap().current = case.current.map(command);
        let fighting = case.hero_fighting;
        let got = on_game(&mut w, None, |f| pushable(f.game.world, b, &|_, _| fighting));
        assert_eq!(got, case.pushable, "{}", case.name);
    }
}

/// When a creature is pushed aside, the in-the-way handler shall immediately ask a safe spot both personal spaces off
/// its projection on the walker's line, along the sum of the unit ways to it. [CCCreature::PushAside 0x006AC0A0:
/// 0x006AC0CB-0x006AC188, the ways from the projection and from the walker; ProjectOnLine 0x004EE610]
#[test]
fn a_push_asks_a_spot_both_personal_spaces_off_the_walkers_line() {
    struct Case {
        name: &'static str,
        member: Vec3,
        probe: Vec3,
        spot: Vec3,
    }
    // The spaces 0.2 (the hero) + 0.5 (the member): 0.7 along the normalized sum of the two ways.
    let along = |p: Vec3, sum: Vec3| p + sum.normalized() * 0.7;
    #[rustfmt::skip]
    let cases = [
        Case { name: "a line of no length: away from the walker", member: Vec3::new(0.3, 0.4, 0.0), probe: Vec3::ZERO, spot: Vec3::new(0.42, 0.56, 0.0) },
        Case { name: "off a line along y", member: Vec3::new(0.3, 0.4, 0.0), probe: AHEAD, spot: along(Vec3::new(0.0, 0.4, 0.0), Vec3::new(1.6, 0.8, 0.0)) },
        Case { name: "off a line along x", member: Vec3::new(0.4, 0.3, 0.0), probe: Vec3::new(0.25, 0.0, 0.0), spot: along(Vec3::new(0.4, 0.0, 0.0), Vec3::new(0.8, 1.6, 0.0)) },
    ];
    for case in cases {
        let mut w = World::default();
        let (hero, one) = hero_and_member(&mut w, case.member);
        let tables = PushTables::sized(Some(Vec3::ZERO));
        let verdict = on_game(&mut w, Some(&tables), |f| {
            judged(f, hero, Vec3::ZERO, case.probe, &[one], false)
        });
        assert_eq!(verdict, Verdict::Clear, "{}", case.name);
        let (spot, _) = tables.asked.get().expect("a safe spot asked for");
        assert!((spot - case.spot).length() < 1e-5, "{}: {spot:?}", case.name);
    }
    // With every space 0.35: 0.7 off P = (0, 0.5) along (1, 0) + the way from the walker.
    let mut w = World::default();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    let one = member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    let tables = PushTables::even();
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            hero,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Clear
    );
    let spot = w
        .orders(one)
        .unwrap()
        .commands
        .front()
        .unwrap()
        .location
        .unwrap()
        .position;
    let want = Vec3::new(0.0, 0.5, 0.0) + (Vec3::X + Vec3::new(0.1, 0.5, 0.0).normalized()).normalized() * 0.7;
    assert!((spot - want).length() < 1e-5, "{spot:?} {want:?}");
}

/// When a creature is pushed aside, the in-the-way handler shall look within 5 of its own personal spaces, and with no
/// spot found queue nothing and count it blocking. [CCCreature::PushAside 0x006AC0A0: 0x006AC1CA, 0x006AC1EA,
/// 0x006AC1A5]
#[test]
fn a_push_looks_within_five_of_the_pushed_ones_spaces_and_without_a_spot_blocks() {
    let mut w = World::default();
    let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    let tables = PushTables::sized(None);
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            hero,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Blocked
    );
    let (_, reach) = tables.asked.get().expect("a safe spot asked for");
    assert!((reach - 5.0 * 0.5).abs() < 1e-6, "{reach}");
    assert!(queued_kinds(&w, one).is_empty());
    let even = PushTables::even();
    let mut w = World::default();
    let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    assert_eq!(
        on_game(&mut w, Some(&even), |f| judged(
            f,
            hero,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Clear
    );
    assert!((even.asked.get().unwrap().1 - 5.0 * 0.35).abs() < 1e-6);
    // No tables: no area to search a safe spot in; and an id with no creature.
    let mut w = World::default();
    let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    assert_eq!(
        on_game(&mut w, None, |f| judged(f, hero, Vec3::ZERO, AHEAD, &[one], false)),
        Verdict::Blocked
    );
    assert_eq!(
        on_game(&mut w, None, |f| judged(f, hero, Vec3::ZERO, AHEAD, &[9999], false)),
        Verdict::Blocked
    );
    assert!(queued_kinds(&w, one).is_empty());
}

/// When a creature that cannot be pushed is met, the in-the-way handler shall never ask a safe spot nor queue it a
/// move, and it blocks. [CCCreature::PushAside 0x006AC0A0: 0x006AC0C5]
#[test]
fn a_creature_that_cannot_be_pushed_is_asked_nothing() {
    let mut w = World::default();
    let (hero, one) = hero_and_member(&mut w, Vec3::new(0.0, 0.5, 0.0));
    w.orders_mut(one).unwrap().current = Some(CommandData {
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    });
    let tables = PushTables::sized(Some(Vec3::new(9.0, 9.0, 0.0)));
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            hero,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Blocked
    );
    assert!(tables.asked.get().is_none());
    assert!(queued_kinds(&w, one).is_empty());
}

/// When a creature is pushed aside, the in-the-way handler shall immediately queue it in front a running MoveToLocation
/// to the spot found, flag 9 set, flags 6 and 12 clear, player-issued. [CCCreature::PushAside 0x006AC0A0:
/// QueueMoveToLocation 0x0069EF30 from 0x006AC20B, its arguments 0x006AC1EC-0x006AC202: distance 0, delay 0]
#[test]
fn a_pushed_creature_is_queued_a_running_move_to_the_spot_found() {
    let mut w = World::default();
    let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    let area = w.place(one).unwrap().area;
    let found = Vec3::new(4.0, 5.0, 1.0);
    let tables = PushTables::sized(Some(found));
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            hero,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Clear
    );
    let o = w.orders(one).unwrap();
    assert_eq!(o.commands.len(), 1);
    let moved = o.commands.front().cloned().unwrap();
    assert_eq!(moved.kind, MOVE_TO_LOCATION);
    let location = moved.location.unwrap();
    assert_eq!((location.position, location.area), (found, area));
    assert!(moved.flag(FLAG_RUN) && moved.flag(FLAG_PUSHED), "running, flag 9");
    assert!(
        !moved.flag(FLAG_PLAYER) && !moved.flag(FLAG_FOLLOW),
        "flags 6 and 12 clear"
    );
    assert!(moved.player_issued && !moved.is_static);
    assert_eq!(moved.floats.first(), Some(&0.0), "distance 0");
    assert_eq!(moved.ints[crate::game::party::follow::MOVE_DELAY], 0);
    assert_eq!(moved.to_saved().data.vectors().len(), 1, "the place vector alone");
}

/// When a creature is pushed aside, the in-the-way handler shall immediately raise PLAYER_COMMAND_ADDED on it, as for any
/// player-issued command. [CCCreature::PushAside 0x006AC0A0; QueueCommand 0x0073CD10]
#[test]
fn a_pushed_creature_hears_player_command_added() {
    let mut w = World::default();
    let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    let tables = PushTables::even();
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            hero,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Clear
    );
    let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given())
        .map(|q| (q.event.target, q.event.kind))
        .collect();
    assert!(raised.contains(&(one, PLAYER_COMMAND_ADDED)), "{raised:?}");
}

/// Out of combat, when creatures are in a walker's way, the in-the-way handler shall immediately push or be blocked by
/// each by the two party bytes and, for a walker without one, the BumpLevels. [HandleCreaturesInTheWay 0x007A3810:
/// 0x007A38EC, 0x007A3954-0x007A3983, 0x007A39E1-0x007A39EC]
#[test]
fn out_of_combat_party_bytes_and_bump_levels_choose_who_is_pushed() {
    #[derive(Clone, Copy)]
    enum Who {
        /// The controlled hero (appearance 1).
        Hero,
        /// An idle member that is not controlled, of an appearance.
        Member(i32),
        /// A creature of no party, of an appearance.
        Stranger(i32),
        /// A non-party follower (its party byte set).
        Escort,
        /// A member whose update has not set its party byte.
        Unset,
    }
    struct Case {
        name: &'static str,
        walker: Who,
        met: Who,
        verdict: Verdict,
        pushed: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the controlled hero pushes an idle member", walker: Who::Hero, met: Who::Member(1), verdict: Verdict::Clear, pushed: true },
        Case { name: "the controlled hero pushes a non-party follower", walker: Who::Hero, met: Who::Escort, verdict: Verdict::Clear, pushed: true },
        Case { name: "a member whose byte is unset blocks", walker: Who::Hero, met: Who::Unset, verdict: Verdict::Blocked, pushed: false },
        Case { name: "a party walker pushes a member", walker: Who::Member(1), met: Who::Member(1), verdict: Verdict::Clear, pushed: true },
        Case { name: "a party walker is blocked by a stranger", walker: Who::Member(1), met: Who::Stranger(1), verdict: Verdict::Blocked, pushed: false },
        Case { name: "a party walker is blocked by the controlled one", walker: Who::Member(1), met: Who::Hero, verdict: Verdict::Blocked, pushed: false },
        Case { name: "a stranger pushes a member of its BumpLevel", walker: Who::Stranger(1), met: Who::Member(1), verdict: Verdict::Clear, pushed: true },
        Case { name: "a stranger pushes a member of a lower one", walker: Who::Stranger(2), met: Who::Member(1), verdict: Verdict::Clear, pushed: true },
        Case { name: "a stranger is blocked by a member of a higher one", walker: Who::Stranger(1), met: Who::Member(2), verdict: Verdict::Blocked, pushed: false },
        Case { name: "a stranger is blocked by a stranger", walker: Who::Stranger(1), met: Who::Stranger(1), verdict: Verdict::Blocked, pushed: false },
        Case { name: "a stranger is blocked by the hero with no spot found", walker: Who::Stranger(1), met: Who::Hero, verdict: Verdict::Blocked, pushed: false },
    ];
    for case in cases {
        let mut w = World::default();
        let hero = w.hero();
        w.activity_mut(hero).unwrap().active = true;
        w.model_state_mut(hero).unwrap().appearance = 1;
        crate::game::party::selection::restore_selected(&mut w, hero, hero);
        crate::game::creature_update::refresh_party_byte(&mut w, hero);
        let make = |w: &mut World, who: Who, at: Vec3| match who {
            Who::Hero => {
                w.place_mut(hero).unwrap().position = at;
                hero
            }
            Who::Member(look) | Who::Stranger(look) => {
                let c = if matches!(who, Who::Member(_)) {
                    member(w, at)
                } else {
                    creature(w, at)
                };
                w.model_state_mut(c).unwrap().appearance = look;
                c
            }
            Who::Escort => {
                let c = creature(w, at);
                crate::game::party::membership::add_non_party_follower(
                    &mut crate::scripting::delivery::functions(w).game,
                    c,
                );
                crate::game::creature_update::refresh_party_byte(w, c);
                c
            }
            Who::Unset => {
                let c = member(w, at);
                w.creature_data_mut(c).timers.party_byte = false;
                c
            }
        };
        let walker = make(&mut w, case.walker, Vec3::ZERO);
        let met = make(&mut w, case.met, Vec3::new(0.1, 0.5, 0.0));
        // The hero met by a stranger is pushed only where a safe spot is found: with no tables none is.
        let tables = PushTables::even();
        let tables: Option<&dyn Data> = if matches!(case.met, Who::Hero) {
            None
        } else {
            Some(&tables)
        };
        let verdict = on_game(&mut w, tables, |f| judged(f, walker, Vec3::ZERO, AHEAD, &[met], false));
        assert_eq!(verdict, case.verdict, "{}", case.name);
        assert_eq!(
            queued_kinds(&w, met) == [MOVE_TO_LOCATION],
            case.pushed,
            "{}",
            case.name
        );
    }
    // Pushed once, a member has a move under way and blocks the next walker.
    let mut w = World::default();
    let hero = w.hero();
    let one = member(&mut w, Vec3::new(0.1, 0.5, 0.0));
    let ogre = creature(&mut w, Vec3::ZERO);
    w.model_state_mut(ogre).unwrap().appearance = 2;
    let wolf = creature(&mut w, Vec3::ZERO);
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    let tables = PushTables::even();
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            ogre,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Clear
    );
    assert_eq!(
        on_game(&mut w, Some(&tables), |f| judged(
            f,
            wolf,
            Vec3::ZERO,
            AHEAD,
            &[one],
            false
        )),
        Verdict::Blocked
    );
}

/// Out of combat, where apr_base has no BumpLevel for a creature's appearance, the in-the-way handler shall take its bump
/// level as 100. [AppearanceEntry::AppearanceEntry 0x0074A260: 0x0074A2F0; AppearanceEntry::Load 0x00748370;
/// HandleCreaturesInTheWay 0x007A3810: 0x007A3954-0x007A3983]
#[test]
fn a_bump_level_the_table_lacks_is_100() {
    /// [`PushTables::even`] (BumpLevel 120 for appearance 2, 100 for the rest) with no BumpLevel for appearance 4.
    struct NoBumpFor4(PushTables);
    impl Data for NoBumpFor4 {
        fn m2da_int(&self, table: i32, column: &str, row: i32, prefix: &str) -> Option<i32> {
            (row != 4)
                .then(|| self.0.m2da_int(table, column, row, prefix))
                .flatten()
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, prefix: &str) -> Option<f32> {
            self.0.m2da_float(table, column, row, prefix)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn snap_location(&self, at: Vec3, reach: f32, toward: Option<Vec2>, probe: &SafeProbe) -> Option<Option<Vec3>> {
            self.0.snap_location(at, reach, toward, probe)
        }
    }
    struct Case {
        name: &'static str,
        met: i32,
        pushed: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a stranger with none pushes a member of 100", met: 1, pushed: true },
        Case { name: "a stranger with none is blocked by a member of 120", met: 2, pushed: false },
    ];
    for case in cases {
        let mut w = World::default();
        let hero = w.hero();
        crate::game::party::selection::restore_selected(&mut w, hero, hero);
        let walker = creature(&mut w, Vec3::ZERO);
        w.model_state_mut(walker).unwrap().appearance = 4;
        let met = member(&mut w, Vec3::new(0.1, 0.5, 0.0));
        w.model_state_mut(met).unwrap().appearance = case.met;
        let tables = NoBumpFor4(PushTables::even());
        on_game(&mut w, Some(&tables), |f| {
            judged(f, walker, Vec3::ZERO, AHEAD, &[met], false)
        });
        assert_eq!(
            queued_kinds(&w, met) == [MOVE_TO_LOCATION],
            case.pushed,
            "{}",
            case.name
        );
    }
}

/// If a follow move (flag 12) meets the controlled creature, then the in-the-way handler shall immediately answer done,
/// pushing no one listed after it. [HandleCreaturesInTheWay 0x007A3810: 0x007A39F4-0x007A3A08]
#[test]
fn a_follow_move_meeting_the_controlled_one_is_done_at_once() {
    struct Case {
        name: &'static str,
        follow: bool,
        verdict: Verdict,
        after_pushed: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "a follow move: done, the member after it left", follow: true, verdict: Verdict::Done, after_pushed: false },
        Case { name: "another move: blocked, the member after it pushed", follow: false, verdict: Verdict::Blocked, after_pushed: true },
    ];
    for case in cases {
        let mut w = World::default();
        let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
        let walker = member(&mut w, Vec3::ZERO);
        let tables = PushTables::even();
        let verdict = on_game(&mut w, Some(&tables), |f| {
            judged(f, walker, Vec3::ZERO, AHEAD, &[hero, one], case.follow)
        });
        assert_eq!(verdict, case.verdict, "{}", case.name);
        assert_eq!(!queued_kinds(&w, one).is_empty(), case.after_pushed, "{}", case.name);
    }
    // A stranger met by a follow move blocks.
    let mut w = World::default();
    let (hero, _) = hero_and_member(&mut w, Vec3::new(5.0, 5.0, 0.0));
    let follower = member(&mut w, Vec3::ZERO);
    let stranger = creature(&mut w, Vec3::new(0.0, 0.5, 0.0));
    assert_eq!(
        on_game(&mut w, None, |f| judged(
            f,
            follower,
            Vec3::ZERO,
            AHEAD,
            &[stranger],
            true
        )),
        Verdict::Blocked
    );
    let _ = hero;
}

/// Out of combat, the in-the-way handler shall judge every entry of the list, passing ghosts over and making every
/// push, blocked if any blocked. [HandleCreaturesInTheWay 0x007A3810: 0x007A391A, 0x007A3949,
/// 0x007A39B6-0x007A39CD]
#[test]
fn every_entry_is_judged_in_the_lists_order_ghosts_passed_over() {
    struct Case {
        name: &'static str,
        list: &'static [&'static str],
        verdict: Verdict,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "an empty list", list: &[], verdict: Verdict::Clear },
        Case { name: "a stranger then a member: blocked, the member still pushed", list: &["stranger", "one"], verdict: Verdict::Blocked },
        Case { name: "a member alone: pushed", list: &["two"], verdict: Verdict::Clear },
        Case { name: "a ghost stranger and a ghost member: neither counts", list: &["ghost stranger", "ghost member"], verdict: Verdict::Clear },
        Case { name: "ghosts then a stranger: blocked", list: &["ghost stranger", "ghost member", "stranger"], verdict: Verdict::Blocked },
    ];
    for case in cases {
        let mut w = World::default();
        let (hero, one) = hero_and_member(&mut w, Vec3::new(0.1, 0.5, 0.0));
        let two = member(&mut w, Vec3::new(-0.1, 0.5, 0.0));
        let stranger = creature(&mut w, Vec3::new(0.0, 0.5, 0.0));
        let ghost_stranger = creature(&mut w, Vec3::new(-0.1, 0.6, 0.0));
        let ghost_member = member(&mut w, Vec3::new(0.1, 0.6, 0.0));
        make_ghost(&mut w, ghost_stranger);
        make_ghost(&mut w, ghost_member);
        let named = |n: &str| match n {
            "one" => one,
            "two" => two,
            "stranger" => stranger,
            "ghost stranger" => ghost_stranger,
            _ => ghost_member,
        };
        let list: Vec<u32> = case.list.iter().map(|n| named(n)).collect();
        let tables = PushTables::even();
        let verdict = on_game(&mut w, Some(&tables), |f| {
            judged(f, hero, Vec3::ZERO, AHEAD, &list, false)
        });
        assert_eq!(verdict, case.verdict, "{}", case.name);
        for &b in &list {
            let pushed = !queued_kinds(&w, b).is_empty();
            assert_eq!(pushed, b == one || b == two, "{}: {b}", case.name);
        }
    }
}

/// Two members in one area, the first the controlled walker at the origin, the second idle just ahead of it on y; the
/// creature trees rebuilt.
fn walker_and_member_ahead(w: &mut World) -> (u32, u32) {
    let walker = member(w, Vec3::ZERO);
    w.party_state_mut().selection.put(&[walker]);
    let ahead = member(w, Vec3::new(0.0, 0.3, 0.0));
    rebuild_trees(w);
    (walker, ahead)
}

/// When a walk's in-the-way step runs, the in-the-way handler shall judge the area's list, strangers and all, out of
/// combat, and in combat hand it straight to the reaction, pushing no one. [MoveUpdate 0x007A9130: 0x007A959B-0x007A95F6;
/// HandleCreaturesInTheWay 0x007A3810 at 0x007A38CC; CreaturesInTheWayInCombat 0x007A8FF0: 0x007A910C]
#[test]
fn out_of_combat_the_list_is_judged_and_in_combat_it_goes_to_the_reaction() {
    struct Case {
        name: &'static str,
        fighting: bool,
        stranger_too: bool,
        verdict: Verdict,
        pushed: bool,
        reacted: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "out of combat a member ahead is pushed", fighting: false, stranger_too: false, verdict: Verdict::Clear, pushed: true, reacted: false },
        Case { name: "out of combat a stranger ahead too blocks", fighting: false, stranger_too: true, verdict: Verdict::Blocked, pushed: true, reacted: true },
        Case { name: "in combat no one is pushed and the walker reacts", fighting: true, stranger_too: false, verdict: Verdict::Blocked, pushed: false, reacted: true },
    ];
    for case in cases {
        let mut w = World::default();
        let (walker, ahead) = walker_and_member_ahead(&mut w);
        if case.stranger_too {
            creature(&mut w, Vec3::new(-0.05, 0.3, 0.0));
            rebuild_trees(&mut w);
        }
        let tables = PushTables::even();
        let mut blocked = Blocked::Clear;
        let verdict = on_game(&mut w, Some(&tables), |f| {
            way_step(f, walker, Vec3::Y, case.fighting, &mut blocked)
        });
        assert_eq!(verdict, case.verdict, "{}", case.name);
        assert_eq!(!queued_kinds(&w, ahead).is_empty(), case.pushed, "{}", case.name);
        assert_eq!(blocked != Blocked::Clear, case.reacted, "{}", case.name);
    }
    // In combat a stranger meeting a stranger takes the reaction's roll, exactly as the streams draw it.
    let mut w = World::default();
    let walker = creature(&mut w, Vec3::ZERO);
    w.party_state_mut().selection.put(&[walker]);
    creature(&mut w, Vec3::new(0.0, 0.3, 0.0));
    rebuild_trees(&mut w);
    let (want, streams) = rolled(&w, 1);
    let mut blocked = Blocked::Clear;
    assert_eq!(
        on_game(&mut w, None, |f| way_step(f, walker, Vec3::Y, true, &mut blocked)),
        Verdict::Blocked
    );
    assert_eq!((blocked, *w.random()), (want, streams));
}

/// If the walker is in no room, then in combat the in-the-way handler shall neither list anyone nor react, drawing nothing.
/// [CreaturesInTheWayInCombat 0x007A8FF0: 0x007A90F0]
#[test]
fn in_combat_a_walker_in_no_room_does_nothing() {
    let mut w = World::default();
    let (walker, _) = walker_and_member_ahead(&mut w);
    let streams = *w.random();
    let mut blocked = Blocked::Clear;
    let verdict = on_game(&mut w, None, |f| {
        let at = f.game.world.place(walker).unwrap().position;
        crate::ai::in_way::step(
            &mut f.game,
            walker,
            at,
            Vec3::Y,
            false,
            true,
            &mut blocked,
            &|_, _| true,
            &|_, a, b| a != b,
        )
    });
    assert_eq!((verdict, blocked), (Verdict::Clear, Blocked::Clear));
    assert_eq!(*w.random(), streams);
}

/// Out of combat, the in-the-way handler shall never mind a ghost walker's way: clear, no one pushed; in combat its list
/// goes to the reaction, whose own ghost test leaves it alone. [HandleCreaturesInTheWay 0x007A3810: 0x007A3828;
/// CreaturesInTheWayInCombat 0x007A8FF0; ReactToCreatureInTheWay 0x007A3A20: 0x007A3A3B]
#[test]
fn a_ghost_walker_minds_its_way_only_in_combat() {
    struct Case {
        name: &'static str,
        fighting: bool,
        verdict: Verdict,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "out of combat: clear", fighting: false, verdict: Verdict::Clear },
        Case { name: "in combat: blocked, the state left", fighting: true, verdict: Verdict::Blocked },
    ];
    for case in cases {
        let mut w = World::default();
        let walker = creature(&mut w, Vec3::ZERO);
        w.party_state_mut().selection.put(&[walker]);
        make_ghost(&mut w, walker);
        let ahead = member(&mut w, Vec3::new(0.0, 0.3, 0.0));
        rebuild_trees(&mut w);
        let tables = PushTables::even();
        let mut blocked = Blocked::Clear;
        let verdict = on_game(&mut w, Some(&tables), |f| {
            way_step(f, walker, Vec3::Y, case.fighting, &mut blocked)
        });
        assert_eq!(verdict, case.verdict, "{}", case.name);
        assert_eq!(blocked, Blocked::Clear, "{}", case.name);
        assert!(queued_kinds(&w, ahead).is_empty(), "{}", case.name);
    }
    // A ghost met is neither minded by the reaction nor judged a block.
    let mut w = World::default();
    let (a, b) = (creature(&mut w, Vec3::ZERO), creature(&mut w, Vec3::ZERO));
    make_ghost(&mut w, b);
    let mut blocked = Blocked::Clear;
    react(&mut w, &mut blocked, a, &[b]);
    assert_eq!(blocked, Blocked::Clear);
    assert_eq!(
        on_game(&mut w, None, |f| judged(f, a, Vec3::ZERO, AHEAD, &[b], false)),
        Verdict::Clear
    );
}

/// The reaction's roll: below this (0x007A3A20's argument to RandomBelow 0x0053DF70), searching again at most
/// [`REPATH_CHANCE`] for one in the way (0x00C0F6A0), [`REPATH_LESS_EACH`] less for each more (0x00C0F6A4).
const ROLL_RANGE: u32 = 100;
const REPATH_CHANCE: i32 = 50;
const REPATH_LESS_EACH: i32 = 20;

/// What the reaction's roll (0x007A3B43-0x007A3B7A) makes of `n` creatures in the way from the world's streams as they
/// stand: a roll below 100 at most 50 - 20 (n - 1) searches again, else the wait stream's wait; and the streams after.
fn rolled(w: &World, n: i32) -> (Blocked, crate::random::Randoms) {
    let mut r = *w.random();
    let roll = r.random_below(ROLL_RANGE) as i32;
    let b = if roll <= REPATH_CHANCE - (n - 1) * REPATH_LESS_EACH {
        Blocked::Repath
    } else {
        Blocked::Waiting(r.random_wait_ms())
    };
    (b, r)
}

/// If the walker is a ghost, the list is empty, its first entry is a ghost or its state is not 0, then the in-the-way
/// handler shall immediately leave the state as it was and draw from neither stream. [ReactToCreatureInTheWay 0x007A3A20:
/// 0x007A3A3B, 0x007A3A49, 0x007A3A6C, 0x007A3A8B, 0x007A3AA2]
#[test]
fn the_reaction_leaves_all_alone_unless_clear_and_minded() {
    struct Case {
        name: &'static str,
        state: Blocked,
        list: &'static [&'static str],
        ghost_walker: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "settling", state: Blocked::Settling(100), list: &["b"], ghost_walker: false },
        Case { name: "waiting", state: Blocked::Waiting(50), list: &["b"], ghost_walker: false },
        Case { name: "searching again", state: Blocked::Repath, list: &["b"], ghost_walker: false },
        Case { name: "an empty list", state: Blocked::Clear, list: &[], ghost_walker: false },
        Case { name: "a ghost first", state: Blocked::Clear, list: &["ghost", "b"], ghost_walker: false },
        Case { name: "a ghost walker", state: Blocked::Clear, list: &["b"], ghost_walker: true },
    ];
    for case in cases {
        let mut w = World::default();
        let (a, b, ghost) = (
            creature(&mut w, Vec3::ZERO),
            creature(&mut w, Vec3::ZERO),
            creature(&mut w, Vec3::ZERO),
        );
        make_ghost(&mut w, ghost);
        if case.ghost_walker {
            make_ghost(&mut w, a);
        }
        let list: Vec<u32> = case.list.iter().map(|n| if *n == "b" { b } else { ghost }).collect();
        let streams = *w.random();
        let mut blocked = case.state;
        react(&mut w, &mut blocked, a, &list);
        assert_eq!(blocked, case.state, "{}", case.name);
        assert_eq!(*w.random(), streams, "{}", case.name);
    }
}

/// When two active party members meet, the in-the-way handler shall immediately have the controlled walker or the lower
/// slot search again and the other wait, drawing no roll. [ReactToCreatureInTheWay 0x007A3A20: 0x007A3AE3-0x007A3B3C,
/// the JGE at 0x007A3B19]
#[test]
fn between_party_members_control_then_slot_decide() {
    let mut w = World::default();
    let hero = w.hero();
    let one = member(&mut w, Vec3::ZERO);
    let two = member(&mut w, Vec3::ZERO);
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    let (s1, s2) = (
        crate::game::party::follow::slot_raw(&w, one, hero),
        crate::game::party::follow::slot_raw(&w, two, hero),
    );
    let (low, high) = if s1 < s2 { (one, two) } else { (two, one) };
    struct Case {
        name: &'static str,
        walker: u32,
        met: u32,
        repaths: bool,
    }
    let cases = [
        Case {
            name: "the controlled walker searches again",
            walker: hero,
            met: one,
            repaths: true,
        },
        Case {
            name: "a member meeting the controlled one waits",
            walker: one,
            met: hero,
            repaths: false,
        },
        Case {
            name: "the lower slot searches again",
            walker: low,
            met: high,
            repaths: s1 != s2,
        },
        Case {
            name: "the higher slot waits",
            walker: high,
            met: low,
            repaths: false,
        },
    ];
    for case in cases {
        let mut after = *w.random();
        let want = if case.repaths {
            Blocked::Repath
        } else {
            Blocked::Waiting(after.random_wait_ms())
        };
        let mut blocked = Blocked::Clear;
        react(&mut w, &mut blocked, case.walker, &[case.met]);
        assert_eq!(blocked, want, "{}", case.name);
        assert_eq!(*w.random(), after, "{}: the wait drawn alone", case.name);
        if let Blocked::Waiting(t) = blocked {
            assert!((200..400).contains(&t), "{}: {t}", case.name);
        }
    }
}

/// Unless both are active party members, the in-the-way handler shall immediately search again on a roll below 100 of
/// at most 50 - 20 (n - 1), else wait 200 to 399 ms. [ReactToCreatureInTheWay 0x007A3A20: 0x007A3B43-0x007A3B7A;
/// RandomBelow 0x0053DF70 on the shared stream, the wait 0x00A62AE0 on its own; n the list's length]
#[test]
fn otherwise_a_roll_by_the_lists_length_decides() {
    let mut w = World::default();
    let hero = w.hero();
    let stranger = creature(&mut w, Vec3::ZERO);
    // A non-party follower given ACTIVE after: in the pool, not in the active party (`Add` 0x006375AB refuses it).
    let escort = creature(&mut w, Vec3::ZERO);
    crate::game::party::membership::add_non_party_follower(
        &mut crate::scripting::delivery::functions(&mut w).game,
        escort,
    );
    crate::game::party::membership::set_follower_state(&mut w, escort, 1);
    crate::game::creature_update::refresh_party_byte(&mut w, escort);
    let others = [(); 3].map(|_| creature(&mut w, Vec3::ZERO));
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    assert!(!crate::game::party::membership::in_party(&w, escort));
    for b in [stranger, escort] {
        for n in 1..=4 {
            for _ in 0..20 {
                let mut list = vec![b];
                list.extend_from_slice(&others[..n - 1]);
                let (want, streams) = rolled(&w, n as i32);
                let mut blocked = Blocked::Clear;
                react(&mut w, &mut blocked, hero, &list);
                assert_eq!((blocked, *w.random()), (want, streams), "{b} {n}");
                match blocked {
                    Blocked::Waiting(t) => assert!((200..400).contains(&t)),
                    _ => assert!(n < 4, "from four in the way it always waits"),
                }
            }
        }
    }
}

/// When the walker reacts, the in-the-way handler shall mind only the list's first entry. [ReactToCreatureInTheWay
/// 0x007A3A20: 0x007A3A75]
#[test]
fn the_reaction_minds_only_the_first_entry() {
    let mut w = World::default();
    let hero = w.hero();
    let one = member(&mut w, Vec3::ZERO);
    let stranger = creature(&mut w, Vec3::ZERO);
    let ghost = creature(&mut w, Vec3::ZERO);
    make_ghost(&mut w, ghost);
    crate::game::party::selection::restore_selected(&mut w, hero, hero);
    for _ in 0..20 {
        let (want, streams) = rolled(&w, 2);
        let mut blocked = Blocked::Clear;
        react(&mut w, &mut blocked, one, &[stranger, hero]);
        assert_eq!(
            (blocked, *w.random()),
            (want, streams),
            "a stranger first: the roll over two"
        );
    }
    let streams = *w.random();
    let mut blocked = Blocked::Clear;
    react(&mut w, &mut blocked, hero, &[one, ghost]);
    assert_eq!(
        (blocked, *w.random()),
        (Blocked::Repath, streams),
        "a member first: the members' rule"
    );
}

/// Whenever a walker waits (state 4) with 1 ms or more left, the creature's movement shall at each update count the wait
/// down by the update's milliseconds and drop the walk. [CCCreature::UpdateMovement 0x006BB890: 0x006BB8D0-0x006BB8DC;
/// DropWalk 0x006A2A20]
#[test]
fn a_wait_with_time_left_counts_down_and_drops_the_walk_each_update() {
    struct Case {
        name: &'static str,
        left: i32,
        ms: i32,
        after: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "1 ms left, a 16 ms update: below 0", left: 1, ms: 16, after: -15 },
        Case { name: "30 ms left", left: 30, ms: 16, after: 14 },
        Case { name: "an update of 0 ms", left: 399, ms: 0, after: 399 },
    ];
    for case in cases {
        let mut b = Blocked::Waiting(case.left);
        assert!(b.tick(case.ms), "{}: the walk dropped", case.name);
        assert_eq!((b, b.state()), (Blocked::Waiting(case.after), 4), "{}", case.name);
    }
    // Every update of the wait, not once: 50 ms at 16 a frame drops four times, then searches again.
    let mut b = Blocked::Waiting(50);
    let dropped: Vec<bool> = (0..5).map(|_| b.tick(16)).collect();
    assert_eq!(dropped, [true, true, true, true, false]);
    assert_eq!(b, Blocked::Repath);
}

/// When a walker's wait has under 1 ms left, the creature's movement shall at the next update make its state 2 (search
/// again), without counting down or dropping the walk. [CCCreature::UpdateMovement 0x006BB890: 0x006BB8EE]
#[test]
fn a_run_out_wait_turns_to_a_search_again() {
    for left in [0, -1, -400] {
        let mut b = Blocked::Waiting(left);
        assert!(!b.tick(16), "{left}");
        assert_eq!((b, b.state()), (Blocked::Repath, 2), "{left}");
    }
}

/// When the move update searches afresh, the move update shall immediately set state 3 for 200 ms, counted down by the
/// creature's movement each update and cleared the update after it falls under 1. [MoveUpdate 0x007A9130: 0x007A92A1;
/// CCCreature::UpdateMovement 0x006BB890: 0x006BB8F6-0x006BB909]
#[test]
fn a_fresh_search_settles_for_200_ms_then_clears() {
    let mut b = Blocked::Repath;
    b.searched();
    assert_eq!((b, b.state(), SETTLE_MS), (Blocked::Settling(200), 3, 200));
    let mut updates = 0;
    while b != Blocked::Clear {
        assert!(!b.tick(16), "a settling never drops the walk");
        updates += 1;
    }
    // 200 ms at 16: under 1 after the 13th update (200 - 13 x 16 = -8), clear at the 14th.
    assert_eq!((updates, b.state()), (14, 0));
    struct Case {
        name: &'static str,
        state: Blocked,
        after: Blocked,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "1 ms left: counted down", state: Blocked::Settling(1), after: Blocked::Settling(-15) },
        Case { name: "0 left: cleared", state: Blocked::Settling(0), after: Blocked::Clear },
        Case { name: "state 0 untouched", state: Blocked::Clear, after: Blocked::Clear },
        Case { name: "state 2 untouched", state: Blocked::Repath, after: Blocked::Repath },
    ];
    for case in cases {
        let mut b = case.state;
        assert!(!b.tick(16), "{}", case.name);
        assert_eq!(b, case.after, "{}", case.name);
    }
}

/// When a point is projected on a line, the in-the-way handler shall immediately answer the foot of its perpendicular on
/// the unbounded line, the line's start for a line of no length. [internal; ProjectOnLine 0x004EE610: the FUCOM at
/// 0x004EE6AE]
#[test]
fn a_point_projects_to_the_foot_of_its_perpendicular() {
    struct Case {
        name: &'static str,
        a: Vec3,
        b: Vec3,
        p: Vec3,
        foot: Vec3,
    }
    let (two, one) = (Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0, 1.0, 1.0));
    #[rustfmt::skip]
    let cases = [
        Case { name: "inside the segment", a: Vec3::ZERO, b: two, p: Vec3::new(1.0, 3.0, 0.0), foot: Vec3::new(1.0, 0.0, 0.0) },
        Case { name: "a vertical line", a: one, b: Vec3::new(1.0, 1.0, 3.0), p: Vec3::new(4.0, 5.0, 2.0), foot: Vec3::new(1.0, 1.0, 2.0) },
        Case { name: "a point on the line", a: Vec3::ZERO, b: two, p: Vec3::new(0.5, 0.0, 0.0), foot: Vec3::new(0.5, 0.0, 0.0) },
        Case { name: "past the far end", a: Vec3::ZERO, b: two, p: Vec3::new(5.0, 1.0, 0.0), foot: Vec3::new(5.0, 0.0, 0.0) },
        Case { name: "before the start", a: Vec3::ZERO, b: two, p: Vec3::new(-3.0, 2.0, 0.0), foot: Vec3::new(-3.0, 0.0, 0.0) },
        Case { name: "a line of no length", a: Vec3::new(1.0, 2.0, 3.0), b: Vec3::new(1.0, 2.0, 3.0), p: Vec3::new(7.0, 8.0, 9.0), foot: Vec3::new(1.0, 2.0, 3.0) },
    ];
    for case in cases {
        assert_eq!(project_on_line(case.a, case.b, case.p), case.foot, "{}", case.name);
    }
    let p = project_on_line(Vec3::ZERO, Vec3::new(1.0, f32::NAN, 0.0), Vec3::X);
    assert!(p.x.is_nan(), "a NaN length divides: {p:?}");
}

/// When a vector's flat length is asked, the in-the-way handler shall immediately answer the root of x² + y², z ignored,
/// the sum rounded to a float first. [internal; Length2D 0x00679FB0: 0x00679FDF, 0x00679FEC]
#[test]
fn the_flat_length_is_x_and_y_alone() {
    struct Case {
        name: &'static str,
        v: Vec3,
        length: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "3, 4", v: Vec3::new(3.0, 4.0, 0.0), length: 5.0 },
        Case { name: "z ignored", v: Vec3::new(3.0, 4.0, 100.0), length: 5.0 },
        Case { name: "a NaN z ignored", v: Vec3::new(3.0, 4.0, f32::NAN), length: 5.0 },
        Case { name: "both negative", v: Vec3::new(-3.0, -4.0, 0.0), length: 5.0 },
        Case { name: "one negative", v: Vec3::new(3.0, -4.0, 0.0), length: 5.0 },
        Case { name: "zero", v: Vec3::ZERO, length: 0.0 },
        Case { name: "a sum past a float is infinite", v: Vec3::new(2e19, 0.0, 0.0), length: f32::INFINITY },
        Case { name: "so in y", v: Vec3::new(0.0, -2e19, 0.0), length: f32::INFINITY },
    ];
    for case in cases {
        assert_eq!(length_2d(case.v), case.length, "{}", case.name);
    }
    for v in [
        Vec3::new(f32::NAN, 1.0, 0.0),
        Vec3::new(1.0, f32::NAN, 0.0),
        Vec3::new(f32::INFINITY, f32::NAN, 0.0),
    ] {
        assert!(length_2d(v).is_nan(), "{v:?}");
    }
}

/// When a segment is met with a sphere, the in-the-way handler shall immediately count its points on the sphere with t
/// in 0..=1, a tangent once, none for a segment of no length or a NaN discriminant. [internal; SegmentSphereIntersections
/// 0x004EE730]
#[test]
fn a_segment_meets_a_sphere_at_its_roots_on_the_segment() {
    struct Case {
        name: &'static str,
        a: Vec3,
        b: Vec3,
        r: f32,
        count: usize,
    }
    let x = |v: f32| Vec3::new(v, 0.0, 0.0);
    #[rustfmt::skip]
    let cases = [
        Case { name: "through", a: x(-2.0), b: x(2.0), r: 1.0, count: 2 },
        Case { name: "inside to outside", a: Vec3::ZERO, b: x(2.0), r: 1.0, count: 1 },
        Case { name: "outside to inside", a: x(2.0), b: Vec3::ZERO, r: 1.0, count: 1 },
        Case { name: "wholly inside", a: x(-0.5), b: x(0.5), r: 1.0, count: 0 },
        Case { name: "the crossings before a", a: x(2.0), b: x(3.0), r: 1.0, count: 0 },
        Case { name: "the crossings beyond b", a: x(-3.0), b: x(-2.0), r: 1.0, count: 0 },
        Case { name: "a miss", a: Vec3::new(-2.0, 2.0, 0.0), b: Vec3::new(2.0, 2.0, 0.0), r: 1.0, count: 0 },
        Case { name: "a tangent on the segment", a: Vec3::new(-2.0, 1.0, 0.0), b: Vec3::new(2.0, 1.0, 0.0), r: 1.0, count: 1 },
        Case { name: "a tangent before a", a: Vec3::new(1.0, 1.0, 0.0), b: Vec3::new(2.0, 1.0, 0.0), r: 1.0, count: 0 },
        Case { name: "a on the sphere", a: x(1.0), b: x(3.0), r: 1.0, count: 1 },
        Case { name: "b on the sphere", a: x(3.0), b: x(1.0), r: 1.0, count: 1 },
        Case { name: "both ends on it", a: x(-1.0), b: x(1.0), r: 1.0, count: 2 },
        Case { name: "no length at the centre", a: Vec3::ZERO, b: Vec3::ZERO, r: 1.0, count: 0 },
        Case { name: "no length on the sphere", a: x(1.0), b: x(1.0), r: 1.0, count: 0 },
        Case { name: "a NaN radius", a: x(-2.0), b: x(2.0), r: f32::NAN, count: 0 },
    ];
    for case in cases {
        assert_eq!(
            segment_meets_sphere(Vec3::ZERO, case.r, case.a, case.b),
            case.count,
            "{}",
            case.name
        );
    }
}
