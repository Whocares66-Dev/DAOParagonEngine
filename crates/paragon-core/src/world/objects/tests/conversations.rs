//! Conversation commands, dialogue state, and mode changes.

use super::{area_with, float, int, object, run, run_with};
use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    BEGIN_CONVERSATION, DIALOG_IS_AMBIENT, GET_CONVERSATION_ENTRY_PARAMETER, GET_PC_SPEAKER, HAS_CONVERSATION,
};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::call;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// HasConversation (0x0065DB60): an object whose dialog resref is set answers 1
/// (`ForScript_HasConversation` 0x00A29F60 non-zero, pushed as 1 at 0x0065DBB8).
#[test]
fn has_conversation_0x0065db60_an_object_with_a_dialog_answers_1() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::world::area::load_template_dialog(world.get_mut(c).unwrap(), "Some_Talk");
    crate::world::area::load_template_dialog(world.get_mut(p).unwrap(), "statue_talk");
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c)]), [I(1)]);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(p)]), [I(1)]);
}

/// HasConversation (0x0065DB60): an object with no dialog, or an empty one, answers 0.
#[test]
fn has_conversation_0x0065db60_an_object_without_a_dialog_answers_0() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::world::area::load_template_dialog(world.get_mut(p).unwrap(), "");
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c)]), [I(0)]);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(p)]), [I(0)]);
}

/// HasConversation (0x0065DB60): an id `GetObjectById` (0x005D5BE0) does not find answers 0 (the `JZ` at 0x0065DB9C).
#[test]
fn has_conversation_0x0065db60_no_object_answers_0() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(OBJECT_INVALID)]), [I(0)]);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c + 1000)]), [I(0)]);
}

/// HasConversation (0x0065DB60): an area, the module and the party are no `CCObject` to `GetObjectById` and answer 0,
/// whatever flag they carry.
#[test]
fn has_conversation_0x0065db60_an_area_the_module_or_the_party_answers_0() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let (module, party) = (world.module(), world.party());
    for o in [area, module, party] {
        if let Some(x) = world.get_mut(o) {
            x.dialog.conversation = "own".into();
        }
        assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(o)]), [I(0)]);
    }
}

/// HasConversation (0x0065DB60) reads the object's current dialog (+0x3D8): an instance's empty Conversation over a
/// template's (`CCObject::ReadFields` 0x0069AAD0, CopyLowered at 0x0069B21F) answers 0, a set one over none 1.
#[test]
fn has_conversation_0x0065db60_follows_the_instance_conversation() {
    use crate::world::area::{InstanceReactions, load_template_dialog};
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    load_template_dialog(world.get_mut(c).unwrap(), "template_dlg");
    let empty = InstanceReactions {
        conversation: Some(String::new()),
        ..InstanceReactions::default()
    };
    world.read_instance_reactions(c, &empty);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(c)]), [I(0)]);
    let set = InstanceReactions {
        conversation: Some("Instance_Dlg".into()),
        ..InstanceReactions::default()
    };
    world.read_instance_reactions(p, &set);
    assert_eq!(call(&mut world, c, HAS_CONVERSATION, &[O(p)]), [I(1)]);
}

/// The argument-less command `command` run by `caller` over the int `under`: what the stack holds after.
fn run_over(world: &mut World, caller: u32, command: u16, under: i32) -> Vec<Value> {
    run(world, caller, vec![int(under), Op::Action { command, args: 0 }])
}

/// GetPCSpeaker (0x00661870): in a script run on a valid object, the controlled creature (GetControlledCreatureId
/// 0x005D5CA0 at 0x0066187F), a conversation or none.
#[test]
fn get_pc_speaker_0x00661870_answers_the_controlled_creature() {
    let mut world = World::default();
    let hero = world.hero();
    crate::game::party::selection::set_selection(&mut world, hero, false);
    assert_eq!(
        run_over(&mut world, hero, GET_PC_SPEAKER, 4),
        [Value::Int(4), Value::Object(hero)]
    );
}

/// No conversation state is read: a follower the player controls is answered rather than the hero, whoever runs the
/// script (a placeable, the module).
#[test]
fn get_pc_speaker_0x00661870_a_controlled_follower_is_answered_whoever_asks() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let follower = world.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    crate::game::party::selection::set_selection(&mut world, follower, false);
    let module = world.module();
    for caller in [hero, follower, p, module] {
        assert_eq!(
            run_over(&mut world, caller, GET_PC_SPEAKER, 4),
            [Value::Int(4), Value::Object(follower)],
            "caller {caller}"
        );
    }
}

/// A script run with no valid object (RunScript's flag clear, as Deprecated_ExecuteScript of a target not found runs it
/// at 0x00653E99, OBJECT_SELF invalid): OBJECT_INVALID (the -1 at 0x00661870, the `JNZ` at 0x00661877 skipping the
/// call), though a creature is controlled.
#[test]
fn get_pc_speaker_0x00661870_a_script_on_no_object_answers_invalid() {
    let mut world = World::default();
    let hero = world.hero();
    crate::game::party::selection::set_selection(&mut world, hero, false);
    assert_eq!(
        run_over(&mut world, OBJECT_INVALID, GET_PC_SPEAKER, 4),
        [Value::Int(4), Value::Object(OBJECT_INVALID)]
    );
}

/// StackPushObject (0x00A2D980, called at 0x0066188B) and no pop: the values beneath stay, in their order, the object
/// above.
#[test]
fn get_pc_speaker_0x00661870_pops_nothing_and_pushes_one_object() {
    let mut world = World::default();
    let hero = world.hero();
    crate::game::party::selection::set_selection(&mut world, hero, false);
    let got = run(
        &mut world,
        hero,
        vec![
            int(7),
            float(1.5),
            Op::Action {
                command: GET_PC_SPEAKER,
                args: 0,
            },
        ],
    );
    assert_eq!(got, [Value::Int(7), Value::Float(1.5), Value::Object(hero)]);
}

/// `DIALOGISAMBIENT` (0x0065DC00) pushes 1 for the client app's +0x214 byte set and 0 for it clear (`SETNZ` at
/// 0x0065DC0F): clear before any conversation action or condition has run.
#[test]
fn dialog_is_ambient_0x0065dc00_pushes_the_ambient_byte_as_one_or_zero() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(0)]);
    for (ambient, pushed) in [(true, 1), (false, 0)] {
        world.conversation_state_mut().globals.ambient = ambient;
        assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(pushed)]);
    }
}

/// `DIALOGISAMBIENT` (0x0065DC00) only reads the byte: asked again, and with the conversation over, it answers the
/// same, the flag neither cleared nor restored.
#[test]
fn dialog_is_ambient_0x0065dc00_leaves_the_flag_as_it_is() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.ask_and_take(GameMode::Dialog, true);
    world.conversation_state_mut().globals.ambient = true;
    assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(1)]);
    world.leave_dialogue();
    assert_eq!(call(&mut world, c, DIALOG_IS_AMBIENT, &[]), [Value::Int(1)]);
    assert!(world.conversation_state().globals.ambient);
}

/// `GETCONVERSATIONENTRYPARAMETER` (0x0065DBD0) pushes the client app's +0x210 as it holds it (0x0065DBD5): 0 before
/// any conversation action or condition has run, then the last one's ScriptParameter, a negative one as it is.
#[test]
fn get_conversation_entry_parameter_0x0065dbd0_pushes_the_last_parameter_set() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert_eq!(
        call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
        [Value::Int(0)]
    );
    for parameter in [3, -2] {
        world.conversation_state_mut().globals.parameter = parameter;
        assert_eq!(
            call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
            [Value::Int(parameter)]
        );
    }
}

/// `GETCONVERSATIONENTRYPARAMETER` (0x0065DBD0) only reads the global: asked again, and with the conversation over, it
/// answers the same, the value neither cleared nor restored.
#[test]
fn get_conversation_entry_parameter_0x0065dbd0_leaves_the_parameter_as_it_is() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.ask_and_take(GameMode::Dialog, true);
    world.conversation_state_mut().globals.parameter = 5;
    assert_eq!(
        call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
        [Value::Int(5)]
    );
    world.leave_dialogue();
    assert_eq!(
        call(&mut world, c, GET_CONVERSATION_ENTRY_PARAMETER, &[]),
        [Value::Int(5)]
    );
    assert_eq!(world.conversation_state().globals.parameter, 5);
}

/// `DIALOGISAMBIENT` (0x0065DC00) and `GETCONVERSATIONENTRYPARAMETER` (0x0065DBD0; no StackPop in it) pop nothing: what
/// lay on the stack stays under the one int pushed, and the caller, an object or none, does not change the answer.
#[test]
fn the_conversation_globals_pop_nothing_whatever_the_caller() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    world.conversation_state_mut().globals = crate::conversation::globals::ConversationGlobals {
        parameter: 9,
        ambient: true,
    };
    // (case, the command, the stack under it, the int pushed)
    let cases = [
        ("DialogIsAmbient", DIALOG_IS_AMBIENT, 4, 1),
        ("GetConversationEntryParameter", GET_CONVERSATION_ENTRY_PARAMETER, 1, 9),
    ];
    for (case, command, under, pushed) in cases {
        for caller in [c, OBJECT_INVALID] {
            assert_eq!(
                run_over(&mut world, caller, command, under),
                [I(under), I(pushed)],
                "{case} by {caller}"
            );
        }
    }
}

/// A conversation begun in dialogue mode deactivates the creatures that were hostile when they were grouped, and the
/// mode activates what was listed on leaving (`DeactivateHostiles` 0x0068F6B0, `ReactivateHostiles` 0x0068F7A0),
/// whether or not one died meanwhile: the test is the cached IsHostile `OnGroupChanged` (0x006B8250) wrote, so a
/// hostility set in the matrix after the grouping changes nothing, unless the controlled creature's area holds the
/// creature: the change's refresh (`QueuePerceivedOfGroup` 0x006B8470) writes the cache again there. A party member
/// stays active, and the list is walked in the order the objects were registered.
#[test]
fn dialogue_mode_deactivates_those_grouped_hostile_and_reactivates_exactly_them() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let creature = |world: &mut World, tag: &str, group: i32| {
        let c = world.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        world.standing_mut(c).unwrap().allegiance.group = group;
        crate::game::combat::perception::cache_hostility(world, c);
        world.set_dead_for_test(c, false);
        c
    };
    let hostile = creature(&mut world, "hostile", 1);
    let dying = creature(&mut world, "dying", 1);
    let dead = creature(&mut world, "dead", 1);
    let friend = creature(&mut world, "friend", 2);
    let ally = creature(&mut world, "ally", 1);
    // Grouped friendly (group 3), then made hostile in the matrix: the exe's cache does not follow, but for a creature
    // of the controlled creature's area, whose cache the change refreshes.
    let later = creature(&mut world, "later", 3);
    let far_area = world.add(ObjectType::Area, "far", "far", world.module(), Vec3::ZERO);
    let afar = creature(&mut world, "afar", 3);
    world.put_in_area(afar, far_area);
    world.set_group_hostility(0, 3, 1);
    crate::game::combat::perception::group_hostility_changed(&mut world, 0, 3);
    world.set_dead_for_test(dead, true);
    crate::game::party::membership::set_follower_state(&mut world, ally, 1);
    world.ask_and_take(GameMode::Dialog, true);
    // The conversation begins at its first shown line (`BeginConversation` 0x006913E0).
    crate::world::objects::script_commands::deactivate_hostiles(
        &mut crate::scripting::delivery::functions(&mut world).game,
    );
    assert!(!world.activity(hostile).unwrap().active);
    assert!(!world.activity(dying).unwrap().active);
    assert!(world.activity(dead).unwrap().active, "a dead one is left alone");
    assert!(world.activity(friend).unwrap().active);
    assert!(
        world.activity(afar).unwrap().active,
        "a hostility set after its grouping is not the cache of a creature outside the controlled area"
    );
    assert!(
        !world.activity(later).unwrap().active,
        "the refresh of a hostility change rewrites the cache of the controlled area's creatures"
    );
    assert!(world.activity(ally).unwrap().active, "a party member stays active");
    world.set_dead_for_test(dying, true);
    world.leave_dialogue();
    assert!(world.activity(hostile).unwrap().active);
    assert!(
        world.activity(dying).unwrap().active,
        "one that died meanwhile is activated all the same"
    );
    assert!(world.activity(dead).unwrap().active);
}

/// A data double whose install holds the conversations named, and no other.
struct Conversations(&'static [&'static str]);

impl crate::world::game::Data for Conversations {
    fn conversation_opens(&self, name: &str) -> bool {
        self.0.contains(&name)
    }
}

/// BeginConversation (440, 0x0065D9A0 -> CCObject::BeginConversation 0x006976B0): with no name the target's own
/// conversation (+0x3D8, 0x0069771C) is opened; a file that does not open asks nothing and answers 0 (0x00697752 `jz`
/// -> 0x00697790 `xor al, al`), one that opens is asked for and answers 1 (0x0069777B).
#[test]
fn begin_conversation_answers_whether_the_file_opens() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let talker = world.add(ObjectType::Creature, "talker", "talker", area, Vec3::ZERO);
    world.set_dead_for_test(talker, false);
    let hero = world.hero();
    let data = Conversations(&["talker_own"]);
    let ask = |world: &mut World, named: &str| {
        #[rustfmt::skip]
        let ops = vec![
            Op::Const(Value::Resource(Arc::from(named))), // StackPopResource, 0x0065DA3E
            object(talker),
            object(hero),
            Op::Action { command: BEGIN_CONVERSATION, args: 3 },
        ];
        run_with(world, Some(&data), OBJECT_INVALID, ops)
    };
    assert_eq!(ask(&mut world, ""), [Value::Int(0)], "no conversation of its own");
    world.get_mut(talker).unwrap().dialog.conversation = "talker_own".into();
    assert_eq!(ask(&mut world, ""), [Value::Int(1)]);
    assert_eq!(
        ask(&mut world, "missing.dlg"),
        [Value::Int(0)],
        "a named file that does not open"
    );
    assert_eq!(asked_conversation(&world), [(hero, talker, "talker_own".to_string())]);
}

/// BeginConversation (440) run by a script: `initiator` asks `target` for the conversation `named`, the install holding
/// `opens`; what it leaves on the stack.
fn begin_conversation(
    world: &mut World,
    opens: &'static [&'static str],
    initiator: u32,
    target: u32,
    named: &str,
) -> Vec<Value> {
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(Value::Resource(Arc::from(named))),
        object(target),
        object(initiator),
        Op::Action { command: BEGIN_CONVERSATION, args: 3 },
    ];
    run_with(world, Some(&Conversations(opens)), OBJECT_INVALID, ops)
}

/// A live, active creature of its own conversation "own", in an area, and another creature to start it.
fn talker_and_initiator(world: &mut World) -> (u32, u32) {
    let area = area_with(world);
    let talker = world.add(ObjectType::Creature, "talker", "talker", area, Vec3::ZERO);
    world.set_dead_for_test(talker, false);
    world.get_mut(talker).unwrap().dialog.conversation = "own".into();
    let initiator = world.add(ObjectType::Creature, "asker", "asker", area, Vec3::new(1.0, 0.0, 0.0));
    world.set_dead_for_test(initiator, false);
    (talker, initiator)
}

/// `CCObject::BeginConversation` 0x006976B0: an inactive target (+0x2C5 clear, `jz` at 0x006976ED) asks for nothing and
/// answers 0 (0x00697790), though its conversation opens.
#[test]
fn begin_conversation_0x006976b0_of_an_inactive_target_asks_nothing() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    world.activity_mut(talker).unwrap().active = false;
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(0)]
    );
    assert!(asked_conversation(&world).is_empty());
}

/// `CCObject::BeginConversation` 0x006976B0: a dead target (`ForScript_IsDead` 0x00695300, health at or below 0: `jnz`
/// at 0x006976FA) asks for nothing and answers 0, though its conversation opens.
#[test]
fn begin_conversation_0x006976b0_of_a_dead_target_asks_nothing() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    world.set_dead_for_test(talker, true);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(0)]
    );
    assert!(asked_conversation(&world).is_empty());
}

/// `CCObject::BeginConversation` 0x006976B0: a name given is the one opened (0x00697709 `jnz` to `operator=` at
/// 0x0069772E), not the target's own, even where its own would open and the one named does not.
#[test]
fn begin_conversation_0x006976b0_opens_the_name_given() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["own", "other"], initiator, talker, "other"),
        [Value::Int(1)]
    );
    assert_eq!(asked_conversation(&world), [(initiator, talker, "other".to_string())]);
    world.drop_conversations();
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, "other"),
        [Value::Int(0)],
        "the own conversation is not fallen back on"
    );
    assert!(asked_conversation(&world).is_empty());
}

/// `CCObject::BeginConversation` 0x006976B0: a conversation that opens is asked for (`SetGameMode(4, 1, data)` at
/// 0x00697765), the target its owner and the initiator given its other party (`GameModeDialogData::Create` 0x0068CEE0
/// with the target's id from 0x00697736 and the initiator), and answers 1 (0x0069777B).
#[test]
fn begin_conversation_0x006976b0_asks_for_what_opens_with_its_owner_and_initiator() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_ne!(
        initiator,
        crate::game::party::selection::controlled(world.party_state())
    );
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(asked_conversation(&world), [(initiator, talker, "own".to_string())]);
}

/// `GameModeDialogData::Create` (0x0068CEE0): the force byte is the caller's (0x0068CF6A).
/// `CCObject::BeginConversation` passes 0 (`PUSH 0x0` at 0x0069773F), so its conversation is filed unforced
/// (`world.conversations`), never as the forced slideshow request.
#[test]
fn game_mode_dialog_data_create_0x0068cee0_files_a_begin_conversation_unforced() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(asked_conversation(&world), [(initiator, talker, "own".to_string())]);
    assert_eq!(world.interface().slideshow, None);
}

/// BeginConversation (0x0065D9A0): the target as its own initiator asks for the conversation with the controlled
/// creature as the initiator (0x0065DAA5, then the initiator pushed at 0x0065DAE7).
#[test]
fn begin_conversation_0x0065d9a0_of_the_target_itself_asks_with_the_controlled_creature() {
    let mut world = World::default();
    let (talker, _) = talker_and_initiator(&mut world);
    let controlled = crate::game::party::selection::controlled(world.party_state());
    assert_ne!(controlled, talker);
    assert_eq!(
        begin_conversation(&mut world, &["own"], talker, talker, ""),
        [Value::Int(1)]
    );
    assert_eq!(asked_conversation(&world), [(controlled, talker, "own".to_string())]);
}

/// BeginConversation (0x0065D9A0): an area as the target is not found by `GetObjectById` (0x005D5BE0, slot 0x18 null)
/// and answers 0, asking nothing, though it is active and has a conversation that opens.
#[test]
fn begin_conversation_0x0065d9a0_of_an_area_answers_0() {
    let mut world = World::default();
    let (_, initiator) = talker_and_initiator(&mut world);
    let area = world.add(ObjectType::Area, "a2", "a2", world.module(), Vec3::ZERO);
    world.set_dead_for_test(area, false);
    world.get_mut(area).unwrap().dialog.conversation = "own".into();
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, area, ""),
        [Value::Int(0)]
    );
    assert!(asked_conversation(&world).is_empty());
}

/// BeginConversation (0x0065D9A0): the name given is cut at its first '.' before it is opened (0x0065DA73): "other.dlg"
/// opens "other".
#[test]
fn begin_conversation_0x0065d9a0_opens_the_name_cut_at_its_dot() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    assert_eq!(
        begin_conversation(&mut world, &["other"], initiator, talker, "other.dlg"),
        [Value::Int(1)]
    );
    assert_eq!(asked_conversation(&world), [(initiator, talker, "other".to_string())]);
}

/// BeginConversation (0x0065D9A0): the name is popped as a resource (`StackPopResource` at 0x0065DA3E); a string in its
/// place fails the pop and the script with it (the `JZ` at 0x0065DA45), nothing pushed and nothing asked for.
#[test]
fn begin_conversation_0x0065d9a0_a_name_that_is_no_resource_fails_the_script() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    let data = Conversations(&["own"]);
    #[rustfmt::skip]
    let ops = vec![
        Op::Const(Value::String(Arc::from("own"))),
        object(talker),
        object(initiator),
        Op::Action { command: BEGIN_CONVERSATION, args: 3 },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    let ran = {
        let mut functions = crate::scripting::delivery::functions(&mut world);
        functions.game.tables = Some(&data);
        machine.run(&script, &mut functions).map(|_| ())
    };
    assert!(ran.is_err());
    assert!(!machine.stack().contains(&Value::Int(0)) && !machine.stack().contains(&Value::Int(1)));
    assert!(asked_conversation(&world).is_empty());
}

/// BeginConversation (0x0065D9A0): a target whose deactivation is pending is not active (`CCObject::IsActive`
/// 0x00699FA0, slot 0x6C of +0x70, called at 0x0065DACD: +0x421 set) and answers 0, asking nothing, though its active
/// byte is set.
#[test]
fn begin_conversation_0x0065d9a0_of_a_target_being_deactivated_answers_0() {
    let mut world = World::default();
    let (talker, initiator) = talker_and_initiator(&mut world);
    world.activity_mut(talker).unwrap().deactivating = true;
    assert!(world.activity(talker).unwrap().active);
    assert_eq!(
        begin_conversation(&mut world, &["own"], initiator, talker, ""),
        [Value::Int(0)]
    );
    assert!(asked_conversation(&world).is_empty());
}

/// The conversation BeginConversation filed (`SetGameMode(4, 1, data)` 0x00697765), as (initiator, target, name): the
/// request the controller's take hands over, none where none was filed.
fn asked_conversation(world: &World) -> Vec<(u32, u32, String)> {
    world
        .game_mode_controller()
        .requests()
        .iter()
        .filter_map(|r| match &r.data {
            Some(crate::gui::ModeData::Conversation(c)) => Some((c.other, c.owner, c.file.clone())),
            _ => None,
        })
        .collect()
}
