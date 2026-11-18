//! Tests of commands: their script functions, the queue, locations and facing, and PlayAnimation's steps.

use super::animation::{AnimationStep, PlayingAnimation, TABLE_ANIMATIONS};
use super::queue::{TABLE_COMMANDS, move_blocked_by_hold_position, queue_player_command};
use super::script_commands::{SET_LOCATION_MODE_MOVE, SET_LOCATION_MODE_READD};
use super::*;
use crate::game::combat::tests::call;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, COMMAND_ATTACK, COMMAND_EQUIP_ITEM, COMMAND_FLY, COMMAND_JUMP_TO_LOCATION,
    COMMAND_MOVE_TO_MULTI_LOCATIONS, COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION, COMMAND_SHEATHE_WEAPONS,
    COMMAND_START_CONVERSATION, COMMAND_UNEQUIP_ITEM, COMMAND_UNSHEATHE_WEAPONS, COMMAND_WAIT, GET_COMMAND_BY_INDEX,
    GET_COMMAND_QUEUE_SIZE, GET_CURRENT_COMMAND, GET_EVENT_LOCATION, GET_EVENT_RESOURCE, GET_FACING,
    GET_FACING_FROM_LOCATION, GET_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_PREVIOUS_COMMAND, INTERACT_WITH_OBJECT,
    IS_LOCATION_VALID, REMOVE_COMMAND, REMOVE_COMMAND_BY_INDEX, SET_COMMAND_FLOAT, SET_COMMAND_INT, SET_EVENT_LOCATION,
    SET_EVENT_RESOURCE, SET_EVENT_SCRIPT, SET_FACING, SET_LOCATION, SET_LOCATION_AREA, SET_LOCATION_FACING,
    SET_LOCATION_ORIENTATION,
};
use crate::scripting::events::EventData;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use Value::{Float as F, Int as I, Object as O};

/// The script functions with the install's commands.gda add behaviours.
fn gda(w: &mut World) -> Functions<'_> {
    let mut f = Functions::new(w);
    f.data = Some(&super::queue::CommandsGda);
    f
}

fn creature(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// The COMMAND_COMPLETE events queued, each as its type and status.
fn completions(w: &mut World) -> Vec<(i32, i32)> {
    std::iter::from_fn(|| w.next_given())
        .filter(|q| q.event.kind == COMMAND_COMPLETE)
        .map(|q| (q.event.ints[0], q.event.ints[1]))
        .collect()
}

fn command(w: &World, v: &Value) -> CommandData {
    match v {
        Value::Engine(Engine { kind: COMMAND, id }) => match w.engine(*id) {
            Some(EngineData::Command(c)) => c.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// AddCommand(o, c): at the back, not static, nothing cleared.
fn add(w: &mut World, o: u32, c: &Value) {
    call(w, o, ADD_COMMAND, &[O(o), c.clone(), I(0), I(0), I(0)]);
}

/// A player's order queued raises EVENT_TYPE_PLAYER_COMMAND_ADDED (94) to the ordered creature, int 0 the command's
/// type (0x0073CD10; DAOLib dev/PARTY.md under ON_ORDER_RECEIVED); a script's command does not.
#[test]
fn a_players_order_raises_player_command_added() {
    let mut w = World::default();
    let c = creature(&mut w);
    let _ = w.take_due_for_test();
    w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        },
    );
    assert!(w.take_due_for_test().is_empty());
    let mut order = CommandData {
        kind: ATTACK,
        ..CommandData::default()
    };
    order.player_issued = true;
    w.add_command(c, order);
    let raised = w.take_due_for_test();
    assert_eq!(raised.len(), 1);
    let (to, e) = &raised[0];
    assert_eq!(
        (*to, e.kind, e.target, e.ints.as_slice()),
        (c, PLAYER_COMMAND_ADDED, c, &[ATTACK][..])
    );
}

/// A command whose last sub-action answered 1 stays current and ends with success at the object's next step, not in
/// the step that finished it (RunCurrentCommand 0x0073CB60 never ends it; StepCommands 0x0073D320's head does).
#[test]
fn a_finished_command_ends_at_the_next_step() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let next = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    add(&mut w, c, &wait);
    add(&mut w, c, &next);
    assert_eq!(w.start_next(c, None).map(|c| c.kind), Some(WAIT));
    w.complete(c, SUCCESSFUL);
    // Still current, and nothing begins behind it in this step.
    assert!(w.finished(c) && w.under_way(c).is_none());
    assert!(w.start_next(c, None).is_none());
    assert_eq!(w.get(c).unwrap().commands.len(), 1);
    assert!(completions(&mut w).is_empty());
    w.advance_step();
    assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
    assert_eq!(w.start_next(c, None).map(|c| c.floats.clone()), Some(vec![2.0]));
}

/// A command with no sub-actions left: `RunCurrentCommand` (0x0073CB60) answers 1, its result before any handler (EBX = 1
/// at 0x0073CB83), so the command is finished and ends with success at the next step, not at once.
#[test]
fn a_command_with_no_sub_actions_answers_success_and_ends_at_the_next_step() {
    assert_eq!(START_REFUSED_END, SUCCESSFUL);
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    assert!(w.start_next(c, None).is_some());
    w.complete(c, START_REFUSED_END);
    assert!(w.finished(c));
    assert!(completions(&mut w).is_empty(), "nothing ends in the step that answered");
    w.advance_step();
    crate::scripting::events::end_finished_commands(&mut w);
    assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
}

/// A handler's failure is returned at once (0x0073CC82) and `StepCommands` (0x0073D320) ends the command in the same step:
/// it is no longer current and its COMMAND_COMPLETE carries the status, with no step's wait.
#[test]
fn a_failed_sub_action_ends_its_command_in_the_same_step() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    assert!(w.start_next(c, None).is_some());
    w.complete(c, crate::game::combat::attack::FAILED);
    assert!(w.under_way(c).is_none() && !w.finished(c));
    assert_eq!(completions(&mut w), [(WAIT, crate::game::combat::attack::FAILED)]);
}

/// A command cleared while it runs answers -2 whatever its handler said (0x0073CC4B..0x0073CC5A): one finished with 1 and
/// cleared before the next step's head ends with COMMAND_FAILED_COMMAND_CLEARED, not success.
#[test]
fn a_finished_command_cleared_before_its_end_ends_cleared() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    assert!(w.start_next(c, None).is_some());
    w.complete(c, SUCCESSFUL);
    w.clear_all_commands(c);
    assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
    w.advance_step();
    crate::scripting::events::end_finished_commands(&mut w);
    assert!(completions(&mut w).is_empty(), "it ends once");
}

/// A command's end clears a creature's cast record and its hands' attack records whatever the command was and however it
/// ended, so a late impact frame or the next command starts from none (`Commands::EndShared` 0x00746900 at 0x00746A97-
/// 0x00746ABF, reached by every end handler).
#[test]
fn a_commands_end_resets_the_cast_and_attack_records() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    for cleared in [false, true] {
        add(&mut w, c, &wait);
        assert!(w.start_next(c, None).is_some());
        let o = w.get_mut(c).unwrap();
        o.creature.cast.ability = 9;
        o.creature.attack.hands[0].result = 1;
        o.creature.combat.set_aim_loop_duration(1.0);
        if cleared {
            w.clear_all_commands(c);
        } else {
            w.complete(c, SUCCESSFUL);
            w.advance_step();
            crate::scripting::events::end_finished_commands(&mut w);
        }
        let o = w.get(c).unwrap();
        assert_eq!(o.creature.cast, crate::game::combat::CastRecord::RESET);
        assert_eq!(
            o.creature.attack.hands,
            [crate::game::combat::attack::attack_record::Hand::RESET; 2]
        );
        assert_eq!(o.creature.combat.aim_loop_ms(), 0);
    }
}

/// A failure's COMMAND_COMPLETE runs at once, inside the end, and the creature's records are reset after it (0x0073D436;
/// `EndShared` 0x00746900: `SendCommandComplete` at 0x00746A07, the reset from 0x00746A0C on): when the end returns the
/// event has been delivered and the records are gone.
#[test]
fn a_failure_end_delivers_its_event_then_resets() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    add(&mut w, c, &wait);
    assert!(w.start_next(c, None).is_some());
    w.get_mut(c).unwrap().creature.cast.ability = 9;
    w.take_raised_now();
    w.complete(c, -3);
    assert!(
        w.take_raised_now()
            .iter()
            .any(|(to, e)| *to == c && e.kind == COMMAND_COMPLETE),
        "delivered inside the end"
    );
    assert_eq!(w.get(c).unwrap().creature.cast, crate::game::combat::CastRecord::RESET);
    assert!(w.start_next(c, None).is_some());
}

/// COMMAND_COMPLETE names the owner as object 0 and the command's own object 0 as object 1, -1 for a command without
/// objects (`Commands::SendCommandComplete` 0x00743DD0). Object 1 is the last target `rules_core` hands the AI after
/// an attack, from which the controlled creature's partial AI attacks again (#294).
#[test]
fn command_complete_names_the_owner_and_the_target() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let t = w.add(ObjectType::Creature, "t", "t", area, Vec3::new(1.0, 0.0, 0.0));
    w.add_command(
        c,
        CommandData {
            kind: ATTACK,
            ints: vec![0],
            objects: vec![t],
            ..CommandData::default()
        },
    );
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    let _ = w.take_due_for_test();
    let mut objects = Vec::new();
    for _ in 0..2 {
        assert!(w.start_next(c, None).is_some());
        w.complete(c, SUCCESSFUL);
        w.advance_step();
        objects.extend(
            std::iter::from_fn(|| w.next_given())
                .filter(|q| q.event.kind == COMMAND_COMPLETE)
                .map(|q| (q.event.ints[0], q.event.objects.clone())),
        );
    }
    assert_eq!(
        objects,
        [
            (ATTACK, vec![c, t, OBJECT_INVALID]),
            (WAIT, vec![c, OBJECT_INVALID, OBJECT_INVALID])
        ]
    );
}

/// A clear between the finishing step and the next ends the finished command as cleared (-2), not with success; a
/// soft one too, the command having no sub-action left (ClearCurrentCommand 0x0073C730: the list's first element null).
#[test]
fn a_clear_before_the_next_step_wins() {
    for hard in [1, 0] {
        let mut w = World::default();
        let c = creature(&mut w);
        // A PlayAnimation's step does not give way to a soft clear while it runs (`interruptible`).
        let play = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
        add(&mut w, c, &play);
        w.start_next(c, None);
        w.complete(c, SUCCESSFUL);
        call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(hard)]);
        w.advance_step();
        let ended = completions(&mut w);
        assert_eq!(ended.len(), 1, "{hard}");
        assert_eq!(ended[0].1, CLEARED, "{hard}");
        assert!(w.get(c).unwrap().current.is_none());
    }
}

/// An inactive object, or one whose update is held (a conversation's frozen), takes no step: its finished command
/// stays current until its update runs again (StepCommands' head tests +0x2C5; CCCreature::Update returns early).
#[test]
fn a_finished_command_waits_out_a_held_update() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    w.start_next(c, None);
    w.complete(c, SUCCESSFUL);
    w.frozen.insert(c);
    w.advance_step();
    assert!(w.finished(c) && completions(&mut w).is_empty());
    w.frozen.clear();
    w.get_mut(c).unwrap().active = false;
    w.advance_step();
    assert!(w.finished(c));
    w.get_mut(c).unwrap().active = true;
    w.advance_step();
    assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
}

/// Every object kind's update steps its commands (slot 87: CCPlaceable 0x0074DA40, CCItem 0x00752B40, CCTrigger
/// 0x00798DB0, CCAreaOfEffectObject 0x007E4AF0 call StepCommands as CCCreature::Update does): a placeable's or a
/// trigger's finished command ends at its next step too.
#[test]
fn other_objects_end_their_finished_commands_at_the_next_step() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    for kind in [ObjectType::Placeable, ObjectType::Trigger] {
        let o = w.add(kind, "o", "o", area, Vec3::ZERO);
        let wait = CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        };
        w.add_command(o, wait);
        assert_eq!(w.start_next(o, None).map(|c| c.kind), Some(WAIT));
        w.complete(o, SUCCESSFUL);
        assert!(w.finished(o) && completions(&mut w).is_empty());
        w.advance_step();
        assert!(w.get(o).unwrap().current.is_none());
        assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
    }
}

/// A failure ends the command in the step that ran it (0x0073D3C3-0x0073D436).
#[test]
fn a_failure_ends_at_once() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    w.start_next(c, None);
    w.complete(c, -4);
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(completions(&mut w), [(WAIT, -4)]);
}

/// A command saved with no sub-action left is ended by the first step after the load, with success.
#[test]
fn a_restored_command_with_no_sub_action_ends_at_the_first_step() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = CommandData {
        kind: WAIT,
        floats: vec![1.0],
        ..CommandData::default()
    };
    w.restore_commands(c, Some(wait), Vec::new(), Some(Vec::new()));
    assert!(w.finished(c));
    w.advance_step();
    assert_eq!(completions(&mut w), [(WAIT, SUCCESSFUL)]);
}

/// CommandEquipItem's and CommandUnequipItem's start (`Stub::ReturnTrue_8` 0x007421D0, `mov eax,1`) adds no sub-action and
/// touches nothing: the command is made current with nothing to carry out, the item stays where it was, and it is still
/// current until the next step.
#[test]
fn equip_and_unequip_start_with_nothing_to_do() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    let equip = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
    assert_eq!(command(&w, &equip).ints, [0, -1]);
    let unequip = call(&mut w, c, COMMAND_UNEQUIP_ITEM, &[O(item)]).remove(0);
    for (v, kind) in [(&equip, EQUIP_ITEM), (&unequip, UNEQUIP_ITEM)] {
        add(&mut w, c, v);
        assert!(w.start_next(c, None).is_none());
        assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(kind));
        assert!(w.finished(c) && w.under_way(c).is_none());
        assert!(w.get(c).unwrap().equipped.is_empty());
        assert_eq!(w.get(item).unwrap().area, w.module());
        assert!(completions(&mut w).is_empty());
        w.advance_step();
        let _ = completions(&mut w);
    }
}

/// The step after it starts, a CommandEquipItem or CommandUnequipItem ends with COMMAND_SUCCESSFUL (StepCommands 0x0073D320
/// ends a command with no sub-action as a success, StartNextCommand 0x0073C7D0 having dropped the start's answer), its
/// COMMAND_COMPLETE carrying its own type, and the queue goes on to the next command.
#[test]
fn equip_and_unequip_succeed_at_the_next_step() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    let equip = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(0), I(-1)]).remove(0);
    let unequip = call(&mut w, c, COMMAND_UNEQUIP_ITEM, &[O(item)]).remove(0);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    for v in [&equip, &unequip, &wait] {
        add(&mut w, c, v);
    }
    assert!(w.start_next(c, None).is_none());
    w.advance_step();
    assert!(w.start_next(c, None).is_none());
    assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(UNEQUIP_ITEM));
    w.advance_step();
    assert_eq!(w.start_next(c, None).map(|c| c.kind), Some(WAIT));
    assert_eq!(
        completions(&mut w),
        [(EQUIP_ITEM, SUCCESSFUL), (UNEQUIP_ITEM, SUCCESSFUL)]
    );
    let previous = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &previous).kind, UNEQUIP_ITEM);
}

/// `CCObject::GetCurrentCommand` (0x0073C5F0) answers the command under way, the pointer `CSCommandHandler::Start` wrote at +0 of
/// the record at +0x2DC (0x00742DCD): the script function (its call at 0x0065BF28) returns it, its number and its arguments,
/// not the one queued behind it.
#[test]
fn get_current_command_0x0073c5f0_answers_the_command_under_way() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let next = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    add(&mut w, c, &wait);
    add(&mut w, c, &next);
    w.start_next(c, None);
    let begun = w.get(c).unwrap().current.clone().unwrap();
    let v = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let got = command(&w, &v);
    assert_eq!((got.kind, got.id, got.floats.clone()), (WAIT, begun.id, vec![1.0]));
}

/// With no command begun the pointer is null whatever waits in the queue (+0x2CC, which `QueueCommand` 0x0073CD10 alone
/// pushes to, 0x0073CEAE): the script function pushes a null command (type 0) for a queue of two as for an empty one.
#[test]
fn get_current_command_0x0073c5f0_is_null_with_none_begun_whatever_is_queued() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &v).kind, 0);
    let first = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let second = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    add(&mut w, c, &first);
    add(&mut w, c, &second);
    assert_eq!(w.get(c).unwrap().commands.len(), 2);
    let v = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let got = command(&w, &v);
    assert_eq!((got.kind, got.id), (0, 0));
}

/// GetCurrentCommand (0x0065BEF0): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065BF1D), which finds no module,
/// area or party, so for those, as for an id not there, ESI stays 0 (0x0065BEFD) and the null command (type 0) is pushed,
/// whatever command their record holds under way.
#[test]
fn get_current_command_0x0065bef0_the_module_an_area_or_the_party_give_the_null_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let under_way = CommandData {
        kind: WAIT,
        ..CommandData::default()
    };
    for id in [area, w.module(), w.party()] {
        if let Some(o) = w.get_mut(id) {
            o.current = Some(under_way.clone());
        }
    }
    for id in [area, w.module(), w.party(), 0x0012_3456, OBJECT_INVALID] {
        let v = call(&mut w, c, GET_CURRENT_COMMAND, &[O(id)]).remove(0);
        assert_eq!(command(&w, &v).kind, 0, "{id}");
    }
    // The same command under way on a creature is handed back.
    w.get_mut(c).unwrap().current = Some(under_way);
    let v = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &v).kind, WAIT);
}

#[test]
fn removed_by_its_number_the_current_cleared_unless_static() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    w.start_next(c, None);
    // The current command, by a copy of it (GetCurrentCommand keeps its number).
    let current = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    call(&mut w, c, REMOVE_COMMAND, &[O(c), current]);
    assert!(w.idle(c));
    assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
    // GetPreviousCommand: the cleared one.
    let previous = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &previous).kind, WAIT);
    // A fly is made static, but AddCommand overwrites that with its bStatic: queued with
    // FALSE it is cleared while under way, with TRUE it is not.
    let here = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let fly = call(&mut w, c, COMMAND_FLY, std::slice::from_ref(&here)).remove(0);
    assert!(command(&w, &fly).is_static);
    // As the shipped scripts call it, with the second int script.ldf does not declare (pushed before the
    // location, so popped after it): taken through the count check, as flag 0.
    let flown = call(&mut w, c, COMMAND_FLY, &[here, I(1)]).remove(0);
    assert_eq!(command(&w, &flown).flags, [true]);
    add(&mut w, c, &fly);
    w.start_next(c, None);
    call(&mut w, c, REMOVE_COMMAND, &[O(c), fly.clone()]);
    assert!(w.idle(c));
    assert_eq!(completions(&mut w), [(FLY, CLEARED)]);
    call(&mut w, c, ADD_COMMAND, &[O(c), fly.clone(), I(0), I(1), I(0)]);
    w.start_next(c, None);
    call(&mut w, c, REMOVE_COMMAND, &[O(c), fly]);
    assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(FLY));
    // A null command removes nothing (the exe faults).
    call(
        &mut w,
        c,
        REMOVE_COMMAND,
        &[O(c), Value::Engine(Engine { kind: COMMAND, id: 0 })],
    );
    assert!(completions(&mut w).is_empty());
}

/// The sequence numbers of the commands left in the creature's queue, front first.
fn queue_ids(w: &World, c: u32) -> Vec<u64> {
    w.get(c).unwrap().commands.iter().map(|q| q.id).collect()
}

/// `CCObject::ForScript_RemoveCommand` (0x0073C9E0): a match with the command under way (0x0073CA00) clears it
/// (`ClearCurrentCommand(-2, 0, 1, 0)` at 0x0073CA0D) and returns, the queue not looked at: a copy with the same number
/// waiting there stays.
#[test]
fn removecommand_0x0066eb20_the_current_matched_is_cleared_and_the_queue_left() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let id = command(&w, &wait).id;
    add(&mut w, c, &wait);
    add(&mut w, c, &wait);
    w.start_next(c, None);
    assert_eq!(w.get(c).unwrap().current.as_ref().map(|q| q.id), Some(id));
    completions(&mut w);
    call(&mut w, c, REMOVE_COMMAND, &[O(c), wait]);
    assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
    assert_eq!(queue_ids(&w, c), [id]);
}

/// ForScript_RemoveCommand (0x0073C9E0): a static command under way with the number is not ended by the clear
/// (0x0073C759), and the handler returns after it all the same: the copy waiting with that number stays queued.
#[test]
fn removecommand_0x0066eb20_a_static_current_stays_and_the_queue_is_left() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let id = command(&w, &wait).id;
    for _ in 0..2 {
        call(&mut w, c, ADD_COMMAND, &[O(c), wait.clone(), I(0), I(1), I(0)]);
    }
    w.start_next(c, None);
    completions(&mut w);
    let stack = call(&mut w, c, REMOVE_COMMAND, &[O(c), wait]);
    assert!(stack.is_empty(), "{stack:?}");
    assert_eq!(w.get(c).unwrap().current.as_ref().map(|q| q.id), Some(id));
    assert_eq!(queue_ids(&w, c), [id]);
    assert!(completions(&mut w).is_empty());
}

/// ForScript_RemoveCommand (0x0073C9E0): with no match under way, the queue (+0x2CC) is walked from its front
/// (0x0073CA36) and the first entry with the number alone is taken out (0x0073CA65), silently, the others in order.
#[test]
fn removecommand_0x0066eb20_the_first_queued_match_is_taken_out_silently() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let b = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    let d = call(&mut w, c, COMMAND_WAIT, &[F(3.0)]).remove(0);
    let (ia, ib, id) = (command(&w, &a).id, command(&w, &b).id, command(&w, &d).id);
    for v in [&a, &b, &a, &d] {
        add(&mut w, c, v);
    }
    completions(&mut w);
    let before = w.get(c).unwrap().previous.clone();
    call(&mut w, c, REMOVE_COMMAND, &[O(c), a]);
    assert_eq!(queue_ids(&w, c), [ib, ia, id]);
    call(&mut w, c, REMOVE_COMMAND, &[O(c), d]);
    assert_eq!(queue_ids(&w, c), [ib, ia]);
    assert!(completions(&mut w).is_empty());
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(w.get(c).unwrap().previous, before);
}

/// ForScript_RemoveCommand (0x0073C9E0): a number neither under way nor queued changes nothing.
#[test]
fn removecommand_0x0066eb20_a_number_matching_nothing_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let first = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let second = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    add(&mut w, c, &first);
    add(&mut w, c, &second);
    w.start_next(c, None);
    let other = call(&mut w, c, COMMAND_WAIT, &[F(3.0)]).remove(0);
    completions(&mut w);
    call(&mut w, c, REMOVE_COMMAND, &[O(c), other]);
    assert_eq!(
        w.get(c).unwrap().current.as_ref().map(|q| q.id),
        Some(command(&w, &first).id)
    );
    assert_eq!(queue_ids(&w, c), [command(&w, &second).id]);
    assert!(completions(&mut w).is_empty());
}

/// REMOVECOMMAND (0x0066EB20): the object is `GetObjectById`'s (0x005D5BE0 at 0x0066EB67). An id it does not answer (an
/// area's, the module's, the party's, OBJECT_INVALID, one not there) is changed in nothing (`JZ` at 0x0066EB6E), even with
/// the command under way or queued on that game object's record.
#[test]
fn removecommand_0x0066eb20_an_id_getobjectbyid_does_not_find_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let queued = command(&w, &wait);
    for o in [area, module, party] {
        let r = w.get_mut(o).unwrap();
        r.commands.push_back(queued.clone());
        r.current = Some(queued.clone());
    }
    completions(&mut w);
    for o in [area, module, party, OBJECT_INVALID, 0x7FFF_0000] {
        let stack = call(&mut w, c, REMOVE_COMMAND, &[O(o), wait.clone()]);
        assert!(stack.is_empty(), "object {o:#x}: {stack:?}");
    }
    for o in [area, module, party] {
        let r = w.get(o).unwrap();
        assert_eq!(r.commands.len(), 1, "object {o:#x}");
        assert_eq!(r.current.as_ref().map(|q| q.id), Some(queued.id), "object {o:#x}");
    }
    assert!(completions(&mut w).is_empty());
}

/// REMOVECOMMAND (0x0066EB20): the object is popped first (0x0066EB31), then the command (0x0066EB53), and nothing is
/// pushed (0x0066EB8B returns 0): the stack is left empty.
#[test]
fn removecommand_0x0066eb20_pops_the_object_then_the_command_and_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let first = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let second = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    add(&mut w, c, &first);
    add(&mut w, c, &second);
    let stack = call(&mut w, c, REMOVE_COMMAND, &[O(c), second]);
    assert!(stack.is_empty(), "{stack:?}");
    assert_eq!(queue_ids(&w, c), [command(&w, &first).id]);
}

/// REMOVECOMMAND (0x0066EB20): a null command with an id `GetObjectById` does not find never reaches the read of its
/// number (`JZ` at 0x0066EB6E), and the release (0x0066E3A0) skips a null pointer (0x0066E3A7): nothing changes.
#[test]
fn removecommand_0x0066eb20_a_null_command_for_an_id_not_found_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    let null = Value::Engine(Engine { kind: COMMAND, id: 0 });
    for o in [OBJECT_INVALID, 0x7FFF_0000] {
        let stack = call(&mut w, c, REMOVE_COMMAND, &[O(o), null.clone()]);
        assert!(stack.is_empty(), "object {o:#x}: {stack:?}");
    }
    assert_eq!(queue_ids(&w, c), [command(&w, &wait).id]);
}

/// GETCOMMANDTYPE (0x0066EBA0): the type byte (+2, read at 0x0066EBD4) each constructor wrote.
#[test]
fn getcommandtype_0x0066eba0_pushes_the_constructors_type() {
    use crate::scripting::commands::names::GET_COMMAND_TYPE;
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let attack = call(&mut w, c, COMMAND_ATTACK, &[O(c), I(0)]).remove(0);
    let sheathe = call(&mut w, c, COMMAND_SHEATHE_WEAPONS, &[]).remove(0);
    for (v, kind) in [(wait, WAIT), (attack, ATTACK), (sheathe, SHEATHING)] {
        assert_eq!(call(&mut w, c, GET_COMMAND_TYPE, &[v]), [I(kind)]);
    }
}

/// GETCOMMANDTYPE (0x0066EBA0): a null command skips the read (`JZ` at 0x0066EBD2) and pushes EBX's 0 (0x0066EBB0), as
/// for a getter's null command and a handle to none.
#[test]
fn getcommandtype_0x0066eba0_a_null_command_pushes_0() {
    use crate::scripting::commands::names::GET_COMMAND_TYPE;
    let mut w = World::default();
    let c = creature(&mut w);
    let none = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(call(&mut w, c, GET_COMMAND_TYPE, &[none]), [I(0)]);
    let null = Value::Engine(Engine { kind: COMMAND, id: 0 });
    assert_eq!(call(&mut w, c, GET_COMMAND_TYPE, &[null]), [I(0)]);
}

/// GETCOMMANDTYPE (0x0066EBA0): the command is popped (0x0066EBB8) and one int alone pushed (0x0066EBE1).
#[test]
fn getcommandtype_0x0066eba0_pops_the_command_and_pushes_one_int() {
    use crate::scripting::commands::names::GET_COMMAND_TYPE;
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    let stack = call(&mut w, c, GET_COMMAND_TYPE, &[wait]);
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert!(matches!(stack[0], I(_)), "{stack:?}");
}

/// GETCOMMANDTYPE (0x0066EBA0): the type is read off the handler's own copy, released at 0x0066EBFC: the script's
/// command and its queued copy keep their type and data, and read the same again.
#[test]
fn getcommandtype_0x0066eba0_leaves_the_command_as_it_is() {
    use crate::scripting::commands::names::GET_COMMAND_TYPE;
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    add(&mut w, c, &wait);
    let before = command(&w, &wait);
    for _ in 0..2 {
        assert_eq!(
            call(&mut w, c, GET_COMMAND_TYPE, std::slice::from_ref(&wait)),
            [I(WAIT)]
        );
    }
    assert_eq!(command(&w, &wait), before);
    let queued = &w.get(c).unwrap().commands;
    assert_eq!(queued.len(), 1);
    assert_eq!(
        (queued[0].id, queued[0].kind, queued[0].floats.clone()),
        (before.id, WAIT, before.floats)
    );
}

/// GETCOMMANDPRIORITY (0x0066EC10): 0 pushed as it stands (`PUSH 0x0` at 0x0066EC42), nothing of the command read: a
/// constructor's, a static one under way, a queued one and a player's order alike.
#[test]
fn getcommandpriority_0x0066ec10_is_0_for_any_command() {
    use crate::scripting::commands::names::GET_COMMAND_PRIORITY;
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let attack = call(&mut w, c, COMMAND_ATTACK, &[O(c), I(1)]).remove(0);
    let here = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let fly = call(&mut w, c, COMMAND_FLY, &[here]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), fly, I(0), I(1), I(0)]);
    w.start_next(c, None);
    let current = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert!(command(&w, &current).is_static);
    queue_player_command(
        &mut Functions::new(&mut w),
        c,
        CommandData {
            kind: WAIT,
            floats: vec![2.0],
            ..CommandData::default()
        },
        false,
    );
    let order = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]).remove(0);
    assert!(command(&w, &order).player_issued);
    for v in [wait, attack, current, order] {
        assert_eq!(call(&mut w, c, GET_COMMAND_PRIORITY, &[v]), [I(0)]);
    }
}

/// GETCOMMANDPRIORITY (0x0066EC10): a null command pushes the same 0, no read of it to skip.
#[test]
fn getcommandpriority_0x0066ec10_a_null_command_pushes_0() {
    use crate::scripting::commands::names::GET_COMMAND_PRIORITY;
    let mut w = World::default();
    let c = creature(&mut w);
    let none = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(call(&mut w, c, GET_COMMAND_PRIORITY, &[none]), [I(0)]);
    let null = Value::Engine(Engine { kind: COMMAND, id: 0 });
    assert_eq!(call(&mut w, c, GET_COMMAND_PRIORITY, &[null]), [I(0)]);
}

/// GETCOMMANDPRIORITY (0x0066EC10): the command is popped (0x0066EC29) and one int alone pushed (0x0066EC44).
#[test]
fn getcommandpriority_0x0066ec10_pops_the_command_and_pushes_one_int() {
    use crate::scripting::commands::names::GET_COMMAND_PRIORITY;
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let stack = call(&mut w, c, GET_COMMAND_PRIORITY, &[wait]);
    assert_eq!(stack, [I(0)]);
}

/// GETCOMMANDPRIORITY (0x0066EC10): the handler's copy is only released (0x0066EC5E): the script's command and its
/// queued copy are as they were.
#[test]
fn getcommandpriority_0x0066ec10_leaves_the_command_as_it_is() {
    use crate::scripting::commands::names::GET_COMMAND_PRIORITY;
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(3.0)]).remove(0);
    add(&mut w, c, &wait);
    let before = command(&w, &wait);
    let queued_before = w.get(c).unwrap().commands.clone();
    call(&mut w, c, GET_COMMAND_PRIORITY, std::slice::from_ref(&wait));
    assert_eq!(command(&w, &wait), before);
    assert_eq!(w.get(c).unwrap().commands, queued_before);
}

/// GetCommandInt (544) of `v` at `index`, the stack it leaves.
fn get_command_int(w: &mut World, by: u32, v: &Value, index: i32) -> Vec<Value> {
    call(
        w,
        by,
        crate::scripting::commands::names::GET_COMMAND_INT,
        &[v.clone(), I(index)],
    )
}

/// GETCOMMANDINT (0x0066EC70): `CDataArrays::GetInteger` (0x00A5A220 at 0x0066ECC8) of the exe's block, where CommandWait
/// (0x0066FDB0) keeps the whole milliseconds in int 0: 1.5 s reads 1500, 0.25 s 250.
#[test]
fn getcommandint_0x0066ec70_a_waits_int_0_is_its_milliseconds() {
    let mut w = World::default();
    let c = creature(&mut w);
    for (seconds, ms) in [(1.5, 1500), (0.25, 250), (0.0, 0)] {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
        assert_eq!(get_command_int(&mut w, c, &wait, 0), [I(ms)], "{seconds}");
        assert_eq!(get_command_int(&mut w, c, &wait, 1), [I(0)], "{seconds}");
    }
}

/// GETCOMMANDINT (0x0066EC70): the constructors' ints in the exe's layout: CommandAttack's forced result is int 2
/// (0x0066E710), ints 0 and 1 0; a use-ability's ability int 0 (0x006701B0); CommandMoveToLocation sets no int
/// (0x0066F080), so its int 0 reads 0 whatever the run.
#[test]
fn getcommandint_0x0066ec70_reads_the_constructors_ints_in_the_exes_layout() {
    use crate::scripting::commands::names::COMMAND_MOVE_TO_LOCATION;
    let mut w = World::default();
    let c = creature(&mut w);
    let attack = call(&mut w, c, COMMAND_ATTACK, &[O(c), I(7)]).remove(0);
    for (index, value) in [(0, 0), (1, 0), (2, 7), (3, 0)] {
        assert_eq!(
            get_command_int(&mut w, c, &attack, index),
            [I(value)],
            "attack int {index}"
        );
    }
    let id = w.keep(EngineData::Command(CommandData {
        kind: USE_ABILITY,
        ints: vec![12],
        floats: vec![-1.0],
        objects: vec![c],
        ..CommandData::default()
    }));
    let ability = Value::Engine(Engine { kind: COMMAND, id });
    assert_eq!(get_command_int(&mut w, c, &ability, 0), [I(12)]);
    let here = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let walk = call(&mut w, c, COMMAND_MOVE_TO_LOCATION, &[here, I(1), I(0)]).remove(0);
    assert_eq!(get_command_int(&mut w, c, &walk, 0), [I(0)]);
}

/// GETCOMMANDINT (0x0066EC70): `CDataArrays::GetInteger` (0x00A5A220) answers 0 past the list and for a negative index.
#[test]
fn getcommandint_0x0066ec70_past_the_end_or_negative_reads_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(2.0)]).remove(0);
    for index in [1, 8, 1000, -1, i32::MIN] {
        assert_eq!(get_command_int(&mut w, c, &wait, index), [I(0)], "{index}");
    }
}

/// GETCOMMANDINT (0x0066EC70): a null command skips the read (`JZ` at 0x0066ECBE) and pushes ESI's 0 (0x0066EC82), at
/// any index.
#[test]
fn getcommandint_0x0066ec70_a_null_command_reads_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let none = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let null = Value::Engine(Engine { kind: COMMAND, id: 0 });
    for v in [none, null] {
        for index in [0, 2, -1] {
            assert_eq!(get_command_int(&mut w, c, &v, index), [I(0)], "{index}");
        }
    }
}

/// GETCOMMANDINT (0x0066EC70): the command is popped first (0x0066EC8E), the index second (0x0066ECAF), and one int alone
/// pushed (0x0066ECD6).
#[test]
fn getcommandint_0x0066ec70_pops_the_command_then_the_index_and_pushes_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    let attack = call(&mut w, c, COMMAND_ATTACK, &[O(c), I(5)]).remove(0);
    let stack = get_command_int(&mut w, c, &attack, 2);
    assert_eq!(stack, [I(5)]);
}

/// GETCOMMANDINT (0x0066EC70): the read is of the handler's own copy, released at 0x0066ECF3: the script's command and its
/// queued copy keep their data, and read the same again.
#[test]
fn getcommandint_0x0066ec70_leaves_the_command_as_it_is() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.5)]).remove(0);
    add(&mut w, c, &wait);
    let before = command(&w, &wait);
    let queued_before = w.get(c).unwrap().commands.clone();
    for _ in 0..2 {
        assert_eq!(get_command_int(&mut w, c, &wait, 0), [I(1500)]);
    }
    assert_eq!(command(&w, &wait), before);
    assert_eq!(w.get(c).unwrap().commands, queued_before);
}

/// SETCOMMANDINT (0x0066ED10): the int goes into the handler's own copy (`CDataArrays::SetInteger` 0x00A5B710 at
/// 0x0066ED8D), released at 0x0066ED99: the script's command keeps its data, and GetCommandInt reads the old int.
#[test]
fn setcommandint_0x0066ed10_the_scripts_command_keeps_its_ints() {
    let mut w = World::default();
    let c = creature(&mut w);
    let attack = call(&mut w, c, COMMAND_ATTACK, &[O(c), I(3)]).remove(0);
    let before = command(&w, &attack);
    for (value, index) in [(9, 2), (9, 0), (4, 6)] {
        call(&mut w, c, SET_COMMAND_INT, &[attack.clone(), I(value), I(index)]);
    }
    assert_eq!(command(&w, &attack), before);
    assert_eq!(get_command_int(&mut w, c, &attack, 2), [I(3)]);
    assert_eq!(get_command_int(&mut w, c, &attack, 6), [I(0)]);
}

/// SETCOMMANDINT (0x0066ED10): a handle to a queued command or the one under way sets only a copy: both keep their ints,
/// and the queue its length and order.
#[test]
fn setcommandint_0x0066ed10_a_queued_or_current_command_is_unchanged() {
    let mut w = World::default();
    let c = creature(&mut w);
    for seconds in [1.0, 2.0, 3.0] {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
        add(&mut w, c, &wait);
    }
    w.start_next(c, None);
    let current_before = w.get(c).unwrap().current.clone();
    let queued_before = w.get(c).unwrap().commands.clone();
    let current = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let queued = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(1)]).remove(0);
    for v in [current, queued] {
        call(&mut w, c, SET_COMMAND_INT, &[v, I(77), I(0)]);
    }
    let o = w.get(c).unwrap();
    assert_eq!(o.current, current_before);
    assert_eq!(o.commands, queued_before);
}

/// SETCOMMANDINT (0x0066ED10): a null command skips the write (`JZ` at 0x0066ED7E); nothing changes, nothing is pushed.
#[test]
fn setcommandint_0x0066ed10_a_null_command_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    let queued_before = w.get(c).unwrap().commands.clone();
    let none = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let null = Value::Engine(Engine { kind: COMMAND, id: 0 });
    for v in [none.clone(), null] {
        assert!(call(&mut w, c, SET_COMMAND_INT, &[v, I(5), I(0)]).is_empty());
    }
    assert_eq!(command(&w, &none).kind, 0);
    assert_eq!(get_command_int(&mut w, c, &none, 0), [I(0)]);
    assert_eq!(w.get(c).unwrap().commands, queued_before);
}

/// SETCOMMANDINT (0x0066ED10): the command and both ints are popped (0x0066ED3B, 0x0066ED5B, 0x0066ED6F) and nothing is
/// pushed (0x0066ED9E returns 0): the stack is left empty, for an index in range, past the end or negative.
#[test]
fn setcommandint_0x0066ed10_pops_three_and_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    for index in [0, 10, -1] {
        let stack = call(&mut w, c, SET_COMMAND_INT, &[wait.clone(), I(1), I(index)]);
        assert!(stack.is_empty(), "{index}: {stack:?}");
    }
}

#[test]
fn queue_indices_are_their_low_16_bits() {
    let mut w = World::default();
    let c = creature(&mut w);
    for seconds in [1.0, 2.0] {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
        add(&mut w, c, &wait);
    }
    // -1 is 65535: past the end, a null command (not the current one); 65536 is 0.
    let none = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(-1)]).remove(0);
    assert_eq!(command(&w, &none).kind, 0);
    let first = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(65536)]).remove(0);
    assert_eq!(command(&w, &first).floats, [1.0]);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(-1)]);
    assert_eq!(w.get(c).unwrap().commands.len(), 2);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(65536)]);
    assert_eq!(w.get(c).unwrap().commands[0].floats, [2.0]);
}

/// `CCObject::GetCommandByIndex` (0x0073C6D0) walks the queue at +0x2CC alone (`LEA EDI, [ESI + 0x2cc]`, 0x0073c6e5): index 0
/// is the front of what waits, not the command under way (+0x2DC), which `StartNextCommand` took off the queue.
#[test]
fn get_command_by_index_0x0073c6d0_index_0_is_the_queue_front_not_the_current() {
    let mut w = World::default();
    let c = creature(&mut w);
    for seconds in [1.0, 2.0] {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
        add(&mut w, c, &wait);
    }
    w.start_next(c, None);
    let v = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]).remove(0);
    assert_eq!(command(&w, &v).floats, [2.0]);
}

/// GetCommandByIndex (0x0073C6D0): the n-th waiting command, counting from 0 at the front, stepping the list once per
/// index (0x0073c70b `GetNext`, 0x0073c712 `ADD ESI, 0x1`), in the order the commands were queued.
#[test]
fn get_command_by_index_0x0073c6d0_counts_from_the_front_in_queue_order() {
    let mut w = World::default();
    let c = creature(&mut w);
    for seconds in [1.0, 2.0, 3.0] {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
        add(&mut w, c, &wait);
    }
    for (i, seconds) in [1.0, 2.0, 3.0].into_iter().enumerate() {
        let v = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(i as i32)]).remove(0);
        let got = command(&w, &v);
        assert_eq!((got.kind, got.floats.clone()), (WAIT, vec![seconds]), "index {i}");
    }
}

/// GetCommandByIndex (0x0073C6D0): the list running out before the index (0x0073c717 falling through to 0x0073c719
/// `XOR EAX, EAX`) gives a null command, at the length and past it, and for an empty queue at 0.
#[test]
fn get_command_by_index_0x0073c6d0_past_the_end_is_null() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]).remove(0);
    let got = command(&w, &v);
    assert_eq!((got.kind, got.id), (0, 0));
    for seconds in [1.0, 2.0] {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
        add(&mut w, c, &wait);
    }
    for i in [2, 3] {
        let v = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(i)]).remove(0);
        let got = command(&w, &v);
        assert_eq!((got.kind, got.id), (0, 0), "index {i}");
    }
}

/// GETCOMMANDBYINDEX (0x0065BFA0): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065BFD6). An id it does not answer
/// (one not there, OBJECT_INVALID, an area's or the module's) pushes the null command (EDI cleared at 0x0065BFAE, `JZ` at
/// 0x0065C000), even with a command in that game object's queue.
#[test]
fn getcommandbyindex_0x0065bfa0_an_id_getobjectbyid_does_not_find_gives_null() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let queued = command(&w, &wait);
    for o in [area, module] {
        w.get_mut(o).unwrap().commands.push_back(queued.clone());
    }
    for o in [area, module, OBJECT_INVALID, 0x7FFF_0000] {
        let v = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(o), I(0)]).remove(0);
        let got = command(&w, &v);
        assert_eq!((got.kind, got.id), (0, 0), "object {o:#x}");
    }
}

/// GETCOMMANDBYINDEX (0x0065BFA0): the object is popped first (0x0065BFB5), then the int (0x0065BFE8), and one command
/// value alone is pushed (`StackPushEngineStructure(2, ..)` at 0x0065C019), the arguments consumed.
#[test]
fn getcommandbyindex_0x0065bfa0_pops_the_object_then_the_index_and_pushes_one_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    let stack = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(0)]);
    assert_eq!(stack.len(), 1);
    assert!(
        matches!(stack[0], Value::Engine(Engine { kind: COMMAND, .. })),
        "{stack:?}"
    );
    assert_eq!(command(&w, &stack[0]).floats, [1.0]);
}

/// The waits of these seconds queued on a fresh creature, in order.
fn queued_waits(w: &mut World, seconds: &[f32]) -> u32 {
    let c = creature(w);
    for &s in seconds {
        let wait = call(w, c, COMMAND_WAIT, &[F(s)]).remove(0);
        add(w, c, &wait);
    }
    c
}

/// The seconds of the waits left in the creature's queue, front first.
fn queue_seconds(w: &World, c: u32) -> Vec<f32> {
    w.get(c).unwrap().commands.iter().map(|q| q.floats[0]).collect()
}

/// `CCObject::ForScript_RemoveCommandByIndex` (0x0073CA90) walks the queue at +0x2CC alone (`ADD ESI, 0x2cc`, 0x0073caa4):
/// index 0 takes out the front of what waits, and the command under way (+0x2DC) stays.
#[test]
fn for_script_remove_command_by_index_0x0073ca90_index_0_is_the_queue_front_not_the_current() {
    let mut w = World::default();
    let c = queued_waits(&mut w, &[1.0, 2.0, 3.0]);
    w.start_next(c, None);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(0)]);
    assert_eq!(queue_seconds(&w, c), [3.0]);
    assert_eq!(
        w.get(c).unwrap().current.as_ref().map(|q| q.floats.clone()),
        Some(vec![1.0])
    );
}

/// RemoveCommandByIndex (0x0073CA90): only the n-th entry is erased (0x0073caf6), the ones before and after it keep their order.
#[test]
fn for_script_remove_command_by_index_0x0073ca90_erases_only_the_nth_keeping_order() {
    let mut w = World::default();
    let c = queued_waits(&mut w, &[1.0, 2.0, 3.0, 4.0]);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(2)]);
    assert_eq!(queue_seconds(&w, c), [1.0, 2.0, 4.0]);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(1)]);
    assert_eq!(queue_seconds(&w, c), [1.0, 4.0]);
}

/// RemoveCommandByIndex (0x0073CA90): the list running out before the index (0x0073cadf falling through to the return at
/// 0x0073cae7) or an empty queue (0x0073cabc) removes nothing.
#[test]
fn for_script_remove_command_by_index_0x0073ca90_past_the_end_removes_nothing() {
    let mut w = World::default();
    let empty = queued_waits(&mut w, &[]);
    call(&mut w, empty, REMOVE_COMMAND_BY_INDEX, &[O(empty), I(0)]);
    assert!(w.get(empty).unwrap().commands.is_empty());
    let c = queued_waits(&mut w, &[1.0, 2.0]);
    for i in [2, 3] {
        call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(i)]);
        assert_eq!(queue_seconds(&w, c), [1.0, 2.0], "index {i}");
    }
}

/// RemoveCommandByIndex (0x0073CA90): the command goes back to its pool (`CommandPool::Release` 0x0066DE30, which only
/// frees its data through `Command::FreeData` 0x00742060), so no completion is raised for it.
#[test]
fn for_script_remove_command_by_index_0x0073ca90_ends_the_command_silently() {
    let mut w = World::default();
    let c = queued_waits(&mut w, &[1.0, 2.0]);
    completions(&mut w);
    let before = w.get(c).unwrap().previous.clone();
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(0)]);
    assert_eq!(queue_seconds(&w, c), [2.0]);
    assert!(completions(&mut w).is_empty());
    // Not `SetCurrentCommand` (0x0073CB20): the previous command is not the one taken out.
    assert_eq!(w.get(c).unwrap().previous, before);
}

/// REMOVECOMMANDBYINDEX (0x0065C040): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065C093). An id it does not answer
/// (an area's, the module's, the party's, OBJECT_INVALID, one not there) has nothing removed (`JZ` at 0x0065C09A), even
/// from a queue.
#[test]
fn removecommandbyindex_0x0065c040_an_id_getobjectbyid_does_not_find_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    let queued = command(&w, &wait);
    for o in [area, module, party] {
        w.get_mut(o).unwrap().commands.push_back(queued.clone());
    }
    for o in [area, module, party, OBJECT_INVALID, 0x7FFF_0000] {
        assert!(
            call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(o), I(0)]).is_empty(),
            "object {o:#x}"
        );
    }
    for o in [area, module, party] {
        assert_eq!(w.get(o).unwrap().commands.len(), 1, "object {o:#x}");
    }
}

/// REMOVECOMMANDBYINDEX (0x0065C040): the int goes to `ForScript_RemoveCommandByIndex` (0x0073CA90 at 0x0065C0A2) whole
/// and is compared as its low 16 bits (`MOVZX` at 0x0073CABF): -1 is 65535, past the end, and 65537 is 1.
#[test]
fn removecommandbyindex_0x0065c040_the_index_is_its_low_16_bits() {
    let mut w = World::default();
    let c = queued_waits(&mut w, &[1.0, 2.0, 3.0]);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(-1)]);
    assert_eq!(queue_seconds(&w, c), [1.0, 2.0, 3.0]);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(65537)]);
    assert_eq!(queue_seconds(&w, c), [1.0, 3.0]);
    call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(65536)]);
    assert_eq!(queue_seconds(&w, c), [3.0]);
}

/// REMOVECOMMANDBYINDEX (0x0065C040): the object is popped first (0x0065C056), then the int (0x0065C074), and nothing is
/// pushed (0x0065C0A7 returns 0): the stack is left empty.
#[test]
fn removecommandbyindex_0x0065c040_pops_the_object_then_the_index_and_pushes_nothing() {
    let mut w = World::default();
    let c = queued_waits(&mut w, &[1.0, 2.0]);
    let stack = call(&mut w, c, REMOVE_COMMAND_BY_INDEX, &[O(c), I(1)]);
    assert!(stack.is_empty(), "{stack:?}");
    assert_eq!(queue_seconds(&w, c), [1.0]);
}

/// SETCOMMANDRESULT (0x0065C0B0): the int is written as it is over the object's +0x3D4 (0x0065C0FC), negative or not,
/// the last write kept.
#[test]
fn setcommandresult_0x0065c0b0_stores_the_int_as_given() {
    use crate::scripting::commands::names::SET_COMMAND_RESULT;
    let mut w = World::default();
    let c = creature(&mut w);
    for result in [7, -3, 0, i32::MIN] {
        call(&mut w, c, SET_COMMAND_RESULT, &[O(c), I(result)]);
        assert_eq!(w.get(c).unwrap().command_result, result);
    }
}

/// SETCOMMANDRESULT (0x0065C0B0): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065C0EF). An id it does not answer
/// (an area's, the module's, the party's, OBJECT_INVALID, one not there) keeps nothing (`JZ` at 0x0065C0F6) and the call
/// succeeds.
#[test]
fn setcommandresult_0x0065c0b0_an_id_getobjectbyid_does_not_find_keeps_nothing() {
    use crate::scripting::commands::names::SET_COMMAND_RESULT;
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    let before = [area, module, party].map(|o| w.get(o).unwrap().command_result);
    for o in [area, module, party, OBJECT_INVALID, 0x7FFF_0000] {
        assert!(
            call(&mut w, c, SET_COMMAND_RESULT, &[O(o), I(9)]).is_empty(),
            "object {o:#x}"
        );
    }
    assert_eq!([area, module, party].map(|o| w.get(o).unwrap().command_result), before);
    assert_eq!(
        w.get(c).unwrap().command_result,
        0,
        "the caller's own is not written either"
    );
}

/// SETCOMMANDRESULT (0x0065C0B0): the object is popped first (0x0065C0BD), then the int (0x0065C0DC), and nothing is
/// pushed (0x0065C102 returns 0).
#[test]
fn setcommandresult_0x0065c0b0_pops_the_object_then_the_int_and_pushes_nothing() {
    use crate::scripting::commands::names::SET_COMMAND_RESULT;
    let mut w = World::default();
    let c = creature(&mut w);
    let stack = call(&mut w, c, SET_COMMAND_RESULT, &[O(c), I(4)]);
    assert!(stack.is_empty(), "{stack:?}");
    assert_eq!(w.get(c).unwrap().command_result, 4);
}

#[test]
fn set_command_int_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let anim = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    assert!(call(&mut w, c, SET_COMMAND_INT, &[anim.clone(), I(7), I(0)]).is_empty());
    assert_eq!(command(&w, &anim).ints[0], 640);
    // A negative index is no failure.
    call(&mut w, c, SET_COMMAND_INT, &[anim, I(7), I(-1)]);
}

/// CommandMoveToObject(self, FALSE, 1.0, FALSE, 3.0): a command whose floats are the exe's, [3.0, 1.0] (0x0066F260).
fn move_with_floats(w: &mut World, c: u32) -> Value {
    let v = call(w, c, COMMAND_MOVE_TO_OBJECT, &[O(c), I(0), F(1.0), I(0), F(3.0)]).remove(0);
    assert_eq!(command(w, &v).floats, [3.0, 1.0]);
    v
}

/// SetCommandFloat(c, f, i): the command returned by `ScriptCommand::SETCOMMANDFLOAT` (0x0066EE60).
fn set_command_float(w: &mut World, c: u32, v: &Value, value: f32, index: i32) -> Value {
    let mut stack = call(w, c, SET_COMMAND_FLOAT, &[v.clone(), F(value), I(index)]);
    assert_eq!(stack.len(), 1, "{stack:?}");
    stack.remove(0)
}

/// All three arguments are popped (0x0066EE89, 0x0066EEA9, 0x0066EEBD) and one value pushed, a command
/// (`StackPushEngineStructure(2, ..)` at 0x0066EEF0): nothing else is left on the stack.
#[test]
fn set_command_float_0x0066ee60_pops_its_three_arguments_and_pushes_one_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = move_with_floats(&mut w, c);
    let stack = call(&mut w, c, SET_COMMAND_FLOAT, &[v, F(5.0), I(0)]);
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert!(matches!(stack[0], Value::Engine(..)), "{stack:?}");
    assert_eq!(command(&w, &stack[0]).kind, MOVE_TO_OBJECT);
}

/// An index inside the list replaces that float and keeps the others (`CDataArrays::SetFloat` 0x00A5B7D0 at 0x0066EEDE),
/// and GetCommandFloat (0x0066EDB0) reads it back.
#[test]
fn set_command_float_0x0066ee60_replaces_a_float_inside_the_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = move_with_floats(&mut w, c);
    let set = set_command_float(&mut w, c, &v, 5.0, 1);
    assert_eq!(command(&w, &set).floats, [3.0, 5.0]);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_FLOAT,
            &[set, I(1)]
        ),
        [F(5.0)]
    );
}

/// An index at or past the end grows the list to index + 1 with 0.0 (`std::vector<float>::resize` in 0x00A5B7D0), the
/// value at the index.
#[test]
fn set_command_float_0x0066ee60_grows_the_list_with_zeros() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = move_with_floats(&mut w, c);
    let set = set_command_float(&mut w, c, &v, 5.0, 4);
    assert_eq!(command(&w, &set).floats, [3.0, 1.0, 0.0, 0.0, 5.0]);
    let at_end = set_command_float(&mut w, c, &v, 6.0, 2);
    assert_eq!(command(&w, &at_end).floats, [3.0, 1.0, 6.0]);
}

/// Index -1 resizes the floats to index + 1 as unsigned, 0: the floats are cleared and the value, written to the shared
/// default (`ECDynArray<float>::s_default`), is lost.
#[test]
fn set_command_float_0x0066ee60_index_minus_one_clears_the_floats() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = move_with_floats(&mut w, c);
    let cleared = set_command_float(&mut w, c, &v, 5.0, -1);
    assert!(command(&w, &cleared).floats.is_empty());
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_FLOAT,
            &[cleared, I(0)]
        ),
        [F(0.0)]
    );
}

/// A null command (GetCurrentCommand with none under way) skips the set (`JZ` at 0x0066EECC) and comes back null
/// (`StackPushEngineStructure(2, 0)` at 0x0066EEF0): type 0, no float.
#[test]
fn set_command_float_0x0066ee60_returns_a_null_command_as_it_is() {
    let mut w = World::default();
    let c = creature(&mut w);
    let null = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let set = set_command_float(&mut w, c, &null, 5.0, 0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_TYPE,
            std::slice::from_ref(&set)
        ),
        [I(0)]
    );
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_FLOAT,
            &[set, I(0)]
        ),
        [F(0.0)]
    );
}

/// The command is popped first (0x0066EE89), then the float (0x0066EEA9), then the index (0x0066EEBD). The set is on the
/// handler's own copy, pushed (0x0066EEF0) and released (0x0066EF0C): the command passed is unchanged, and the one
/// returned keeps its number.
#[test]
fn set_command_float_0x0066ee60_pops_in_order_and_returns_a_copy() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = move_with_floats(&mut w, c);
    let set = set_command_float(&mut w, c, &v, 5.0, 0);
    assert_eq!(command(&w, &set).floats, [5.0, 1.0]);
    assert_eq!(command(&w, &v).floats, [3.0, 1.0]);
    assert_eq!(command(&w, &set).id, command(&w, &v).id);
    assert_eq!(command(&w, &set).kind, MOVE_TO_OBJECT);
}

/// A wait keeps its time in int 0 as milliseconds (`CommandWait` 0x0066FDB0, `SetInteger(0, ..)` at 0x0066FE83), apart
/// from the floats: no float set, at any index nor -1, changes it.
#[test]
fn set_command_float_0x0066ee60_never_changes_a_waits_time() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    for index in [0, 2, -1] {
        let set = set_command_float(&mut w, c, &wait, 5.0, index);
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_INT,
                &[set.clone(), I(0)]
            ),
            [I(1000)],
            "{index}"
        );
        assert_eq!(command(&w, &set).kind, WAIT, "{index}");
        assert_eq!(command(&w, &set).floats, command(&w, &wait).floats, "{index}");
    }
}

/// CommandMoveToMultiLocations(places, bRun, nFirst, bLoop) at 0x00673280, its places at the given positions.
fn multi_move(w: &mut World, positions: &[Vec3], run: i32, first: i32, looped: i32) -> CommandData {
    let c = creature(w);
    let area = w.get(c).map(|o| o.area).unwrap();
    let places = positions
        .iter()
        .map(|p| {
            Functions::new(w).keep_location(Location {
                area,
                position: *p,
                facing: 90.0,
                orientation: None,
            })
        })
        .collect();
    let v = call(
        w,
        c,
        COMMAND_MOVE_TO_MULTI_LOCATIONS,
        &[Value::array(0x41, places), I(run), I(first), I(looped)],
    )
    .remove(0);
    command(w, &v)
}

fn three_places() -> [Vec3; 3] {
    [
        Vec3::new(1.0, 2.0, 3.0),
        Vec3::new(4.0, 5.0, 6.0),
        Vec3::new(7.0, 8.0, 9.0),
    ]
}

/// 0x0067338F `SetType(0x16)`: the command is a MoveToMultiLocations, pushed as a command structure (0x0067343B).
#[test]
fn command_move_to_multi_locations_0x00673280_makes_a_type_22_command() {
    let mut w = World::default();
    let c = multi_move(&mut w, &three_places(), 0, 0, 0);
    assert_eq!(c.kind, MOVE_TO_POINTS);
    assert_ne!(c.id, 0, "a new command is given its number");
}

/// The pops at 0x006732C1, 0x006732EF, 0x00673303, 0x0067331B: the array, the run, the first place, the loop.
#[test]
fn command_move_to_multi_locations_0x00673280_pops_array_run_first_loop() {
    let mut w = World::default();
    let c = multi_move(&mut w, &three_places(), 1, 2, 0);
    assert!(c.flag(1));
    assert!(!c.flag(crate::ai::multi_move::LOOP_FLAG));
    assert_eq!(c.ints[5], 2);
    let c = multi_move(&mut w, &three_places(), 0, 1, 1);
    assert!(!c.flag(1));
    assert!(c.flag(crate::ai::multi_move::LOOP_FLAG));
    assert_eq!(c.ints[5], 1);
}

/// `SetInteger(4, size)` at 0x006733E0: int 4 is the number of places.
#[test]
fn command_move_to_multi_locations_0x00673280_int_4_is_the_count() {
    let mut w = World::default();
    assert_eq!(multi_move(&mut w, &three_places(), 0, 0, 0).ints[4], 3);
    assert_eq!(multi_move(&mut w, &[], 0, 0, 0).ints[4], 0);
}

/// 0x006733E5..0x00673407: ints 5 and 6 the first place, lowered to count - 1 when at or past the count, never raised.
#[test]
fn command_move_to_multi_locations_0x00673280_first_place_lowered_never_raised() {
    let mut w = World::default();
    for (first, kept) in [(0, 0), (2, 2), (3, 2), (9, 2), (-1, -1), (-5, -5)] {
        let c = multi_move(&mut w, &three_places(), 0, first, 0);
        assert_eq!(c.ints[5..7], [kept, kept], "first {first}");
    }
    // No place at all: -1.
    let c = multi_move(&mut w, &[], 0, 0, 0);
    assert_eq!(c.ints[5..7], [-1, -1]);
}

/// `SetFlag(1, ..)` at 0x00673415 and `SetFlag(0xF, ..)` at 0x00673423.
#[test]
fn command_move_to_multi_locations_0x00673280_flag_1_run_flag_15_loop() {
    let mut w = World::default();
    let c = multi_move(&mut w, &three_places(), 1, 0, 1);
    assert!(c.flag(1) && c.flag(crate::ai::multi_move::LOOP_FLAG));
    let c = multi_move(&mut w, &three_places(), 0, 0, 0);
    assert!(!c.flag(1) && !c.flag(crate::ai::multi_move::LOOP_FLAG));
}

/// `SetVector(i + 5, ..)` at 0x006733CF: place i keeps its position alone, as vector 5 + i; vectors 0 to 4 are untouched.
#[test]
fn command_move_to_multi_locations_0x00673280_place_i_is_vector_5_plus_i() {
    let mut w = World::default();
    let places = three_places();
    let c = multi_move(&mut w, &places, 0, 0, 0);
    let positions: Vec<Vec3> = c.locations.iter().map(|l| l.position).collect();
    assert_eq!(positions, places);
    let saved = c.to_saved();
    assert_eq!(saved.data.vectors[..5], [Vec3::ZERO; 5]);
    assert_eq!(saved.data.vectors[5..], places);
    // Read back, the places are the positions; the facing given is not kept.
    let back = CommandData::from_saved(&saved, 7, 0.0);
    let back: Vec<(Vec3, f32)> = back.locations.iter().map(|l| (l.position, l.facing)).collect();
    assert_eq!(back, places.map(|p| (p, 0.0)));
}

/// The constructor sets no float and no object (nothing between 0x00673383 and 0x0067342E does).
#[test]
fn command_move_to_multi_locations_0x00673280_sets_no_floats_or_objects() {
    let mut w = World::default();
    let c = multi_move(&mut w, &three_places(), 1, 1, 1);
    assert!(c.floats.is_empty());
    assert!(c.objects.is_empty());
}

#[test]
fn constructors_as_the_exe_fills_them() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    // Sheathe 0, unsheathe 1.
    let sheathe = call(&mut w, c, COMMAND_SHEATHE_WEAPONS, &[]).remove(0);
    let draw = call(&mut w, c, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
    assert_eq!((command(&w, &sheathe).ints[0], command(&w, &draw).ints[0]), (0, 1));
    // MoveToObject(t, bRun, fMinRange 3, bUseOriginalPosition, fMaxRange 1): float 0 the larger.
    let mv = call(&mut w, c, COMMAND_MOVE_TO_OBJECT, &[O(t), I(1), F(3.0), I(0), F(1.0)]).remove(0);
    let mv = command(&w, &mv);
    assert_eq!(
        (mv.floats.as_slice(), mv.flags[1], mv.flags[5]),
        (&[3.0, 3.0][..], true, false)
    );
    // MoveToMultiLocations: the first place lowered to the last.
    let here = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let places = Value::array(0x41, vec![here.clone(), here]);
    let multi = call(&mut w, c, COMMAND_MOVE_TO_MULTI_LOCATIONS, &[places, I(1), I(5), I(1)]).remove(0);
    let multi = command(&w, &multi);
    assert_eq!(multi.ints[4..], [2, 1, 1]);
    assert!(multi.flags[1] && multi.flags[15]);
    // StartConversation for no valid OBJECT_SELF: a command of no type.
    let talk = call(
        &mut w,
        0xdead,
        COMMAND_START_CONVERSATION,
        &[O(t), Value::Resource("d".into())],
    )
    .remove(0);
    assert_eq!(command(&w, &talk).kind, 0);
    let talk = call(
        &mut w,
        c,
        COMMAND_START_CONVERSATION,
        &[O(t), Value::Resource("d".into())],
    )
    .remove(0);
    assert_eq!(command(&w, &talk).kind, START_CONVERSATION);
}

/// InteractWithObject's arguments: the creature, the target, the id, pose, loops, bPlayExit and bSkipReposition.
fn interact_args(creature: u32, target: u32, ints: [i32; 5]) -> Vec<Value> {
    let mut args = vec![O(creature), O(target)];
    args.extend(ints.map(I));
    args
}

/// INTERACTWITHOBJECT (0x0065C110): the creature's own call (0x0065C219, `PUSH 0x1` the initiator) queues an interact
/// (type 37, `QueueInteractCommand` 0x006A3920) at the front: object 0 the target, ints 0 to 2 the id, pose and loops as
/// popped, flag 2 the initiator, flag 4 bPlayExit, flag 1 bSkipReposition.
#[test]
fn interactwithobject_0x0065c110_queues_the_initiators_interact_in_front() {
    use super::interact::{FLAG_INITIATOR, FLAG_PLAY_EXIT, FLAG_SKIP};
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [3, 1, -1, 1, 1]),
    );
    let mine = w.get(c).unwrap().commands.front().cloned().unwrap();
    assert_eq!(mine.kind, INTERACT);
    assert_eq!((mine.objects.clone(), mine.ints.clone()), (vec![chair], vec![3, 1, -1]));
    assert!(mine.flags[FLAG_INITIATOR] && mine.flags[FLAG_PLAY_EXIT] && mine.flags[FLAG_SKIP]);
}

/// INTERACTWITHOBJECT (0x0065C110): a target that is a creature (`GetCreatureById` at 0x0065C229) is given its own
/// interact (0x0065C259, `PUSH ESI` 0 the initiator): object 0 the creature, the same ints and flags 1 and 4, flag 2 clear.
#[test]
fn interactwithobject_0x0065c110_a_creature_target_gets_the_partners_interact() {
    use super::interact::{FLAG_INITIATOR, FLAG_PLAY_EXIT, FLAG_SKIP};
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    call(&mut w, c, INTERACT_WITH_OBJECT, &interact_args(c, t, [3, 1, -1, 1, 0]));
    let theirs = w.get(t).unwrap().commands.front().cloned().unwrap();
    assert_eq!(theirs.kind, INTERACT);
    assert_eq!((theirs.objects.clone(), theirs.ints.clone()), (vec![c], vec![3, 1, -1]));
    assert!(!theirs.flags[FLAG_INITIATOR]);
    assert!(theirs.flags[FLAG_PLAY_EXIT] && !theirs.flags[FLAG_SKIP]);
}

/// INTERACTWITHOBJECT (0x0065C110): a target that is no creature (`JZ` at 0x0065C230) is given nothing; the creature still
/// has its own interact.
#[test]
fn interactwithobject_0x0065c110_a_placeable_target_gets_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [3, 1, -1, 1, 0]),
    );
    assert!(w.get(chair).unwrap().commands.is_empty());
    assert_eq!(w.get(c).unwrap().commands.front().map(|q| q.kind), Some(INTERACT));
}

/// INTERACTWITHOBJECT (0x0065C110): a first object that is no creature (`GetCreatureById` 0x005D58C0 at 0x0065C1E8 null,
/// `JZ` at 0x0065C1EF), a placeable, an id not there or OBJECT_INVALID, queues nothing for either, a creature target too.
#[test]
fn interactwithobject_0x0065c110_no_creature_first_queues_nothing() {
    let mut w = World::default();
    let t = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for o in [chair, OBJECT_INVALID, 0x7FFF_0000] {
        call(&mut w, t, INTERACT_WITH_OBJECT, &interact_args(o, t, [3, 1, -1, 1, 0]));
        assert!(w.get(t).unwrap().commands.is_empty(), "object {o:#x}");
    }
    assert!(w.get(chair).unwrap().commands.is_empty());
}

/// INTERACTWITHOBJECT (0x0065C110): bPlayExit and bSkipReposition are tested nonzero (`SETNZ` at 0x0065C1F5 and
/// 0x0065C1FC): 2 and -1 set them, 0 clears them.
#[test]
fn interactwithobject_0x0065c110_the_flags_are_any_nonzero() {
    use super::interact::{FLAG_PLAY_EXIT, FLAG_SKIP};
    for (exit, skip, want) in [(2, -1, true), (0, 0, false)] {
        let mut w = World::default();
        let c = creature(&mut w);
        let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
        call(
            &mut w,
            c,
            INTERACT_WITH_OBJECT,
            &interact_args(c, chair, [3, 1, -1, exit, skip]),
        );
        let mine = w.get(c).unwrap().commands.front().cloned().unwrap();
        assert_eq!(
            (mine.flags[FLAG_PLAY_EXIT], mine.flags[FLAG_SKIP]),
            (want, want),
            "{exit} {skip}"
        );
    }
}

/// `ForScript_InteractWithObject` (0x006A9390): a creature already interacting (current type 37, 0x006A93C2) takes the new
/// id, pose, loops and play-exit (0x006A939F-0x006A93B7) and is queued no new command.
#[test]
fn interactwithobject_0x0065c110_one_interacting_takes_the_values_with_no_new_command() {
    use super::interact::FLAG_PLAY_EXIT;
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [3, 1, -1, 0, 0]),
    );
    w.start_next(c, None);
    call(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [9, 2, 4, 1, 0]),
    );
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty());
    let current = o.current.as_ref().unwrap();
    assert_eq!(current.ints, [9, 2, 4]);
    assert!(current.flags[FLAG_PLAY_EXIT]);
}

/// `ForScript_InteractWithObject` (0x006A9390): a creature already interacting (current type 37, `JZ` at 0x006A93C5) skips
/// `QueueInteractCommand`, so no add behaviour clears anything: the command queued behind its interaction stays, and the
/// interaction goes on.
#[test]
fn for_script_interact_with_object_0x006a9390_one_interacting_keeps_its_queue() {
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    call_with(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [3, 1, -1, 0, 0]),
    );
    w.start_next(c, None);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(5.0)]).remove(0);
    wr_add(&mut w, c, &wait, 0);
    call_with(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [9, 2, 4, 1, 0]),
    );
    let o = w.get(c).unwrap();
    assert_eq!(o.current.as_ref().map(|q| q.kind), Some(INTERACT));
    assert_eq!(o.commands.iter().map(|q| q.kind).collect::<Vec<_>>(), [WAIT]);
}

/// `ForScript_InteractWithObject` (0x006A9390): only the id, pose, loops and bPlayExit are stored (0x006A939F-0x006A93B7);
/// a creature already interacting keeps its other party (object 0), its initiator flag (2) and its bSkipReposition (1),
/// whatever the second call asks.
#[test]
fn for_script_interact_with_object_0x006a9390_one_interacting_keeps_its_party_and_other_flags() {
    use super::interact::{FLAG_INITIATOR, FLAG_PLAY_EXIT, FLAG_SKIP};
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let bench = w.add(ObjectType::Placeable, "b", "b", w.module(), Vec3::ZERO);
    call_with(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [3, 1, -1, 1, 1]),
    );
    w.start_next(c, None);
    call_with(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, bench, [9, 2, 4, 0, 0]),
    );
    let current = w.get(c).unwrap().current.clone().unwrap();
    assert_eq!(current.objects, [chair]);
    assert_eq!(current.ints, [9, 2, 4]);
    assert!(current.flags[FLAG_INITIATOR] && current.flags[FLAG_SKIP]);
    assert!(!current.flags[FLAG_PLAY_EXIT]);
}

/// INTERACTWITHOBJECT (0x0065C110): the creature, the target, then the id, pose, loops, bPlayExit and bSkipReposition are
/// popped in that order (0x0065C126 to 0x0065C1D0), and nothing is pushed (0x0065C25E returns 0).
#[test]
fn interactwithobject_0x0065c110_pops_in_order_and_pushes_nothing() {
    use super::interact::{FLAG_PLAY_EXIT, FLAG_SKIP};
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let stack = call(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &interact_args(c, chair, [5, 6, 7, 0, 1]),
    );
    assert!(stack.is_empty(), "{stack:?}");
    let mine = w.get(c).unwrap().commands.front().cloned().unwrap();
    assert_eq!((mine.objects.clone(), mine.ints.clone()), (vec![chair], vec![5, 6, 7]));
    assert_eq!((mine.flags[FLAG_PLAY_EXIT], mine.flags[FLAG_SKIP]), (false, true));
}

/// `QueueInteractCommand` (0x006A3920) queues through `QueueCommand` with the override -1, so commands.gda's row 37 (Interact,
/// AddBehavior 2) hard-clears what the creature was doing before the interaction goes in front: a queued command is gone
/// and the command under way ended.
#[test]
fn queue_interact_command_0x006a3920_clears_by_the_interacts_add_behaviour() {
    let mut w = World::default();
    let c = creature(&mut w);
    let chair = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(5.0)]).remove(0);
    wr_add(&mut w, c, &wait, 0);
    wr_add(&mut w, c, &wait, 0);
    w.start_next(c, None);
    call_with(
        &mut w,
        c,
        INTERACT_WITH_OBJECT,
        &[O(c), O(chair), I(3), I(1), I(-1), I(1), I(0)],
    );
    let o = w.get(c).unwrap();
    assert!(o.current.is_none(), "the wait under way ended by the clear");
    assert_eq!(o.commands.iter().map(|q| q.kind).collect::<Vec<_>>(), [INTERACT]);
}

fn location(w: &World, v: &Value) -> Location {
    match v {
        Value::Engine(Engine { kind: LOCATION, id }) => match w.engine(*id) {
            Some(EngineData::Location(l)) => *l,
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

fn event(w: &World, v: &Value) -> EventData {
    match v {
        Value::Engine(Engine { id, .. }) => match w.engine(*id) {
            Some(EngineData::Event(e)) => e.clone(),
            other => panic!("{other:?}"),
        },
        other => panic!("{other:?}"),
    }
}

/// The locations' handlers (DAOLib dev/script_commands/locations.md).
#[test]
fn locations_as_the_exe_reads_them() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let keep = |w: &mut World, l: Location| Functions::new(w).keep_location(l);
    let at = |area: u32, facing: f32| Location {
        area,
        position: Vec3::new(1.0, 2.0, 0.0),
        facing,
        orientation: None,
    };
    // Valid only in an area: a creature's id is not one.
    let good = keep(&mut w, at(area, 0.0));
    let bad = keep(&mut w, at(c, 0.0));
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[good]), [I(1)]);
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[bad]), [I(0)]);
    // A facing reads back from -180 to 180, through the rounded vector (GetFacingFromLocation 0x0065B630).
    let turned = keep(&mut w, at(area, 270.0));
    let back = call(&mut w, c, GET_FACING_FROM_LOCATION, &[turned]);
    assert!(matches!(back[..], [F(f)] if (f + 90.0).abs() < 1e-3), "{back:?}");
    // SetLocation to a location whose area is not an area: placed, in the area it is in.
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(5.0, 5.0, 0.0));
    let moved = keep(
        &mut w,
        Location {
            facing: 90.0,
            ..at(c, 0.0)
        },
    );
    call(&mut w, c, SET_LOCATION, &[O(other), moved]);
    let o = w.get(other).unwrap();
    assert_eq!((o.area, o.position), (area, Vec3::new(1.0, 2.0, 0.0)));
    assert!((o.facing() - 90.0).abs() < 1e-3, "{}", o.facing());
}

/// `CCObject::SetLocation` (0x00696F90) for a creature moved to another area: `CCCreature::RemoveFromArea` (0x006B6E60) takes the
/// equipped items' effects off (`SetEquippedItemsEffectsActive(false)`, CALL at 0x006B6F44), the object's own effects are applied again
/// with the events off (`ApplyAllEffects`, CALL at 0x00697057), then the items' (CALL at 0x006B6DEC). A location in the area the creature is in
/// (`SETLOCATION` only sets its position) applies nothing.
#[test]
fn set_location_0x00696f90_applies_the_creatures_and_its_items_effects_again_in_another_area() {
    use crate::game::effects::TYPE_VISUAL_EFFECT;
    let mut w = World::default();
    let c = creature(&mut w);
    let here = w.get(c).unwrap().area;
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let item = w.add(ObjectType::Item, "i", "i", here, Vec3::ZERO);
    w.get_mut(c).unwrap().equipped.insert(3, item);
    for (holder, id) in [(c, 1), (item, 2)] {
        let mut vfx = crate::game::effects::EffectData {
            id,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: 3,
            creator: holder,
            script: crate::game::effects::Arguments {
                ints: vec![77],
                ..crate::game::effects::Arguments::default()
            },
            ..Default::default()
        };
        // Stopped, as a hide leaves it: only an apply makes it again.
        vfx.visual = crate::game::effects::Visual::None;
        w.get_mut(holder).unwrap().effects.push(vfx);
    }
    Functions::new(&mut w).set_location(c, here, Vec3::new(1.0, 1.0, 0.0), None);
    assert!(w.visuals.shown().is_empty(), "the same area");
    Functions::new(&mut w).set_location(c, there, Vec3::new(1.0, 1.0, 0.0), None);
    assert_eq!(w.visuals.shown(), [(c, 1, 77), (item, 2, 77)]);
    assert!(w.get(item).unwrap().effects[0].visual.is_made());
}

/// `CCObject::SetLocation` (0x00696F90) puts the object at the back of its team's list (`CCArea::AddObjectToTeam`, CALL
/// 0x0069703B) for a team other than -1, in the area it is in as well as another, with no test for the id already there:
/// placed again in its own area, it is listed twice. The script's SetLocation within the area does not reach it
/// (0x0065B41F).
#[test]
fn set_location_joins_the_team_again_at_the_back() {
    /// Fixture: a team id.
    const TEAM: i32 = 7;
    let mut w = World::default();
    let first = creature(&mut w);
    let here = w.get(first).unwrap().area;
    let second = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    let loner = w.add(ObjectType::Creature, "e", "e", here, Vec3::ZERO);
    for id in [first, second] {
        w.change_team(id, TEAM);
    }
    let team = |w: &World| {
        w.area_lists(here)
            .unwrap()
            .team(ObjectType::Creature.type_byte(), TEAM)
            .to_vec()
    };
    Functions::new(&mut w).set_location(first, here, Vec3::new(1.0, 1.0, 0.0), None);
    assert_eq!(team(&w), [first, second], "the script's move within the area");
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        first,
        here,
        Vec3::new(1.0, 1.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(team(&w), [first, second, first]);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        loner,
        here,
        Vec3::new(1.0, 1.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    assert!(
        w.area_lists(here)
            .unwrap()
            .team(ObjectType::Creature.type_byte(), -1)
            .is_empty(),
        "team -1 is no team"
    );
}

/// `CCObject::SetLocation` (0x00696F90) and `CCCreature::SetLocation` (0x006B6BC0) reached in the area the creature is in:
/// it is not taken out (0x00696FB0), but its effects are applied again (CALL 0x00697057) and its items' made active (CALL
/// 0x006B6DEC), and its ring placed again (0x006B6DE3). Mode 1 takes it out and puts it back (0x00696FB0): the controlled
/// creature leaves (EXIT) and is added with AddObject's flag 0, which queues no ENTER (0x0068C061). With no area given only
/// the removal is done (0x00696FC3): the position is not set.
#[test]
fn class_set_location_0x00696f90_applies_effects_whenever_an_area_is_given() {
    use crate::game::effects::TYPE_VISUAL_EFFECT;
    use crate::world::area_objects::{ENTER, EXIT};
    /// Fixture: the equipment slot the item is worn in.
    const SLOT: i32 = 3;
    /// Fixture: the creature's and the item's effect ids.
    const IDS: [i32; 2] = [1, 2];
    /// Fixture: the effects' duration type, a permanent one as the area test above has.
    const FIXTURE_DURATION_TYPE: i32 = 3;
    /// Fixture: the visual effects row both effects show.
    const ROW: i32 = 77;
    /// Fixture: where the first move puts it.
    const HERE: Vec3 = Vec3::new(1.0, 1.0, 0.0);
    /// Fixture: where the mode-1 move puts it.
    const THERE: Vec3 = Vec3::new(2.0, 2.0, 0.0);
    /// Fixture: where the move with no area would put it.
    const NOWHERE: Vec3 = Vec3::new(9.0, 9.0, 0.0);
    let mut w = World::default();
    let c = w.hero();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.put_in_area(c, here);
    let item = w.add(ObjectType::Item, "i", "i", here, Vec3::ZERO);
    w.get_mut(c).unwrap().equipped.insert(SLOT, item);
    for (holder, id) in [(c, IDS[0]), (item, IDS[1])] {
        let mut vfx = crate::game::effects::EffectData {
            id,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: FIXTURE_DURATION_TYPE,
            creator: holder,
            script: crate::game::effects::Arguments {
                ints: vec![ROW],
                ..crate::game::effects::Arguments::default()
            },
            ..Default::default()
        };
        vfx.visual = crate::game::effects::Visual::None;
        w.get_mut(holder).unwrap().effects.push(vfx);
    }
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        here,
        HERE,
        SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(w.visuals.shown(), [(c, IDS[0], ROW), (item, IDS[1], ROW)]);
    assert_eq!(w.located, [c]);
    assert!(!w.has_queued(EXIT), "not taken out");
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        here,
        THERE,
        SET_LOCATION_MODE_READD,
    );
    assert!(w.has_queued(EXIT) && !w.has_queued(ENTER));
    assert_eq!(w.get(c).unwrap().area, here);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        OBJECT_INVALID,
        NOWHERE,
        SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(w.get(c).unwrap().position, THERE);
}

/// The controlled creature (the hero) put in an area of its own, `here`, and a second area, `there`.
fn controlled_in_area(w: &mut World) -> (u32, u32, u32) {
    let c = w.hero();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    w.put_in_area(c, here);
    (c, here, there)
}

/// `CCObject::SetLocation` (0x00696F90) to another area: the object is taken out of the one it is in (slot 0xFC, the test at
/// 0x00696FAB), so the controlled creature's leaving queues EXIT (`CCArea::RemoveObject` 0x0068B050), and it is added to the
/// new one, its id written (+0x254, 0x00696FE8) and, mode 0, AddObject's flag 1 queues ENTER (0x0068C05C).
#[test]
fn set_location_0x00696f90_takes_the_object_out_of_another_area_and_adds_it() {
    let mut w = World::default();
    let (c, _, there) = controlled_in_area(&mut w);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        there,
        Vec3::new(1.0, 1.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    assert!(w.has_queued(crate::world::area_objects::EXIT));
    assert!(w.has_queued(crate::world::area_objects::ENTER));
    assert_eq!(w.get(c).unwrap().area, there);
}

/// `CCObject::SetLocation` (0x00696F90) with mode 0 into the area the object is in: it is not taken out (0x00696FB0 `JNZ`
/// past slot 0xFC) nor added again (0x00696FDC): no EXIT, no ENTER, and its place in the area's list kept.
#[test]
fn set_location_keeps_an_object_in_its_own_area_with_mode_0() {
    let mut w = World::default();
    let (c, here, _) = controlled_in_area(&mut w);
    let later = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        here,
        Vec3::new(1.0, 1.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    assert!(!w.has_queued(crate::world::area_objects::EXIT));
    assert!(!w.has_queued(crate::world::area_objects::ENTER));
    assert_eq!(w.get(c).unwrap().area, here);
    assert!(listed_at(&w, here, c) < listed_at(&w, here, later));
}

/// `CCObject::SetLocation` (0x00696F90) with mode 1 ([`SET_LOCATION_MODE_READD`], the `CMP EBP, 1` at 0x00696FAD): the object is
/// taken out of the very area it is put back in, the controlled creature's EXIT queued, and added with AddObject's flag
/// `mode != 1`, 0 (0x00696FE6..0x00696FF3), which queues no ENTER (0x0068C061).
#[test]
fn set_location_0x00696f90_mode_1_takes_the_object_out_of_its_own_area_with_no_enter() {
    let mut w = World::default();
    let (c, here, _) = controlled_in_area(&mut w);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        here,
        Vec3::new(1.0, 1.0, 0.0),
        SET_LOCATION_MODE_READD,
    );
    assert!(w.has_queued(crate::world::area_objects::EXIT));
    assert!(!w.has_queued(crate::world::area_objects::ENTER));
    assert_eq!(w.get(c).unwrap().area, here);
}

/// `CCObject::SetLocation` (0x00696F90): an object taken out is in no area (`CCObject::RemoveFromArea` 0x00697060 writes -1
/// to +0x254 at 0x00697079, `RemoveFromObjectLists` at 0x0068B07B), so `AddObject` puts it back at the end of the area's list
/// (`AddToObjectLists` 0x00682450): a mode-1 re-add in its own area puts it after an object that joined after it.
#[test]
fn set_location_mode_1_puts_the_object_at_the_end_of_its_areas_list() {
    let mut w = World::default();
    let (c, here, _) = controlled_in_area(&mut w);
    let later = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    assert!(listed_at(&w, here, c) < listed_at(&w, here, later));
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        here,
        Vec3::new(1.0, 1.0, 0.0),
        SET_LOCATION_MODE_READD,
    );
    assert!(listed_at(&w, here, c) > listed_at(&w, here, later));
}

/// `CCObject::SetLocation` (0x00696F90) with no area (`TEST EDI, EDI; JZ` at 0x00696FC5): only the removal is done, which leaves
/// the object in no area (+0x254 = -1, 0x00697079); its position is not set.
#[test]
fn set_location_0x00696f90_with_no_area_leaves_the_object_in_none() {
    let mut w = World::default();
    let (c, _, _) = controlled_in_area(&mut w);
    let before = w.get(c).unwrap().position;
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        OBJECT_INVALID,
        Vec3::new(9.0, 9.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    assert!(w.has_queued(crate::world::area_objects::EXIT));
    let o = w.get(c).unwrap();
    assert_eq!((o.area, o.position), (OBJECT_INVALID, before));
}

/// `CCObject::RemoveFromArea` (0x00697060), reached by SetLocation with no area: an object in no area (`CCObject::Area` null,
/// `JZ` at 0x0069706D) is left as it is: no EXIT for it, even the controlled creature, and still in no area.
#[test]
fn remove_from_area_0x00697060_leaves_an_object_in_no_area_as_it_is() {
    let mut w = World::default();
    let c = w.hero();
    w.put_in_area(c, OBJECT_INVALID);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        OBJECT_INVALID,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    assert!(!w.has_queued(crate::world::area_objects::EXIT));
    assert_eq!(w.get(c).unwrap().area, OBJECT_INVALID);
}

/// `CCObject::RemoveFromArea` (0x00697060): any object taken out of its area, a placeable as well as a creature, is in none
/// (+0x254 = -1, 0x00697079).
#[test]
fn remove_from_area_0x00697060_leaves_the_object_in_no_area() {
    let mut w = World::default();
    let (_, here, _) = controlled_in_area(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", here, Vec3::ZERO);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    for o in [p, d] {
        crate::game::commands::script_commands::set_location(
            &mut Functions::new(&mut w),
            o,
            OBJECT_INVALID,
            Vec3::ZERO,
            SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(w.get(o).unwrap().area, OBJECT_INVALID);
    }
}

/// `CCObject::RemoveFromArea` (0x00697060): the object is taken off its team in the area it leaves (`RemoveObjectFromTeam`
/// 0x00687A50 with +0x3C4, CALL at 0x00697083), so GetTeam in that area no longer lists it.
#[test]
fn remove_from_area_0x00697060_takes_the_object_off_its_team() {
    /// Fixture: a team id.
    const TEAM: i32 = 7;
    let mut w = World::default();
    let (c, here, _) = controlled_in_area(&mut w);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    w.change_team(d, TEAM);
    let team = |w: &mut World| call(w, c, crate::scripting::commands::names::GET_TEAM, &[I(TEAM)]);
    assert!(matches!(&team(&mut w)[..], [Value::Array(_, l)] if l.to_vec() == [O(d)]));
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        d,
        OBJECT_INVALID,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    assert!(matches!(&team(&mut w)[..], [Value::Array(_, l)] if l.is_empty()));
}

/// `CCObject::RemoveFromArea` (0x00697060): `CCArea::RemoveObject` (0x0068B050) takes the object off the area's lists
/// (`RemoveFromObjectLists`, CALL at 0x0068B07B), so put back it is at the end (`AddToObjectLists` 0x00682450), after an object
/// that joined while it was out.
#[test]
fn remove_from_area_0x00697060_puts_the_object_back_at_the_end_of_the_list() {
    let mut w = World::default();
    let (_, here, _) = controlled_in_area(&mut w);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        d,
        OBJECT_INVALID,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    let e = w.add(ObjectType::Creature, "e", "e", here, Vec3::ZERO);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        d,
        here,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    assert!(listed_at(&w, here, d) > listed_at(&w, here, e));
}

/// Where an object stands in its area's mobile list (+0x680), the order its creatures entered in.
fn listed_at(w: &World, area: u32, id: u32) -> Option<usize> {
    w.mobile_objects(area).iter().position(|&o| o == id)
}

/// `CCObject::RemoveFromArea` (0x00697060) -> `CCArea::RemoveObject` (0x0068B050): the area left is queued EXIT for the
/// controlled creature alone (its id compared at 0x0068B115); another creature taken out queues none.
#[test]
fn remove_from_area_0x00697060_queues_exit_for_the_controlled_creature_alone() {
    let mut w = World::default();
    let (c, here, _) = controlled_in_area(&mut w);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    let remove = |w: &mut World, o: u32| {
        crate::game::commands::script_commands::set_location(
            &mut Functions::new(w),
            o,
            OBJECT_INVALID,
            Vec3::ZERO,
            SET_LOCATION_MODE_MOVE,
        )
    };
    remove(&mut w, d);
    assert!(
        !w.has_queued(crate::world::area_objects::EXIT),
        "not the controlled creature"
    );
    remove(&mut w, c);
    assert!(w.has_queued(crate::world::area_objects::EXIT));
}

/// A creature in `creature`'s area with a PlayAnimation under way: a command that gives way to a hard clear alone
/// (`interruptible`, ClearCurrentCommand 0x0073C77F).
fn playing(w: &mut World) -> u32 {
    let c = creature(w);
    let play = call(w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    add(w, c, &play);
    w.start_next(c, None);
    assert!(w.get(c).unwrap().current.is_some());
    c
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): the creature's barks end, `CAmbientDialogManager::Clear(id, 0, 1)` with the
/// voice's fade cut (CALL 0x006B6E81); `Clear` of the same creature already asked is the same request.
#[test]
fn remove_from_area_0x006b6e60_ends_the_creatures_barks() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), c);
    assert_eq!(w.bark_clears, [crate::conversation::ambient::BarkClear::of(c, true)]);
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), c);
    assert_eq!(w.bark_clears, [crate::conversation::ambient::BarkClear::of(c, true)]);
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): the creature's movement path is cleared (`MovementPath::Clear` on its
/// `Movement`, CALL 0x006B6E93), whether or not it is in an area.
#[test]
fn remove_from_area_0x006b6e60_clears_the_movement_path() {
    let mut w = World::default();
    let c = creature(&mut w);
    let d = w.add(ObjectType::Creature, "d", "d", OBJECT_INVALID, Vec3::ZERO);
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), c);
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), d);
    assert_eq!(w.path_clears, [c, d]);
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): a creature in an area (slot 0xA0 non-null, `JZ` at 0x006B6EA6) has its commands
/// cleared hard (`ForScript_ClearAllCommands(1, 0)`, CALL 0x006B6EB6): even a PlayAnimation under way, which a soft clear leaves,
/// ends as cleared. The answer is whether one was.
#[test]
fn remove_from_area_0x006b6e60_clears_the_commands_hard_in_an_area() {
    let mut w = World::default();
    let c = playing(&mut w);
    assert!(crate::game::commands::script_commands::remove_from_area(
        &mut Functions::new(&mut w),
        c
    ));
    assert!(w.get(c).unwrap().current.is_none());
    w.advance_step();
    assert_eq!(completions(&mut w).iter().map(|e| e.1).collect::<Vec<_>>(), [CLEARED]);
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): a creature in no area (`GetArea` null, `JZ` at 0x006B6EA6 past the clear) keeps its
/// commands, and the answer is that none was cleared.
#[test]
fn remove_from_area_0x006b6e60_keeps_the_commands_of_a_creature_in_no_area() {
    let mut w = World::default();
    let c = playing(&mut w);
    w.put_in_area(c, OBJECT_INVALID);
    assert!(!crate::game::commands::script_commands::remove_from_area(
        &mut Functions::new(&mut w),
        c
    ));
    assert!(w.get(c).unwrap().current.is_some());
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): `ReattachAreasOfEffect` with the area -1 (CALL 0x006B6ED2) finds no area, so the
/// creature's regions are set to none: EXIT is queued to each it was in (0x006AE100), and it is listed in none.
#[test]
fn remove_from_area_0x006b6e60_leaves_every_region_with_exit() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let region = w.add(ObjectType::AreaOfEffect, "r", "r", area, Vec3::ZERO);
    w.get_mut(region).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
        shape: b'S',
        radius: 3.0,
        ..crate::game::combat::aoe::AoeData::default()
    });
    w.get_mut(c).unwrap().creature.regions = vec![region];
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), c);
    assert!(w.get(c).unwrap().creature.regions.is_empty());
    let exits: Vec<_> = crate::test_support::events(&mut w)
        .into_iter()
        .filter(|e| e.1 == crate::world::area_objects::EXIT)
        .map(|e| (e.0, e.2))
        .collect();
    assert_eq!(exits, [(region, region)]);
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): each area of effect the creature holds (+0xB9C) is taken out of its area (slot
/// 0xFC, CALL EAX at 0x006B6F32: `CCAreaOfEffectObject::RemoveFromArea` 0x007E5670), which sends EXIT to the creatures listed
/// in it and inside: they are listed in it no longer. An area of effect another creature holds is left alone.
#[test]
fn remove_from_area_0x006b6e60_takes_its_areas_of_effect_out_of_the_area() {
    let mut w = World::default();
    let owner = creature(&mut w);
    let area = w.get(owner).unwrap().area;
    w.get_mut(owner).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::new(-10.0, 0.0, 0.0));
    let inside = w.add(ObjectType::Creature, "i", "i", area, Vec3::new(1.0, 0.0, 0.0));
    let aoe_of = |w: &mut World, holder: u32| {
        let aoe = w.add(ObjectType::AreaOfEffect, "", "", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
            shape: b'S',
            radius: 3.0,
            owner: holder,
            ..crate::game::combat::aoe::AoeData::default()
        });
        aoe
    };
    let held = aoe_of(&mut w, owner);
    let others = aoe_of(&mut w, other);
    crate::game::combat::aoe::enter_regions(&mut w, inside, vec![held, others]);
    assert_eq!(w.get(inside).unwrap().creature.regions, [held, others]);
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), owner);
    assert_eq!(w.get(inside).unwrap().creature.regions, [others]);
}

/// `CCCreature::RemoveFromArea` (0x006B6E60), reached by `CCObject::SetLocation` (0x00696FB4): the equipped items' effects are
/// switched off (`SetEquippedItemsEffectsActive(false)`, CALL 0x006B6F44: each item's `RemoveAllEffects`, the effect kept and
/// its visual's picture stopped), for a creature in an area and one in none alike. `CCCreature::SetLocation` then switches them
/// on again whatever the area (`SetEquippedItemsEffectsActive(true)`, CALL 0x006B6DEC, past `CCObject::SetLocation`), so the
/// visual is made again.
#[test]
fn remove_from_area_0x006b6e60_switches_off_the_equipped_items_effects() {
    use crate::game::effects::TYPE_VISUAL_EFFECT;
    /// Fixture: the equipment slot the item is worn in.
    const SLOT: i32 = 3;
    for in_area in [true, false] {
        let mut w = World::default();
        let c = creature(&mut w);
        if !in_area {
            w.put_in_area(c, OBJECT_INVALID);
        }
        let item = w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        w.get_mut(c).unwrap().equipped.insert(SLOT, item);
        w.get_mut(item).unwrap().effects.push(crate::game::effects::EffectData {
            id: 1,
            kind: TYPE_VISUAL_EFFECT,
            duration_type: 3,
            creator: item, // Its visual made (`ApplyVisualEffect` 0x007A00A0 wrote the row into engine int 2): +0x74 not -1.
            engine: crate::game::effects::Arguments {
                ints: vec![0, 0, 77],
                ..Default::default()
            },
            visual: crate::game::effects::Visual::Made,
            script: crate::game::effects::Arguments {
                ints: vec![77],
                ..crate::game::effects::Arguments::default()
            },
            ..Default::default()
        });
        crate::game::commands::script_commands::set_location(
            &mut Functions::new(&mut w),
            c,
            OBJECT_INVALID,
            Vec3::ZERO,
            SET_LOCATION_MODE_MOVE,
        );
        // `RemoveAllEffects` (0x007A1710) sets the keep byte, so the stop is immediate (`RemoveVisualEffect` 0x007A0169).
        assert_eq!(
            w.visuals.stops(),
            [(item, 1, true)],
            "switched off, in an area: {in_area}"
        );
        let effects = &w.get(item).unwrap().effects;
        assert_eq!(effects.len(), 1, "kept, in an area: {in_area}");
        assert!(effects[0].visual.is_made(), "switched on again, in an area: {in_area}");
    }
}

/// `CCCreature::RemoveFromArea` (0x006B6E60) ends in `CCObject::RemoveFromArea` (CALL 0x006B6F4B): the controlled creature's EXIT
/// is queued to the area and it is left in no area. Its commands are cleared before that, while it is still in the area
/// (0x006B6EA6 before 0x006B6F4B).
#[test]
fn remove_from_area_0x006b6e60_clears_the_commands_before_leaving_the_area() {
    let mut w = World::default();
    let (c, _, _) = controlled_in_area(&mut w);
    let play = call(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(640), I(1), I(0), I(1)]).remove(0);
    add(&mut w, c, &play);
    w.start_next(c, None);
    assert!(w.get(c).unwrap().current.is_some());
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        OBJECT_INVALID,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    let o = w.get(c).unwrap();
    assert!(o.current.is_none(), "cleared while it was in the area");
    assert_eq!(o.area, OBJECT_INVALID);
    assert!(w.has_queued(crate::world::area_objects::EXIT));
}

/// `CCCreature::RemoveFromArea` (0x006B6E60): its last step resets the creature's root motion (`ResetRootMotion` 0x006A2150, CALL
/// 0x006B6F52), asked of the host.
#[test]
fn remove_from_area_0x006b6e60_resets_the_root_motion() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::commands::script_commands::remove_from_area(&mut Functions::new(&mut w), c);
    assert_eq!(
        w.sync_requests,
        [crate::animation::sync_align::SyncRequest::ResetRootMotion(c)]
    );
}

/// `CCObject::SetLocation` (0x00696F90) with an area: the position is set (`SetPosition(position, 1)`, 0x00696FD4), whether the
/// object was taken out or not.
#[test]
fn set_location_0x00696f90_sets_the_position_whenever_an_area_is_given() {
    let mut w = World::default();
    let (c, here, there) = controlled_in_area(&mut w);
    for (area, at) in [(here, Vec3::new(1.0, 2.0, 0.0)), (there, Vec3::new(3.0, 4.0, 0.0))] {
        crate::game::commands::script_commands::set_location(
            &mut Functions::new(&mut w),
            c,
            area,
            at,
            SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(w.get(c).unwrap().position, at);
    }
}

/// `CCObject::SetLocation` (0x00696F90): an object taken out and added that is active (slot 0x6C, 0x0069700F) and visible
/// (+0x1AC, 0x00697015) is put in the new area's scene at once (slot 0x104 with the area's scene, 0x0069702F); a hidden one is
/// not.
#[test]
fn set_location_0x00696f90_puts_an_active_visible_object_in_the_new_areas_scene() {
    let mut w = World::default();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let shown = w.add(ObjectType::Creature, "c", "c", here, Vec3::ZERO);
    let hidden = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    crate::world::objects::scene::set_visible(&mut w, shown, true, 0.0, 0.0);
    crate::world::objects::scene::set_visible(&mut w, hidden, false, 0.0, 0.0);
    for c in [shown, hidden] {
        w.get_mut(c).unwrap().active = true;
        crate::game::commands::script_commands::set_location(
            &mut Functions::new(&mut w),
            c,
            there,
            Vec3::new(1.0, 1.0, 0.0),
            SET_LOCATION_MODE_MOVE,
        );
    }
    assert!(w.scene_creatures.of(there).contains(&shown));
    assert!(!w.scene_creatures.of(there).contains(&hidden));
}

/// `CCObject::SetLocation` (0x00696F90) with mode 0 in the area the creature is in: the forced `SetPosition` (CALL 0x00696FD4)
/// runs its OnPositionChanged (0x006955A7), which refreshes the creature's regions at the new place
/// (`RefreshTriggerMembership`, CALL 0x006B610A): it is listed in the trigger it now stands in.
#[test]
fn set_location_0x00696f90_refreshes_the_regions_of_a_creature_moved_within_its_area() {
    use crate::math::Vec2;
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, false);
    let here = w.get(c).unwrap().area;
    let trigger = w.add(ObjectType::Trigger, "t", "t", here, Vec3::new(5.0, 0.0, 0.0));
    w.triggers = vec![(
        trigger,
        vec![
            Vec2::new(4.0, -1.0),
            Vec2::new(6.0, -1.0),
            Vec2::new(6.0, 1.0),
            Vec2::new(4.0, 1.0),
        ],
    )];
    assert!(!crate::game::combat::aoe::listed(&w, c, trigger));
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        c,
        here,
        Vec3::new(5.0, 0.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    assert!(crate::game::combat::aoe::listed(&w, c, trigger));
}

/// `CCObject::SetLocation` (0x00696F90): `MoveLinkedObjects` (0x006969F0, CALL at 0x00697AE3) walks a list that only a
/// creature's `AttachToObject` (0x007E64D0, through the creature cast at 0x007E657F) fills: a placeable's area of effect
/// stays where it was as the placeable goes to another area.
#[test]
fn set_location_0x00696f90_leaves_a_placeables_area_of_effect_where_it_was() {
    let mut w = World::default();
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let plate = w.add(ObjectType::Placeable, "p", "p", here, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "", "", here, Vec3::ZERO);
    w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
        owner: plate,
        ..Default::default()
    });
    let at = Vec3::new(10.0, 2.0, 0.0);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        plate,
        there,
        at,
        SET_LOCATION_MODE_MOVE,
    );
    assert_eq!(w.get(plate).unwrap().area, there);
    assert_eq!(w.get(plate).unwrap().position, at);
    assert_eq!(w.get(aoe).unwrap().position, Vec3::ZERO);
}

/// `CCObject::SetLocation` (0x00696F90) with an area runs the object's UpdateAILevel (slot 0x154, CALL at 0x0069704A): a
/// creature holding no level, put in the controlled creature's area, holds one.
#[test]
fn set_location_0x00696f90_works_out_the_ai_level_of_a_creature_placed() {
    let mut w = World::default();
    let (_, here, there) = controlled_in_area(&mut w);
    let d = w.add(ObjectType::Creature, "d", "d", there, Vec3::ZERO);
    crate::ai::ai_level::clear_ai_level(&mut w, d);
    assert_eq!(crate::ai::ai_level::ai_level(&w, d), -1);
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(&mut w),
        d,
        here,
        Vec3::ZERO,
        SET_LOCATION_MODE_MOVE,
    );
    assert!(crate::ai::ai_level::ai_level(&w, d) >= 0);
}

/// The orientation as a vector (locations.md): a default location's is empty (invalid at the origin, a facing of -90), a
/// set one is normalized with its z kept, SetLocationFacing drops the z.
#[test]
fn a_locations_orientation_is_a_vector() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let empty = Functions::new(&mut w).keep_location(Location::empty());
    assert_eq!(
        call(&mut w, c, GET_ORIENTATION_FROM_LOCATION, std::slice::from_ref(&empty)),
        [F(0.0), F(0.0), F(0.0)]
    );
    assert_eq!(
        call(&mut w, c, GET_FACING_FROM_LOCATION, std::slice::from_ref(&empty)),
        [F(exe_degrees(-std::f32::consts::FRAC_PI_2))]
    );
    // At the origin in a real area, the empty orientation makes it invalid; any orientation makes it valid.
    let set = call(&mut w, c, SET_LOCATION_AREA, &[empty, O(area)]);
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[set[0].clone()]), [I(0)]);
    let ops = vec![
        crate::scripting::machine::Op::Const(F(0.0)),
        crate::scripting::machine::Op::Const(F(3.0)),
        crate::scripting::machine::Op::Const(F(4.0)),
        crate::scripting::machine::Op::Const(set[0].clone()),
        crate::scripting::machine::Op::Action {
            command: SET_LOCATION_ORIENTATION,
            args: 2,
        },
        crate::scripting::machine::Op::Retn,
    ];
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
    let mut machine = crate::scripting::machine::Machine::default();
    machine.caller = c;
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    let up = machine.stack().to_vec();
    assert_eq!(
        call(&mut w, c, GET_ORIENTATION_FROM_LOCATION, &[up[0].clone()]),
        [F(0.0), F(0.6), F(0.8)]
    );
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[up[0].clone()]), [I(1)]);
    let flat = call(&mut w, c, SET_LOCATION_FACING, &[up[0].clone(), F(0.0)]);
    let v = call(&mut w, c, GET_ORIENTATION_FROM_LOCATION, &[flat[0].clone()]);
    // Script facing 0 is (-sin 0, -cos 0, 0): south, with no z.
    assert!(matches!(v[..], [F(x), F(y), F(z)] if x.abs() < 1e-5 && (y + 1.0).abs() < 1e-5 && z == 0.0));
}

/// GetFacing and SetFacing (posorient.md): the script facing is 180 minus the engine angle the object keeps, only
/// for bMirrorYAxis exactly 1; Location and GetFacingFromLocation map the same way.
#[test]
fn script_facing_is_180_minus_the_engine_angle() {
    let mut w = World::default();
    let c = creature(&mut w);
    // SetFacing(c, 0.0): south, the engine angle 180 (orientation (0, -1)).
    call(&mut w, c, SET_FACING, &[O(c), F(0.0), I(1)]);
    assert!((w.get(c).unwrap().facing().abs() - 180.0).abs() < 1e-3);
    let back = call(&mut w, c, GET_FACING, &[O(c), I(1)]);
    assert!(matches!(back[..], [Value::Float(b)] if b.abs() < 1e-3), "{back:?}");
    // A round trip, and GetFacing's range.
    for a in [-170.0_f32, -90.0, 30.0, 90.0, 179.0] {
        call(&mut w, c, SET_FACING, &[O(c), F(a), I(1)]);
        let back = call(&mut w, c, GET_FACING, &[O(c), I(1)]);
        assert!(
            matches!(back[..], [Value::Float(b)] if (b - a).abs() < 1e-3),
            "{a}: {back:?}"
        );
    }
    // West (90) is the engine angle 90; east (270, read as -90) is -90.
    call(&mut w, c, SET_FACING, &[O(c), F(270.0), I(1)]);
    assert!((w.get(c).unwrap().facing() + 90.0).abs() < 1e-3);
    // bMirrorYAxis 0, 2 and -1 are the engine angle both ways: only exactly 1 mirrors.
    for mirror in [0, 2, -1] {
        call(&mut w, c, SET_FACING, &[O(c), F(30.0), I(mirror)]);
        assert!((w.get(c).unwrap().facing() - 30.0).abs() < 1e-3, "mirror {mirror}");
        let back = call(&mut w, c, GET_FACING, &[O(c), I(mirror)]);
        assert!(
            matches!(back[..], [Value::Float(b)] if (b - 30.0).abs() < 1e-3),
            "{back:?}"
        );
    }
    let back = call(&mut w, c, GET_FACING, &[O(c), I(1)]);
    assert!(
        matches!(back[..], [Value::Float(b)] if (b - 150.0).abs() < 1e-3),
        "{back:?}"
    );
    // An id not found gives -1.0.
    assert_eq!(call(&mut w, c, GET_FACING, &[O(9999), I(1)]), [F(-1.0)]);
    // GetFacingFromLocation reads the script facing back from the engine angle a location keeps.
    let area = w.get(c).unwrap().area;
    let l = Functions::new(&mut w).keep_location(Location {
        area,
        position: Vec3::new(1.0, 2.0, 0.0),
        facing: 180.0,
        orientation: None,
    });
    let back = call(&mut w, c, GET_FACING_FROM_LOCATION, &[l]);
    assert!(matches!(back[..], [F(f)] if f.abs() < 1e-3), "{back:?}");
}

/// GetEventLocation and SetEventLocation keep a position alone, the area the creator's;
/// GetEventResource answers a name that is a resource's alone; SetEventScript cuts at the first
/// `.` (events.md).
#[test]
fn events_locations_resources_and_scripts() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let l = Functions::new(&mut w).keep_location(Location {
        area: elsewhere,
        position: Vec3::new(3.0, 4.0, 5.0),
        facing: 45.0,
        orientation: None,
    });
    let mut e = EventData::new(1001);
    e.creator = c;
    let ev = Functions::new(&mut w).event_value(e);
    let ev = call(&mut w, c, SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev.clone(), I(0)]).remove(0);
    let got = location(&w, &got);
    assert_eq!(
        (got.area, got.position, got.facing),
        (area, Vec3::new(3.0, 4.0, 5.0), -90.0)
    );
    // With a creator that is not there, area 0.
    let mut orphan = event(&w, &ev);
    orphan.creator = OBJECT_INVALID;
    let orphan = Functions::new(&mut w).event_value(orphan);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[orphan, I(0)]).remove(0);
    assert_eq!(location(&w, &got).area, 0);
    // Resources: stored as given, read back checked.
    let mut ev = ev;
    for (i, name) in ["rules_core.ncs", "rules_core", "a.b.c.ncsx", "x.utc"]
        .iter()
        .enumerate()
    {
        ev = call(
            &mut w,
            c,
            SET_EVENT_RESOURCE,
            &[ev, I(i as i32), Value::Resource((*name).into())],
        )
        .remove(0);
    }
    let read = |w: &mut World, ev: &Value, i: i32| call(w, c, GET_EVENT_RESOURCE, &[ev.clone(), I(i)]);
    assert_eq!(read(&mut w, &ev, 0), [Value::Resource("rules_core.ncs".into())]);
    assert_eq!(read(&mut w, &ev, 1), [Value::Resource("".into())]);
    assert_eq!(read(&mut w, &ev, 2), [Value::Resource("".into())]);
    assert_eq!(read(&mut w, &ev, 3), [Value::Resource("x.utc".into())]);
    assert_eq!(event(&w, &ev).resources[1], "rules_core");
    // Index -1 (0x0069CF90): the resize to index + 1 wraps to 0, so every resource goes and the name is not kept.
    let cleared = call(
        &mut w,
        c,
        SET_EVENT_RESOURCE,
        &[ev.clone(), I(-1), Value::Resource("x.utc".into())],
    )
    .remove(0);
    assert!(event(&w, &cleared).resources.is_empty());
    // Any other negative index changes nothing.
    let kept = call(
        &mut w,
        c,
        SET_EVENT_RESOURCE,
        &[ev.clone(), I(-2), Value::Resource("y.utc".into())],
    )
    .remove(0);
    assert_eq!(event(&w, &kept).resources.len(), 4);
    // SetEventScript.
    call(
        &mut w,
        c,
        SET_EVENT_SCRIPT,
        &[O(c), Value::Resource("creature_core.ncs".into())],
    );
    assert_eq!(w.get(c).unwrap().script, "creature_core");
    call(&mut w, c, SET_EVENT_SCRIPT, &[O(c), Value::Resource("a.b".into())]);
    assert_eq!(w.get(c).unwrap().script, "a");
}

/// SetEventLocation (0x006585F0) of `position` at `index` on the event `ev`, through `CDataArrays::SetVector` 0x00A5A9B0:
/// the event it answers.
fn set_event_vector(w: &mut World, c: u32, ev: Value, index: i32, position: Vec3) -> Value {
    let area = w.get(c).unwrap().area;
    let l = Functions::new(w).keep_location(Location {
        area,
        position,
        facing: 0.0,
        orientation: None,
    });
    call(w, c, SET_EVENT_LOCATION, &[ev, I(index), l]).remove(0)
}

/// The positions an event keeps, in order.
fn event_vectors(w: &World, ev: &Value) -> Vec<Vec3> {
    event(w, ev).locations.iter().map(|l| l.position).collect()
}

/// An event with no vectors yet, its creator `c`.
fn vectorless_event(w: &mut World, c: u32) -> Value {
    let mut e = EventData::new(1001);
    e.creator = c;
    Functions::new(w).event_value(e)
}

/// SetVector on an object with no vector array makes one and stores into it (0x00A5A9DD-0x00A5AA12).
#[test]
fn set_vector_makes_the_array_on_the_first_set() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ev = vectorless_event(&mut w, c);
    assert!(event_vectors(&w, &ev).is_empty());
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(event_vectors(&w, &ev), [Vec3::new(1.0, 2.0, 3.0)]);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev, I(0)]).remove(0);
    assert_eq!(location(&w, &got).position, Vec3::new(1.0, 2.0, 3.0));
}

/// GetEventLocation (0x00658470): the position is the event's vector at the index (`GetVector` 0x00A59F10 at 0x00658503,
/// copied at 0x00658561), each index its own.
#[test]
fn get_event_location_0x00658470_reads_the_vector_at_the_index() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ev = vectorless_event(&mut w, c);
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let ev = set_event_vector(&mut w, c, ev, 1, Vec3::new(4.0, 5.0, 6.0));
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev.clone(), I(1)]).remove(0);
    assert_eq!(location(&w, &got).position, Vec3::new(4.0, 5.0, 6.0));
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev, I(0)]).remove(0);
    assert_eq!(location(&w, &got).position, Vec3::new(1.0, 2.0, 3.0));
}

/// GetEventLocation (0x00658470): with no vector array (`JZ` at 0x006584F5) or an index at or past the count (`JLE` at
/// 0x00658500) the position is (0, 0, 0), stored first (0x006584DE), and a location is pushed all the same.
#[test]
fn get_event_location_0x00658470_answers_the_origin_past_the_vectors() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let ev = vectorless_event(&mut w, c);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev.clone(), I(0)]);
    assert_eq!(got.len(), 1, "a location is pushed: {got:?}");
    let l = location(&w, &got[0]);
    assert_eq!((l.position, l.area), (Vec3::ZERO, area));
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    for index in [1, 2] {
        let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev.clone(), I(index)]).remove(0);
        assert_eq!(location(&w, &got).position, Vec3::ZERO, "index {index}");
    }
}

/// GetEventLocation (0x00658470): the area is the creator's stored area (+0x254, 0x00658529) at the time of the call, not
/// the area of the location SetEventLocation was given.
#[test]
fn get_event_location_0x00658470_takes_the_creators_area_now() {
    let mut w = World::default();
    let c = creature(&mut w);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let ev = vectorless_event(&mut w, c);
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    w.put_in_area(c, elsewhere);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev, I(0)]).remove(0);
    assert_eq!(location(&w, &got).area, elsewhere);
}

/// GetEventLocation (0x00658470): a creator `GetObjectById` (0x005D5BE0 at 0x00658520) does not find, one not there or
/// the module, an area or the party, gives area 0 (EDI cleared at 0x0065851E), not OBJECT_INVALID.
#[test]
fn get_event_location_0x00658470_gives_area_0_for_a_creator_not_an_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for creator in [OBJECT_INVALID, 0x0012_3456, w.module(), area, w.party()] {
        let ev = vectorless_event(&mut w, creator);
        let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev, I(0)]).remove(0);
        assert_eq!(location(&w, &got).area, 0, "creator {creator:#x}");
    }
}

/// GetEventLocation (0x00658470): the orientation is the empty one, (0, 0, 0) (0x00658577), so IsLocationValid
/// (0x0065AE20) rejects an event location at the origin and takes one at a stored vector in the creator's area.
#[test]
fn get_event_location_0x00658470_keeps_the_empty_orientation() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ev = vectorless_event(&mut w, c);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev.clone(), I(0)]).remove(0);
    assert_eq!(location(&w, &got).orientation, Some(Vec3::ZERO));
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[got]), [I(0)]);
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev, I(0)]).remove(0);
    assert_eq!(location(&w, &got).orientation, Some(Vec3::ZERO));
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[got]), [I(1)]);
}

/// An index inside the array replaces the vector there alone, the size kept (0x00A5AA1F JC, the store at 0x00A5AA3C).
#[test]
fn set_vector_replaces_inside_the_array() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ev = vectorless_event(&mut w, c);
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 1.0, 1.0));
    let ev = set_event_vector(&mut w, c, ev, 1, Vec3::new(2.0, 2.0, 2.0));
    let ev = set_event_vector(&mut w, c, ev, 2, Vec3::new(3.0, 3.0, 3.0));
    let ev = set_event_vector(&mut w, c, ev, 1, Vec3::new(9.0, 8.0, 7.0));
    assert_eq!(
        event_vectors(&w, &ev),
        [
            Vec3::new(1.0, 1.0, 1.0),
            Vec3::new(9.0, 8.0, 7.0),
            Vec3::new(3.0, 3.0, 3.0)
        ]
    );
}

/// RegisterEventListener (0x00658DB0) of `listener` on `target` for the type `kind`: what the call leaves on the stack.
fn register(w: &mut World, caller: u32, target: u32, listener: u32, kind: i32) -> Vec<Value> {
    call(
        w,
        caller,
        crate::scripting::commands::names::REGISTER_EVENT_LISTENER,
        &[O(target), O(listener), I(kind)],
    )
}

/// RegisterEventListener (0x00658DB0): popped as target, listener, type (0x00658DBE, 0x00658DDD, 0x00658DF0), the
/// listener is put on the target's list for that type (`CCObject::RegisterEventListener` 0x0069B270), nothing pushed.
#[test]
fn register_event_listener_0x00658db0_puts_the_listener_on_the_target() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let listener = w.add(ObjectType::Placeable, "l", "l", area, Vec3::ZERO);
    assert_eq!(register(&mut w, c, c, listener, 14), []);
    assert_eq!(w.listeners_of(c, 14), [listener]);
    assert!(
        w.listeners_of(listener, 14).is_empty(),
        "the target is the first object"
    );
    assert!(w.listeners_of(c, 13).is_empty());
}

/// RegisterEventListener (0x00658DB0): EVENT_TYPE_LISTENER is never registered (`JZ` at 0x00658DFF).
#[test]
fn register_event_listener_0x00658db0_ignores_the_listener_type() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let listener = w.add(ObjectType::Placeable, "l", "l", area, Vec3::ZERO);
    register(&mut w, c, c, listener, crate::scripting::events::LISTENER);
    assert!(w.listeners_of(c, crate::scripting::events::LISTENER).is_empty());
}

/// RegisterEventListener (0x00658DB0): a type of 105 or more is ignored (signed `JGE` at 0x00658E08), 104 taken, and a
/// negative type passes the signed test.
#[test]
fn register_event_listener_0x00658db0_takes_only_types_below_105() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let listener = w.add(ObjectType::Placeable, "l", "l", area, Vec3::ZERO);
    for kind in [105, 1000] {
        register(&mut w, c, c, listener, kind);
        assert!(w.listeners_of(c, kind).is_empty(), "type {kind}");
    }
    for kind in [104, -1] {
        register(&mut w, c, c, listener, kind);
        assert_eq!(w.listeners_of(c, kind), [listener], "type {kind}");
    }
}

/// RegisterEventListener (0x00658DB0): an area (type byte 4, `CCArea::RegisterEventListener` 0x00682930) and the module
/// (type byte 3, 0x00601D00) take listeners too.
#[test]
fn register_event_listener_0x00658db0_registers_on_an_area_and_the_module() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    register(&mut w, c, area, c, 14);
    register(&mut w, c, module, c, 14);
    assert_eq!(w.listeners_of(area, 14), [c]);
    assert_eq!(w.listeners_of(module, 14), [c]);
}

/// RegisterEventListener (0x00658DB0): the party, a world map and a pin are neither a CCObject nor an area or the
/// module (`JNZ` at 0x00658E81): nothing is registered, and the command succeeds.
#[test]
fn register_event_listener_0x00658db0_registers_nothing_on_the_party_a_map_or_a_pin() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let party = w.party();
    let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
    for target in [party, map, pin] {
        assert_eq!(register(&mut w, c, target, c, 14), []);
        assert!(w.listeners_of(target, 14).is_empty(), "{target:#x}");
    }
}

/// RegisterEventListener (0x00658DB0): a target id `GetGameObjectById` (0x005D5840 at 0x00658E1A) does not find stops
/// at the `JZ` at 0x00658E23: nothing is registered, and the command succeeds.
#[test]
fn register_event_listener_0x00658db0_registers_nothing_on_an_id_not_found() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(register(&mut w, c, 0x0012_3456, c, 14), []);
    assert!(w.listeners_of(0x0012_3456, 14).is_empty());
}

/// RegisterEventListener (0x00658DB0): the listener is not looked up (an id of no object is registered as given), and
/// registering twice appends twice.
#[test]
fn register_event_listener_0x00658db0_neither_checks_nor_dedups_the_listener() {
    let mut w = World::default();
    let c = creature(&mut w);
    register(&mut w, c, c, 0x0012_3456, 14);
    assert_eq!(w.listeners_of(c, 14), [0x0012_3456]);
    register(&mut w, c, c, 0x0012_3456, 14);
    assert_eq!(w.listeners_of(c, 14), [0x0012_3456, 0x0012_3456]);
}

/// EnableEvent (0x00658CC0) of the type `kind` on `object` with `enable` as bEnable: what the call leaves on the stack.
fn enable_event(w: &mut World, caller: u32, object: u32, enable: i32, kind: i32) -> Vec<Value> {
    call(
        w,
        caller,
        crate::scripting::commands::names::ENABLEV_EVENT,
        &[O(object), I(enable), I(kind)],
    )
}

/// EnableEvent (0x00658CC0): bEnable 0 puts the type in the object's switched-off set (`CCObject::SetEventEnabled`
/// 0x00698C00, the insert 0x00600E40), which the delivery gate (`IsEventEnabled` 0x00698490) then holds back.
#[test]
fn enable_event_0x00658cc0_switches_a_type_off_with_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(enable_event(&mut w, c, c, 0, 14), []);
    assert!(crate::scripting::events::gated(&w, c, 14));
    assert_eq!(w.get(c).unwrap().disabled_events.len(), 1);
}

/// EnableEvent (0x00658CC0): any bEnable but 0 takes the type out of the set (0x006010C0): 1, 2 and -1 alike; switched
/// off twice, one switch on enables it.
#[test]
fn enable_event_0x00658cc0_switches_a_type_on_with_any_nonzero() {
    let mut w = World::default();
    let c = creature(&mut w);
    for on in [1, 2, -1] {
        enable_event(&mut w, c, c, 0, 14);
        enable_event(&mut w, c, c, 0, 14);
        enable_event(&mut w, c, c, on, 14);
        assert!(!crate::scripting::events::gated(&w, c, 14), "bEnable {on}");
    }
}

/// EnableEvent (0x00658CC0): the object is popped first, then bEnable, then the type (0x00658CCE, 0x00658CEC,
/// 0x00658D00), and the setter is handed (type, bEnable): a type of 0 with bEnable 7 switches nothing off, while a type of
/// 7 with bEnable 0 switches 7 off.
#[test]
fn enable_event_0x00658cc0_pops_the_flag_before_the_type() {
    let mut w = World::default();
    let c = creature(&mut w);
    enable_event(&mut w, c, c, 7, 0);
    assert!(w.get(c).unwrap().disabled_events.is_empty());
    enable_event(&mut w, c, c, 0, 7);
    assert!(crate::scripting::events::gated(&w, c, 7));
    assert!(!crate::scripting::events::gated(&w, c, 0));
}

/// EnableEvent (0x00658CC0): an area (type byte 4, 0x00681750) and the module (type byte 3, `CCModule::SetEventEnabled`
/// 0x00601610, the set `IsEventEnabled` 0x005FFE90 tests) switch a type off and on the same way.
#[test]
fn enable_event_0x00658cc0_switches_an_areas_and_the_modules_set() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    for o in [area, module] {
        enable_event(&mut w, c, o, 0, 1001);
        assert!(crate::scripting::events::gated(&w, o, 1001), "{o:#x} switched off");
        enable_event(&mut w, c, o, 1, 1001);
        assert!(!crate::scripting::events::gated(&w, o, 1001), "{o:#x} switched on");
    }
}

/// EnableEvent (0x00658CC0): the party, a world map and a pin are neither a CCObject nor an area or the module (`JNZ`
/// at 0x00658D7C), so nothing is switched and the command succeeds.
#[test]
fn enable_event_0x00658cc0_changes_nothing_on_the_party_a_map_or_a_pin() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let party = w.party();
    let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
    for o in [party, map, pin] {
        assert_eq!(enable_event(&mut w, c, o, 0, 14), []);
        assert!(!crate::scripting::events::gated(&w, o, 14), "{o:#x}");
        assert!(w.get(o).unwrap().disabled_events.is_empty(), "{o:#x}");
    }
}

/// EnableEvent (0x00658CC0): an id `GetGameObjectById` (0x005D5840) does not find (`JZ` at 0x00658D1E) changes nothing,
/// on it or on the caller, and the command succeeds.
#[test]
fn enable_event_0x00658cc0_changes_nothing_for_an_id_not_found() {
    let mut w = World::default();
    let c = creature(&mut w);
    let missing = 0x0012_3456;
    assert!(w.get(missing).is_none());
    assert_eq!(enable_event(&mut w, c, missing, 0, 14), []);
    assert!(!crate::scripting::events::gated(&w, missing, 14));
    assert!(w.get(c).unwrap().disabled_events.is_empty());
}

/// EnableEvent (0x00658CC0): only the exact type on the object given is switched; another type and another object's
/// set are untouched. The type is not range-checked: a negative one and a script's own (1000 up) are taken alike.
#[test]
fn enable_event_0x00658cc0_switches_that_type_on_that_object_alone() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let other = w.add(ObjectType::Placeable, "o", "o", area, Vec3::ZERO);
    enable_event(&mut w, c, c, 0, 14);
    assert!(crate::scripting::events::gated(&w, c, 14));
    assert!(!crate::scripting::events::gated(&w, c, 13));
    assert!(!crate::scripting::events::gated(&w, c, 15));
    assert!(w.get(other).unwrap().disabled_events.is_empty());
    for kind in [-5, 1000] {
        enable_event(&mut w, c, c, 0, kind);
        assert!(crate::scripting::events::gated(&w, c, kind), "type {kind} off");
        assert!(crate::scripting::events::gated(&w, c, 14), "14 stays off");
        enable_event(&mut w, c, c, 1, kind);
        assert!(!crate::scripting::events::gated(&w, c, kind), "type {kind} on");
    }
}

/// SetEventScript (0x00658AA0) on `object` with the resource `name`: what the call leaves on the stack.
fn set_event_script(w: &mut World, caller: u32, object: u32, name: &str) -> Vec<Value> {
    call(w, caller, SET_EVENT_SCRIPT, &[O(object), Value::Resource(name.into())])
}

/// SetEventScript (0x00658AA0): a CCObject's script (+0x26C, 0x00658BBF) is the name cut at its first '.' (find at
/// 0x00658B55, Left at 0x00658B64), and nothing is pushed.
#[test]
fn set_event_script_0x00658aa0_cuts_the_name_at_its_first_dot() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(set_event_script(&mut w, c, c, "creature_core.ncs"), []);
    assert_eq!(w.get(c).unwrap().script, "creature_core");
    set_event_script(&mut w, c, c, "a.b.ncs");
    assert_eq!(w.get(c).unwrap().script, "a");
}

/// SetEventScript (0x00658AA0): a name with no '.' is kept whole (Left of npos), and an empty one clears the script.
#[test]
fn set_event_script_0x00658aa0_keeps_a_name_without_a_dot_and_clears_on_empty() {
    let mut w = World::default();
    let c = creature(&mut w);
    set_event_script(&mut w, c, c, "my_script");
    assert_eq!(w.get(c).unwrap().script, "my_script");
    set_event_script(&mut w, c, c, "");
    assert_eq!(w.get(c).unwrap().script, "");
}

/// SetEventScript (0x00658AA0): an area (type byte 4, +0x38C at 0x00658BE2) and the module (type byte 3, +0x1F8 at
/// 0x00658BFC) take the script the same way.
#[test]
fn set_event_script_0x00658aa0_sets_an_areas_and_the_modules_script() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    set_event_script(&mut w, c, area, "area_core.ncs");
    set_event_script(&mut w, c, module, "module_core.ncs");
    assert_eq!(w.get(area).unwrap().script, "area_core");
    assert_eq!(w.get(module).unwrap().script, "module_core");
}

/// SetEventScript (0x00658AA0): the party, a world map and a pin are neither a CCObject nor an area or the module
/// (0x00658BEC `JNZ` past the stores), so their script is kept; an id not found changes nothing (`JZ` at 0x00658B9A).
#[test]
fn set_event_script_0x00658aa0_changes_nothing_on_the_party_a_map_or_a_pin() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    let map = w.add(ObjectType::Map, "m", "m", area, Vec3::ZERO);
    let pin = w.add(ObjectType::MapPatch, "p", "p", area, Vec3::ZERO);
    for o in [party, map, pin] {
        w.get_mut(o).unwrap().script = "kept".into();
    }
    for o in [party, map, pin] {
        assert_eq!(set_event_script(&mut w, c, o, "other.ncs"), []);
        let object = w.get(o).unwrap();
        assert_eq!(object.script, "kept", "{:?}", object.kind);
    }
    let before = w.get(c).unwrap().script.clone();
    assert_eq!(set_event_script(&mut w, c, 0x0012_3456, "other.ncs"), []);
    assert_eq!(w.get(c).unwrap().script, before);
}

/// SetEventScript (0x00658AA0): the name is not checked to exist, and an event already queued with no script of its own
/// runs the object's script as it is when delivered (`RunEventScript` 0x00698960 reads +0x26C then), the new one.
#[test]
fn set_event_script_0x00658aa0_is_what_a_queued_event_runs() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ev = vectorless_event(&mut w, c);
    call(
        &mut w,
        c,
        crate::scripting::commands::names::DELAY_EVENT,
        &[F(0.0), O(c), ev, Value::String("".into())],
    );
    set_event_script(&mut w, c, c, "no_such_script.ncs");
    let queued = w.next_given().expect("the event is queued");
    let own = queued.script.as_deref();
    assert_eq!(
        crate::scripting::events::event_script(&w, None, c, queued.event.kind, own),
        "no_such_script"
    );
}

/// SetEventLocation (0x006585F0): only x, y and z of the location are copied (0x0065864E-0x0065866B); its area and
/// orientation are not kept, so GetEventLocation answers the creator's area and the empty orientation.
#[test]
fn set_event_location_0x006585f0_drops_the_area_and_orientation() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let l = Functions::new(&mut w).keep_location(Location {
        area: elsewhere,
        position: Vec3::new(1.0, 2.0, 3.0),
        facing: 0.0,
        orientation: Some(Vec3::new(1.0, 0.0, 0.0)),
    });
    let ev = vectorless_event(&mut w, c);
    let ev = call(&mut w, c, SET_EVENT_LOCATION, &[ev, I(0), l]).remove(0);
    let got = call(&mut w, c, GET_EVENT_LOCATION, &[ev, I(0)]).remove(0);
    let got = location(&w, &got);
    assert_eq!(
        (got.position, got.area, got.orientation),
        (Vec3::new(1.0, 2.0, 3.0), area, Some(Vec3::ZERO))
    );
}

/// SetEventLocation (0x006585F0): the event pushed back (0x00658686) is the one given with its vector set, nothing else
/// changed.
#[test]
fn set_event_location_0x006585f0_changes_only_the_vector() {
    let mut w = World::default();
    let c = creature(&mut w);
    let mut e = EventData::new(1001);
    e.creator = c;
    e.target = c;
    e.ints = vec![4, 5];
    e.objects = vec![c];
    let ev = Functions::new(&mut w).event_value(e.clone());
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let mut got = event(&w, &ev);
    assert_eq!(
        got.locations.iter().map(|l| l.position).collect::<Vec<_>>(),
        [Vec3::new(1.0, 2.0, 3.0)]
    );
    got.locations.clear();
    assert_eq!(got, e);
}

/// An index at or past the end grows the array to index + 1, the vectors before it kept (SetSize(index + 1) at
/// 0x00A5AA28), and stores at the index.
#[test]
fn set_vector_grows_to_the_index_past_the_end() {
    let mut w = World::default();
    let c = creature(&mut w);
    let ev = vectorless_event(&mut w, c);
    let ev = set_event_vector(&mut w, c, ev, 0, Vec3::new(1.0, 2.0, 3.0));
    let ev = set_event_vector(&mut w, c, ev, 1, Vec3::new(4.0, 5.0, 6.0));
    let v = event_vectors(&w, &ev);
    assert_eq!(v, [Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0)]);
    let ev = set_event_vector(&mut w, c, ev, 3, Vec3::new(7.0, 8.0, 9.0));
    let v = event_vectors(&w, &ev);
    assert_eq!(v.len(), 4);
    assert_eq!(
        (v[0], v[1], v[3]),
        (
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(4.0, 5.0, 6.0),
            Vec3::new(7.0, 8.0, 9.0)
        )
    );
}

/// What GetEventResource answers for an event holding `name` alone: the name where
/// `ECResMan::IsValidResourceName` 0x004C55F0 (non-strict, the PUSH 0 at 0x00659137) takes it, else empty.
fn event_resource(name: &str) -> String {
    let mut w = World::default();
    let c = creature(&mut w);
    let mut e = EventData::new(1001);
    e.creator = c;
    e.resources = vec![name.to_owned()];
    let ev = Functions::new(&mut w).event_value(e);
    match call(&mut w, c, GET_EVENT_RESOURCE, &[ev, I(0)]).remove(0) {
        Value::Resource(r) => r.to_string(),
        other => panic!("{other:?}"),
    }
}

/// An empty name is not a resource's (0x004C55FE).
#[test]
fn is_valid_resource_name_refuses_an_empty_name() {
    assert_eq!(event_resource(""), "");
}

/// Up to 32 characters are a resource's name; 33 are not (0x004C5604).
#[test]
fn is_valid_resource_name_takes_up_to_32_characters() {
    let at_most = format!("{}.nss", "a".repeat(28));
    assert_eq!(at_most.len(), 32);
    assert_eq!(event_resource(&at_most), at_most);
    let over = format!("{}.nss", "a".repeat(29));
    assert_eq!(event_resource(&over), "");
}

/// Letters, digits and `_ - ( )`, space and `.` are allowed (0x004C5649-0x004C5689).
#[test]
fn is_valid_resource_name_takes_letters_digits_and_its_punctuation() {
    for name in ["Az09_-() x.nss", "abcxyz.ABC", "ZZ.019", "(a) b-c_d.e"] {
        assert_eq!(event_resource(name), name);
    }
}

/// Any other character makes the name not a resource's (0x004C5689).
#[test]
fn is_valid_resource_name_refuses_any_other_character() {
    for name in ["a/b.nss", "a!.nss", "é.nss", "a\\b.nss", "a+b.nss", "a\t.nss"] {
        assert_eq!(event_resource(name), "", "{name}");
    }
}

/// A name with no `.` is not a resource's (0x004C5692).
#[test]
fn is_valid_resource_name_refuses_a_name_with_no_dot() {
    assert_eq!(event_resource("rules_core"), "");
}

/// A `.` that is the first character alone is no extension's (0x004C5692).
#[test]
fn is_valid_resource_name_refuses_a_dot_at_index_0() {
    assert_eq!(event_resource(".nss"), "");
    assert_eq!(event_resource("a.nss"), "a.nss");
}

/// At most 3 characters follow the last `.` (0x004C5697-0x004C569C).
#[test]
fn is_valid_resource_name_takes_an_extension_of_up_to_3() {
    assert_eq!(event_resource("a."), "a.");
    assert_eq!(event_resource("a.n"), "a.n");
    assert_eq!(event_resource("a.nss"), "a.nss");
    assert_eq!(event_resource("a.nsst"), "");
}

/// Non-strict, more than one `.` is allowed and the last alone counts (0x004C563C-0x004C5645).
#[test]
fn is_valid_resource_name_counts_the_last_dot_alone() {
    assert_eq!(event_resource("a.b.nss"), "a.b.nss");
    assert_eq!(event_resource(".a.nss"), ".a.nss");
    assert_eq!(event_resource("a.nss.dlgx"), "");
    assert_eq!(event_resource("a.dlgx.nss"), "a.dlgx.nss");
}

/// An event holding `names`, its creator a creature, as the script holds it.
fn event_with_resources(w: &mut World, names: &[&str]) -> (u32, Value) {
    let c = creature(w);
    let mut e = EventData::new(1001);
    e.creator = c;
    e.resources = names.iter().map(|n| n.to_string()).collect();
    let ev = Functions::new(w).event_value(e);
    (c, ev)
}

/// GetEventResource (0x00659090): the event is popped (0x006590DC), then the index (0x0065910B), and the one value
/// pushed is a resource (`StackPushResource` 0x00A2D890 at 0x0065915F), the event's name at that index.
#[test]
fn geteventresource_0x00659090_pops_event_then_index_and_pushes_its_name() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc", "b.dlg", "c.nss"]);
    for (i, name) in ["a.utc", "b.dlg", "c.nss"].into_iter().enumerate() {
        let got = call(&mut w, c, GET_EVENT_RESOURCE, &[ev.clone(), I(i as i32)]);
        assert_eq!(got, [Value::Resource(name.into())]);
    }
}

/// `CScriptEvent::GetResource` (0x0069C0F0): an index below the count answers the name at that index, as it is
/// (`ECDynArray::GetOrDefault` 0x0069BD60 at 0x0069C140), the last one too.
#[test]
fn getresource_0x0069c0f0_index_in_range_answers_its_name() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc", "b.dlg"]);
    assert_eq!(
        call(&mut w, c, GET_EVENT_RESOURCE, &[ev.clone(), I(0)]),
        [Value::Resource("a.utc".into())]
    );
    assert_eq!(
        call(&mut w, c, GET_EVENT_RESOURCE, &[ev, I(1)]),
        [Value::Resource("b.dlg".into())]
    );
}

/// `CScriptEvent::GetResource` (0x0069C0F0): an event with no resources (+0x48 null, `JZ` at 0x0069C116, or with no
/// storage, `JZ` at 0x0069C11D) answers the shared empty string for any index, 0 too.
#[test]
fn getresource_0x0069c0f0_no_resources_answers_empty() {
    let mut w = World::default();
    let (c, none) = event_with_resources(&mut w, &[]);
    for i in [0, 1, -1] {
        let got = call(&mut w, c, GET_EVENT_RESOURCE, &[none.clone(), I(i)]);
        assert_eq!(got, [Value::Resource("".into())], "{i}");
    }
}

/// `CScriptEvent::GetResource` (0x0069C0F0): the index is compared unsigned with the count (`JNC` at 0x0069C13D), so an
/// index at or past the end, and a negative one, answer the empty string, not a name before the list.
#[test]
fn getresource_0x0069c0f0_index_past_the_end_or_negative_answers_empty() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc", "b.dlg"]);
    for i in [2, 3, -1, -2, i32::MIN, i32::MAX] {
        let got = call(&mut w, c, GET_EVENT_RESOURCE, &[ev.clone(), I(i)]);
        assert_eq!(got, [Value::Resource("".into())], "{i}");
    }
}

/// GetEventResource (0x00659090): a refused name is replaced by the empty string in the handler's own copy
/// (0x0065914F on the local at 0x00659127); the event keeps its names as they were.
#[test]
fn geteventresource_0x00659090_leaves_the_event_unchanged() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["rules_core", "a.utc"]);
    assert_eq!(
        call(&mut w, c, GET_EVENT_RESOURCE, &[ev.clone(), I(0)]),
        [Value::Resource("".into())]
    );
    assert_eq!(
        call(&mut w, c, GET_EVENT_RESOURCE, &[ev.clone(), I(1)]),
        [Value::Resource("a.utc".into())]
    );
    assert_eq!(event(&w, &ev).resources, ["rules_core", "a.utc"]);
}

/// Location(area, position, facing) run by a script for `caller`: the stack it leaves, the pushes in script order
/// (the vector as its three floats, z on top, so `pop_vector` takes x, y, z).
fn location_command(w: &mut World, caller: u32, area: u32, position: Vec3, facing: f32) -> Vec<Value> {
    use crate::scripting::machine::{Op, Script};
    let ops = vec![
        Op::Const(F(facing)),
        Op::Const(F(position.x)),
        Op::Const(F(position.y)),
        Op::Const(F(position.z)),
        Op::Const(O(area)),
        Op::Action {
            command: crate::scripting::commands::names::LOCATION,
            args: 3,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    machine.run(&script, &mut Functions::new(w)).unwrap();
    machine.stack().to_vec()
}

/// Location (0x0065ACE0): the area (0x0065AD23), then the position (0x0065AD4F), then the facing (0x0065AD63) are popped,
/// and one location is pushed (`StackPushEngineStructure` at 0x0065ADD9), the stack holding nothing else.
#[test]
fn location_0x0065ace0_pops_area_position_facing_and_pushes_one_location() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let got = location_command(&mut w, c, area, Vec3::new(1.0, 2.0, 3.0), 30.0);
    assert_eq!(got.len(), 1, "{got:?}");
    let l = location(&w, &got[0]);
    assert_eq!((l.area, l.position), (area, Vec3::new(1.0, 2.0, 3.0)));
}

/// Location (0x0065ACE0): the area is the id as popped (+0x20 at 0x0065AD91), looked up nowhere: OBJECT_INVALID and a
/// creature's id are kept, and GetAreaFromLocation reads them back.
#[test]
fn location_0x0065ace0_keeps_the_area_id_unchecked() {
    let mut w = World::default();
    let c = creature(&mut w);
    for area in [OBJECT_INVALID, c, 12345] {
        let l = location_command(&mut w, c, area, Vec3::ZERO, 0.0).remove(0);
        let got = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_AREA_FROM_LOCATION,
            &[l],
        );
        assert_eq!(got, [O(area)]);
    }
}

/// Location (0x0065ACE0): the position is the vector as given (`MOVAPS` to +0x0 at 0x0065AD9A), and
/// GetPositionFromLocation reads it back.
#[test]
fn location_0x0065ace0_keeps_the_position_as_given() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = Vec3::new(-4.5, 1e6, 0.125);
    let l = location_command(&mut w, c, OBJECT_INVALID, p, 0.0).remove(0);
    let got = call(
        &mut w,
        c,
        crate::scripting::commands::names::GET_POSITION_FROM_LOCATION,
        &[l],
    );
    assert_eq!(got, [F(p.x), F(p.y), F(p.z)]);
}

/// Location (0x0065ACE0): the orientation (+0x10, 0x0065ADCF) is `Vector3::FromAngle` (0x004EAE30) of the facing as given
/// with its y negated (`FMUL -1.0` at 0x0065ADBA), bit for bit: script facing 0 is (-0, -1, 0), and 90's tiny y keeps
/// FromAngle's own magnitude, negated. SetLocation copies that vector to the object raw.
#[test]
fn location_0x0065ace0_orientation_is_from_angle_with_y_negated() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for facing in [0.0f32, 90.0, -45.0, 270.0, 1000.0] {
        let mut want = Vec3::from_angle(facing);
        want.y = -want.y;
        let l = location_command(&mut w, c, area, Vec3::ZERO, facing).remove(0);
        assert_eq!(location(&w, &l).vector(), want, "{facing}");
        let got = call(&mut w, c, GET_ORIENTATION_FROM_LOCATION, std::slice::from_ref(&l));
        assert_eq!(got, [F(want.x), F(want.y), F(want.z)], "{facing}");
        call(&mut w, c, SET_LOCATION, &[O(c), l]);
        assert_eq!(w.get(c).unwrap().orientation, want, "{facing}");
    }
    let mut zero = Vec3::from_angle(0.0);
    zero.y = -zero.y;
    assert_eq!(zero.y, -1.0);
    assert!(zero.x == 0.0 && zero.x.is_sign_negative());
}

/// Location (0x0065ACE0): the facing goes to FromAngle unwrapped, and GetFacingFromLocation (0x0065B630) reads the
/// script facing back from -180 to 180: 270 reads -90, -200 reads 160.
#[test]
fn location_0x0065ace0_facing_reads_back_within_a_half_turn() {
    let mut w = World::default();
    let c = creature(&mut w);
    for (given, read) in [(30.0f32, 30.0f32), (270.0, -90.0), (-200.0, 160.0), (0.0, 0.0)] {
        let l = location_command(&mut w, c, OBJECT_INVALID, Vec3::ZERO, given).remove(0);
        let got = call(&mut w, c, GET_FACING_FROM_LOCATION, &[l]);
        let [F(f)] = got[..] else { panic!("{got:?}") };
        assert!((f - read).abs() < 1e-3, "{given}: {f}");
    }
}

/// SetEventResource(ev, index, name) run by a script for `caller`: the one value pushed, an event.
fn set_event_resource(w: &mut World, caller: u32, ev: &Value, index: i32, name: &str) -> Value {
    let mut got = call(
        w,
        caller,
        SET_EVENT_RESOURCE,
        &[ev.clone(), I(index), Value::Resource(name.into())],
    );
    assert_eq!(got.len(), 1, "{got:?}");
    got.remove(0)
}

/// SetEventResource (0x006591D0): the pops are the event (0x0065921C), the index (0x0065924B) and the resource
/// (0x0065925F); the one value pushed (0x00659288) is the event with the name set.
#[test]
fn seteventresource_0x006591d0_pops_event_index_resource_and_pushes_the_event() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc"]);
    let set = set_event_resource(&mut w, c, &ev, 0, "b.dlg");
    assert_eq!(event(&w, &set).resources, ["b.dlg"]);
    assert_eq!(event(&w, &set).kind, 1001);
}

/// SetEventResource (0x006591D0): an index below the count replaces that name alone (0x0069CF90, no resize).
#[test]
fn seteventresource_0x006591d0_replaces_the_name_at_an_index_in_range() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc", "b.dlg", "c.nss"]);
    let set = set_event_resource(&mut w, c, &ev, 1, "x.utc");
    assert_eq!(event(&w, &set).resources, ["a.utc", "x.utc", "c.nss"]);
}

/// SetEventResource (0x006591D0): an index at or past the count grows the list to index + 1 with empty names
/// (`std::vector::resize` 0x0069CC70 in 0x0069CF90), and an event with none grows the same.
#[test]
fn seteventresource_0x006591d0_grows_the_list_with_empty_names() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc"]);
    let set = set_event_resource(&mut w, c, &ev, 3, "x.utc");
    assert_eq!(event(&w, &set).resources, ["a.utc", "", "", "x.utc"]);
    let set = set_event_resource(&mut w, c, &ev, 1, "y.utc");
    assert_eq!(event(&w, &set).resources, ["a.utc", "y.utc"]);
    let (c, none) = event_with_resources(&mut w, &[]);
    let set = set_event_resource(&mut w, c, &none, 2, "z.utc");
    assert_eq!(event(&w, &set).resources, ["", "", "z.utc"]);
}

/// SetEventResource (0x006591D0): the name is stored as given, unchecked; GetEventResource then reads a name
/// `IsValidResourceName` (0x004C55F0) refuses back as empty.
#[test]
fn seteventresource_0x006591d0_stores_the_name_unchecked() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &[]);
    let set = set_event_resource(&mut w, c, &ev, 0, "rules_core");
    assert_eq!(event(&w, &set).resources, ["rules_core"]);
    assert_eq!(
        call(&mut w, c, GET_EVENT_RESOURCE, &[set, I(0)]),
        [Value::Resource("".into())]
    );
}

/// SetEventResource (0x006591D0): -1 is past the count as unsigned and the resize to index + 1 wraps to 0, so every
/// resource of the event goes and the name is not kept.
#[test]
fn seteventresource_0x006591d0_index_minus_one_clears_the_resources() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc", "b.dlg"]);
    let set = set_event_resource(&mut w, c, &ev, -1, "x.utc");
    assert!(event(&w, &set).resources.is_empty());
}

/// SetEventResource (0x006591D0): the set is on the handler's popped copy, which is pushed; the event the script
/// passed keeps its names.
#[test]
fn seteventresource_0x006591d0_leaves_the_passed_event_unchanged() {
    let mut w = World::default();
    let (c, ev) = event_with_resources(&mut w, &["a.utc"]);
    let set = set_event_resource(&mut w, c, &ev, 0, "b.dlg");
    set_event_resource(&mut w, c, &ev, -1, "c.dlg");
    assert_eq!(event(&w, &ev).resources, ["a.utc"]);
    assert_eq!(event(&w, &set).resources, ["b.dlg"]);
}

/// commands.gda's AddBehavior and AddBehaviorSelf as the game has them (table 94, the rows
/// used here: Wait 1/1, Play Animation 1/1, Jump To Point 2/2, Interact 2/2, Use Ability 2/1), and the
/// animation tables' rows a PlayAnimation reads: Lily's 650 "Crouch Pray Enter" (one-shot,
/// TransitionTo 652), 652 its loop (Type 1, its exit 654), 654; 640 a one-shot with no
/// TransitionTo, 660 a loop with none; 999 none.
const TABLES: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (TABLE_COMMANDS, "AddBehavior", WAIT, 1),
        (TABLE_COMMANDS, "AddBehaviorSelf", WAIT, 1),
        (TABLE_COMMANDS, "AddBehavior", PLAY_ANIMATION, 1),
        (TABLE_COMMANDS, "AddBehaviorSelf", PLAY_ANIMATION, 1),
        (TABLE_COMMANDS, "AddBehavior", JUMP_TO_LOCATION, 2),
        (TABLE_COMMANDS, "AddBehaviorSelf", JUMP_TO_LOCATION, 2),
        (TABLE_COMMANDS, "AddBehavior", INTERACT, 2),
        (TABLE_COMMANDS, "AddBehaviorSelf", INTERACT, 2),
        (TABLE_COMMANDS, "RespectHoldPosition", MOVE_TO_LOCATION, 1),
        (TABLE_COMMANDS, "RespectHoldPosition", ATTACK, 1),
        (TABLE_COMMANDS, "AddBehavior", USE_ABILITY, 2),
        (TABLE_COMMANDS, "AddBehaviorSelf", USE_ABILITY, 1),
        (TABLE_ANIMATIONS, "Type", 652, 1),
        (TABLE_ANIMATIONS, "Type", 660, 1),
        (TABLE_ANIMATIONS, "Type", 650, 0),
        (TABLE_ANIMATIONS, "Type", 654, 0),
        (TABLE_ANIMATIONS, "Type", 640, 0),
        (TABLE_ANIMATIONS, "TransitionTo", 650, 652),
        (TABLE_ANIMATIONS, "TransitionTo", 652, 654),
        (TABLE_ANIMATIONS, "TransitionTo", 640, 0),
        (TABLE_ANIMATIONS, "TransitionTo", 654, 0),
        (TABLE_ANIMATIONS, "TransitionTo", 660, 0),
    ],
    strings: &[
        (TABLE_ANIMATIONS, "AnimName", 640, "anim640"),
        (TABLE_ANIMATIONS, "AnimName", 650, "anim650"),
        (TABLE_ANIMATIONS, "AnimName", 652, "anim652"),
        (TABLE_ANIMATIONS, "AnimName", 654, "anim654"),
        (TABLE_ANIMATIONS, "AnimName", 660, "anim660"),
        (TABLE_ANIMATIONS, "AnimName", 670, " \t "),
        (TABLE_ANIMATIONS, "AnimName", 672, " anim672\t"),
    ],
    ..crate::test_support::Tables::NONE
};

/// Calls a script function with the tables.
fn call_with(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    use crate::scripting::machine::{Op, Script};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = Functions::new(w);
    f.data = Some(&TABLES);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

/// AddCommand(o, c) with the tables: at the back, not static, an add behaviour (-1 the
/// table's, as WR_AddCommand gives it).
fn wr_add(w: &mut World, o: u32, c: &Value, behaviour: i32) {
    call_with(w, o, ADD_COMMAND, &[O(o), c.clone(), I(0), I(0), I(behaviour)]);
}

/// An idle twitch gives way to whatever the creature is next given, as the player's click: its PlayAnimation is
/// interruptible (flag 7, `UpdateIdleTwitch` 0x006AB6E0), where a script's own PlayAnimation is not.
#[test]
fn an_idle_twitch_gives_way_to_a_soft_clear_and_a_scripts_animation_does_not() {
    use crate::animation::idle_twitch::queued_commands;
    let mut w = World::default();
    let c = creature(&mut w);
    let twitch = queued_commands(false, crate::animation::idle_twitch::TWITCH_FIRST + 1).remove(0);
    w.add_command(c, twitch);
    w.start_next(c, None);
    let wait = call_with(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    wr_add(&mut w, c, &wait, 1);
    // Cleared, so ended (its end keeps it as the previous command), with no COMMAND_COMPLETE: the twitch is queued with
    // QueueNewCommand's last argument 0 (0x006AB8C5), and `EndShared` sends none for it (0x007469EA).
    assert!(completions(&mut w).is_empty());
    assert_eq!(
        w.get(c).unwrap().previous.as_ref().map(|p| p.kind),
        Some(PLAY_ANIMATION)
    );
    let mut w = World::default();
    let c = creature(&mut w);
    let script = call_with(&mut w, c, COMMAND_PLAY_ANIMATION, &[I(650), I(-1), I(1), I(1)]).remove(0);
    wr_add(&mut w, c, &script, 0);
    w.start_next(c, None);
    let again = call_with(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    wr_add(&mut w, c, &again, 1);
    assert!(completions(&mut w).is_empty());
}

#[test]
fn the_add_behaviour_soft_hard_and_overridden() {
    let mut w = World::default();
    let c = creature(&mut w);
    let anim = |w: &mut World| call_with(w, c, COMMAND_PLAY_ANIMATION, &[I(650), I(-1), I(1), I(1)]).remove(0);
    let wait = |w: &mut World, s: f32| call_with(w, c, COMMAND_WAIT, &[F(s)]).remove(0);
    // A wait under way, one queued; a PlayAnimation added soft-clears: the wait under way
    // (interruptible) cleared, the queued one freed with no event, the animation queued.
    let (w1, w2) = (wait(&mut w, 1.0), wait(&mut w, 2.0));
    wr_add(&mut w, c, &w1, 0);
    wr_add(&mut w, c, &w2, 0);
    w.start_next(c, None);
    let a = anim(&mut w);
    wr_add(&mut w, c, &a, -1);
    assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
    let o = w.get(c).unwrap();
    assert!(o.current.is_none());
    assert_eq!(o.commands.iter().map(|c| c.kind).collect::<Vec<_>>(), [PLAY_ANIMATION]);
    // The animation under way: a wait added soft-clears, the animation (not interruptible)
    // goes on and the wait waits behind it.
    w.start_next(c, None);
    let w3 = wait(&mut w, 3.0);
    wr_add(&mut w, c, &w3, -1);
    assert!(completions(&mut w).is_empty());
    let o = w.get(c).unwrap();
    assert_eq!(o.current.as_ref().map(|c| c.kind), Some(PLAY_ANIMATION));
    assert_eq!(o.commands.len(), 1);
    // Overridden with 0: nothing cleared.
    let w4 = wait(&mut w, 4.0);
    wr_add(&mut w, c, &w4, 0);
    assert_eq!(w.get(c).unwrap().commands.len(), 2);
    // A jump (Rubber_JumpHome's) hard-clears: the animation ends with -2, the queue freed,
    // the jump next.
    let here = call_with(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let jump = call_with(&mut w, c, COMMAND_JUMP_TO_LOCATION, &[here]).remove(0);
    wr_add(&mut w, c, &jump, -1);
    assert_eq!(completions(&mut w), [(PLAY_ANIMATION, CLEARED)]);
    assert_eq!(w.start_next(c, None).map(|c| c.kind), Some(JUMP_TO_LOCATION));
    assert!(w.get(c).unwrap().commands.is_empty());
    // Overridden with 2 on a wait: hard, the jump under way cleared.
    let w5 = wait(&mut w, 5.0);
    wr_add(&mut w, c, &w5, 2);
    assert_eq!(completions(&mut w), [(JUMP_TO_LOCATION, CLEARED)]);
    // A static command under way stays through a hard clear.
    w.start_next(c, None);
    w.get_mut(c).unwrap().current.as_mut().unwrap().is_static = true;
    wr_add(&mut w, c, &jump, -1);
    assert!(completions(&mut w).is_empty());
    assert_eq!(w.get(c).unwrap().current.as_ref().map(|c| c.kind), Some(WAIT));
}

#[test]
fn the_add_behaviour_of_the_same_kind_and_with_no_tables() {
    let mut w = World::default();
    let c = creature(&mut w);
    // Use Ability: AddBehavior 2, but AddBehaviorSelf 1 behind one of its own kind.
    w.add_command(
        c,
        CommandData {
            kind: USE_ABILITY,
            ..CommandData::default()
        },
    );
    w.start_next(c, None);
    let mut f = Functions::new(&mut w);
    f.data = Some(&TABLES);
    assert_eq!(f.add_behaviour(c, USE_ABILITY, -1), 1);
    assert_eq!(f.add_behaviour(c, JUMP_TO_LOCATION, -1), 2);
    assert_eq!(f.add_behaviour(c, JUMP_TO_LOCATION, 0), 0);
    f.data = None;
    assert_eq!(f.add_behaviour(c, JUMP_TO_LOCATION, -1), 0);
    // With no tables a jump is appended, nothing cleared.
    let here = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let jump = call(&mut w, c, COMMAND_JUMP_TO_LOCATION, &[here]).remove(0);
    call(&mut w, c, ADD_COMMAND, &[O(c), jump, I(0), I(0), I(-1)]);
    let o = w.get(c).unwrap();
    assert_eq!(
        (o.current.as_ref().map(|c| c.kind), o.commands.len()),
        (Some(USE_ABILITY), 1)
    );
}

/// The player's order (QueuePlayerCommand 0x0073D060) takes commands.gda's add behaviour: the Wait
/// AI_SetPartyAllowedToAttack (ai_main_h_2.nss:3357-3378) gives an idle controlled creature is hard-cleared by a
/// Use Ability (AddBehavior 2), which goes on at once; behind another ability (AddBehaviorSelf 1) the soft clear
/// leaves the ability under way and the order waits behind it. Each raises PLAYER_COMMAND_ADDED.
#[test]
fn the_players_order_clears_the_ais_wait() {
    let mut w = World::default();
    let c = creature(&mut w);
    // The AI's Wait(AI_DO_NOTHING_DELAY_QUICK), under way.
    w.add_command(
        c,
        CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        },
    );
    w.start_next(c, None);
    let ability = |n| CommandData {
        kind: USE_ABILITY,
        ints: vec![n],
        ..CommandData::default()
    };
    let due = |w: &mut World| {
        std::iter::from_fn(|| w.next_given())
            .map(|q| (q.event.kind, q.event.ints))
            .collect::<Vec<_>>()
    };
    assert!(queue_player_command(&mut gda(&mut w), c, ability(10000), false));
    // The order's event first, as QueueCommand raises it before its clear; the Wait cleared.
    assert_eq!(
        due(&mut w),
        [
            (PLAYER_COMMAND_ADDED, vec![USE_ABILITY]),
            (COMMAND_COMPLETE, vec![WAIT, CLEARED, 0])
        ]
    );
    let o = w.get(c).unwrap();
    assert!(o.current.is_none());
    let order = o.commands.front().unwrap();
    assert!(order.kind == USE_ABILITY && order.player_issued);
    assert_eq!(w.start_next(c, None).map(|c| c.ints[0]), Some(10000));
    // The use under way in its conjure (sub-action 7, byte 1: `UseAbilityPending` 0x007A83F0), which a soft clear leaves.
    w.get_mut(c).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(true);
    // Behind one of its own kind: the ability under way goes on, the second queued.
    assert!(queue_player_command(&mut gda(&mut w), c, ability(10001), false));
    let o = w.get(c).unwrap();
    assert_eq!(o.current.as_ref().map(|c| c.ints[0]), Some(10000));
    assert_eq!(o.commands.iter().map(|c| c.ints[0]).collect::<Vec<_>>(), [10001]);
    assert_eq!(due(&mut w), [(PLAYER_COMMAND_ADDED, vec![USE_ABILITY])]);
    assert!(!queue_player_command(
        &mut Functions::new(&mut w),
        9999,
        ability(1),
        false
    ));
}

/// `CCObject::QueueCommand`'s add behaviour 3 (0x0073CE2A..0x0073CE56): for a creature, a command at its own attack target
/// soft-clears (an uninterruptible command under way goes on), one at another object hard-clears.
#[test]
fn add_behaviour_3_clears_hard_only_off_the_attack_target() {
    let mut w = World::default();
    let c = creature(&mut w);
    let foe = creature(&mut w);
    let other = creature(&mut w);
    w.get_mut(c).unwrap().creature.combat.set_attack_target(Some(foe));
    let at = |target| CommandData {
        kind: ATTACK,
        objects: vec![target],
        ..CommandData::default()
    };
    w.get_mut(c).unwrap().current = Some(CommandData {
        kind: PLAY_ANIMATION,
        ..CommandData::default()
    });
    w.get_mut(c).unwrap().sub_actions = crate::game::carry_out::SubActionList::under_way(true);
    super::queue::queue_new_command(&mut Functions::new(&mut w), c, at(foe), 3, false);
    assert!(w.get(c).unwrap().current.is_some());
    super::queue::queue_new_command(&mut Functions::new(&mut w), c, at(other), 3, false);
    let o = w.get(c).unwrap();
    assert!(o.current.is_none());
    assert_eq!(o.commands.iter().map(|q| q.objects[0]).collect::<Vec<_>>(), [other]);
}

/// The step of a PlayAnimation on a creature with no model (`IsAnimationLooping` the table's Type bit), no deactivation
/// pending, `length` both its clips' and its steps' lengths.
fn step_on(p: &mut PlayingAnimation, length: &dyn Fn(i32) -> f32) -> AnimationStep {
    let loops = |a: i32| crate::animation::is_animation_looping(&TABLES, a, None);
    p.step(
        &TABLES,
        &super::animation::PlayRows {
            length,
            step_length: length,
            loops: &loops,
            deactivating: false,
        },
    )
}

/// Each step of a PlayAnimation until it ends: (the animation asked, its seconds) of each
/// run, the status it ended with and the animation asked on its last step.
fn steps(ints: [i32; 4], length: &dyn Fn(i32) -> f32) -> (Vec<(Option<i32>, f32)>, i32, Option<i32>) {
    let mut p = PlayingAnimation::new(&CommandData {
        kind: PLAY_ANIMATION,
        ints: ints.to_vec(),
        ..CommandData::default()
    });
    let mut runs = Vec::new();
    loop {
        match step_on(&mut p, length) {
            AnimationStep::Run { play, seconds, .. } => runs.push((play, seconds)),
            AnimationStep::End { status, play, .. } => return (runs, status, play),
        }
        assert!(runs.len() < 10);
    }
}

/// A PlayAnimation's row is valid by its AnimName as `GetAnimNameOrEmpty` (0x005CB810) answers it, trimmed of spaces and
/// tabs: a name of only those is no row and the command fails with INVALID_DATA at once; a padded name plays.
#[test]
fn a_play_animation_with_a_blank_name_is_invalid_and_a_padded_one_plays() {
    let length = |a: i32| if a == 672 { 1.0 } else { 0.0 };
    assert_eq!(steps([670, 1, 0, 1], &length), (vec![], INVALID_DATA, None));
    assert_eq!(
        steps([672, 1, 0, 1], &length),
        (vec![(Some(672), 1.0)], SUCCESSFUL, None)
    );
}

/// A PlayAnimation's set-up, and only it, drops the creature's walk (`CCCreature::DropWalk` 0x006A2A20 at 0x007A4636 in
/// `CSSubActionHandler::PlayAnimation` 0x007A4390, inside the flag-0 branch): not a later step, and not the step that fails
/// for an animation with no row.
#[test]
fn play_animation_set_up_drops_the_walk() {
    let length = |a: i32| if a == 640 { 1.0 } else { 0.0 };
    let mut p = PlayingAnimation::new(&CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![640, 1, 0, 1],
        ..CommandData::default()
    });
    let first = step_on(&mut p, &length);
    // `drops_walk` is asked of the state before the step, as the exe's flag 0 is read before it is set.
    let mut before = PlayingAnimation::new(&CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![640, 1, 0, 1],
        ..CommandData::default()
    });
    assert!(before.drops_walk(&first));
    assert!(!p.drops_walk(&first), "after the first step the set-up is done");
    let _ = step_on(&mut before, &length);
    // An animation with no row fails at the head of the step, before the set-up.
    let mut none = PlayingAnimation::new(&CommandData {
        kind: PLAY_ANIMATION,
        ints: vec![0, 1, 0, 1],
        ..CommandData::default()
    });
    let step = step_on(&mut none, &length);
    assert!(!none.drops_walk(&step));
}

#[test]
fn play_animation_steps_as_its_sub_action() {
    let length = |a: i32| match a {
        650 => 1.5,
        652 => 2.0,
        654 | 640 => 1.0,
        660 => 3.0,
        _ => 0.0,
    };
    // Lily's prayer, 650 with nLoops -1 and bPlayNext: the enter clip, its loop, then ended
    // with COMMAND_LOOPING on the next step, the loop left playing.
    assert_eq!(
        steps([650, -1, 1, 1], &length),
        (vec![(Some(650), 1.5), (Some(652), 0.0)], LOOPING, None)
    );
    // A loop with nLoops -1: played and ended with 2 on its first step.
    assert_eq!(steps([660, -1, 0, 1], &length), (vec![], LOOPING, Some(660)));
    // nLoops 0 on a loop: 1 at once; 2 loops: twice its length.
    assert_eq!(steps([660, 0, 0, 1], &length), (vec![], SUCCESSFUL, Some(660)));
    assert_eq!(
        steps([660, 2, 0, 1], &length),
        (vec![(Some(660), 6.0)], SUCCESSFUL, None)
    );
    // A one-shot, nLoops not read.
    assert_eq!(
        steps([640, 5, 0, 1], &length),
        (vec![(Some(640), 1.0)], SUCCESSFUL, None)
    );
    // With bPlayNext and 1 loop: enter, the loop once, its exit, then 1.
    assert_eq!(
        steps([650, 1, 1, 1], &length),
        (
            vec![(Some(650), 1.5), (Some(652), 2.0), (Some(654), 1.0)],
            SUCCESSFUL,
            None
        )
    );
    // An animation 0, or one with no row: -3 at once.
    assert_eq!(steps([0, 1, 0, 1], &length), (vec![], INVALID_DATA, None));
    assert_eq!(steps([999, 1, 0, 1], &length), (vec![], INVALID_DATA, None));
    // One the creature lacks (length 0): ended on its first step, 1, or 2 for a loop with
    // nLoops below 0; with bPlayNext its TransitionTo taken up.
    let none = |_: i32| 0.0;
    assert_eq!(steps([640, 1, 0, 1], &none), (vec![], SUCCESSFUL, Some(640)));
    assert_eq!(steps([660, -1, 0, 1], &none), (vec![], LOOPING, Some(660)));
    assert_eq!(steps([650, -1, 1, 1], &none), (vec![(Some(652), 0.0)], LOOPING, None));
    // The quirk: a one-shot with bPlayNext and no TransitionTo plays, then -3.
    assert_eq!(
        steps([640, 1, 1, 1], &length),
        (vec![(Some(640), 1.0), (None, 0.0)], INVALID_DATA, None)
    );
}

/// The blend of each step (CCCreature::Play's third argument, sub-action 37): 2.5 first, at once where bBlendIn is
/// FALSE, the TransitionTo taken up at 3.0, a loop's exit at -2.0 (a fifth of its length), a chain's next clip at
/// 1000 / the lead.
#[test]
fn play_animation_blends_as_its_sub_action() {
    use super::animation::Blend;
    let length = |a: i32| match a {
        650 => 1.5,
        652 => 2.0,
        654 => 1.0,
        _ => 0.0,
    };
    let blends = |ints: Vec<i32>| {
        let mut p = PlayingAnimation::new(&CommandData {
            kind: PLAY_ANIMATION,
            ints,
            ..CommandData::default()
        });
        let mut out = Vec::new();
        loop {
            match step_on(&mut p, &length) {
                AnimationStep::Run { play, seconds, blend } => out.push((play, seconds, blend)),
                AnimationStep::End { .. } => return out,
            }
        }
    };
    assert_eq!(
        blends(vec![650, 1, 1, 1]),
        [
            (Some(650), 1.5, Blend::DEFAULT),
            (Some(652), 2.0, Blend::TRANSITION),
            (Some(654), 1.0, Blend::ExitClip)
        ]
    );
    // bBlendIn FALSE: the first clip at once.
    assert_eq!(blends(vec![650, 1, 0, 0])[0], (Some(650), 1.5, Blend::Instant));
    // An explicit next that is not the TransitionTo: the lead 100 ms, the step ending that much early, the next clip at
    // 1000 / 100 = 10.
    let chain = blends(vec![650, 1, 0, 1, 654, 0]);
    assert_eq!(chain[0].0, Some(650));
    assert!((chain[0].1 - 1.4).abs() < 1e-5);
    assert_eq!(chain[1].0, Some(654));
    assert_eq!(chain[1].2, Blend::Rate(10.0));
    // The seconds each makes: 1 / rate, none at once, a fifth of the clip.
    assert!((Blend::DEFAULT.seconds(0.0) - 0.4).abs() < 1e-6);
    assert_eq!(Blend::Instant.seconds(3.0), 0.0);
    assert!((Blend::ExitClip.seconds(1.0) - 0.2).abs() < 1e-6);
}

/// A saved game's load puts the commands back as a queue with new ids, none begun: the host's first step takes the
/// front, the command that was under way.
#[test]
fn restored_commands_are_a_queue_with_new_ids() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = |seconds: f32| CommandData {
        kind: WAIT,
        floats: vec![seconds],
        id: 999,
        ..CommandData::default()
    };
    w.add_command(c, wait(9.0));
    // A current command read with no sub-action list stays current with an empty list (`RestoreCommands` 0x00747100 reads
    // the list apart at 0x00747199), which the first step ends: it is not queued again.
    /// Fixture: the current command's wait.
    const CURRENT: f32 = 0.5;
    /// Fixture: the queue's waits.
    const QUEUED: [f32; 2] = [1.0, 2.0];
    assert!(w.restore_commands(c, Some(wait(CURRENT)), QUEUED.map(wait).to_vec(), None));
    let o = w.get(c).unwrap();
    assert_eq!(o.current.as_ref().map(|q| q.floats[0]), Some(CURRENT));
    assert_eq!(o.commands.iter().map(|q| q.floats[0]).collect::<Vec<_>>(), QUEUED);
    assert!(w.finished(c));
    assert!(w.restore_commands(c, None, vec![wait(1.0), wait(2.0)], None));
    let o = w.get(c).unwrap();
    assert!(o.current.is_none());
    let ids: Vec<u64> = o.commands.iter().map(|q| q.id).collect();
    assert_eq!(o.commands.iter().map(|q| q.floats[0]).collect::<Vec<_>>(), [1.0, 2.0]);
    assert!(ids.iter().all(|&i| i != 999 && i != 0) && ids[0] != ids[1]);
    let first = w.start_next(c, None).cloned().expect("the front begins");
    assert_eq!(first.floats, [1.0]);
    assert_eq!(w.get(c).unwrap().commands.len(), 1);
    assert!(!w.restore_commands(OBJECT_INVALID, None, Vec::new(), None));
}

/// A save of the original: the command under way comes back as current with its sub-actions, not in the queue, for
/// the host to resume.
#[test]
fn a_restored_command_under_way_resumes_with_its_sub_actions() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = |seconds: f32| CommandData {
        kind: WAIT,
        floats: vec![seconds],
        ..CommandData::default()
    };
    let sub = Subaction {
        kind: SUBACTION_WAIT,
        elapsed_ms: 400,
        length_ms: 1000,
        ..Subaction::default()
    };
    assert!(w.restore_commands(c, Some(wait(1.0)), vec![wait(2.0)], Some(vec![sub.clone()])));
    let o = w.get(c).unwrap();
    assert_eq!(o.current.as_ref().map(|q| q.floats[0]), Some(1.0));
    assert_eq!(o.commands.len(), 1);
    // The wait's own list, as saved (`CurrentActionQueue::Read` 0x00747100 appends it as read).
    let list = o.sub_actions.saved(o.current.as_ref().expect("under way"));
    assert_eq!(
        (list[0].kind, list[0].elapsed_ms, list[0].length_ms),
        (sub.kind, 400, 1000)
    );
    assert_ne!(o.current.as_ref().unwrap().id, o.commands[0].id);
    // The host's step takes the current command as it is, not the queue's front.
    assert_eq!(w.start_next(c, None).map(|q| q.floats[0]), Some(1.0));
    assert_eq!(w.get(c).unwrap().commands.len(), 1);
    // No command under way: the list read apart (0x00747199) has nothing to run it, and is dropped.
    assert!(w.restore_commands(c, None, Vec::new(), Some(vec![Subaction::default()])));
    let o = w.get(c).unwrap();
    assert!(o.current.is_none() && o.sub_actions.is_empty());
}

/// A party member's AI-given move is held back while the party's HoldPositions is set, but not the player's own order, not a
/// command whose type ignores it, and not a creature out of the party (`MoveBlockedByHoldPosition` 0x007A2AE0).
#[test]
fn hold_positions_holds_back_the_ai_moves_of_a_party_member_only() {
    let mut w = World::default();
    let c = creature(&mut w);
    let go = |kind: i32, player: bool| {
        let mut command = CommandData {
            kind,
            ..CommandData::default()
        };
        command.player_issued = player;
        Some(command)
    };
    let blocked = |w: &World| move_blocked_by_hold_position(w, Some(&TABLES), c);
    w.get_mut(c).unwrap().current = go(MOVE_TO_LOCATION, false);
    w.party_state.hold = true;
    assert!(!blocked(&w), "not in the party");
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    assert!(blocked(&w));
    w.get_mut(c).unwrap().current = go(MOVE_TO_LOCATION, true);
    assert!(!blocked(&w), "the player's own order");
    w.get_mut(c).unwrap().current = go(WAIT, false);
    assert!(!blocked(&w), "a command that ignores it");
    w.get_mut(c).unwrap().current = go(MOVE_TO_LOCATION, false);
    w.party_state.hold = false;
    assert!(!blocked(&w), "hold off");
}

/// Hold position (the party's HoldPositions) keeps a party member's own moves from going on, as the exe's move update
/// answers -8 for them (`FilterMoveResult` 0x007A3190, `MoveBlockedByHoldPosition` 0x007A2AE0): the player's order and a
/// creature outside the party are never held, and a finished move (1) stands.
#[test]
fn a_held_party_members_ai_move_fails_but_the_players_order_does_not() {
    const RESPECTS: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[(TABLE_COMMANDS, "RespectHoldPosition", crate::test_support::ANY, 1)],
        ..crate::test_support::Tables::NONE
    };
    let mut w = World::default();
    let member = creature(&mut w);
    let stranger = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
    for o in [member, stranger] {
        w.add_command(
            o,
            CommandData {
                kind: MOVE_TO_LOCATION,
                ..CommandData::default()
            },
        );
        w.start_next(o, None);
    }
    let data: Option<&dyn crate::world::game::Data> = Some(&RESPECTS);
    let filter = |w: &World, o, r| queue::filter_move_result(w, data, o, r);
    // Not held: the move goes on.
    assert_eq!(filter(&w, member, 0), 0);
    w.party_state.hold = true;
    assert_eq!(filter(&w, member, 0), crate::game::combat::ability::DISABLED);
    assert_eq!(filter(&w, member, 2), crate::game::combat::ability::DISABLED);
    assert_eq!(filter(&w, member, 1), 1);
    assert_eq!(filter(&w, stranger, 0), 0);
    // The player's order is not held.
    w.get_mut(member).unwrap().current.as_mut().unwrap().player_issued = true;
    assert_eq!(filter(&w, member, 0), 0);
}

/// A move that ends in anything but success drops the creature's walk with no stop clip, as does every turn's end
/// (`Commands::MoveToLocationEnd` 0x00746D60, `MoveToObjectEnd` 0x00746DD0, `TurnEnd` 0x00746E10, `CCCreature::DropWalk`
/// 0x006A2A20); a move that arrived, or a wait that was cleared, asks the shared end's ordinary stop instead.
#[test]
fn a_failed_or_cleared_move_and_any_turn_drop_the_walk_but_an_arrival_does_not() {
    let mut w = World::default();
    let c = creature(&mut w);
    let done = |kind| CommandData {
        kind,
        ..CommandData::default()
    };
    for (kind, status, drops) in [
        (MOVE_TO_LOCATION, CLEARED, true),
        (MOVE_TO_OBJECT, -4, true),
        (MOVE_TO_POINTS, CLEARED, true),
        (DRIVE, CLEARED, true),
        (TURN, SUCCESSFUL, true),
        (MOVE_TO_LOCATION, SUCCESSFUL, false),
        (MOVE_TO_OBJECT, SUCCESSFUL, false),
        (WAIT, CLEARED, false),
    ] {
        w.command_ends.clear();
        w.command_ended(c, &done(kind), status, status != CLEARED);
        assert_eq!(w.walk_dropped(c), drops, "kind {kind} status {status}");
    }
}

/// Queues a command of `kind` whose int 0 is `ability` for the creature.
fn queue_with_int(w: &mut World, c: u32, kind: i32, ability: i32) {
    w.add_command(
        c,
        CommandData {
            kind,
            ints: vec![ability],
            ..CommandData::default()
        },
    );
}

/// The queue's (kind, int 0) pairs, front to back.
fn queued_kinds_and_ints(w: &World, c: u32) -> Vec<(i32, i32)> {
    w.get(c).unwrap().commands.iter().map(|q| (q.kind, q.ints[0])).collect()
}

/// `RemoveQueuedAbilityCommands` (0x0071E0D0) removes every queued USE_ABILITY (type 0x19, 0x0071E144) whose int 0 is the
/// ability (0x0071E153), wherever it stands in the queue.
#[test]
fn remove_queued_ability_commands_0x0071e0d0_drops_every_queued_use_of_the_ability() {
    let mut w = World::default();
    let c = creature(&mut w);
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    let dropped = w.remove_queued_ability_commands(c, 7);
    assert_eq!(dropped.len(), 3);
    assert!(w.get(c).unwrap().commands.is_empty());
}

/// A queued use of another ability fails the int 0 compare (`JNZ` at 0x0071E155) and stays.
#[test]
fn remove_queued_ability_commands_0x0071e0d0_keeps_other_abilities_uses() {
    let mut w = World::default();
    let c = creature(&mut w);
    queue_with_int(&mut w, c, USE_ABILITY, 9);
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    let dropped = w.remove_queued_ability_commands(c, 7);
    assert_eq!(dropped.len(), 1);
    assert_eq!(queued_kinds_and_ints(&w, c), [(USE_ABILITY, 9)]);
}

/// A queued command of another type stays even where its int 0 is the ability: only type 0x19 is read (`JNZ` at 0x0071E147).
#[test]
fn remove_queued_ability_commands_0x0071e0d0_keeps_other_commands_with_the_same_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    queue_with_int(&mut w, c, WAIT, 7);
    queue_with_int(&mut w, c, ATTACK, 7);
    let dropped = w.remove_queued_ability_commands(c, 7);
    assert!(dropped.is_empty());
    assert_eq!(queued_kinds_and_ints(&w, c), [(WAIT, 7), (ATTACK, 7)]);
}

/// Only the queue (+0x2CC) is walked (0x0071E104-0x0071E173), so a use of the ability under way is not ended: its id is
/// never handed to `ForScript_RemoveCommand`, whose current-command branch (0x0073CA00) is not reached.
#[test]
fn remove_queued_ability_commands_0x0071e0d0_leaves_the_command_under_way() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().current = Some(CommandData {
        kind: USE_ABILITY,
        ints: vec![7],
        ..CommandData::default()
    });
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    let dropped = w.remove_queued_ability_commands(c, 7);
    assert_eq!(dropped.len(), 1);
    let current = w.get(c).unwrap().current.as_ref().expect("the command under way stays");
    assert_eq!((current.kind, current.ints[0]), (USE_ABILITY, 7));
    assert!(w.get(c).unwrap().commands.is_empty());
}

/// Each removal erases one entry (`ForScript_RemoveCommand` 0x0073CA65), so the commands left keep their order.
#[test]
fn remove_queued_ability_commands_0x0071e0d0_keeps_the_order_of_what_is_left() {
    let mut w = World::default();
    let c = creature(&mut w);
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    queue_with_int(&mut w, c, USE_ABILITY, 9);
    queue_with_int(&mut w, c, WAIT, 7);
    queue_with_int(&mut w, c, USE_ABILITY, 7);
    queue_with_int(&mut w, c, USE_ABILITY, 3);
    w.remove_queued_ability_commands(c, 7);
    assert_eq!(
        queued_kinds_and_ints(&w, c),
        [(USE_ABILITY, 9), (WAIT, 7), (USE_ABILITY, 3)]
    );
}

/// `QueueCommand` (0x0073CD10) reads commands.gda's add behaviour only for an override of exactly -1 (`JNZ` at 0x0073CDF4):
/// any other value, a negative one too, is the behaviour itself, and one other than 1, 2 or 3 clears nothing.
#[test]
fn queue_command_0x0073cd10_reads_the_table_only_for_an_override_of_minus_one() {
    /// Fixture: a negative override other than -1, which AddCommand passes through.
    const NEGATIVE_OVERRIDE: i32 = -2;
    /// Fixture: the queue holding both orders, none cleared.
    const BOTH_QUEUED: usize = 2;
    let mut w = World::default();
    let c = creature(&mut w);
    let order = || CommandData {
        kind: USE_ABILITY,
        ..CommandData::default()
    };
    w.add_command(c, order());
    super::queue::queue_new_command(&mut gda(&mut w), c, order(), NEGATIVE_OVERRIDE, false);
    assert_eq!(
        w.get(c).unwrap().commands.len(),
        BOTH_QUEUED,
        "-2 is the behaviour: no clear"
    );
    // -1 reads the table: row 25 (Use Ability) hard-clears the queue before the add.
    super::queue::queue_new_command(&mut gda(&mut w), c, order(), super::queue::OVERRIDE_FROM_TABLE, false);
    assert_eq!(w.get(c).unwrap().commands.len(), 1);
}

/// A move of `kind` given to `o` and ended as `status` says: an arrival at the next step, a failure at once, a clear by
/// a hard ClearAllCommands; each through `Commands::MoveToLocationEnd` (0x00746D60).
fn end_move(w: &mut World, o: u32, kind: i32, status: i32) {
    w.add_command(
        o,
        CommandData {
            kind,
            ..CommandData::default()
        },
    );
    w.start_next(o, None);
    if status == CLEARED {
        // A hard clear (ClearAllCommands(o, TRUE)) ends the move under way as cleared.
        call(w, o, CLEAR_ALL_COMMANDS, &[O(o), I(1)]);
    } else {
        w.complete(o, status);
        w.advance_step();
    }
}

/// A command waiting behind the move, static or not.
fn waiting(is_static: bool) -> CommandData {
    CommandData {
        kind: WAIT,
        is_static,
        ..CommandData::default()
    }
}

/// A creature's move to a location, started, with a plain and a static command waiting behind it.
fn moving_with_a_queue(w: &mut World) -> u32 {
    let c = creature(w);
    w.add_command(
        c,
        CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        },
    );
    w.start_next(c, None);
    let o = w.get_mut(c).unwrap();
    o.commands.push_back(waiting(false));
    o.commands.push_back(waiting(true));
    c
}

/// `Commands::MoveToLocationEnd` (0x00746D60): a creature whose move ends in anything but success (the command's +0x50 not
/// 1, 0x00746D75) has its walk dropped (`CCCreature::DropWalk` 0x006A2A20 at 0x00746D7D), a failure and a clear alike.
#[test]
fn move_to_location_end_0x00746d60_drops_a_creatures_walk_unless_it_succeeded() {
    for status in [-4, -3, CLEARED] {
        let mut w = World::default();
        let c = creature(&mut w);
        end_move(&mut w, c, MOVE_TO_LOCATION, status);
        assert!(w.walk_dropped(c), "status {status}");
    }
}

/// `Commands::MoveToLocationEnd` (0x00746D60): a move that ended in success (status 1, the jump at 0x00746D79) does not
/// drop the walk.
#[test]
fn move_to_location_end_0x00746d60_keeps_the_walk_of_an_arrival() {
    let mut w = World::default();
    let c = creature(&mut w);
    end_move(&mut w, c, MOVE_TO_LOCATION, SUCCESSFUL);
    assert!(!w.walk_dropped(c));
}

/// `Commands::MoveToLocationEnd` (0x00746D60): an object whose creature cast (slot +0x10, 0x00746D6F) is null drops no
/// walk, whatever the status (the jump at 0x00746D73).
#[test]
fn move_to_location_end_0x00746d60_drops_no_walk_of_an_object_not_a_creature() {
    for status in [SUCCESSFUL, -4, CLEARED] {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let done = CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        };
        w.command_ended(p, &done, status, status != CLEARED);
        assert!(!w.walk_dropped(p), "status {status}");
    }
}

/// `Commands::MoveToLocationEnd` (0x00746D60): the shared end (`Commands::EndShared` 0x00746900, at 0x00746D91) runs at
/// every end, for every object and status: the move kept as the previous command and COMMAND_COMPLETE sent with its type
/// and status.
#[test]
fn move_to_location_end_0x00746d60_runs_the_shared_end_whatever_the_status() {
    for status in [SUCCESSFUL, -4, CLEARED] {
        let mut w = World::default();
        let c = creature(&mut w);
        end_move(&mut w, c, MOVE_TO_LOCATION, status);
        let previous = w.get(c).unwrap().previous.as_ref().map(|p| p.kind);
        assert_eq!(previous, Some(MOVE_TO_LOCATION), "status {status}");
        assert_eq!(completions(&mut w), [(MOVE_TO_LOCATION, status)]);
        let area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let done = CommandData {
            kind: MOVE_TO_LOCATION,
            ..CommandData::default()
        };
        w.command_ended(p, &done, status, false);
        let previous = w.get(p).unwrap().previous.as_ref().map(|p| p.kind);
        assert_eq!(previous, Some(MOVE_TO_LOCATION), "status {status}");
        assert_eq!(completions(&mut w), [(MOVE_TO_LOCATION, status)]);
    }
}

/// `CCObject::GetPreviousCommand` (0x0073C5E0) answers the command +0x2C8 holds, which `SetCurrentCommand` (0x0073CB20)
/// writes at each command's end: the latest end replaces an earlier one, on a creature as on a placeable, and the script
/// function (0x0065BE80) hands back that command, its type and arguments.
#[test]
fn get_previous_command_0x0073c5e0_answers_the_latest_ended_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for o in [c, p] {
        let first = CommandData {
            kind: WAIT,
            ..CommandData::default()
        };
        let last = CommandData {
            kind: MOVE_TO_LOCATION,
            ints: vec![3],
            ..CommandData::default()
        };
        w.command_ended(o, &first, SUCCESSFUL, false);
        let v = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(o)]).remove(0);
        assert_eq!(command(&w, &v).kind, WAIT, "object {o}");
        w.command_ended(o, &last, SUCCESSFUL, false);
        let v = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(o)]).remove(0);
        let got = command(&w, &v);
        assert_eq!((got.kind, got.ints.clone()), (MOVE_TO_LOCATION, vec![3]), "object {o}");
    }
    let _ = completions(&mut w);
}

/// `CCObject::GetPreviousCommand` (0x0073C5E0): with no command ended on the object +0x2C8 holds none, so the script
/// function (0x0065BE80) hands back an empty command (type 0), a command still under way not counting.
#[test]
fn get_previous_command_0x0073c5e0_is_empty_before_any_end() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &v).kind, 0);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    add(&mut w, c, &wait);
    w.start_next(c, None);
    assert!(w.get(c).unwrap().current.is_some());
    let v = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &v).kind, 0);
}

/// GetPreviousCommand (0x0065BE80): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065BEB2), which finds no module,
/// area or party, so for those, as for an id not there, ESI stays 0 (0x0065BEB0) and the null command (type 0) is pushed,
/// whatever command their record keeps.
#[test]
fn get_previous_command_0x0065be80_the_module_an_area_or_the_party_give_the_null_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let kept = CommandData {
        kind: WAIT,
        ..CommandData::default()
    };
    for id in [area, w.module(), w.party()] {
        if let Some(o) = w.get_mut(id) {
            o.previous = Some(kept.clone());
        }
    }
    for id in [area, w.module(), w.party(), 0x0012_3456, OBJECT_INVALID] {
        let v = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(id)]).remove(0);
        assert_eq!(command(&w, &v).kind, 0, "{id}");
    }
    // The same command kept on a creature is handed back.
    w.get_mut(c).unwrap().previous = Some(kept);
    let v = call(&mut w, c, GET_PREVIOUS_COMMAND, &[O(c)]).remove(0);
    assert_eq!(command(&w, &v).kind, WAIT);
}

/// `Commands::MoveToLocationEnd` (0x00746D60): a deactivation pending (+0x421, read at 0x00746D87) is carried out after the
/// shared end by SetActive(false) (slot +0x140 with 0, 0x00746DA9): the mark cleared, the object inactive, and what waits
/// not static dropped by its ClearAllCommands(1, 1) (0x0073C930), a static command kept.
#[test]
fn move_to_location_end_0x00746d60_deactivates_an_object_marked_to() {
    for status in [SUCCESSFUL, -4, CLEARED] {
        let mut w = World::default();
        let c = moving_with_a_queue(&mut w);
        w.get_mut(c).unwrap().deactivating = true;
        if status == CLEARED {
            let done = w.get_mut(c).unwrap().current.take().unwrap();
            w.command_ended(c, &done, CLEARED, false);
        } else {
            w.complete(c, status);
            w.advance_step();
        }
        let o = w.get(c).unwrap();
        assert!(!o.active && !o.deactivating, "status {status}");
        assert_eq!(o.commands.len(), 1, "status {status}");
        assert!(o.commands[0].is_static, "status {status}");
    }
}

/// `Commands::MoveToLocationEnd` (0x00746D60): with no deactivation pending (+0x421 clear, the jump at 0x00746D9B) the
/// object stays active and what waits behind the move is untouched.
#[test]
fn move_to_location_end_0x00746d60_leaves_an_unmarked_object_active() {
    for status in [SUCCESSFUL, -4, CLEARED] {
        let mut w = World::default();
        let c = moving_with_a_queue(&mut w);
        let done = w.get_mut(c).unwrap().current.take().unwrap();
        w.command_ended(c, &done, status, status != CLEARED);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating, "status {status}");
        assert_eq!(o.commands.len(), 2, "status {status}");
    }
}

/// `Commands::MoveToLocationEnd` (0x00746D60): the mark is read before the shared end (0x00746D87, before the call at
/// 0x00746D91) and not again: a mark set only once the end has run (as a COMPLETE handler's animated SetObjectActive(FALSE)
/// would) is not carried out by this end.
#[test]
fn move_to_location_end_0x00746d60_reads_the_mark_before_the_shared_end() {
    let mut w = World::default();
    let c = creature(&mut w);
    end_move(&mut w, c, MOVE_TO_LOCATION, -4);
    w.get_mut(c).unwrap().deactivating = true;
    let o = w.get(c).unwrap();
    assert!(o.active && o.deactivating);
}

/// `Commands::MoveToPointsEnd` (0x00746DC0) is a jump to 0x00746D60: a move through places drops the walk unless it
/// succeeded and carries out a pending deactivation, as a move to a location does.
#[test]
fn move_to_points_end_0x00746dc0_ends_as_a_move_to_a_location() {
    for (status, drops) in [(SUCCESSFUL, false), (-4, true), (CLEARED, true)] {
        let mut w = World::default();
        let c = creature(&mut w);
        let done = CommandData {
            kind: MOVE_TO_POINTS,
            ..CommandData::default()
        };
        w.get_mut(c).unwrap().deactivating = true;
        w.command_ended(c, &done, status, status != CLEARED);
        assert_eq!(w.walk_dropped(c), drops, "status {status}");
        let o = w.get(c).unwrap();
        assert!(!o.active && !o.deactivating, "status {status}");
    }
}

/// The SetActive(false) at the end (slot +0x140, 0x00746DA9) is the creature's own (`CCCreature` 0x006B5D90): a member of
/// the active party only has its mark cleared, and stays active with its queue.
#[test]
fn move_to_location_end_0x00746d60_only_clears_a_party_members_mark() {
    let mut w = World::default();
    let c = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    let o = w.get_mut(c).unwrap();
    o.deactivating = true;
    o.commands.push_back(waiting(false));
    let done = CommandData {
        kind: MOVE_TO_LOCATION,
        ..CommandData::default()
    };
    w.command_ended(c, &done, SUCCESSFUL, true);
    let o = w.get(c).unwrap();
    assert!(o.active && !o.deactivating);
    assert_eq!(o.commands.len(), 1);
}

/// Whether two vectors agree within what `Vector3::FromAngle` (0x004EAE30) is off the exact direction: its degrees go to
/// radians by the double at 0x00AF14C0, a little under pi / 180, so a quarter turn's cosine is 1.2e-6 and 390 degrees is
/// 5e-6 of a radian short of 30.
fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
}

/// `ScriptCommand::COMMANDTURN` (0x0066E9D0) pops one float and pushes one command handle (0x0066EA10, 0x0066EADA).
#[test]
fn command_turn_0x0066e9d0_pops_a_float_and_pushes_a_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let out = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]);
    assert_eq!(out.len(), 1);
    assert!(matches!(out[0], Value::Engine(Engine { kind: COMMAND, .. })));
}

/// Its type is 41 (`Command::SetType(0x29)` at 0x0066EAC5), as GetCommandType reads it.
#[test]
fn command_turn_0x0066e9d0_is_of_type_turn() {
    let mut w = World::default();
    let c = creature(&mut w);
    let turn = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]).remove(0);
    assert_eq!(command(&w, &turn).kind, TURN);
    assert_eq!(
        call(&mut w, c, crate::scripting::commands::names::GET_COMMAND_TYPE, &[turn]),
        [I(TURN)]
    );
}

/// +0xC zeroed (0x0066EACA): not static.
#[test]
fn command_turn_0x0066e9d0_is_not_static() {
    let mut w = World::default();
    let c = creature(&mut w);
    let turn = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]).remove(0);
    assert!(!command(&w, &turn).is_static);
    assert!(!command_turn(30.0).is_static);
}

/// Vector 0 is FromAngle(a) (0x004EAE30, (-sin a, cos a, 0)) with its y times -1 (0x0066EAA3): (-sin a, -cos a, 0), so 0
/// points along -y and 90 along -x.
#[test]
fn command_turn_0x0066e9d0_keeps_the_script_facings_direction_in_vector_0() {
    assert_eq!(command_turn(0.0).vectors.len(), 1);
    assert!(near(command_turn(0.0).vectors[0], Vec3::new(0.0, -1.0, 0.0)));
    assert!(near(command_turn(90.0).vectors[0], Vec3::new(-1.0, 0.0, 0.0)));
    assert!(near(command_turn(-90.0).vectors[0], Vec3::new(1.0, 0.0, 0.0)));
    assert!(near(command_turn(180.0).vectors[0], Vec3::new(0.0, 1.0, 0.0)));
    let v = command_turn(30.0).vectors[0];
    assert!(near(v, Vec3::new(-0.5, -(0.75f32).sqrt(), 0.0)));
    // The y is FromAngle's times the scale at 0x00AF0E48.
    let Vec2 { x: fx, y: fy } = Vec3::from_angle(30.0).xy();
    assert_eq!([v.x, v.y], [fx, fy * COMMAND_TURN_Y_SCALE]);
    // The script command's is the same.
    let mut w = World::default();
    let c = creature(&mut w);
    let turn = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]).remove(0);
    assert_eq!(command(&w, &turn).vectors, [v]);
}

/// Nothing but vector 0 is set on the fresh data (0x00A59E10 zeroes every array), so GetCommandFloat(turn, 0) is 0.0
/// (`CDataArrays::GetFloat` 0x00A5A250 answers FLDZ past the list).
#[test]
fn command_turn_0x0066e9d0_keeps_no_other_datum() {
    let t = command_turn(30.0);
    assert!(t.floats.is_empty() && t.ints.is_empty() && t.objects.is_empty() && t.strings.is_empty());
    assert!(t.flags.is_empty() && t.location.is_none() && t.locations.is_empty());
    let mut w = World::default();
    let c = creature(&mut w);
    let turn = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]).remove(0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_FLOAT,
            &[turn, I(0)]
        ),
        [F(0.0)]
    );
}

/// The turn carried out goes to vector 0's engine angle, atan2(-x, y) (`Vector::ToAngle` 0x004EE570): 180 minus the script
/// facing, within ToAngle's own range, whose ends are its value straight back (the float pi times the double at 0x00AF0E50,
/// a little over 180).
#[test]
fn command_turn_0x0066e9d0_turns_to_180_minus_the_script_facing() {
    for (script, engine) in [
        (0.0f32, 180.0f32),
        (30.0, 150.0),
        (90.0, 90.0),
        (-90.0, -90.0),
        (180.0, 0.0),
    ] {
        let got = crate::game::carry_out::turn_to(&command_turn(script)).to_angle();
        let off = (got - engine).rem_euclid(360.0);
        assert!(off < 1e-3 || off > 360.0 - 1e-3, "{script}: {got} for {engine}");
        let end = Vec3::new(0.0, -1.0, 0.0).to_angle().abs();
        assert!(got.abs() <= end, "{script}: {got}");
    }
}

/// The facing goes through sin and cos as given (0x004EAE57 FSINCOS): an angle past a full circle points the same way.
#[test]
fn command_turn_0x0066e9d0_takes_any_angle_by_its_direction() {
    assert!(near(command_turn(390.0).vectors[0], command_turn(30.0).vectors[0]));
    assert!(near(command_turn(-330.0).vectors[0], command_turn(30.0).vectors[0]));
}

/// The command added to a queue keeps its vector: AddCommand copies the command, and the carried-out turn reads it there.
#[test]
fn command_turn_0x0066e9d0_keeps_its_direction_through_add_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let turn = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]).remove(0);
    add(&mut w, c, &turn);
    let o = w.get(c).unwrap();
    let queued = o.current.as_ref().or(o.commands.front()).unwrap();
    assert_eq!(queued.kind, TURN);
    assert_eq!(queued.vectors, command_turn(30.0).vectors);
}

/// `CDataArrays::CDataArrays` (0x00A59E10) zeroes the seven array pointers (+0x4 to +0x1C, 0x00A59E1A-0x00A59E2C): fresh
/// data holds no int, float, object, string, flag, vector or location.
#[test]
fn c_data_arrays_0x00a59e10_starts_every_array_empty() {
    let c = CommandData::default();
    assert!(c.ints.is_empty() && c.floats.is_empty() && c.objects.is_empty() && c.strings.is_empty());
    assert!(c.flags.is_empty() && c.vectors.is_empty() && c.locations.is_empty());
    assert!(c.location.is_none());
}

/// `CDataArrays::CDataArrays` (0x00A59E10): with every array empty, each getter answers its past-the-end value at any
/// index: GetCommandInt 0, GetCommandFloat 0.0 (`CDataArrays::GetFloat` 0x00A5A250's FLDZ), GetCommandObject
/// OBJECT_INVALID (`CDataArrays::GetObject` 0x00A5A2B0), and a flag 0 (`CDataArrays::GetFlag` 0x00A5A280).
#[test]
fn c_data_arrays_0x00a59e10_fresh_data_answers_each_getters_default() {
    let mut w = World::default();
    let c = creature(&mut w);
    let fresh = CommandData::default();
    assert!((0..8).all(|i| !fresh.flag(i)));
    let id = w.keep(EngineData::Command(fresh));
    let v = Value::Engine(Engine { kind: COMMAND, id });
    for index in [0, 1, 5] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_INT,
                &[v.clone(), I(index)]
            ),
            [I(0)],
            "{index}"
        );
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[v.clone(), I(index)]
            ),
            [F(0.0)],
            "{index}"
        );
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_OBJECT,
                &[v.clone(), I(index)]
            ),
            [O(OBJECT_INVALID)],
            "{index}"
        );
    }
}

/// `CDataArrays::GetObject` (0x00A5A2B0) answers the id kept at an index inside the data's object list (VectorAt at
/// 0x00A5A2CF, the dword read at 0x00A5A2D4), as GetCommandObject reads it.
#[test]
fn get_object_0x00a5a2b0_answers_the_id_at_an_index_in_the_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let attack = call(
        &mut w,
        c,
        crate::scripting::commands::names::COMMAND_ATTACK,
        &[O(t), I(0)],
    )
    .remove(0);
    assert_eq!(command(&w, &attack).objects, [t]);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[attack, I(0)]
        ),
        [O(t)]
    );
}

/// An index at or past the list's end answers OBJECT_INVALID (`CMP`/`JNC` at 0x00A5A2CA, `OR EAX,-1` at 0x00A5A2D9); the
/// compare is unsigned, so a negative index is past the end too.
#[test]
fn get_object_0x00a5a2b0_answers_invalid_past_the_end() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let attack = call(
        &mut w,
        c,
        crate::scripting::commands::names::COMMAND_ATTACK,
        &[O(t), I(0)],
    )
    .remove(0);
    for index in [1, 2, 100, -1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_OBJECT,
                &[attack.clone(), I(index)]
            ),
            [O(OBJECT_INVALID)],
            "{index}"
        );
    }
}

/// Data with no object list or an empty one answers OBJECT_INVALID for every index, 0 too (0x00A5A2B3-0x00A5A2BC): a wait
/// keeps no object.
#[test]
fn get_object_0x00a5a2b0_answers_invalid_for_an_empty_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    assert!(command(&w, &wait).objects.is_empty());
    for index in [0, 1, -1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_OBJECT,
                &[wait.clone(), I(index)]
            ),
            [O(OBJECT_INVALID)],
            "{index}"
        );
    }
}

/// `ScriptCommand::GETCOMMANDOBJECT` (0x0066EF20): a null command (GetCurrentCommand of a creature with none under way)
/// skips the read (`JZ` at 0x0066EF77) and pushes the -1 stored first (`OR ESI, -1` at 0x0066EF44), whatever the index.
#[test]
fn get_command_object_0x0066ef20_a_null_command_answers_invalid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let null = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    for index in [0, 3, -1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_OBJECT,
                &[null.clone(), I(index)]
            ),
            [O(OBJECT_INVALID)],
            "{index}"
        );
    }
}

/// `ScriptCommand::GETCOMMANDOBJECT` (0x0066EF20): the command is popped first (0x0066EF47), then the index
/// (0x0066EF68); one object is pushed (0x0066EF8F) and the command the script holds is unchanged, only the handler's
/// copy released (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066EFAC): a second read answers the same.
#[test]
fn get_command_object_0x0066ef20_pops_the_command_then_the_index_and_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let data = CommandData {
        objects: vec![5, 9],
        ..CommandData::default()
    };
    let id = w.keep(EngineData::Command(data));
    let v = Value::Engine(Engine { kind: COMMAND, id });
    for _ in 0..2 {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_OBJECT,
                &[v.clone(), I(1)]
            ),
            [O(9)]
        );
    }
    assert_eq!(command(&w, &v).objects, [5, 9]);
}

/// Keeps an attack holding `objects` (and an int and a float, to see they are kept) and answers its script value.
fn object_command(w: &mut World, objects: &[u32]) -> Value {
    let data = CommandData {
        kind: ATTACK,
        id: 3,
        ints: vec![4],
        floats: vec![2.5],
        objects: objects.to_vec(),
        ..CommandData::default()
    };
    let id = w.keep(EngineData::Command(data));
    Value::Engine(Engine { kind: COMMAND, id })
}

/// `ScriptCommand::SETCOMMANDOBJECT` (0x0066EFC0): the command is popped first (0x0066EFEB), then the object
/// (0x0066F00B), then the index (0x0066F01F); one command is pushed (0x0066F04F).
#[test]
fn set_command_object_0x0066efc0_pops_command_object_index_and_pushes_one_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = object_command(&mut w, &[5, 9]);
    let out = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(7), I(1)],
    );
    assert_eq!(out.len(), 1);
    assert!(matches!(out[0], Value::Engine(Engine { kind: COMMAND, .. })));
    assert_eq!(command(&w, &out[0]).objects, [5, 7]);
}

/// `CDataArrays::SetObject` (0x00A5B950): an index inside the list replaces that id alone (no resize, `JC` at
/// 0x00A5B9C9; the store at 0x00A5B9F8).
#[test]
fn set_command_object_0x0066efc0_an_index_inside_replaces_that_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = object_command(&mut w, &[5, 9]);
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(7), I(0)],
    )
    .remove(0);
    assert_eq!(command(&w, &set).objects, [7, 9]);
}

/// `CDataArrays::SetObject` (0x00A5B950): an index past the end grows the list to index + 1 (`resize` at 0x00A5B9CF),
/// the gap value-initialised to the id 0, not OBJECT_INVALID, as GetCommandObject then reads it.
#[test]
fn set_command_object_0x0066efc0_past_the_end_grows_the_list_with_id_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = object_command(&mut w, &[5]);
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(7), I(3)],
    )
    .remove(0);
    assert_eq!(command(&w, &set).objects, [5, 0, 0, 7]);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[set, I(1)]
        ),
        [O(0)]
    );
}

/// `CDataArrays::SetObject` (0x00A5B950) given -1: unsigned it is past the end, `resize(0)` empties the list and the
/// value goes to the static default (0x00A5B9EF): every object reads OBJECT_INVALID afterwards.
#[test]
fn set_command_object_0x0066efc0_index_minus_1_empties_the_objects() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = object_command(&mut w, &[5, 9]);
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(7), I(-1)],
    )
    .remove(0);
    assert!(command(&w, &set).objects.is_empty());
    for index in [0, 1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_OBJECT,
                &[set.clone(), I(index)]
            ),
            [O(OBJECT_INVALID)],
            "{index}"
        );
    }
}

/// A jump to a location keeps its area as object 0 (`SetObject(0, ..)` at 0x0067012A): SetCommandObject with index 0
/// changes that area (the store at 0x00A5B9F8), and with -1 empties the list (0x00A5B9CF `resize(0)`), so the area is
/// lost and object 0 reads OBJECT_INVALID.
#[test]
fn set_command_object_0x0066efc0_a_jumps_area_is_its_object_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = jump_to_location(&mut w, c, 7, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let moved = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v.clone(), O(12), I(0)],
    )
    .remove(0);
    assert_eq!(command(&w, &moved).location.map(|l| l.area), Some(12));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[moved, I(0)]
        ),
        [O(12)]
    );
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(12), I(-1)],
    )
    .remove(0);
    assert_eq!(command(&w, &set).location.map(|l| l.area), Some(OBJECT_INVALID));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[set, I(0)]
        ),
        [O(OBJECT_INVALID)]
    );
}

/// A null command (GetCurrentCommand of a creature with none under way) skips the set (`JZ` at 0x0066F02E) and is
/// pushed as it is: type 0, no objects.
#[test]
fn set_command_object_0x0066efc0_a_null_command_is_returned_as_it_is() {
    let mut w = World::default();
    let c = creature(&mut w);
    let null = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[null, O(7), I(0)],
    )
    .remove(0);
    let back = command(&w, &set);
    assert_eq!((back.kind, back.objects.len()), (0, 0));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[set, I(0)]
        ),
        [O(OBJECT_INVALID)]
    );
}

/// The set is on the handler's copy, pushed and then released (`CommandPool::ReleaseCommand` 0x0066E3A0 at
/// 0x0066F06B): the command the script passed keeps its objects.
#[test]
fn set_command_object_0x0066efc0_leaves_the_command_passed_unchanged() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = object_command(&mut w, &[5, 9]);
    call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v.clone(), O(7), I(0)],
    );
    call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v.clone(), O(7), I(-1)],
    );
    assert_eq!(command(&w, &v).objects, [5, 9]);
}

/// Only `CDataArrays::SetObject` is called (0x0066F03D): the returned command keeps its type, id and other data.
#[test]
fn set_command_object_0x0066efc0_keeps_everything_else() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = object_command(&mut w, &[5]);
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(7), I(0)],
    )
    .remove(0);
    let back = command(&w, &set);
    assert_eq!((back.kind, back.id), (ATTACK, 3));
    assert_eq!((back.ints.as_slice(), back.floats.as_slice()), (&[4][..], &[2.5][..]));
}

/// Keeps command data holding `floats` and answers its script value.
fn float_data(w: &mut World, floats: &[f32]) -> Value {
    let data = CommandData {
        floats: floats.to_vec(),
        ..CommandData::default()
    };
    let id = w.keep(EngineData::Command(data));
    Value::Engine(Engine { kind: COMMAND, id })
}

/// `CDataArrays::GetFloat` (0x00A5A250) answers the float kept at an index inside the list, as stored (the `FLD [EAX]` at
/// 0x00A5A274 on the element `ECDynArray::At` 0x0052E7E0 finds), as GetCommandFloat reads it.
#[test]
fn get_float_0x00a5a250_answers_the_float_at_an_index_in_the_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = float_data(&mut w, &[1.5, -2.25, 0.125]);
    for (index, expected) in [(0, 1.5), (1, -2.25), (2, 0.125)] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[v.clone(), I(index)]
            ),
            [F(expected)],
            "{index}"
        );
    }
}

/// An index at or past the list's count, (end - begin) >> 2, answers 0.0 (`CMP`/`JNC` at 0x00A5A26A, `FLDZ` at
/// 0x00A5A279); the compare is unsigned, so a negative index is past the end too.
#[test]
fn get_float_0x00a5a250_answers_0_past_the_end() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = float_data(&mut w, &[1.5, -2.25]);
    for index in [2, 3, 100, -1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[v.clone(), I(index)]
            ),
            [F(0.0)],
            "{index}"
        );
    }
}

/// Data with no float list or an empty one answers 0.0 for every index, 0 too (the null checks at 0x00A5A253 and
/// 0x00A5A25A jump to the `FLDZ` at 0x00A5A279): a turn keeps no float.
#[test]
fn get_float_0x00a5a250_answers_0_for_an_empty_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    let turn = call(&mut w, c, crate::scripting::commands::names::COMMAND_TURN, &[F(30.0)]).remove(0);
    assert!(command(&w, &turn).floats.is_empty());
    for index in [0, 1, -1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[turn.clone(), I(index)]
            ),
            [F(0.0)],
            "{index}"
        );
    }
}

/// `ScriptCommand::GETCOMMANDFLOAT` (0x0066EDB0) reads the exe's layout (`CDataArrays::GetFloat` 0x00A5A250 at 0x0066EE12):
/// a wait's time is whole milliseconds in int 0 (`CommandWait` 0x0066FDB0, `SetInteger(0, ..)` at 0x0066FE83) and it keeps
/// no float, so GetCommandFloat of it answers 0.0 at every index while GetCommandInt answers the milliseconds.
#[test]
fn get_command_float_0x0066edb0_a_wait_keeps_no_float() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.5)]).remove(0);
    for index in [0, 1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[wait.clone(), I(index)]
            ),
            [F(0.0)],
            "{index}"
        );
    }
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[wait, I(0)]
        ),
        [I(1500)]
    );
}

/// A null command (GetCurrentCommand of a creature with none under way) skips the read (`JZ` at 0x0066EE08) and pushes
/// the 0.0 stored first (0x0066EDBA), whatever the index.
#[test]
fn get_command_float_0x0066edb0_a_null_command_answers_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let null = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    for index in [0, 3, -1] {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[null.clone(), I(index)]
            ),
            [F(0.0)],
            "{index}"
        );
    }
}

/// The command is popped first (0x0066EDD9), then the index (0x0066EDF9); one float is pushed (0x0066EE29) and the
/// command the script holds is unchanged, only the handler's copy released (`CommandPool::ReleaseCommand` at 0x0066EE45):
/// a second read answers the same.
#[test]
fn get_command_float_0x0066edb0_pops_the_command_then_the_index_and_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = float_data(&mut w, &[4.0, 7.5]);
    for _ in 0..2 {
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_COMMAND_FLOAT,
                &[v.clone(), I(1)]
            ),
            [F(7.5)]
        );
    }
    assert_eq!(command(&w, &v).floats, [4.0, 7.5]);
}

/// `CDataArrays::GetFlag` (0x00A5A280): a flag the array holds reads back as stored (0x00A5A2A4), one set to 1 as 1 and
/// one left before it as 0.
#[test]
fn get_flag_reads_the_flag_stored_at_the_index() {
    let mut c = CommandData::default();
    c.set_flag(3, true);
    assert_eq!((c.flag(3), c.flag(0), c.flag(2)), (true, false, false));
    c.set_flag(3, false);
    assert!(!c.flag(3));
}

/// `CDataArrays::GetFlag` (0x00A5A280): with no array, or none filled (0x00A5A285, 0x00A5A28C), every index reads 0.
#[test]
fn get_flag_of_a_command_with_no_flags_is_zero() {
    let c = CommandData::default();
    assert!((0..16).all(|i| !c.flag(i)));
    assert!(c.flags.is_empty());
}

/// `CDataArrays::GetFlag` (0x00A5A280): an index at or past the array's length (JNC 0x00A5A29C) reads 0, and the read
/// leaves the array as it was.
#[test]
fn get_flag_past_the_array_is_zero_and_grows_nothing() {
    let mut c = CommandData::default();
    c.set_flag(FLAG_RUN, true);
    let before = c.flags.clone();
    assert_eq!(before.len(), 2);
    assert!(!c.flag(2));
    assert!(!c.flag(1000));
    assert_eq!(c.flags, before);
    assert!(c.flag(FLAG_RUN));
}

/// `CDataArrays::SetFlag` (0x00A5B890): the flag written reads back (0x00A5B938 stores it at the index).
#[test]
fn set_flag_0x00a5b890_the_value_written_reads_back() {
    let mut c = CommandData::default();
    c.set_flag(2, true);
    assert!(c.flag(2));
    c.set_flag(2, false);
    assert!(!c.flag(2));
}

/// `CDataArrays::SetFlag` (0x00A5B890): an index inside the list is not resized (JC at 0x00A5B909) and only that entry
/// changes.
#[test]
fn set_flag_0x00a5b890_an_index_inside_the_list_changes_only_that_entry() {
    let mut c = CommandData {
        flags: vec![true, false, true, false],
        ..Default::default()
    };
    c.set_flag(1, true);
    assert_eq!(c.flags, vec![true, true, true, false]);
    c.set_flag(0, false);
    assert_eq!(c.flags, vec![false, true, true, false]);
}

/// `CDataArrays::SetFlag` (0x00A5B890): an index at or past the end resizes the list to index+1 (0x00A5B90B), keeping
/// the entries there and zeroing the new ones before the index.
#[test]
fn set_flag_0x00a5b890_an_index_past_the_end_grows_the_list_to_it_with_zeros() {
    let mut c = CommandData {
        flags: vec![true, true],
        ..Default::default()
    };
    c.set_flag(5, true);
    assert_eq!(c.flags, vec![true, true, false, false, false, true]);
    // At the end exactly: one entry more.
    c.set_flag(6, false);
    assert_eq!(c.flags, vec![true, true, false, false, false, true, false]);
}

/// `CDataArrays::SetFlag` (0x00A5B890): a command with no flag list gets an empty one (0x00A5B8BB), then the resize, so
/// a first write leaves index+1 entries, all zero but the one written.
#[test]
fn set_flag_0x00a5b890_a_first_write_makes_the_list_up_to_the_index() {
    let mut c = CommandData::default();
    assert!(c.flags.is_empty());
    c.set_flag(FLAG_REGOAL, true);
    assert_eq!(c.flags, vec![false, false, false, true]);
}

/// `SubAction::SubAction` (0x00742120) stores 0 in the type at +0.
#[test]
fn sub_action_0x00742120_a_new_record_has_type_zero() {
    assert_eq!(Subaction::default().kind, 0);
}

/// `SubAction::SubAction` (0x00742120) clears the byte at +4, the core flag.
#[test]
fn sub_action_0x00742120_a_new_record_has_its_core_byte_clear() {
    assert!(!Subaction::default().flag);
}

/// `SubAction::SubAction` (0x00742120) zeroes the dwords at +8..+0x1C: no interruptible byte, TimeIndex, LastTimeIndex,
/// Length or delay.
#[test]
fn sub_action_0x00742120_a_new_record_has_its_times_zero() {
    let s = Subaction::default();
    assert_eq!(
        (s.interruptable, s.elapsed_ms, s.last_ms, s.length_ms, s.delay_ms),
        (0, 0, 0, 0, 0)
    );
}

/// `SubAction::SubAction` (0x00742120) nulls the data pointer: a new record carries no data.
#[test]
fn sub_action_0x00742120_a_new_record_carries_no_data() {
    let s = Subaction::default();
    assert!(s.ints.is_empty() && s.flags.is_empty() && s.floats.is_empty() && s.objects.is_empty());
    assert!(s.strings.is_empty() && s.vectors.is_empty() && s.quaternions.is_empty());
}

/// A command of `kind` and nothing else.
fn of_kind(kind: i32) -> CommandData {
    CommandData {
        kind,
        ..CommandData::default()
    }
}

/// `CCObject::GetCurrentCommandType` (0x0073C600): an empty list (+0x2DC's head null, 0x0073C60A) answers 0, a creature's as
/// any object's.
#[test]
fn get_current_command_type_0x0073c600_answers_0_for_an_empty_list() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(current_command_type(&w, c), 0);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    assert_eq!(current_command_type(&w, p), 0);
    // A command begun and done leaves the list empty again.
    w.get_mut(c).unwrap().commands.push_back(of_kind(WAIT));
    w.start_next(c, None);
    w.get_mut(c).unwrap().current = None;
    assert_eq!(current_command_type(&w, c), 0);
}

/// 0x0073C60C: the head's type (+2) is the command under way's, whatever waits behind it.
#[test]
fn get_current_command_type_0x0073c600_answers_the_command_under_way() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().commands.push_back(of_kind(WAIT));
    w.get_mut(c).unwrap().commands.push_back(of_kind(ATTACK));
    w.start_next(c, None);
    assert_eq!(w.get(c).unwrap().current.as_ref().map(|k| k.kind), Some(WAIT));
    assert_eq!(current_command_type(&w, c), WAIT);
}

/// 0x0073C606: the word read is the command under way (the `CurrentActionQueue`'s first, +0x2DC), not the waiting list
/// (+0x2CC): with commands queued and none begun the answer is 0.
#[test]
fn get_current_command_type_0x0073c600_answers_0_with_commands_queued_and_none_begun() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().commands.push_back(of_kind(MOVE_TO_LOCATION));
    w.get_mut(c).unwrap().commands.push_back(of_kind(ATTACK));
    assert!(w.get(c).unwrap().current.is_none());
    assert_eq!(current_command_type(&w, c), 0);
}

/// 0x0073C600..0x0073C613 read and write nothing: the commands are as they were after the answer.
#[test]
fn get_current_command_type_0x0073c600_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().current = Some(of_kind(WAIT));
    w.get_mut(c).unwrap().commands.push_back(of_kind(ATTACK));
    let before: Vec<CommandData> = w.get(c).unwrap().commands.iter().cloned().collect();
    assert_eq!(current_command_type(&w, c), WAIT);
    assert_eq!(current_command_type(&w, c), WAIT);
    let o = w.get(c).unwrap();
    assert_eq!(o.current.as_ref().map(|q| q.kind), Some(WAIT));
    assert_eq!(o.commands.iter().cloned().collect::<Vec<_>>(), before);
}

/// A location value kept in the world: at `position`, its orientation vector `toward` held as it is.
fn move_place(w: &mut World, position: Vec3, toward: Vec3) -> Value {
    let id = w.keep(EngineData::Location(
        Location {
            area: OBJECT_INVALID,
            position,
            ..Location::default()
        }
        .with_vector(toward),
    ));
    Value::Engine(Engine { kind: LOCATION, id })
}

/// CommandMoveToLocation (559) of `place`, bRunToLocation `run` and bDeactivateAtEnd `deactivate`.
fn move_to_location(w: &mut World, place: Value, run: i32, deactivate: i32) -> CommandData {
    let c = creature(w);
    let v = call(
        w,
        c,
        crate::scripting::commands::names::COMMAND_MOVE_TO_LOCATION,
        &[place, I(run), I(deactivate)],
    )
    .remove(0);
    command(w, &v)
}

/// `CommandMoveToLocation` (0x0066F080): the command is a MoveToLocation, `Command::SetType(0x14)` at 0x0066F1DB.
#[test]
fn command_move_to_location_0x0066f080_makes_a_move_to_location() {
    let mut w = World::default();
    let place = move_place(&mut w, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(move_to_location(&mut w, place, 1, 0).kind, MOVE_TO_LOCATION);
}

/// `CommandMoveToLocation` (0x0066F080): flag 1 is bRunToLocation (`SetFlag(1, run)` at 0x0066F177).
#[test]
fn command_move_to_location_0x0066f080_flag_1_is_the_run() {
    let mut w = World::default();
    for run in [0, 1] {
        let place = move_place(&mut w, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(
            move_to_location(&mut w, place, run, 0).flag(FLAG_RUN),
            run == 1,
            "run {run}"
        );
    }
}

/// `CommandMoveToLocation` (0x0066F080): flag 10 is bDeactivateAtEnd (`SetFlag(10, deactivate)` at 0x0066F185).
#[test]
fn command_move_to_location_0x0066f080_flag_10_is_the_deactivate() {
    let mut w = World::default();
    for deactivate in [0, 1] {
        let place = move_place(&mut w, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
        let c = move_to_location(&mut w, place, 0, deactivate);
        assert_eq!(c.flag(FLAG_DEACTIVATE), deactivate == 1, "deactivate {deactivate}");
    }
}

/// `CommandMoveToLocation` (0x0066F080): vector 0 is the location's position (`SetVector(0)` at 0x0066F1AB).
#[test]
fn command_move_to_location_0x0066f080_keeps_the_position() {
    let mut w = World::default();
    let place = move_place(&mut w, Vec3::new(4.0, -5.0, 6.5), Vec3::new(1.0, 0.0, 0.0));
    let c = move_to_location(&mut w, place, 1, 0);
    assert_eq!(c.location.map(|l| l.position), Some(Vec3::new(4.0, -5.0, 6.5)));
}

/// `CommandMoveToLocation` (0x0066F080): vector 1 is the location's orientation vector copied raw from its +0x10 to +0x18
/// (`SetVector(1)` at 0x0066F1D2), not one rebuilt from a facing: a vector of length 2 with a z stays so, and the empty
/// one stays (0, 0, 0).
#[test]
fn command_move_to_location_0x0066f080_keeps_the_orientation_vector_raw() {
    let mut w = World::default();
    for toward in [Vec3::new(0.0, 2.0, 1.0), Vec3::ZERO] {
        let place = move_place(&mut w, Vec3::ZERO, toward);
        let c = move_to_location(&mut w, place, 1, 0);
        assert_eq!(c.location.map(|l| l.vector()), Some(toward), "{toward:?}");
    }
}

/// `CommandMoveToLocation` (0x0066F080): the location is popped first, then the run (0x0066F0FB), then the deactivate
/// (0x0066F115): a run with no deactivate and a deactivate with no run land in their own flags.
#[test]
fn command_move_to_location_0x0066f080_pops_the_run_before_the_deactivate() {
    let mut w = World::default();
    let place = move_place(&mut w, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let c = move_to_location(&mut w, place, 1, 0);
    assert!(c.flag(FLAG_RUN) && !c.flag(FLAG_DEACTIVATE));
    let place = move_place(&mut w, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let c = move_to_location(&mut w, place, 0, 1);
    assert!(!c.flag(FLAG_RUN) && c.flag(FLAG_DEACTIVATE));
}

/// `CommandMoveToLocation` (0x0066F080): a fresh `CDataArrays` (0x0066F15B) with only flags 1 and 10 and vectors 0 and 1
/// written: not static, no objects, floats or strings, and every other flag clear.
#[test]
fn command_move_to_location_0x0066f080_writes_nothing_else() {
    let mut w = World::default();
    let place = move_place(&mut w, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let c = move_to_location(&mut w, place, 1, 1);
    assert!(!c.is_static);
    assert!(c.objects.is_empty() && c.floats.is_empty() && c.strings.is_empty());
    let others: Vec<usize> = (0..c.flags.len())
        .filter(|&i| c.flag(i) && i != FLAG_RUN && i != FLAG_DEACTIVATE)
        .collect();
    assert!(others.is_empty(), "{others:?}");
}

/// CommandWait (558) of `seconds`, the command it pushes.
fn command_wait(w: &mut World, seconds: f32) -> CommandData {
    let c = creature(w);
    let v = call(w, c, COMMAND_WAIT, &[F(seconds)]).remove(0);
    command(w, &v)
}

/// `CommandWait` (0x0066FDB0): the command is a Wait, `Command::SetType(0xd)` at 0x0066FE8C.
#[test]
fn command_wait_0x0066fdb0_makes_a_wait() {
    let mut w = World::default();
    assert_eq!(command_wait(&mut w, 1.0).kind, WAIT);
}

/// `CommandWait` (0x0066FDB0): the seconds times 1000.0 (0x00AEBC00) truncated to whole milliseconds (`_ftol2_sse` at
/// 0x0066FE79): 1.5 s is 1500 ms, 0.0019 s is 1 ms and not 2, 1.2345 s is 1234 ms and not 1235.
#[test]
fn command_wait_0x0066fdb0_truncates_to_whole_milliseconds() {
    let mut w = World::default();
    for (seconds, ms) in [(1.5, 1500.0), (0.0019, 1.0), (1.2345, 1234.0)] {
        let c = command_wait(&mut w, seconds);
        assert_eq!(c.floats, [ms / crate::ai::ai_slice::MS_PER_SECOND], "{seconds}");
        assert_eq!(
            crate::game::carry_out::wait_end(&c, 10.0),
            Some(10.0 + ms / crate::ai::ai_slice::MS_PER_SECOND)
        );
    }
}

/// `CommandWait` (0x0066FDB0): a time not above 0 waits 0 (FCOM with 0 at 0x0066FE5C, JNZ at 0x0066FE65): a negative
/// time ends at once, not before now.
#[test]
fn command_wait_0x0066fdb0_a_time_not_above_0_waits_0() {
    let mut w = World::default();
    for seconds in [0.0, -2.5] {
        let c = command_wait(&mut w, seconds);
        assert_eq!(c.floats, [0.0], "{seconds}");
        assert_eq!(crate::game::carry_out::wait_end(&c, 10.0), Some(10.0), "{seconds}");
    }
}

/// `CommandWait` (0x0066FDB0): the save holds the exe's int 0, the truncated milliseconds (`SetInteger(0, ms)` at
/// 0x0066FE83), and no floats; a negative time saves 0.
#[test]
fn command_wait_0x0066fdb0_saves_the_milliseconds_as_int_0() {
    let mut w = World::default();
    for (seconds, ms) in [(1.2345, 1234), (0.0019, 1), (-3.0, 0)] {
        let saved = command_wait(&mut w, seconds).to_saved();
        assert_eq!(saved.data.ints, [ms], "{seconds}");
        assert!(saved.data.floats.is_empty(), "{seconds}");
    }
}

/// `CommandWait` (0x0066FDB0): a fresh `CDataArrays` (0x0066FE47) with only the time written: not static, and no
/// objects, strings, vectors or flags.
#[test]
fn command_wait_0x0066fdb0_writes_nothing_else() {
    let mut w = World::default();
    let c = command_wait(&mut w, 2.0);
    assert!(!c.is_static);
    assert!(c.objects.is_empty() && c.strings.is_empty() && c.vectors.is_empty() && c.flags.is_empty());
    assert!(c.location.is_none() && c.locations.is_empty());
}

/// `CommandWait` (0x0066FDB0): the saved int 0 (`SetInteger(0, ms)` at 0x0066FE83) read back is the same wait, its
/// whole milliseconds unchanged by the save.
#[test]
fn command_wait_0x0066fdb0_is_the_same_wait_after_a_save() {
    let mut w = World::default();
    let c = command_wait(&mut w, 1.2345);
    let back = CommandData::from_saved(&c.to_saved(), 0, 0.0);
    assert_eq!((back.kind, &back.floats), (WAIT, &c.floats));
    assert_eq!(back.to_saved().data.ints, [1234]);
}

/// CommandJumpToLocation (581) of a location in `area` at `position`, its orientation vector `toward` held as it is,
/// called by `c`: the command's value.
fn jump_to_location(w: &mut World, c: u32, area: u32, position: Vec3, toward: Vec3) -> Value {
    let id = w.keep(EngineData::Location(
        Location {
            area,
            position,
            ..Location::default()
        }
        .with_vector(toward),
    ));
    let place = Value::Engine(Engine { kind: LOCATION, id });
    call(w, c, COMMAND_JUMP_TO_LOCATION, &[place]).remove(0)
}

/// `CommandJumpToLocation` (0x00670010): the command is a JumpToLocation, `Command::SetType(10)` at 0x0067012F.
#[test]
fn command_jump_to_location_0x00670010_makes_a_jump_to_location() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = jump_to_location(&mut w, c, 7, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(command(&w, &v).kind, JUMP_TO_LOCATION);
}

/// `CommandJumpToLocation` (0x00670010): flag 0 set (`SetFlag(0, 1)` at 0x00670119), so the jump's GetSafeLocation is
/// asked for a reachable spot (0x007A4100 reads it with `GetFlag(0)`).
#[test]
fn command_jump_to_location_0x00670010_sets_flag_0_reachable() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = jump_to_location(&mut w, c, 7, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let jump = command(&w, &v);
    assert!(jump.flag(0));
    assert!(crate::game::carry_out::jump_reachable(&jump));
}

/// `CommandJumpToLocation` (0x00670010): vector 0 is the location's position (`SetVector(0)` at 0x006700E7), written to a
/// save as vector 0 and read back the same.
#[test]
fn command_jump_to_location_0x00670010_keeps_the_position() {
    let mut w = World::default();
    let c = creature(&mut w);
    let at = Vec3::new(4.0, -5.0, 6.5);
    let v = jump_to_location(&mut w, c, 7, at, Vec3::new(1.0, 0.0, 0.0));
    let jump = command(&w, &v);
    assert_eq!(jump.location.map(|l| l.position), Some(at));
    let saved = jump.to_saved();
    assert_eq!(saved.data.vectors.first(), Some(&at));
    let back = CommandData::from_saved(&saved, 9, 0.0);
    assert_eq!(back.location.map(|l| l.position), Some(at));
}

/// `CommandJumpToLocation` (0x00670010): vector 1 is the location's orientation vector copied raw from its +0x10 to +0x18
/// (`SetVector(1)` at 0x0067010E), not one rebuilt from a facing, and a save keeps it so.
#[test]
fn command_jump_to_location_0x00670010_keeps_the_orientation_vector_raw() {
    let mut w = World::default();
    let c = creature(&mut w);
    let toward = Vec3::new(0.0, 2.0, 1.0);
    let v = jump_to_location(&mut w, c, 7, Vec3::ZERO, toward);
    let jump = command(&w, &v);
    assert_eq!(jump.location.map(|l| l.vector()), Some(toward));
    let saved = jump.to_saved();
    assert_eq!(saved.data.vectors.get(1), Some(&toward));
    let back = CommandData::from_saved(&saved, 9, 0.0);
    assert_eq!(back.location.map(|l| l.vector()), Some(toward));
}

/// `CommandJumpToLocation` (0x00670010): object 0 is the location's area (`SetObject(0, ..)` of its +0x20 at 0x0067012A):
/// GetCommandObject(jump, 0) answers it, and a save writes it as object 0 and reads it back as the area.
#[test]
fn command_jump_to_location_0x00670010_object_0_is_the_area() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = jump_to_location(&mut w, c, 7, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[v.clone(), I(0)]
        ),
        [O(7)]
    );
    let saved = command(&w, &v).to_saved();
    assert_eq!(saved.data.objects, [7]);
    assert_eq!(
        CommandData::from_saved(&saved, 9, 0.0).location.map(|l| l.area),
        Some(7)
    );
}

/// `CommandJumpToLocation` (0x00670010): the executor (0x007A4100) takes the area from object 0 (`GetObject(0)`), so
/// SetCommandObject(jump, area, 0) sends the jump to that area, and object 0 reads it back.
#[test]
fn command_jump_to_location_0x00670010_set_object_0_moves_the_jump_area() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = jump_to_location(&mut w, c, 7, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(12), I(0)],
    )
    .remove(0);
    assert_eq!(command(&w, &set).location.map(|l| l.area), Some(12));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[set, I(0)]
        ),
        [O(12)]
    );
}

/// `CommandJumpToLocation` (0x00670010): a fresh `CDataArrays` with only vectors 0 and 1, flag 0 and object 0 written
/// (0x006700BE..0x0067012A): no ints (GetCommandInt(jump, 0) answers 0), floats or strings, not static, no other flag.
#[test]
fn command_jump_to_location_0x00670010_writes_nothing_else() {
    let mut w = World::default();
    let c = creature(&mut w);
    let v = jump_to_location(&mut w, c, 7, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[v.clone(), I(0)]
        ),
        [I(0)]
    );
    let jump = command(&w, &v);
    assert!(jump.ints.is_empty() && jump.floats.is_empty() && jump.strings.is_empty());
    assert!(!jump.is_static);
    assert!((1..jump.flags.len()).all(|i| !jump.flag(i)));
    assert!(jump.to_saved().data.ints.is_empty());
}

/// Runs VECTOR (`ScriptCommand::VECTOR` 0x0064F0A0) over `cells` (the last on top) with its three arguments.
fn run_vector(cells: Vec<Value>) -> (Result<(), String>, Vec<Value>) {
    let mut w = World::default();
    let mut ops: Vec<crate::scripting::machine::Op> =
        cells.into_iter().map(crate::scripting::machine::Op::Const).collect();
    ops.push(crate::scripting::machine::Op::Action {
        command: crate::scripting::commands::names::VECTOR,
        args: 3,
    });
    ops.push(crate::scripting::machine::Op::Retn);
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
    let mut machine = Machine::default();
    let result = machine
        .run(&script, &mut Functions::new(&mut w))
        .map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// VECTOR (0x0064F0A0): the first float popped (the script's first argument, 0x0064F0C0) is x, the second (0x0064F0DF) y,
/// the third (0x0064F0F3) z, and (x, y, z) is pushed unchanged (StackPushVector 0x0064F106), x deepest, z on top.
#[test]
fn vector_0x0064f0a0_pushes_its_three_floats_as_x_y_z() {
    let mut w = World::default();
    let c = creature(&mut w);
    let got = call(
        &mut w,
        c,
        crate::scripting::commands::names::VECTOR,
        &[F(1.5), F(-2.25), F(1e7)],
    );
    assert_eq!(got, [F(1.5), F(-2.25), F(1e7)]);
    // The cell below the three is left as it is.
    let (result, stack) = run_vector(vec![I(9), F(3.0), F(2.0), F(1.0)]);
    result.unwrap();
    assert_eq!(stack, [I(9), F(1.0), F(2.0), F(3.0)]);
}

/// VECTOR (0x0064F0A0): a pop that fails, on a cell that is not a float or an empty stack, fails the command (-0x27F,
/// 0x0064F0C9) and no vector is pushed.
#[test]
fn vector_0x0064f0a0_fails_on_a_pop_that_fails_and_pushes_nothing() {
    for bad in 0..3 {
        // x on top: cells[2] is x, cells[1] y, cells[0] z.
        let mut cells = vec![F(3.0), F(2.0), F(1.0)];
        cells[2 - bad] = I(7);
        let (result, stack) = run_vector(cells);
        assert!(result.is_err(), "argument {bad} not a float");
        assert!(stack.len() < 3, "no vector pushed: {stack:?}");
    }
    let (result, stack) = run_vector(vec![F(2.0), F(1.0)]);
    assert!(result.is_err(), "the stack runs dry at z");
    assert!(stack.is_empty());
}

/// GetAreaFromLocation (`ScriptCommand::GETAREAFROMLOCATION` 0x00650F90): the location's area (+0x20, 0x00650FBA) pushed as
/// an object as stored, whatever the id is: an area's, a creature's, OBJECT_INVALID.
#[test]
fn getareafromlocation_0x00650f90_pushes_the_locations_area_as_stored() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for stored in [area, c, OBJECT_INVALID, 12345] {
        let l = Functions::new(&mut w).keep_location(Location {
            area: stored,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 45.0,
            orientation: None,
        });
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_AREA_FROM_LOCATION,
                &[l]
            ),
            [O(stored)],
            "area {stored}"
        );
    }
    // GetLocation's location of an object reads back its area.
    let l = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_AREA_FROM_LOCATION,
            &[l]
        ),
        [O(area)]
    );
}

/// GetCommandIsPlayerIssued (`ScriptCommand::ISCOMMANDPLAYERISSUED` 0x00651090): the command's word at +0x10 (0x006510C0)
/// pushed as an int: 1 for an order QueuePlayerCommand (0x0073D060) queued, 0 for a script's own.
#[test]
fn iscommandplayerissued_0x00651090_pushes_the_commands_player_word() {
    use crate::scripting::commands::names::GET_COMMAND_IS_PLAYER_ISSUED;
    let mut w = World::default();
    let c = creature(&mut w);
    w.add_command(
        c,
        CommandData {
            kind: WAIT,
            ..CommandData::default()
        },
    );
    let order = CommandData {
        kind: ATTACK,
        ..CommandData::default()
    };
    assert!(queue_player_command(&mut Functions::new(&mut w), c, order, false));
    let kinds: Vec<i32> = w.get(c).unwrap().commands.iter().map(|q| q.kind).collect();
    assert!(kinds.contains(&WAIT) && kinds.contains(&ATTACK), "{kinds:?}");
    for (i, kind) in kinds.into_iter().enumerate() {
        let v = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(i as i32)]).remove(0);
        let want = i32::from(kind == ATTACK);
        assert_eq!(
            call(&mut w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[v]),
            [I(want)],
            "kind {kind}"
        );
    }
    // A script's command made by a constructor is not the player's.
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    assert_eq!(call(&mut w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[wait]), [I(0)]);
}

/// GetCommandIsPlayerIssued (0x00651090): a null command (pointer 0, 0x006510BC) gives 0 (0x006510BA): GetCurrentCommand with
/// none under way, and GetCommandByIndex past the queue, give one.
#[test]
fn iscommandplayerissued_0x00651090_a_null_command_gives_0() {
    use crate::scripting::commands::names::GET_COMMAND_IS_PLAYER_ISSUED;
    let mut w = World::default();
    let c = creature(&mut w);
    let none = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(call(&mut w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[none]), [I(0)]);
    let past = call(&mut w, c, GET_COMMAND_BY_INDEX, &[O(c), I(5)]).remove(0);
    assert_eq!(call(&mut w, c, GET_COMMAND_IS_PLAYER_ISSUED, &[past]), [I(0)]);
}

/// GetCommandIsPlayerIssued (0x00651090): a top cell that is not a command (StackPopEngineStructure's type check, 0x00A2F67F),
/// a location among them, or an empty stack (0x00A2F665) fails the command (-0x27F, 0x006510AE), nothing pushed.
#[test]
fn iscommandplayerissued_0x00651090_fails_on_a_cell_not_a_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let place = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    for cells in [vec![I(9), place], vec![I(9), I(1)], vec![I(9), O(c)], vec![]] {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: crate::scripting::commands::names::GET_COMMAND_IS_PLAYER_ISSUED,
            args: 1,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let result = machine.run(&script, &mut Functions::new(&mut w));
        assert!(result.is_err(), "{cells:?}");
        // A failed run puts the stack back to its start (RunLoadedScript 0x00A31DFA): no int pushed.
        assert!(machine.stack().is_empty(), "nothing pushed: {:?}", machine.stack());
    }
}

/// PopEquipSlotAndWeaponSet (`ScriptCommand::PopEquipSlotAndWeaponSet` 0x00651150): the first int popped (the script's slot,
/// 0x0065115B) is the slot, the second (0x00651174) the weapon set; CommandEquipItem keeps them as int 0 and int 1
/// (SetInteger 0x0066F9A9, 0x0066F9B7), each as given.
#[test]
fn popequipslotandweaponset_0x00651150_pops_the_slot_then_the_set() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    for (slot, set) in [(3, 1), (1, 0), (7, -1), (-4, 9)] {
        let v = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(slot), I(set)]).remove(0);
        let equip = command(&w, &v);
        assert_eq!((equip.kind, equip.ints.as_slice()), (EQUIP_ITEM, &[slot, set][..]));
        assert_eq!(equip.objects, [item]);
    }
}

/// PopEquipSlotAndWeaponSet (0x00651150): a slot or a set that is not an int, or a stack run dry, answers false (0x00651164,
/// 0x0065117B), and its callers, CommandEquipItem (0x0066F99A) and EquipItem (0x0065CE0D), fail with -0x27F, nothing pushed.
#[test]
fn popequipslotandweaponset_0x00651150_a_failed_pop_fails_the_caller() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    // Each case is its cells, the deepest first, the handler and its argument count.
    let cases: Vec<(Vec<Value>, u16, u8)> = vec![
        // CommandEquipItem(item, slot, set): the slot not an int, the set not an int, the set missing.
        (vec![I(0), F(1.0), O(item)], COMMAND_EQUIP_ITEM, 3),
        (vec![F(0.0), I(1), O(item)], COMMAND_EQUIP_ITEM, 3),
        (vec![I(1), O(item)], COMMAND_EQUIP_ITEM, 3),
        // EquipItem(creature, item, slot, set): the same.
        (
            vec![I(0), F(1.0), O(item), O(c)],
            crate::scripting::commands::names::EQUIP_ITEM,
            4,
        ),
        (
            vec![F(0.0), I(1), O(item), O(c)],
            crate::scripting::commands::names::EQUIP_ITEM,
            4,
        ),
        (
            vec![I(1), O(item), O(c)],
            crate::scripting::commands::names::EQUIP_ITEM,
            4,
        ),
    ];
    for (cells, handler, args) in cases {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action { command: handler, args });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let result = machine.run(&script, &mut Functions::new(&mut w));
        assert!(result.is_err(), "{handler} {cells:?}");
        // A failed run puts the stack back to its start (RunLoadedScript 0x00A31DFA): no command or result pushed.
        assert!(machine.stack().is_empty(), "nothing pushed: {:?}", machine.stack());
    }
    assert!(w.get(c).unwrap().equipped.is_empty(), "nothing equipped");
}

/// GetCurrentScriptName (`ScriptCommand::GETCURRENTSCRIPTNAME` 0x00654D40): the running script's name pushed as a string
/// (StackPushString 0x00654D57), the bare name the loader appends ".ncs" to (0x00A2DC10), nothing popped.
#[test]
fn getcurrentscriptname_0x00654d40_pushes_the_running_scripts_name() {
    let mut w = World::default();
    let ops = vec![
        crate::scripting::machine::Op::Const(I(7)),
        crate::scripting::machine::Op::Action {
            command: crate::scripting::commands::names::GET_CURRENT_SCRIPT_NAME,
            args: 0,
        },
        crate::scripting::machine::Op::Retn,
    ];
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("gen00pt_party", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [I(7), Value::String("gen00pt_party".into())]);
}

/// A host whose command `NEST` runs `inner` inside the script calling it, keeping what the inner run left on its stack;
/// every other command is the script functions'.
struct Nesting<'a> {
    functions: Functions<'a>,
    inner: std::sync::Arc<crate::scripting::machine::Script>,
    inner_stack: Vec<Value>,
}

/// A command number no script function has, for [`Nesting`]'s nested run.
const NEST: u16 = u16::MAX;

impl crate::scripting::machine::Host for Nesting<'_> {
    fn call(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        if command != NEST {
            return crate::scripting::machine::Host::call(&mut self.functions, m, command, args);
        }
        let inner = self.inner.clone();
        let mut machine = Machine::default();
        machine.run(&inner, self).map_err(|e| e.to_string())?;
        self.inner_stack = machine.stack().to_vec();
        Ok(())
    }
}

/// GetCurrentScriptName (0x00654D40): the name is the slot's of the script running now (VM +0x64, 0x00654D46), so a script
/// run inside another reads its own name, and its caller, once it is back, its own again.
#[test]
fn getcurrentscriptname_0x00654d40_a_nested_script_reads_its_own_name() {
    let name = || crate::scripting::machine::Op::Action {
        command: crate::scripting::commands::names::GET_CURRENT_SCRIPT_NAME,
        args: 0,
    };
    let inner = std::sync::Arc::new(crate::scripting::machine::Script::assemble(
        "inner",
        vec![name(), crate::scripting::machine::Op::Retn],
    ));
    let outer = std::sync::Arc::new(crate::scripting::machine::Script::assemble(
        "outer",
        vec![
            name(),
            crate::scripting::machine::Op::Action { command: NEST, args: 0 },
            name(),
            crate::scripting::machine::Op::Retn,
        ],
    ));
    let mut w = World::default();
    let mut host = Nesting {
        functions: Functions::new(&mut w),
        inner,
        inner_stack: Vec::new(),
    };
    let mut machine = Machine::default();
    machine.run(&outer, &mut host).unwrap();
    assert_eq!(host.inner_stack, [Value::String("inner".into())]);
    assert_eq!(
        machine.stack(),
        [Value::String("outer".into()), Value::String("outer".into())]
    );
}

/// The degrees `Vector3::ToAngle` (0x004EE570) gives for an atan2 of `turns_of_pi` times pi: the radians rounded to a
/// float, times the double at 0x00AF0E50 (`DEGREES_PER_RADIAN`, not 180 / pi: half a turn reads 180.00015), rounded again.
fn bearing(turns_of_pi: f64) -> f32 {
    let radians = (turns_of_pi * std::f64::consts::PI) as f32;
    (f64::from(radians) * crate::math::angle::DEGREES_PER_RADIAN) as f32
}

/// GetFacing(c, mirror) of a creature whose orientation (+0x130) is `v`, the float it pushes.
fn get_facing_of(v: Vec3, mirror: i32) -> f32 {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().orientation = v;
    match call(&mut w, c, GET_FACING, &[O(c), I(mirror)])[..] {
        [F(f)] => f,
        ref other => panic!("{other:?}"),
    }
}

/// GetFacing (`ScriptCommand::GETFACING` 0x00655090): with bMirrorYAxis exactly 1 the orientation's y is negated
/// (0x0065511D) before ToAngle (0x00655130), atan2(-x, y): (-1, 1) reads 135, where the engine angle is 45.
#[test]
fn getfacing_0x00655090_mirror_one_negates_y_before_to_angle() {
    let f = get_facing_of(Vec3::new(-1.0, 1.0, 0.0), 1);
    assert!((f - bearing(0.75)).abs() < 1e-4, "{f}");
    let f = get_facing_of(Vec3::new(1.0, 1.0, 0.0), 1);
    assert!((f - bearing(-0.75)).abs() < 1e-4, "{f}");
}

/// GetFacing (0x00655090): any bMirrorYAxis but exactly 1 skips the negation (`JNZ` at 0x0065511B): the engine angle.
#[test]
fn getfacing_0x00655090_other_mirror_values_give_the_engine_angle() {
    for mirror in [0, 2, -1] {
        let f = get_facing_of(Vec3::new(-1.0, 1.0, 0.0), mirror);
        assert!((f - bearing(0.25)).abs() < 1e-4, "mirror {mirror}: {f}");
    }
}

/// GetFacing (0x00655090): ToAngle of the vector itself, zero's sign kept: (0, -1) unmirrored and (0, 1) mirrored are
/// atan2(-0, -1), -180, not 180; (-0, -1) unmirrored is atan2(+0, -1), +180.
#[test]
fn getfacing_0x00655090_keeps_the_sign_of_a_zero_x() {
    let south = get_facing_of(Vec3::new(0.0, -1.0, 0.0), 0);
    assert!((south - bearing(-1.0)).abs() < 1e-4, "{south}");
    let north_mirrored = get_facing_of(Vec3::new(0.0, 1.0, 0.0), 1);
    assert!((north_mirrored - bearing(-1.0)).abs() < 1e-4, "{north_mirrored}");
    let negative_zero = get_facing_of(Vec3::new(-0.0, -1.0, 0.0), 0);
    assert!((negative_zero - bearing(1.0)).abs() < 1e-4, "{negative_zero}");
}

/// GetFacing (0x00655090): ToAngle (0x004EE570) reads x and y alone, so a tilted or long orientation gives its bearing
/// on the ground.
#[test]
fn getfacing_0x00655090_ignores_z_and_length() {
    let f = get_facing_of(Vec3::new(-2.0, 2.0, 5.0), 0);
    assert!((f - bearing(0.25)).abs() < 1e-4, "{f}");
    let f = get_facing_of(Vec3::new(-2.0, 2.0, -5.0), 1);
    assert!((f - bearing(0.75)).abs() < 1e-4, "{f}");
}

/// GetFacing (0x00655090): an id GetObjectById (0x005D5BE0) does not find pushes the -1.0 stored first (0x006550A9).
#[test]
fn getfacing_0x00655090_an_id_not_found_gives_minus_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    for mirror in [1, 0] {
        assert_eq!(call(&mut w, c, GET_FACING, &[O(9999), I(mirror)]), [F(-1.0)]);
        assert_eq!(call(&mut w, c, GET_FACING, &[O(OBJECT_INVALID), I(mirror)]), [F(-1.0)]);
    }
}

/// GetFacing (0x00655090): the module, an area and the party are no `CCObject` (`GetObjectById` 0x005D5BE0 at
/// 0x006550EF answers 0 by the slot +0x18 cast), so -1.0 whatever orientation they store.
#[test]
fn getfacing_0x00655090_an_area_the_module_or_the_party_gives_minus_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for id in [area, w.module(), w.party()] {
        if let Some(o) = w.get_mut(id) {
            o.orientation = Vec3::new(-1.0, 1.0, 0.0);
        }
        for mirror in [1, 0] {
            assert_eq!(call(&mut w, c, GET_FACING, &[O(id), I(mirror)]), [F(-1.0)], "{id}");
        }
    }
}

/// GetFacing (0x00655090): the object on top is popped first (0x006550AE), then the int (0x006550DB); a cell of another
/// type or an empty stack fails the command (-0x27F), nothing pushed.
#[test]
fn getfacing_0x00655090_a_failed_pop_fails_the_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    // Cells as pushed, the last on top.
    for cells in [vec![O(c), I(1)], vec![F(1.0), O(c)], vec![O(c), O(c)], vec![]] {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: GET_FACING,
            args: 2,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let result = machine.run(&script, &mut Functions::new(&mut w));
        assert!(result.is_err(), "{cells:?}");
        assert!(machine.stack().is_empty(), "nothing pushed: {:?}", machine.stack());
    }
    // The order: int under the object.
    w.get_mut(c).unwrap().orientation = Vec3::new(-1.0, 1.0, 0.0);
    let mut ops: Vec<crate::scripting::machine::Op> = [I(1), O(c)]
        .into_iter()
        .map(crate::scripting::machine::Op::Const)
        .collect();
    ops.push(crate::scripting::machine::Op::Action {
        command: GET_FACING,
        args: 2,
    });
    ops.push(crate::scripting::machine::Op::Retn);
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert!(
        matches!(machine.stack(), [F(f)] if (f - bearing(0.75)).abs() < 1e-4),
        "{:?}",
        machine.stack()
    );
}

/// SetFacing(c, facing, mirror) on a creature not active, which stores the direction as it is (the apply 0x00655170's
/// `SetOrientation` branch); its orientation after.
fn set_facing_stored(facing: f32, mirror: i32) -> Vec3 {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().active = false;
    assert!(
        call(&mut w, c, SET_FACING, &[O(c), F(facing), I(mirror)]).is_empty(),
        "nothing pushed"
    );
    w.get(c).unwrap().orientation
}

fn near3(a: Vec3, b: Vec3) -> bool {
    (a.x - b.x).abs() < 1e-5 && (a.y - b.y).abs() < 1e-5 && (a.z - b.z).abs() < 1e-5
}

/// SetFacing (`ScriptCommand::SETFACING` 0x006551D0): bMirrorYAxis exactly 1 takes FromAngle (0x0065523B) with y negated
/// (0x0065524E), the script facing: 0 south, 90 west, 180 north; GetFacing mirrored reads it back.
#[test]
fn setfacing_0x006551d0_mirror_one_negates_y() {
    assert!(near3(set_facing_stored(0.0, 1), Vec3::new(0.0, -1.0, 0.0)));
    assert!(near3(set_facing_stored(90.0, 1), Vec3::new(-1.0, 0.0, 0.0)));
    assert!(near3(set_facing_stored(180.0, 1), Vec3::new(0.0, 1.0, 0.0)));
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().active = false;
    call(&mut w, c, SET_FACING, &[O(c), F(30.0), I(1)]);
    assert!(matches!(call(&mut w, c, GET_FACING, &[O(c), I(1)])[..], [F(f)] if (f - 30.0).abs() < 1e-3));
}

/// SetFacing (0x006551D0): any bMirrorYAxis but exactly 1 skips the negation (`JNZ` at 0x00655248): the engine angle,
/// 0 north, 90 (-1, 0).
#[test]
fn setfacing_0x006551d0_other_mirror_values_take_the_engine_angle() {
    for mirror in [0, 2, -1] {
        assert!(
            near3(set_facing_stored(0.0, mirror), Vec3::new(0.0, 1.0, 0.0)),
            "mirror {mirror}"
        );
        assert!(
            near3(set_facing_stored(90.0, mirror), Vec3::new(-1.0, 0.0, 0.0)),
            "mirror {mirror}"
        );
    }
}

/// SetFacing (0x006551D0): the float goes to FromAngle (0x004EAE30) as given, unwrapped, and the direction is stored
/// exactly: FromAngle's own vector, y negated for 1, z 0; 270 and -90 the same direction.
#[test]
fn setfacing_0x006551d0_stores_from_angle_of_the_float_as_given() {
    for a in [0.0_f32, 30.0, -170.0, 270.0, 1000.0, -725.5] {
        let from = Vec3::from_angle(a);
        assert_eq!(set_facing_stored(a, 0), from, "{a}");
        assert_eq!(set_facing_stored(a, 1), Vec3::new(from.x, -from.y, 0.0), "{a} mirrored");
    }
    assert!(near3(set_facing_stored(270.0, 1), set_facing_stored(-90.0, 1)));
}

/// SetFacing (0x006551D0): the direction goes to the facing apply (0x00655272): an active creature turns to it on the
/// ground, so its engine angle is the direction's.
#[test]
fn setfacing_0x006551d0_hands_the_direction_to_the_apply() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(w.get(c).unwrap().is_active());
    call(&mut w, c, SET_FACING, &[O(c), F(45.0), I(0)]);
    assert!((w.get(c).unwrap().facing() - 45.0).abs() < 1e-3);
    // Script 45 is (-sin 45, -cos 45): the engine angle 135.
    call(&mut w, c, SET_FACING, &[O(c), F(45.0), I(1)]);
    assert!((w.get(c).unwrap().facing() - 135.0).abs() < 1e-3);
}

/// SetFacing (0x006551D0): an id GetObjectById does not find (0x0065526A) changes nothing, and the command succeeds
/// (0 at 0x0065527A), the script going on.
#[test]
fn setfacing_0x006551d0_an_id_not_found_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().active = false;
    let before = w.get(c).unwrap().orientation;
    for id in [9999, OBJECT_INVALID] {
        assert!(call(&mut w, c, SET_FACING, &[O(id), F(90.0), I(1)]).is_empty());
    }
    assert_eq!(w.get(c).unwrap().orientation, before);
}

/// SetFacing (0x006551D0): the object is `GetObjectById`'s (0x005D5BE0 at 0x00655263), which answers no area and no
/// module: theirs keep the orientation they had, active or not, and the command succeeds.
#[test]
fn setfacing_0x006551d0_an_area_or_the_module_is_not_turned() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    for id in [area, module] {
        for active in [false, true] {
            w.get_mut(id).unwrap().active = active;
            let before = w.get(id).unwrap().orientation;
            assert!(call(&mut w, c, SET_FACING, &[O(id), F(90.0), I(0)]).is_empty());
            assert_eq!(w.get(id).unwrap().orientation, before, "{id} active {active}");
        }
    }
}

/// SetFacing (0x006551D0): pops the object (0x006551E4), the float (0x00655203), then the int (0x00655225), pushing nothing;
/// a cell of another type or an empty stack fails the command (-0x27F).
#[test]
fn setfacing_0x006551d0_a_failed_pop_fails_the_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    // Cells as pushed, the last on top.
    for cells in [
        vec![I(1), F(0.0), I(1)],
        vec![I(1), O(c), O(c)],
        vec![F(1.0), F(0.0), O(c)],
        vec![],
    ] {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: SET_FACING,
            args: 3,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{cells:?}");
        assert!(machine.stack().is_empty(), "{:?}", machine.stack());
    }
}

/// GetPosition (`ScriptCommand::GETPOSITION` 0x00655400): a `CCObject`'s stored position (+0x120, 0x00655477) pushed as a
/// vector, x first (StackPushVector 0x00A2D6D0), z as it is.
#[test]
fn getposition_0x00655400_pushes_an_objects_position() {
    use crate::scripting::commands::names::GET_POSITION;
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    w.get_mut(c).unwrap().position = Vec3::new(1.5, -2.0, 3.25);
    w.get_mut(p).unwrap().position = Vec3::new(-7.0, 8.0, -0.5);
    assert_eq!(call(&mut w, c, GET_POSITION, &[O(c)]), [F(1.5), F(-2.0), F(3.25)]);
    assert_eq!(call(&mut w, c, GET_POSITION, &[O(p)]), [F(-7.0), F(8.0), F(-0.5)]);
}

/// GetPosition (0x00655400): the module, an area and the party are no `CCObject` (the slot +0x18 cast, 0x00655455,
/// answers 0), so (0, 0, 0) whatever they store.
#[test]
fn getposition_0x00655400_an_area_the_module_or_the_party_is_zero() {
    use crate::scripting::commands::names::GET_POSITION;
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for id in [area, w.module(), w.party()] {
        if let Some(o) = w.get_mut(id) {
            o.position = Vec3::new(4.0, 5.0, 6.0);
        }
        assert_eq!(
            call(&mut w, c, GET_POSITION, &[O(id)]),
            [F(0.0), F(0.0), F(0.0)],
            "{id}"
        );
    }
}

/// GetPosition (0x00655400): an id not found (GetGameObjectById 0, 0x0065544C) pushes the zeros stored first (0x00655409).
#[test]
fn getposition_0x00655400_an_id_not_found_is_zero() {
    use crate::scripting::commands::names::GET_POSITION;
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().position = Vec3::new(1.0, 2.0, 3.0);
    for id in [9999, OBJECT_INVALID] {
        assert_eq!(
            call(&mut w, c, GET_POSITION, &[O(id)]),
            [F(0.0), F(0.0), F(0.0)],
            "{id}"
        );
    }
}

/// GetPosition (0x00655400): one object popped, the cell under it untouched, one vector pushed; a top cell not an object
/// or an empty stack fails the command (-0x27F, 0x0065542C), nothing pushed.
#[test]
fn getposition_0x00655400_pops_one_object_or_fails() {
    use crate::scripting::commands::names::GET_POSITION;
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().position = Vec3::new(1.0, 2.0, 3.0);
    let run = |w: &mut World, cells: &[Value]| {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: GET_POSITION,
            args: 1,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let result = machine.run(&script, &mut Functions::new(w));
        (result.is_ok(), machine.stack().to_vec())
    };
    assert_eq!(run(&mut w, &[I(9), O(c)]), (true, vec![I(9), F(1.0), F(2.0), F(3.0)]));
    for cells in [vec![O(c), I(1)], vec![O(c), F(1.0)], vec![]] {
        let (ok, stack) = run(&mut w, &cells);
        assert!(!ok, "{cells:?}");
        assert!(stack.is_empty(), "nothing pushed: {stack:?}");
    }
}

/// GetLocalCommand(o, name) run by `by`: the value it pushes.
fn get_local_command(w: &mut World, by: u32, o: u32, name: &str) -> Value {
    let mut stack = call(
        w,
        by,
        crate::scripting::commands::names::GET_LOCAL_COMMAND,
        &[O(o), Value::String(name.into())],
    );
    assert_eq!(stack.len(), 1, "{stack:?}");
    stack.remove(0)
}

/// The type of the command `v` names, as GetCommandType reads it: 0 for the null command.
fn command_type(w: &mut World, by: u32, v: Value) -> Value {
    call(w, by, crate::scripting::commands::names::GET_COMMAND_TYPE, &[v]).remove(0)
}

fn stored_wait() -> CommandData {
    CommandData {
        kind: WAIT,
        ints: vec![4, 5],
        floats: vec![1.5],
        objects: vec![77],
        ..CommandData::default()
    }
}

/// GetLocalCommand (`ScriptCommand::GETLOCALCOMMAND` 0x00657500): a command stored under the name on a `CCObject` (its
/// table +0x2E0) comes back as stored (ForScript_GetLocalCommand 0x00703170, Command_copy).
#[test]
fn getlocalcommand_0x00657500_gives_back_the_stored_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("next".into(), stored_wait());
    let v = get_local_command(&mut w, c, c, "next");
    let got = command(&w, &v);
    let want = stored_wait();
    assert_eq!(
        (got.kind, got.ints, got.floats, got.objects),
        (want.kind, want.ints, want.floats, want.objects)
    );
}

/// `ForScript_GetLocalCommand` (0x00703170): `Command_copy` (0x00741F30) copies the sequence number (+0x8) and the
/// player-issued word (+0x10) as they are, so the copy is the same command to RemoveCommand and GetCommandIsPlayerIssued.
#[test]
fn for_script_get_local_command_0x00703170_keeps_the_id_and_player_mark() {
    let mut w = World::default();
    let c = creature(&mut w);
    let mut stored = stored_wait();
    stored.id = 42;
    stored.player_issued = true;
    w.get_mut(c).unwrap().locals.commands.insert("next".into(), stored);
    let v = get_local_command(&mut w, c, c, "next");
    let got = command(&w, &v);
    assert_eq!((got.id, got.player_issued), (42, true));
}

/// `StackPushEngineStructure` (0x00A2D920): one cell is pushed, of the structure's engine type (`0x10 + type` at
/// 0x00A2D952): GetLocalCommand's is a command, GetLocation's a location, each a kept value of its own.
#[test]
fn stack_push_engine_structure_0x00a2d920_pushes_one_cell_of_the_structures_type() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("next".into(), stored_wait());
    let v = get_local_command(&mut w, c, c, "next");
    assert!(
        matches!(v, Value::Engine(Engine { kind: COMMAND, id }) if id != 0),
        "{v:?}"
    );
    let stack = call(&mut w, c, GET_LOCATION, &[O(c)]);
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert!(
        matches!(stack[0], Value::Engine(Engine { kind: LOCATION, .. })),
        "{stack:?}"
    );
    // Two pushes of the same local are two cells, each its own copy.
    let again = get_local_command(&mut w, c, c, "next");
    assert_ne!(v, again);
    assert_eq!(command(&w, &v).kind, command(&w, &again).kind);
}

/// GetLocalCommand (0x00657500): an area (type 4, +0x260) and the module (type 3, +0x394) have tables of their own.
#[test]
fn getlocalcommand_0x00657500_reads_an_areas_and_the_modules_table() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let module = w.module();
    w.get_mut(area)
        .unwrap()
        .locals
        .commands
        .insert("a".into(), stored_wait());
    let mut attack = stored_wait();
    attack.kind = ATTACK;
    w.get_mut(module).unwrap().locals.commands.insert("m".into(), attack);
    let v = get_local_command(&mut w, c, area, "a");
    assert_eq!(command_type(&mut w, c, v), I(WAIT));
    let v = get_local_command(&mut w, c, module, "m");
    assert_eq!(command_type(&mut w, c, v), I(ATTACK));
    // Each its own: the area's name is not the module's.
    let v = get_local_command(&mut w, c, module, "a");
    assert_eq!(command_type(&mut w, c, v), I(0));
}

/// GetLocalCommand (0x00657500): the command pushed is a copy (Command_copy, 0x007031C2), so a SetCommandFloat on it leaves
/// the stored one as it was.
#[test]
fn getlocalcommand_0x00657500_pushes_a_copy() {
    let mut w = World::default();
    let c = creature(&mut w);
    // A move to an object, whose floats are the exe's (a wait keeps none, its time is int 0).
    let stored = CommandData {
        kind: MOVE_TO_OBJECT,
        floats: vec![1.5],
        ..CommandData::default()
    };
    w.get_mut(c).unwrap().locals.commands.insert("next".into(), stored);
    let v = get_local_command(&mut w, c, c, "next");
    let changed = call(&mut w, c, SET_COMMAND_FLOAT, &[v, F(9.0), I(0)]).remove(0);
    assert_eq!(command(&w, &changed).floats, [9.0]);
    assert_eq!(w.get(c).unwrap().locals.commands["next"].floats, [1.5]);
    let again = get_local_command(&mut w, c, c, "next");
    assert_eq!(command(&w, &again).floats, [1.5]);
}

/// GetLocalCommand (0x00657500): a name never set, an id not found, and an object with no table (the party, a world map:
/// the slot +0x18 cast fails, 0x006575E1) push the null command (0 at 0x00657626), type 0.
#[test]
fn getlocalcommand_0x00657500_gives_the_null_command_where_nothing_is_found() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let map = w.add(ObjectType::Map, "map", "map", area, Vec3::ZERO);
    let party = w.party();
    for o in [map, party] {
        if let Some(o) = w.get_mut(o) {
            o.locals.commands.insert("next".into(), stored_wait());
        }
    }
    w.get_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("next".into(), stored_wait());
    for (o, name) in [
        (c, "never"),
        (9999, "next"),
        (OBJECT_INVALID, "next"),
        (map, "next"),
        (party, "next"),
    ] {
        let v = get_local_command(&mut w, c, o, name);
        assert_eq!(command_type(&mut w, c, v), I(0), "{o} {name}");
    }
}

/// GetLocalCommand (0x00657500): only command variables (FindVariable type 9, 0x00703196): an int, float, string or object under
/// the same name is no command.
#[test]
fn getlocalcommand_0x00657500_reads_command_variables_alone() {
    let mut w = World::default();
    let c = creature(&mut w);
    let o = w.get_mut(c).unwrap();
    o.locals.ints.insert("x".into(), 3);
    o.locals.floats.insert("x".into(), 2.0);
    o.locals.strings.insert("x".into(), "s".into());
    o.locals.objects.insert("x".into(), c);
    let v = get_local_command(&mut w, c, c, "x");
    assert_eq!(command_type(&mut w, c, v), I(0));
}

/// GetLocalCommand (0x00657500): pops the object (0x0065754A) then the string (0x00657575); a cell of another type or an
/// empty stack fails the command (-0x27F), nothing pushed.
#[test]
fn getlocalcommand_0x00657500_a_failed_pop_fails_the_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    // Cells as pushed, the last on top.
    for cells in [
        vec![O(c), Value::String("x".into())],
        vec![I(1), O(c)],
        vec![Value::Resource("x".into()), O(c)],
        vec![],
    ] {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: crate::scripting::commands::names::GET_LOCAL_COMMAND,
            args: 2,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{cells:?}");
        assert!(machine.stack().is_empty(), "{:?}", machine.stack());
    }
}

/// The call GetCurrentScriptResource (308) with no arguments.
fn get_current_script_resource() -> crate::scripting::machine::Op {
    crate::scripting::machine::Op::Action {
        command: crate::scripting::commands::names::GET_CURRENT_SCRIPT_RESOURCE,
        args: 0,
    }
}

/// GetCurrentScriptResource (`ScriptCommand::GETCURRENTSCRIPTRESOURCE` 0x00654D70): one resource cell pushed
/// (StackPushResource 0x00A2D890, tag 0x60), not a string, and the cell below it untouched: nothing popped.
#[test]
fn getcurrentscriptresource_0x00654d70_pushes_one_resource_and_pops_nothing() {
    let mut w = World::default();
    let ops = vec![
        crate::scripting::machine::Op::Const(I(7)),
        get_current_script_resource(),
        crate::scripting::machine::Op::Retn,
    ];
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("gen00pt_party", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    let stack = machine.stack();
    assert_eq!(stack.len(), 2);
    assert_eq!(stack[0], I(7));
    assert!(
        matches!(stack[1], Value::Resource(_)),
        "a resource, not a string: {:?}",
        stack[1]
    );
}

/// GetCurrentScriptResource (0x00654D70): the running script's bare name with ".ncs" appended (std::operator+ with
/// L".ncs", 0x00654DBE).
#[test]
fn getcurrentscriptresource_0x00654d70_is_the_running_name_with_ncs() {
    let mut w = World::default();
    let ops = vec![get_current_script_resource(), crate::scripting::machine::Op::Retn];
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("gen00pt_party", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [Value::Resource("gen00pt_party.ncs".into())]);
}

/// GetCurrentScriptResource (0x00654D70): the name is the frame's of the script running now (VM +0x64, 0x00654DA4), so a
/// script run inside another reads its own, and the caller, once back, its own again.
#[test]
fn getcurrentscriptresource_0x00654d70_a_nested_script_reads_its_own() {
    let inner = std::sync::Arc::new(crate::scripting::machine::Script::assemble(
        "inner",
        vec![get_current_script_resource(), crate::scripting::machine::Op::Retn],
    ));
    let outer = std::sync::Arc::new(crate::scripting::machine::Script::assemble(
        "outer",
        vec![
            get_current_script_resource(),
            crate::scripting::machine::Op::Action { command: NEST, args: 0 },
            get_current_script_resource(),
            crate::scripting::machine::Op::Retn,
        ],
    ));
    let mut w = World::default();
    let mut host = Nesting {
        functions: Functions::new(&mut w),
        inner,
        inner_stack: Vec::new(),
    };
    let mut machine = Machine::default();
    machine.run(&outer, &mut host).unwrap();
    assert_eq!(host.inner_stack, [Value::Resource("inner.ncs".into())]);
    assert_eq!(
        machine.stack(),
        [Value::Resource("outer.ncs".into()), Value::Resource("outer.ncs".into())]
    );
}

/// GetCurrentScriptResource (0x00654D70): the command succeeds (0 at 0x00654E14), so the script goes on past it.
#[test]
fn getcurrentscriptresource_0x00654d70_succeeds_and_the_script_goes_on() {
    let mut w = World::default();
    let ops = vec![
        get_current_script_resource(),
        crate::scripting::machine::Op::Const(I(1)),
        crate::scripting::machine::Op::Retn,
    ];
    let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("s", ops));
    let mut machine = Machine::default();
    machine.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(machine.stack(), [Value::Resource("s.ncs".into()), I(1)]);
}

/// GetAreaFromLocation (0x00650F90): a top cell that is not a location (StackPopEngineStructure's type check, 0x00A2F67F),
/// another engine structure among them, or an empty stack (0x00A2F665) fails the command (-0x27F, 0x00650FAE), nothing pushed.
#[test]
fn getareafromlocation_0x00650f90_fails_on_a_cell_not_a_location() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
    for cells in [vec![I(9), O(c)], vec![I(9), wait], vec![I(9), I(1)], vec![]] {
        let mut ops: Vec<crate::scripting::machine::Op> = cells
            .iter()
            .cloned()
            .map(crate::scripting::machine::Op::Const)
            .collect();
        ops.push(crate::scripting::machine::Op::Action {
            command: crate::scripting::commands::names::GET_AREA_FROM_LOCATION,
            args: 1,
        });
        ops.push(crate::scripting::machine::Op::Retn);
        let script = std::sync::Arc::new(crate::scripting::machine::Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let result = machine.run(&script, &mut Functions::new(&mut w));
        assert!(result.is_err(), "{cells:?}");
        // A failed run puts the stack back to its start (RunLoadedScript 0x00A31DFA): no object pushed.
        assert!(machine.stack().is_empty(), "nothing pushed: {:?}", machine.stack());
    }
}

/// A creature in its own area at `position`, its orientation vector (+0x130) stored as `orientation`.
fn placed(w: &mut World, position: Vec3, orientation: Vec3) -> u32 {
    let c = creature(w);
    let o = w.get_mut(c).unwrap();
    o.position = position;
    o.orientation = orientation;
    c
}

/// GetLocation (0x0065B2A0): an object found by id gives its position (+0x120, copied at 0x0065B342).
#[test]
fn getlocation_0x0065b2a0_copies_the_objects_position() {
    let mut w = World::default();
    let c = placed(&mut w, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
    let l = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    assert_eq!(location(&w, &l).position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_POSITION_FROM_LOCATION,
            &[l]
        ),
        [F(1.0), F(2.0), F(3.0)]
    );
}

/// GetLocation (0x0065B2A0): an object found gives its area (+0x254, copied at 0x0065B339).
#[test]
fn getlocation_0x0065b2a0_copies_the_objects_area() {
    let mut w = World::default();
    let c = placed(&mut w, Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0));
    let area = w.get(c).unwrap().area;
    let l = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    assert_eq!(location(&w, &l).area, area);
    assert_eq!(call(&mut w, c, IS_LOCATION_VALID, &[l]), [I(1)]);
}

/// GetLocation (0x0065B2A0): the orientation vector (+0x130) is copied as it is (MOVAPS at 0x0065B34C), neither normalized
/// nor flattened, so a tilted one keeps its z, and SetLocation with it gives another object the same vector.
#[test]
fn getlocation_0x0065b2a0_copies_the_orientation_vector_raw() {
    let mut w = World::default();
    let c = placed(&mut w, Vec3::ZERO, Vec3::new(0.0, 0.6, 0.8));
    let l = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    assert_eq!(location(&w, &l).vector(), Vec3::new(0.0, 0.6, 0.8));
    assert_eq!(
        call(&mut w, c, GET_ORIENTATION_FROM_LOCATION, std::slice::from_ref(&l)),
        [F(0.0), F(0.6), F(0.8)]
    );
    // Not of unit length either: kept as stored.
    let d = placed(&mut w, Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0));
    let long = call(&mut w, d, GET_LOCATION, &[O(d)]).remove(0);
    assert_eq!(location(&w, &long).vector(), Vec3::new(0.0, 2.0, 0.0));
    // SetLocation carries the first one to another object raw.
    call(&mut w, d, SET_LOCATION, &[O(d), l]);
    assert_eq!(w.get(d).unwrap().orientation, Vec3::new(0.0, 0.6, 0.8));
}

/// A location in `area` at (1, 2, 3) with the orientation vector `v`, kept for a script.
fn oriented_location(w: &mut World, area: u32, v: Vec3) -> Value {
    Functions::new(w).keep_location(Location {
        area,
        position: Vec3::new(1.0, 2.0, 3.0),
        facing: 0.0,
        orientation: Some(v),
    })
}

/// SetLocation (0x0065B3B0): the object is `GetObjectById`'s (0x005D5BE0 at 0x0065B403), which answers none for an id not
/// there, the module or an area; then nothing is written (`JZ` at 0x0065B40C) and the call still succeeds.
#[test]
fn setlocation_0x0065b3b0_changes_nothing_for_an_id_getobjectbyid_does_not_find() {
    let mut w = World::default();
    let c = creature(&mut w);
    let here = w.get(c).unwrap().area;
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    for id in [w.module(), here] {
        let read = |w: &World| w.get(id).map(|o| (o.area, o.position, o.orientation));
        let before = read(&w);
        let l = oriented_location(&mut w, there, Vec3::new(0.0, 1.0, 0.0));
        assert!(call(&mut w, c, SET_LOCATION, &[O(id), l]).is_empty());
        assert_eq!(read(&w), before, "{id}");
    }
    // An id not in the world at all: the call succeeds too.
    let l = oriented_location(&mut w, there, Vec3::new(0.0, 1.0, 0.0));
    assert!(call(&mut w, c, SET_LOCATION, &[O(0x7FFF_0000), l]).is_empty());
}

/// SetLocation (0x0065B3B0): a location in the area the object is in (the CMP at 0x0065B419 equal) keeps it there and sets
/// its position (SetPosition, CALL 0x0065B47E) and orientation (SetOrientation, CALL 0x0065B4A3) alone.
#[test]
fn setlocation_0x0065b3b0_within_its_area_sets_the_position_and_orientation() {
    let mut w = World::default();
    let c = creature(&mut w);
    let here = w.get(c).unwrap().area;
    let l = oriented_location(&mut w, here, Vec3::new(1.0, 0.0, 0.0));
    call(&mut w, c, SET_LOCATION, &[O(c), l]);
    let o = w.get(c).unwrap();
    assert_eq!(
        (o.area, o.position, o.orientation),
        (here, Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 0.0, 0.0))
    );
}

/// SetLocation (0x0065B3B0): a location in another area (`GetAreaById` at 0x0065B428 answering) puts the object into that
/// area through its class's SetLocation (vtable +0xF8, mode 0 at 0x0065B446), at the location's position and orientation.
#[test]
fn setlocation_0x0065b3b0_moves_the_object_into_the_locations_other_area() {
    let mut w = World::default();
    let c = creature(&mut w);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let l = oriented_location(&mut w, there, Vec3::new(-1.0, 0.0, 0.0));
    call(&mut w, c, SET_LOCATION, &[O(c), l]);
    let o = w.get(c).unwrap();
    assert_eq!(
        (o.area, o.position, o.orientation),
        (there, Vec3::new(1.0, 2.0, 3.0), Vec3::new(-1.0, 0.0, 0.0))
    );
}

/// SetLocation (0x0065B3B0): a location whose area is not an area (OBJECT_INVALID, a creature's id: `GetAreaById` null,
/// `JZ` at 0x0065B42F) skips the class's SetLocation; the object stays in its own area and is still placed and turned.
#[test]
fn setlocation_0x0065b3b0_keeps_its_area_for_a_location_whose_area_is_not_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    let here = w.get(c).unwrap().area;
    let other = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    for area in [OBJECT_INVALID, other] {
        w.get_mut(c).unwrap().position = Vec3::ZERO;
        let l = oriented_location(&mut w, area, Vec3::new(0.0, -1.0, 0.0));
        call(&mut w, c, SET_LOCATION, &[O(c), l]);
        let o = w.get(c).unwrap();
        assert_eq!(
            (o.area, o.position, o.orientation),
            (here, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, -1.0, 0.0)),
            "{area}"
        );
    }
}

/// SetLocation (0x0065B3B0): the orientation vector (+0x10 of the location) is copied to +0x130 as it is (`SetOrientation`
/// 0x00694CE0, MOVAPS at 0x00694CEC): not normalised, its tilt kept, and a default location's (0, 0, 0) stored.
#[test]
fn setlocation_0x0065b3b0_stores_the_orientation_vector_as_it_is() {
    let mut w = World::default();
    let c = creature(&mut w);
    let here = w.get(c).unwrap().area;
    let l = oriented_location(&mut w, here, Vec3::new(0.0, 2.0, 0.5));
    call(&mut w, c, SET_LOCATION, &[O(c), l]);
    assert_eq!(w.get(c).unwrap().orientation, Vec3::new(0.0, 2.0, 0.5));
    let nowhere = call(&mut w, c, GET_LOCATION, &[O(OBJECT_INVALID)]).remove(0);
    call(&mut w, c, SET_LOCATION, &[O(c), nowhere]);
    assert_eq!(w.get(c).unwrap().orientation, Vec3::ZERO);
}

/// SetLocation (0x0065B3B0) acts at once and is no command: nothing between 0x0065B3B0 and 0x0065B4C6 touches the queue,
/// so within the object's area (the class's SetLocation not called, `JZ` at 0x0065B41F) a queued command stays queued and
/// none is started; and it pushes nothing to the script.
#[test]
fn setlocation_0x0065b3b0_leaves_the_command_queue_as_it_was() {
    let mut w = World::default();
    let c = creature(&mut w);
    let here = w.get(c).unwrap().area;
    w.add_command(
        c,
        CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        },
    );
    let l = oriented_location(&mut w, here, Vec3::new(0.0, 1.0, 0.0));
    assert!(call(&mut w, c, SET_LOCATION, &[O(c), l]).is_empty());
    let o = w.get(c).unwrap();
    assert_eq!(o.commands.len(), 1);
    assert_eq!(o.commands[0].kind, WAIT);
    assert!(o.current.is_none());
}

/// SetLocation (0x0065B3B0) sets the position through `CCObject::SetPosition` with force 0 (PUSH 0 at 0x0065B463, CALL
/// 0x0065B47E): a new place is stored and the creature's OnPositionChanged runs (0x006955A7), its trigger set refreshed
/// inside the call; the place it holds already returns at once (`JZ` at 0x00695568), the set left as it was, though the
/// orientation is still stored (CALL 0x0065B4A3).
#[test]
fn setlocation_0x0065b3b0_sets_the_position_unforced_running_the_position_handler_only_for_a_move() {
    use crate::math::Vec2;
    let inside = Vec3::new(0.5, 0.0, 0.0);
    let outside = Vec3::new(5.0, 0.0, 0.0);
    // A plate trigger over (-1..1, -1..1) and a living, active creature at `at`, its trigger set empty.
    let plate = |at: Vec3| {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.get_mut(hero).unwrap().active = false;
        let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(trigger).unwrap().script = "plate".into();
        w.triggers = vec![(
            trigger,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = w.add(ObjectType::Creature, "c", "c", area, at);
        let o = w.get_mut(c).unwrap();
        o.active = true;
        o.properties
            .insert((crate::game::combat::HEALTH, crate::world::properties::CURRENT), 10.0);
        (w, area, trigger, c)
    };
    let kinds = |w: &mut World, trigger: u32| -> Vec<i32> {
        std::iter::from_fn(|| w.next_given_to())
            .filter(|(to, _)| *to == trigger)
            .map(|(_, q)| q.event.kind)
            .collect()
    };
    let to_inside = |w: &mut World, area: u32| {
        Functions::new(w).keep_location(Location {
            area,
            position: inside,
            facing: 0.0,
            orientation: Some(Vec3::new(1.0, 0.0, 0.0)),
        })
    };
    // A move onto the plate: stored, and the handler finds the trigger and queues its ENTER.
    let (mut w, area, trigger, c) = plate(outside);
    let l = to_inside(&mut w, area);
    call(&mut w, c, SET_LOCATION, &[O(c), l]);
    assert_eq!(w.get(c).unwrap().position, inside);
    assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
    assert_eq!(kinds(&mut w, trigger), [crate::game::combat::aoe::ENTER]);
    // The place it stands at already: no handler, so its empty set is not refreshed; the orientation is stored all the same.
    let (mut w, area, trigger, c) = plate(inside);
    let l = to_inside(&mut w, area);
    call(&mut w, c, SET_LOCATION, &[O(c), l]);
    assert_eq!(w.get(c).unwrap().position, inside);
    assert!(w.get(c).unwrap().creature.regions.is_empty());
    assert!(kinds(&mut w, trigger).is_empty());
    assert_eq!(w.get(c).unwrap().orientation, Vec3::new(1.0, 0.0, 0.0));
}

/// GetPositionFromLocation (0x0065B4D0): the location's position (+0x0..+0x8, read at 0x0065B516 to 0x0065B52E) pushed as
/// it is (`StackPushVector` 0x0065B53F), fractions and negatives kept, nothing snapped or normalised.
#[test]
fn getpositionfromlocation_0x0065b4d0_pushes_the_position_as_stored() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let l = Functions::new(&mut w).keep_location(Location {
        area,
        position: Vec3::new(-1.25, 7.5, 0.125),
        facing: 0.0,
        orientation: None,
    });
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_POSITION_FROM_LOCATION,
            &[l]
        ),
        [F(-1.25), F(7.5), F(0.125)]
    );
}

/// GetPositionFromLocation (0x0065B4D0) reads no area (no `GetAreaById` or `GetObjectById` call in it): a location in
/// OBJECT_INVALID or in a creature's id gives its position all the same.
#[test]
fn getpositionfromlocation_0x0065b4d0_ignores_the_locations_area() {
    let mut w = World::default();
    let c = creature(&mut w);
    for area in [OBJECT_INVALID, c] {
        let l = Functions::new(&mut w).keep_location(Location {
            area,
            position: Vec3::new(4.0, 5.0, 6.0),
            facing: 0.0,
            orientation: None,
        });
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_POSITION_FROM_LOCATION,
                &[l]
            ),
            [F(4.0), F(5.0), F(6.0)],
            "{area}"
        );
    }
}

/// GetPositionFromLocation (0x0065B4D0) reads no orientation (+0x10 on is never loaded): locations at one place with other
/// facings or vectors give the same position, and a default location (GetLocation of no object, 0x007ABD00) gives (0, 0, 0).
#[test]
fn getpositionfromlocation_0x0065b4d0_ignores_the_orientation() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for (facing, orientation) in [(0.0, None), (135.0, None), (0.0, Some(Vec3::new(0.0, 0.6, 0.8)))] {
        let l = Functions::new(&mut w).keep_location(Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing,
            orientation,
        });
        assert_eq!(
            call(
                &mut w,
                c,
                crate::scripting::commands::names::GET_POSITION_FROM_LOCATION,
                &[l]
            ),
            [F(1.0), F(2.0), F(3.0)]
        );
    }
    let nowhere = call(&mut w, c, GET_LOCATION, &[O(OBJECT_INVALID)]).remove(0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_POSITION_FROM_LOCATION,
            &[nowhere]
        ),
        [F(0.0), F(0.0), F(0.0)]
    );
}

/// GetLocation (0x0065B2A0): an id not found (GetObjectById 0x005D5BE0 answering 0, the JZ at 0x0065B337) leaves the default
/// CScriptLocation (0x007ABD00): zero position and orientation, area OBJECT_INVALID; it is not valid, and its facing reads -90.
#[test]
fn getlocation_0x0065b2a0_an_id_not_found_gives_the_default_location() {
    let mut w = World::default();
    let c = placed(&mut w, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.6, 0.8));
    for id in [OBJECT_INVALID, 0x7777] {
        assert!(w.get(id).is_none());
        let l = call(&mut w, c, GET_LOCATION, &[O(id)]).remove(0);
        let got = location(&w, &l);
        assert_eq!(
            (got.area, got.position, got.vector()),
            (OBJECT_INVALID, Vec3::ZERO, Vec3::ZERO),
            "id {id}"
        );
        assert_eq!(call(&mut w, c, IS_LOCATION_VALID, std::slice::from_ref(&l)), [I(0)]);
        assert_eq!(
            call(&mut w, c, GET_FACING_FROM_LOCATION, &[l]),
            [F(exe_degrees(-std::f32::consts::FRAC_PI_2))]
        );
    }
}

/// CScriptLocation (0x007ABD00) read through the script's own getters: the area -1 (0x007ABD15) is what GetAreaFromLocation
/// answers, and the orientation's three zeros (0x007ABD0C..0x007ABD12) what GetOrientationFromLocation answers.
#[test]
fn cscriptlocation_0x007abd00_reads_back_area_invalid_and_a_zero_orientation() {
    let mut w = World::default();
    let c = placed(&mut w, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.6, 0.8));
    let l = call(&mut w, c, GET_LOCATION, &[O(OBJECT_INVALID)]).remove(0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_AREA_FROM_LOCATION,
            std::slice::from_ref(&l)
        ),
        [O(OBJECT_INVALID)]
    );
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_ORIENTATION_FROM_LOCATION,
            &[l]
        ),
        [F(0.0), F(0.0), F(0.0)]
    );
}

/// GetLocation (0x0065B2A0): one location pushed (StackPushEngineStructure at 0x0065B360) and nothing else; the object is
/// not changed.
#[test]
fn getlocation_0x0065b2a0_pushes_one_location_and_changes_nothing() {
    let mut w = World::default();
    let c = placed(&mut w, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 0.6, 0.8));
    let state = |w: &World| {
        let o = w.get(c).unwrap();
        (o.position, o.orientation, o.area)
    };
    let before = state(&w);
    let pushed = call(&mut w, c, GET_LOCATION, &[O(c)]);
    assert_eq!(pushed.len(), 1);
    assert!(matches!(pushed[0], Value::Engine(Engine { kind: LOCATION, .. })));
    assert_eq!(state(&w), before);
}

/// What `Vector3::ToAngle` (0x004EE570) answers for an arctangent of `radians`: the float times the exe's degrees per radian
/// (the double at 0x00AF0E50, `DEGREES_PER_RADIAN`, not 180 / pi), rounded to a float; so a quarter turn is 90.00008.
fn exe_degrees(radians: f32) -> f32 {
    (f64::from(radians) * crate::math::angle::DEGREES_PER_RADIAN) as f32
}

/// A location in no area whose orientation vector is `v`, kept as it is.
fn oriented(v: Vec3) -> Location {
    Location {
        area: OBJECT_INVALID,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: Some(v),
    }
}

/// GetFacingFromLocation (0x0065B630) of `l`, through the script command.
fn facing_from_location(w: &mut World, l: Location) -> f32 {
    let c = creature(w);
    let v = Functions::new(w).keep_location(l);
    let out = call(w, c, GET_FACING_FROM_LOCATION, &[v]);
    match out[..] {
        [F(f)] => f,
        _ => panic!("{out:?}"),
    }
}

/// GetFacingFromLocation (0x0065B630): ToAngle (0x004EE570) of the unit orientation with its y times -1.0 (0x0065B68C), the
/// script facing: a location made as Location (0x0065ACE0) makes it from a script facing reads that facing back, from -180 to
/// 180 (270 reads -90).
#[test]
fn getfacingfromlocation_0x0065b630_reads_the_script_facing_from_the_vector() {
    let mut w = World::default();
    for (given, read) in [(30.0, 30.0), (-120.0, -120.0), (270.0, -90.0), (90.0, 90.0)] {
        // Location's vector: FromAngle of the script facing, its y negated (0x0065ADBA).
        let mut v = Vec3::from_angle(given);
        v.y = -v.y;
        let l = oriented(v);
        let f = facing_from_location(&mut w, l);
        assert!((f - read).abs() < 1e-3, "{given}: {f}");
        // The vector's own reading, y flipped by the source's scale.
        let unit = l.vector().normalized();
        let flipped = Vec3::new(unit.x, unit.y * FACING_FROM_LOCATION_Y_SCALE, unit.z);
        assert_eq!(f, flipped.to_angle(), "{given}");
        assert_eq!(get_facing_from_location(&l), f);
    }
    // A raw vector: (-1, 0, 0) is the engine's +90, the script's 90 too (by the exe's degrees); (0, -1, 0) is the script's 0.
    assert_eq!(
        facing_from_location(&mut w, oriented(Vec3::new(-1.0, 0.0, 0.0))),
        exe_degrees(std::f32::consts::FRAC_PI_2)
    );
    assert_eq!(facing_from_location(&mut w, oriented(Vec3::new(0.0, -1.0, 0.0))), 0.0);
}

/// GetFacingFromLocation (0x0065B630): Vector3::Normalized (0x00451A30) makes an orientation of squared length 1e-6 or less
/// (1, 0, 0), so the empty one of the default location (0x007ABD00) and a tiny one each way read -90: atan2(-1, -0) is -pi/2,
/// in the exe's degrees (0x00AF0E50) -90.00008.
#[test]
fn getfacingfromlocation_0x0065b630_an_empty_orientation_reads_minus_90() {
    let mut w = World::default();
    let minus_90 = exe_degrees(-std::f32::consts::FRAC_PI_2);
    assert!((minus_90 + 90.0).abs() < 1e-3);
    assert_eq!(facing_from_location(&mut w, Location::empty()), minus_90);
    for tiny in [
        Vec3::ZERO,
        Vec3::new(0.0, 1e-4, 0.0),
        Vec3::new(0.0, -1e-4, 0.0),
        Vec3::new(0.0, 0.0, 1e-4),
    ] {
        assert_eq!(facing_from_location(&mut w, oriented(tiny)), minus_90, "{tiny:?}");
    }
    // Just past the threshold the vector is scaled, its own way read: +y reads -180, not -90.
    assert_eq!(
        facing_from_location(&mut w, oriented(Vec3::new(0.0, 0.01, 0.0))),
        exe_degrees(-std::f32::consts::PI)
    );
}

/// GetFacingFromLocation (0x0065B630): the vector is made unit in three dimensions, so neither its length nor its z
/// changes the reading.
#[test]
fn getfacingfromlocation_0x0065b630_ignores_the_length_and_the_tilt() {
    let mut w = World::default();
    let pairs = [
        (Vec3::new(0.0, 0.6, 0.8), Vec3::new(0.0, 1.0, 0.0)),
        (Vec3::new(2.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0)),
        (Vec3::new(-3.0, -3.0, 5.0), Vec3::new(-1.0, -1.0, 0.0)),
    ];
    for (a, b) in pairs {
        let (fa, fb) = (
            facing_from_location(&mut w, oriented(a)),
            facing_from_location(&mut w, oriented(b)),
        );
        assert!((fa - fb).abs() < 1e-4, "{a:?} {fa}, {b:?} {fb}");
    }
    assert_eq!(
        facing_from_location(&mut w, oriented(Vec3::new(2.0, 0.0, 0.0))),
        exe_degrees(-std::f32::consts::FRAC_PI_2)
    );
    // (-1, -1) is the script's 45.
    assert!((facing_from_location(&mut w, oriented(Vec3::new(-3.0, -3.0, 5.0))) - 45.0).abs() < 1e-3);
}

/// GetFacingFromLocation (0x0065B630): +y reads -180, not 180: the negated x is -0.0 and the flipped y -1, atan2(-0, -1) is
/// -pi (ToAngle 0x004EE570), in the exe's degrees (0x00AF0E50) -180.00015. -y reads 0.
#[test]
fn getfacingfromlocation_0x0065b630_plus_y_reads_minus_180() {
    let mut w = World::default();
    let up = facing_from_location(&mut w, oriented(Vec3::new(0.0, 1.0, 0.0)));
    assert_eq!(up, exe_degrees(-std::f32::consts::PI));
    assert!((up + 180.0).abs() < 1e-3);
    assert!(up.is_sign_negative());
    assert_eq!(facing_from_location(&mut w, oriented(Vec3::new(0.0, -1.0, 0.0))), 0.0);
}

/// GetFacingFromLocation (0x0065B630): one float pushed (StackPushFloat at 0x0065B6B0), and the location it read is not
/// changed: read twice, the same.
#[test]
fn getfacingfromlocation_0x0065b630_pushes_one_float_and_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let l = oriented(Vec3::new(0.0, 0.6, 0.8));
    let v = Functions::new(&mut w).keep_location(l);
    let first = call(&mut w, c, GET_FACING_FROM_LOCATION, std::slice::from_ref(&v));
    assert!(matches!(first[..], [F(_)]), "{first:?}");
    assert_eq!(location(&w, &v), l);
    assert_eq!(call(&mut w, c, GET_FACING_FROM_LOCATION, &[v]), first);
}

/// GetFacingFromLocation (0x0065B630): a raw orientation is read mirrored in y (the -1.0 at 0x0065B68C) before ToAngle
/// (0x004EE570, atan2(-x, y)): -x reads 90 and +x -90, and the diagonals (-1, -1) 45, (-1, 1) 135, (1, -1) -45, (1, 1) -135.
#[test]
fn getfacingfromlocation_0x0065b630_reads_a_raw_vector_mirrored_in_y() {
    let mut w = World::default();
    let quarter = exe_degrees(std::f32::consts::FRAC_PI_2);
    assert_eq!(
        facing_from_location(&mut w, oriented(Vec3::new(-1.0, 0.0, 0.0))),
        quarter
    );
    assert_eq!(
        facing_from_location(&mut w, oriented(Vec3::new(1.0, 0.0, 0.0))),
        -quarter
    );
    for (x, y, read) in [
        (-1.0, -1.0, 45.0),
        (-1.0, 1.0, 135.0),
        (1.0, -1.0, -45.0),
        (1.0, 1.0, -135.0),
    ] {
        let f = facing_from_location(&mut w, oriented(Vec3::new(x, y, 0.0)));
        assert!((f - read).abs() < 1e-3, "({x}, {y}): {f}");
    }
}

/// Sub-action 42 (`Turn` 0x007A6BA0) for a move to `l`: one run of `TurnToward` (0x007A51F0) for `object` facing `facing`
/// toward the location's way, or `Done` where it has none.
fn turn_answer(
    w: &mut World,
    object: u32,
    l: &Location,
    facing: f32,
) -> crate::game::combat::attack::turn_toward::TurnRun {
    match l.turn() {
        Some(way) => {
            crate::game::combat::attack::turn_toward::turn_toward_run(&mut Functions::new(w), object, way, facing)
        }
        None => crate::game::combat::attack::turn_toward::TurnRun::Done,
    }
}

/// `Turn` (0x007A6BA0): the way is the sub-action's vector 0, the location's orientation vector as it is (copied unfiltered by
/// `MoveToLocationStart` 0x00745630): a tilted one turns toward its ground direction; one made from a facing toward that facing.
#[test]
fn turn_0x007a6ba0_turns_toward_the_locations_orientation_vector() {
    let mut w = World::default();
    let c = creature(&mut w);
    let tilted = oriented(Vec3::new(0.6, 0.0, 1.6));
    assert_eq!(tilted.turn(), Some(Vec3::new(0.6, 0.0, 1.6)));
    // (0.6, 0) on the ground is +x, the engine's -90.
    assert_eq!(
        turn_answer(&mut w, c, &tilted, -90.0),
        crate::game::combat::attack::turn_toward::TurnRun::Done
    );
    assert_eq!(
        turn_answer(&mut w, c, &tilted, 0.0),
        crate::game::combat::attack::turn_toward::TurnRun::Turning
    );
    let faced = Location {
        facing: 30.0,
        orientation: None,
        ..oriented(Vec3::ZERO)
    };
    assert_eq!(faced.turn(), Some(Vec3::from_angle(30.0)));
    assert_eq!(
        turn_answer(&mut w, c, &faced, 30.0),
        crate::game::combat::attack::turn_toward::TurnRun::Done
    );
    assert_eq!(
        turn_answer(&mut w, c, &faced, 90.0),
        crate::game::combat::attack::turn_toward::TurnRun::Turning
    );
}

/// `Turn` (0x007A6BA0): a vector of squared length under `TURN_NO_WAY_SQUARED` in three dimensions (`TurnToward`'s compare at
/// 0x007A521F) is no turn, done at once: the empty orientation of a click's or a follow's move, and a tiny one.
#[test]
fn turn_0x007a6ba0_a_vector_of_no_length_is_no_turn() {
    let mut w = World::default();
    let c = creature(&mut w);
    for v in [Vec3::ZERO, Vec3::new(1e-4, 0.0, 0.0), Vec3::new(0.0, 1e-4, 1e-4)] {
        assert!(v.length_squared() < crate::game::combat::attack::turn_toward::TURN_NO_WAY_SQUARED);
        assert_eq!(oriented(v).turn(), None, "{v:?}");
        // TurnToward itself answers done for it, whatever the facing.
        assert_eq!(
            crate::game::combat::attack::turn_toward::turn_toward_run(&mut Functions::new(&mut w), c, v, 123.0),
            crate::game::combat::attack::turn_toward::TurnRun::Done
        );
    }
    assert_eq!(Location::empty().turn(), None);
    assert_eq!(Location::empty().unoriented().turn(), None);
}

/// `Turn` (0x007A6BA0): a vector straight up has a length (`TurnToward` measures it in three dimensions), so it is a turn:
/// its ground direction (0, 0) normalized is (1, 0, 0) (`Vector3::Normalized` 0x00451A30), the engine's -90.
#[test]
fn turn_0x007a6ba0_a_vector_straight_up_turns_toward_minus_90() {
    let mut w = World::default();
    let c = creature(&mut w);
    let up = oriented(Vec3::Z);
    assert_eq!(up.turn(), Some(Vec3::Z));
    assert_eq!(
        turn_answer(&mut w, c, &up, -90.0),
        crate::game::combat::attack::turn_toward::TurnRun::Done
    );
    for facing in [0.0, 90.0, 180.0, -88.0] {
        assert_eq!(
            turn_answer(&mut w, c, &up, facing),
            crate::game::combat::attack::turn_toward::TurnRun::Turning,
            "facing {facing}"
        );
    }
    // Any length straight up or down, the same.
    assert_eq!(
        oriented(Vec3::new(0.0, 0.0, -0.01)).turn(),
        Some(Vec3::new(0.0, 0.0, -0.01))
    );
}

/// `Turn` (0x007A6BA0) answers `TurnToward`'s own (the call at 0x007A6BF4, its EAX returned as it is): done within
/// `TURN_TOWARD_DONE` of the way on either side, turning over it.
#[test]
fn turn_0x007a6ba0_answers_done_within_a_degree_and_turning_over_it() {
    let mut w = World::default();
    let c = creature(&mut w);
    let east = oriented(Vec3::X);
    for side in [-1.0, 1.0] {
        let within = -90.0 + side * crate::game::combat::attack::turn_toward::TURN_TOWARD_DONE * 0.5;
        let over = -90.0 + side * crate::game::combat::attack::turn_toward::TURN_TOWARD_DONE * 2.0;
        assert_eq!(
            turn_answer(&mut w, c, &east, within),
            crate::game::combat::attack::turn_toward::TurnRun::Done
        );
        assert_eq!(
            turn_answer(&mut w, c, &east, over),
            crate::game::combat::attack::turn_toward::TurnRun::Turning
        );
    }
    assert_eq!(
        turn_answer(&mut w, c, &east, 90.0),
        crate::game::combat::attack::turn_toward::TurnRun::Turning
    );
}

/// `Turn` (0x007A6BA0) answers `TurnToward`'s -8 (0x007A5301) for an owner whose effects' flags have bit 2 and whose way is
/// over the degree; within the degree the same owner is still done, the effects not asked.
#[test]
fn turn_0x007a6ba0_answers_minus_8_over_a_degree_with_movement_disabled() {
    let mut w = World::default();
    let c = creature(&mut w);
    let east = oriented(Vec3::X);
    let within = -90.0 + crate::game::combat::attack::turn_toward::TURN_TOWARD_DONE * 0.5;
    let over = -90.0 + crate::game::combat::attack::turn_toward::TURN_TOWARD_DONE * 2.0;
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        flags: crate::game::combat::attack::turn_toward::FLAG_TURN_DISABLED,
        ..Default::default()
    });
    assert_eq!(
        turn_answer(&mut w, c, &east, within),
        crate::game::combat::attack::turn_toward::TurnRun::Done
    );
    assert_eq!(
        turn_answer(&mut w, c, &east, over),
        crate::game::combat::attack::turn_toward::TurnRun::Disabled
    );
    assert_eq!(crate::game::combat::attack::turn_toward::TURN_DISABLED, -8);
}

/// A creature alive in `here`, with `there` a second area: (creature, here, there).
fn creature_in_two_areas(w: &mut World) -> (u32, u32, u32) {
    let here = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let there = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", here, Vec3::ZERO);
    w.set_dead_for_test(c, false);
    (c, here, there)
}

/// The class's SetLocation of `object` with mode 0.
fn place(w: &mut World, object: u32, area: u32, at: Vec3) {
    crate::game::commands::script_commands::set_location(
        &mut Functions::new(w),
        object,
        area,
        at,
        SET_LOCATION_MODE_MOVE,
    );
}

/// `CCCreature::SetLocation` (0x006B6BC0): a creature given an area other than its own (0x006B6C07) whose first-entry flag
/// (+0xC54) is 0 (0x006B6C13) gets EVENT_TYPE_SPAWN queued (0x006B6C7F), its creator and target itself, and the flag is
/// set to 1 (0x006B6C87); a later entry to another area queues none.
#[test]
fn creature_set_location_0x006b6bc0_spawns_on_the_first_entry_to_another_area() {
    use crate::scripting::events::SPAWN;
    let mut w = World::default();
    let (c, _, there) = creature_in_two_areas(&mut w);
    w.get_mut(c).unwrap().state.remove(crate::world::area_objects::SPAWNED);
    place(&mut w, c, there, Vec3::ZERO);
    assert!(w.has_queued(SPAWN));
    assert_eq!(
        w.get(c).unwrap().state.get(crate::world::area_objects::SPAWNED),
        Some(&1)
    );
    let spawn = std::iter::from_fn(|| w.next_given())
        .find(|q| q.event.kind == SPAWN)
        .unwrap();
    assert_eq!((spawn.event.creator, spawn.event.target), (c, c));
    let other = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
    place(&mut w, c, other, Vec3::ZERO);
    assert!(!w.has_queued(SPAWN), "the flag is 1 now");
}

/// `CCCreature::SetLocation` (0x006B6BC0): with the event switched off (`IsEventEnabled(3)` 0x00698490 not 1, 0x006B6C21)
/// no SPAWN is queued, but the first-entry flag is set all the same (0x006B6C87).
#[test]
fn creature_set_location_0x006b6bc0_a_disabled_spawn_still_sets_the_flag() {
    use crate::scripting::events::SPAWN;
    let mut w = World::default();
    let (c, _, there) = creature_in_two_areas(&mut w);
    w.get_mut(c).unwrap().state.remove(crate::world::area_objects::SPAWNED);
    w.get_mut(c).unwrap().disabled_events.insert(SPAWN);
    place(&mut w, c, there, Vec3::ZERO);
    assert!(!w.has_queued(SPAWN));
    assert_eq!(
        w.get(c).unwrap().state.get(crate::world::area_objects::SPAWNED),
        Some(&1)
    );
}

/// `CCCreature::SetLocation` (0x006B6BC0): the area it is in already (`CMP EAX, EDI; JZ` at 0x006B6C07) or no area
/// (0x006B6BF5) skips the SPAWN test: none queued and the flag left 0.
#[test]
fn creature_set_location_0x006b6bc0_no_spawn_in_its_own_area_or_with_no_area() {
    use crate::scripting::events::SPAWN;
    let mut w = World::default();
    let (c, here, _) = creature_in_two_areas(&mut w);
    w.get_mut(c).unwrap().state.remove(crate::world::area_objects::SPAWNED);
    place(&mut w, c, here, Vec3::new(1.0, 0.0, 0.0));
    place(&mut w, c, OBJECT_INVALID, Vec3::ZERO);
    assert!(!w.has_queued(SPAWN));
    assert_eq!(
        w.get(c)
            .unwrap()
            .state
            .get(crate::world::area_objects::SPAWNED)
            .copied()
            .unwrap_or(0),
        0
    );
}

/// `CCCreature::SetLocation` (0x006B6BC0): each area of effect attached to the creature is taken to its new area and place
/// (the loop's slot 0xF8 at 0x006B6D19, `ReattachAreasOfEffect` 0x006B3070 at 0x006B6D39).
#[test]
fn creature_set_location_0x006b6bc0_carries_its_attached_areas_of_effect() {
    /// Fixture: the place in the new area.
    const AT: Vec3 = Vec3::new(4.0, 5.0, 0.0);
    let mut w = World::default();
    let (c, here, there) = creature_in_two_areas(&mut w);
    let aoe = w.add(ObjectType::AreaOfEffect, "", "", here, Vec3::ZERO);
    w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
        shape: b'S',
        radius: 3.0,
        heartbeat_pending: false,
        owner: c,
        ..crate::game::combat::aoe::AoeData::default()
    });
    place(&mut w, c, there, AT);
    let o = w.get(aoe).unwrap();
    assert_eq!((o.area, o.position), (there, AT));
}

/// `CCCreature::SetupMovementPath` (0x006A2A40, CALL 0x006B6D22): the movement controller takes the model holder's level as
/// it is then (0x006A2AB5): none (the holder's -1) before any band was handed to it, else the level its band draws.
#[test]
fn creature_set_location_0x006b6bc0_sets_up_the_movement_path_with_the_models_level() {
    /// Fixture: the band handed to the model.
    const BAND: i32 = 2;
    let mut w = World::default();
    let (c, here, there) = creature_in_two_areas(&mut w);
    place(&mut w, c, here, Vec3::ZERO);
    assert_eq!(w.movement_path_setups, [(c, None)]);
    crate::rendering::lod_band::set_band(&mut w, c, Some(BAND));
    let level = crate::rendering::lod_band::band(&w, c);
    assert!(level.is_some());
    w.movement_path_setups.clear();
    place(&mut w, c, there, Vec3::ZERO);
    assert_eq!(w.movement_path_setups, [(c, level)]);
}

/// Fixture: the ground's height.
const GROUND_Z: f32 = 5.0;

/// A host whose ground stands at [`GROUND_Z`] everywhere.
fn ground() -> crate::test_support::Collision {
    crate::test_support::Collision {
        ground: Some(GROUND_Z),
        ..crate::test_support::Collision::default()
    }
}

/// A creature of the given appearance put into another area at (1, 2, 0) under the [`ground`] host: its position after.
fn placed_on_ground(appearance: i32) -> Vec3 {
    let mut w = World::default();
    let (c, _, there) = creature_in_two_areas(&mut w);
    w.get_mut(c).unwrap().appearance = appearance;
    let data = ground();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    crate::game::commands::script_commands::set_location(
        &mut f,
        c,
        there,
        Vec3::new(1.0, 2.0, 0.0),
        SET_LOCATION_MODE_MOVE,
    );
    w.get(c).unwrap().position
}

/// `CCCreature::SetLocation` (0x006B6BC0): a creature in an area with an appearance (+0x7B0's +0x58, 0x006B6DB0) has its
/// physics controller made again (0x006B6DC4), which outside the loading mode snaps it to the ground (`SnapToGround(1)`
/// 0x006B1790), even put into another area, where `CCObject::SetLocation` snaps nothing.
#[test]
fn creature_set_location_0x006b6bc0_snaps_a_creature_with_an_appearance_to_the_ground() {
    assert_eq!(placed_on_ground(1), Vec3::new(1.0, 2.0, GROUND_Z));
}

/// `CCCreature::SetLocation` (0x006B6BC0): appearance 0 (`TEST AX, AX; JZ` at 0x006B6DB0) makes no physics controller and
/// no snap: the creature stands where it was put.
#[test]
fn creature_set_location_0x006b6bc0_no_snap_without_an_appearance() {
    assert_eq!(placed_on_ground(0), Vec3::new(1.0, 2.0, 0.0));
}

/// `CCCreature::SetLocation` (0x006B6BC0): with an area given and a pool reference (+0xB60, 0x006B6DF7) the creature joins
/// that area's pool of its name (`CCArea::AddPooledObject` 0x00687360, CALL 0x006B6E26), once however often it is placed;
/// with no area given (0x006B6DF5) no pool changes.
#[test]
fn creature_set_location_0x006b6bc0_joins_the_areas_pool() {
    let mut w = World::default();
    let (c, here, there) = creature_in_two_areas(&mut w);
    w.ensure_pool_ref(c, "hurlock");
    place(&mut w, c, there, Vec3::ZERO);
    place(&mut w, c, there, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(w.pool(there, "hurlock"), Some(&[c][..]));
    assert_eq!(w.pool(here, "hurlock"), None);
    let d = w.add(ObjectType::Creature, "d", "d", here, Vec3::ZERO);
    w.ensure_pool_ref(d, "genlock");
    place(&mut w, d, OBJECT_INVALID, Vec3::ZERO);
    assert_eq!(w.pool(here, "genlock"), None);
}

/// `CCCreature::SetLocation` (0x006B6BC0): a creature with no pool reference (`CMP [ESI+0xB60], 0; JZ` at 0x006B6E04)
/// joins no pool.
#[test]
fn creature_set_location_0x006b6bc0_no_pool_without_a_reference() {
    let mut w = World::default();
    let (c, _, there) = creature_in_two_areas(&mut w);
    place(&mut w, c, there, Vec3::ZERO);
    assert_eq!(w.pool(there, "c"), None);
}

/// `CCCreature::SetLocation` (0x006B6BC0): the map icon's place (+0xD10) is set to the creature's own (+0x120, the `MOVAPS`
/// at 0x006B6E43), so the map draws it there at once, not gliding from where it was drawn last.
#[test]
fn creature_set_location_0x006b6bc0_puts_the_map_icon_at_the_creature() {
    let mut w = World::default();
    let (c, _, there) = creature_in_two_areas(&mut w);
    w.map_icons.insert(c, Some((3.0, 3.0)));
    place(&mut w, c, there, Vec3::new(1.0, 2.0, 0.0));
    assert_eq!(w.map_icons.get(&c), Some(&Some((1.0, 2.0))));
    let shown = w.map_icons.get_mut(&c).unwrap();
    let drawn = crate::gui::panels::map::update_map_icon_position(shown, (1.0, 2.0), 0.1, false);
    assert_eq!(drawn, (1.0, 2.0));
}

/// Fixture: the one safe place the search finds, inside the trigger of the test below.
const SAFE_SPOT: Vec3 = Vec3::new(0.5, 0.0, 0.0);

/// A host whose snap search always finds [`SAFE_SPOT`].
fn safe_spot() -> crate::test_support::Collision {
    crate::test_support::Collision {
        snap: Some(Some(SAFE_SPOT)),
        ..crate::test_support::Collision::default()
    }
}

/// `CCCreature::SetLocation` (0x006B6BC0): the forced snap of the physics controller made again (0x006B6DC4) moves the
/// creature through `SnapToGround`'s own `SetPosition(spot, 0)` (CALL 0x006B18FD), whose `OnPositionChanged` has the flag
/// 0 and so ends with `RefreshTriggerMembership` (0x006B610A): a trigger the safe place lies in holds the creature at once,
/// though the place it was given lies outside it. The map icon is at the place it landed (0x006B6E43).
#[test]
fn creature_set_location_0x006b6bc0_a_snap_that_moves_it_refreshes_its_triggers() {
    use crate::math::Vec2;
    /// Fixture: the place given, outside the trigger.
    const GIVEN: Vec3 = Vec3::new(5.0, 0.0, 0.0);
    let mut w = World::default();
    let (c, _, there) = creature_in_two_areas(&mut w);
    w.get_mut(c).unwrap().appearance = 1;
    let trigger = w.add(ObjectType::Trigger, "t", "t", there, Vec3::ZERO);
    w.triggers = vec![(
        trigger,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    )];
    let data = safe_spot();
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    crate::game::commands::script_commands::set_location(&mut f, c, there, GIVEN, SET_LOCATION_MODE_MOVE);
    assert_eq!(w.get(c).unwrap().position, SAFE_SPOT);
    assert_eq!(w.get(c).unwrap().creature.regions, [trigger]);
    assert_eq!(w.map_icons.get(&c), Some(&Some((SAFE_SPOT.x, SAFE_SPOT.y))));
}

/// A script that pushes the int 7, then `cells` (the last pushed is the first popped), then calls CommandAttack with
/// two arguments, OBJECT_SELF `caller`: whether the run ended without an error, and the stack it leaves.
fn command_attack_run(w: &mut World, caller: u32, cells: Vec<Value>) -> (bool, Vec<Value>) {
    use crate::scripting::machine::{Op, Script};
    let mut ops = vec![Op::Const(I(7))];
    ops.extend(cells.into_iter().map(Op::Const));
    ops.push(Op::Action {
        command: COMMAND_ATTACK,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let run = machine.run(&script, &mut Functions::new(w)).is_ok();
    (run, machine.stack().to_vec())
}

/// CommandAttack(target, forced) as a script calls it: the command it pushes.
fn command_attack(w: &mut World, caller: u32, target: u32, forced: i32) -> Value {
    call(w, caller, COMMAND_ATTACK, &[O(target), I(forced)]).remove(0)
}

/// 0x0066E749 pops the object, 0x0066E782 the int, and 0x0066E80D pushes one command over the cell beneath.
#[test]
fn command_attack_0x0066e710_pops_the_target_then_the_int_and_pushes_one_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let (run, stack) = command_attack_run(&mut w, c, vec![I(2), O(t)]);
    assert!(run);
    assert_eq!(stack.len(), 2, "{stack:?}");
    assert_eq!(stack[0], I(7));
    assert_eq!(command(&w, &stack[1]).objects, [t]);
}

/// `Command::SetType(1)` at 0x0066E7FC: the command is an attack, as GetCommandType answers it.
#[test]
fn command_attack_0x0066e710_makes_a_command_of_type_attack() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let attack = command_attack(&mut w, c, t, 0);
    assert_eq!(command(&w, &attack).kind, ATTACK);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_TYPE,
            &[attack]
        ),
        [I(ATTACK)]
    );
}

/// `SetObject(0, target)` at 0x0066E7E5 and `SetInteger(2, forced)` at 0x0066E7F3: object 0 is the target, and the
/// forced result is the one the attack under way reads (its nForcedResult).
#[test]
fn command_attack_0x0066e710_keeps_the_target_as_object_0_and_the_forced_result() {
    use crate::game::combat::attack::RESULT_MISS;
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let attack = command_attack(&mut w, c, t, RESULT_MISS);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[attack.clone(), I(0)]
        ),
        [O(t)]
    );
    let data = command(&w, &attack);
    w.get_mut(c).unwrap().current = Some(data);
    assert_eq!(crate::game::combat::attack::swing::forced_result(&w, c), RESULT_MISS);
}

/// The exe's data layout, as a save keeps it: object 0 the target and int 2 the forced result (0x0066E7E5, 0x0066E7F3),
/// which a save's command reads back as the same forced result.
#[test]
fn command_attack_0x0066e710_saves_the_forced_result_as_int_2() {
    use crate::game::combat::attack::RESULT_MISS;
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let v = command_attack(&mut w, c, t, RESULT_MISS);
    let saved = command(&w, &v).to_saved();
    assert_eq!(saved.data.ints.get(2), Some(&RESULT_MISS));
    assert_eq!(saved.data.objects.first(), Some(&t));
    let back = CommandData::from_saved(&saved, w.module(), 0.0);
    w.get_mut(c).unwrap().current = Some(back);
    assert_eq!(crate::game::combat::attack::swing::forced_result(&w, c), RESULT_MISS);
}

/// No lookup between the pop (0x0066E749) and SetObject (0x0066E7E5): OBJECT_INVALID, or an id that is no object, is
/// kept as given.
#[test]
fn command_attack_0x0066e710_keeps_any_target_unchecked() {
    /// Fixture: an id no object has.
    const NO_OBJECT: u32 = 0x7FFF_0001;
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(w.get(NO_OBJECT).is_none());
    for target in [OBJECT_INVALID, NO_OBJECT] {
        let v = command_attack(&mut w, c, target, 0);
        let attack = command(&w, &v);
        assert_eq!(attack.objects, [target]);
        assert_eq!(attack.kind, ATTACK);
    }
}

/// A pop that fails (the top cell no object, 0x0066E750; the next no int, 0x0066E789) ends the command with an error
/// (0xFFFFFD81 at 0x0066E752), no command pushed.
#[test]
fn command_attack_0x0066e710_fails_without_a_push_where_a_pop_fails() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    for cells in [vec![I(0), I(5)], vec![F(1.0), O(t)]] {
        let (run, stack) = command_attack_run(&mut w, c, cells);
        assert!(!run);
        assert!(
            !stack
                .iter()
                .any(|v| matches!(v, Value::Engine(Engine { kind: COMMAND, .. }))),
            "{stack:?}"
        );
    }
}

/// `CommandPool::New` (0x007468C0 at 0x0066E79E) makes a new command each call, with its own sequence number.
#[test]
fn command_attack_0x0066e710_makes_a_new_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let a = command_attack(&mut w, c, t, 0);
    let b = command_attack(&mut w, c, t, 0);
    let (a, b) = (command(&w, &a), command(&w, &b));
    assert_ne!(a.id, 0);
    assert_ne!(b.id, 0);
    assert_ne!(a.id, b.id);
}

/// GetCommandQueueSize (0x0066D1C0): the size of the object's queue (+0x2CC, its count read at 0x0066D1FC), each
/// command added counted, so it grows one at a time.
#[test]
fn get_command_queue_size_0x0066d1c0_counts_the_queued_commands() {
    let mut w = World::default();
    let c = creature(&mut w);
    for n in 1..=3 {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
        add(&mut w, c, &wait);
        assert_eq!(call(&mut w, c, GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(n)]);
    }
    let _ = completions(&mut w);
}

/// GetCommandQueueSize (0x0066D1C0): the command under way, popped off the queue by `StartNextCommand` (0x0073C7D0)
/// into +0x2DC, is not in the queue and not counted.
#[test]
fn get_command_queue_size_0x0066d1c0_does_not_count_the_command_under_way() {
    let mut w = World::default();
    let c = creature(&mut w);
    for _ in 0..2 {
        let wait = call(&mut w, c, COMMAND_WAIT, &[F(1.0)]).remove(0);
        add(&mut w, c, &wait);
    }
    w.start_next(c, None);
    assert!(w.get(c).unwrap().current.is_some());
    assert_eq!(call(&mut w, c, GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(1)]);
    let _ = completions(&mut w);
}

/// GetCommandQueueSize (0x0066D1C0): an object with nothing queued answers 0.
#[test]
fn get_command_queue_size_0x0066d1c0_is_0_for_an_empty_queue() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(call(&mut w, c, GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(0)]);
}

/// GetCommandQueueSize (0x0066D1C0): an id `GetObjectById` (0x005D5BE0 at 0x0066D1ED) does not find answers the 0 ESI
/// is cleared to (0x0066D1CD, `JZ` at 0x0066D1F4).
#[test]
fn get_command_queue_size_0x0066d1c0_is_0_for_an_id_not_found() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c).unwrap().commands.push_back(of_kind(WAIT));
    for id in [OBJECT_INVALID, 0x0012_3456] {
        assert_eq!(call(&mut w, c, GET_COMMAND_QUEUE_SIZE, &[O(id)]), [I(0)], "{id}");
    }
}

/// GetCommandQueueSize (0x0066D1C0): `GetObjectById` (0x005D5BE0) finds no module, area or party, so each answers 0
/// whatever its record holds queued; a creature's same queue is counted.
#[test]
fn get_command_queue_size_0x0066d1c0_is_0_for_the_module_an_area_or_the_party() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.create_party();
    let area = w.get(c).unwrap().area;
    for id in [area, w.module(), w.party(), c] {
        let o = w.get_mut(id).unwrap();
        o.commands.push_back(of_kind(WAIT));
        o.commands.push_back(of_kind(WAIT));
    }
    for id in [area, w.module(), w.party()] {
        assert_eq!(call(&mut w, c, GET_COMMAND_QUEUE_SIZE, &[O(id)]), [I(0)], "{id}");
    }
    assert_eq!(call(&mut w, c, GET_COMMAND_QUEUE_SIZE, &[O(c)]), [I(2)]);
}

/// AddCommand (533) of `c` to `o`, run as `o`: bFront, bStatic, and the behaviour where one is given (5 arguments, else 4),
/// with commands.gda's add behaviours where `tables`. The stack left.
fn add_command_with(
    w: &mut World,
    o: u32,
    c: &Value,
    front: i32,
    stat: i32,
    behaviour: Option<i32>,
    tables: bool,
) -> Vec<Value> {
    use crate::scripting::machine::{Op, Script};
    let mut ops: Vec<Op> = behaviour.map(|b| Op::Const(I(b))).into_iter().collect();
    ops.extend([
        Op::Const(I(stat)),
        Op::Const(I(front)),
        Op::Const(c.clone()),
        Op::Const(O(o)),
    ]);
    ops.push(Op::Action {
        command: ADD_COMMAND,
        args: if behaviour.is_some() { 5 } else { 4 },
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut m = Machine::default();
    m.caller = o;
    let mut f = if tables { gda(w) } else { Functions::new(w) };
    m.run(&script, &mut f).unwrap();
    m.stack().to_vec()
}

/// A Wait of `seconds` made by CommandWait.
fn wait_for(w: &mut World, o: u32, seconds: f32) -> Value {
    call(w, o, COMMAND_WAIT, &[F(seconds)]).remove(0)
}

/// AddCommand (0x0066E0E0): the second int popped (0x0066E157) is written over the command's static word (+0xC at
/// 0x0066E19B): a Fly, static from its constructor, queued with 0 is not static, and a Wait queued with 1 is.
#[test]
fn add_command_0x0066e0e0_writes_bstatic_over_the_commands_static() {
    let mut w = World::default();
    let c = creature(&mut w);
    let here = call(&mut w, c, GET_LOCATION, &[O(c)]).remove(0);
    let fly = call(&mut w, c, COMMAND_FLY, &[here]).remove(0);
    assert!(command(&w, &fly).is_static);
    add_command_with(&mut w, c, &fly, 0, 0, Some(super::queue::ADD_APPEND), false);
    let wait = wait_for(&mut w, c, 1.0);
    add_command_with(&mut w, c, &wait, 0, 1, Some(super::queue::ADD_APPEND), false);
    let o = w.get(c).unwrap();
    let got: Vec<(i32, bool)> = o.commands.iter().map(|q| (q.kind, q.is_static)).collect();
    assert_eq!(got, [(FLY, false), (WAIT, true)]);
}

/// AddCommand (0x0066E0E0): with 4 arguments the behaviour is not popped (`CMP argc,4 / JLE` at 0x0066E165) and stays -1
/// (0x0066E0F0), so QueueCommand reads commands.gda's add behaviour of the type: a Wait's 1, a soft clear of the queue.
/// With a fifth, 0, the same add clears nothing.
#[test]
fn add_command_0x0066e0e0_takes_the_tables_behaviour_with_four_arguments() {
    let mut w = World::default();
    let c = creature(&mut w);
    for _ in 0..2 {
        w.add_command(c, of_kind(WAIT));
    }
    let wait = wait_for(&mut w, c, 1.0);
    add_command_with(&mut w, c, &wait, 0, 0, Some(super::queue::ADD_APPEND), true);
    assert_eq!(w.get(c).unwrap().commands.len(), 3, "0 given: nothing cleared");
    let wait = wait_for(&mut w, c, 2.0);
    add_command_with(&mut w, c, &wait, 0, 0, None, true);
    let waits: Vec<f32> = w.get(c).unwrap().commands.iter().map(|q| q.floats[0]).collect();
    assert_eq!(waits, [2.0], "-1: the table's soft clear, then the add");
}

/// AddCommand (0x0066E0E0) hands the behaviour given to QueueCommand (0x0073CD10) as it is: 0 clears nothing, 1 the
/// queue (a soft clear), 2 the queue and the command under way (a hard clear, COMMAND_COMPLETE as cleared).
#[test]
fn add_command_0x0066e0e0_passes_the_behaviour_given_to_queue_command() {
    let started = |w: &mut World| {
        let c = creature(w);
        let first = wait_for(w, c, 1.0);
        add(w, c, &first);
        w.start_next(c, None);
        let second = wait_for(w, c, 2.0);
        add(w, c, &second);
        let _ = completions(w);
        c
    };
    let mut w = World::default();
    let c = started(&mut w);
    let wait = wait_for(&mut w, c, 3.0);
    add_command_with(&mut w, c, &wait, 0, 0, Some(super::queue::ADD_APPEND), false);
    assert_eq!(w.get(c).unwrap().commands.len(), 2);
    assert!(w.get(c).unwrap().current.is_some());

    // The waits the creature holds, the one under way first.
    let held = |w: &World, c: u32| {
        let o = w.get(c).unwrap();
        o.current
            .iter()
            .chain(&o.commands)
            .map(|q| q.floats[0])
            .collect::<Vec<f32>>()
    };

    let mut w = World::default();
    let c = started(&mut w);
    let wait = wait_for(&mut w, c, 3.0);
    add_command_with(&mut w, c, &wait, 0, 0, Some(super::queue::ADD_SOFT_CLEAR), false);
    let all = held(&w, c);
    assert!(!all.contains(&2.0) && all.contains(&3.0), "{all:?}");

    let mut w = World::default();
    let c = started(&mut w);
    let wait = wait_for(&mut w, c, 3.0);
    add_command_with(&mut w, c, &wait, 0, 0, Some(super::queue::ADD_HARD_CLEAR), false);
    assert_eq!(held(&w, c), [3.0]);
    assert_eq!(completions(&mut w), [(WAIT, CLEARED)]);
}

/// AddCommand (0x0066E0E0): for a creature and a command, QueueCommand's 1 (0x0066E1B4) is pushed, alone.
#[test]
fn add_command_0x0066e0e0_pushes_one_when_queued() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = wait_for(&mut w, c, 1.0);
    let front = super::script_commands::ADD_COMMAND_FRONT;
    assert_eq!(
        add_command_with(&mut w, c, &wait, front, 0, Some(super::queue::ADD_APPEND), false),
        [I(1)]
    );
    assert_eq!(w.get(c).unwrap().commands.len(), 1);
}

/// AddCommand (0x0066E0E0): the object is `GetObjectById`'s (0x005D5BE0 at 0x0066E186), which finds no module, area or
/// party: for those, as for an id not there, nothing is queued and the 0 EDI was cleared to (0x0066E0EA) is pushed.
#[test]
fn add_command_0x0066e0e0_queues_nothing_for_what_get_object_by_id_does_not_find() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for id in [area, w.module(), w.party(), 0x0012_3456, OBJECT_INVALID] {
        let wait = wait_for(&mut w, c, 1.0);
        assert_eq!(
            add_command_with(&mut w, id, &wait, 0, 0, Some(super::queue::ADD_APPEND), false),
            [I(0)],
            "{id}"
        );
        if let Some(o) = w.get(id) {
            assert!(o.commands.is_empty(), "{id}");
        }
    }
}

/// AddCommand (0x0066E0E0): a null command (GetCurrentCommand of an idle creature) is not queued (`JZ` at 0x0066E195),
/// and 0 is pushed.
#[test]
fn add_command_0x0066e0e0_queues_no_null_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let none = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    assert_eq!(
        add_command_with(&mut w, c, &none, 0, 0, Some(super::queue::ADD_APPEND), false),
        [I(0)]
    );
    assert!(w.get(c).unwrap().commands.is_empty());
}

/// AddCommand (0x0066E0E0) queues the command the script holds through `QueueCommand` (0x0073CD10): its sequence number
/// kept, so a copy of it finds it, and a player's order (+0x10) raising EVENT_TYPE_PLAYER_COMMAND_ADDED (0x0073CD57) to
/// the object, int 0 its type.
#[test]
fn add_command_0x0066e0e0_queues_the_command_as_held_through_queue_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let mut order = of_kind(WAIT);
    order.player_issued = true;
    order.floats = vec![1.0];
    order.id = 7;
    w.get_mut(c).unwrap().current = Some(order);
    let held = call(&mut w, c, GET_CURRENT_COMMAND, &[O(c)]).remove(0);
    let id = command(&w, &held).id;
    w.get_mut(c).unwrap().current = None;
    let _ = w.take_due_for_test();
    add_command_with(&mut w, c, &held, 0, 0, Some(super::queue::ADD_APPEND), false);
    let o = w.get(c).unwrap();
    assert_eq!(o.commands.iter().map(|q| q.id).collect::<Vec<_>>(), [id]);
    let raised: Vec<(i32, Vec<i32>)> = std::iter::from_fn(|| w.next_given())
        .map(|q| (q.event.kind, q.event.ints))
        .collect();
    assert_eq!(raised, [(PLAYER_COMMAND_ADDED, vec![WAIT])]);
}

/// GetCommandQueueSize (0x0066D1C0): one object popped (0x0066D1CF), one int pushed (0x0066D20A), and the value
/// under the argument left as it was.
#[test]
fn get_command_queue_size_0x0066d1c0_pops_one_object_and_pushes_one_int() {
    use crate::scripting::machine::{Op, Script};
    let mut w = World::default();
    let c = creature(&mut w);
    let ops = vec![
        Op::Const(I(7)),
        Op::Const(O(c)),
        Op::Action {
            command: GET_COMMAND_QUEUE_SIZE,
            args: 1,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut m = Machine::default();
    m.caller = c;
    m.run(&script, &mut Functions::new(&mut w)).unwrap();
    assert_eq!(m.stack(), [I(7), I(0)]);
}

/// CommandDeathBlow (0x0066E860) of `target` with `death`, the 2 arguments script.ldf declares, run as `caller`.
fn death_blow(w: &mut World, caller: u32, target: u32, death: i32) -> Value {
    call(
        w,
        caller,
        crate::scripting::commands::names::COMMAND_DEATH_BLOW,
        &[O(target), I(death)],
    )
    .remove(0)
}

/// CommandDeathBlow (0x0066E860) makes a command of type DEATHBLOW (0x26, `Command::SetType` at 0x0066E96E).
#[test]
fn command_death_blow_0x0066e860_is_a_deathblow() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let v = death_blow(&mut w, c, t, 1);
    assert_eq!(command(&w, &v).kind, DEATHBLOW);
}

/// CommandDeathBlow (0x0066E860): int 0 is the death int as popped (`SetInteger(0, ..)` at 0x0066E954), any value.
#[test]
fn command_death_blow_0x0066e860_keeps_the_death_int_as_int_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    for death in [0, 1, 7] {
        let v = death_blow(&mut w, c, t, death);
        assert_eq!(command(&w, &v).ints, [death]);
    }
}

/// CommandDeathBlow (0x0066E860): object 0 is the target as popped (`SetObject(0, ..)` at 0x0066E962), not looked up:
/// an id that is no object is kept too.
#[test]
fn command_death_blow_0x0066e860_keeps_the_target_as_object_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let v = death_blow(&mut w, c, t, 1);
    assert_eq!(command(&w, &v).object(0), t);
    let v = death_blow(&mut w, c, 0x0012_3456, 1);
    assert_eq!(command(&w, &v).object(0), 0x0012_3456);
}

/// CommandDeathBlow (0x0066E860) makes the command static (+0xC = 1 at 0x0066E973); AddCommand writes its bStatic over
/// that word (0x0066E19B), so queued with FALSE it is not static and with TRUE it is.
#[test]
fn command_death_blow_0x0066e860_is_static_until_add_command_overwrites_it() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let v = death_blow(&mut w, c, t, 1);
    assert!(command(&w, &v).is_static);
    add_command_with(&mut w, c, &v, 0, 0, Some(super::queue::ADD_APPEND), false);
    add_command_with(&mut w, c, &v, 0, 1, Some(super::queue::ADD_APPEND), false);
    let o = w.get(c).unwrap();
    let got: Vec<(i32, bool)> = o.commands.iter().map(|q| (q.kind, q.is_static)).collect();
    assert_eq!(got, [(DEATHBLOW, false), (DEATHBLOW, true)]);
}

/// CommandDeathBlow (0x0066E860): each call makes its own command (CommandPool::New at 0x0066E90D), with its own
/// sequence number.
#[test]
fn command_death_blow_0x0066e860_makes_a_new_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let a = death_blow(&mut w, c, t, 0);
    let b = death_blow(&mut w, c, t, 1);
    let (a, b) = (command(&w, &a), command(&w, &b));
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    assert_eq!((a.ints, b.ints), (vec![0], vec![1]));
}

/// CommandDeathBlow (0x0066E860) pops the object (0x0066E8A4) then the int (0x0066E8D1), and a second object only with
/// more than 2 arguments (`CMP argc, 2; JLE` at 0x0066E8DA), which replaces the target (0x0066E8EC); it pushes the
/// command alone (0x0066E983), whatever lies under its arguments left as it is.
#[test]
fn command_death_blow_0x0066e860_pops_its_arguments_alone_and_pushes_one_command() {
    use crate::scripting::machine::{Op, Script};
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let other = w.add(ObjectType::Creature, "u", "u", w.module(), Vec3::ZERO);
    for (args, target) in [(2, t), (3, other)] {
        let mut ops = vec![Op::Const(I(7)), Op::Const(O(other))];
        ops.extend([
            Op::Const(I(1)),
            Op::Const(O(t)),
            Op::Action {
                command: crate::scripting::commands::names::COMMAND_DEATH_BLOW,
                args,
            },
            Op::Retn,
        ]);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut m = Machine::default();
        m.caller = c;
        m.run(&script, &mut Functions::new(&mut w)).unwrap();
        let stack = m.stack().to_vec();
        // With 2 arguments the object under them stays; with 3 it is popped as the target.
        let under: &[Value] = if args == 2 { &[I(7), O(other)] } else { &[I(7)] };
        assert_eq!(&stack[..stack.len() - 1], under, "{args} arguments");
        let made = command(&w, stack.last().unwrap());
        assert_eq!((made.kind, made.object(0), made.ints), (DEATHBLOW, target, vec![1]));
    }
}

/// Game data whose objects' locals are declared first (`Data::locals_declared_first`), as the host's are.
struct Declared;

impl crate::world::game::Data for Declared {
    fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
        None
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn locals_declared_first(&self) -> bool {
        true
    }
}

/// SetLocalCommand (88) of `c` as `name` on `object`, run as `caller`, with `data`: the stack left, under a 7 pushed first.
fn set_local_command(
    w: &mut World,
    caller: u32,
    object: u32,
    name: &str,
    c: &Value,
    data: Option<&dyn crate::world::game::Data>,
) -> Vec<Value> {
    use crate::scripting::machine::{Op, Script};
    let ops = vec![
        Op::Const(I(7)),
        Op::Const(c.clone()),
        Op::Const(Value::String(name.into())),
        Op::Const(O(object)),
        Op::Action {
            command: crate::scripting::commands::names::SET_LOCAL_COMMAND,
            args: 3,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut m = Machine::default();
    m.caller = caller;
    let mut f = Functions::new(w);
    f.data = data;
    m.run(&script, &mut f).unwrap();
    m.stack().to_vec()
}

/// GetLocalCommand (0x00657500) of `name` on `object`: the command pushed.
fn local_command(w: &mut World, caller: u32, object: u32, name: &str) -> CommandData {
    let v = call(
        w,
        caller,
        crate::scripting::commands::names::GET_LOCAL_COMMAND,
        &[O(object), Value::String(name.into())],
    )
    .remove(0);
    command(w, &v)
}

/// SetLocalCommand (0x0066E3F0): on a CCObject (a creature, by its slot +0x18 cast, table +0x2E0 at 0x0066E4F4) the
/// command stored under a declared name reads back through GetLocalCommand with its type and arguments.
#[test]
fn set_local_command_0x0066e3f0_stores_the_command_on_an_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("CMD".into(), CommandData::default());
    let wait = wait_for(&mut w, c, 2.0);
    set_local_command(&mut w, c, c, "CMD", &wait, Some(&Declared));
    let got = local_command(&mut w, c, c, "CMD");
    assert_eq!((got.kind, got.floats.clone()), (WAIT, vec![2.0]));
}

/// SetLocalCommand (0x0066E3F0): an area (type byte 4, table +0x260 at 0x0066E4C9) and the module (3, +0x394 at
/// 0x0066E4DA) keep a local command too.
#[test]
fn set_local_command_0x0066e3f0_stores_on_an_area_and_the_module() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let wait = wait_for(&mut w, c, 1.0);
    for id in [area, w.module()] {
        set_local_command(&mut w, c, id, "CMD", &wait, None);
        assert_eq!(local_command(&mut w, c, id, "CMD").kind, WAIT, "{id}");
    }
}

/// SetLocalCommand (0x0066E3F0): the party (no CCObject cast, `JZ` at 0x0066E4E9) and an id `GetGameObjectById`
/// (0x005D5840) does not find (`JZ` at 0x0066E4B7) keep nothing.
#[test]
fn set_local_command_0x0066e3f0_keeps_nothing_for_the_party_or_an_id_not_found() {
    let mut w = World::default();
    let c = creature(&mut w);
    let party = w.party();
    let wait = wait_for(&mut w, c, 1.0);
    // The name is there already, so only the party's class keeps the command out.
    w.get_mut(party)
        .unwrap()
        .locals
        .commands
        .insert("CMD".into(), CommandData::default());
    set_local_command(&mut w, c, party, "CMD", &wait, Some(&Declared));
    set_local_command(&mut w, c, party, "OTHER", &wait, None);
    let p = w.get(party).unwrap();
    assert_eq!(p.locals.commands["CMD"].kind, 0);
    assert!(!p.locals.commands.contains_key("OTHER"));
    set_local_command(&mut w, c, 0x0012_3456, "CMD", &wait, None);
    assert!(w.get(0x0012_3456).is_none());
    assert!(w.get(c).unwrap().locals.commands.is_empty());
}

/// SetLocalCommand (0x0066E3F0) calls ForScript_SetLocalCommand with create 0 (`PUSH 0x0` at 0x0066E520): with the
/// locals declared first, `FindOrCreateVariable` (0x00703BF0) makes no variable for an undeclared name, which is left
/// alone, while a declared one is written.
#[test]
fn set_local_command_0x0066e3f0_writes_only_a_declared_name() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("KNOWN".into(), CommandData::default());
    let wait = wait_for(&mut w, c, 1.0);
    set_local_command(&mut w, c, c, "NEW", &wait, Some(&Declared));
    set_local_command(&mut w, c, c, "KNOWN", &wait, Some(&Declared));
    let o = w.get(c).unwrap();
    assert!(!o.locals.commands.contains_key("NEW"));
    assert_eq!(o.locals.commands["KNOWN"].kind, WAIT);
}

/// SetLocalCommand (0x0066E3F0): the command is stored as a copy (`Command_copy` / `CopyFrom` in 0x00704020): the
/// script's own command changed after (SetCommandFloat's new command) leaves the stored one, and a second set replaces it.
#[test]
fn set_local_command_0x0066e3f0_stores_a_copy_each_set_replacing_the_last() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = wait_for(&mut w, c, 1.0);
    set_local_command(&mut w, c, c, "CMD", &wait, None);
    let _changed = call(&mut w, c, SET_COMMAND_FLOAT, &[wait.clone(), F(5.0), I(0)]);
    assert_eq!(local_command(&mut w, c, c, "CMD").floats, [1.0]);
    let longer = wait_for(&mut w, c, 3.0);
    set_local_command(&mut w, c, c, "CMD", &longer, None);
    assert_eq!(local_command(&mut w, c, c, "CMD").floats, [3.0]);
}

/// ForScript_SetLocalCommand (0x00704020): a declared variable already holding a command takes the new one over it
/// (`CopyFrom` 0x00741FC0 at 0x00704096), with the locals declared first: the last set is what GetLocalCommand reads.
#[test]
fn for_script_set_local_command_0x00704020_copies_over_a_held_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .locals
        .commands
        .insert("CMD".into(), CommandData::default());
    let first = wait_for(&mut w, c, 1.0);
    set_local_command(&mut w, c, c, "CMD", &first, Some(&Declared));
    assert_eq!(local_command(&mut w, c, c, "CMD").floats, [1.0]);
    let second = wait_for(&mut w, c, 4.0);
    set_local_command(&mut w, c, c, "CMD", &second, Some(&Declared));
    let got = local_command(&mut w, c, c, "CMD");
    assert_eq!((got.kind, got.floats), (WAIT, vec![4.0]));
    assert_eq!(w.get(c).unwrap().locals.commands.len(), 1);
}

/// ForScript_SetLocalCommand (0x00704020): with the locals not declared first, `FindOrCreateVariable` (0x00703BF0)
/// makes the name the table lacks and the command is copied into its empty slot (`Command_copy` 0x00741F30 at
/// 0x00704080).
#[test]
fn for_script_set_local_command_0x00704020_makes_a_missing_name_when_not_declared_first() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(w.get(c).unwrap().locals.commands.is_empty());
    let wait = wait_for(&mut w, c, 2.0);
    set_local_command(&mut w, c, c, "NEW", &wait, None);
    let got = local_command(&mut w, c, c, "NEW");
    assert_eq!((got.kind, got.floats), (WAIT, vec![2.0]));
}

/// SetLocalCommand (0x0066E3F0) pushes nothing (0x0066E54C returns 0): the value under its arguments is left alone.
#[test]
fn set_local_command_0x0066e3f0_pushes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let wait = wait_for(&mut w, c, 1.0);
    assert_eq!(set_local_command(&mut w, c, c, "CMD", &wait, None), [I(7)]);
}

/// CommandStartConversation (579) to `target` with `dialog`, run as `caller`: the command pushed.
fn start_conversation(w: &mut World, caller: u32, target: u32, dialog: &str) -> CommandData {
    let v = call(
        w,
        caller,
        COMMAND_START_CONVERSATION,
        &[O(target), Value::Resource(dialog.into())],
    )
    .remove(0);
    command(w, &v)
}

/// CommandStartConversation (0x0066E1F0): with a valid OBJECT_SELF (the handler's +4 is 1, `CMP` at 0x0066E2A3) the
/// command is a START_CONVERSATION (0x12, `Command::SetType` at 0x0066E2F8).
#[test]
fn command_start_conversation_0x0066e1f0_is_a_start_conversation_for_a_valid_self() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    assert_eq!(start_conversation(&mut w, c, t, "d").kind, START_CONVERSATION);
}

/// CommandStartConversation (0x0066E1F0): object 0 is the target as popped (`SetObject(0)` at 0x0066E2E1), not looked
/// up: an id that is no object is kept too.
#[test]
fn command_start_conversation_0x0066e1f0_keeps_the_target_as_object_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    assert_eq!(start_conversation(&mut w, c, t, "d").objects, [t]);
    assert_eq!(start_conversation(&mut w, c, 0x0012_3456, "d").objects, [0x0012_3456]);
}

/// CommandStartConversation (0x0066E1F0): string 0 is the dialog resource popped (StackPopResource at 0x0066E274,
/// `SetString(0)` at 0x0066E2EF), as given, an empty one too.
#[test]
fn command_start_conversation_0x0066e1f0_keeps_the_dialog_as_string_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    assert_eq!(start_conversation(&mut w, c, t, "den_talk").strings, ["den_talk"]);
    assert_eq!(start_conversation(&mut w, c, t, "").strings, [""]);
}

/// CommandStartConversation (0x0066E1F0): with OBJECT_SELF not valid (`JNZ` at 0x0066E2AD) the command made is left as
/// CommandPool::New gives it: no type, no target, no dialog.
#[test]
fn command_start_conversation_0x0066e1f0_is_empty_for_no_valid_self() {
    let mut w = World::default();
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    for caller in [0xdead, OBJECT_INVALID] {
        let got = start_conversation(&mut w, caller, t, "d");
        assert_eq!(got.kind, 0, "{caller}");
        assert!(got.objects.is_empty() && got.strings.is_empty(), "{caller}");
    }
}

/// CommandStartConversation (0x0066E1F0): each call makes its own command (CommandPool::New at 0x0066E29E) with its own
/// sequence number, the second's arguments not the first's.
#[test]
fn command_start_conversation_0x0066e1f0_makes_a_new_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let u = w.add(ObjectType::Creature, "u", "u", w.module(), Vec3::ZERO);
    let a = start_conversation(&mut w, c, t, "a");
    let b = start_conversation(&mut w, c, u, "b");
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    assert_eq!((a.objects, a.strings), (vec![t], vec!["a".to_owned()]));
    assert_eq!((b.objects, b.strings), (vec![u], vec!["b".to_owned()]));
}

/// CommandMoveToObject(target, run, min, original, max) run for `c`: the whole stack `ScriptCommand::COMMANDMOVETOOBJECT`
/// (0x0066F260) leaves.
fn move_to_object_stack(w: &mut World, c: u32, target: u32, run: i32, min: f32, original: i32, max: f32) -> Vec<Value> {
    call(
        w,
        c,
        COMMAND_MOVE_TO_OBJECT,
        &[O(target), I(run), F(min), I(original), F(max)],
    )
}

/// The command CommandMoveToObject (0x0066F260) pushes.
fn move_to_object(w: &mut World, c: u32, target: u32, run: i32, min: f32, original: i32, max: f32) -> CommandData {
    let v = move_to_object_stack(w, c, target, run, min, original, max).remove(0);
    command(w, &v)
}

/// CommandMoveToObject (0x0066F260): the five arguments are popped (0x0066F299, 0x0066F2C7, 0x0066F2DB, 0x0066F2EF,
/// 0x0066F309) and one value pushed, a command (`StackPushEngineStructure(2, ..)` at 0x0066F3DF): nothing else is left.
#[test]
fn command_move_to_object_0x0066f260_pops_its_five_arguments_and_pushes_one_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let stack = move_to_object_stack(&mut w, c, c, 1, 1.0, 0, 3.0);
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert!(
        matches!(stack[0], Value::Engine(Engine { kind: COMMAND, .. })),
        "{stack:?}"
    );
}

/// CommandMoveToObject (0x0066F260): the type is 0x15, MoveToObject (`Command::SetType` at 0x0066F3CE), each call a new
/// command (`CommandPool::New` at 0x0066F344) with its own sequence number, queued on nothing.
#[test]
fn command_move_to_object_0x0066f260_makes_a_new_move_to_object_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = move_to_object(&mut w, c, c, 0, 1.0, 0, 3.0);
    let b = move_to_object(&mut w, c, c, 0, 2.0, 0, 4.0);
    assert_eq!((a.kind, b.kind), (MOVE_TO_OBJECT, MOVE_TO_OBJECT));
    assert_eq!(MOVE_TO_OBJECT, 0x15);
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    assert_eq!((a.floats, b.floats), (vec![3.0, 1.0], vec![4.0, 2.0]));
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandMoveToObject (0x0066F260): object 0 is the id as popped (`SetObject(0, ..)` at 0x0066F387); the handler looks
/// it up nowhere, so an id of no object, OBJECT_INVALID too, is stored and the command still made.
#[test]
fn command_move_to_object_0x0066f260_stores_the_target_unchecked() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    for target in [t, 0xdead, OBJECT_INVALID] {
        let got = move_to_object(&mut w, c, target, 0, 1.0, 0, 3.0);
        assert_eq!(got.kind, MOVE_TO_OBJECT, "{target}");
        assert_eq!(got.objects, [target]);
    }
}

/// CommandMoveToObject (0x0066F260): float 0 is the maximum range (`SetFloat(0, ..)` at 0x0066F3A6) and float 1 the
/// minimum (`SetFloat(1, ..)` at 0x0066F3B7) when the minimum is below or equal to the maximum (`JNZ` at 0x0066F323).
#[test]
fn command_move_to_object_0x0066f260_keeps_a_maximum_at_or_above_the_minimum() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(move_to_object(&mut w, c, c, 0, 1.0, 0, 3.0).floats, [3.0, 1.0]);
    assert_eq!(move_to_object(&mut w, c, c, 0, 2.0, 0, 2.0).floats, [2.0, 2.0]);
    assert_eq!(move_to_object(&mut w, c, c, 0, 0.0, 0, 0.0).floats, [0.0, 0.0]);
    assert_eq!(move_to_object(&mut w, c, c, 0, -2.0, 0, -1.0).floats, [-1.0, -2.0]);
}

/// CommandMoveToObject (0x0066F260): a minimum strictly above the maximum replaces it (`FCOM` at 0x0066F31A, the store
/// at 0x0066F325), so both floats are the minimum; the minimum is never lowered.
#[test]
fn command_move_to_object_0x0066f260_raises_the_maximum_to_a_larger_minimum() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(move_to_object(&mut w, c, c, 0, 3.0, 0, 1.0).floats, [3.0, 3.0]);
    assert_eq!(move_to_object(&mut w, c, c, 0, 0.5, 0, 0.0).floats, [0.5, 0.5]);
    assert_eq!(move_to_object(&mut w, c, c, 0, 1.0, 0, -4.0).floats, [1.0, 1.0]);
}

/// CommandMoveToObject (0x0066F260): flag 1 is the run (`SetFlag(1, ..)` at 0x0066F395) and flag 5
/// bUseOriginalPosition (`SetFlag(5, ..)` at 0x0066F3C5), each on its own; flags 0, 2, 3 and 4 are clear.
#[test]
fn command_move_to_object_0x0066f260_sets_flag_1_for_run_and_flag_5_for_the_original_position() {
    let mut w = World::default();
    let c = creature(&mut w);
    for (run, original) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
        let flags = move_to_object(&mut w, c, c, run, 1.0, original, 3.0).flags;
        assert_eq!(
            flags,
            [false, run == 1, false, false, false, original == 1],
            "run {run}, original {original}"
        );
    }
}

/// CommandMoveToObject (0x0066F260): the handler writes the type and the data alone (0x0066F3CE, 0x0066F3D3): one
/// object and two floats, no ints, strings, vectors or location, and not static.
#[test]
fn command_move_to_object_0x0066f260_carries_nothing_but_its_object_floats_and_flags() {
    let mut w = World::default();
    let c = creature(&mut w);
    let got = move_to_object(&mut w, c, c, 1, 1.0, 1, 3.0);
    assert_eq!((got.objects.len(), got.floats.len()), (1, 2));
    assert!(got.ints.is_empty() && got.strings.is_empty() && got.vectors.is_empty());
    assert!(got.location.is_none() && got.locations.is_empty());
    assert!(!got.is_static && !got.player_issued);
}

/// CommandMoveAwayFromObject(target, distance, run) run for `c`, the call's three arguments as given: the script's
/// result and the stack `ScriptCommand::COMMANDMOVEAWAYFROMOBJECT` (0x0066F430) leaves.
fn move_away_from_object_run(w: &mut World, c: u32, args: &[Value]) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::machine::{Op, Script};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: crate::scripting::commands::names::COMMAND_MOVE_AWAY_FROM_OBJECT,
        args: 3,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// The command CommandMoveAwayFromObject (0x0066F430) pushes.
fn move_away_from_object(w: &mut World, c: u32, target: u32, distance: f32, run: i32) -> CommandData {
    let (result, mut stack) = move_away_from_object_run(w, c, &[O(target), F(distance), I(run)]);
    result.unwrap();
    command(w, &stack.remove(0))
}

/// CommandMoveAwayFromObject (0x0066F430): the object (0x0066F463), the float (0x0066F497) and the int (0x0066F4AB)
/// are popped and one value pushed, a command (`StackPushEngineStructure(2, ..)` at 0x0066F579): nothing else is left.
#[test]
fn command_move_away_from_object_0x0066f430_pops_its_three_arguments_and_pushes_one_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    let (result, stack) = move_away_from_object_run(&mut w, c, &[O(c), F(4.0), I(1)]);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert!(
        matches!(stack[0], Value::Engine(Engine { kind: COMMAND, .. })),
        "{stack:?}"
    );
}

/// CommandMoveAwayFromObject (0x0066F430): a pop that fails, the object, the float or the int missing, ends the
/// handler with -0x27F (0x0066F46C) and no command pushed: the script fails.
#[test]
fn command_move_away_from_object_0x0066f430_fails_the_script_on_a_short_stack() {
    let mut w = World::default();
    let c = creature(&mut w);
    for args in [vec![], vec![O(c)], vec![O(c), F(4.0)]] {
        let (result, _) = move_away_from_object_run(&mut w, c, &args);
        assert!(result.is_err(), "{args:?}");
    }
}

/// CommandMoveAwayFromObject (0x0066F430): the type is 0x15, MoveToObject (`Command::SetType(0x15)` at 0x0066F568),
/// not commands.gda's MoveAwayFromObject row; each call a new command (`CommandPool::New` at 0x0066F4D0) with its own
/// sequence number, queued on nothing.
#[test]
fn command_move_away_from_object_0x0066f430_makes_a_new_move_to_object_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = move_away_from_object(&mut w, c, c, 4.0, 0);
    let b = move_away_from_object(&mut w, c, c, 6.0, 0);
    assert_eq!(MOVE_TO_OBJECT, 0x15);
    assert_eq!((a.kind, b.kind), (MOVE_TO_OBJECT, MOVE_TO_OBJECT));
    assert_ne!(a.kind, MOVE_AWAY_FROM_OBJECT);
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandMoveAwayFromObject (0x0066F430): object 0 is the id as popped (`SetObject(0, ..)` at 0x0066F513); the handler
/// looks it up nowhere, so an id of no object, OBJECT_INVALID too, is stored and the command still made.
#[test]
fn command_move_away_from_object_0x0066f430_stores_the_target_unchecked() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    for target in [t, 0xdead, OBJECT_INVALID] {
        let got = move_away_from_object(&mut w, c, target, 4.0, 0);
        assert_eq!(got.kind, MOVE_TO_OBJECT, "{target}");
        assert_eq!(got.objects, [target], "{target}");
    }
}

/// CommandMoveAwayFromObject (0x0066F430): flag 1 is the run (`SetFlag(1, ..)` at 0x0066F521), set for a nonzero int.
#[test]
fn command_move_away_from_object_0x0066f430_sets_flag_1_for_run() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(!move_away_from_object(&mut w, c, c, 4.0, 0).flags[1]);
    assert!(move_away_from_object(&mut w, c, c, 4.0, 1).flags[1]);
    assert!(move_away_from_object(&mut w, c, c, 4.0, 7).flags[1]);
}

/// CommandMoveAwayFromObject (0x0066F430): float 0 is 0.5 (the float at 0x00AE7104, `SetFloat(0, ..)` at 0x0066F534)
/// and float 1 is 0.0 (`SetFloat(1, ..)` at 0x0066F543), whatever the distance or run.
#[test]
fn command_move_away_from_object_0x0066f430_keeps_a_range_of_a_half_and_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    for (distance, run) in [(4.0, 0), (0.0, 1), (-3.0, 0), (100.0, 1)] {
        let got = move_away_from_object(&mut w, c, c, distance, run);
        assert_eq!((got.floats[0], got.floats[1]), (0.5, 0.0), "{distance} {run}");
    }
}

/// CommandMoveAwayFromObject (0x0066F430): float 4 is the distance as popped (`SetFloat(4, ..)` at 0x0066F554), and
/// floats 2 and 3 the 0.0 `CDataArrays::SetFloat` (0x00A5B7D0) fills the gap with: five floats.
#[test]
fn command_move_away_from_object_0x0066f430_keeps_the_distance_in_float_4() {
    let mut w = World::default();
    let c = creature(&mut w);
    for distance in [4.0, 0.0, -3.0, 12.5] {
        let got = move_away_from_object(&mut w, c, c, distance, 0);
        assert_eq!(got.floats, [0.5, 0.0, 0.0, 0.0, distance], "{distance}");
    }
}

/// CommandMoveAwayFromObject (0x0066F430): GetCommandFloat (0x0066EDB0) reads the command's floats back as the exe's
/// block holds them: 0.5, 0.0, the gap's 0.0s and the distance at 4.
#[test]
fn command_move_away_from_object_0x0066f430_floats_read_back_by_get_command_float() {
    let mut w = World::default();
    let c = creature(&mut w);
    let (_, mut stack) = move_away_from_object_run(&mut w, c, &[O(c), F(6.0), I(1)]);
    let v = stack.remove(0);
    let read = |w: &mut World, i: i32| {
        call(
            w,
            c,
            crate::scripting::commands::names::GET_COMMAND_FLOAT,
            &[v.clone(), I(i)],
        )
    };
    for (i, want) in [(0, 0.5), (1, 0.0), (2, 0.0), (3, 0.0), (4, 6.0)] {
        assert_eq!(read(&mut w, i), [F(want)], "float {i}");
    }
}

/// CommandMoveAwayFromObject (0x0066F430): flag 5 is always set (`SetFlag(5, 1)` at 0x0066F55F), and flags 0, 2, 3
/// and 4 are the clear fill of `CDataArrays::SetFlag` (0x00A5B890): six flags.
#[test]
fn command_move_away_from_object_0x0066f430_always_sets_flag_5() {
    let mut w = World::default();
    let c = creature(&mut w);
    for run in [0, 1] {
        let flags = move_away_from_object(&mut w, c, c, 4.0, run).flags;
        assert_eq!(flags, [false, run == 1, false, false, false, true], "run {run}");
    }
}

/// CommandFly run for `c` with the cells `cells` (the top first) and the call's argument count `args`: the script's
/// result and the stack `ScriptCommand::COMMANDFLY` (0x0066F5C0) leaves.
fn fly_run(w: &mut World, c: u32, cells: &[Value], args: u8) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::machine::{Op, Script};
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: COMMAND_FLY,
        args,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// A creature at (1, 2, 3) oriented (0, -1, 0.5), and its location as GetLocation (0x0065B2A0) gives it.
fn fly_place(w: &mut World) -> (u32, Value) {
    let c = creature(w);
    let o = w.get_mut(c).unwrap();
    o.position = Vec3::new(1.0, 2.0, 3.0);
    o.orientation = Vec3::new(0.0, -1.0, 0.5);
    let here = call(w, c, GET_LOCATION, &[O(c)]).remove(0);
    (c, here)
}

/// The command CommandFly (0x0066F5C0) pushes for the location `here` and the int `flag`, as the shipped scripts call it.
fn fly(w: &mut World, c: u32, here: &Value, flag: i32) -> CommandData {
    let (result, mut stack) = fly_run(w, c, &[here.clone(), I(flag)], 2);
    result.unwrap();
    command(w, &stack.remove(0))
}

/// CommandFly (0x0066F5C0): the location is popped first (`StackPopEngineStructure(1, ..)` at 0x0066F607); none there
/// ends the handler with -0x27F (0x0066F610) and pushes nothing: the script fails.
#[test]
fn command_fly_0x0066f5c0_fails_the_script_without_a_location() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(fly_run(&mut w, c, &[], 1).0.is_err());
    assert!(fly_run(&mut w, c, &[], 2).0.is_err());
}

/// CommandFly (0x0066F5C0): with more than one argument (`JLE` at 0x0066F631) the int is popped after the location
/// (0x0066F63E), and its failed pop fails the script (`JZ` at 0x0066F645); with one, nothing more is popped and the
/// cell beneath the location stays, flag 0 clear (the int's 0 at 0x0066F62D).
#[test]
fn command_fly_0x0066f5c0_pops_the_int_only_for_more_than_one_argument() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    let (result, stack) = fly_run(&mut w, c, &[here.clone(), I(1)], 2);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 1, "{stack:?}");
    assert_eq!(command(&w, &stack[0]).flags, [true]);

    let (result, stack) = fly_run(&mut w, c, &[here.clone(), I(1)], 1);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 2, "{stack:?}");
    assert_eq!(stack[0], I(1));
    assert_eq!(command(&w, &stack[1]).flags, [false]);

    assert!(fly_run(&mut w, c, &[here], 2).0.is_err());
}

/// CommandFly (0x0066F5C0): the type is 0x2A, Fly (`Command::SetType(0x2a)` at 0x0066F665).
#[test]
fn command_fly_0x0066f5c0_makes_a_fly_command() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    assert_eq!(FLY, 0x2A);
    assert_eq!(fly(&mut w, c, &here, 0).kind, FLY);
}

/// CommandFly (0x0066F5C0): the command is static (+0xC = 1 at 0x0066F66C), whatever the flag.
#[test]
fn command_fly_0x0066f5c0_is_static() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    assert!(fly(&mut w, c, &here, 0).is_static);
    assert!(fly(&mut w, c, &here, 1).is_static);
}

/// CommandFly (0x0066F5C0): vector 0 is the location's position (`SetVector(0, ..)` at 0x0066F6B8) and vector 1 its
/// orientation vector as it is, unnormalized (`SetVector(1, ..)` at 0x0066F6DF), as the exe's block holds them.
#[test]
fn command_fly_0x0066f5c0_keeps_the_position_and_raw_orientation_as_vectors_0_and_1() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    let got = fly(&mut w, c, &here, 0);
    let l = got.location.unwrap();
    assert_eq!(l.position, Vec3::new(1.0, 2.0, 3.0));
    assert_eq!(l.vector(), Vec3::new(0.0, -1.0, 0.5));
    assert_eq!(
        got.to_saved().data.vectors,
        [Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, -1.0, 0.5)]
    );
    assert!(got.to_saved().data.objects.is_empty());
}

/// CommandFly (0x0066F5C0): flag 0 is the int tested against 0 (`SETNZ` at 0x0066F6EC, `SetFlag(0, ..)` at
/// 0x0066F6F1), the only flag.
#[test]
fn command_fly_0x0066f5c0_sets_flag_0_for_a_nonzero_int() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    assert_eq!(fly(&mut w, c, &here, 0).flags, [false]);
    assert_eq!(fly(&mut w, c, &here, 1).flags, [true]);
    assert_eq!(fly(&mut w, c, &here, 5).flags, [true]);
    assert_eq!(fly(&mut w, c, &here, -1).flags, [true]);
}

/// CommandFly (0x0066F5C0): the handler sets the two vectors and flag 0 alone: no ints, floats, objects or strings.
#[test]
fn command_fly_0x0066f5c0_carries_nothing_but_its_vectors_and_flag() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    let got = fly(&mut w, c, &here, 1);
    let saved = got.to_saved().data;
    assert!(saved.ints.is_empty() && saved.floats.is_empty(), "{saved:?}");
    assert!(saved.objects.is_empty() && saved.strings.is_empty(), "{saved:?}");
    assert!(got.locations.is_empty() && !got.player_issued);
}

/// CommandFly (0x0066F5C0): each call a new command (`CommandPool::New` at 0x0066F656) with its own sequence number,
/// pushed as a command (`StackPushEngineStructure(2, ..)` at 0x0066F702) and queued on nothing.
#[test]
fn command_fly_0x0066f5c0_makes_a_new_command_each_call() {
    let mut w = World::default();
    let (c, here) = fly_place(&mut w);
    let (_, stack) = fly_run(&mut w, c, &[here.clone(), I(0)], 2);
    assert!(
        matches!(stack[..], [Value::Engine(Engine { kind: COMMAND, .. })]),
        "{stack:?}"
    );
    let a = command(&w, &stack[0]);
    let b = fly(&mut w, c, &here, 0);
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandUseObject run for `c` with the cells `cells` (the top first): the script's result and the stack
/// `ScriptCommand::COMMANDUSEOBJECT` (0x0066F770) leaves.
fn use_object_run(w: &mut World, c: u32, cells: &[Value]) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::machine::{Op, Script};
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: crate::scripting::commands::names::COMMAND_USE_OBJECT,
        args: 2,
    });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// The command CommandUseObject(target, action) (0x0066F770) pushes.
fn use_object(w: &mut World, c: u32, target: u32, action: i32) -> CommandData {
    let (result, mut stack) = use_object_run(w, c, &[O(target), I(action)]);
    result.unwrap();
    command(w, &stack.remove(0))
}

/// CommandUseObject (0x0066F770): the object (0x0066F7A3), then the int (0x0066F7D1); either missing ends the handler
/// with -0x27F (0x0066F7AC) and pushes nothing: the script fails.
#[test]
fn command_use_object_0x0066f770_fails_the_script_on_a_short_stack() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(use_object_run(&mut w, c, &[]).0.is_err());
    assert!(use_object_run(&mut w, c, &[O(c)]).0.is_err());
    let (result, stack) = use_object_run(&mut w, c, &[O(c), I(3)]);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 1, "{stack:?}");
}

/// CommandUseObject (0x0066F770): the type is 0x1F, UseObject (`Command::SetType(0x1f)` at 0x0066F84D).
#[test]
fn command_use_object_0x0066f770_makes_a_use_object_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(USE_OBJECT, 0x1F);
    assert_eq!(use_object(&mut w, c, c, 0).kind, USE_OBJECT);
}

/// CommandUseObject (0x0066F770): object 0 is the id as popped (`SetObject(0, ..)` at 0x0066F836), looked up nowhere,
/// so an id of no object, OBJECT_INVALID too, is stored; GetCommandObject (0x0066EF20) reads it back.
#[test]
fn command_use_object_0x0066f770_stores_the_target_unchecked() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Placeable, "t", "t", w.module(), Vec3::ZERO);
    for target in [t, 0xdead, OBJECT_INVALID] {
        let (_, mut stack) = use_object_run(&mut w, c, &[O(target), I(0)]);
        let v = stack.remove(0);
        assert_eq!(command(&w, &v).objects, [target], "{target}");
        let read = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[v, I(0)],
        );
        assert_eq!(read, [O(target)], "{target}");
    }
}

/// CommandUseObject (0x0066F770): int 0 is the action as popped (`SetInteger(0, ..)` at 0x0066F844), unchanged;
/// GetCommandInt (0x0066EC70) reads it back.
#[test]
fn command_use_object_0x0066f770_keeps_the_action_as_int_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    for action in [0, 1, 7, -1, i32::MAX] {
        let (_, mut stack) = use_object_run(&mut w, c, &[O(c), I(action)]);
        let v = stack.remove(0);
        assert_eq!(command(&w, &v).ints, [action], "{action}");
        let read = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[v, I(0)],
        );
        assert_eq!(read, [I(action)], "{action}");
    }
}

/// CommandUseObject (0x0066F770): the handler sets object 0 and int 0 alone (0x0066F836, 0x0066F844): no floats,
/// flags, strings or vectors, and not static.
#[test]
fn command_use_object_0x0066f770_carries_nothing_but_its_object_and_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    let got = use_object(&mut w, c, c, 2);
    let saved = got.to_saved().data;
    assert_eq!((saved.ints, saved.objects.clone()), (vec![2], vec![c]));
    assert!(saved.floats.is_empty() && saved.flags.is_empty(), "{:?}", got);
    assert!(saved.strings.is_empty() && saved.vectors.is_empty(), "{:?}", got);
    assert!(got.location.is_none() && got.locations.is_empty());
    assert!(!got.is_static && !got.player_issued);
}

/// CommandUseObject (0x0066F770): each call a new command (`CommandPool::New` at 0x0066F7F3) with its own sequence
/// number, pushed as a command (`StackPushEngineStructure(2, ..)` at 0x0066F85E) and queued on nothing.
#[test]
fn command_use_object_0x0066f770_makes_a_new_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let (_, stack) = use_object_run(&mut w, c, &[O(c), I(1)]);
    assert!(
        matches!(stack[..], [Value::Engine(Engine { kind: COMMAND, .. })]),
        "{stack:?}"
    );
    let a = command(&w, &stack[0]);
    let b = use_object(&mut w, c, c, 2);
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    assert_eq!((a.ints, b.ints), (vec![1], vec![2]));
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandEquipItem or CommandUnequipItem (`command`) run for `c` with the cells `cells` (the top first) and the call's
/// argument count `args`: the script's result and the stack `ScriptCommand::CommandEquipOrUnequipItem` (0x0066F8B0) leaves.
fn equip_or_unequip_run(
    w: &mut World,
    c: u32,
    command: u16,
    cells: &[Value],
    args: u8,
) -> (Result<(), String>, Vec<Value>) {
    use crate::scripting::machine::{Op, Script};
    let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action { command, args });
    ops.push(Op::Retn);
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let result = machine.run(&script, &mut Functions::new(w)).map_err(|e| e.to_string());
    (result, machine.stack().to_vec())
}

/// CommandEquipOrUnequipItem (0x0066F8B0): the item object is popped first by both (`StackPopObject` at 0x0066F8E4);
/// none there ends the handler with -0x27F (0x0066F8ED) and pushes nothing: the script fails.
#[test]
fn command_equip_or_unequip_item_0x0066f8b0_fails_the_script_without_an_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert!(equip_or_unequip_run(&mut w, c, COMMAND_EQUIP_ITEM, &[], 3).0.is_err());
    assert!(equip_or_unequip_run(&mut w, c, COMMAND_UNEQUIP_ITEM, &[], 1).0.is_err());
    assert!(
        equip_or_unequip_run(&mut w, c, COMMAND_UNEQUIP_ITEM, &[I(4)], 1)
            .0
            .is_err()
    );
}

/// CommandEquipOrUnequipItem (0x0066F8B0): object 0 is the id as popped (`SetObject(0, ..)` at 0x0066F966) for both, looked
/// up nowhere, so an id of no object, OBJECT_INVALID too, is stored.
#[test]
fn command_equip_or_unequip_item_0x0066f8b0_stores_the_item_unchecked() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    for target in [item, 0xdead, OBJECT_INVALID] {
        let equip = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(target), I(1), I(0)]).remove(0);
        let unequip = call(&mut w, c, COMMAND_UNEQUIP_ITEM, &[O(target)]).remove(0);
        assert_eq!(command(&w, &equip).objects, [target], "{target}");
        assert_eq!(command(&w, &unequip).objects, [target], "{target}");
    }
}

/// CommandEquipOrUnequipItem (0x0066F8B0): CommandEquipItem (562, the `CMP 0x232` at 0x0066F96B) is type 0x1D, EquipItem
/// (0x0066F9BC), its ints the slot and set as popped; GetCommandInt (0x0066EC70) reads them back as ints 0 and 1.
#[test]
fn command_equip_or_unequip_item_0x0066f8b0_equip_is_type_0x1d_with_the_slot_and_set() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    assert_eq!(COMMAND_EQUIP_ITEM, 0x232);
    assert_eq!(EQUIP_ITEM, 0x1D);
    let v = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(5), I(2)]).remove(0);
    assert_eq!(command(&w, &v).kind, EQUIP_ITEM);
    let get = crate::scripting::commands::names::GET_COMMAND_INT;
    assert_eq!(call(&mut w, c, get, &[v.clone(), I(0)]), [I(5)]);
    assert_eq!(call(&mut w, c, get, &[v, I(1)]), [I(2)]);
}

/// CommandEquipOrUnequipItem (0x0066F8B0): CommandUnequipItem, any number but 0x232 (`JNZ` at 0x0066F973), pops nothing
/// after the object, so the cell beneath stays; type 0x1E, UnequipItem (0x0066F9C0), with no ints.
#[test]
fn command_equip_or_unequip_item_0x0066f8b0_unequip_pops_only_the_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    assert_eq!(UNEQUIP_ITEM, 0x1E);
    let (result, stack) = equip_or_unequip_run(&mut w, c, COMMAND_UNEQUIP_ITEM, &[O(item), I(5), I(2)], 1);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(&stack[..2], [I(2), I(5)], "{stack:?}");
    assert_eq!(stack.len(), 3, "{stack:?}");
    let got = command(&w, &stack[2]);
    assert_eq!(got.kind, UNEQUIP_ITEM);
    assert!(got.ints.is_empty() && got.to_saved().data.ints.is_empty());
}

/// CommandEquipOrUnequipItem (0x0066F8B0): the handler sets object 0 and, for an equip, ints 0 and 1 alone: no floats,
/// flags, strings or vectors, and neither static.
#[test]
fn command_equip_or_unequip_item_0x0066f8b0_carries_nothing_else() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    let equip = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(1), I(0)]).remove(0);
    let unequip = call(&mut w, c, COMMAND_UNEQUIP_ITEM, &[O(item)]).remove(0);
    for v in [equip, unequip] {
        let got = command(&w, &v);
        let saved = got.to_saved().data;
        assert!(saved.floats.is_empty() && saved.flags.is_empty(), "{got:?}");
        assert!(saved.strings.is_empty() && saved.vectors.is_empty(), "{got:?}");
        assert!(got.location.is_none() && got.locations.is_empty(), "{got:?}");
        assert!(!got.is_static && !got.player_issued, "{got:?}");
    }
}

/// CommandEquipOrUnequipItem (0x0066F8B0): each call a new command (`CommandPool::New` at 0x0066F923) with its own sequence
/// number, pushed as a command (`StackPushEngineStructure(2, ..)` at 0x0066F9D5) and queued on nothing.
#[test]
fn command_equip_or_unequip_item_0x0066f8b0_makes_a_new_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let item = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    let (_, equip) = equip_or_unequip_run(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(1), I(0)], 3);
    let (_, unequip) = equip_or_unequip_run(&mut w, c, COMMAND_UNEQUIP_ITEM, &[O(item)], 1);
    for stack in [&equip, &unequip] {
        assert!(
            matches!(stack[..], [Value::Engine(Engine { kind: COMMAND, .. })]),
            "{stack:?}"
        );
    }
    let (a, b) = (command(&w, &equip[0]), command(&w, &unequip[0]));
    let again = call(&mut w, c, COMMAND_EQUIP_ITEM, &[O(item), I(1), I(0)]).remove(0);
    let again = command(&w, &again);
    assert!(a.id != 0 && b.id != 0);
    assert!(a.id != b.id && a.id != again.id && b.id != again.id);
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// The command CommandSwitchWeaponSet(set) (0x0066FA20) pushes.
fn switch_weapon_set(w: &mut World, c: u32, set: i32) -> CommandData {
    let v = call(
        w,
        c,
        crate::scripting::commands::names::COMMAND_SWITCH_WEAPON_SET,
        &[I(set)],
    )
    .remove(0);
    command(w, &v)
}

/// CommandSwitchWeaponSet (0x0066FA20): one int popped (`StackPopInteger` at 0x0066FA53); none there ends the handler
/// with -0x27F (0x0066FA5C) and pushes nothing, and the cell beneath the int stays.
#[test]
fn command_switch_weapon_set_0x0066fa20_pops_one_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    let switch = crate::scripting::commands::names::COMMAND_SWITCH_WEAPON_SET;
    assert!(equip_or_unequip_run(&mut w, c, switch, &[], 1).0.is_err());
    assert!(equip_or_unequip_run(&mut w, c, switch, &[F(1.0)], 1).0.is_err());
    let (result, stack) = equip_or_unequip_run(&mut w, c, switch, &[I(1), I(9)], 1);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 2, "{stack:?}");
    assert_eq!(stack[0], I(9));
    assert!(
        matches!(stack[1], Value::Engine(Engine { kind: COMMAND, .. })),
        "{stack:?}"
    );
}

/// CommandSwitchWeaponSet (0x0066FA20): the type is 0x28, SwitchWeaponSets (`Command::SetType(0x28)` at 0x0066FAD1).
#[test]
fn command_switch_weapon_set_0x0066fa20_makes_a_switch_weapon_sets_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(SWITCH_WEAPON_SETS, 0x28);
    assert_eq!(switch_weapon_set(&mut w, c, 1).kind, SWITCH_WEAPON_SETS);
}

/// CommandSwitchWeaponSet (0x0066FA20): int 0 is the set as popped (`SetInteger(0, ..)` at 0x0066FAC8), unchanged;
/// GetCommandInt (0x0066EC70) reads it back.
#[test]
fn command_switch_weapon_set_0x0066fa20_keeps_the_set_as_int_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    for set in [0, 1, -1, 7, i32::MAX] {
        let v = call(
            &mut w,
            c,
            crate::scripting::commands::names::COMMAND_SWITCH_WEAPON_SET,
            &[I(set)],
        )
        .remove(0);
        assert_eq!(command(&w, &v).ints, [set], "{set}");
        let read = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[v, I(0)],
        );
        assert_eq!(read, [I(set)], "{set}");
    }
}

/// CommandSwitchWeaponSet (0x0066FA20): the handler sets int 0 alone: no floats, flags, objects, strings or vectors,
/// and not static.
#[test]
fn command_switch_weapon_set_0x0066fa20_carries_nothing_but_its_int() {
    let mut w = World::default();
    let c = creature(&mut w);
    let got = switch_weapon_set(&mut w, c, 1);
    let saved = got.to_saved().data;
    assert_eq!(saved.ints, [1]);
    assert!(
        saved.floats.is_empty() && saved.flags.is_empty() && saved.objects.is_empty(),
        "{got:?}"
    );
    assert!(saved.strings.is_empty() && saved.vectors.is_empty(), "{got:?}");
    assert!(got.location.is_none() && got.locations.is_empty(), "{got:?}");
    assert!(!got.is_static && !got.player_issued, "{got:?}");
}

/// CommandSwitchWeaponSet (0x0066FA20): each call a new command (`CommandPool::New` at 0x0066FA85) with its own
/// sequence number, pushed as a command (`StackPushEngineStructure(2, ..)` at 0x0066FAE2) and queued on nothing.
#[test]
fn command_switch_weapon_set_0x0066fa20_makes_a_new_command_each_call() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = switch_weapon_set(&mut w, c, 0);
    let b = switch_weapon_set(&mut w, c, 1);
    assert_ne!(a.id, 0);
    assert_ne!(a.id, b.id);
    assert_eq!((a.ints, b.ints), (vec![0], vec![1]));
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// The command CommandSheatheWeapons or CommandUnsheatheWeapons (0x0066FB30, by `command`) pushes.
fn sheathe_or_unsheathe(w: &mut World, c: u32, number: u16) -> CommandData {
    let v = call(w, c, number, &[]).remove(0);
    command(w, &v)
}

/// CommandSheatheOrUnsheatheWeapons (0x0066FB30) as CommandSheatheWeapons (158 = 0x9E): type 0x27, Sheathing
/// (`Command::SetType(0x27)` at 0x0066FBBD), int 0 the 0 pushed for 0x9E (0x0066FBAC, `SetInteger(0, ..)` at
/// 0x0066FBB4); GetCommandInt (0x0066EC70) reads it back.
#[test]
fn command_sheathe_or_unsheathe_weapons_0x0066fb30_sheathes_with_int_0_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(COMMAND_SHEATHE_WEAPONS, 0x9E);
    assert_eq!(SHEATHING, 0x27);
    let got = sheathe_or_unsheathe(&mut w, c, COMMAND_SHEATHE_WEAPONS);
    assert_eq!(got.kind, SHEATHING);
    assert_eq!(got.ints, [0]);
    let v = call(&mut w, c, COMMAND_SHEATHE_WEAPONS, &[]).remove(0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[v, I(0)]
        ),
        [I(0)]
    );
}

/// CommandSheatheOrUnsheatheWeapons (0x0066FB30) as CommandUnsheatheWeapons (159): type 0x27, int 0 the 1 pushed
/// for any number but 0x9E (0x0066FBB0).
#[test]
fn command_sheathe_or_unsheathe_weapons_0x0066fb30_draws_with_int_0_one() {
    let mut w = World::default();
    let c = creature(&mut w);
    let got = sheathe_or_unsheathe(&mut w, c, COMMAND_UNSHEATHE_WEAPONS);
    assert_eq!(got.kind, SHEATHING);
    assert_eq!(got.ints, [1]);
    let v = call(&mut w, c, COMMAND_UNSHEATHE_WEAPONS, &[]).remove(0);
    assert_eq!(
        call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[v, I(0)]
        ),
        [I(1)]
    );
}

/// CommandSheatheOrUnsheatheWeapons (0x0066FB30): no pop at all; the stack beneath is left as it was and the one
/// command pushed on it (`StackPushEngineStructure(2, ..)` at 0x0066FBCE), queued on nothing, nothing else set.
#[test]
fn command_sheathe_or_unsheathe_weapons_0x0066fb30_pops_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    for command in [COMMAND_SHEATHE_WEAPONS, COMMAND_UNSHEATHE_WEAPONS] {
        let (result, stack) = equip_or_unequip_run(&mut w, c, command, &[I(9), F(2.0)], 0);
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(stack.len(), 3, "{stack:?}");
        assert_eq!((&stack[0], &stack[1]), (&F(2.0), &I(9)), "{stack:?}");
        assert!(
            matches!(stack[2], Value::Engine(Engine { kind: COMMAND, .. })),
            "{stack:?}"
        );
        let got = sheathe_or_unsheathe(&mut w, c, command);
        let saved = got.to_saved().data;
        assert!(
            saved.floats.is_empty() && saved.flags.is_empty() && saved.objects.is_empty(),
            "{got:?}"
        );
        assert!(saved.strings.is_empty() && saved.vectors.is_empty(), "{got:?}");
        assert!(!got.is_static && !got.player_issued, "{got:?}");
    }
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandJumpToObject (0x0066FEF0): one object popped (`StackPopObject` at 0x0066FF37); none there ends the handler
/// with -0x27F (0x0066FF40) and pushes nothing, and the cell beneath the object stays.
#[test]
fn command_jump_to_object_0x0066fef0_pops_one_object() {
    let mut w = World::default();
    let c = creature(&mut w);
    let jump = crate::scripting::commands::names::COMMAND_JUMP_TO_OBJECT;
    assert!(equip_or_unequip_run(&mut w, c, jump, &[], 1).0.is_err());
    assert!(equip_or_unequip_run(&mut w, c, jump, &[I(1)], 1).0.is_err());
    let (result, stack) = equip_or_unequip_run(&mut w, c, jump, &[O(c), I(9)], 1);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 2, "{stack:?}");
    assert_eq!(stack[0], I(9));
    assert!(
        matches!(stack[1], Value::Engine(Engine { kind: COMMAND, .. })),
        "{stack:?}"
    );
}

/// CommandJumpToObject (0x0066FEF0): the type is 9, JumpToObject (`Command::SetType(9)` at 0x0066FFAC), and
/// GetCommandType (0x0066EBA0) reads it back.
#[test]
fn command_jump_to_object_0x0066fef0_makes_a_jump_to_object_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(super::JUMP_TO_OBJECT, 9);
    let v = call(
        &mut w,
        c,
        crate::scripting::commands::names::COMMAND_JUMP_TO_OBJECT,
        &[O(c)],
    )
    .remove(0);
    assert_eq!(command(&w, &v).kind, super::JUMP_TO_OBJECT);
    let kind = call(&mut w, c, crate::scripting::commands::names::GET_COMMAND_TYPE, &[v]);
    assert_eq!(kind, [I(super::JUMP_TO_OBJECT)]);
}

/// CommandJumpToObject (0x0066FEF0): object 0 is the target as popped (`SetObject(0, ..)` at 0x0066FFA3), looked up
/// nowhere: an object, OBJECT_INVALID and an id not in the world are all kept; GetCommandObject reads it back. Nothing
/// else is set, and the command is queued on nobody.
#[test]
fn command_jump_to_object_0x0066fef0_keeps_the_target_as_object_0() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    for target in [t, OBJECT_INVALID, 0xdead] {
        let v = call(
            &mut w,
            c,
            crate::scripting::commands::names::COMMAND_JUMP_TO_OBJECT,
            &[O(target)],
        )
        .remove(0);
        let got = command(&w, &v);
        let saved = got.to_saved().data;
        assert_eq!(saved.objects, [target], "{got:?}");
        assert!(
            saved.ints.is_empty() && saved.floats.is_empty() && saved.flags.is_empty(),
            "{got:?}"
        );
        assert!(saved.strings.is_empty() && saved.vectors.is_empty(), "{got:?}");
        assert!(!got.is_static && !got.player_issued, "{got:?}");
        let read = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[v, I(0)],
        );
        assert_eq!(read, [O(target)], "{target}");
    }
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandUseAbility(nAbility, oTarget, vTarget, fConjureTime, sItemTag)'s cells, the top first: the ability, the
/// target, the point's z, y and x (`StackPopVector` pops z first), the conjure time and the tag.
fn use_ability_cells(ability: i32, target: u32, point: Vec3, conjure: f32, tag: &str) -> Vec<Value> {
    vec![
        I(ability),
        O(target),
        F(point.z),
        F(point.y),
        F(point.x),
        F(conjure),
        Value::String(tag.into()),
    ]
}

/// The command CommandUseAbility (0x006701B0) pushes for these arguments.
fn use_ability(
    w: &mut World,
    c: u32,
    ability: i32,
    target: u32,
    point: Vec3,
    conjure: f32,
    tag: &str,
) -> (Value, CommandData) {
    let cells = use_ability_cells(ability, target, point, conjure, tag);
    let (result, mut stack) =
        equip_or_unequip_run(w, c, crate::scripting::commands::names::COMMAND_USE_ABILITY, &cells, 5);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 1, "{stack:?}");
    let v = stack.remove(0);
    let got = command(w, &v);
    (v, got)
}

/// CommandUseAbility (0x006701B0): the ability (`StackPopInteger` at 0x00670227), the target (`StackPopObject` at
/// 0x0067023B), the point (`StackPopVector` at 0x0067024F), the conjure time (`StackPopFloat` at 0x0067026D) and the tag
/// (`StackPopString` at 0x0067028E), in that order; any of them missing or of another type ends the handler with -0x27F
/// (0x006702A8) and pushes nothing, the cell beneath the five staying.
#[test]
fn command_use_ability_0x006701b0_pops_its_five_arguments_in_order() {
    let mut w = World::default();
    let c = creature(&mut w);
    let use_ability = crate::scripting::commands::names::COMMAND_USE_ABILITY;
    let good = use_ability_cells(3, c, Vec3::new(1.0, 2.0, 3.0), 0.5, "tag");
    for wrong in 0..good.len() {
        let mut cells = good.clone();
        cells[wrong] = match cells[wrong] {
            Value::Object(_) | Value::Float(_) | Value::String(_) => I(1),
            _ => F(1.0),
        };
        assert!(
            equip_or_unequip_run(&mut w, c, use_ability, &cells, 5).0.is_err(),
            "cell {wrong}"
        );
        assert!(
            equip_or_unequip_run(&mut w, c, use_ability, &good[..wrong], 5)
                .0
                .is_err(),
            "{wrong} cells"
        );
    }
    let mut cells = good.clone();
    cells.push(I(9));
    let (result, stack) = equip_or_unequip_run(&mut w, c, use_ability, &cells, 5);
    assert!(result.is_ok(), "{result:?}");
    assert_eq!(stack.len(), 2, "{stack:?}");
    assert_eq!(stack[0], I(9));
    assert!(
        matches!(stack[1], Value::Engine(Engine { kind: COMMAND, .. })),
        "{stack:?}"
    );
}

/// CommandUseAbility (0x006701B0): the type is 0x19, UseAbility (`Command::SetType(0x19)` at 0x00670348), which
/// GetCommandType reads back; the command is queued on nobody.
#[test]
fn command_use_ability_0x006701b0_makes_a_use_ability_command() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(USE_ABILITY, 0x19);
    let (v, got) = use_ability(&mut w, c, 3, c, Vec3::ZERO, 0.5, "");
    assert_eq!(got.kind, USE_ABILITY);
    assert_ne!(got.id, 0);
    assert_eq!(
        call(&mut w, c, crate::scripting::commands::names::GET_COMMAND_TYPE, &[v]),
        [I(USE_ABILITY)]
    );
    let o = w.get(c).unwrap();
    assert!(o.commands.is_empty() && o.current.is_none());
}

/// CommandUseAbility (0x006701B0): int 0 the ability (`SetInteger(0, ..)` at 0x006702F9), float 0 the conjure time as
/// given, negative too (`SetFloat(0, ..)` at 0x00670326), string 0 the tag as given (`SetString(0, ..)` at 0x0067033F),
/// one of each; GetCommandInt and GetCommandFloat read them back.
#[test]
fn command_use_ability_0x006701b0_keeps_ability_conjure_time_and_tag() {
    let mut w = World::default();
    let c = creature(&mut w);
    for (ability, conjure, tag) in [(3, 0.5, "tag"), (-1, -1.0, ""), (0, 2.25, "Gen_IM_Potion")] {
        let (v, got) = use_ability(&mut w, c, ability, c, Vec3::ZERO, conjure, tag);
        let saved = got.to_saved().data;
        assert_eq!(saved.ints, [ability], "{got:?}");
        assert_eq!(saved.floats, [conjure], "{got:?}");
        assert_eq!(saved.strings, [tag.to_string()], "{got:?}");
        assert!(
            saved.flags.is_empty() && !got.is_static && !got.player_issued,
            "{got:?}"
        );
        let int = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_INT,
            &[v.clone(), I(0)],
        );
        assert_eq!(int, [I(ability)]);
        let float = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_FLOAT,
            &[v, I(0)],
        );
        assert_eq!(float, [F(conjure)]);
    }
}

/// CommandUseAbility (0x006701B0): object 0 the target as popped, looked up nowhere (`SetObject(0, ..)` at 0x00670307):
/// an object, OBJECT_INVALID and an id not in the world are all kept; vector 0 the point as popped (`SetVector(0, ..)`
/// at 0x00670315), its only vector.
#[test]
fn command_use_ability_0x006701b0_keeps_the_target_and_the_point() {
    let mut w = World::default();
    let c = creature(&mut w);
    let t = w.add(ObjectType::Creature, "t", "t", w.module(), Vec3::ZERO);
    let point = Vec3::new(1.5, -2.0, 3.25);
    for target in [t, OBJECT_INVALID, 0xdead] {
        let (v, got) = use_ability(&mut w, c, 3, target, point, 0.5, "");
        let saved = got.to_saved().data;
        assert_eq!(saved.objects[0], target, "{got:?}");
        assert_eq!(saved.vectors, [point], "{got:?}");
        let read = call(
            &mut w,
            c,
            crate::scripting::commands::names::GET_COMMAND_OBJECT,
            &[v, I(0)],
        );
        assert_eq!(read, [O(target)], "{target}");
    }
}

/// CommandUseAbility (0x006701B0): object 1 is OBJECT_INVALID (`SetObject(1, -1)` at 0x00670331), so the command holds
/// two objects; GetCommandObject(c, 1) reads -1, and a SetCommandObject (0x0066EFC0) at index 2 grows the list past an
/// object 1 that is already there: it stays OBJECT_INVALID, not the id 0 a gap is filled with.
#[test]
fn command_use_ability_0x006701b0_sets_object_1_invalid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let (v, got) = use_ability(&mut w, c, 3, c, Vec3::ZERO, 0.5, "");
    assert_eq!(got.objects, [c, OBJECT_INVALID]);
    assert_eq!(got.to_saved().data.objects, [c, OBJECT_INVALID]);
    let read = call(
        &mut w,
        c,
        crate::scripting::commands::names::GET_COMMAND_OBJECT,
        &[v.clone(), I(1)],
    );
    assert_eq!(read, [O(OBJECT_INVALID)]);
    let set = call(
        &mut w,
        c,
        crate::scripting::commands::names::SET_COMMAND_OBJECT,
        &[v, O(c), I(2)],
    )
    .remove(0);
    assert_eq!(command(&w, &set).objects, [c, OBJECT_INVALID, c]);
    let read = call(
        &mut w,
        c,
        crate::scripting::commands::names::GET_COMMAND_OBJECT,
        &[set, I(1)],
    );
    assert_eq!(read, [O(OBJECT_INVALID)]);
}

/// RegisterEventListener(oTarget, oListener, nEventType) run by a script for `caller`.
fn register_listener(w: &mut World, caller: u32, target: u32, listener: u32, kind: i32) {
    let got = call(
        w,
        caller,
        crate::scripting::commands::names::REGISTER_EVENT_LISTENER,
        &[O(target), O(listener), I(kind)],
    );
    assert!(got.is_empty(), "{got:?}");
}

/// UnregisterEventListener(oTarget, oListener, nEventType) run by a script for `caller`.
fn unregister_listener(w: &mut World, caller: u32, target: u32, listener: u32, kind: i32) {
    let got = call(
        w,
        caller,
        crate::scripting::commands::names::UNREGISTER_EVENT_LISTENER,
        &[O(target), O(listener), I(kind)],
    );
    assert!(got.is_empty(), "{got:?}");
}

/// An area and three creatures in it.
fn area_and_listeners(w: &mut World) -> (u32, [u32; 3]) {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let l = [0, 1, 2].map(|i| w.add(ObjectType::Creature, &format!("l{i}"), "l", area, Vec3::ZERO));
    (area, l)
}

/// CCArea::UnregisterEventListener (0x0067FAF0): every copy of the listener is taken off the area's record of the type
/// (`Core::VectorRemoveValue` 0x004E9640 at 0x0067FB0E, `std::remove` then `erase`), one registered twice included, and
/// the others keep the order they were registered in.
#[test]
fn ccarea_unregister_event_listener_0x0067faf0_removes_every_copy_keeping_the_order() {
    let mut w = World::default();
    let (area, [a, b, c]) = area_and_listeners(&mut w);
    for l in [a, b, a, c, b] {
        register_listener(&mut w, a, area, l, 5);
    }
    assert_eq!(w.listeners_of(area, 5), [a, b, a, c, b]);
    unregister_listener(&mut w, a, area, a, 5);
    assert_eq!(w.listeners_of(area, 5), [b, c, b]);
    unregister_listener(&mut w, a, area, b, 5);
    assert_eq!(w.listeners_of(area, 5), [c]);
    unregister_listener(&mut w, a, area, c, 5);
    assert!(w.listeners_of(area, 5).is_empty());
    // An emptied record is reused by the next registration, appended as before.
    register_listener(&mut w, a, area, b, 5);
    register_listener(&mut w, a, area, a, 5);
    assert_eq!(w.listeners_of(area, 5), [b, a]);
}

/// CCArea::UnregisterEventListener (0x0067FAF0): an area with no record of the type (`FindEventListenerEntry`
/// 0x0067C010 null, `JZ` at 0x0067FAFC), or whose record does not hold the listener, is left as it was; the script
/// goes on and nothing is pushed.
#[test]
fn ccarea_unregister_event_listener_0x0067faf0_changes_nothing_without_record_or_listener() {
    let mut w = World::default();
    let (area, [a, b, c]) = area_and_listeners(&mut w);
    unregister_listener(&mut w, a, area, a, 5);
    assert!(w.listeners_of(area, 5).is_empty());
    register_listener(&mut w, a, area, a, 5);
    register_listener(&mut w, a, area, b, 5);
    unregister_listener(&mut w, a, area, c, 5);
    unregister_listener(&mut w, a, area, OBJECT_INVALID, 5);
    assert_eq!(w.listeners_of(area, 5), [a, b]);
}

/// CCArea::UnregisterEventListener (0x0067FAF0): only the record of the given type on this area is changed: the
/// listener's registrations for another type of the area, and for the same type on another area, stay.
#[test]
fn ccarea_unregister_event_listener_0x0067faf0_touches_only_its_type_on_its_area() {
    let mut w = World::default();
    let (area, [a, b, _]) = area_and_listeners(&mut w);
    let other = w.add(ObjectType::Area, "o", "o", w.module(), Vec3::ZERO);
    register_listener(&mut w, a, area, a, 5);
    register_listener(&mut w, a, area, a, 6);
    register_listener(&mut w, a, area, b, 6);
    register_listener(&mut w, a, other, a, 5);
    unregister_listener(&mut w, a, area, a, 5);
    assert!(w.listeners_of(area, 5).is_empty());
    assert_eq!(w.listeners_of(area, 6), [a, b]);
    assert_eq!(w.listeners_of(other, 5), [a]);
}

/// CCArea::RegisterEventListener (0x00682930): the listener goes last in the area's record of the type (0x00682A30, or
/// `vector::insert` at the end 0x006F1160), so the type's listeners are in the order they were registered.
#[test]
fn ccarea_register_event_listener_0x00682930_appends_in_registration_order() {
    let mut w = World::default();
    let (area, [a, b, c]) = area_and_listeners(&mut w);
    register_listener(&mut w, a, area, c, 5);
    register_listener(&mut w, a, area, a, 5);
    register_listener(&mut w, a, area, b, 5);
    assert_eq!(w.listeners_of(area, 5), [c, a, b]);
}

/// UnregisterEventListener (0x00658F20): the pops are the target (0x00658F2E), then the listener (0x00658F4D), then the
/// type (0x00658F60); the target's record of the type loses the listener, and nothing is pushed (0x00658FA7 returns 0).
#[test]
fn unregistereventlistener_0x00658f20_pops_target_listener_then_type() {
    let mut w = World::default();
    let (area, [a, b, _]) = area_and_listeners(&mut w);
    register_listener(&mut w, a, area, b, 5);
    register_listener(&mut w, a, b, area, 5);
    unregister_listener(&mut w, a, area, b, 5);
    assert!(w.listeners_of(area, 5).is_empty());
    assert_eq!(w.listeners_of(b, 5), [area]);
}

/// UnregisterEventListener (0x00658F20): a `CCObject` target (slot +0x18, 0x00658F87) goes to
/// `CCObject::UnregisterEventListener` (0x006983A0 at 0x00658FA2), which takes every copy of the listener off the
/// creature's record of the type (0x004E9640), keeping the others in order.
#[test]
fn unregistereventlistener_0x00658f20_creature_target_loses_every_copy() {
    let mut w = World::default();
    let (_, [a, b, c]) = area_and_listeners(&mut w);
    for l in [b, c, b] {
        register_listener(&mut w, a, a, l, 5);
    }
    unregister_listener(&mut w, a, a, b, 5);
    assert_eq!(w.listeners_of(a, 5), [c]);
}

/// UnregisterEventListener (0x00658F20): an area (type byte 4, 0x00658FB3) goes to `CCArea::UnregisterEventListener`
/// (0x0067FAF0 at 0x00658FCC) and the module (type byte 3, 0x00658FDA) to `CCModule::UnregisterEventListener`
/// (0x005FFD50 at 0x00658FF3), each its own record of the type changed.
#[test]
fn unregistereventlistener_0x00658f20_area_and_module_targets_lose_the_listener() {
    let mut w = World::default();
    let (area, [a, b, _]) = area_and_listeners(&mut w);
    let module = w.module();
    for target in [area, module] {
        register_listener(&mut w, a, target, a, 5);
        register_listener(&mut w, a, target, b, 5);
    }
    unregister_listener(&mut w, a, module, a, 5);
    assert_eq!(w.listeners_of(module, 5), [b]);
    assert_eq!(w.listeners_of(area, 5), [a, b]);
    unregister_listener(&mut w, a, area, a, 5);
    assert_eq!(w.listeners_of(area, 5), [b]);
}

/// UnregisterEventListener (0x00658F20): only the given type's record of the target changes; the same listener on
/// another type of the creature, and other listeners of the type, stay (0x00697350 finds the type's record).
#[test]
fn unregistereventlistener_0x00658f20_touches_only_the_type() {
    let mut w = World::default();
    let (_, [a, b, c]) = area_and_listeners(&mut w);
    register_listener(&mut w, a, a, b, 5);
    register_listener(&mut w, a, a, c, 5);
    register_listener(&mut w, a, a, b, 6);
    unregister_listener(&mut w, a, a, b, 5);
    assert_eq!(w.listeners_of(a, 5), [c]);
    assert_eq!(w.listeners_of(a, 6), [b]);
}

/// UnregisterEventListener (0x00658F20): unlike RegisterEventListener there is no type filter; EVENT_TYPE_LISTENER,
/// a type from 0x69 up and a negative type are all taken off (no compare before 0x00658FA2).
#[test]
fn unregistereventlistener_0x00658f20_has_no_type_filter() {
    let mut w = World::default();
    let (_, [a, b, _]) = area_and_listeners(&mut w);
    let kinds = [crate::scripting::events::LISTENER, 0x69, 1000, -1];
    for k in kinds {
        w.listen(a, b, k);
    }
    for k in kinds {
        unregister_listener(&mut w, a, a, b, k);
        assert!(w.listeners_of(a, k).is_empty(), "{k}");
    }
}

/// UnregisterEventListener (0x00658F20): an id `GetGameObjectById` (0x005D5840) does not find (`JZ` at 0x00658F7E),
/// or the party (neither a `CCObject`, an area nor the module, `JNZ` at 0x00658FDC), changes nothing: the script goes
/// on, nothing is pushed, and other targets' records stay.
#[test]
fn unregistereventlistener_0x00658f20_unknown_or_party_target_changes_nothing() {
    let mut w = World::default();
    let (area, [a, b, _]) = area_and_listeners(&mut w);
    let party = w.add(ObjectType::Party, "", "", OBJECT_INVALID, Vec3::ZERO);
    register_listener(&mut w, a, area, b, 5);
    register_listener(&mut w, a, party, b, 5);
    unregister_listener(&mut w, a, party, b, 5);
    unregister_listener(&mut w, a, 0x7FFF_0000, b, 5);
    unregister_listener(&mut w, a, OBJECT_INVALID, b, 5);
    assert!(w.listeners_of(party, 5).is_empty());
    assert_eq!(w.listeners_of(area, 5), [b]);
}

/// CCArea::RegisterEventListener (0x00682930): no check for a listener already there: one registered twice is held
/// twice, the copies where they were appended; the area itself and an id not in the world are taken as well.
#[test]
fn ccarea_register_event_listener_0x00682930_keeps_duplicates_and_any_id() {
    let mut w = World::default();
    let (area, [a, b, _]) = area_and_listeners(&mut w);
    register_listener(&mut w, a, area, a, 5);
    register_listener(&mut w, a, area, b, 5);
    register_listener(&mut w, a, area, a, 5);
    register_listener(&mut w, a, area, area, 5);
    register_listener(&mut w, a, area, 0xdead, 5);
    assert_eq!(w.listeners_of(area, 5), [a, b, a, area, 0xdead]);
}

/// CCArea::RegisterEventListener (0x00682930): a type with no record (`FindEventListenerEntry` 0x0067C010 null) gets
/// one, made for that type (0x0068299E), whatever the order the types come in (the record put before the first of a
/// higher type, `JL` at 0x006829DD); each type's listeners are its own, and a registration for one leaves the others.
#[test]
fn ccarea_register_event_listener_0x00682930_keeps_one_record_per_type() {
    let mut w = World::default();
    let (area, [a, b, c]) = area_and_listeners(&mut w);
    register_listener(&mut w, a, area, a, 9);
    register_listener(&mut w, a, area, b, 2);
    register_listener(&mut w, a, area, c, 5);
    register_listener(&mut w, a, area, c, 9);
    register_listener(&mut w, a, area, a, 2);
    assert_eq!(w.listeners_of(area, 9), [a, c]);
    assert_eq!(w.listeners_of(area, 2), [b, a]);
    assert_eq!(w.listeners_of(area, 5), [c]);
    assert!(w.listeners_of(area, 7).is_empty());
}

/// IsLocationValid (0x0065AE20) of `l`, run by `c`.
fn is_location_valid(w: &mut World, c: u32, l: Location) -> Vec<Value> {
    let v = Functions::new(w).keep_location(l);
    call(w, c, IS_LOCATION_VALID, &[v])
}

/// A location in `area` at `position` with the orientation vector `v`, kept as it is.
fn located(area: u32, position: Vec3, v: Vec3) -> Location {
    Location {
        area,
        position,
        ..Location::default()
    }
    .with_vector(v)
}

/// IsLocationValid (0x0065AE20): an area's id (GetAreaById 0x005D5960 nonzero at 0x0065AE71) and a position off the
/// origin answer 1, whatever the orientation.
#[test]
fn islocationvalid_0x0065ae20_an_area_and_a_position_off_the_origin_is_valid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for v in [Vec3::ZERO, Vec3::new(0.0, 1.0, 0.0)] {
        assert_eq!(
            is_location_valid(&mut w, c, located(area, Vec3::new(1.0, 2.0, 3.0), v)),
            [I(1)]
        );
    }
}

/// IsLocationValid (0x0065AE20): an area id that names no area (GetAreaById null, ESI cleared at 0x0065AE7A) answers 0,
/// whatever its position and orientation: OBJECT_INVALID, a creature's, a placeable's, an id not found.
#[test]
fn islocationvalid_0x0065ae20_an_area_id_that_is_no_area_is_invalid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for not_area in [OBJECT_INVALID, c, chest, 0x7777] {
        let l = located(not_area, Vec3::new(1.0, 2.0, 3.0), Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(is_location_valid(&mut w, c, l), [I(0)], "id {not_area}");
    }
}

/// IsLocationValid (0x0065AE20): in an area, at (0, 0, 0) with an orientation of magnitude 0 (the FCOMs at
/// 0x0065AEBF..0x0065AED5, Magnitude 0x00451990 against 0.0, ESI cleared at 0x0065AEFA) answers 0: the empty location too.
#[test]
fn islocationvalid_0x0065ae20_the_origin_with_an_empty_orientation_is_invalid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    assert_eq!(
        is_location_valid(&mut w, c, located(area, Vec3::ZERO, Vec3::ZERO)),
        [I(0)]
    );
    let empty = Location {
        area,
        ..Location::empty()
    };
    assert_eq!(is_location_valid(&mut w, c, empty), [I(0)]);
}

/// IsLocationValid (0x0065AE20): in an area at (0, 0, 0), any orientation with a length answers 1 (`JP` at 0x0065AEF8):
/// one made from a facing, held as the facing alone or as its vector, and one kept as it is.
#[test]
fn islocationvalid_0x0065ae20_the_origin_with_an_orientation_is_valid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for facing in [0.0, 90.0, -180.0] {
        let held = Location {
            area,
            position: Vec3::ZERO,
            facing,
            orientation: None,
        };
        assert_eq!(is_location_valid(&mut w, c, held), [I(1)], "facing {facing}");
        let made = located(area, Vec3::ZERO, Vec3::from_angle(facing));
        assert_eq!(is_location_valid(&mut w, c, made), [I(1)], "facing {facing}");
    }
    let up = located(area, Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0));
    assert_eq!(is_location_valid(&mut w, c, up), [I(1)]);
}

/// IsLocationValid (0x0065AE20): with the zero orientation, a single nonzero component of the position is enough (each
/// FCOM's `JP` at 0x0065AEC8, 0x0065AED3, 0x0065AEDE skips the rejection).
#[test]
fn islocationvalid_0x0065ae20_any_one_position_component_off_zero_is_valid() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    for p in [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ] {
        assert_eq!(
            is_location_valid(&mut w, c, located(area, p, Vec3::ZERO)),
            [I(1)],
            "{p:?}"
        );
    }
}

/// IsLocationValid (0x0065AE20): the FCOM with 0 takes -0.0 as equal, so a position of negative zeros with the zero
/// orientation is the origin and answers 0.
#[test]
fn islocationvalid_0x0065ae20_a_negative_zero_position_is_the_origin() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let l = located(area, Vec3::new(-0.0, -0.0, -0.0), Vec3::new(-0.0, 0.0, -0.0));
    assert_eq!(is_location_valid(&mut w, c, l), [I(0)]);
}

/// IsLocationValid (0x0065AE20): `Vector3::Magnitude` (0x00451990) stores the squares' sum as a float, so an orientation
/// whose squares underflow it has magnitude 0 and at the origin answers 0; one a little longer has a length and answers 1.
#[test]
fn islocationvalid_0x0065ae20_an_orientation_whose_squares_underflow_has_no_magnitude() {
    let mut w = World::default();
    let c = creature(&mut w);
    let area = w.get(c).unwrap().area;
    let tiny = located(area, Vec3::ZERO, Vec3::new(1e-30, 0.0, 1e-30));
    assert_eq!(is_location_valid(&mut w, c, tiny), [I(0)]);
    let short = located(area, Vec3::ZERO, Vec3::new(1e-10, 0.0, 0.0));
    assert_eq!(is_location_valid(&mut w, c, short), [I(1)]);
}
