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

/// HasConversation (0x0065DB60) needs both a CCObject (0x005D5BE0) and a non-empty dialog resref.
#[test]
fn has_conversation_checks_object_kind_and_dialog() {
    use crate::world::area::load_template_dialog;

    let mut world = World::default();
    let area = area_with(&mut world);
    let add = |world: &mut World, kind| world.add(kind, "obj", "", area, Vec3::ZERO);
    let caller = add(&mut world, ObjectType::Creature);
    let empty = add(&mut world, ObjectType::Placeable);
    let creature = add(&mut world, ObjectType::Creature);
    let statue = add(&mut world, ObjectType::Placeable);
    let (module, party) = (world.module(), world.party());
    load_template_dialog(world.get_mut(empty).unwrap(), "");
    load_template_dialog(world.get_mut(creature).unwrap(), "Some_Talk");
    load_template_dialog(world.get_mut(statue).unwrap(), "statue_talk");
    for id in [area, module, party] {
        world.get_mut(id).unwrap().dialog.conversation = "own".into();
    }
    for (id, answer) in [
        (creature, 1),
        (statue, 1),
        (caller, 0),
        (empty, 0),
        (OBJECT_INVALID, 0),
        (caller + 1000, 0),
        (area, 0),
        (module, 0),
        (party, 0),
    ] {
        assert_eq!(
            call(&mut world, caller, HAS_CONVERSATION, &[O(id)]),
            [I(answer)],
            "id {id}"
        );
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

/// GetPCSpeaker (0x00661870) pushes the controlled creature over the existing stack, or -1
/// when OBJECT_SELF is invalid. A change of control is visible without a conversation.
#[test]
fn get_pc_speaker_depends_on_control_and_a_valid_caller() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let follower = world.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
    let p = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    for (controlled, caller, answer) in [
        (hero, hero, hero),
        (hero, OBJECT_INVALID, OBJECT_INVALID),
        (follower, hero, follower),
        (follower, follower, follower),
        (follower, p, follower),
        (follower, world.module(), follower),
    ] {
        crate::game::party::selection::set_selection(&mut world, controlled, false);
        let got = run(
            &mut world,
            caller,
            vec![
                int(7),
                float(1.5),
                Op::Action {
                    command: GET_PC_SPEAKER,
                    args: 0,
                },
            ],
        );
        assert_eq!(
            got,
            [I(7), Value::Float(1.5), O(answer)],
            "caller {caller}, controlled {controlled}"
        );
    }
}

/// DialogIsAmbient (0x0065DC00) and GetConversationEntryParameter (0x0065DBD0) read the last
/// conversation's globals without popping an argument. Leaving dialogue keeps both values.
#[test]
fn conversation_globals_follow_the_last_entry_even_after_leaving_dialogue() {
    let mut world = World::default();
    let area = area_with(&mut world);
    let c = world.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    let check = |world: &mut World, ambient, parameter| {
        for (command, under, answer) in [
            (DIALOG_IS_AMBIENT, 4, ambient),
            (GET_CONVERSATION_ENTRY_PARAMETER, 1, parameter),
        ] {
            for caller in [c, OBJECT_INVALID] {
                assert_eq!(
                    run_over(world, caller, command, under),
                    [I(under), I(answer)],
                    "{command} by {caller}"
                );
            }
        }
    };
    check(&mut world, 0, 0);
    world.ask_and_take(GameMode::Dialog, true);
    for (ambient, parameter, expected) in [(true, 3, 1), (false, -2, 0), (true, 9, 1), (true, 5, 1)] {
        world.conversation_state_mut().globals =
            crate::conversation::globals::ConversationGlobals { ambient, parameter };
        check(&mut world, expected, parameter);
    }
    world.leave_dialogue();
    check(&mut world, 1, 5);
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
    // BeginConversation sets this after deactivation. Leave (0x006910D0) checks it before reactivating.
    world.mode_states_mut().dialog.began = true;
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
    let ask = |world: &mut World, named: &str| begin_conversation(world, &["talker_own"], hero, talker, named);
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

/// BeginConversation (0x0065D9A0) checks IsActive (0x00699FA0), including pending deactivation,
/// and ForScript_IsDead (0x00695300) before CCObject::BeginConversation (0x006976B0).
#[test]
fn begin_conversation_rejects_inactive_deactivating_or_dead_targets() {
    for (active, deactivating, dead) in [(false, false, false), (true, true, false), (true, false, true)] {
        let mut world = World::default();
        let (talker, initiator) = talker_and_initiator(&mut world);
        let activity = world.activity_mut(talker).unwrap();
        activity.active = active;
        activity.deactivating = deactivating;
        world.set_dead_for_test(talker, dead);
        assert_eq!(
            begin_conversation(&mut world, &["own"], initiator, talker, ""),
            [I(0)],
            "active {active}, deactivating {deactivating}, dead {dead}"
        );
        assert!(asked_conversation(&world).is_empty());
    }
}

/// The command cuts at the first dot (0x0065D9A0). CCObject::BeginConversation (0x006976B0)
/// uses the owner's conversation only for an empty name. GameModeDialogData::Create (0x0068CEE0)
/// receives the initiator, owner and force = 0, so the request filed is no slideshow's.
#[test]
fn begin_conversation_requests_the_chosen_file_with_its_owner_and_initiator() {
    let cases: &[(&str, &'static [&'static str], Option<&str>)] = &[
        ("", &["own"], Some("own")),
        ("other", &["own", "other"], Some("other")),
        ("other", &["own"], None),
        ("other.dlg", &["other"], Some("other")),
        ("other.en.dlg", &["other"], Some("other")),
    ];
    for &(name, opens, expected) in cases {
        let mut world = World::default();
        let (talker, initiator) = talker_and_initiator(&mut world);
        let answer = begin_conversation(&mut world, opens, initiator, talker, name);
        assert_eq!(answer, [I(i32::from(expected.is_some()))], "{name}");
        let requested = asked_conversation(&world);
        if let Some(file) = expected {
            assert_eq!(requested, [(initiator, talker, file.to_string())]);
        } else {
            assert!(requested.is_empty());
        }
        let forced = world
            .game_mode_controller()
            .requests()
            .iter()
            .any(|r| matches!(&r.data, Some(crate::gui::ModeData::Conversation(c)) if c.forced));
        assert!(!forced, "{name}");
    }
}

/// BeginConversation (0x0065D9A0): the target as its own initiator asks for the conversation with the controlled
/// creature as the initiator (0x0065DAA5, then the initiator pushed at 0x0065DAE7).
#[test]
fn begin_conversation_0x0065d9a0_of_the_target_itself_asks_with_the_controlled_creature() {
    let mut world = World::default();
    let (talker, controlled) = talker_and_initiator(&mut world);
    crate::game::party::selection::set_selection(&mut world, controlled, false);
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
        functions.game.tables = &data;
        machine.run(&script, &mut functions).map(|_| ())
    };
    assert!(ran.is_err());
    assert!(!machine.stack().contains(&Value::Int(0)) && !machine.stack().contains(&Value::Int(1)));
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
