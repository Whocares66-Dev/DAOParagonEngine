//! The command chain's requirements: what the starts of the commands that do not walk add and what their sub-actions do
//! (the wait, the Sheathing, the weapon-set switch, the talk, the use of a placeable, the animation trees of a play,
//! the deathblow), and an attack's end on its attacker's body.

use super::*;
use crate::game::carry_out::tests::{Bare, step_with_tables};
use crate::game::carry_out::{
    EVENT_TYPE_DIALOGUE, Entry, SubAction, SubActionList, TALK_REACH, TalkApproach, USE_INVALID_DATA, talk_approach,
    talk_waits, use_check, use_object,
};
use crate::game::combat::attack::FAILED;
use crate::game::combat::attack::reach::APPEARANCE_RADIUS;
use crate::game::combat::combat_data::DrawnHand;
use crate::game::commands::animation::Blend;
use crate::game::commands::{
    ATTACK, CLEARED, COMMAND_COMPLETE, CommandData, DEATHBLOW, PLAY_ANIMATION, SHEATHING, START_CONVERSATION,
    SUCCESSFUL, SWITCH_WEAPON_SETS, USE_ABILITY, WAIT,
};
use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN};
use crate::game::performing::{DEATHBLOW_DEFAULT_CAST, run_flag, sheathing_drawn};
use crate::game::traps::TRAP_TRIGGERED;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    COMMAND_DEATH_BLOW, COMMAND_START_CONVERSATION, COMMAND_SWITCH_WEAPON_SET, SET_COMMAND_FLOAT,
};
use crate::scripting::events::EventData;
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::trace::{Seen, seen};
use crate::test_support::{ANY, Placeables, TableRows, Tables, events, set_health};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Fixture: an id no object has.
const GONE: u32 = 9999;
/// script.ldf's EVENT_TYPE_USE, the event the use sub-action queues (0x007A78F0: `MOV dword ptr [ESI+0x20],0xe`).
const USE: i32 = 14;
/// script.ldf's EVENT_TYPE_EQUIP and EVENT_TYPE_UNEQUIP, which a set's switch sends (`SwitchToSet` from 0x006A8FE4).
const EQUIP: i32 = 11;
const UNEQUIP: i32 = 12;

// ---------------------------------------------------------------------------------------------------------------------
// The wait.

/// A wait row: its name, its seconds, the length of the steps after the one that starts it, and how many of those steps
/// it takes to run out.
struct WaitRow(&'static str, f32, f32, usize);

/// When a Wait of T ms starts, the owner's step shall keep it the command under way until the step whose later timer
/// steps reach T, and end it with success at the step after. [Commands::WaitStart 0x00742950, CSSubActionHandler::Wait
/// 0x007A20C0, RemainingMs 0x007A1AE0, CCObject::StepCommands 0x0073D320]
#[test]
fn a_wait_ends_with_success_at_the_step_after_its_time_runs_out() {
    const CASES: [WaitRow; 4] = [
        WaitRow("a second, in steps of a quarter", 1.0, 250.0, 4),
        WaitRow("half a second, in steps of a tenth", 0.5, 100.0, 5),
        WaitRow("half a second, in steps longer than it", 0.5, 600.0, 1),
        WaitRow("no time: over in the step that starts it", 0.0, FRAME_MS, 0),
    ];
    for WaitRow(case, seconds, step_ms, steps) in CASES {
        let (mut s, c) = alone();
        let wait = s.wait(c, seconds);
        s.give(c, &wait);
        s.frame(FRAME_MS);
        for at in 0..=steps {
            assert_eq!(s.current(c), WAIT, "{case}: under way at step {at}");
            assert!(s.completes(c).is_empty(), "{case}: not ended at step {at}");
            if at < steps {
                s.frame(step_ms);
            }
        }
        s.frame(step_ms);
        assert_eq!(s.completes(c), [(WAIT, SUCCESSFUL)], "{case}");
        assert_eq!((s.current(c), s.previous(c)), (0, WAIT), "{case}");
    }
}

/// A front sub-action row: its name, the set-up that leaves the command under way on its owner (the stage, the owner),
/// the command's type, and whether a soft clear ends it.
struct FrontRow(&'static str, fn() -> (Stage, u32), i32, bool);

/// A wait of 5 s under way.
fn waiting() -> (Stage, u32) {
    let (mut s, c) = alone();
    let wait = s.wait(c, 5.0);
    s.give(c, &wait);
    s.frame(FRAME_MS);
    (s, c)
}

/// A Sheathing still in its wait of 500 ms.
fn sheathing_in_its_wait() -> (Stage, u32) {
    let (mut s, c) = alone();
    s.w.add_command(c, sheathing(1, 500));
    s.frame(FRAME_MS);
    (s, c)
}

/// A Sheathing whose draw has begun.
fn sheathing_drawing() -> (Stage, u32) {
    let (mut s, c) = alone();
    s.w.add_command(c, sheathing(1, 0));
    s.frame(FRAME_MS);
    assert_eq!(s.bodies[&c].drew.len(), 1, "fixture: the draw has begun");
    (s, c)
}

/// A deathblow whose cast plays.
fn blow_casting() -> (Stage, u32) {
    let (mut s, a, t) = blow_stage(true);
    deathblow(&mut s, a, t);
    s.frame(FRAME_MS);
    assert!(
        s.w.orders(a).unwrap().sub_actions.plays_animation(),
        "fixture: the cast plays"
    );
    (s, a)
}

/// When a script clears an owner softly, the clear shall immediately end the command under way with -2 when its front
/// sub-action was added interruptible, and leave it under way when not; a hard clear ends both. [ClearCurrentCommand
/// 0x0073C730, WaitStart 0x00742950, SheathingStart 0x007429F0 (the wait `PUSH 0` 0x00742A5C, the draw `PUSH 1`
/// 0x00742A99), AddPlayAnimationSubAction 0x007A5FC0 from DeathblowStart 0x007463EF]
#[test]
fn a_soft_clear_ends_a_command_only_while_its_front_sub_action_gives_way() {
    let cases = [
        FrontRow("a wait gives way", waiting, WAIT, true),
        FrontRow("a Sheathing's wait gives way", sheathing_in_its_wait, SHEATHING, true),
        FrontRow("a Sheathing's draw stays", sheathing_drawing, SHEATHING, false),
        FrontRow("a deathblow's cast gives way", blow_casting, DEATHBLOW, true),
    ];
    for FrontRow(case, set_up, kind, gives_way) in cases {
        let (mut s, c) = set_up();
        s.completes(c);
        s.clear(c, false);
        if gives_way {
            assert_eq!((s.current(c), s.previous(c)), (0, kind), "{case}");
            assert_eq!(s.completes(c), [(kind, CLEARED)], "{case}");
        } else {
            assert_eq!(s.current(c), kind, "{case}: under way");
            assert!(s.completes(c).is_empty(), "{case}");
            s.clear(c, true);
            assert_eq!(
                (s.current(c), s.completes(c)),
                (0, vec![(kind, CLEARED)]),
                "{case}: a hard clear"
            );
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The Sheathing.

/// A Sheathing as the engine queues one (`CCCreature::EnterCombat` 0x006ABA40): int 0 the state asked, int 1 the delay
/// in ms.
fn sheathing(state: i32, delay_ms: i32) -> CommandData {
    CommandData {
        kind: SHEATHING,
        ints: vec![state, delay_ms],
        ..CommandData::default()
    }
}

/// A Sheathing row: its name, its delay, the length of the steps after the one that starts it, and the step at which
/// the draw begins (0 the starting step).
struct DelayRow(&'static str, i32, f32, usize);

/// When a Sheathing with a delay of D ms starts, the owner's step shall begin its draw or sheathe in the step whose
/// later timer steps pass D with time left, at the step after when they reach D exactly, and once. [SheathingStart
/// 0x007429F0, CSSubActionHandler::Wait 0x007A20C0, RunCurrentCommand 0x0073CB60 (`JNC` 0x0073CBEE)]
#[test]
fn a_sheathings_draw_begins_in_the_step_its_delay_runs_out() {
    const CASES: [DelayRow; 5] = [
        DelayRow("steps of 250 ms reach 500 exactly: the step after", 500, 250.0, 3),
        DelayRow("steps of 300 ms pass 500 with time left: that step", 500, 300.0, 2),
        DelayRow("a step longer than the delay", 500, 1000.0, 1),
        DelayRow("no delay: the starting step", 0, FRAME_MS, 0),
        DelayRow("a negative delay: the starting step", -200, FRAME_MS, 0),
    ];
    for DelayRow(case, delay, step_ms, at) in CASES {
        let (mut s, c) = alone();
        s.w.add_command(c, sheathing(1, delay));
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), SHEATHING, "{case}");
        for step in 1..=at {
            assert!(s.bodies[&c].drew.is_empty(), "{case}: not by step {}", step - 1);
            s.frame(step_ms);
        }
        let draws = &s.bodies[&c].drew;
        assert_eq!(draws.len(), 1, "{case}: begun");
        assert_eq!(draws[0].0.ints(), [1, delay], "{case}: begun on the command's data");
        s.frame(step_ms);
        assert_eq!(s.bodies[&c].drew.len(), 1, "{case}: once");
    }
}

/// When a Sheathing's draw or sheathe begins, the owner shall be drawn for its int 0 of 1, sheathed for 0, and turned
/// to the other state for any other int 0. [SheathingStart 0x007429F0 (`CDataArrays_copy` 0x00A5B4A0 at 0x00742A8E),
/// CSSubActionHandler::DrawOrSheathe, `sheathing_drawn`]
#[test]
fn a_sheathings_int_0_draws_sheathes_or_turns_the_weapons_over() {
    // (case, int 0, drawn before, drawn after)
    let cases = [
        ("0 sheathes", 0, true, false),
        ("1 draws", 1, false, true),
        ("2 draws sheathed weapons", 2, false, true),
        ("2 sheathes drawn weapons", 2, true, false),
        ("-1 sheathes drawn weapons", -1, true, false),
    ];
    for (case, int0, was, drawn) in cases {
        let (mut s, c) = alone();
        s.w.add_command(c, sheathing(int0, 0));
        s.frame(FRAME_MS);
        let handed = &s.bodies[&c].drew[0].0;
        assert_eq!(handed.ints(), [int0, 0], "{case}");
        assert_eq!(sheathing_drawn(handed, was), drawn, "{case}");
    }
}

/// If a hard clear ends a Sheathing during its wait, then a Sheathing queued after it shall draw in the step that
/// starts it and stay under a soft clear. [ClearCurrentCommand 0x0073C730 reads the current command's own front
/// sub-action, 0x0073C77F; SheathingStart 0x007429F0]
#[test]
fn a_sheathing_cleared_in_its_wait_leaves_the_next_sheathing_its_own_steps() {
    let (mut s, c) = sheathing_in_its_wait();
    s.clear(c, true);
    s.w.add_command(c, sheathing(0, 0));
    s.frame(FRAME_MS);
    let draws = &s.bodies[&c].drew;
    assert_eq!(draws.len(), 1, "the cleared one never drew");
    assert_eq!(draws[0].0.ints(), [0, 0], "the second drew at once");
    s.clear(c, false);
    assert_eq!(s.current(c), SHEATHING, "the second is drawing, not waiting");
}

// ---------------------------------------------------------------------------------------------------------------------
// The weapon-set switch.

/// A sword with no item ability (200000, the shipped items' none), in no area.
fn sword(w: &mut World) -> u32 {
    let id = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item: 2,
        stack: 1,
        ability: -1,
        ..ItemTemplate::default()
    });
    data.ability = 200_000;
    w.insert_part(id, data);
    id
}

/// A creature with a script, one sword in the main hand of set 0 and another in set 1, set 0 active, its weapons drawn
/// as `drawn` says: the stage, the creature, the two swords.
fn armed(drawn: bool) -> (Stage, u32, u32, u32) {
    let (mut s, c) = alone();
    s.data = Some(&crate::test_support::SWORD_SLOTS);
    s.w.script_state_mut(c).unwrap().script = "creature_core".into();
    let (first, second) = (sword(&mut s.w), sword(&mut s.w));
    let mut f = s.functions();
    for (item, set) in [(first, -1), (second, 1)] {
        assert!(crate::game::items::equipment::equip(
            &mut f.game,
            c,
            item,
            SLOT_MAIN,
            set
        ));
    }
    drop(f);
    s.w.creature_data_mut(c)
        .combat
        .set_weapons_drawn(drawn, DrawnHand::Both);
    events(&mut s.w);
    seen(&mut s.w);
    (s, c, first, second)
}

/// The set active on `c`, as GetActiveWeaponSet reads it.
fn active_set(s: &Stage, c: u32) -> i32 {
    s.w.creature_data(c).gear.active_weapon_set
}

fn main_hand(s: &Stage, c: u32) -> Option<u32> {
    s.w.holdings(c).unwrap().equipped.get(&SLOT_MAIN).copied()
}

/// `AddCommand(c, CommandSwitchWeaponSet(set))`.
fn switch(s: &mut Stage, c: u32, set: i32) {
    let command = s.cmd(c, COMMAND_SWITCH_WEAPON_SET, &[I(set)]).remove(0);
    s.give(c, &command);
}

/// A switch row: its name, the set asked by a switch before (none), the set asked, the set active after, and whether
/// the second sword is in the main hand after.
struct SwitchRow(&'static str, Option<i32>, i32, i32, bool);

/// When a SwitchWeaponSet starts with weapons sheathed, the owner's step shall immediately make its int 0's set active
/// (-1 the next, wrapping; others outside 0..2 none) and end it with success at the next step.
/// [CSSubActionHandler::SwitchWeaponSet 0x007A1ED0, ForScript_SwitchWeaponSet 0x006A8FB4..0x006A8FDF]
#[test]
fn a_sheathed_owners_switch_makes_the_set_active_in_the_step_that_starts_it() {
    const CASES: [SwitchRow; 6] = [
        SwitchRow("set 1", None, 1, 1, true),
        SwitchRow("-1 from set 0 is set 1", None, -1, 1, true),
        SwitchRow("-1 from set 1 wraps to set 0", Some(1), -1, 0, false),
        SwitchRow("set 2 is out of range", None, 2, 0, false),
        SwitchRow("set 7 is out of range", None, 7, 0, false),
        SwitchRow("set -5 is out of range", None, -5, 0, false),
    ];
    for SwitchRow(case, before, set, after, second_in_hand) in CASES {
        let (mut s, c, first, second) = armed(false);
        if let Some(before) = before {
            switch(&mut s, c, before);
            s.frames(2);
            s.completes(c);
        }
        switch(&mut s, c, set);
        s.frame(FRAME_MS);
        assert_eq!(active_set(&s, c), after, "{case}");
        assert_eq!(
            main_hand(&s, c),
            Some(if second_in_hand { second } else { first }),
            "{case}"
        );
        assert_eq!(s.current(c), SWITCH_WEAPON_SETS, "{case}: still under way in that step");
        assert!(s.bodies[&c].drew.is_empty(), "{case}: sheathed, nothing is drawn");
        s.frame(FRAME_MS);
        assert_eq!(s.completes(c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)], "{case}");
    }
}

/// When a switch changes the active set, the owner's script shall immediately hear UNEQUIP (12) and EQUIP (11), each
/// once, in the step that starts the command; a switch that changes nothing sends neither. [SwitchWeaponSet 0x007A1ED0,
/// ForScript_SwitchWeaponSet calling SwitchToSet at 0x006A8FE4]
#[test]
fn a_switch_tells_the_owners_script_of_the_weapons_in_its_step() {
    // (case, set asked, events heard each)
    let cases = [("a switch to set 1", 1, 1), ("a set out of range", 2, 0)];
    for (case, set, heard) in cases {
        let (mut s, c, ..) = armed(false);
        switch(&mut s, c, set);
        s.frame(FRAME_MS);
        let delivered: Vec<i32> = seen(&mut s.w)
            .into_iter()
            .filter_map(|e| match e {
                Seen::Delivered { to, kind, .. } if to == c => Some(kind),
                _ => None,
            })
            .collect();
        for kind in [UNEQUIP, EQUIP] {
            let n = delivered.iter().filter(|&&k| k == kind).count();
            assert_eq!(n, heard, "{case}: event {kind} delivered in the step: {delivered:?}");
        }
    }
}

/// When a SwitchWeaponSet starts with weapons drawn, the owner's step shall immediately ask the draw after the switch,
/// on data of int 0 = 1 alone, and end with success at the step after the draw. [Commands::SwitchWeaponSetsStart
/// 0x00743570 (WeaponsDrawn 0x00743601, the data 0x0074360A..0x0074363F, `PUSH 0x30` 0x0074364B)]
#[test]
fn a_drawn_owners_switch_draws_the_new_set_after_switching() {
    // (case, set asked, the set active when the draw is asked, where the switch made one)
    let cases = [
        ("set 1", 1, Some(1)),
        ("-1", -1, Some(1)),
        ("set 5, out of range, still draws", 5, None),
    ];
    for (case, set, active_then) in cases {
        let (mut s, c, ..) = armed(true);
        switch(&mut s, c, set);
        s.frame(FRAME_MS);
        let body = &s.bodies[&c];
        assert_eq!(body.drew.len(), 1, "{case}: the draw asked");
        let (draw, active) = &body.drew[0];
        if let Some(set) = active_then {
            assert_eq!(*active, Some(set), "{case}: asked after the switch");
        }
        assert_eq!(draw.ints(), [1], "{case}");
        assert!(
            draw.flags().is_empty() && draw.strings().is_empty() && draw.floats().is_empty(),
            "{case}"
        );
        assert!(sheathing_drawn(draw, false), "{case}: a draw");
        // The body's draw lasts a second.
        s.frame(600.0);
        assert_eq!(s.current(c), SWITCH_WEAPON_SETS, "{case}: the draw is under way");
        assert!(s.completes(c).is_empty(), "{case}");
        s.frame(600.0);
        s.frame(FRAME_MS);
        assert_eq!(s.completes(c), [(SWITCH_WEAPON_SETS, SUCCESSFUL)], "{case}");
        assert_eq!(s.bodies[&c].drew.len(), 1, "{case}: drawn once");
    }
}

/// The COMMAND_COMPLETEs given to `o`, taken: (type, result).
fn ends(w: &mut World, o: u32) -> Vec<(i32, i32)> {
    events(w)
        .into_iter()
        .filter(|e| e.0 == o && e.1 == COMMAND_COMPLETE)
        .map(|e| (e.3[0], e.3[1]))
        .collect()
}

/// When an object that is no creature starts a SwitchWeaponSet or a StartConversation, its command step shall do
/// nothing of it and end the command with success at the next step. [SwitchWeaponSetsStart 0x00743570 (JZ 0x007435A6),
/// StartConversationStart 0x007452A0 (JZ 0x00745606 at 0x00745309), StepCommands 0x0073D360]
#[test]
fn an_owner_that_is_no_creature_switches_and_talks_to_nobody() {
    let (mut w, area) = crate::test_support::world();
    let t = crate::test_support::creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
    set_health(&mut w, t, 10.0);
    // (case, the command)
    #[rustfmt::skip]
    let cases = [
        ("a switch", CommandData { kind: SWITCH_WEAPON_SETS, ints: vec![1], ..CommandData::default() }),
        (
            "a conversation",
            CommandData {
                kind: START_CONVERSATION,
                objects: vec![t],
                strings: vec!["d".into()],
                ..CommandData::default()
            },
        ),
    ];
    for (case, command) in cases {
        let kind = command.kind;
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.add_command(p, command);
        events(&mut w);
        let mut body = Bare::default();
        step_with_tables(&mut w, &mut body, p, 0.0, None);
        assert!(body.drew.is_empty(), "{case}: no draw");
        assert!(
            w.creature(p).is_none_or(|c| c.gear.active_weapon_set == 0),
            "{case}: no set"
        );
        let heard: Vec<i32> = events(&mut w).into_iter().map(|e| e.1).collect();
        assert!(!heard.contains(&EVENT_TYPE_DIALOGUE), "{case}: nothing said");
        assert!(!heard.contains(&COMMAND_COMPLETE), "{case}: not ended in its own step");
        w.advance_step(&crate::game::NoTables);
        assert_eq!(ends(&mut w, p), [(kind, SUCCESSFUL)], "{case}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The talk.

/// A stage, a speaker at the origin, and a target at `at`: a creature, or a placeable of interaction radius `radius`
/// facing `orientation`, alive.
fn talk_stage(at: Vec3, placeable: Option<(f32, Vec3)>) -> (Stage, u32, u32) {
    let (mut s, c) = alone();
    let t = match placeable {
        None => s.creature(at),
        Some((radius, orientation)) => {
            let area = s.area;
            let t = s.w.add(ObjectType::Placeable, "t", "t", area, at);
            // Alive: a placeable's health is its own state.
            if let Some(h) = s.w.placeable_mut(t) {
                h.durability.health = 10;
            }
            let o = s.w.place_mut(t).unwrap();
            o.interaction_radius = radius;
            o.orientation = orientation;
            t
        }
    };
    (s, c, t)
}

/// `CommandStartConversation(t, "d")` with `floats` set by SetCommandFloat, then `ints` put on the queued command as
/// the engine's own queueing leaves them (no script command sets a command's int: SetCommandInt 0x0066ED10 changes no
/// command), given to `c`.
fn talk_to(s: &mut Stage, c: u32, t: u32, ints: &[i32], floats: &[f32]) {
    let mut talk = s
        .cmd(c, COMMAND_START_CONVERSATION, &[O(t), Value::Resource("d".into())])
        .remove(0);
    for (i, &v) in floats.iter().enumerate() {
        talk = s.cmd(c, SET_COMMAND_FLOAT, &[talk, F(v), I(i as i32)]).remove(0);
    }
    s.give(c, &talk);
    s.w.orders_mut(c).unwrap().commands.front_mut().unwrap().ints = ints.to_vec();
}

/// The DIALOGUE events given since the last look: to whom, and the event.
fn dialogues(s: &mut Stage) -> Vec<(u32, EventData)> {
    s.queued()
        .into_iter()
        .filter(|(_, e)| e.kind == EVENT_TYPE_DIALOGUE)
        .collect()
}

/// When a speaker in reach starts a StartConversation, the talk shall wait one step, then immediately run DIALOGUE (18)
/// on the target's script, creator the speaker, and the command end with success at the step after.
/// [StartConversationStart 0x007452A0, CSSubActionHandler::Talk 0x007A3700 (`SetFlag(0,1)` 0x007A3769, the event
/// 0x007A37C0, RunEventScript 0x007A37DA)]
#[test]
fn a_talk_waits_one_step_then_gives_the_target_the_dialogue_event() {
    // (case, target's place, a placeable's radius and orientation)
    #[rustfmt::skip]
    let cases: [(&str, Vec3, Option<(f32, Vec3)>); 2] = [
        ("a creature within the talk's reach", Vec3::new(1.0, 0.0, 0.0), None),
        ("a placeable whose spot is no nearer than the speaker", Vec3::new(0.0, 1.0, 0.0),
            Some((1.0, Vec3::new(0.0, -1.0, 0.0)))),
    ];
    for (case, at, placeable) in cases {
        let (mut s, c, t) = talk_stage(at, placeable);
        talk_to(&mut s, c, t, &[], &[]);
        s.frame(FRAME_MS);
        assert_eq!(s.current(c), START_CONVERSATION, "{case}");
        assert!(dialogues(&mut s).is_empty(), "{case}: the first step waits");
        s.frame(FRAME_MS);
        let said: Vec<(u32, u32, u32)> = dialogues(&mut s)
            .into_iter()
            .map(|(to, e)| (to, e.target, e.creator))
            .collect();
        assert_eq!(said, [(t, t, c)], "{case}");
        assert_eq!(
            s.current(c),
            START_CONVERSATION,
            "{case}: its last sub-action answered 1 in this step"
        );
        s.frame(FRAME_MS);
        assert_eq!(s.completes(c), [(START_CONVERSATION, SUCCESSFUL)], "{case}");
    }
}

/// When the talk speaks, its DIALOGUE event shall carry the command's objects, strings, ints and floats, and no
/// resource. [CSSubActionHandler::Talk 0x007A3700 (CScriptEvent 0x0069BB30 over CDataArrays_copy 0x00A5B4A0; +0x48 left
/// null at 0x0069BB83, read by CScriptEvent::GetResource 0x0069C0F0)]
#[test]
fn the_dialogue_event_carries_the_commands_data_and_no_resource() {
    let (mut s, c, t) = talk_stage(Vec3::new(1.0, 0.0, 0.0), None);
    talk_to(&mut s, c, t, &[7, 8], &[1.5]);
    s.frames(2);
    let said = dialogues(&mut s);
    let [(_, e)] = &said[..] else {
        panic!("one dialogue: {said:?}")
    };
    assert_eq!(e.data.objects(), [t]);
    assert_eq!(e.data.strings(), ["d"]);
    assert_eq!(e.data.ints(), [7, 8]);
    assert_eq!(e.data.floats(), [1.5]);
    assert!(e.resources.is_empty());
}

/// If the talk's target is gone or dead at either of the talk's two steps, then the talk shall fail the command with -1
/// in that step and run no DIALOGUE. [CSSubActionHandler::Talk 0x007A3700 (`JZ 0x007a37f8` at 0x007A3741, IsDead
/// 0x00695300 at 0x007A3750), StepCommands 0x0073D320]
#[test]
fn a_talk_to_a_target_gone_or_dead_fails_with_minus_one() {
    // The talk's first step, as its sub-action answers it: gone and dead fail, a live target waits, then speaks.
    let (mut s, _, t) = talk_stage(Vec3::new(1.0, 0.0, 0.0), None);
    assert_eq!(talk_waits(&s.w, GONE, &mut false), Err(FAILED), "gone");
    let mut started = false;
    assert_eq!(talk_waits(&s.w, t, &mut started), Ok(true), "the first run waits");
    assert_eq!(talk_waits(&s.w, t, &mut started), Ok(false), "the next speaks");
    set_health(&mut s.w, t, 0.0);
    assert_eq!(talk_waits(&s.w, t, &mut false), Err(FAILED), "dead");
    // Dead by the second step: the failure ends the command in that step.
    let (mut s, c, t) = talk_stage(Vec3::new(1.0, 0.0, 0.0), None);
    talk_to(&mut s, c, t, &[], &[]);
    s.frame(FRAME_MS);
    set_health(&mut s.w, t, 0.0);
    s.frame(FRAME_MS);
    let given = s.queued();
    assert!(given.iter().all(|(_, e)| e.kind != EVENT_TYPE_DIALOGUE), "nothing said");
    let ended: Vec<(i32, i32)> = given
        .iter()
        .filter(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE)
        .map(|(_, e)| (e.data.ints()[0], e.data.ints()[1]))
        .collect();
    assert_eq!(ended, [(START_CONVERSATION, FAILED)]);
    assert_eq!(s.current(c), 0, "ended in that step");
}

/// If a script clears the talk between its two steps, then the talk shall never run DIALOGUE. [the talk, sub-action 12,
/// goes with its command: ReleaseSubActions 0x00745B10]
#[test]
fn a_talk_cleared_between_its_steps_says_nothing() {
    let (mut s, c, t) = talk_stage(Vec3::new(1.0, 0.0, 0.0), None);
    talk_to(&mut s, c, t, &[], &[]);
    s.frame(FRAME_MS);
    s.clear(c, true);
    s.frames(3);
    assert!(dialogues(&mut s).is_empty());
}

/// When a StartConversation's target has no interaction radius, the start shall have the speaker follow it to within
/// max(3 m, the speaker's PerSpace + 1 m), wherever either stands. [StartConversationStart 0x007452A0: 0x00745368, the
/// double 0x00AF0C38, the float 0x00B0F268, `SetFloat(0, reach)` 0x007453B8; GetInteractionRadius 0x006953D0]
#[test]
fn a_talk_to_a_target_with_no_radius_follows_it_to_its_reach() {
    let mut w = World::default();
    let new = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let new_radius = w.place(new).unwrap().interaction_radius;
    // (case, radius, PerSpace, target's facing, speaker's place, reach)
    #[rustfmt::skip]
    let cases = [
        ("a new object's radius is 0", new_radius, 0.5, Vec3::Y, Vec3::new(9.0, 0.0, 0.0), TALK_REACH),
        ("the default PerSpace", 0.0, APPEARANCE_RADIUS, Vec3::Y, Vec3::new(9.0, 0.0, 0.0), TALK_REACH),
        ("a PerSpace of 2.5 reaches 3.5", 0.0, 2.5, Vec3::Y, Vec3::new(9.0, 0.0, 0.0), 3.5),
        ("a target with no facing", 0.0, 0.5, Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0), TALK_REACH),
        ("a tilted target, a speaker above", 0.0, 0.5, Vec3::new(0.0, 3.0, 4.0), Vec3::new(0.0, 0.0, 7.0), TALK_REACH),
    ];
    for (case, radius, space, facing, speaker, reach) in cases {
        assert_eq!(
            talk_approach(radius, space, Vec3::ZERO, facing, speaker),
            TalkApproach::Follow { reach },
            "{case}"
        );
    }
}

/// When a talk's target has an interaction radius, the start shall walk a speaker strictly farther than the spot
/// (radius + PerSpace along its unit 3-D orientation) to it and turn it to the target. [StartConversationStart
/// 0x007452A0: 0x007453EC..0x007454A5, Vector3::Normalized 0x00451A30, `test ah, 5` 0x00745516]
#[test]
fn a_talk_to_a_target_with_a_radius_walks_to_its_spot_from_farther_only() {
    /// The speaker's PerSpace in every row.
    const SPACE: f32 = 0.5;

    // (case, radius, the target's place, its facing, the speaker's place, the walk's spot or none)
    let far = Vec3::new(30.0, 30.0, 0.0);
    #[rustfmt::skip]
    let cases = [
        ("along its facing", 1.0, Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0), far, Some(Vec3::new(0.0, 1.5, 0.0))),
        ("a tilted facing tilts the spot", 1.0, Vec3::ZERO, Vec3::new(0.0, 3.0, 4.0), far,
            Some(Vec3::new(0.0, 0.9, 1.2))),
        ("no facing points along +x", 1.0, Vec3::ZERO, Vec3::ZERO, far, Some(Vec3::new(1.5, 0.0, 0.0))),
        ("a radius of 2", 2.0, Vec3::ZERO, Vec3::Y, Vec3::new(0.0, 20.0, 0.0), Some(Vec3::new(0.0, 2.5, 0.0))),
        ("farther in 3-D", 1.0, Vec3::ZERO, Vec3::Y, Vec3::new(0.0, 0.0, 1.6), Some(Vec3::new(0.0, 1.5, 0.0))),
        ("at the spot's distance: here", 1.0, Vec3::new(0.0, 1.5, 0.0), Vec3::new(0.0, -1.0, 0.0), Vec3::ZERO, None),
        ("nearer than the spot: here", 1.0, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(10.0, 1.0, 0.0), None),
    ];
    for (case, radius, target, facing, speaker, spot) in cases {
        match (talk_approach(radius, SPACE, target, facing, speaker), spot) {
            (TalkApproach::ToSpot { spot, range, face }, Some(expected)) => {
                assert!((spot - expected).length() < 1e-5, "{case}: {spot:?}");
                assert_eq!(
                    (range, face),
                    (SPACE, target),
                    "{case}: its band, then the turn to the target"
                );
            }
            (TalkApproach::Here, None) => {}
            (other, _) => panic!("{case}: {other:?}"),
        }
    }
}

/// When a StartConversation's speaker walks, the walk shall run. [StartConversationStart 0x007452A0: `SetFlag(1, 1)` at
/// 0x0074534A on the data of both walks]
#[test]
fn a_talks_walk_runs() {
    let talk = CommandData {
        kind: START_CONVERSATION,
        objects: vec![1],
        strings: vec!["d".into()],
        ..CommandData::default()
    };
    assert!(run_flag(&talk));
}

// ---------------------------------------------------------------------------------------------------------------------
// The use of a placeable (sub-action 21).

/// A door whose state 0 (locked) offers Unlock (5) and Destroy (4), state 1 (closed) Open (1).
fn door_data() -> Placeables {
    Placeables::default()
        .state(ANY, 0, [5, 0, 0, 4, 0, 0, 0])
        .state(ANY, ANY, [1, 0, 0, 0, 0, 0, 0])
}

/// A locked door 1 m along +y, facing +y as a new object faces, and a live creature at the origin to use it.
fn door_and_user() -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.module();
    let door = w.add(ObjectType::Placeable, "door", "door", area, Vec3::new(0.0, 1.0, 0.0));
    if let Some(h) = w.placeable_mut(door) {
        h.durability.health = 1;
    }
    let user = w.add(ObjectType::Creature, "user", "user", area, Vec3::ZERO);
    w.set_dead_for_test(user, false);
    (w, door, user)
}

/// The events of `kind` queued, taken.
fn queued(w: &mut World, kind: i32) -> Vec<EventData> {
    w.take_due_for_test()
        .into_iter()
        .map(|(_, e)| e)
        .filter(|e| e.kind == kind)
        .collect()
}

/// What GetPlaceableAction answers for `p`.
fn action_in_use(w: &World, p: u32) -> i32 {
    w.placeable(p).unwrap().action_in_use()
}

/// When the use sub-action runs on a placeable, it shall use the action only if its low 16 bits are one the state
/// offers, kept for GetPlaceableAction, else fail with -1 and queue no USE. [CSSubActionHandler::UseObject 0x007A78F0
/// (`MOVZX EBX,AX` 0x007A7A1C, `CMP BX,AX` 0x007A7A2D, +0x68C 0x007A7A45), CCPlaceable::GetAction 0x0074C720 (a plot
/// door's Destroy 0x0074C744)]
#[test]
fn a_use_uses_only_an_action_the_placeables_state_offers() {
    // (case, plot, action, answer, USEs queued, GetPlaceableAction after)
    let cases = [
        ("Open on a locked door", false, 1, FAILED, 0, 0),
        ("the Unlock it offers", false, 5, SUCCESSFUL, 1, 5),
        ("an int whose low word is Unlock", false, 0x1_0005, SUCCESSFUL, 1, 5),
        ("a plot door's Destroy", true, 4, FAILED, 0, 0),
    ];
    for (case, plot, action, answer, uses, kept) in cases {
        let (mut w, door, user) = door_and_user();
        if plot {
            w.standing_mut(door).unwrap().protection.plot = true;
        }
        assert_eq!(use_object(&mut w, &door_data(), door, user, action), answer, "{case}");
        assert_eq!(queued(&mut w, USE).len(), uses, "{case}");
        assert_eq!(action_in_use(&w, door), kept, "{case}");
    }
}

/// A use target row: its name, the set-up that gives the target (the world, the door, the user), whether the user sees
/// it, and the use's head's answer (go on to the placeable's action, done with no event, or the failure).
struct TargetRow(&'static str, fn(&mut World, u32, u32) -> u32, bool, Result<bool, i32>);

/// When the use sub-action begins, it shall fail with -3 for a target gone or dead (a placeable holding items
/// excepted), then with -1 for one out of sight, and be done with no event for one that is no placeable.
/// [CSSubActionHandler::UseObject 0x007A78F0 (0x007A794A, 0x007A798F, IsInventoryEmpty 0x006A4500 at 0x007A7994,
/// Combat::LineOfSight 0x0067C750 at 0x007A79C8, the type byte 0x007A79E4)]
#[test]
fn a_use_fails_on_a_target_gone_dead_or_unseen() {
    fn the_door(_: &mut World, door: u32, _: u32) -> u32 {
        door
    }
    fn gone(_: &mut World, _: u32, _: u32) -> u32 {
        GONE
    }
    fn a_creature(w: &mut World, _: u32, _: u32) -> u32 {
        let other = w.add(ObjectType::Creature, "other", "other", w.module(), Vec3::ZERO);
        w.set_dead_for_test(other, false);
        other
    }
    fn a_dead_door(w: &mut World, door: u32, _: u32) -> u32 {
        if let Some(h) = w.placeable_mut(door) {
            h.durability.health = 0;
        }
        door
    }
    fn a_dead_door_with_loot(w: &mut World, door: u32, user: u32) -> u32 {
        let item = w.add(ObjectType::Item, "loot", "loot", w.module(), Vec3::ZERO);
        w.holdings_mut(door).unwrap().inventory.push(item);
        a_dead_door(w, door, user)
    }
    fn a_corpse_holding_items(w: &mut World, _: u32, _: u32) -> u32 {
        let corpse = w.add(ObjectType::Creature, "corpse", "corpse", w.module(), Vec3::ZERO);
        w.set_dead_for_test(corpse, true);
        let held = w.add(ObjectType::Item, "held", "held", w.module(), Vec3::ZERO);
        w.holdings_mut(corpse).unwrap().inventory.push(held);
        corpse
    }
    fn the_user(_: &mut World, _: u32, user: u32) -> u32 {
        user
    }
    #[rustfmt::skip]
    let cases = [
        TargetRow("a live door in sight", the_door, true, Ok(true)),
        TargetRow("a module is no CCObject", |w, _, _| w.module(), true, Err(USE_INVALID_DATA)),
        TargetRow("a live door out of sight", the_door, false, Err(FAILED)),
        TargetRow("a target gone", gone, true, Err(USE_INVALID_DATA)),
        TargetRow("a target gone, before the sight is asked", gone, false, Err(USE_INVALID_DATA)),
        TargetRow("a dead door", a_dead_door, true, Err(USE_INVALID_DATA)),
        TargetRow("a dead door holding loot", a_dead_door_with_loot, true, Ok(true)),
        TargetRow("a dead creature holding items", a_corpse_holding_items, true, Err(USE_INVALID_DATA)),
        TargetRow("a live creature out of sight", a_creature, false, Err(FAILED)),
        TargetRow("a live creature in sight", a_creature, true, Ok(false)),
        TargetRow("the user itself", the_user, true, Ok(false)),
    ];
    for TargetRow(case, target, sees, answer) in cases {
        let (mut w, door, user) = door_and_user();
        let target = target(&mut w, door, user);
        w.take_due_for_test();
        assert_eq!(use_check(&w, target, user, sees), answer, "{case}");
        assert!(w.take_due_for_test().is_empty(), "{case}: no event");
    }
}

/// When a creature uses a placeable whose TrapFlag is 1, the use shall queue TRAP_TRIGGERED to it, creator the user,
/// the event's target left invalid, where enabled, queue no USE, and be done; a user that is no creature uses it.
/// [CSSubActionHandler::UseObject 0x007A78F0 (0x007A7A4C, +0x628); CScriptEvent 0x0069BAC0]
#[test]
fn a_creature_using_a_trapped_placeable_springs_the_trap_and_uses_nothing() {
    let (mut w, door, user) = door_and_user();
    if let Some(h) = w.placeable_mut(door) {
        h.trap.flag = 1;
    }
    assert_eq!(use_object(&mut w, &door_data(), door, user, 5), SUCCESSFUL);
    let due = w.take_due_for_test();
    let sprung: Vec<(u32, u32, u32)> = due
        .iter()
        .filter(|(_, e)| e.kind == TRAP_TRIGGERED)
        .map(|(to, e)| (*to, e.creator, e.target))
        .collect();
    assert_eq!(sprung, [(door, user, OBJECT_INVALID)]);
    assert!(!due.iter().any(|(_, e)| e.kind == USE), "no USE");
    w.script_state_mut(door).unwrap().disabled_events.insert(TRAP_TRIGGERED);
    assert_eq!(use_object(&mut w, &door_data(), door, user, 5), SUCCESSFUL);
    assert!(
        w.take_due_for_test().is_empty(),
        "nothing where the trap's event is off"
    );
    let lever = w.add(ObjectType::Placeable, "lever", "lever", w.module(), Vec3::ZERO);
    assert_eq!(use_object(&mut w, &door_data(), door, lever, 5), SUCCESSFUL);
    assert_eq!(queued(&mut w, USE).len(), 1, "a user that is no creature uses it");
}

/// When the use sub-action uses a placeable with USE enabled, it shall queue USE (14) to it, creator the user, the
/// event's target left invalid (CScriptEvent 0x0069BAC0), int 0 1 when the user is on its front side in 3-D (the dot not below 0) and 0 when not; with USE off, none. [UseObject
/// 0x007A78F0 (0x007A7AFC, Vector3::Dot3 0x008D8B60 with Normalized 0x00451A30, AddEventDeltaTime 0x007A7BC5)]
#[test]
fn a_use_queues_use_to_the_placeable_saying_which_side_the_user_is_on() {
    // (case, the door's orientation, the user's place, int 0); the door stands at (0, 1, 0).
    #[rustfmt::skip]
    let cases = [
        ("beyond a door facing +y: in front", Vec3::Y, Vec3::new(0.0, 3.0, 0.0), 1),
        ("short of a door facing +y: behind", Vec3::Y, Vec3::ZERO, 0),
        ("below a door tilted up: in front in 3-D", Vec3::new(0.0, 0.1, 1.0), Vec3::new(0.0, 0.0, 1.0), 1),
        ("a door with no orientation: the dot is 0", Vec3::ZERO, Vec3::ZERO, 1),
        ("on the door's place: the way is +x", Vec3::new(-1.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), 0),
    ];
    for (case, orientation, at, front) in cases {
        let (mut w, door, user) = door_and_user();
        w.place_mut(door).unwrap().orientation = orientation;
        w.place_mut(user).unwrap().position = at;
        assert_eq!(use_object(&mut w, &door_data(), door, user, 5), SUCCESSFUL, "{case}");
        let used: Vec<(u32, u32, u32, Vec<i32>)> = w
            .take_due_for_test()
            .into_iter()
            .filter(|(_, e)| e.kind == USE)
            .map(|(to, e)| (to, e.creator, e.target, e.data.ints().to_vec()))
            .collect();
        assert_eq!(used, [(door, user, OBJECT_INVALID, vec![front])], "{case}");
    }
    let (mut w, door, user) = door_and_user();
    w.script_state_mut(door).unwrap().disabled_events.insert(USE);
    assert_eq!(use_object(&mut w, &door_data(), door, user, 5), SUCCESSFUL);
    assert!(queued(&mut w, USE).is_empty(), "USE off: none");
    assert_eq!(action_in_use(&w, door), 5, "the action still kept");
}

// ---------------------------------------------------------------------------------------------------------------------
// A play's animation trees (sub-action 5).

/// The animation row the trees' plays play, and the seconds of the body's clip for it.
const TREE_PLAY_ROW: i32 = 5;
const TREE_PLAY_SECONDS: f32 = 1.0;
/// The animation table naming [`TREE_PLAY_ROW`], so that its play is a valid one (`GdaTables::HasAnimName` 0x005CAAF0).
const TREE_PLAY_ROWS: Tables = Tables {
    strings: &[(crate::tables::anim_base::ID, "AnimName", TREE_PLAY_ROW, "clip")],
    ..Tables::NONE
};

/// When a PlayAnimation naming a tree starts, the owner's step shall apply the tree of kind 0 or 1 in the step that
/// starts it, the clip beginning in that step, and none of kind 2 before the clip is over. [PlayAnimationStart
/// 0x00744870 (`PUSH 1` 0x00744A2F, `PUSH 0` 0x00744A17), CSSubActionHandler::RemoveTemporaryTrees 0x007A2110
/// (ApplyAnimationTree 0x006B5B30 at 0x007A21BE, `MOV EAX,1` 0x007A21DD)]
#[test]
fn a_plays_tree_is_applied_before_its_clip_or_after_it_by_its_kind() {
    use crate::animation::trees::{APPLY, APPLY_FIRST, REMOVE};
    use crate::world::properties::TreeOrder;
    // (case, kind, the tree applied in the starting step)
    let cases = [
        ("kind 0", APPLY, true),
        ("kind 1", APPLY_FIRST, true),
        ("kind 2, at the back", REMOVE, false),
    ];
    for (case, kind, first) in cases {
        let (mut s, c) = alone();
        s.data = Some(&TREE_PLAY_ROWS);
        s.bodies
            .get_mut(&c)
            .unwrap()
            .clips
            .insert(TREE_PLAY_ROW, TREE_PLAY_SECONDS);
        s.w.add_command(
            c,
            CommandData {
                kind: PLAY_ANIMATION,
                ints: crate::game::commands::animation::command_ints(TREE_PLAY_ROW, kind),
                strings: vec!["t".into()],
                ..CommandData::default()
            },
        );
        s.frame(FRAME_MS);
        let expected = if first {
            vec![TreeOrder::Apply { kind, name: "t".into() }]
        } else {
            Vec::new()
        };
        assert_eq!(s.w.creature_data(c).tree_orders, expected, "{case}");
        assert!(
            s.w.orders(c).unwrap().sub_actions.plays_animation(),
            "{case}: the clip begins in the starting step"
        );
        assert_eq!(
            s.current(c),
            PLAY_ANIMATION,
            "{case}: the command goes on with its clip"
        );
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The deathblow.

/// The cast clip's seconds, and its row's step length where the clip runs on into another.
const CAST_SECONDS: f32 = 1.0;
const CAST_STEP_SECONDS: f32 = 1.5;
/// How far along +x the victim stands.
const VICTIM_AWAY: f32 = 1.5;
/// The death effect's type (`CGameEffect::CGameEffect(effect, 7)` in `Commands::DeathblowStart` 0x00745E10).
const EFFECT_DEATH: i32 = 7;
/// The most frames a test waits for a command's end.
const MOST_FRAMES: usize = 100;

/// A stage with an attacker and a target [`VICTIM_AWAY`] from it along +x. `humanoid`: every appearance has the combat
/// humanoid's tree. The attacker's body was built with one weapon and has the default cast's clip.
fn blow_stage(humanoid: bool) -> (Stage, u32, u32) {
    blow_stage_with_rows(humanoid, TableRows::default())
}

fn blow_stage_with_rows(humanoid: bool, rows: TableRows) -> (Stage, u32, u32) {
    let mut table = rows
        .text(crate::tables::anim_base::ID, "AnimName", DEATHBLOW_DEFAULT_CAST, "cast")
        .int(crate::tables::bitm_base::ID, "PiercingType", 2, 1);
    if humanoid {
        table = table.text(crate::TABLE_APPEARANCE, "CombatModelTree", ANY, "combat_humanoid");
    }
    let table: &'static TableRows = Box::leak(Box::new(table));
    let mut s = Stage::new();
    s.data = Some(table);
    let attacker = s.creature(Vec3::ZERO);
    let target = s.creature(Vec3::X * VICTIM_AWAY);
    for c in [attacker, target] {
        s.w.model_state_mut(c).unwrap().appearance = 1;
    }
    let blade = sword(&mut s.w);
    s.w.holdings_mut(attacker).unwrap().equipped.insert(SLOT_MAIN, blade);
    s.w.creature_data_mut(attacker)
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::OneWeapon);
    let body = s.bodies.get_mut(&attacker).unwrap();
    body.clips.insert(DEATHBLOW_DEFAULT_CAST, CAST_SECONDS);
    body.step_lengths.insert(DEATHBLOW_DEFAULT_CAST, CAST_STEP_SECONDS);
    (s, attacker, target)
}

/// `AddCommand(attacker, CommandDeathBlow(target, 0))`: the engine chooses the row.
fn deathblow(s: &mut Stage, attacker: u32, target: u32) {
    let command = s.cmd(attacker, COMMAND_DEATH_BLOW, &[O(target), I(0)]).remove(0);
    s.give(attacker, &command);
}

fn killed_by(s: &Stage, target: u32, attacker: u32) -> bool {
    s.w.effects(target)
        .unwrap()
        .iter()
        .any(|e| e.kind == EFFECT_DEATH && e.creator == attacker)
}

fn interaction_count(s: &Stage, c: u32) -> i32 {
    s.w.creature_data(c).controller.interaction_count
}

/// DeathblowStart (0x00745F21) checks the main hand before choosing or killing.
#[test]
fn an_unarmed_attacker_cannot_start_an_automatic_deathblow() {
    let (mut s, a, t) = blow_stage(true);
    s.w.holdings_mut(a).unwrap().equipped.remove(&SLOT_MAIN);
    s.w.creature_data_mut(a)
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::None);
    deathblow(&mut s, a, t);
    s.frame(FRAME_MS);
    assert!(!killed_by(&s, t, a));
    assert!(s.bodies[&a].played.is_empty());
    s.frame(FRAME_MS);
    assert_eq!(s.current(a), 0);
}

/// PickRandomRow (0x00A3A4CE) draws once from the shared CRT stream only for a choice.
#[test]
fn automatic_deathblow_draws_from_the_combat_stream_only_for_multiple_rows() {
    use crate::tables::syncdeathanimations::ID;

    for count in 0..=2 {
        let mut table = TableRows::default().ids(ID, &[0, 1, 2][..=count]);
        for row in 1..=count as i32 {
            table = table
                .int(ID, "PiercingType", row, 1)
                .int(ID, "Position", row, 0)
                .int(ID, "Appearance", row, 0)
                .int(ID, "WeaponWield", row, 1)
                .int(ID, "Partsbased", row, 0);
        }
        let (mut stage, attacker, target) = blow_stage_with_rows(true, table);
        deathblow(&mut stage, attacker, target);
        let mut expected = *stage.w.random();
        if count > 1 {
            expected.crt_rand();
        }
        stage.frame(FRAME_MS);
        assert_eq!(*stage.w.random(), expected, "{count} matching rows");
    }
}

/// When a deathblow by a combat humanoid starts, the owner's step shall immediately give the target the attacker's
/// death effect and play the cast once at the commands' blend, and shall not itself put the attacker facing its victim:
/// the turn is the cast's placement's, carried out by the clip's root motion. [Commands::DeathblowStart 0x00745E10 (the
/// effect 0x00746234, the cast's sub-action 0x00746401; no orientation is written); ComputeClipPlacement 0x007A5A30]
#[test]
fn a_deathblow_kills_its_target_and_plays_the_cast_in_the_step_that_starts_it() {
    let (mut s, a, t) = blow_stage(true);
    // The attacker stands side on to its victim, which is along +x.
    s.bodies.get_mut(&a).unwrap().controller.orientation = Vec3::Y;
    deathblow(&mut s, a, t);
    s.frame(FRAME_MS);
    assert_eq!(s.current(a), DEATHBLOW);
    assert!(killed_by(&s, t, a));
    let body = &s.bodies[&a];
    assert_eq!(body.played, [(DEATHBLOW_DEFAULT_CAST, Blend::DEFAULT, false)]);
    let facing = body.controller.orientation;
    assert!(facing.x < 0.99, "not put facing the victim by the start: {facing:?}");
}

/// When a deathblow's cast plays, the deathblow shall last the cast row's AnimationStepLength, within two steps after
/// it, and end with success. [CSSubActionHandler::PlayAnimation 0x007A4390 (the length 0x007A444E)]
#[test]
fn a_deathblow_lasts_its_casts_step_length() {
    let (mut s, a, t) = blow_stage(true);
    deathblow(&mut s, a, t);
    s.frame(FRAME_MS);
    let began = s.now;
    for _ in 0..MOST_FRAMES {
        if s.current(a) == 0 {
            break;
        }
        s.frame(FRAME_MS);
    }
    let time = s.now - began;
    let two_steps = 2.0 * FRAME_MS / 1000.0;
    assert!(
        (CAST_STEP_SECONDS..=CAST_STEP_SECONDS + two_steps).contains(&time),
        "{time}"
    );
    assert_eq!(s.completes(a), [(DEATHBLOW, SUCCESSFUL)]);
}

/// While a deathblow's cast plays, the attacker's controller interaction count shall be one below what it was, until
/// the clip's time is out, when it is given back. [the cast's flag 5, `push 1` 0x007463E7; PlayAnimation 0x007A462F,
/// 0x007A467E]
#[test]
fn a_deathblows_cast_takes_its_attacker_out_of_the_others_way_while_it_plays() {
    /// A count above the one a creature starts with, so that "down by one" and "set to one" differ.
    const COUNT: i32 = 2;
    let (mut s, a, t) = blow_stage(true);
    s.w.creature_data_mut(a).controller.interaction_count = COUNT;
    deathblow(&mut s, a, t);
    s.frame(FRAME_MS);
    assert_eq!(interaction_count(&s, a), COUNT - 1);
    while !s.w.finished(a) {
        assert_eq!(interaction_count(&s, a), COUNT - 1, "while the cast plays");
        s.frame(FRAME_MS);
    }
    assert_eq!(s.current(a), DEATHBLOW, "the command is still the one under way");
    assert_eq!(
        interaction_count(&s, a),
        COUNT,
        "given back when the clip's time is out"
    );
}

/// When a clear ends a deathblow while its cast plays, the deathblow's end shall immediately set the attacker's
/// controller interaction count to 1 and let the cast go. [Commands::DeathblowEnd 0x00747360
/// (SetControllerInteractionCount 0x0069EBB0 at 0x007473E7)]
#[test]
fn a_deathblow_cleared_while_its_cast_plays_puts_its_attacker_back_in_the_others_way() {
    for (case, hard) in [("a hard clear", true), ("a soft clear", false)] {
        let (mut s, a) = blow_casting();
        assert!(Some(interaction_count(&s, a)).is_some_and(|count| count <= 0), "{case}");
        s.clear(a, hard);
        assert_eq!(s.current(a), 0, "{case}");
        assert_eq!(interaction_count(&s, a), 1, "{case}");
        s.frame(FRAME_MS);
        assert_eq!(interaction_count(&s, a), 1, "{case}: nothing more at the next step");
        assert!(
            !s.w.orders(a).unwrap().sub_actions.plays_animation(),
            "{case}: the cast is let go"
        );
    }
}

/// If a deathblow's attacker is no combat humanoid, then the deathblow shall kill nobody, play nothing and end with
/// success at the next step. [DeathblowStart 0x00745E10: ForScript_IsHumanoid 0x006A25A0, `JZ` 0x00745EB6]
#[test]
fn a_deathblow_by_no_combat_humanoid_kills_nobody() {
    let (mut s, a, t) = blow_stage(false);
    deathblow(&mut s, a, t);
    s.frame(FRAME_MS);
    assert_eq!(s.current(a), DEATHBLOW);
    s.frame(FRAME_MS);
    assert_eq!(s.current(a), 0);
    assert!(!killed_by(&s, t, a));
    assert!(s.bodies[&a].played.is_empty());
    assert_eq!(s.completes(a), [(DEATHBLOW, SUCCESSFUL)]);
}

// ---------------------------------------------------------------------------------------------------------------------
// An attack's end on its attacker's body.

/// Fixture tables: apr_base (2) names every row's CombatModelTree "combat_humanoid"; bitm_base (6) gives base item 10
/// Type 6, a bow.
const BOW_TABLES: Tables = Tables {
    ints: &[(6, "Type", 10, 6)],
    strings: &[(crate::TABLE_APPEARANCE, "CombatModelTree", ANY, "combat_humanoid")],
    ..Tables::NONE
};

/// A change to Activity makes the host check the creature against every trigger in its area.
#[test]
fn starting_an_attack_keeps_activity_unchanged() {
    use crate::world::state::activity::Activity;
    use bevy_ecs::prelude::DetectChanges;

    let (mut w, area) = crate::test_support::world();
    let attacker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let target = crate::test_support::creature(&mut w, area, 1, Vec3::X);
    w.add_command(
        attacker,
        CommandData {
            kind: ATTACK,
            objects: vec![target],
            ..Default::default()
        },
    );
    w.ecs_mut().clear_trackers();
    assert_eq!(w.start_next(attacker, &crate::game::NoTables).unwrap().kind, ATTACK);
    let entity = w.ecs().entity(w.entity_of(attacker).unwrap());
    assert!(!entity.get_ref::<Activity>().unwrap().is_changed());
}

/// How the command ended.
#[derive(Clone, Copy, Debug)]
enum Ended {
    /// A script's hard clear (status -2).
    Cleared,
    /// Its step failed with -7, its target gone.
    Failed,
    /// Its last step done: the step's head ends it with success.
    Succeeded,
    /// Cleared, a command of `kind` put in its place.
    TakenOver(i32),
}

/// A creature with a command of `kind` under way at a target (its list a step that goes on), a bow in its main hand
/// where `bow`, ended as `ended` over the bow's tables where `tables`. The pauses its body was told to play by then
/// (row 1, `Played`), before any step of the creature's.
fn command_ended_pauses(kind: i32, bow: bool, tables: bool, ended: Ended) -> usize {
    let (mut w, area) = crate::test_support::world();
    let attacker = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let target = crate::test_support::creature(&mut w, area, 0, Vec3::X);
    set_health(&mut w, attacker, 10.0);
    if bow {
        let item = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
        w.insert_part(
            item,
            ItemData::of(&ItemTemplate {
                base_item: 10,
                stack: 1,
                ..Default::default()
            }),
        );
        w.holdings_mut(attacker).unwrap().equipped.insert(SLOT_MAIN, item);
    }
    w.add_command(
        attacker,
        CommandData {
            kind,
            ints: vec![1],
            objects: vec![target],
            ..CommandData::default()
        },
    );
    w.start_next(attacker, &crate::game::NoTables);
    w.orders_mut(attacker).unwrap().sub_actions = SubActionList::of(vec![Entry::giving_way(SubAction::Drive)]);
    w.take_told::<crate::animation::play::Played>();
    let data: &dyn crate::world::game::Data = if tables { &BOW_TABLES } else { &crate::game::NoTables };
    match ended {
        Ended::Cleared => w.clear_all_commands(data, attacker),
        Ended::Failed => w.complete(data, attacker, crate::game::combat::attack::TARGET_DESTROYED),
        Ended::Succeeded => {
            w.complete(data, attacker, SUCCESSFUL);
            crate::scripting::events::end_finished_command(&mut w, data, attacker);
        }
        Ended::TakenOver(after) => {
            w.clear_all_commands(data, attacker);
            w.add_command(
                attacker,
                CommandData {
                    kind: after,
                    ints: vec![1],
                    objects: vec![target],
                    ..CommandData::default()
                },
            );
        }
    }
    w.told::<crate::animation::play::Played>()
        .iter()
        .filter(|p| p.object == attacker && p.row == crate::game::performing::PAUSE_ROW)
        .count()
}

/// A command's end row: its name, the command, a bow in hand, the tables given, how it ended, and the pauses played.
struct EndRow(&'static str, i32, bool, bool, Ended, usize);

/// When an attack ends by any way but success, its end shall play the pause of a ranged attacker inside the end,
/// whatever takes its place, and a melee one's none; when a use of an ability ends by any way but success, its end
/// shall play the caster's pause, whatever takes its place; a success plays none. [Commands::AttackEnd 0x00746B30
/// (HasRangedWeapon 0x006A2AD0 at 0x00746B50, the status 0x00746B4C, `Play(1, 1.0, -2.0, 1)` before `EndShared`),
/// Commands::UseAbilityEnd 0x00746BA0 (`Play(1, 1.0, -2.0, 1)` at 0x00746D07), CSCommandHandler::End 0x00742190]
#[test]
fn an_attacks_and_a_uses_end_play_the_pause_inside_the_end() {
    #[rustfmt::skip]
    const CASES: [EndRow; 10] = [
        EndRow("a cleared ranged attacker plays its pause", ATTACK, true, true, Ended::Cleared, 1),
        EndRow("a ranged attacker's failure plays its pause", ATTACK, true, true, Ended::Failed, 1),
        EndRow("no ranged weapon without the tables, no pause", ATTACK, true, false, Ended::Failed, 0),
        EndRow("a ranged attacker's success plays no pause", ATTACK, true, true, Ended::Succeeded, 0),
        EndRow("a melee attacker cleared plays none", ATTACK, false, true, Ended::Cleared, 0),
        EndRow("a use taking over still has the pause", ATTACK, true, true, Ended::TakenOver(USE_ABILITY), 1),
        EndRow("a cleared use plays the pause", USE_ABILITY, false, true, Ended::Cleared, 1),
        EndRow("a failed use plays the pause", USE_ABILITY, false, true, Ended::Failed, 1),
        EndRow("a use's success plays none", USE_ABILITY, false, true, Ended::Succeeded, 0),
        EndRow("an attack taking over still has the pause", USE_ABILITY, false, true, Ended::TakenOver(ATTACK), 1),
    ];
    for EndRow(case, kind, bow, tables, ended, paused) in CASES {
        assert_eq!(command_ended_pauses(kind, bow, tables, ended), paused, "{case}");
    }
}

// ---------------------------------------------------------------------------------------------------------------------
// The removal of the temporary trees (sub-action 5 with its flag 0).

/// When a draw or sheathe plays its row's own clip, the host shall put the removal of the owner's temporary trees at
/// the back of its command's list, uninterruptible, behind every step already waiting; the unarmed clip, no clip, or an
/// owner with no command under way shall add none. [CSSubActionHandler::DrawOrSheathe 0x007A26E0 (`SetFlag(0, 1)`,
/// `AddSubAction(5, data, 0, 1, 0)` at 0x007A28CB)]
#[test]
fn a_draw_with_its_own_clip_puts_the_temporary_trees_removal_at_the_back() {
    use crate::game::carry_out::queue_temporary_trees_removal;
    use crate::game::performing::StanceStep;
    /// Fixture: the draw's row (anim_combat 100) and its unarmed row (110).
    const DRAW_ROW: i32 = 100;
    const UNARMED_ROW: i32 = 110;
    // (case, the step the draw took, whether the removal is added)
    let cases = [
        ("the row's own clip", StanceStep::Clip(DRAW_ROW), true),
        (
            "the unarmed clip",
            StanceStep::Hands {
                unarmed: Some(UNARMED_ROW),
            },
            false,
        ),
        ("no clip", StanceStep::Hands { unarmed: None }, false),
    ];
    for (case, step, added) in cases {
        let (mut s, c) = waiting();
        let before = s.w.orders(c).unwrap().sub_actions.entries().len();
        queue_temporary_trees_removal(&mut s.w, c, step);
        let entries = s.w.orders(c).unwrap().sub_actions.entries();
        assert_eq!(entries.len(), before + usize::from(added), "{case}");
        if added {
            let last = entries.last().unwrap();
            assert!(matches!(last.action, SubAction::RemoveTemporaryTrees), "{case}");
            assert!(last.uninterruptible, "{case}");
        }
    }
    let (mut s, c) = alone();
    queue_temporary_trees_removal(&mut s.w, c, StanceStep::Clip(DRAW_ROW));
    assert!(
        s.w.orders(c).unwrap().sub_actions.is_empty(),
        "no command under way, no list"
    );
}

/// When the removal of the temporary trees comes to the front of a creature's list, the owner's step shall take each of
/// its temporary trees off in their order (`ApplyAnimationTree(2, name, 0)`), leave it none, and answer done in the
/// same run. [CSSubActionHandler::ApplyOrRemoveAnimationTree 0x007A2110 (`GetFlag(0) == 1`:
/// RemoveTemporaryAnimationTrees 0x006B5D00), `return 1`]
#[test]
fn the_removal_takes_off_the_temporary_trees_in_order() {
    use crate::world::properties::TreeOrder;
    let (mut s, c) = waiting();
    s.w.creature_data_mut(c).temporary_trees = vec!["first".into(), "second".into()];
    s.w.creature_data_mut(c).tree_orders.clear();
    s.w.orders_mut(c).unwrap().sub_actions = SubActionList::of(vec![Entry::new(SubAction::RemoveTemporaryTrees, true)]);
    s.frame(FRAME_MS);
    let remove = |name: &str| TreeOrder::Apply {
        kind: crate::animation::trees::REMOVE,
        name: name.into(),
    };
    assert_eq!(s.w.creature_data(c).tree_orders, [remove("first"), remove("second")]);
    assert!(s.w.creature_data(c).temporary_trees.is_empty());
    assert!(
        s.w.orders(c).unwrap().sub_actions.is_empty(),
        "done in the run: the list is empty"
    );
}

/// When a save writes the removal of the temporary trees, the record shall be sub-action 5 with its flag 0 set and its
/// byte, and a load shall read it back as the removal, an attack's list as any other. [SubAction::Write 0x00743C70,
/// CurrentActionQueue::Read 0x00747100, ApplyOrRemoveAnimationTree 0x007A2110 (`GetFlag(0)`)]
#[test]
fn the_removal_is_saved_as_sub_action_5_with_its_flag_and_loaded_back() {
    use crate::game::carry_out::sub_actions::{SUBACTION_APPLY_TREE, loaded};
    for kind in [SHEATHING, ATTACK] {
        let command = CommandData {
            kind,
            ..CommandData::default()
        };
        let list = SubActionList::of(vec![Entry::new(SubAction::RemoveTemporaryTrees, true)]);
        let saved = list.saved(&command);
        let [record] = &saved[..] else {
            panic!("{kind}: one record: {saved:?}");
        };
        assert_eq!((record.kind, record.flag), (SUBACTION_APPLY_TREE, true), "{kind}");
        assert!(record.data.is_flag_set(0), "{kind}");
        let back = loaded(&command, saved);
        assert!(
            matches!(
                back[..],
                [Entry {
                    action: SubAction::RemoveTemporaryTrees,
                    uninterruptible: true,
                    ..
                }]
            ),
            "{kind}: {back:?}"
        );
    }
}
