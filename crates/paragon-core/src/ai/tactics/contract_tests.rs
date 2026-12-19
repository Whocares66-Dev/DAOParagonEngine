//! The tactics area's contract, asked as a script, the screen or a save asks it: each test one property of the page's
//! part 5, named for what the game does, its addresses in its doc.

use super::party_tactics::{PartyTactics, PresetKind};
use super::row::NamedFollower;
use super::screen;
use crate::gui::panels::crafting::ItemDisplay;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    ADD_TACTIC_PRESET_ID, GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, GET_NUM_TACTICS, GET_TACTIC_COMMAND,
    GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_COMMAND_PARAM, GET_TACTIC_CONDITION, GET_TACTIC_CONDITION_OBJECT,
    GET_TACTIC_PRESET_ID, GET_TACTIC_TARGET_OBJECT, GET_TACTIC_TARGET_TYPE, IS_PARTY_AI_ENABLED, IS_TACTIC_ENABLED,
    SET_LOCAL_INT, SET_NUM_TACTICS, SET_TACTIC_ENTRY, SET_TACTIC_PRESET_ID,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::test_support::{ANY_COLUMN, TableRows};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;
use Value::{Int as I, Object as O};
use std::sync::Arc;

/// Target types (140), commands (141), conditions (137), base conditions (139) and abilities as the shipped tables have
/// the rows asked: Self, Ally, Enemy, Hero and the per-follower Follower; Attack for Enemy, Hero and Follower, Use
/// Ability, a mode, Use Item; a plain condition and a per-follower one under base 1, one under the AOE-filtering base
/// 4; ability 50 to use, 51 a mode, 53 to use with an area.
pub(super) fn tables() -> TableRows {
    #[rustfmt::skip]
    let rows: &[(i32, i32, &[(&str, i32)])] = &[
        (140, 1, &[("FollowerAI", 1), ("Type", 1)]),
        (140, 2, &[("FollowerAI", 1), ("Type", 2)]),
        (140, 3, &[("FollowerAI", 1), ("Type", 4)]),
        (140, 5, &[("FollowerAI", 1), ("Type", 16)]),
        (140, 6, &[("FollowerAI", 1), ("Type", 32), ("GeneratePerFollower", 1)]),
        (141, 2, &[("FollowerAI", 1), ("ValidForTarget", 4 | 16 | 32)]),
        (141, 4, &[("FollowerAI", 1), ("ValidForTarget", 0x3FFFF), ("UseType", 4)]),
        (141, 5, &[("FollowerAI", 1), ("ValidForTarget", 0x3FFFF), ("UseType", 2)]),
        (141, 7, &[("FollowerAI", 1), ("ValidForTarget", 0x3FFFF), ("UseType", 4), ("UseItem", 1)]),
        (137, 10, &[("FollowerAI", 1), ("ConditionBase", 1), ("ShowOnSelf", 1)]),
        (137, 11, &[("FollowerAI", 1), ("ConditionBase", 1), ("GeneratePerFollower", 1)]),
        (137, 20, &[("FollowerAI", 1), ("ConditionBase", 4), ("ShowOnSelf", 1)]),
        (139, 1, &[("FollowerAI", 1), ("ValidForTarget", 0x3FFFF)]),
        (139, 4, &[("FollowerAI", 1), ("ValidForTarget", 0x3FFFF), ("FilterAOE", 1)]),
        (1, 50, &[("AbilityType", 1), ("UseType", 4), ("ShowInTactics", 1)]),
        (1, 51, &[("AbilityType", 1), ("UseType", 2), ("ShowInTactics", 1)]),
        (1, 53, &[("AbilityType", 1), ("UseType", 4), ("ShowInTactics", 1), ("AOE_Type", 2)]),
    ];
    let mut t = TableRows::default();
    for &(table, row, cells) in rows {
        for &(column, value) in cells {
            t = t.int(table, column, row, value);
        }
    }
    for &(table, row, _) in rows {
        t = t.int(table, ANY_COLUMN, row, 0);
    }
    for table in [1, 137, 139, 140, 141] {
        let ids: Vec<i32> = rows.iter().filter(|r| r.0 == table).map(|r| r.1).collect();
        t = t.ids(table, &ids);
    }
    t
}

/// A world whose hero and two followers (`a`, `b`) are in the pool, each with the tactics joining gave it.
pub(super) fn party() -> (World, u32, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.put_in_area(hero, area);
    crate::game::party::membership::set_follower_state(&mut w, hero, 1);
    let mut follower = |tag| {
        let c = w.add(ObjectType::Creature, tag, tag, area, Vec3::ZERO);
        crate::game::party::membership::set_follower_state(&mut w, c, 1);
        c
    };
    let (a, b) = (follower("a"), follower("b"));
    (w, hero, a, b)
}

/// Improvement over the exe: `IsTacticEnabled` (0x0066ACC0) answers the row alone, which lets the combat script loop
/// on a fractional cost the cast gate refuses.
#[test]
fn combat_tactics_skip_an_unaffordable_fractional_cost_until_stamina_recovers() {
    use crate::game::abilities::gate::{BLOOD_MAGIC, FATIGUE};
    use crate::game::combat::MANA_STAMINA;
    use crate::scripting::event_types::command_complete;
    use crate::world::properties::{CURRENT, MODIFIER};

    let (mut w, hero, a, _) = party();
    let data = tables().float(1, "Cost", 50, 25.0);
    w.abilities_mut(a)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 50);
    set_entry(&mut w, a, 1, [1, 3, 10, super::row::USE_ABILITY, 50]);
    set_entry(&mut w, a, 2, [1, 3, 10, 2, 0]);
    let check = |w: &mut World, caller, index| run(w, caller, IS_TACTIC_ENABLED, &[O(a), I(index)], Some(&data));
    // Oghren in the Vigil's Keep ambush had 32 stamina for a 32.456 point talent.
    let stats = w.properties_mut(a).unwrap();
    stats.store(FATIGUE, MODIFIER, 29.825);
    stats.store(MANA_STAMINA, CURRENT, 32.0);
    assert_eq!(check(&mut w, a, 1), [I(1)]);
    w.script_state_mut(a)
        .unwrap()
        .replace_current_event(command_complete::successful_wait(a));
    assert_eq!(check(&mut w, a, 1), [I(0)]);
    assert_eq!(check(&mut w, a, 2), [I(1)]);
    assert_eq!(check(&mut w, hero, 1), [I(1)]);
    w.creature_mut(a).unwrap().modal.push(50);
    assert_eq!(check(&mut w, a, 1), [I(1)]);
    w.creature_mut(a).unwrap().modal.clear();
    w.creature_mut(a).unwrap().modal.push(BLOOD_MAGIC);
    assert_eq!(check(&mut w, a, 1), [I(1)]);
    w.creature_mut(a).unwrap().modal.clear();
    w.properties_mut(a).unwrap().store(MANA_STAMINA, CURRENT, 33.0);
    assert_eq!(check(&mut w, a, 1), [I(1)]);
}

/// A script command run as `caller`'s with the tables, and the stack it leaves.
pub(super) fn call(w: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    run(w, caller, command, args, Some(&tables()))
}

/// A script command run as `caller`'s with `data` for the tables (none: the game's own), and the stack it leaves.
fn run(w: &mut World, caller: u32, command: u16, args: &[Value], data: Option<&dyn Data>) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = crate::scripting::delivery::functions(w);
    if data.is_some() {
        f.game.tables = data.unwrap_or(&crate::game::NO_TABLES);
    }
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

pub(super) fn int(w: &mut World, command: u16, args: &[Value]) -> i32 {
    match call(w, w.hero(), command, args).as_slice() {
        [I(v)] => *v,
        other => panic!("{other:?}"),
    }
}

pub(super) fn object(w: &mut World, command: u16, args: &[Value]) -> u32 {
    match call(w, w.hero(), command, args).as_slice() {
        [O(v)] => *v,
        other => panic!("{other:?}"),
    }
}

/// Row `i`'s five script-visible ints: target, condition, command, parameter, IsTacticEnabled.
pub(super) fn row_ints(w: &mut World, c: u32, i: i32) -> [i32; 5] {
    [
        GET_TACTIC_TARGET_TYPE,
        GET_TACTIC_CONDITION,
        GET_TACTIC_COMMAND,
        GET_TACTIC_COMMAND_PARAM,
        IS_TACTIC_ENABLED,
    ]
    .map(|command| int(w, command, &[O(c), I(i)]))
}

/// SetTacticEntry(c, i, on, target, condition, command, param).
pub(super) fn set_entry(w: &mut World, c: u32, i: i32, row: [i32; 5]) {
    let [on, target, condition, command, param] = row;
    call(
        w,
        c,
        SET_TACTIC_ENTRY,
        &[O(c), I(i), I(on), I(target), I(condition), I(command), I(param)],
    );
}

/// The screen's message to `c`'s tactics, with the tables and no item templates.
pub(super) fn send(w: &mut World, c: u32, text: &str) -> bool {
    let data = tables();
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = &data;
    screen::message(
        &mut f.game,
        c,
        &format!("{}.{text}", screen::TOKEN),
        &mut |_, _: &mut ItemDisplay| {},
    )
}

fn tactics(w: &World, c: u32) -> &PartyTactics {
    PartyTactics::of(w, c).expect("a pool member has tactics")
}

/// Property 1: Joining the pool gives new tactics (`PartyTactics` 0x007B1120, `PartyTacticEntry` 0x007AD310): the AI
/// on, four rows on and empty (so not in use), no preset; outside the pool every getter answers its default
/// (0x0066D580, 0x0066AC60, 0x0066AE10, 0x0066AF30, 0x006614F0).
#[test]
fn joining_the_pool_gives_new_tactics_and_outside_it_every_getter_answers_its_default() {
    let (mut w, _, a, _) = party();
    assert_eq!(int(&mut w, IS_PARTY_AI_ENABLED, &[O(a)]), 1);
    assert_eq!(int(&mut w, GET_NUM_TACTICS, &[O(a)]), 4);
    assert_eq!(int(&mut w, GET_TACTIC_PRESET_ID, &[O(a)]), 0);
    for i in 1..=4 {
        assert_eq!(row_ints(&mut w, a, i), [0; 5], "row {i}");
        assert!(tactics(&w, a).row(i).unwrap().enabled());
    }
    let stranger = w.add(ObjectType::Creature, "s", "s", OBJECT_INVALID, Vec3::ZERO);
    assert_eq!(int(&mut w, GET_NUM_TACTICS, &[O(stranger)]), 0);
    assert_eq!(int(&mut w, IS_PARTY_AI_ENABLED, &[O(stranger)]), 0);
    assert_eq!(row_ints(&mut w, stranger, 1), [0; 5]);
    assert_eq!(object(&mut w, GET_TACTIC_TARGET_OBJECT, &[O(stranger), I(1)]), 0);
    assert_eq!(
        object(&mut w, GET_TACTIC_CONDITION_OBJECT, &[O(stranger), I(1)]),
        OBJECT_INVALID
    );
    assert_eq!(
        call(&mut w, stranger, GET_TACTIC_COMMAND_ITEM_TAG, &[O(stranger), I(1)]),
        [Value::String("".into())]
    );
    // Leaving the pool takes them (DestroyTactics 0x006A3710).
    crate::game::party::membership::set_follower_state(&mut w, a, 0);
    assert!(PartyTactics::of(&w, a).is_none());
}

/// Property 2: SetNumTactics resizes the rows and every custom slot, the rows below kept and the new ones new; a row
/// cut is gone for good. GetNumTactics answers 0 while the AI is off; the row getters do not look at the switch
/// (0x007AFB70, 0x007AF2E0, 0x0066D580, 0x0066ACC0). A count that grew with the third argument set asks for the slot
/// alert (0x0066D600).
#[test]
fn set_num_tactics_resizes_rows_and_slots_and_the_switch_hides_only_the_count() {
    let (mut w, _, a, _) = party();
    set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
    set_entry(&mut w, a, 2, [1, 3, 10, 2, 0]);
    call(&mut w, a, SET_NUM_TACTICS, &[O(a), I(1), I(0)]);
    call(&mut w, a, SET_NUM_TACTICS, &[O(a), I(6), I(1)]);
    assert_eq!(int(&mut w, GET_NUM_TACTICS, &[O(a)]), 6);
    assert!(tactics(&w, a).custom_slots().iter().all(|slot| slot.len() == 6));
    assert_eq!(row_ints(&mut w, a, 1), [3, 10, 2, 0, 1], "kept");
    assert_eq!(row_ints(&mut w, a, 2), [0; 5], "cut, then made new");
    assert!(
        w.told::<crate::gui::AlertRequest>()
            .contains(&crate::gui::AlertRequest::TacticsSlots { creature: a, gained: 5 })
    );
    // A negative count changes nothing.
    call(&mut w, a, SET_NUM_TACTICS, &[O(a), I(-1), I(0)]);
    assert_eq!(int(&mut w, GET_NUM_TACTICS, &[O(a)]), 6);
    PartyTactics::of_mut(&mut w, a).unwrap().set_party_ai(false);
    assert_eq!(int(&mut w, GET_NUM_TACTICS, &[O(a)]), 0);
    assert_eq!(row_ints(&mut w, a, 1), [3, 10, 2, 0, 1]);
}

/// Property 3: SetTacticEntry writes the five fields only where the follower AI may use the condition, its base, the
/// target and the command and the command is valid for the row (the command list's, `IsCommandValid` 0x007B0040,
/// 0x006615F0); the follower words and the item are left; refused, nothing changes.
#[test]
fn set_tactic_entry_writes_a_valid_row_and_leaves_an_invalid_one() {
    let cases: &[(&str, [i32; 5], bool)] = &[
        ("attack an enemy", [1, 3, 10, 2, 0], true),
        ("attack oneself: Attack is not for Self", [1, 1, 10, 2, 0], false),
        ("an unknown condition", [1, 3, 99, 2, 0], false),
        ("an unknown target", [1, 9, 10, 2, 0], false),
        ("a mode with none to switch", [1, 1, 10, 5, 0], false),
        (
            "an ability to use: its parameter is not compared",
            [1, 1, 10, 4, 999],
            true,
        ),
        (
            "an ability under the AOE base: the script's write is never filtered",
            [1, 3, 20, 4, 50],
            true,
        ),
        ("an item with none in the party", [1, 3, 10, 7, 0], false),
        ("off is written as off", [0, 3, 10, 2, 0], true),
    ];
    for &(case, row, taken) in cases {
        let (mut w, _, a, _) = party();
        w.abilities_mut(a)
            .unwrap()
            .give(crate::game::abilities::held::AbilityType::Talent, 50);
        let [on, target, condition, command, param] = row;
        set_entry(&mut w, a, 2, row);
        let expected = if taken {
            [target, condition, command, param, i32::from(on != 0)]
        } else {
            [0; 5]
        };
        assert_eq!(row_ints(&mut w, a, 2), expected, "{case}");
        assert_eq!(row_ints(&mut w, a, 1), [0; 5], "{case}: another row");
    }
    // Without the tables nothing is taken: every flag reads 0 (0x00661714).
    let (mut w, hero, a, _) = party();
    let row = [O(a), I(1), I(1), I(3), I(10), I(2), I(0)];
    run(&mut w, hero, SET_TACTIC_ENTRY, &row, None);
    assert_eq!(row_ints(&mut w, a, 1), [0; 5]);
}

/// Scripts by name, for event 83.
#[derive(Default)]
struct Named(Vec<(String, Arc<Script>)>);

impl Scripts for Named {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.iter().find(|(n, _)| n == name).map(|(_, s)| s.clone())
    }
}

/// `SetLocalInt(c, name, <ops' value>)`.
fn keep(c: u32, name: &str, mut value: Vec<Op>) -> Vec<Op> {
    value.extend([
        Op::Const(Value::String(name.into())),
        Op::Const(O(c)),
        Op::Action {
            command: SET_LOCAL_INT,
            args: 3,
        },
    ]);
    value
}

/// Property 4: SetTacticPresetID of an added id runs event 83 on the creature before it returns (integer 0 the id) on
/// rows already reset, and then GetTacticPresetID answers the id; an id not added does nothing; after the screen's
/// DirtyPreset the id reads 0 (0x007ADB40, 0x007ADAB0, 0x007AD100).
#[test]
fn a_predefined_preset_runs_event_83_on_reset_rows_and_is_then_the_creatures() {
    let (mut w, _, a, _) = party();
    set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
    let event = |command, index: Option<i32>| {
        let mut ops: Vec<Op> = index.map(|i| Op::Const(I(i))).into_iter().collect();
        ops.push(Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        });
        ops.push(Op::Action {
            command,
            args: 1 + u8::from(index.is_some()),
        });
        ops
    };
    let mut rec = keep(a, "type", event(GET_EVENT_TYPE, None));
    rec.extend(keep(a, "id", event(GET_EVENT_INTEGER, Some(0))));
    rec.extend(keep(
        a,
        "command",
        vec![
            Op::Const(I(1)),
            Op::Const(O(a)),
            Op::Action {
                command: GET_TACTIC_COMMAND,
                args: 2,
            },
        ],
    ));
    rec.push(Op::Retn);
    w.script_state_mut(a).unwrap().script = "rec".into();
    crate::test_support::declare_ints(&mut w, a, &["type", "id", "command"]);
    let mut scripts = Named(vec![("rec".into(), Arc::new(Script::assemble("rec", rec)))]);
    let mut preset = |w: &mut World, id: i32| {
        let code = vec![
            Op::Const(I(id)),
            Op::Const(O(a)),
            Op::Action {
                command: SET_TACTIC_PRESET_ID,
                args: 2,
            },
            Op::Retn,
        ];
        let mut f = crate::scripting::delivery::functions(w);
        f.game.scripts = Some(&mut scripts);
        Machine::default()
            .run(&Arc::new(Script::assemble("c", code)), &mut f)
            .unwrap();
    };
    preset(&mut w, 7);
    assert_eq!(
        w.script_state(a).unwrap().locals.ints.get("type"),
        Some(&0),
        "an id not added does nothing: the declared value stands"
    );
    assert_eq!(row_ints(&mut w, a, 1)[2], 2);
    call(&mut w, a, ADD_TACTIC_PRESET_ID, &[O(a), I(7)]);
    preset(&mut w, 7);
    let local = |w: &World, n: &str| w.script_state(a).unwrap().locals.ints.get(n).copied();
    assert_eq!(
        (local(&w, "type"), local(&w, "id"), local(&w, "command")),
        (Some(83), Some(7), Some(0))
    );
    assert_eq!(int(&mut w, GET_TACTIC_PRESET_ID, &[O(a)]), 7);
    assert!(send(&mut w, a, "DirtyPreset"));
    assert_eq!(int(&mut w, GET_TACTIC_PRESET_ID, &[O(a)]), 0);
}

/// Property 5: The screen's LoadPreset of another kind switches the AI off and every row off and empty; of a custom
/// slot, the AI on and the slot's seven fields, each row's item left; SavePreset then LoadPreset of a slot brings the
/// fields back (0x007AE4B0, 0x007AE780, 0x007AE160).
#[test]
fn presets_from_the_screen_switch_off_save_and_load_a_slot() {
    let (mut w, _, a, _) = party();
    set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
    screen::set_attribute(&mut w, a, &["TacticsList", "0", "TargetID"], "-1");
    assert!(send(&mut w, a, "SavePreset 2"));
    assert_eq!(
        (tactics(&w, a).preset(), tactics(&w, a).preset_index()),
        (PresetKind::Custom, 2)
    );
    assert!(send(&mut w, a, "LoadPreset 0 0"));
    assert_eq!(int(&mut w, IS_PARTY_AI_ENABLED, &[O(a)]), 0);
    assert_eq!(int(&mut w, GET_NUM_TACTICS, &[O(a)]), 0);
    assert!(
        tactics(&w, a)
            .rows()
            .iter()
            .all(|r| !r.enabled() && r.target() == 0 && r.command() == 0)
    );
    assert_eq!(tactics(&w, a).preset(), PresetKind::None);
    assert!(send(&mut w, a, "LoadPreset 2 1"));
    assert_eq!(int(&mut w, IS_PARTY_AI_ENABLED, &[O(a)]), 1);
    assert_eq!(row_ints(&mut w, a, 1), [3, 10, 2, 0, 1]);
    assert_eq!(
        tactics(&w, a).row(1).unwrap().target_follower(),
        NamedFollower::NoFollower
    );
    // A slot past the custom ones loads nothing, but the AI is on (0x007AE5A9 before the test).
    assert!(send(&mut w, a, "LoadPreset 0 0"));
    assert!(send(&mut w, a, "LoadPreset 9 1"));
    assert_eq!(int(&mut w, IS_PARTY_AI_ENABLED, &[O(a)]), 1);
    assert_eq!(row_ints(&mut w, a, 1), [0; 5]);
}

/// Property 6: The screen's targets: each target type the AI may use with a command offered, -1 beside it; the hero is
/// not offered "Hero"; "Follower" once for each pool member neither the hero nor the asker, its id beside it. Commands
/// by their use: Use Ability with an ability to use, a mode with a mode; an ability under the AOE base only with an
/// area (0x007B0A80, 0x007AFE80, 0x007AED50).
#[test]
fn the_screen_is_offered_what_the_tables_and_the_party_allow() {
    let (mut w, hero, a, b) = party();
    let data = tables();
    let ask = |w: &World, name: &str, args: &str| screen::question(w, &data, name, args).unwrap();
    assert_eq!(
        ask(&w, "ListTacticTargets", &a.to_string()),
        (vec![3, 5, 6], Some(vec![-1, -1, b as i32]))
    );
    assert_eq!(
        ask(&w, "ListTacticTargets", &hero.to_string()),
        (vec![3, 6, 6], Some(vec![-1, a as i32, b as i32]))
    );
    assert_eq!(ask(&w, "ListTacticActions", &format!("{a} 1 1")).0, Vec::<i32>::new());
    w.abilities_mut(a)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 50);
    w.abilities_mut(a)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 51);
    assert_eq!(ask(&w, "ListTacticActions", &format!("{a} 1 1")).0, [4, 5]);
    assert_eq!(ask(&w, "ListTacticAbilities", &format!("{a} 1 4")).0, Vec::<i32>::new());
    w.abilities_mut(a)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 53);
    assert_eq!(ask(&w, "ListTacticAbilities", &format!("{a} 1 1")).0, [50, 53]);
    assert_eq!(ask(&w, "ListTacticAbilities", &format!("{a} 1 4")).0, [53]);
    assert_eq!(ask(&w, "ListTacticModalAbilities", &a.to_string()).0, [51]);
    assert_eq!(
        ask(&w, "ListTacticConditions", "1 3"),
        (vec![10, 11, 11], Some(vec![-1, a as i32, b as i32]))
    );
    assert_eq!(
        ask(&w, "ListTacticConditions", "1 1").0,
        [10],
        "on Self only ShowOnSelf"
    );
    assert_eq!(ask(&w, "ListTacticBaseConditions", "3").0, [1, 4]);
}

/// Property 7: A row's follower words read as stored: 0 on a row the screen never wrote (a script-filled one included),
/// 0xFFFFFFFF after the screen wrote -1, a member's id after it picked one; the movie reads the unsigned decimal; text
/// that does not parse leaves the word (0x0066AE10, 0x0066AF30, 0x007ABEC0, 0x004B1B80, 0x004B1BC0).
#[test]
fn the_follower_words_read_as_stored() {
    let (mut w, _, a, b) = party();
    set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
    assert_eq!(object(&mut w, GET_TACTIC_TARGET_OBJECT, &[O(a), I(1)]), 0);
    assert_eq!(object(&mut w, GET_TACTIC_CONDITION_OBJECT, &[O(a), I(1)]), 0);
    let write = |w: &mut World, field: &str, value: &str| {
        assert!(screen::set_attribute(w, a, &["TacticsList", "0", field], value));
    };
    write(&mut w, "TargetID", "-1");
    write(&mut w, "ConditionID", &b.to_string());
    assert_eq!(object(&mut w, GET_TACTIC_TARGET_OBJECT, &[O(a), I(1)]), u32::MAX);
    assert_eq!(object(&mut w, GET_TACTIC_CONDITION_OBJECT, &[O(a), I(1)]), b);
    let read = |w: &World, field: &str| screen::attribute(tactics(w, a), &["TacticsList", "0", field]).unwrap();
    assert_eq!(read(&w, "TargetID"), "4294967295");
    write(&mut w, "ConditionID", "undefined");
    assert_eq!(read(&w, "ConditionID"), b.to_string());
    // The reset of a preset keeps them.
    call(&mut w, a, ADD_TACTIC_PRESET_ID, &[O(a), I(3)]);
    call(&mut w, a, SET_TACTIC_PRESET_ID, &[O(a), I(3)]);
    assert_eq!(object(&mut w, GET_TACTIC_CONDITION_OBJECT, &[O(a), I(1)]), b);
}

/// Property 8: RefreshTacticsData on a Use Item row whose item exists gives the row the item's tag, resref and ability;
/// the item gone, the row has no item and keeps its tag; any other command, no item and empty strings (0x007ACDF0,
/// 0x006614F0).
#[test]
fn the_item_refresh_follows_the_item() {
    let (mut w, _, a, _) = party();
    let item = w.add(ObjectType::Item, "potion_tag", "potion_ref", a, Vec3::ZERO);
    w.insert_part(item, item_data(a, 60));
    for (i, command, picked) in [
        ("0", "7", item.to_string()),
        ("1", "7", "9999".into()),
        ("2", "2", item.to_string()),
    ] {
        screen::set_attribute(&mut w, a, &["TacticsList", i, "Command"], command);
        screen::set_attribute(&mut w, a, &["TacticsList", i, "CommandItem"], &picked);
    }
    assert!(send(&mut w, a, "RefreshTacticsData 1"));
    let tag = |w: &mut World, i| call(w, a, GET_TACTIC_COMMAND_ITEM_TAG, &[O(a), I(i)]);
    assert_eq!(tag(&mut w, 1), [Value::String("potion_tag".into())]);
    assert_eq!(row_ints(&mut w, a, 1)[3], 60, "the item's ability is the parameter");
    assert_eq!(tactics(&w, a).row(2).unwrap().item(), None, "gone");
    assert_eq!(tactics(&w, a).row(3).unwrap().item(), None);
    assert_eq!(tag(&mut w, 3), [Value::String("".into())]);
    w.destroy(item);
    assert!(send(&mut w, a, "RefreshTacticsData 0"));
    assert_eq!(
        tag(&mut w, 1),
        [Value::String("potion_tag".into())],
        "kept once the item is gone"
    );
    assert_eq!(tactics(&w, a).row(1).unwrap().item(), None);
}

/// An item's values with its owner and its ability, the rest as an item has them.
pub(super) fn item_data(owner: u32, ability: i32) -> crate::game::items::ItemData {
    let template = crate::game::items::ItemTemplate {
        base_item: 1,
        stack: 1,
        ability,
        ..Default::default()
    };
    crate::game::items::ItemData {
        owner,
        droppable: true,
        ..crate::game::items::ItemData::of(&template)
    }
}

/// Property 9: A save holds the switch, whether edited, the preset's kind, place and ids, the custom slots and each
/// row's fields with the follower words as stored, not the item; a load takes the save's row counts and makes the
/// object for a creature that has none (0x007ADF40, 0x007AD880, 0x007AFBF0, 0x007ADD20, 0x006BECBF).
#[test]
fn a_save_keeps_the_tactics_and_a_load_brings_them_back() {
    let (mut w, _, a, b) = party();
    set_entry(&mut w, a, 1, [1, 3, 10, 2, 0]);
    screen::set_attribute(&mut w, a, &["TacticsList", "1", "TargetID"], "-1");
    screen::set_attribute(&mut w, a, &["TacticsList", "2", "ConditionID"], &b.to_string());
    screen::set_attribute(&mut w, a, &["TacticsList", "0", "CommandItem"], "77");
    call(&mut w, a, SET_NUM_TACTICS, &[O(a), I(3), I(0)]);
    call(&mut w, a, ADD_TACTIC_PRESET_ID, &[O(a), I(5)]);
    assert!(send(&mut w, a, "SavePreset 1"));
    assert!(send(&mut w, a, "DirtyPreset"));
    let saved = tactics(&w, a).record();
    let stranger = w.add(ObjectType::Creature, "s", "s", OBJECT_INVALID, Vec3::ZERO);
    PartyTactics::restore(&mut w, stranger, &saved);
    let loaded = tactics(&w, stranger);
    assert_eq!(loaded.record(), saved);
    assert_eq!(loaded.rows().len(), 3);
    assert_eq!(loaded.row(1).unwrap().item(), None, "the item id is not saved");
    assert_eq!(loaded.row(2).unwrap().target_follower(), NamedFollower::NoFollower);
    assert_eq!(loaded.row(3).unwrap().condition_follower(), NamedFollower::Follower(b));
    assert!(loaded.edited() && loaded.preset() == PresetKind::Custom && loaded.preset_index() == 1);
}

/// GOG objdump 0x0066AD1A..0x0066AD5B ANDs command, condition, target and enabled;
/// there is no condition evaluation or command execution, nor any party-AI switch read.
#[test]
fn script_row_evaluation_requires_each_field_and_does_not_execute_actions() {
    let (mut w, _, a, b) = party();
    for (field, value) in [("Target", "3"), ("Condition", "10"), ("Command", "2")] {
        assert!(screen::set_attribute(&mut w, a, &["TacticsList", "0", field], value));
    }
    screen::set_attribute(&mut w, a, &["TacticsList", "0", "TargetID"], &b.to_string());
    PartyTactics::of_mut(&mut w, a).unwrap().set_party_ai(false);
    let before = w.pending_events().len();
    for field in ["Enabled", "Target", "Condition", "Command"] {
        let original = screen::attribute(tactics(&w, a), &["TacticsList", "0", field]).unwrap();
        assert_eq!(int(&mut w, IS_TACTIC_ENABLED, &[O(a), I(1)]), 1);
        screen::set_attribute(&mut w, a, &["TacticsList", "0", field], "0");
        assert_eq!(int(&mut w, IS_TACTIC_ENABLED, &[O(a), I(1)]), 0, "missing {field}");
        screen::set_attribute(&mut w, a, &["TacticsList", "0", field], &original);
    }
    for index in [i32::MIN, -1, 0, 5, i32::MAX] {
        assert_eq!(row_ints(&mut w, a, index), [0; 5]);
        assert_eq!(object(&mut w, GET_TACTIC_TARGET_OBJECT, &[O(a), I(index)]), 0);
        assert_eq!(
            object(&mut w, GET_TACTIC_CONDITION_OBJECT, &[O(a), I(index)]),
            OBJECT_INVALID
        );
    }
    assert_eq!(w.pending_events().len(), before);
    assert!(w.creature_data(a).combat.attack_target().is_none());
}

/// `PartyTactics::ListConditions` (0x007AEB50) reads `ShowOnSelf` through `GetBoolByRowId` (0x004EBE70 ->
/// `G2DA::GetBoolByIndices` 0x004ED7C0: 1-byte `u8 != 0`, normalized to `bool` 0/1) and filters on it only for Self;
/// 0x007AECA4..AB excludes the hero from generated followers, without excluding the asker.
#[test]
fn conditions_filter_self_by_bool_and_generate_all_nonhero_pool_members() {
    let (w, _, a, b) = party();
    let mut data = tables();
    data.ints
        .iter_mut()
        .find(|(table, column, row, _)| *table == 137 && column == "ShowOnSelf" && *row == 10)
        .unwrap()
        .3 = 0;
    let offers = super::offers::Offers::new(&w, &data);
    assert!(offers.conditions(1, 1).is_empty());
    assert_eq!(
        offers.conditions(1, 3),
        [
            (10, NamedFollower::NoFollower),
            (11, NamedFollower::Follower(a)),
            (11, NamedFollower::Follower(b)),
        ]
    );
    assert!(offers.conditions(99, 3).is_empty());
    assert!(
        !offers.base_conditions(1).contains(&1),
        "a base with no offered condition is hidden"
    );
    // Any non-zero low byte (including 2 or a 4-byte word carrying padding/next-row bytes in upper bytes)
    // normalizes to `true` under `GetBoolByRowId` (`0x004ED7C0`: `ReadByte != 0`).
    for raw in [2, 0x02FF_FF01] {
        data.ints
            .iter_mut()
            .find(|(table, column, row, _)| *table == 137 && column == "ShowOnSelf" && *row == 10)
            .unwrap()
            .3 = raw;
        let offers = super::offers::Offers::new(&w, &data);
        assert_eq!(offers.conditions(1, 1), [(10, NamedFollower::NoFollower)]);
        assert!(offers.base_conditions(1).contains(&1));
    }
}

/// GOG objdump 0x007AEEAF..0x007AEEE2 checks UseType, ShowInTactics and FilterAOE;
/// target bits are tested against 7, not the ability's TargetType. The loop starts with
/// ability vector 1 at 0x007AEDF9 and advances through 3, preserving vector order.
#[test]
fn ability_actions_keep_type_order_and_ignore_the_ability_target_mask() {
    use crate::game::abilities::held::AbilityType;
    let (mut w, _, a, _) = party();
    let abilities = w.abilities_mut(a).unwrap();
    abilities.give(AbilityType::Skill, 53);
    abilities.give(AbilityType::Spell, 50);
    abilities.give(AbilityType::Talent, 54);
    abilities.give(AbilityType::Talent, 51);
    let data = tables()
        .int(1, "UseType", 54, 4)
        .int(1, "TargetType", 54, 0)
        .int(1, "AOE_Type", 54, 0)
        .int(1, "ShowInTactics", 54, 1);
    let offers = super::offers::Offers::new(&w, &data);
    assert_eq!(offers.abilities(a, 1), [54, 50, 53]);
    assert_eq!(offers.abilities(a, 4), [53]);
    assert_eq!(offers.modal_abilities(a), [51]);
    assert!(offers.commands(a, 1, 4).contains(&4));
}

/// GOG objdump ValidateAction 0x007B0170 reads the zero-based message row and
/// checks it with the condition's base. Failure clears command/parameter/item, retaining
/// target and condition (calls at 0x007B030B, 0x007B0340 and 0x007B0375); another row is left alone.
#[test]
fn action_validation_clears_only_the_refused_rows_action() {
    let (mut w, _, a, _) = party();
    set_entry(&mut w, a, 2, [1, 3, 10, 2, 77]);
    for (field, value) in [
        ("Target", "1"),
        ("Condition", "10"),
        ("Command", "2"),
        ("CommandParam", "77"),
        ("CommandItem", "88"),
    ] {
        screen::set_attribute(&mut w, a, &["TacticsList", "0", field], value);
    }
    assert!(send(&mut w, a, "ValidateAction 0"));
    assert_eq!(row_ints(&mut w, a, 1), [1, 10, 0, 0, 0]);
    assert_eq!(tactics(&w, a).row(1).unwrap().item(), None);
    assert_eq!(row_ints(&mut w, a, 2), [3, 10, 2, 77, 1]);
    assert!(send(&mut w, a, "ValidateAction 9"), "a row past the end is handled");
    assert!(send(&mut w, a, "ValidateAction 1"));
    assert_eq!(row_ints(&mut w, a, 2), [3, 10, 2, 77, 1]);
}

/// GOG objdump WriteToSave narrows Target to a byte at 0x007AD8C2 and Condition to
/// a word at 0x007AD8D6; command/parameter and follower ids remain full dwords.
#[test]
fn saved_rows_narrow_only_target_and_condition_and_drop_the_live_item_id() {
    let (mut w, _, a, _) = party();
    for (field, value) in [
        ("Target", "259"),
        ("Condition", "65546"),
        ("Command", "-2"),
        ("CommandParam", "-3"),
        ("TargetID", "-1"),
        ("ConditionID", "2147483648"),
        ("CommandItem", "99"),
    ] {
        screen::set_attribute(&mut w, a, &["TacticsList", "0", field], value);
    }
    let saved = tactics(&w, a).record();
    let row = &saved.rows[0];
    assert_eq!(
        (row.target, row.condition, row.command, row.command_param),
        (3, 10, -2, -3)
    );
    assert_eq!((row.target_follower, row.condition_follower), (u32::MAX, 0x8000_0000));
    PartyTactics::restore(&mut w, a, &saved);
    assert_eq!(row_ints(&mut w, a, 1), [3, 10, -2, -3, 1]);
    assert_eq!(tactics(&w, a).row(1).unwrap().item(), None);
}
