use super::*;
use crate::ai::movement::{disable_controller_collision, set_controller_interaction_count};
use crate::animation::sync_align::REVERSE_RATE;
use crate::game::commands::MOVE_TO_POINTS;
use crate::game::effects::EffectData;
use crate::game::effects::animation::{EFFECT_KNOCKDOWN, PARALYZE_PRIORITY, TYPE_PARALYZE};
use crate::scripting::commands::names::GET_OBJECT_ACTIVE;

/// Whether a script's GetObjectActive answers true for `o`.
fn active(s: &mut Stage, o: u32) -> bool {
    s.cmd(o, GET_OBJECT_ACTIVE, &[O(o)]) == [I(1)]
}

/// When a move ends with any result but 1, or any turn ends, the type's end shall immediately drop the creature's
/// walk with no stop clip. [MoveToLocationEnd 0x00746D60 at 0x00746D75..0x00746D7D, MoveToPointsEnd 0x00746DC0,
/// MoveToObjectEnd 0x00746DD0 (Drive's too), TurnEnd 0x00746E10, DropWalk 0x006A2A20]
#[test]
fn a_move_that_did_not_succeed_and_any_turn_drop_the_walk() {
    // (case, the type, the result, whether the owner is a creature, whether the walk is dropped)
    type Case = (&'static str, i32, i32, bool, bool);
    #[rustfmt::skip]
    const CASES: [Case; 18] = [
        ("a move to a location cleared", MOVE_TO_LOCATION, CLEARED, true, true),
        ("a move to a location failing", MOVE_TO_LOCATION, -4, true, true),
        ("a move to a location failing otherwise", MOVE_TO_LOCATION, FAILURE, true, true),
        ("a move to a location arriving", MOVE_TO_LOCATION, SUCCESSFUL, true, false),
        ("a move through places cleared", MOVE_TO_POINTS, CLEARED, true, true),
        ("a move through places failing", MOVE_TO_POINTS, FAILED, true, true),
        ("a move through places arriving", MOVE_TO_POINTS, SUCCESSFUL, true, false),
        ("a move to an object failing", MOVE_TO_OBJECT, -4, true, true),
        ("a move to an object arriving", MOVE_TO_OBJECT, SUCCESSFUL, true, false),
        ("a drive cleared", DRIVE, CLEARED, true, true),
        ("a drive arriving", DRIVE, SUCCESSFUL, true, false),
        ("a turn done", TURN, SUCCESSFUL, true, true),
        ("a turn failing", TURN, FAILED, true, true),
        ("a wait cleared", WAIT, CLEARED, true, false),
        ("an equip failing", EQUIP_ITEM, FAILED, true, false),
        ("an unequip done", UNEQUIP_ITEM, SUCCESSFUL, true, false),
        ("a placeable's move failing", MOVE_TO_LOCATION, -4, false, false),
        ("a placeable's move cleared", MOVE_TO_LOCATION, CLEARED, false, false),
    ];
    for (case, kind, status, is_creature, drops) in CASES {
        let (mut w, area, c) = owner();
        let o = if is_creature { c } else { placeable(&mut w, area) };
        w.take_all_command_ends();
        w.command_ended(&NoTables, o, &of(kind), status, status != CLEARED);
        assert_eq!(w.walk_dropped(o), drops, "{case}");
    }
}

/// If the owner's deactivation is pending when a move or a PlayAnimation ends, then the type's end shall immediately
/// make it inactive after the shared end, its waiting commands not static dropped. [MoveToLocationEnd 0x00746D60: the
/// byte +0x421 at 0x00746D87, slot +0x140(0) at 0x00746DA9; MoveToPointsEnd 0x00746DC0; PlayAnimationEnd 0x00746E80 at
/// 0x00746ED0, 0x00746EEF; ClearAllCommands(1, 1) 0x0073C930]
#[test]
fn a_move_or_animation_ending_with_a_pending_deactivation_deactivates_its_owner() {
    // (case, the type, the result, the signal clear, the mark set, whether inactive after)
    type Case = (&'static str, i32, i32, bool, bool, bool);
    #[rustfmt::skip]
    const CASES: [Case; 14] = [
        ("a move arriving", MOVE_TO_LOCATION, SUCCESSFUL, false, true, true),
        ("a move failing", MOVE_TO_LOCATION, -4, false, true, true),
        ("a move cleared", MOVE_TO_LOCATION, CLEARED, false, true, true),
        ("a move through places arriving", MOVE_TO_POINTS, SUCCESSFUL, false, true, true),
        ("a move through places failing", MOVE_TO_POINTS, -4, false, true, true),
        ("a move through places cleared", MOVE_TO_POINTS, CLEARED, false, true, true),
        ("an animation done", PLAY_ANIMATION, SUCCESSFUL, false, true, true),
        ("an animation failing", PLAY_ANIMATION, FAILED, false, true, true),
        ("an animation cleared", PLAY_ANIMATION, CLEARED, false, true, true),
        ("a silent animation failing, with no event to wait for", PLAY_ANIMATION, FAILURE, true, true, true),
        ("a wait does not deactivate", WAIT, SUCCESSFUL, false, true, false),
        ("an unmarked move stays active", MOVE_TO_LOCATION, SUCCESSFUL, false, false, false),
        ("an unmarked move cleared stays active", MOVE_TO_LOCATION, CLEARED, false, false, false),
        ("an unmarked animation stays active", PLAY_ANIMATION, FAILED, false, false, false),
    ];
    for (case, kind, status, silent, marked, inactive) in CASES {
        let (mut w, _, c) = owner();
        for is_static in [false, true] {
            w.orders_mut(c)
                .unwrap()
                .commands
                .push_back(CommandData { is_static, ..of(WAIT) });
        }
        w.activity_mut(c).unwrap().deactivating = marked;
        w.command_ended(
            &NoTables,
            c,
            &CommandData { silent, ..of(kind) },
            status,
            status != CLEARED,
        );
        let a = w.activity(c).unwrap();
        assert_eq!(a.active, !inactive, "{case}");
        if inactive {
            assert!(!a.deactivating, "{case}: the mark cleared");
            assert_eq!(
                w.orders(c)
                    .unwrap()
                    .commands
                    .iter()
                    .map(|q| q.is_static)
                    .collect::<Vec<_>>(),
                [true],
                "{case}: the static kept"
            );
        } else if kind != WAIT {
            assert_eq!(w.orders(c).unwrap().commands.len(), 2, "{case}: the queue untouched");
        }
    }
    // The deactivation is the creature's own `SetActive(0)` (`CCCreature::SetActive` 0x006B5D90, the virtual the ends
    // call at 0x00746DA9 and 0x00746EEF), whose end gives a pooled creature back to its pool
    // (`CreaturePoolRef::SetAvailable(1)`, 0x006B5E9A..0x006B5EAB): a pooled creature sent off with bDeactivateAtEnd
    // can be taken by CreateObject again.
    for kind in [MOVE_TO_LOCATION, PLAY_ANIMATION] {
        let (mut w, _, c) = owner();
        w.ensure_pool_ref(c, "hurlock.utc");
        w.set_pool_available(c, false);
        w.activity_mut(c).unwrap().deactivating = true;
        w.command_ended(&NoTables, c, &of(kind), SUCCESSFUL, true);
        assert!(!w.activity(c).unwrap().active, "command {kind}: inactive");
        assert!(w.get_pool_available(c), "command {kind}: back in its pool");
    }
    // Through the stage: a creature's move with bDeactivateAtEnd, cleared, leaves it inactive to a script.
    let (mut s, c) = alone();
    let here = crate::test_support::location_cell();
    let walk = s.cmd(c, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(1)]).remove(0);
    s.give(c, &walk);
    s.frame(FRAME_MS);
    s.clear(c, true);
    assert_eq!((s.current(c), s.previous(c)), (0, MOVE_TO_LOCATION));
    assert!(!s.w.activity(c).unwrap().active);
    assert!(!active(&mut s, c), "GetObjectActive answers false");
    assert!(s.completes(c).iter().any(|&(kind, _)| kind == MOVE_TO_LOCATION));
}

/// If the owner whose deactivation is pending is a member of the active party, then a move's or PlayAnimation's end
/// shall only clear the mark, the owner left active with its queue. [CCCreature::SetActive 0x006B5D90, IsFollower]
#[test]
fn a_party_members_pending_deactivation_is_only_cleared() {
    for kind in [MOVE_TO_LOCATION, PLAY_ANIMATION] {
        let (mut w, _, c) = owner();
        crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
        w.activity_mut(c).unwrap().deactivating = true;
        w.orders_mut(c).unwrap().commands.push_back(of(WAIT));
        w.command_ended(&NoTables, c, &of(kind), SUCCESSFUL, true);
        let a = w.activity(c).unwrap();
        assert!(a.active && !a.deactivating, "type {kind}");
        assert_eq!(w.orders(c).unwrap().commands.len(), 1, "type {kind}");
    }
}

/// If the owner's deactivation is marked only once a move's end has run, then that end shall never deactivate it.
/// [MoveToLocationEnd 0x00746D60: the mark read at 0x00746D87, before EndShared at 0x00746D91, and not again]
#[test]
fn a_mark_set_after_a_moves_end_is_not_carried_out_by_it() {
    let (mut w, _, c) = owner();
    failed(&mut w, c, of(MOVE_TO_LOCATION), -4);
    w.activity_mut(c).unwrap().deactivating = true;
    let o = w.activity(c).unwrap();
    assert!(o.active && o.deactivating);
}

/// When a flight, an ExecuteEffect or a deathblow ends, the type's end shall immediately give the creature its
/// controller back: interaction count 1, a manual placement ended with a snap to the ground inside the end. [FlyEnd
/// 0x00747330, ExecuteEffectEnd 0x00747250 at 0x0074727F and 0x0074728E, DeathblowEnd 0x00747360;
/// EnableControllerCollision 0x006A0E10, EndManualPlacement 0x006BA870, SnapToGround 0x006B1790]
#[test]
fn a_flight_effect_or_deathblow_end_gives_the_controller_back() {
    // (case, the type, the result, the count before, a manual placement, whether given back)
    type Case = (&'static str, i32, i32, i32, bool, bool);
    #[rustfmt::skip]
    const CASES: [Case; 13] = [
        ("a flight arriving", FLY, SUCCESSFUL, 0, true, true),
        ("a flight failing", FLY, FAILED, 0, true, true),
        ("a flight cleared", FLY, CLEARED, 0, true, true),
        ("a flight from a count of 2", FLY, FAILED, 2, false, true),
        ("a flight with no placement: no snap", FLY, FAILED, 0, false, true),
        ("an effect arriving", EXECUTE_EFFECT, SUCCESSFUL, 0, true, true),
        ("an effect failing from 2", EXECUTE_EFFECT, FAILED, 2, true, true),
        ("an effect cleared", EXECUTE_EFFECT, CLEARED, 0, true, true),
        ("a deathblow done", DEATHBLOW, SUCCESSFUL, 0, false, true),
        ("a deathblow failing", DEATHBLOW, FAILED, 0, false, true),
        ("a wait's end is the shared end alone", WAIT, SUCCESSFUL, 0, false, false),
        ("an equip's end is the shared end alone", EQUIP_ITEM, FAILED, 0, false, false),
        ("an unequip's end is the shared end alone", UNEQUIP_ITEM, SUCCESSFUL, 0, false, false),
    ];
    for (case, kind, status, before, placed, given_back) in CASES {
        let (mut w, _, c) = owner();
        set_controller_interaction_count(&mut w, c, before);
        if placed {
            w.place_mut(c).unwrap().placement.manual = true;
        }
        w.command_ended(&crate::test_support::GROUNDED, c, &of(kind), status, status != CLEARED);
        let place = w.place(c).unwrap();
        let count = Some(w.creature_data(c).controller.interaction_count);
        assert_eq!(count, Some(if given_back { 1 } else { before }), "{case}");
        if given_back {
            if kind == FLY {
                assert!(
                    crate::ai::movement::controller_included(&w, c),
                    "{case}: counted in the others' sweeps"
                );
            }
            assert!(!place.placement.manual, "{case}: the placement ended");
            assert_eq!(
                crate::test_support::snapped(&w, c),
                placed,
                "{case}: snapped only from a placement"
            );
        }
    }
    // A flight's own placement, as its collision was taken off (DisableControllerCollision 0x007A2F86).
    let (mut w, _, c) = owner();
    begin(&mut w, c, of(FLY));
    disable_controller_collision(&mut w, c);
    w.clear_all_commands(&crate::test_support::GROUNDED, c);
    assert_eq!(w.creature_data(c).controller.interaction_count, 1);
    assert!(
        crate::test_support::snapped(&w, c),
        "the flight's placement ended with a snap"
    );
}

/// If the owner of an ending flight or ExecuteEffect is no creature, then the type's end shall never touch its
/// controller, placement or sync rate. [FlyEnd 0x00747330: JZ at 0x00747343; ExecuteEffectEnd 0x00747250 at 0x0074726B]
#[test]
fn a_flight_or_effect_end_leaves_an_object_that_is_no_creature() {
    for kind in [FLY, EXECUTE_EFFECT] {
        for status in RESULTS {
            let (mut w, area, c) = owner();
            let p = placeable(&mut w, area);
            w.place_mut(p).unwrap().placement.manual = true;
            running_rate(&mut w, p, c);
            w.command_ended(&crate::test_support::GROUNDED, p, &of(kind), status, false);
            let place = w.place(p).unwrap();
            assert!(w.creature(p).is_none(), "type {kind}, result {status}");
            assert!(place.placement.manual, "type {kind}, result {status}");
            assert!(!crate::test_support::snapped(&w, p), "type {kind}, result {status}");
            assert_eq!(rate(&w, p), 1.0, "type {kind}, result {status}");
        }
    }
}

/// A sync record of `owner` bound to `partner` and walking at a positive rate.
fn running_rate(w: &mut World, owner: u32, partner: u32) {
    let r = w.sync_align_mut(owner).unwrap().record_mut();
    r.creature = Some(partner);
    r.a = Some(1);
    r.b = Some(2);
    r.rate = 1.0;
}

fn rate(w: &World, owner: u32) -> f32 {
    w.sync_align(owner).unwrap().record().unwrap().rate
}

/// When a creature's ExecuteEffect or PlayAnimation ends, the type's end shall immediately turn its running sync rate
/// to the reverse. [ReverseIfPositive 0x007C1A30 from ExecuteEffectEnd 0x00747250 at 0x00747298 and PlayAnimationEnd
/// 0x00746E80 at 0x00746EC7]
#[test]
fn an_effect_or_animation_end_reverses_the_creatures_sync_rate() {
    // (case, the type, the result, the rate after)
    const CASES: [(&str, i32, i32, f32); 7] = [
        ("an effect arriving", EXECUTE_EFFECT, SUCCESSFUL, REVERSE_RATE),
        ("an effect failing", EXECUTE_EFFECT, FAILED, REVERSE_RATE),
        ("an effect cleared", EXECUTE_EFFECT, CLEARED, REVERSE_RATE),
        ("an animation done", PLAY_ANIMATION, SUCCESSFUL, REVERSE_RATE),
        ("an animation failing", PLAY_ANIMATION, FAILED, REVERSE_RATE),
        ("an animation cleared", PLAY_ANIMATION, CLEARED, REVERSE_RATE),
        ("a wait leaves it running", WAIT, SUCCESSFUL, 1.0),
    ];
    for (case, kind, status, after) in CASES {
        let (mut w, area, c) = owner();
        let partner = creature(&mut w, area, 1, Vec3::ZERO);
        running_rate(&mut w, c, partner);
        w.command_ended(&NoTables, c, &of(kind), status, false);
        assert_eq!(rate(&w, c), after, "{case}");
    }
    // A placeable's animation leaves its record.
    let (mut w, area, c) = owner();
    let p = placeable(&mut w, area);
    running_rate(&mut w, p, c);
    w.command_ended(&NoTables, p, &of(PLAY_ANIMATION), SUCCESSFUL, false);
    assert_eq!(rate(&w, p), 1.0, "a placeable's animation");
}

/// When a creature's ExecuteEffect ends, the type's end shall immediately stop the rate of the partner its sync link
/// names. [ExecuteEffectEnd 0x00747250: StopPartnerRate 0x007C1EA0 at 0x0074729F]
#[test]
fn an_effect_end_stops_the_partners_sync_rate() {
    for status in RESULTS {
        let (mut w, area, c) = owner();
        let partner = creature(&mut w, area, 1, Vec3::ZERO);
        running_rate(&mut w, c, partner);
        running_rate(&mut w, partner, c);
        w.sync_align_mut(c).unwrap().partner = Some(partner);
        w.command_ended(&NoTables, c, &of(EXECUTE_EFFECT), status, false);
        assert_eq!(rate(&w, partner), 0.0, "result {status}");
    }
}

/// A paralysis as its handler leaves it (ApplyParalyze 0x007A05B0: priority 998 at 0x007A05D0).
fn paralysis(id: i32) -> EffectData {
    EffectData {
        id,
        kind: TYPE_PARALYZE,
        priority: PARALYZE_PRIORITY,
        ..EffectData::default()
    }
}

/// If a paralysis is the top of a creature's effects when its ExecuteEffect ends, then the type's end shall
/// immediately resume the creature's animation, its look-at on again. [ExecuteEffectEnd 0x00747250 at
/// 0x007472A5..0x007472C9: SetAnimationPaused(false) 0x0069F590]
#[test]
fn an_effect_end_under_a_top_paralysis_resumes_the_animation() {
    // (case, the effects held, bottom first, whether resumed)
    let knockdown = EffectData {
        id: 2,
        kind: EFFECT_KNOCKDOWN,
        animation: 1,
        priority: PARALYZE_PRIORITY + 1,
        ..EffectData::default()
    };
    let cases = [
        ("a paralysis on top", vec![paralysis(1)], true),
        ("no effect", vec![], false),
        ("a paralysis under a knockdown", vec![paralysis(1), knockdown], false),
    ];
    for (case, effects, resumed) in cases {
        for status in RESULTS {
            let (mut w, _, c) = owner();
            for effect in effects.clone() {
                w.effects_mut(c).unwrap().push(effect);
            }
            w.command_ended(&NoTables, c, &of(EXECUTE_EFFECT), status, false);
            let expected: &[(u32, bool)] = if resumed { &[(c, true)] } else { &[] };
            assert_eq!(
                crate::test_support::switches_written(&w),
                expected,
                "{case}, result {status}"
            );
        }
    }
}
