//! Retargeting and queuing player movement commands.

use super::*;

/// `QueueMoveToLocation`'s arguments with nothing set: walked, no distance, no delay, at the back, override 0 (no
/// clear).
fn plain_move() -> QueuedMove {
    QueuedMove {
        run: false,
        distance: 0.0,
        player: false,
        delay_ms: 0,
        front: false,
        is_static: false,
        player_issued: false,
        behaviour: 0,
        pushed: false,
        follow: false,
    }
}

/// A place 5 m east, facing 90 degrees.
fn east(w: &World, o: u32) -> Location {
    Location {
        area: w.place(o).unwrap().area,
        position: Vec3::new(5.0, 0.0, 0.0),
        facing: 90.0,
        orientation: None,
    }
}

/// The events given to `o` since the last take, by kind.
fn raised_on(w: &mut World, o: u32) -> Vec<i32> {
    std::iter::from_fn(|| w.next_given_to())
        .filter(|(to, _)| *to == o)
        .map(|(_, q)| q.event.kind)
        .collect()
}

/// A follower whose current command is the follow's move to (1, 1): walked, distance 1e-6, start delay 300, not the
/// player's, flags 3 and 6 clear. Every event raised so far taken off.
fn following(w: &mut World, o: u32) -> u64 {
    let mut c = CommandData {
        kind: MOVE_TO_LOCATION,
        ints: vec![0, 0, 300],
        floats: vec![FOLLOW_MOVE_DISTANCE],
        vectors: vec![Vec3::new(1.0, 1.0, 0.0)],
        ..CommandData::default()
    };
    c.set_flag(crate::ai::in_way::FLAG_FOLLOW, true);
    w.add_command(o, c);
    w.start_next(o, &crate::game::NoTables);
    while w.next_given().is_some() {}
    w.orders(o).unwrap().current.as_ref().unwrap().id
}

/// When the player's move retargets a move under way that has an orientation vector, the commands shall write the
/// point to its vector 0 alone and keep its vector 1. [MoveToLocation 0x006ADF70: the command's `SetVector(0, ..)`]
#[test]
fn a_players_retarget_keeps_the_moves_orientation_vector() {
    let (mut w, f) = party(1, Vec3::ZERO);
    following(&mut w, f[0]);
    w.orders_mut(f[0])
        .unwrap()
        .current
        .as_mut()
        .unwrap()
        .vectors
        .push(Vec3::X);
    let spot = east(&w, f[0]);
    click(&mut w, f[0], spot, true, 0);
    assert_eq!(current(&w, f[0]).vectors, [spot.position, Vec3::X]);
}

/// The click's call as `MoveGroupTo` (0x006389F0) makes it: distance 0, playerIssued 1.
fn click(w: &mut World, o: u32, spot: Location, run: bool, delay_ms: i32) {
    issue_move(&mut commands(w).game, o, spot, run, true, delay_ms);
}

/// When the player's move is given to a creature whose current command is a move to a location, the commands shall
/// immediately retarget that move in place to the point, the player's, raising no event. [MoveToLocation 0x006ADF70:
/// 0x006ADF84, 0x006ADF95, 0x006ADFEE-0x006AE057]
#[test]
fn a_players_move_retargets_a_move_under_way() {
    // (case, run, the start delay, to the point it already has)
    let cases = [
        ("run, put off 600 ms", true, 600, false),
        ("walked, no delay", false, 0, false),
        ("the same point", true, 0, true),
    ];
    for (case, run, delay, same) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        let id = following(&mut w, f[0]);
        let before = current(&w, f[0]);
        assert!(
            !before.player_issued && !before.flag(FLAG_PLAYER) && !before.flag(FLAG_REGOAL),
            "{case}"
        );
        let spot = if same {
            before.location().unwrap()
        } else {
            east(&w, f[0])
        };
        click(&mut w, f[0], spot, run, delay);
        let c = current(&w, f[0]);
        assert_eq!((c.id, c.kind), (id, MOVE_TO_LOCATION), "{case}: the same command");
        assert_eq!(c.location().map(|l| l.position), Some(spot.position), "{case}");
        assert!(
            c.player_issued && c.flag(FLAG_PLAYER) && c.flag(FLAG_REGOAL),
            "{case}: the player's, flag 3 set"
        );
        assert_eq!((c.flag(FLAG_RUN), c.ints[0]), (run, i32::from(run)), "{case}");
        assert_eq!((c.floats.first(), c.ints[MOVE_DELAY]), (Some(&0.0), delay), "{case}");
        assert!(queued(&w, f[0]).is_empty(), "{case}: nothing queued");
        assert!(w.next_given().is_none(), "{case}: no event");
    }
    // A group move's order to the controlled creature, and a move under way given a new delay.
    let (mut w, _) = party(0, Vec3::ZERO);
    let hero = w.hero();
    let id = following(&mut w, hero);
    set_selection(&mut w, hero, false);
    group_move(&mut commands(&mut w).game, Vec3::new(0.0, 30.0, 0.0), true);
    let c = current(&w, hero);
    assert_eq!(
        (c.id, c.location().map(|l| l.position)),
        (id, Some(Vec3::new(0.0, 30.0, 0.0)))
    );
    assert!(c.player_issued && c.flag(FLAG_PLAYER) && c.flag(FLAG_REGOAL));
    assert!(queued(&w, hero).is_empty());
    let (mut w, area) = world();
    let o = creature(&mut w, area, 0, Vec3::ZERO);
    w.add_command(
        o,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![0, 0, 300],
            ..CommandData::default()
        },
    );
    w.start_next(o, &crate::game::NoTables);
    let spot = Location {
        area,
        position: Vec3::new(5.0, 0.0, 0.0),
        facing: 0.0,
        orientation: None,
    };
    issue_move(&mut functions(&mut w).game, o, spot, true, true, 900);
    let c = current(&w, o);
    assert_eq!(
        (c.ints[MOVE_DELAY], c.location().map(|l| l.position)),
        (900, Some(spot.position))
    );
}

/// When the player's move is given to a creature with no move under way, the commands shall immediately queue a new
/// MoveToLocation at the back, the player's, and raise PLAYER_COMMAND_ADDED on it. [MoveToLocation 0x006ADF70:
/// 0x006AE063, 0x006AE075]
#[test]
fn a_players_move_is_queued_otherwise() {
    // (case, the setup, run, the start delay)
    let cases: [(&str, fn(&mut World, u32), bool, i32); 2] = [
        ("idle", |_, _| {}, true, 600),
        (
            "waiting, a wait queued",
            |w, o| {
                let wait = CommandData {
                    kind: crate::game::commands::WAIT,
                    ints: vec![1000],
                    ..CommandData::default()
                };
                w.add_command(o, wait.clone());
                w.add_command(o, wait);
                w.start_next(o, &crate::game::NoTables);
            },
            false,
            0,
        ),
    ];
    for (case, setup, run, delay) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        setup(&mut w, f[0]);
        while w.next_given().is_some() {}
        let spot = east(&w, f[0]);
        click(&mut w, f[0], spot, run, delay);
        assert!(w.orders(f[0]).unwrap().current.is_none(), "{case}: nothing under way");
        let q = queued(&w, f[0]);
        assert_eq!(q.len(), 1, "{case}: the move alone");
        let m = &q[0];
        assert_eq!(
            (m.kind, m.location().map(|l| l.position)),
            (MOVE_TO_LOCATION, Some(spot.position)),
            "{case}"
        );
        assert!(m.flag(FLAG_PLAYER) && !m.flag(crate::ai::in_way::FLAG_FOLLOW), "{case}");
        assert_eq!(m.flag(FLAG_RUN), run, "{case}");
        assert_eq!((m.floats.first(), m.ints[MOVE_DELAY]), (Some(&0.0), delay), "{case}");
        assert!(m.player_issued && !m.is_static, "{case}");
        assert!(
            raised_on(&mut w, f[0]).contains(&crate::game::commands::PLAYER_COMMAND_ADDED),
            "{case}"
        );
    }
}

/// When a move to a location is queued, the commands shall immediately file a MoveToLocation with the place as vector 0
/// alone and the run, distance, delay and flags given, in front or behind as told. [QueueMoveToLocation 0x0069EF30,
/// QueueNewCommand 0x0073D000, QueueCommand 0x0073CD10]
#[test]
fn a_queued_move_carries_what_it_was_given() {
    use crate::ai::in_way::{FLAG_FOLLOW, FLAG_PUSHED};
    use crate::game::commands::{PLAYER_COMMAND_ADDED, WAIT};
    // (case, the move's arguments, a wait queued before, the kinds after, the flags set, the distance, the delay, the
    // player's event raised where it is asked)
    #[rustfmt::skip]
    let cases: [(&str, QueuedMove, bool, &[i32], &[usize], f32, i32, Option<bool>); 5] = [
        ("nothing set", plain_move(), false, &[MOVE_TO_LOCATION], &[], 0.0, 0, None),
        (
            "run, 0.5 m, put off 250 ms",
            QueuedMove {
                run: true,
                distance: 0.5,
                delay_ms: 250,
                ..plain_move()
            },
            false,
            &[MOVE_TO_LOCATION],
            &[FLAG_RUN],
            0.5,
            250,
            None,
        ),
        (
            "flags 6, 9 and 12",
            QueuedMove {
                player: true,
                pushed: true,
                follow: true,
                ..plain_move()
            },
            false,
            &[MOVE_TO_LOCATION],
            &[FLAG_PLAYER, FLAG_PUSHED, FLAG_FOLLOW],
            0.0,
            0,
            None,
        ),
        (
            "in front, static, the player's",
            QueuedMove {
                front: true,
                is_static: true,
                player_issued: true,
                ..plain_move()
            },
            true,
            &[MOVE_TO_LOCATION, WAIT],
            &[],
            0.0,
            0,
            Some(true),
        ),
        ("at the back", plain_move(), true, &[WAIT, MOVE_TO_LOCATION], &[], 0.0, 0, Some(false)),
    ];
    for (case, m, wait_before, kinds, flags, distance, delay, event) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        if wait_before {
            w.add_command(f[0], command(WAIT));
        }
        while w.next_given().is_some() {}
        let spot = east(&w, f[0]);
        let (is_static, player_issued) = (m.is_static, m.player_issued);
        queue_move_to_location(&mut commands(&mut w).game, f[0], spot, m);
        let q = queued(&w, f[0]);
        assert_eq!(q.iter().map(|c| c.kind).collect::<Vec<_>>(), kinds, "{case}");
        let c = q.iter().find(|c| c.kind == MOVE_TO_LOCATION).unwrap();
        assert_eq!(
            c.to_saved().data.vectors(),
            vec![Vec3::new(5.0, 0.0, 0.0)],
            "{case}: the place alone"
        );
        assert_eq!(c.location().unwrap().turn(), None, "{case}");
        let set: Vec<usize> = (0..c.flags.len()).filter(|&i| c.flag(i)).collect();
        assert_eq!(set, flags, "{case}");
        assert_eq!(
            (c.floats.first(), c.ints[MOVE_DELAY]),
            (Some(&distance), delay),
            "{case}"
        );
        assert_eq!((c.is_static, c.player_issued), (is_static, player_issued), "{case}");
        if let Some(event) = event {
            assert_eq!(raised_on(&mut w, f[0]).contains(&PLAYER_COMMAND_ADDED), event, "{case}");
        }
    }
    // The click's move and the follow's.
    let (mut w, f) = party(2, Vec3::ZERO);
    while w.next_given().is_some() {}
    let spot = east(&w, f[0]);
    issue_move(&mut commands(&mut w).game, f[0], spot, true, true, 300);
    issue_move(&mut commands(&mut w).game, f[1], spot, true, false, 0);
    let click = &queued(&w, f[0])[0];
    assert!(click.player_issued && click.flag(FLAG_PLAYER) && !click.flag(FLAG_FOLLOW));
    assert_eq!((click.floats.first(), click.ints[MOVE_DELAY]), (Some(&0.0), 300));
    let follow = &queued(&w, f[1])[0];
    assert!(!follow.player_issued && !follow.flag(FLAG_PLAYER) && follow.flag(FLAG_FOLLOW));
    assert!(follow.flag(FLAG_RUN) && !follow.flag(FLAG_PUSHED));
    assert_eq!(follow.floats.first(), Some(&FOLLOW_MOVE_DISTANCE));
    let raised: Vec<(u32, i32)> = std::iter::from_fn(|| w.next_given_to())
        .map(|(to, q)| (to, q.event.kind))
        .collect();
    assert!(raised.contains(&(f[0], PLAYER_COMMAND_ADDED)));
    assert!(!raised.iter().any(|&(o, _)| o == f[1]), "the follow's raises nothing");
}

/// When a move is queued with override -1, the commands shall immediately clear by commands.gda's row 20: a queued
/// non-static command dropped, a static one kept; with another override, by that one. [QueueNewCommand 0x0073D000]
#[test]
fn a_queued_moves_override_clears_the_queue() {
    use crate::game::commands::WAIT;
    let wait = |is_static| CommandData {
        kind: WAIT,
        is_static,
        ..CommandData::default()
    };
    // (case, the waits queued (static or not), the override, in front, the queue after)
    #[rustfmt::skip]
    let cases: [(&str, &[bool], i32, bool, &[(i32, bool)]); 2] = [
        ("override -1", &[false, true], -1, false, &[(WAIT, true), (MOVE_TO_LOCATION, false)]),
        ("override 2, in front", &[false], 2, true, &[(MOVE_TO_LOCATION, false)]),
    ];
    for (case, waits, behaviour, front, after) in cases {
        let (mut w, f) = party(1, Vec3::ZERO);
        for &is_static in waits {
            w.add_command(f[0], wait(is_static));
        }
        let spot = east(&w, f[0]);
        let m = QueuedMove {
            behaviour,
            front,
            ..plain_move()
        };
        queue_move_to_location(&mut commands(&mut w).game, f[0], spot, m);
        let got: Vec<(i32, bool)> = queued(&w, f[0]).iter().map(|c| (c.kind, c.is_static)).collect();
        assert_eq!(got, after, "{case}");
    }
    // A click's move on the controlled creature: what it was doing ends, a static command stays.
    let (mut w, _) = party(1, BEHIND);
    let hero = w.hero();
    for _ in 0..2 {
        w.add_command(hero, wait(false));
    }
    w.start_next(hero, &crate::game::NoTables);
    set_selection(&mut w, hero, false);
    group_move(&mut commands(&mut w).game, Vec3::new(0.0, 30.0, 0.0), true);
    assert!(w.orders(hero).unwrap().current.is_none());
    assert_eq!(
        queued(&w, hero).iter().map(|c| c.kind).collect::<Vec<_>>(),
        vec![MOVE_TO_LOCATION]
    );
    w.orders_mut(hero).unwrap().commands.clear();
    w.add_command(hero, wait(true));
    // MoveToLocation queues directly (0x006AE063). Static moves survive the same clear as static waits.
    for is_static in [true, false] {
        w.add_command(
            hero,
            CommandData {
                kind: MOVE_TO_LOCATION,
                is_static,
                ..CommandData::default()
            },
        );
    }
    w.remove_part::<LastMoveOrder>(hero);
    group_move(&mut commands(&mut w).game, Vec3::new(5.0, 30.0, 0.0), true);
    let moves: Vec<_> = queued(&w, hero).iter().map(|c| (c.kind, c.is_static)).collect();
    assert_eq!(
        moves,
        [(WAIT, true), (MOVE_TO_LOCATION, true), (MOVE_TO_LOCATION, false)]
    );
}
