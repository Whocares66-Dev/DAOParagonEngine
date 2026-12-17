//! The moves and jumps issued to followers.

use super::*;
use crate::game::commands::JUMP_TO_LOCATION;

/// The sequence number the follow's ForScript_RemoveCommand is given (0x007610A4).
const FOLLOW_REMOVED_COMMAND: u64 = 20;

/// Fixture: far enough behind the leader to be out of any perception range.
const FAR_BEHIND: Vec3 = Vec3::new(0.0, -80.0, 0.0);

/// A follower far behind a perceiving leader, playing an animation, with a static wait numbered `number` queued behind
/// it; the kinds of its queue after one plan.
fn queue_after_a_plan_with_a_static_wait_numbered(number: u64) -> Vec<i32> {
    let (mut w, f) = party(1, BEHIND);
    w.orders_mut(f[0]).unwrap().current = Some(CommandData {
        id: 7,
        kind: PLAY_ANIMATION,
        ..CommandData::default()
    });
    w.orders_mut(f[0]).unwrap().commands.push_back(CommandData {
        id: number,
        kind: crate::game::commands::WAIT,
        is_static: true,
        ..CommandData::default()
    });
    follow_update(&mut commands(&mut w).game);
    let o = w.orders(f[0]).unwrap();
    assert!(o.current.is_none(), "the new move's hard clear ends the animation");
    o.commands.iter().map(|c| c.kind).collect()
}

/// When the plan sends a follower the leader perceives with no move under way, the party shall immediately queue a
/// running MoveToLocation to its spot, distance 1e-6, not the player's, flag 12 set. [PartyFollow::Update 0x00760DC0:
/// 0x007610A4-0x007610D0; QueueMoveToLocation 0x0069EF30]
#[test]
fn a_perceived_follower_runs_to_its_spot() {
    // (case, the setup given the follower: the id of a command it had, if any)
    let cases: [(&str, fn(&mut World, u32) -> Option<u64>); 2] = [
        ("idle", |_, _| None),
        ("a move queued, not begun", |w, f| {
            w.add_command(f, script_move());
            Some(w.orders(f).unwrap().commands[0].id)
        }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = party(1, BEHIND);
        let had = setup(&mut w, f[0]);
        follow_update(&mut commands(&mut w).game);
        let o = w.orders(f[0]).unwrap();
        assert!(o.current.is_none(), "{case}");
        assert_eq!(o.commands.len(), 1, "{case}");
        let c = &o.commands[0];
        assert_ne!(Some(c.id), had, "{case}: a new command");
        assert_eq!(c.kind, MOVE_TO_LOCATION, "{case}");
        assert_eq!(
            c.location().unwrap().position,
            Vec3::new(WALKING[0].0, WALKING[0].1, 0.0),
            "{case}"
        );
        assert_eq!(c.floats[0], FOLLOW_MOVE_DISTANCE, "{case}");
        assert!(
            c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER) && c.flag(crate::ai::in_way::FLAG_FOLLOW),
            "{case}"
        );
        assert!(!c.player_issued, "{case}");
    }
}

/// When the plan sends a follower, the party shall immediately remove its command numbered 20 and hard-clear what it
/// was doing, a static command kept. [PartyFollow::Update 0x00760DC0: 0x007610A4, 0x007610B7; commands.gda row 20]
#[test]
fn a_followers_new_move_clears_what_it_was_doing() {
    // (case, the number of a static wait queued behind an animation under way, the queue after)
    #[rustfmt::skip]
    let cases = [
        ("the static wait numbered 20", FOLLOW_REMOVED_COMMAND, vec![MOVE_TO_LOCATION]),
        ("a static wait numbered 21", 21, vec![crate::game::commands::WAIT, MOVE_TO_LOCATION]),
    ];
    for (case, number, queue) in cases {
        assert_eq!(queue_after_a_plan_with_a_static_wait_numbered(number), queue, "{case}");
    }
}

/// When the plan sends a follower whose move is under way, the party shall immediately retarget that move in place to
/// its spot, flags 3 and 1 set, flag 6 cleared, its start delay kept. [PartyFollow::Update 0x00760DC0:
/// 0x00761038-0x00761070]
#[test]
fn a_followers_move_under_way_is_retargeted_in_place() {
    // (case, the world and the follower, the spot, the start delay and distance kept)
    let cases: [(&str, fn() -> (World, u32), Vec3, Option<(i32, f32)>); 3] = [
        (
            "a script's move",
            || {
                let (mut w, f) = party(1, BEHIND);
                w.add_command(f[0], script_move());
                w.start_next(f[0], &crate::game::NoTables);
                (w, f[0])
            },
            Vec3::new(-1.5, -1.0, 0.0),
            None,
        ),
        (
            "a move with a start delay and a distance",
            || {
                let (mut w, f) = party(1, BEHIND);
                let mut c = script_move();
                c.ints = vec![300];
                c.floats = vec![0.5];
                w.add_command(f[0], c);
                w.start_next(f[0], &crate::game::NoTables);
                (w, f[0])
            },
            Vec3::new(-1.5, -1.0, 0.0),
            Some((300, 0.5)),
        ),
        (
            "the follow's own move, the leader gone on to (0, 10)",
            || {
                let (mut w, f) = party(2, BEHIND);
                follow(&mut w, 0.6);
                w.start_next(f[0], &crate::game::NoTables);
                let hero = w.hero();
                put(&mut w, hero, Vec3::new(0.0, 10.0, 0.0));
                (w, f[0])
            },
            Vec3::new(-1.5, 9.0, 0.0),
            None,
        ),
    ];
    for (case, make, want, kept) in cases {
        let (mut w, o) = make();
        let id = w.orders(o).unwrap().current.as_ref().unwrap().id;
        follow_update(&mut commands(&mut w).game);
        let c = current(&w, o);
        assert_eq!((c.id, c.location().unwrap().position), (id, want), "{case}");
        assert!(
            c.flag(FLAG_REGOAL) && c.flag(FLAG_RUN) && !c.flag(FLAG_PLAYER),
            "{case}"
        );
        assert!(w.orders(o).unwrap().commands.is_empty(), "{case}: nothing queued");
        if let Some((delay, distance)) = kept {
            assert_eq!(
                (c.ints[MOVE_DELAY], c.floats.clone()),
                (delay, vec![distance]),
                "{case}"
            );
        }
    }
    // Flag 3 set again for the same spot, once the move's update has taken it (0x007A9307).
    let (mut w, area) = world();
    let hero = w.hero();
    w.activity_mut(hero).unwrap().active = true;
    set_follower_state(&mut w, hero, ACTIVE);
    let member = creature(&mut w, area, 0, Vec3::new(10.0, 0.0, 0.0));
    set_follower_state(&mut w, member, ACTIVE);
    w.creature_data_mut(hero).perception.insert(member);
    w.add_command(member, script_move());
    w.start_next(member, &crate::game::NoTables);
    follow_update(&mut functions(&mut w).game);
    let first = current(&w, member).location();
    assert!(first.is_some() && current(&w, member).flag(FLAG_REGOAL));
    w.orders_mut(member)
        .unwrap()
        .current
        .as_mut()
        .unwrap()
        .set_flag(FLAG_REGOAL, false);
    follow_update(&mut functions(&mut w).game);
    assert_eq!(current(&w, member).location(), first);
    assert!(current(&w, member).flag(FLAG_REGOAL));
}

/// Replacing a route every half-second can send a follower back across the same
/// navigation block boundary forever, as at the wall in Lothering.
#[test]
fn an_active_follow_route_survives_an_unchanged_formation_slot() {
    use crate::game::carry_out::SubAction;

    let (mut w, f) = party(1, BEHIND);
    let id = f[0];
    follow_update(&mut commands(&mut w).game);
    w.start_next(id, &crate::game::NoTables);
    let original = current(&w, id);
    let step = w
        .orders_mut(id)
        .unwrap()
        .sub_actions
        .entries_mut()
        .iter_mut()
        .find_map(|entry| match &mut entry.action {
            SubAction::MoveToLocation(step) => Some(step),
            _ => None,
        })
        .unwrap();
    step.walk.begun = true;
    step.walk.moving = true;
    step.walk.goal = Some(original.location().unwrap().position);

    // The route still goes to the same slot. Speed is updated independently.
    put(&mut w, id, Vec3::new(0.0, -12.0, 0.0));
    follow_update(&mut commands(&mut w).game);
    assert_eq!(w.creature_data(id).catch_up, 4.0);
    assert!(!current(&w, id).flag(FLAG_REGOAL));

    let hero = w.hero();
    put(&mut w, hero, Vec3::Y);
    follow_update(&mut commands(&mut w).game);
    let changed = current(&w, id);
    assert_eq!(changed.id, original.id);
    assert!(changed.flag(FLAG_REGOAL));
    assert_eq!(
        changed.location().unwrap().position,
        original.location().unwrap().position + Vec3::Y
    );
}

/// When the plan finds a follower's move done but not yet ended, the party shall immediately leave it alone, neither
/// retargeted nor replaced, and send it at the plan after its end. [PartyFollow::Update 0x00760DC0: 0x0076104B]
#[test]
fn a_followers_done_move_is_left_until_it_ends() {
    let (mut w, follower, id) = with_a_finished_move();
    follow_update(&mut commands(&mut w).game);
    let c = current(&w, follower);
    assert_eq!((c.id, c.location().unwrap().position), (id, Vec3::ZERO));
    assert!(!c.flag(FLAG_REGOAL));
    assert!(w.orders(follower).unwrap().commands.is_empty());
    w.advance_step(&crate::game::NoTables);
    follow_update(&mut commands(&mut w).game);
    assert_eq!(
        goal(&w, follower),
        Some((MOVE_TO_LOCATION, Vec3::new(-1.5, -1.0, 0.0), true))
    );
}

/// When the plan sends a follower the leader does not perceive, the party shall immediately clear its commands hard (a
/// static one kept) and queue in front a reachable jump to its arrival spot. [PartyFollow::Update 0x00760DC0:
/// 0x007610D7-0x00761133; QueueJumpToLocation]
#[test]
fn a_follower_out_of_perception_jumps_to_its_arrival_spot() {
    let (mut w, f) = party(1, FAR_BEHIND);
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    w.creature_data_mut(hero).perception.forget_all();
    let wait = |is_static| CommandData {
        kind: crate::game::commands::WAIT,
        is_static,
        ..CommandData::default()
    };
    w.add_command(f[0], wait(false));
    w.start_next(f[0], &crate::game::NoTables);
    w.add_command(f[0], wait(false));
    w.add_command(f[0], wait(true));
    follow_update(&mut commands(&mut w).game);
    let o = w.orders(f[0]).unwrap();
    assert!(o.current.is_none());
    let kinds: Vec<i32> = o.commands.iter().map(|c| c.kind).collect();
    assert_eq!(kinds, vec![JUMP_TO_LOCATION, crate::game::commands::WAIT]);
    assert!(o.commands[1].is_static);
    let jump = &o.commands[0];
    assert!(
        jump.flag(0) && !jump.is_static && !jump.player_issued,
        "reachable, not static, not the player's"
    );
    let at = jump.location().unwrap();
    assert_eq!(jump.object(0), area);
    assert!(near(at.position, would_be(&mut w, f[0], hero, 0, true).unwrap()));
    assert_eq!(w.creature_data(f[0]).catch_up, 0.0);
    // The spot moved by the walk grid, as an arrival slot is (the leader at (4, 4): the slot (3, 3.5)).
    let leader_at = Vec3::new(4.0, 4.0, 0.0);
    let found = Vec3::new(6.0, 4.0, 0.0);
    // (case, a straight walk, in an area, the spot, the search asked)
    #[rustfmt::skip]
    let cases = [
        ("no straight walk: the safe place", false, true, found, true),
        ("a straight walk: its slot", true, true, Vec3::new(3.0, 3.5, 0.0), false),
        ("in no area: its slot, no grid asked", false, false, Vec3::new(3.0, 3.5, 0.0), false),
    ];
    for (case, straight, in_area, want, asked) in cases {
        let (mut w, f) = party(1, FAR_BEHIND);
        let hero = w.hero();
        put(&mut w, hero, leader_at);
        w.creature_data_mut(hero).perception.forget_all();
        if !in_area {
            w.put_in_area(f[0], OBJECT_INVALID);
        }
        let grid = SlotGrid::new(None, straight, SafeSearch::Found(found));
        follow_with(&mut w, &grid);
        let c = w.orders(f[0]).unwrap().commands.front().expect("a jump").clone();
        assert_eq!(c.kind, JUMP_TO_LOCATION, "{case}");
        assert!(near(c.location().unwrap().position, want), "{case}");
        assert_eq!(grid.asked.get().is_some(), asked, "{case}");
        if !in_area {
            assert_eq!(grid.walked.get(), None, "{case}");
        }
    }
}

/// When the plan jumps a follower the leader does not perceive, the party shall immediately turn it to the leader's
/// orientation vector made unit in 3-D, to within 1e-6. [PartyFollow::Update 0x00760DC0: 0x007610D7]
#[test]
fn a_jumped_follower_takes_the_leaders_orientation() {
    // (case, the leader's setup)
    #[rustfmt::skip]
    let cases: [(&str, fn(&mut World, u32)); 2] = [
        ("facing 30", |w, l| { w.place_mut(l).unwrap().set_facing(30.0); }),
        ("a vector tilted up, 5 long", |w, l| { w.place_mut(l).unwrap().orientation = Vec3::new(0.0, 3.0, 4.0) }),
    ];
    for (case, setup) in cases {
        let (mut w, f) = party(1, FAR_BEHIND);
        let hero = w.hero();
        w.creature_data_mut(hero).perception.forget_all();
        setup(&mut w, hero);
        follow(&mut w, 0.6);
        let want = w.place(hero).unwrap().orientation.normalized();
        let got = w.place(f[0]).unwrap().orientation;
        assert!(
            (got - want).to_array().iter().all(|d| d.abs() < 1e-6),
            "{case}: {got:?}"
        );
    }
}
