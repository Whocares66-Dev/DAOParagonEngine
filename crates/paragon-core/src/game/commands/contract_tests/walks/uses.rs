//! The requirements of the use's walk, the move to an object and the melee approach to an object (sub-action 4).

use super::*;
use crate::game::carry_out::Entry;

// The use's walk and the move to an object.

#[test]
fn the_command_step_arms_the_attack_countdown_from_float_five() {
    for (seconds, timeout, ms) in [(0.7, Some(0.7), 700), (0.0, None, 0), (f32::NAN, None, 0)] {
        let (mut w, area, attacker) = live();
        let target = creature(&mut w, area, 0, Vec3::X * 3.0);
        set_health(&mut w, target, 10.0);
        let attack = CommandData {
            kind: crate::game::commands::ATTACK,
            objects: vec![target],
            floats: vec![1.0, 0.0, 0.0, 0.0, 0.0, seconds],
            ..Default::default()
        };
        queue(&mut w, attacker, attack);
        let mut host = Bare::default();
        step_with(
            &mut w,
            &mut host,
            attacker,
            0.0,
            Some(&mut open_ground()),
            Some(&crate::world::game::HUMAN_SPACES),
        );
        assert!(matches!(steps(&w, attacker)[..], [SubAction::ApproachMelee(a), ..] if a.target == target));
        let timer = &mut w.creature_data_mut(attacker).timers.approach;
        assert_eq!((timer.ticking, timer.countdown_ms), (timeout.is_some(), ms));
        if timeout.is_some() {
            timer.tick_approach_timer(699.0);
            assert!(!timer.timed_out(timeout));
            timer.tick_approach_timer(1.0);
            assert!(timer.timed_out(timeout));
        }
    }
}

#[test]
fn both_object_approaches_refuse_missing_placement_dead_targets_and_self() {
    use crate::world::state::object::place::Place;

    for kind in [MOVE_TO_OBJECT, USE_OBJECT] {
        let (mut w, area, walker) = live();
        let missing = creature(&mut w, area, 0, Vec3::X);
        set_health(&mut w, missing, 10.0);
        w.remove_part::<Place>(missing).unwrap();
        let dead = creature(&mut w, area, 0, Vec3::X);
        set_health(&mut w, dead, 0.0);
        for target in [missing, dead, walker] {
            let mut order = use_of(target, 0.0);
            order.kind = kind;
            queue(&mut w, walker, order);
            step(&mut w, &mut Bare::default(), walker, 0.0);
            assert_eq!(ended(&mut w, walker), [(kind, TARGET_DESTROYED)], "target {target}");
        }
    }
}

/// When a creature's melee attack is at an object that is no creature (an attackable placeable), it shall walk to the
/// object's spot as a use does, drawing its weapons, and then prepare its blow; it does not fail for want of a ring.
/// [`CSSubActionHandler::ApproachMelee` 0x007AA560: a ring place only of a creature (`GetCreature`), else the target's
/// slot 0x98 (`CCPlaceable::MeleeRingSpot` 0x0074F240); `Commands::AttackStart` 0x00742FD0: sub-action 4 with int 2 1,
/// then sub-action 50]
#[test]
fn a_melee_attack_at_a_placeable_walks_to_its_spot() {
    let attack = |t: u32| CommandData {
        kind: crate::game::commands::ATTACK,
        objects: vec![t],
        ..CommandData::default()
    };
    let (w, c, p, _, _, _) = walking_to_placeable(attack);
    let walk = use_walk(&w, c).expect("the walk to the spot");
    assert_eq!((walk.target, walk.mode, walk.spot.xy()), (p, 1, Vec2::new(2.0, 0.0)));
    assert!(matches!(
        steps(&w, c)[..],
        [SubAction::ApproachMelee(_), SubAction::AttackPrepare(order)] if order.target == p
    ));
}

/// SetApproachGoal adjusts a use spot on both the first run and a refresh. Its result is the
/// command's goal, the arrival-test point and the path endpoint. [ApproachMelee 0x007AA560]
#[test]
fn use_spot_first_run_and_refresh_walk_to_the_safe_floor() {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    let mut host = spot_body();
    let mut grid = open_ground();
    for (y, z) in [(0.0, 0.25), (1.0, 0.5)] {
        let spot = Vec2::new(2.0, y);
        let adjusted = Vec3::new(2.125, y, z);
        host.spot = Some(spot);
        host.landing = Some(adjusted);
        if let Some(walk) = use_walk_mut(&mut w, c) {
            walk.renew_ms = 0;
        }
        step_on(&mut w, &mut host, c, y * 0.05, &mut grid);
        let walk = use_walk(&w, c).unwrap();
        assert_eq!(host.jump_asked.borrow().as_ref().unwrap().0, spot.extend(0.0));
        assert_eq!(walk.spot, adjusted);
        assert_eq!(walk.walk.goal, Some(adjusted));
        assert_eq!(host.controller.path.last(), Some(&adjusted));
    }
}

/// When a creature's use of an object starts out of reach, it shall walk to the target's use spot (its band nothing
/// about it) and then use the target; within reach it uses it at once, EVENT_TYPE_USE queued. [UseObjectStart
/// 0x00745970..0x00745A6C, MeleeRingSpot 0x0069A0E0, UseObject 0x007A78F0]
#[test]
fn a_creatures_use_walks_to_the_use_spot_then_uses_the_target() {
    // A waypoint's spot is its own position, its height included.
    for (case, at) in [
        ("a waypoint", Vec3::new(3.0, 2.0, 1.5)),
        ("another waypoint", Vec3::new(-3.0, 2.5, 0.25)),
    ] {
        let (mut w, c, target) = using(ObjectType::Waypoint, at);
        let mut grid = open_ground();
        let walk = use_walk_begun(&mut w, c, &mut Bare::default(), &mut grid).expect("a walk to the spot");
        assert_eq!((walk.target, walk.spot), (target, at), "{case}");
        assert_eq!(walk.walk.goal, Some(at), "{case}: preserve waypoint height");
        let followed = matches!(
            steps(&w, c)[..],
            [SubAction::ApproachMelee(_), SubAction::UseObject { target: used, .. }] if *used == target
        );
        assert!(followed, "{case}: the use follows the walk");
        let band = front_walk(&w, c).and_then(|k| k.band).expect("the walk's band");
        assert_eq!((band.goal, band.float2), (at.xy(), 0.0), "{case}");
        assert!(!w.finished(c), "{case}: the use waits for the walk");
        assert!(completes(&mut w, c).is_empty(), "{case}: the start ends nothing");
    }
    // Within reach of a placeable: used at once with the command's action.
    let (mut w, c, target) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| use_of(t, 0.0));
    step(&mut w, &mut Bare::default(), c, 0.0);
    assert!(use_walk(&w, c).is_none() && searching(&w, c).is_none(), "no walk");
    let uses: Vec<_> = events(&mut w).into_iter().filter(|e| e.1 == EVENT_TYPE_USE).collect();
    assert_eq!(uses.len(), 1);
    assert_eq!(w.placeable(target).unwrap().action_in_use(), 0);
    assert!(w.finished(c));
}

/// When a use is given to an object that is no creature, it shall use the target from where it stands however far, with
/// no walk, and end with success at the next step. [UseObjectStart 0x0074596A, 0x00745A71]
#[test]
fn a_use_by_an_object_that_is_no_creature_uses_the_target_without_a_walk() {
    let (mut w, p, _) = use_fixture(ObjectType::Placeable, Vec3::new(4.0, 0.0, 0.0), |t| use_of(t, 0.0));
    step_on(&mut w, &mut Bare::default(), p, 0.0, &mut open_ground());
    assert!(use_walk(&w, p).is_none() && searching(&w, p).is_none(), "no walk");
    let uses = events(&mut w).into_iter().filter(|e| e.1 == EVENT_TYPE_USE).count();
    assert_eq!(uses, 1);
    assert!(w.finished(p));
    assert_eq!(ended(&mut w, p), [(USE_OBJECT, SUCCESSFUL)]);
}

/// When a creature's use asks its placeable's use spot, it shall ask with the user's personal space as the radius.
/// [UseObjectStart 0x0074597A..0x00745A02, CCCreature::PersonalSpace 0x006A21A0, ApproachMelee 0x007AA64E]
#[test]
fn a_creatures_use_asks_the_use_spot_with_its_personal_space() {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    let mut host = spot_body();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    let space = crate::game::combat::attack::reach::per_space(&w, &NoTables, c);
    assert_eq!(host.asked_radius.get(), Some(space));
    assert!(completes(&mut w, c).is_empty(), "the start ends nothing");
}

/// When a use's walk runs, it shall clear the body's move target, the combat approach range never asked.
/// [UseObjectStart 0x007459D3 (SetFlag(2, 1)), MoveUpdate 0x007A93F6, ClearMoveTarget 0x00742D30]
#[test]
fn a_uses_walk_keeps_no_move_target() {
    let at = Vec3::new(1.2, 0.0, 0.0);
    let (mut w, c, _) = using(ObjectType::Waypoint, at);
    let area = w.place(c).unwrap().area;
    let foe = w.add(ObjectType::Creature, "foe", "", area, Vec3::new(0.0, 1.0, 0.0));
    w.creature_data_mut(c).combat.set_attack_target(Some(foe));
    into_combat(&mut w, c);
    let mut grid = open_ground();
    let mut host = Bare {
        strafes: true,
        ..Bare::default()
    };
    let mut now = 0.0;
    while use_walk(&w, c).is_none() {
        assert!(now < 2.5 && !w.finished(c), "the walk begins");
        step_on(&mut w, &mut host, c, now, &mut grid);
        now += 0.05;
    }
    assert_eq!(
        crate::ai::strafe::within_approach_range(&w, &NoTables, c, at, false, false),
        Some(foe),
        "fixture: the range would answer the target"
    );
    host.controller.move_target = Some(foe);
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(!w.finished(c), "the walk is under way");
    assert_eq!(host.controller.move_target, None);
}

/// When a walk to a placeable starts, it shall arm a countdown of float 5 only for a move to the placeable with float 5
/// above 0, a use's walk never. [UseObjectStart 0x007459A5 (fresh data), MoveToObjectStart 0x0074703F (a copy),
/// ApproachMelee 0x007AA6A8]
#[test]
fn a_walk_to_a_placeable_is_timed_only_by_a_moves_float_5() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    // (case, the command, timed)
    let cases: [(&str, fn(u32) -> CommandData, bool); 3] = [
        ("a use with float 5", |t| use_of(t, 1.0), false),
        ("a move with float 5", |t| move_to_object(t, 1.0, 1.0), true),
        ("a move with float 5 at 0", |t| move_to_object(t, 1.0, 0.0), false),
    ];
    for (case, command, timed) in cases {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, command);
        let mut host = spot_body();
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        assert!(!w.finished(c), "{case}: the walk is under way");
        assert_eq!(w.creature_data(c).timers.approach.ticking, timed, "{case}");
    }
}

/// When a creature's move to an object starts, it shall walk to a placeable's use spot using nothing, or follow a
/// creature within float 0's range. [MoveToObjectStart 0x0074709A (sub-action 4), 0x0074709E (sub-action 15)]
#[test]
fn a_creatures_move_to_an_object_walks_to_a_placeables_spot_or_follows_a_creature() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    let (mut w, c, target) = use_fixture(ObjectType::Creature, at, |t| move_to_object(t, 1.0, 0.0));
    let mut host = spot_body();
    let walk = use_walk_begun(&mut w, c, &mut host, &mut open_ground()).expect("a walk to the use spot");
    assert_eq!(walk.target, target);
    assert!(
        !steps(&w, c).iter().any(|s| matches!(s, SubAction::UseObject { .. })),
        "no use follows the walk"
    );
    assert!(follow_walk(&w, c).is_none(), "not the ranged approach");
    // A creature: followed within the range.
    let (mut w, c, target) = following(at);
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    assert!(!w.finished(c), "the approach is under way");
    let follow = follow_walk(&w, c).expect("the ranged approach");
    assert_eq!((follow.target, follow.range), (target, (1.0, 0.0)));
    assert!(use_walk(&w, c).is_none(), "no use spot's walk");
    assert!(
        searching(&w, c).is_none_or(|s| s.kind == Search::First),
        "a walk's first search"
    );
}

/// When a creature's walk to an object that is no placeable sets off (a move to an object's, its first run out of
/// range), the body shall immediately be told the weapon state of the mode the start stored, once: 2 (sheathe) out of
/// combat, 1 (draw) in combat; when its owner is in range already, the body shall be told none. [ApproachRanged
/// 0x007AA200: the in-range return before 0x007AA489, SetWeaponState at 0x007AA493; GetMovementMode 0x00745250 stored
/// as int 2 by MoveToObjectStart 0x0074705C]
#[test]
fn a_walk_to_a_creature_that_sets_off_tells_the_body_the_starts_weapon_state_once() {
    // (case, in combat, the target's place, the modes told)
    let cases: [(&str, bool, Vec3, &[i32]); 3] = [
        ("out of combat: sheathe", false, Vec3::new(4.0, 0.0, 0.0), &[2]),
        ("in combat: draw", true, Vec3::new(4.0, 0.0, 0.0), &[1]),
        ("in range: none", false, Vec3::new(0.5, 0.0, 0.0), &[]),
    ];
    for (case, combat, at, told) in cases {
        let (mut w, area, c) = live();
        let target = creature(&mut w, area, 0, at);
        set_health(&mut w, target, 10.0);
        if combat {
            into_combat(&mut w, c);
        }
        queue(&mut w, c, move_to_object(target, 1.0, 0.0));
        let mut grid = open_ground();
        let mut host = Bare::default();
        for i in 0..5 {
            step_on(&mut w, &mut host, c, i as f32 * 0.05, &mut grid);
        }
        assert_eq!(host.weapon_modes, told, "{case}");
    }
}

/// When a conversation's walk to a listener with no interaction radius sets off, the body shall immediately be told the
/// weapon state of the mode the start stored: 2 (sheathe) out of combat. [StartConversationStart 0x007452A0:
/// GetMovementMode 0x00745250 stored as the follow's int 2 at 0x007453D5; ApproachRanged 0x007AA493]
#[test]
fn a_conversations_walk_to_a_listener_tells_the_body_the_starts_weapon_state() {
    let (mut w, c, _) = talker(Vec3::new(8.0, 0.0, 0.0), 0.0, Vec3::ZERO);
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(follow_walk(&w, c).is_some(), "the walk to the listener is under way");
    assert_eq!(host.weapon_modes, [2]);
}

/// When a creature's move to a placeable starts within reach of it, the move shall end with success at the next step
/// with no EVENT_TYPE_USE. [MoveToObjectStart 0x0074709A, ApproachMelee 0x007AA749..0x007AA74F]
#[test]
fn a_creatures_move_to_a_placeable_in_reach_succeeds_using_nothing() {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(0.0, 0.5, 0.0), |t| {
        move_to_object(t, 1.0, 0.0)
    });
    let mut host = Bare {
        spot: Some(Vec2::new(0.0, 0.25)),
        ..Bare::default()
    };
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(host.weapon_modes.is_empty(), "no weapon state");
    assert!(
        searching(&w, c).is_none() && use_walk(&w, c).is_none(),
        "no search, no walk"
    );
    w.advance_step(&NoTables);
    let all = events(&mut w);
    assert!(all.iter().all(|e| e.1 != EVENT_TYPE_USE), "no EVENT_TYPE_USE");
    let ended: Vec<_> = all
        .iter()
        .filter(|e| e.0 == c && e.1 == COMMAND_COMPLETE)
        .map(|e| (e.3[0], e.3[1]))
        .collect();
    assert_eq!(ended, [(MOVE_TO_OBJECT, SUCCESSFUL)]);
}

// The melee approach to an object (sub-action 4).

/// The use's walk to a placeable dead since it began.
fn dead_since() -> Vec<(i32, i32)> {
    let (mut w, c, p, mut host, mut grid, now) = use_walking();
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 0;
    }
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// The use's walk to a placeable moved to another area.
fn in_another_area() -> Vec<(i32, i32)> {
    let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    w.place_mut(p).unwrap().area += 1;
    let mut host = spot_body();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    ended(&mut w, c)
}

#[test]
fn an_untimed_use_ignores_an_expired_countdown_from_an_earlier_approach() {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    let timer = &mut w.creature_data_mut(c).timers.approach;
    *timer = crate::game::approach::Approach::new(0.01);
    timer.tick_approach_timer(16.0);
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(use_walk(&w, c).is_some());
    assert!(w.creature_data(c).timers.approach.ticking);
}

/// The use's walk whose later run has movement disabled.
fn movement_disabled_later() -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    disable_movement(&mut w, c);
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(use_walk(&w, c).is_none());
    ended(&mut w, c)
}

/// The use's first run, finding no spot.
fn no_spot_first() -> Vec<(i32, i32)> {
    let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
    let mut host = Bare::default();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(host.weapon_modes.is_empty(), "before any weapon state");
    ended(&mut w, c)
}

/// The use's walk whose countdown to the spot's next ask has run out, finding none.
fn no_spot_again() -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// The use's walk whose target moved, finding no spot.
fn moved_no_spot() -> Vec<(i32, i32)> {
    let (mut w, c, p, mut host, mut grid, now) = use_walking();
    w.place_mut(p).unwrap().position = Vec3::new(3.0, 2.0, 0.0);
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// A move to a placeable whose countdown has run out, its spot taken again or not.
fn out_of_time(regoals: bool) -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, now) = walking_to_placeable(|t| move_to_placeable(t, 5.0));
    let timer = &mut w.creature_data_mut(c).timers.approach;
    assert!(timer.ticking);
    timer.countdown_ms = 0;
    if regoals {
        use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
        host.spot = Some(Vec2::new(2.0, 1.0));
    }
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// The use's walker that stands until the move update's standing count ends it.
fn stands() -> Vec<(i32, i32)> {
    let (mut w, c, _, mut host, mut grid, mut now) = use_walking();
    w.activity_mut(c).unwrap().ai_level.level = COUNTED_LEVEL;
    while w.orders(c).unwrap().current.is_some() {
        assert!(now < 10.0, "the standing count ends the walk");
        step_on(&mut w, &mut host, c, now, &mut grid);
        now += 0.05;
    }
    ended(&mut w, c)
}

/// A later run of a move to a placeable within 1.0 of the walker, its spot due again and none to find; a door's or not.
fn in_reach_later(door: bool) -> Vec<(i32, i32)> {
    let (mut w, c, p, mut host, mut grid, now) = walking_to_placeable(|t| move_to_placeable(t, 0.0));
    w.place_mut(p).unwrap().position = Vec3::new(0.5, 0.0, 0.0);
    if door && let Some(h) = w.placeable_mut(p) {
        h.base_type = Some(1);
    }
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    ended(&mut w, c)
}

/// A use of a live placeable whose own spot is none (the body finds none).
fn placeable_without_a_spot() -> Vec<(i32, i32)> {
    let (mut w, c, p) = using(ObjectType::Placeable, Vec3::new(3.0, 0.0, 0.0));
    if let Some(h) = w.placeable_mut(p) {
        h.durability.health = 1;
    }
    step_on(&mut w, &mut Bare::default(), c, 0.0, &mut open_ground());
    ended(&mut w, c)
}

/// A use of a dead object of `kind`.
fn dead_target(kind: ObjectType) -> Vec<(i32, i32)> {
    let (mut w, c, _) = using(kind, Vec3::new(3.0, 0.0, 0.0));
    let mut host = spot_body();
    step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
    assert!(
        searching(&w, c).is_none() && use_walk(&w, c).is_none(),
        "{kind:?}: nothing walked"
    );
    ended(&mut w, c)
}

/// If the melee approach to an object is refused (a target dead or elsewhere -7, movement disabled -8, no spot -5, out
/// of time -10, a walker standing -4), then it shall end its command with that result. [ApproachMelee 0x007AA560:
/// 0x007AA5D3..0x007AA5DC, 0x007AA875, 0x007AA713, 0x007AA96E, 0x007AAA25..0x007AAA44; ApproachTargetValid 0x007A59C0]
#[test]
fn a_refused_melee_approach_to_an_object_ends_its_command_with_its_result() {
    use crate::game::swing::NO_SPACE;
    // (case, the walk refused, the command's type and result)
    #[rustfmt::skip]
    let cases: [(&str, &dyn Fn() -> Vec<(i32, i32)>, (i32, i32)); 15] = [
        ("an item, health -1", &|| dead_target(ObjectType::Item), (USE_OBJECT, TARGET_DESTROYED)),
        ("a trigger, health -1", &|| dead_target(ObjectType::Trigger), (USE_OBJECT, TARGET_DESTROYED)),
        ("a store, health -1", &|| dead_target(ObjectType::Store), (USE_OBJECT, TARGET_DESTROYED)),
        ("a placeable at health 0", &|| dead_target(ObjectType::Placeable), (USE_OBJECT, TARGET_DESTROYED)),
        ("a target in another area", &in_another_area, (USE_OBJECT, TARGET_DESTROYED)),
        ("a target dead since the walk began", &dead_since, (USE_OBJECT, TARGET_DESTROYED)),
        ("movement disabled at a later run", &movement_disabled_later, (USE_OBJECT, TURN_DISABLED)),
        ("no spot at the first run", &no_spot_first, (USE_OBJECT, NO_SPACE)),
        ("a placeable whose own spot is none", &placeable_without_a_spot, (USE_OBJECT, NO_SPACE)),
        ("no spot when it is asked again", &no_spot_again, (USE_OBJECT, NO_SPACE)),
        ("no spot for a target moved", &moved_no_spot, (USE_OBJECT, NO_SPACE)),
        ("a door in reach, asked again, none", &|| in_reach_later(true), (MOVE_TO_OBJECT, NO_SPACE)),
        ("a move's countdown run out", &|| out_of_time(false), (MOVE_TO_OBJECT, crate::game::approach::TIMEOUT)),
        ("run out as it takes a new spot", &|| out_of_time(true), (MOVE_TO_OBJECT, crate::game::approach::TIMEOUT)),
        ("a walker that stands", &stands, (USE_OBJECT, INVALID_PATH)),
    ];
    for (case, refused, result) in cases {
        assert_eq!(refused(), [result], "{case}");
    }
}

/// When the melee approach's later run finds its walker within 1.0 of a placeable that is no door, it shall answer
/// arrived before its spot is asked again, so the move ends with success. [ApproachMelee 0x007AA893..0x007AA8D7]
#[test]
fn a_melee_approachs_later_run_in_reach_of_a_placeable_arrives_before_asking_its_spot() {
    assert_eq!(in_reach_later(false), [(MOVE_TO_OBJECT, SUCCESSFUL)]);
}

/// When the melee approach's walk sets off, the body shall immediately be told the weapon state of the start's int 2 (1
/// in combat, else 2), once. [ApproachMelee 0x007AA75D..0x007AA76E, GetMovementMode 0x00745250 stored at 0x00745A1B]
#[test]
fn a_melee_approach_that_sets_off_tells_the_body_its_weapon_state_once() {
    for (case, combat, mode) in [("out of combat", false, 2), ("in combat", true, 1)] {
        let (mut w, c, _) = use_fixture(ObjectType::Creature, Vec3::new(3.0, 0.0, 0.0), |t| use_of(t, 0.0));
        if combat {
            into_combat(&mut w, c);
        }
        let mut host = spot_body();
        let mut grid = open_ground();
        step_on(&mut w, &mut host, c, 0.0, &mut grid);
        assert_eq!(host.weapon_modes, [mode], "{case}");
        let mut now = 0.05;
        while use_walk(&w, c).is_none() {
            assert!(now < 2.5 && !w.finished(c), "{case}: the walk begins");
            step_on(&mut w, &mut host, c, now, &mut grid);
            now += 0.05;
        }
        step_on(&mut w, &mut host, c, now, &mut grid);
        assert_eq!(host.weapon_modes, [mode], "{case}: the first run's alone");
        assert_eq!(
            front_walk(&w, c).and_then(|k| k.band).expect("the band").float2,
            0.0,
            "{case}"
        );
    }
}

/// ApproachMelee returns success in reach (0x007AA74F). Otherwise its first MoveUpdate
/// (0x007AA7CC) filters a continuing walk through FilterMoveResult (0x007A9894),
/// where MoveBlockedByHoldPosition (0x007A2AE0) checks effect bit 1.
#[test]
fn a_rooted_user_can_use_an_object_in_reach_but_fails_a_walk_on_the_first_tick() {
    for distance in [0.5, 3.0] {
        let at = Vec3::X * distance;
        let (mut w, c, _) = use_fixture(ObjectType::Creature, at, |t| use_of(t, 0.0));
        disable_movement(&mut w, c);
        let mut host = Bare {
            spot: Some(at.xy()),
            ..Bare::default()
        };
        step_on(&mut w, &mut host, c, 0.0, &mut open_ground());
        if distance == 0.5 {
            assert!(host.weapon_modes.is_empty());
            assert!(events(&mut w).iter().any(|e| e.1 == EVENT_TYPE_USE));
            assert!(w.finished(c));
        } else {
            assert_eq!(host.weapon_modes, [2]);
            assert_eq!(completes(&mut w, c), [(USE_OBJECT, -8)]);
        }
    }
}

/// While the melee approach walks, it shall ask its spot again only once 1500 ms of updates have run out or its target
/// has moved, its walk going on with what is left otherwise. [ApproachMelee 0x007AA6E6, 0x007AA71D, 0x007AA8DD..
/// 0x007AA92D; ApproachGoalMoved 0x007A50F0; USE_SPOT_RENEW_MS]
#[test]
fn a_melee_approach_asks_its_spot_again_only_once_1500_ms_ran_out_or_its_target_moved() {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    let walk = use_walk(&w, c).expect("the walk");
    assert_eq!(walk.seen, Vec2::new(3.0, 0.0), "the target's place kept");
    assert!(walk.renew_ms <= crate::game::approach::USE_SPOT_RENEW_MS && walk.renew_ms > 0);
    assert_eq!(walk.spot.xy(), Vec2::new(2.0, 0.0));
    let left = walk.renew_ms;
    // No spot to find: an ask would fail the walk.
    host.spot = None;
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(w.orders(c).unwrap().current.is_some(), "nothing asked");
    assert_eq!(
        use_walk(&w, c).expect("the walk").renew_ms,
        left - BENCH_MS as i32,
        "one update's milliseconds off"
    );
}

/// When the melee approach asks its spot again, it shall take a spot more than 0.1 m from its own as the new goal, and
/// within 0.1 m keep its goal, its countdown back at 1500 ms. [ApproachMelee 0x007AA976..0x007AA9A4]
#[test]
fn a_melee_approach_takes_a_spot_asked_again_as_its_goal_only_past_a_tenth() {
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = Some(Vec2::new(2.05, 0.0));
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(searching(&w, c).is_none(), "no new search for 0.05 m");
    let u = use_walk(&w, c).expect("the walk goes on");
    assert_eq!(u.spot.xy(), Vec2::new(2.0, 0.0));
    assert_eq!(u.renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);
    let (mut w, c, _, mut host, mut grid, now) = use_walking();
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = Some(Vec2::new(2.0, 1.0));
    step_on(&mut w, &mut host, c, now, &mut grid);
    assert!(!w.finished(c));
    let goal = searching(&w, c)
        .map(|s| s.goal.xy())
        .or(use_walk(&w, c).map(|u| u.spot.xy()));
    assert_eq!(goal, Some(Vec2::new(2.0, 1.0)), "the new spot is the goal");
}

/// When the move update answers -9 with the melee approach's own target as the blocker, the approach shall ask its spot
/// again and walk on, on every such -9; a retry that finds no spot fails with -5. [ApproachMelee 0x007AA7D1..
/// 0x007AA862, 0x007AA822, 0x007AA846]
#[test]
fn a_melee_approach_barred_by_its_own_target_asks_its_spot_again_each_time() {
    // A wall of blocked cells across column 12 (x 1.25), its middle rows a shut door (kind 7), the placeable on the
    // door.
    let barred = || {
        let mut g = open_ground();
        for row in 0..20 {
            g.set_kind(row, 12, if (9..=11).contains(&row) { 7 } else { 8 });
        }
        g
    };
    let run = |retry_spots: &[Option<Vec2>]| {
        let (mut w, c, p) = use_fixture(ObjectType::Creature, Vec3::new(1.25, 0.25, 0.0), |t| use_of(t, 0.0));
        let mut host = Bare {
            spot: Some(Vec2::new(2.0, 0.25)),
            retry_spot: Some(retry_spots[0]),
            ..Bare::default()
        };
        let mut grid = barred();
        let mut retries = 0;
        for i in 0..60 {
            step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&COVERING));
            let respot = match steps(&w, c).first() {
                Some(SubAction::ApproachMelee(step)) => step
                    .walk
                    .searching
                    .as_ref()
                    .filter(|s| s.calls == 0 && s.kind == Search::Respot)
                    .map(|_| step.renew_ms),
                _ => None,
            };
            if let Some(renew_ms) = respot {
                assert_eq!(renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);
                retries += 1;
                let next = retry_spots[retries % retry_spots.len()];
                host.retry_spot = Some(next);
            }
            if w.finished(c) {
                break;
            }
        }
        (w, c, p, host, retries)
    };
    let (mut w, c, p, host, retries) = run(&[Some(Vec2::new(2.0, 0.75)), Some(Vec2::new(2.0, 0.25))]);
    assert_eq!(w.path_blocker(c), Some(p), "the target bars the path");
    assert!(retries >= 2, "asked again on each -9: {retries}");
    assert!(ended(&mut w, c).is_empty(), "the walk goes on");
    // Distinct barred retry spots preserve vanilla `skip_primary = true` without triggering the near-side fallback.
    let retries_asked = host.spot_retries.borrow();
    assert!(!retries_asked[0], "initial ask uses skip_primary = false");
    assert!(
        retries_asked[1..].iter().all(|&r| r),
        "distinct retry spots never fall back: {retries_asked:?}"
    );
    let (mut w, c, _, _, retries) = run(&[Some(Vec2::new(2.0, 0.75)), None]);
    assert_eq!(retries, 1);
    assert_eq!(ended(&mut w, c), [(USE_OBJECT, crate::game::swing::NO_SPACE)]);
}

/// MoveUpdate cancels the temporary waypoints before the first leg of the new search (0x007A92B2).
/// A door barring that leg leaves no waypoint for ApproachMelee's retry to hold.
#[test]
fn a_barred_first_leg_does_not_restore_the_previous_use_spot() {
    use crate::ai::pathfinding::contract_support::{centre, walled};

    let mut grid = walled(Some((7, 0)));
    let start = centre(&grid, 2, 5).extend(0.0);
    let near = centre(&grid, 2, 6);
    let far = centre(&grid, 2, 11);
    let at = centre(&grid, 2, 8).extend(0.0);
    let (mut w, c, door) = use_fixture(ObjectType::Creature, at, |t| use_of(t, 0.0));
    w.placeable_mut(door).unwrap().base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
    w.move_place(c, Some(start), None);
    let mut host = Bare {
        here: start,
        spot: Some(near),
        retry_spot: Some(Some(near)),
        ..Bare::default()
    };
    step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&COVERING));
    use_walk_mut(&mut w, c).unwrap().renew_ms = 0;
    host.spot = Some(far);
    step_with(&mut w, &mut host, c, 0.05, Some(&mut grid), Some(&COVERING));
    assert_eq!(host.controller.path, [near.extend(0.0); 2]);
    assert_eq!(host.controller.next, 1);

    step_with(&mut w, &mut host, c, 0.1, Some(&mut grid), Some(&COVERING));
    assert_eq!(w.path_blocker(c), Some(door));
    assert_eq!(host.spot_retries.borrow().last(), Some(&true));
    assert!(host.controller.path.is_empty(), "{:?}", host.controller.path);
    assert_eq!(host.controller.next, 0);
}

/// Sloth-door facing-plane crossing livelock (#603): when `ApproachMelee`'s barred retry (`skip_primary = true`)
/// returns the exact same barred spot (`!use_spot_moved`), fall back to `skip_primary = false` (near side) so the
/// hero recovers the reachable spot and opens the door.
#[test]
fn a_barred_retry_repeating_the_same_spot_falls_back_to_near_side_and_opens_the_door() {
    let mut grid = open_ground();
    for row in 0..20 {
        grid.set_kind(row, 12, if (9..=11).contains(&row) { 7 } else { 8 });
    }
    let (mut w, c, door) = use_fixture(ObjectType::Creature, Vec3::new(1.25, 0.25, 0.0), |t| use_of(t, 0.0));
    w.placeable_mut(door).unwrap().base_type = Some(crate::world::objects::door::DOOR_BASE_TYPE);
    // Undrawn creature so `step_undrawn` advances it along the recovered SW path into `UseObject`.
    crate::world::objects::scene::set_visible(&mut crate::scripting::delivery::functions(&mut w).game, c, false, 0.0);
    crate::world::objects::scene::set_visibility_immediate(&mut w, c, false);

    let barred_ne = Vec2::new(2.0, 0.25);
    let reachable_sw = Vec2::new(0.5, 0.25);
    let mut host = Bare {
        spot: Some(barred_ne),
        retry_spot: Some(Some(barred_ne)),
        ..Bare::default()
    };

    // Tick 0: first_run asks `skip_primary = false` -> picks NE (barred immediately on a flat grid), and its first
    // retry repeats NE on both sides. Then simulate crossing the door's facing plane so `skip_primary = false` now
    // returns reachable SW while `skip_primary = true` still repeats barred NE.
    step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&COVERING));
    host.spot_retries.borrow_mut().clear();
    host.spot = Some(reachable_sw);

    let mut saw_fallback = false;
    for i in 1..120 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&COVERING));
        if let Some(SubAction::ApproachMelee(step)) = steps(&w, c).first()
            && step.spot.xy() == reachable_sw
            && !saw_fallback
        {
            assert_eq!(step.renew_ms, crate::game::approach::USE_SPOT_RENEW_MS);
            saw_fallback = true;
        }
        if w.finished(c) {
            break;
        }
    }
    assert!(saw_fallback, "barred retry fell back to reachable SW spot");
    assert_eq!(
        *host.spot_retries.borrow(),
        vec![true, false],
        "barred retry asks skip_primary = true (repeats NE) then falls back to skip_primary = false (SW)"
    );
    assert_eq!(ended(&mut w, c), [(USE_OBJECT, SUCCESSFUL)], "door opened");
}

/// When a barred walk under way retries and both `skip_primary = true` and `skip_primary = false` repeat the exact
/// same barred spot, `FinishDirectPath` (0x00A62C30) truncates the controller's path to `[held, held]` (`next = 1`) on
/// the barred tick and `renew_ms` is left unreset so the 1500 ms timer still expires (#603).
#[test]
fn a_barred_retry_repeating_same_spot_on_both_sides_keeps_renew_timer_and_finishes_direct_path() {
    let mut grid = open_ground();
    for row in 0..20 {
        grid.set_kind(row, 12, if (9..=11).contains(&row) { 7 } else { 8 });
    }
    let (mut w, c, door) = use_fixture(ObjectType::Creature, Vec3::new(1.25, 0.25, 0.0), |t| use_of(t, 0.0));
    let barred_ne = Vec2::new(2.0, 0.25);
    let mut host = Bare {
        spot: Some(barred_ne),
        retry_spot: Some(Some(barred_ne)),
        ..Bare::default()
    };

    // Start the approach (tick 0 queues a Search::Respot with calls = 0). Advance `calls` to 1 and place an active
    // multi-waypoint path on the controller (as after an earlier `Answer::Searching` / partial leg), so tick 1 runs
    // the non-first search call that returns `Answer::Barred` and triggers `HoldAtWaypoint` + `StopMovement(false)` +
    // `FinishDirectPath` (0x007A9130 / 0x007AA560).
    step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&COVERING));
    if let Some(SubAction::ApproachMelee(step)) = w
        .orders_mut(c)
        .and_then(|o| o.sub_actions.entries_mut().first_mut())
        .map(|e| &mut e.action)
        && let Some(search) = step.walk.searching.as_mut()
    {
        search.calls = 1;
    }
    let held = Vec3::new(0.4, 0.0, 0.0);
    host.controller.path = vec![Vec3::ZERO, held, Vec3::new(0.8, 0.0, 0.0)];
    host.controller.next = 1;

    step_with(&mut w, &mut host, c, 0.05, Some(&mut grid), Some(&COVERING));
    assert_eq!(w.path_blocker(c), Some(door), "search hit the barred door");
    let Some(SubAction::ApproachMelee(step)) = steps(&w, c).first() else {
        panic!("ApproachMelee must remain active");
    };
    assert!(
        step.renew_ms < crate::game::approach::USE_SPOT_RENEW_MS,
        "same-spot retry must not reset renew_ms (got {})",
        step.renew_ms
    );
    assert_eq!(
        host.controller.path,
        vec![held, held],
        "FinishDirectPath on barred tick"
    );
    assert_eq!(host.controller.next, 1, "FinishDirectPath sets next = 1");
}

#[test]
fn placeable_use_object_advances_queue() {
    use crate::scripting::commands::names::COMMAND_USE_OBJECT;
    for (missing, status) in [(false, SUCCESSFUL), (true, INVALID_DATA)] {
        let mut s = Stage::new();
        let p = s.w.add(ObjectType::Placeable, "user", "", s.area, Vec3::ZERO);
        let t = s.w.add(ObjectType::Placeable, "target", "", s.area, Vec3::X);
        for id in [p, t] {
            s.w.activity_mut(id).unwrap().active = true;
            s.w.placeable_mut(id).unwrap().durability.health = 1;
        }
        let use_it = s
            .cmd(p, COMMAND_USE_OBJECT, &[O(if missing { GONE } else { t }), I(0)])
            .remove(0);
        let wait = s.wait(p, 1.0);
        s.add(p, &use_it, 0, 0, 0);
        s.add(p, &wait, 0, 0, 0);
        let mut heard = Vec::new();
        for _ in 0..3 {
            s.frame(BENCH_MS);
            heard.extend(events(&mut s.w));
        }
        assert_eq!(
            heard.iter().filter(|e| e.0 == t && e.1 == EVENT_TYPE_USE).count(),
            usize::from(!missing)
        );
        // Int 2 is a UseAbility's alone (`SendCommandComplete` 0x00743DD0, the type's test at 0x00743EA8).
        assert_eq!(
            heard
                .into_iter()
                .filter(|e| e.0 == p && e.1 == COMMAND_COMPLETE)
                .map(|e| e.3)
                .collect::<Vec<_>>(),
            [vec![USE_OBJECT, status]]
        );
        assert_eq!(s.w.under_way(p).unwrap().kind, WAIT);
    }
}

#[test]
fn round_trip_melee_attack_on_placeable_keeps_use_spot_approach() {
    let (mut w, c, p, _, mut grid, now) = walking_to_placeable(|t| CommandData {
        kind: ATTACK,
        objects: vec![t],
        floats: vec![0.0, 0.0, 0.0, 0.0, 0.0, 2.5],
        ..Default::default()
    });
    let (queue, current, subs) = w.saved_commands(c, &|_, _| None);
    w.load_commands(c, current.as_ref(), &queue, subs);
    step_on(&mut w, &mut spot_body(), c, now, &mut grid);
    assert_eq!(completes(&mut w, c), []);
    let walk = use_walk(&w, c).expect("restored use spot approach");
    assert_eq!(
        (walk.target, walk.mode, walk.timeout, walk.spot.xy()),
        (p, 1, Some(2.5), Vec2::new(2.0, 0.0))
    );

    // The same sub-action number still uses the ring for a creature after a load.
    let (mut s, c) = alone();
    let foe = s.creature(Vec3::new(3.0, 0.0, 0.0));
    s.w.add_command(
        c,
        CommandData {
            kind: ATTACK,
            objects: vec![foe],
            ..Default::default()
        },
    );
    step_on(&mut s.w, &mut Bare::default(), c, 0.0, &mut grid);
    let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
    s.w.load_commands(c, current.as_ref(), &queue, subs);
    step_on(&mut s.w, &mut Bare::default(), c, 0.05, &mut grid);
    assert!(matches!(steps(&s.w, c)[..], [SubAction::ApproachMelee(a), ..] if a.target == foe));
}

/// Vector 1 in ApproachRanged (0x007AA200) starts at the target's full position. PlainApproachGoal
/// asks for a safe point on that floor, which can differ from the ground under a bridge.
#[test]
fn approach_ranged_searches_from_the_targets_height() {
    let (mut s, c) = alone();
    let at = Vec3::new(3.0, 0.0, 8.0);
    let target = s.creature(at);
    queue(&mut s.w, c, move_to_object(target, 1.0, 0.0));
    let mut host = Bare::default();
    step_on(&mut s.w, &mut host, c, 0.0, &mut open_ground());
    assert_eq!(host.jump_asked.borrow().as_ref().unwrap().0, at);
}

/// The direct test selects a candidate. The actual retreat still cancels modes, grounds the winner
/// and requests a path with the target's obstacle lifted. [0x007AA4AB, 0x007A595D, 0x007A92BB]
#[test]
fn move_away_from_object_requests_a_path_to_the_grounded_goal() {
    use crate::scripting::commands::names::COMMAND_MOVE_AWAY_FROM_OBJECT;
    let distance = 4.0;
    for blocked in [false, true] {
        let (mut s, c) = alone();
        let at = Vec3::new(-1.0, 0.0, 0.0);
        let target = s.creature(at);
        let order = s
            .cmd(c, COMMAND_MOVE_AWAY_FROM_OBJECT, &[O(target), F(distance), I(1)])
            .remove(0);
        s.add(c, &order, 0, 0, 0);
        s.w.creature_data_mut(c).modal = vec![5];
        let mut host = Bare::default();
        let mut grid = open_ground();
        if blocked {
            // No direction passes Direct when its first sample is in a wall.
            grid.set_kind(10, 10, 8);
        }
        let data = Modes { ground: Some(0.25) };
        step_with(&mut s.w, &mut host, c, 0.0, Some(&mut grid), Some(&data));
        assert_eq!(cancelled(&mut s.w, c), ["t5"]);
        if blocked {
            assert_eq!(completes(&mut s.w, c), [(MOVE_TO_OBJECT, INVALID_PATH)]);
            continue;
        }
        let goal = follow_walk(&s.w, c).unwrap().walk.goal.unwrap();
        assert_eq!(goal.z, 0.25);
        assert!((goal.xy().distance(at.xy()) - distance).abs() < 1e-5);
        assert_eq!(s.w.path_target(c), Some(target));
        s.w.move_place(target, Some(Vec3::Y * 2.0), None);
        step_with(&mut s.w, &mut host, c, 0.05, Some(&mut grid), Some(&data));
        assert_eq!(follow_walk(&s.w, c).unwrap().walk.goal, Some(goal));
    }
}

#[test]
fn move_to_object_honours_use_original_position() {
    for reload in [false, true] {
        for original in [false, true] {
            let (mut s, c) = alone();
            let start = Vec3::new(3.0, 0.0, 0.0);
            let moved = Vec3::new(3.0, 2.0, 0.0);
            let target = s.creature(start);
            let order = s
                .cmd(
                    c,
                    COMMAND_MOVE_TO_OBJECT,
                    &[O(target), I(0), F(0.0), I(i32::from(original)), F(1.0)],
                )
                .remove(0);
            s.add(c, &order, 0, 0, 0);
            let mut host = Bare::default();
            let mut grid = open_ground();
            step_on(&mut s.w, &mut host, c, 0.0, &mut grid);
            if reload {
                let (queue, current, subs) = s.w.saved_commands(c, &|_, _| None);
                assert_eq!(subs.as_ref().unwrap()[0].data.is_flag_set(5), original);
                s.w.load_commands(c, current.as_ref(), &queue, subs);
                host = Bare::default();
                step_on(&mut s.w, &mut host, c, 0.05, &mut grid);
            }
            assert_eq!(follow_walk(&s.w, c).unwrap().seen, Some(start.xy()));
            s.w.move_place(target, Some(moved), None);
            step_on(&mut s.w, &mut host, c, 0.1, &mut grid);
            let walk = follow_walk(&s.w, c).unwrap();
            let want = if original { start } else { moved }.xy();
            assert_eq!((walk.seen, walk.walk.band.unwrap().goal), (Some(want), want));
        }
    }
}

// The attack's and the use's approaches: the walks' own sub-actions 4 and 15.

/// Isolate the requested approach, replacing the default attack's melee approach and preparation.
/// Leave auto-cancel mode 5 on until the walk sets off.
fn approaching(w: &mut World, c: u32, kind: i32, target: u32, walk: SubAction) {
    w.creature_data_mut(c).modal = vec![5];
    w.add_command(
        c,
        CommandData {
            kind,
            objects: vec![target],
            ..CommandData::default()
        },
    );
    w.start_next(c, &NoTables);
    events(w);
    w.orders_mut(c).unwrap().sub_actions = crate::game::carry_out::SubActionList::of(vec![Entry::giving_way(walk)]);
}

/// The ranged weapon's approach `AttackStart` (0x00742FD0) puts first: within `range` of `target` and both spaces, flag
/// 7 its sight, int 2 drawing.
fn shot_walk(target: u32, range: f32) -> SubAction {
    SubAction::ApproachRanged(ApproachRanged {
        mode: 1,
        sight: true,
        ..ApproachRanged::new(target, (range, 0.5), false)
    })
}

/// When an attack's or a use's approach sets off, the owner's step shall immediately switch off its modes whose
/// AutoCancel has bit 0, the melee approach (4) and the ranged one (15) alike, as a move's walk does.
/// [ApproachRanged 0x007AA4AB, ApproachMelee 0x007AA786: CheckModalAbilities(1, 0, 0)]
#[test]
fn audit_ai_ranged_attack_cancels_auto_modes_on_departure() {
    for (case, kind, melee) in [
        ("a ranged attack", ATTACK, false),
        ("a melee attack", ATTACK, true),
        ("a ranged ability", USE_ABILITY, false),
        ("a melee ability", USE_ABILITY, true),
    ] {
        let (mut w, area, c) = live();
        let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_health(&mut w, foe, 10.0);
        let walk = if melee {
            SubAction::ApproachMelee(ApproachMelee::new(foe, None, 1))
        } else {
            shot_walk(foe, 2.0)
        };
        approaching(&mut w, c, kind, foe, walk);
        let mut host = Bare::default();
        step_with(&mut w, &mut host, c, 0.0, Some(&mut open_ground()), Some(&NO_GROUND));
        assert_eq!(cancelled(&mut w, c), ["t5"], "{case}");
        assert_eq!(host.weapon_modes, [1], "{case}: drawn over the legs");
    }
}

/// When a real melee attack is queued at a creature out of reach, its start shall put the melee approach (4) and the
/// preparation (50), and the approach shall walk to the attacker's place on the target's melee ring.
/// [AttackStart 0x00742FD0; ApproachMelee 0x007AA560]
#[test]
fn an_attack_out_of_reach_draws_on_the_move_and_walks_to_its_ring_place() {
    let (mut w, area, c) = live();
    let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
    set_health(&mut w, foe, 10.0);
    queue(
        &mut w,
        c,
        CommandData {
            kind: ATTACK,
            objects: vec![foe],
            ..CommandData::default()
        },
    );
    let mut host = Bare::default();
    let mut grid = open_ground();
    step_with(
        &mut w,
        &mut host,
        c,
        0.0,
        Some(&mut grid),
        Some(&crate::world::game::HUMAN_SPACES),
    );
    let numbers: Vec<u32> = steps(&w, c).iter().map(|s| s.number()).collect();
    assert_eq!(numbers, [4, 50]);
    assert_eq!(host.weapon_modes, [1]);
    let SubAction::ApproachMelee(walk) = steps(&w, c)[0] else {
        panic!("the melee approach");
    };
    assert!(
        walk.spot.x < 4.0 && walk.spot.x > 2.0,
        "{:?}: the ring place, short of the target",
        walk.spot
    );
}

/// If a ranged approach's target comes within its band while the walk's search to the new goal is barred by a shut
/// door, then the approach shall fail with -9, the search answered before the band's test.
/// [ApproachRanged 0x007AA200 (SetApproachGoal on a moved target), MoveUpdate 0x007A9130: the search block before the
/// band and sight at 0x007A964C]
#[test]
fn audit_ai_ranged_attack_search_error_precedes_arrival() {
    /// The grid's cell kinds of a wall and of a shut door.
    const WALL: u8 = 8;
    const SHUT_DOOR: u8 = 7;
    let (mut w, area, c) = live();
    let mut host = Bare::default();
    let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
    set_health(&mut w, foe, 10.0);
    // A range of 3 m: the walker at the origin is out of the band of a target at 4 m.
    approaching(&mut w, c, ATTACK, foe, shot_walk(foe, 3.0));
    let mut grid = open_ground();
    step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&COVERING));
    assert!(
        follow_walk(&w, c).is_some() && completes(&mut w, c).is_empty(),
        "the walk under way"
    );
    // A wall at x 1.5..2 with a shut door on the walker's line, and the target come to 3 m behind it: its goal
    // (2.5, 0) has the walker within its band of 2.5 m, seen, but the way to it is barred.
    for row in 0..20 {
        grid.set_kind(row, 13, if (9..=10).contains(&row) { SHUT_DOOR } else { WALL });
    }
    let _door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::new(1.75, 0.0, 0.0));
    w.place_mut(foe).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
    let mut answered = None;
    for i in 1..40 {
        step_with(&mut w, &mut host, c, i as f32 * 0.05, Some(&mut grid), Some(&COVERING));
        let done = completes(&mut w, c);
        if !done.is_empty() || w.finished(c) {
            answered = Some(done);
            break;
        }
    }
    assert_eq!(answered, Some(vec![(ATTACK, PATH_ACTION_REQUIRED)]));
}

/// If a melee approach's creature has its movement disabled after its first run, then its next run shall fail with -8
/// after asking the ring's place, an ability's melee approach as an attack's. [ApproachMelee 0x007AA870]
#[test]
fn audit_ai_melee_cast_checks_roots_after_departure() {
    for kind in [ATTACK, USE_ABILITY] {
        let (mut w, area, c) = live();
        let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_health(&mut w, foe, 10.0);
        approaching(
            &mut w,
            c,
            kind,
            foe,
            SubAction::ApproachMelee(ApproachMelee::new(foe, None, 0)),
        );
        let mut host = Bare::default();
        let mut grid = open_ground();
        step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&NO_GROUND));
        assert!(completes(&mut w, c).is_empty(), "{kind}: walks");
        disable_movement(&mut w, c);
        step_with(&mut w, &mut host, c, 0.05, Some(&mut grid), Some(&NO_GROUND));
        assert_eq!(completes(&mut w, c), [(kind, TURN_DISABLED)], "{kind}");
    }
}

/// ApproachRanged returns -7 directly (0x007AA28F). AttackEnd and UseAbilityEnd reach EndShared's
/// RequestStop (0x00746A1D) with the route intact. MoveToObjectEnd drops it first (0x00746DED).
#[test]
fn losing_a_ranged_target_leaves_the_stop_to_the_command_end() {
    for kind in [USE_ABILITY, ATTACK, MOVE_TO_OBJECT] {
        let (mut w, area, c) = live();
        let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_health(&mut w, foe, 10.0);
        approaching(&mut w, c, kind, foe, shot_walk(foe, 2.0));
        let mut host = Bare::default();
        let mut grid = open_ground();
        step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&COVERING));
        assert_eq!(host.controller.motion, Motion::Moving);
        let path = host.controller.path.clone();
        assert!(!path.is_empty());

        set_health(&mut w, foe, 0.0);
        step_with(&mut w, &mut host, c, 0.05, Some(&mut grid), Some(&COVERING));
        assert_eq!(completes(&mut w, c), [(kind, TARGET_DESTROYED)]);
        // Bare leaves the command end for the host to deliver.
        for end in w.take_command_ends(c) {
            crate::game::end_shared::end_controller(&mut host.controller, end.drop_walk, end.turn_end);
        }
        if kind == MOVE_TO_OBJECT {
            assert_eq!(host.controller.motion, Motion::Idle);
            assert!(host.controller.path.is_empty());
        } else {
            assert_eq!(host.controller.motion, Motion::Stopping);
            assert_eq!(host.controller.path, path);
        }
    }
}

/// If an approach's target is a placeable already destroyed, then the approach shall fail with -7, a use's ranged
/// approach as any other. [ApproachTargetValid 0x007A59C0: ForScript_IsDead; CCPlaceable::IsDead 0x00750F50]
#[test]
fn audit_ai_cast_rejects_a_destroyed_placeable() {
    let (mut w, area, c) = live();
    let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::new(4.0, 0.0, 0.0));
    w.placeable_mut(p).unwrap().durability.health = 0;
    assert!(w.is_dead(p));
    let walk = SubAction::ApproachRanged(ApproachRanged::new(p, (2.0, 0.0), false));
    approaching(&mut w, c, USE_ABILITY, p, walk);
    step_with(&mut w, &mut Bare::default(), c, 0.0, Some(&mut open_ground()), None);
    assert_eq!(completes(&mut w, c), [(USE_ABILITY, TARGET_DESTROYED)]);
}

/// Improvement over the exe (PROTECTED_IMPROVEMENTS A18, 33a7a18d0): if a melee approach's walker stands, or has
/// nothing left to walk, within melee reach of its target but off its ring place, then the approach shall be done and
/// the attack go on to its blow, where the exe asks `InMeleeReach` at the first run alone and holds the walker until
/// the standing limit. [ApproachMelee 0x007AA560: InMeleeReach 0x006A3D00 at 0x007AA749 only]
#[test]
fn audit_ai_stalled_melee_attack_still_needs_the_ring_goal() {
    for (case, stalled) in [("standing", true), ("walked out", false)] {
        let (mut w, area, c) = live();
        let foe = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        set_health(&mut w, foe, 10.0);
        approaching(
            &mut w,
            c,
            ATTACK,
            foe,
            SubAction::ApproachMelee(ApproachMelee::new(foe, None, 1)),
        );
        let mut host = Bare::default();
        let mut grid = open_ground();
        step_with(&mut w, &mut host, c, 0.0, Some(&mut grid), Some(&NO_GROUND));
        while searching(&w, c).is_some() {
            step_with(&mut w, &mut host, c, 0.05, Some(&mut grid), Some(&NO_GROUND));
        }
        let spot = match steps(&w, c)[0] {
            SubAction::ApproachMelee(walk) => walk.spot,
            _ => panic!("{case}: the melee approach"),
        };
        // A quarter of the way in from the ring place toward the target: within reach, off the place.
        let here = spot.xy().extend(0.0) * 0.75 + Vec3::new(4.0, 0.0, 0.0) * 0.25;
        w.place_mut(c).unwrap().position = here;
        host.here = here;
        let goal = spot.xy();
        assert!(!crate::game::combat::melee_ring::on_place(here.xy(), goal), "{case}");
        let walking = &mut w.orders_mut(c).unwrap().sub_actions.entries_mut()[0].action;
        let SubAction::ApproachMelee(walk) = walking else {
            unreachable!()
        };
        if stalled {
            walk.walk.stall.restart();
            walk.walk.stall.placed(here.xy());
            walk.walk.stall.stood(here.xy(), 32.0, true, COUNTED_LEVEL);
        } else {
            host.controller.path.clear();
            host.controller.next = 0;
        }
        step_with(&mut w, &mut host, c, 1.0, Some(&mut grid), Some(&NO_GROUND));
        let numbers: Vec<u32> = steps(&w, c).iter().map(|s| s.number()).collect();
        assert_ne!(numbers.first(), Some(&4), "{case}: the approach is done");
    }
}
