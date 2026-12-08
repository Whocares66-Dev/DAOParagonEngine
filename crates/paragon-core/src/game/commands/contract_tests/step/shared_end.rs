use super::*;
use crate::game::combat::attack::attack_record::Hand;

/// The command types with an end in the table: 1 to 42 but 34 and 35, which Initialize 0x00747480 leaves 0.
fn handled_types() -> impl Iterator<Item = i32> {
    /// The last command type, commands.gda's row 42.
    const LAST_TYPE: i32 = 42;
    (1..=LAST_TYPE).filter(|t| !matches!(t, 34 | 35))
}

/// When a command ends, whatever its type, owner or result, the command's end shall immediately make it the owner's
/// previous command, the one GetPreviousCommand answers, in place of the one before. [EndShared 0x00746900:
/// SetCurrentCommand 0x0073CB20 at 0x007469E5, the earlier one released at 0x0073CB42; every end handler of Initialize
/// 0x00747480 chains to it]
#[test]
fn every_end_makes_the_command_the_previous_one() {
    for kind in handled_types() {
        for status in RESULTS {
            let (mut w, area, c) = owner();
            let p = placeable(&mut w, area);
            for o in [c, p] {
                w.command_ended(
                    &NoTables,
                    o,
                    &CommandData {
                        ints: vec![5],
                        ..of(kind)
                    },
                    status,
                    status != CLEARED,
                );
                assert_eq!(
                    previous_of(&mut w, o),
                    (kind, vec![5]),
                    "type {kind}, result {status}, object {o}"
                );
            }
        }
    }
    // The latest end replaces the one before.
    let (mut w, _, c) = owner();
    for n in [1, 2] {
        failed(
            &mut w,
            c,
            CommandData {
                ints: vec![n],
                ..of(WAIT)
            },
            FAILURE,
        );
    }
    assert_eq!(previous_of(&mut w, c), (WAIT, vec![2]));
}

/// When a command ends, whatever its type, the command's end shall immediately send COMMAND_COMPLETE with its type and
/// result. [Initialize 0x00747480: each type's end reaches EndShared 0x00746900, e.g. the store at 0x00747528]
#[test]
fn every_types_end_sends_command_complete() {
    for kind in handled_types() {
        let (mut w, _, c) = owner();
        let _ = completes(&mut w, c);
        w.command_ended(&NoTables, c, &of(kind), SUCCESSFUL, true);
        assert_eq!(completes(&mut w, c), [(kind, SUCCESSFUL)], "type {kind}");
    }
}

/// When a creature's command ends, the command's end shall immediately reset its cast record, both hands' attack
/// records and its attack and aim times, whatever the command's type and however it ended. [EndShared 0x00746900:
/// 0x00746A7A, 0x00746A85, 0x00746A97..0x00746AB5, CastRecord::Reset 0x00695420 at 0x00746ABF]
#[test]
fn every_end_resets_the_creatures_combat_records() {
    // (case, how it ends: the result, None at the next step's head; the signal clear)
    const CASES: [(&str, Option<i32>, bool); 4] = [
        ("a success at the head", None, false),
        ("a failure in the step", Some(FAILURE), false),
        ("a clear, before its queued event", Some(CLEARED), false),
        ("a silent failure", Some(FAILURE), true),
    ];
    for (case, by, silent) in CASES {
        let (mut w, _, c) = owner();
        begin(&mut w, c, CommandData { silent, ..wait_of(1.0) });
        w.creature_data_mut(c).cast.ability = 9;
        w.creature_data_mut(c).attack.hands = [Hand {
            result: 1,
            target: 5,
            effect: 3,
        }; 2];
        w.creature_data_mut(c).combat.set_attack_duration(1.5);
        w.creature_data_mut(c).combat.set_aim_loop_duration(0.5);
        match by {
            None => {
                w.complete(&NoTables, c, SUCCESSFUL);
                w.advance_step(&NoTables);
            }
            Some(CLEARED) => w.clear_all_commands(&NoTables, c),
            Some(result) => w.complete(&NoTables, c, result),
        }
        assert_eq!(w.creature_data(c).cast, CastRecord::RESET, "{case}");
        assert_eq!(w.creature_data(c).attack.hands, [Hand::RESET; 2], "{case}");
        for hand in w.creature_data(c).attack.hands {
            assert_eq!(
                (hand.result, hand.target, hand.effect),
                (0, OBJECT_INVALID, -1),
                "{case}"
            );
        }
        assert_eq!(
            (
                w.creature_data(c).combat.attack_duration_ms(),
                w.creature_data(c).combat.aim_loop_ms()
            ),
            (0, 0),
            "{case}"
        );
    }
    for kind in handled_types() {
        let (mut w, _, c) = owner();
        w.creature_data_mut(c).cast.ability = 7;
        w.command_ended(&NoTables, c, &of(kind), SUCCESSFUL, false);
        assert_eq!(w.creature_data(c).cast, CastRecord::RESET, "type {kind}");
    }
}

/// When a creature's command ends, the command's end shall immediately let go a shot it loaded and did not fire.
/// [EndShared 0x00746900: ReleaseLookAtAndProjectiles 0x00745D70 at 0x00746A6F]
#[test]
fn every_end_lets_go_the_loaded_shot() {
    let (mut w, _, c) = owner();
    w.loaded_shots_mut(c).unwrap().on_anim_event_projectile_load(7);
    failed(&mut w, c, quiet(WAIT), FAILURE);
    let loaded = w.loaded_shots(c).unwrap();
    assert!(!loaded.look_loaded && loaded.queue.is_empty());
}

/// When a creature's command ends, the command's end shall immediately clear its root motion's ease and lunge.
/// [EndShared 0x00746900 at 0x00746AD3..0x00746AE1]
#[test]
fn every_end_clears_the_root_motion_flags() {
    let (mut w, _, c) = owner();
    w.creature_data_mut(c).root_motion.run_without_clip();
    failed(&mut w, c, quiet(WAIT), FAILURE);
    assert!(!w.creature_data(c).root_motion.is_lunging());
}

/// When a creature's command ends, signalled or silent, the command's end shall immediately ask its body to resume its
/// look-at. [EndShared 0x00746900: ResumeLookAt 0x006A0040 at 0x00746A88]
#[test]
fn every_end_resumes_the_look_at() {
    for silent in [false, true] {
        let (mut w, _, c) = owner();
        w.clear_look_at_writes();
        failed(&mut w, c, CommandData { silent, ..of(WAIT) }, FAILURE);
        assert!(crate::test_support::look_at_resumes(&w, c) > 0, "silent {silent}");
    }
}

/// When a creature's command ends, signalled or silent, the command's end shall immediately roll its idle twitch's
/// countdown again. [EndShared 0x00746900: ResetTwitchCountdown(0) 0x006A59D0 at 0x00746A90]
#[test]
fn every_end_resets_the_idle_twitch() {
    for silent in [false, true] {
        let (mut w, _, c) = owner();
        w.take_twitch_reset(c);
        failed(&mut w, c, CommandData { silent, ..of(WAIT) }, FAILURE);
        assert!(w.twitch_reset_due(c), "silent {silent}");
    }
}

/// If the owner is no creature, then the command's end shall never ask a body for the creature's part of the end.
/// [EndShared 0x00746900: the creature cast, slot +0x10, null at 0x00746A04]
#[test]
fn an_object_that_is_no_creature_has_no_creatures_end() {
    let (mut w, area, c) = owner();
    let p = placeable(&mut w, area);
    w.take_all_command_ends();
    failed(&mut w, p, of(WAIT), FAILURE);
    assert!(
        w.all_command_ends().iter().all(|e| e.object != p),
        "none for the placeable"
    );
    failed(&mut w, c, quiet(WAIT), FAILURE);
    assert!(
        w.all_command_ends().iter().any(|e| e.object == c),
        "the creature's asked"
    );
}
