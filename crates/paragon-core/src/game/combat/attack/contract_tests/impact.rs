//! The attack's requirements: the hands' records the scripts write, the impact a clip's event raises from them, the
//! kept damage effects, and the records' reset at a command's end (`SetAttackResult` 0x0065DE40,
//! `OnAnimEventAttackImpact` 0x006A6230, `RaiseAttackImpact` 0x006A6080, `CCCombatData::StoreImpactEffect` 0x007C3840
//! and `GetAttackImpactDamageEffect` 0x007C3770, `Commands::EndShared` 0x00746900).

use super::*;
use crate::game::combat::attack::attack_record::AttackRecord;
use crate::game::combat::attack::swing::{
    LEFT_SWING, impact_hand, on_anim_event_attack_impact, on_attack_impact_reaction_event, swing_is_main_hand,
};
use crate::game::combat::attack::tests_support::{fight as scripted, impact_effect, pending};
use crate::scripting::event_types::{attack_impact, command_pending};

/// The main hand's and the off hand's results and damage effects in [`both_hands`].
const MAIN: (i32, i32) = (1, 3);
const OFF: (i32, i32) = (2, 4);

/// A world with an attacker whose two hands both attack a target, the main hand's record [`MAIN`] and the off hand's
/// [`OFF`]: the attacker, then the target.
fn both_hands() -> (World, u32, u32) {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let attacker = world.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
    let target = world.add(ObjectType::Creature, "t", "", area, Vec3::X);
    let hand = |(result, effect): (i32, i32)| Hand { result, target, effect };
    world.creature_data_mut(attacker).attack.hands = [hand(MAIN), hand(OFF)];
    world.take_due_events_for_test();
    (world, attacker, target)
}

/// The attacker's clip reaches an attack-impact event of `text`: the ATTACK_IMPACT events raised, each as its target,
/// result and damage effect.
fn impact_event(world: &mut World, attacker: u32, text: &str) -> Vec<(u32, i32, i32)> {
    let mut f = crate::scripting::delivery::functions(world);
    on_anim_event_attack_impact(&mut f.game, attacker, text);
    std::iter::from_fn(|| world.next_given_to())
        .map(|(_, q)| q.event)
        .filter(|e| e.kind == attack_impact::KIND)
        .map(|e| {
            (
                e.target,
                e.data.get(attack_impact::RESULT),
                e.data.get(attack_impact::EFFECT),
            )
        })
        .collect()
}

/// The results of the ATTACK_IMPACT events the stage has queued, taken off the queue.
fn results_raised(s: &mut Stage) -> Vec<i32> {
    impacts(s)
        .iter()
        .map(|(_, e)| e.data.get(attack_impact::RESULT))
        .collect()
}

/// Before any script writes them, the attack command shall hold each hand's record as {result 0, target OBJECT_INVALID,
/// effect -1}, the two hands apart. [AttackRecordList::Get 0x00697220: 0x0069725B..0x00697261; GetMainHandAttackRecord
/// 0x006A0160, GetOffHandAttackRecord 0x006A0170]
#[test]
fn an_unwritten_hand_holds_no_attack_and_no_effect() {
    let unwritten = Hand {
        result: 0,
        target: OBJECT_INVALID,
        effect: -1,
    };
    assert_eq!(AttackRecord::default().hands, [unwritten; 2]);
    assert_eq!(Hand::RESET, unwritten);
    let (s, a, _) = fight(CLOSE);
    assert_eq!(hands(&s, a), [unwritten; 2], "a new creature's records");
    let mut record = AttackRecord::default();
    record.hands[1] = Hand {
        result: HIT,
        target: 7,
        effect: 3,
    };
    assert_eq!(
        record.hands[0], unwritten,
        "writing the off hand leaves the main hand's"
    );
}

/// When COMMAND_PENDING's script sets the results and duration, the attack command shall immediately write each hand at
/// the command's target, keep a non-miss's effect by its id, the duration in whole ms. [SetAttackResult 0x0065DE40:
/// 0x0065DF25, 0x0065DF3B, 0x0065DFA0, 0x0065DFBA; SetAttackDuration 0x00659D30]
#[test]
fn set_attack_result_writes_the_hands_records_and_keeps_their_effects() {
    let (mut w, mut scripts, a, t) = scripted(HIT, RESULT_MISS);
    let swing = pending(&mut w, &mut scripts, a, t).unwrap();
    let kept = swing.hands[0].effect;
    assert!(kept > 0, "the hit's effect kept under its id");
    assert_eq!((swing.hands[0].result, swing.hands[0].target), (HIT, t));
    assert_eq!(
        swing.hands[1],
        Hand {
            result: RESULT_MISS,
            target: t,
            effect: -1
        },
        "a miss keeps no effect: the id left as the reset made it"
    );
    assert_eq!(w.creature_data(a).attack.hands, swing.hands, "the creature's records");
    assert_eq!(w.creature_data(a).combat.attack_duration_ms(), 1250);
    assert_eq!(
        impact_effect(&mut w, a, kept).script.floats(),
        [5.0],
        "the main hand's impact"
    );
    // A creature with no command under way writes nothing.
    let (mut w, mut scripts, a, t) = scripted(HIT, RESULT_MISS);
    let done = w.orders_mut(a).unwrap().current.take().unwrap();
    w.end_shared_creature(a, &done, SUCCESSFUL);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.scripts = Some(&mut scripts);
    let mut e = EventData::new(command_pending::KIND);
    e.data.set_objects(vec![a, t]);
    let _ = f.run_on_object(a, e);
    assert_eq!(w.creature_data(a).attack.hands, [Hand::RESET; 2]);
}

/// When a swing's clip raises its impact event, the attack command shall immediately queue ATTACK_IMPACT (29) to the
/// attacker from the main hand's record: object 0 the attacker, target and ints the record's. [OnAnimEventAttackImpact
/// 0x006A6230; RaiseAttackImpact 0x006A6080, 0x006A615F]
#[test]
fn the_clips_impact_event_queues_attack_impact_from_the_main_hands_record() {
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    let began = until_swing(&mut s, a);
    let record = hands(&s, a)[0];
    assert_eq!((record.result, record.target), (HIT, t));
    until(&mut s, began, IMPACT - 2.0 * FRAME_MS / 1000.0);
    assert!(impacts(&mut s).is_empty(), "nothing before the event");
    until(&mut s, began, IMPACT + FRAME_MS / 1000.0);
    let raised = impacts(&mut s);
    assert_eq!(raised.len(), 1);
    let (to, e) = &raised[0];
    assert_eq!((*to, e.creator, e.target), (a, a, t));
    assert_eq!(e.data.objects(), [a, t]);
    assert_eq!(e.data.ints(), [HIT, record.effect]);
    assert_eq!(s.ran(a, attack_impact::KIND), 0, "queued, not run");
}

/// When a clip's attack-impact event is named with "Left" anywhere, case matched, the attack command shall immediately
/// raise the off hand's record alone, and for any other name the main hand's alone. [OnAnimEventAttackImpact
/// 0x006A6230, 0x006A6292]
#[test]
fn an_impact_event_named_left_raises_the_off_hands_record() {
    // (case, the event's text, the off hand's)
    const CASES: [(&str, &str, bool); 11] = [
        ("Left", "Left", true),
        ("|Left", "|Left", true),
        ("Left inside", "dw Left swing", true),
        ("Left between letters", "xLeftx", true),
        ("empty", "", false),
        ("Right", "Right", false),
        ("a part of Left", "|Lef", false),
        ("a plain name", "impact", false),
        ("left", "left", false),
        ("|left", "|left", false),
        ("LEFT", "LEFT", false),
    ];
    for (case, text, off) in CASES {
        let (mut w, a, t) = both_hands();
        let (result, effect) = if off { OFF } else { MAIN };
        assert_eq!(impact_event(&mut w, a, text), [(t, result, effect)], "{case}");
        assert_eq!(impact_hand(text), usize::from(off), "{case}");
    }
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, RESULT_MISS, HIT);
    attack(&mut s, a, t, 0);
    let began = until_swing(&mut s, a);
    until(&mut s, began, LEFT_IMPACT + FRAME_MS / 1000.0);
    assert_eq!(results_raised(&mut s), [HIT], "the off hand's at the Left event");
    until(&mut s, began, IMPACT + FRAME_MS / 1000.0);
    assert_eq!(
        results_raised(&mut s),
        [RESULT_MISS],
        "the main hand's at the plain event"
    );
}

/// When an impact's on-hit events are chosen, the attack command shall immediately take the off hand's weapon for an
/// event whose text holds "|Left", case matched, and the main hand's for any other. [SwingIsMainHand 0x0069E690,
/// 0x0069E6E3, 0x0069E6EF; RaiseAttackImpact 0x006A61A1]
#[test]
fn an_impacts_on_hit_weapon_is_the_off_hands_for_bar_left() {
    // (case, the event's text, the main hand's weapon)
    const CASES: [(&str, &str, bool); 12] = [
        ("|Left", LEFT_SWING, false),
        ("|Left after another", "|PlayHit|Left", false),
        ("|Left begins a word", "x|Leftover", false),
        ("empty", "", true),
        ("a space", " ", true),
        ("another bar", "|PlayHit", true),
        ("Left with no bar: the main hand's weapon", "Left", true),
        ("LeftHand", "LeftHand", true),
        ("a space after the bar", "| Left", true),
        ("|left", "|left", true),
        ("|LEFT", "|LEFT", true),
        ("Left, the off hand's record", "dw Left", true),
    ];
    for (case, text, main) in CASES {
        assert_eq!(swing_is_main_hand(text), main, "{case}");
    }
}

/// When an impact event comes, the attack command shall immediately raise the hand's record as it stands then, and
/// nothing for a record whose result is 0. [OnAnimEventAttackImpact 0x006A6230; RaiseAttackImpact 0x006A6080,
/// 0x006A60AC; Swing 0x007A87C0 writes no record for a forced result]
#[test]
fn an_impact_carries_the_record_as_it_stands_at_the_event() {
    let (mut w, a, t) = both_hands();
    assert_eq!(impact_event(&mut w, a, ""), [(t, MAIN.0, MAIN.1)]);
    let other = t + 100;
    w.creature_data_mut(a).attack.hands[0] = Hand {
        result: RESULT_MISS,
        target: other,
        effect: 0,
    };
    assert_eq!(
        impact_event(&mut w, a, ""),
        [(other, RESULT_MISS, 0)],
        "the record changed"
    );
    w.creature_data_mut(a).attack.end_command();
    assert!(impact_event(&mut w, a, "").is_empty(), "the record reset");
    for (case, hand, text) in [("an empty off hand", 1, LEFT_SWING), ("an empty main hand", 0, "")] {
        let (mut w, a, _) = both_hands();
        w.creature_data_mut(a).attack.hands[hand] = Hand::RESET;
        assert!(impact_event(&mut w, a, text).is_empty(), "{case}");
    }
    // Through the stage: a result a script sets after the swing began is the one raised.
    let (mut s, a, t) = fight(CLOSE);
    answers(&mut s, a, HIT, 0);
    attack(&mut s, a, t, 0);
    let began = until_swing(&mut s, a);
    let (first, second) = (crate::test_support::effect_cell(), crate::test_support::effect_cell());
    s.cmd(a, SET_ATTACK_RESULT, &[O(a), I(RESULT_MISS), first, I(0), second]);
    until(&mut s, began, IMPACT + FRAME_MS / 1000.0);
    assert_eq!(results_raised(&mut s), [RESULT_MISS]);
    // A forced result's swing, no script having written its records, raises none at its clip's events.
    let (mut s, a, t) = fight(CLOSE);
    attack(&mut s, a, t, HIT);
    let began = until_swing(&mut s, a);
    until(&mut s, began, IMPACT + 2.0 * FRAME_MS / 1000.0);
    assert!(impacts(&mut s).is_empty());
    assert_eq!(s.current(a), ATTACK, "the swing is still under way");
}

/// When a swing's clip has no impact event, or its attacker is not shown, the attack command shall never raise
/// ATTACK_IMPACT, and its command shall end with success at its time. [OnAnimationEvent 0x006C0BF0, case 1;
/// ClientAIMaster::Update 0x0064A2D0, 0x0064A4A1]
#[test]
fn a_swing_strikes_only_through_its_clips_impact_event() {
    for case in ["no impact event", "not shown"] {
        let (mut s, a, t) = fight(CLOSE);
        if case == "no impact event" {
            s.fighters.get_mut(&a).unwrap().marks.clear();
        } else {
            s.hide(a);
        }
        answers(&mut s, a, HIT, 0);
        attack(&mut s, a, t, 0);
        until_swing(&mut s, a);
        until_ended(&mut s, a);
        s.frames(2);
        assert!(impacts(&mut s).is_empty(), "{case}");
        assert_eq!(result_heard(&mut s, a), SUCCESSFUL, "{case}");
    }
}

/// When a clip's reaction event comes, the attack command shall immediately ask the evade of the target of the named
/// hand's record if that record is a miss, once, and none for a hit or a reset record. [OnAttackImpactReactionEvent
/// 0x006AB040; PlayMissEvadeReaction 0x006AAE20]
#[test]
fn the_clips_reaction_event_asks_the_evade_of_a_miss_target() {
    use crate::game::performing::{EVADE_V1, EVADE_V2};
    struct EvadeBody;
    impl crate::world::game::Data for EvadeBody {
        fn has_animation(&self, _: &World, _: u32, row: i32) -> Option<bool> {
            matches!(row, EVADE_V1 | EVADE_V2).then_some(true)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::anim_base::ID && column == "AnimName" && matches!(row, EVADE_V1 | EVADE_V2))
                .then(|| "evade".into())
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, file: &str) -> Option<f32> {
            crate::world::game::HUMAN_SPACES.m2da_float(table, column, row, file)
        }
    }

    let (mut w, a, t) = both_hands();
    assert_eq!(on_attack_impact_reaction_event(&w, a, ""), None, "the main hand hit");
    w.creature_data_mut(a).attack.hands[1].result = RESULT_MISS;
    assert_eq!(
        on_attack_impact_reaction_event(&w, a, ""),
        None,
        "the main hand's event"
    );
    assert_eq!(on_attack_impact_reaction_event(&w, a, "Left"), Some(t));
    w.creature_data_mut(a).attack.end_command();
    assert_eq!(
        on_attack_impact_reaction_event(&w, a, "Left"),
        None,
        "the record is reset"
    );
    for (result, evades) in [(RESULT_MISS, 1), (HIT, 0)] {
        let (mut s, a, t) = fight(CLOSE);
        s.data = Some(&EvadeBody);
        s.bodies
            .get_mut(&t)
            .unwrap()
            .clips
            .extend([(EVADE_V1, 0.7), (EVADE_V2, 0.7)]);
        s.w.place_mut(t).unwrap().orientation = -Vec3::X;
        s.fighters
            .get_mut(&a)
            .unwrap()
            .marks
            .insert(ATTACK_SWING, vec![(REACTION, EVENT_ATTACK_IMPACT_REACTION, "")]);
        answers(&mut s, a, result, 0);
        attack(&mut s, a, t, 0);
        let began = until_swing(&mut s, a);
        until(&mut s, began, REACTION + 2.0 * FRAME_MS / 1000.0);
        let reactions = |s: &Stage| {
            s.bodies[&t]
                .played
                .iter()
                .filter(|(row, _, _)| matches!(*row, EVADE_V1 | EVADE_V2))
                .count()
        };
        assert_eq!(reactions(&s), evades, "{result} {:?}", s.heard.lines);
        until_ended(&mut s, a);
        assert_eq!(reactions(&s), evades, "once");
    }
}

/// When any command of a creature ends, the attack command shall immediately reset both hands' records and the attack
/// and aim times to 0, so an impact event after it raises nothing. [Commands::EndShared 0x00746900]
#[test]
fn a_commands_end_resets_the_records_and_the_times() {
    let (mut s, a, t) = fight(CLOSE);
    let mut ops = set_results(HIT, HIT);
    ops.extend(set_duration(DURATION));
    ops.extend(command_result(1));
    s.listen(a, on(command_pending::KIND, ops));
    attack(&mut s, a, t, 0);
    until_swing(&mut s, a);
    assert_eq!(hands(&s, a).map(|h| h.result), [HIT, HIT]);
    assert!(s.w.creature_data(a).combat.attack_duration_ms() > 0);
    s.cmd(a, CLEAR_ALL_COMMANDS, &[O(a), I(1)]);
    assert_eq!(hands(&s, a), [Hand::RESET, Hand::RESET]);
    let combat = &s.w.creature_data(a).combat;
    assert_eq!((combat.attack_duration_ms(), combat.aim_loop_ms()), (0, 0));
    assert_eq!(result_heard(&mut s, a), CLEARED);
    s.frames((CLIP / (FRAME_MS / 1000.0)) as usize);
    assert!(impacts(&mut s).is_empty());
}

/// When an attack fails in a step, its target gone, the attack command shall immediately reset both hands' records, the
/// results a script set meanwhile with them, before the step returns. [Commands::EndShared 0x00746900, every end
/// handler's last call]
#[test]
fn a_failures_end_resets_the_records_inside_the_step() {
    let (mut s, a, t) = fight(FAR);
    attack(&mut s, a, t, HIT);
    s.frames(2);
    let (first, second) = (crate::test_support::effect_cell(), crate::test_support::effect_cell());
    s.cmd(a, SET_ATTACK_RESULT, &[O(a), I(HIT), first, I(HIT), second]);
    assert_eq!(hands(&s, a).map(|h| h.result), [HIT, HIT]);
    s.w.destroy(t);
    s.frame(FRAME_MS);
    assert_eq!((s.current(a), s.previous(a)), (0, ATTACK));
    assert_eq!(hands(&s, a), [Hand::RESET, Hand::RESET]);
}
