//! The effects' requirements: an effect's life on its holder (`SEffectsHolder` and `EffectsManager`): an effect made by
//! the script commands, applied and told to the holder's script, the totals it gives, the time it counts, its removal
//! by the manager's walk, the camera's follow, a save's list and id counter, and a summon's link as the interface asks.

use super::*;
use crate::game::combat::tests::call;
use crate::game::effects::EFFECT as EFFECT_KIND;
use crate::game::effects::life::{Notify, remove_effect_by_id};
use crate::game::effects::manager::{Callback, EffectFilter, Test};
use crate::game::effects::modify_property::{ALL_ATTRIBUTES, VALUE_BASE, VALUE_MODIFIER, VALUE_TOTAL};
use crate::game::effects::tests_support::{
    FOLLOW_ROWS, IgnoreDeathRows, SYNC_ROWS, aoe_script_kept, apply_all_logged, creature as scripted_creature,
    effect as data_of, effect_on, expire, held, hold_logged, hold_scripted, left_after_death_removal,
    listed_with_visual, run, run_with, timed_holder,
};
use crate::game::effects::{DURATION_EQUIPPED, TYPE_AOE, TYPE_DECREASE_PROPERTY, TYPE_IMPACT, TYPE_VISUAL_EFFECT};
use crate::scripting::commands::names::{
    APPLY_EFFECT_MODIFY_PROPERTY, EFFECT_AREA_OF_EFFECT, EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY,
    EFFECT_MODIFY_PROPERTY_HOSTILE, ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_PARTY, GET_CURRENT_EFFECT,
    GET_EFFECT_CREATOR, GET_EFFECT_INTEGER, GET_EFFECT_TYPE, IS_EFFECT_VALID, PRINT_INTEGER,
    REMOVE_EFFECT_MODIFY_PROPERTY, SET_EFFECT_ENGINE_VECTOR, SET_FOLLOWER_STATE,
};
use crate::scripting::value::Engine;
use crate::world::state::engine_structures::EngineData;
use Value::{Float as F, Int as I, Object as O};

/// The engine's type 1, whose handlers do nothing (`ReturnZero` 0x007A185D on apply, `ReturnTrue` 0x007A1867 on
/// remove).
const TYPE_ONE: i32 = 1;
/// A scripted type of these tests that no table has a row for.
const BARE: i32 = 1013;

/// An effect of `kind` and duration type with id `id`, lasting a second, for the rules that are handed an effect.
fn fx(id: i32, kind: i32, duration_type: i32) -> EffectData {
    EffectData {
        id,
        kind,
        duration_type,
        duration_ms: 1000,
        ..EffectData::default()
    }
}

/// `Effect(kind)` with integer 0 set to 42 applied by `caller` to `target` (`ApplyEffectOnObject`, `caller` the
/// creator): what the scripts printed.
fn apply_by(w: &mut World, caller: u32, target: u32, kind: i32, duration_type: i32, duration: f32) -> Vec<String> {
    let e = made(w, None, caller, kind);
    let e = set(w, caller, SET_EFFECT_INTEGER, e, 0, Value::Int(42));
    apply(w, None, caller, target, e, duration_type, duration)
}

/// The holder's list: each effect's id and whether it is still valid.
fn ids_valid(w: &World, o: u32) -> Vec<(i32, bool)> {
    w.get(o)
        .unwrap()
        .effects
        .with_invalid()
        .iter()
        .map(|e| (e.id, !e.invalid))
        .collect()
}

/// The event types among the lines the holders' scripts printed.
fn events(log: &[String]) -> Vec<&str> {
    log.iter()
        .map(String::as_str)
        .filter(|l| [APPLY_EFFECT, REMOVE_EFFECT_EVENT].contains(l))
        .collect()
}

/// `step` run with the holders' scripts at hand: what they printed.
fn logged(w: &mut World, step: impl FnOnce(&mut Functions<'_>)) -> Vec<String> {
    let mut scripts = crate::game::effects::tests_support::table();
    let mut f = Functions::new(w);
    f.scripts = Some(&mut scripts);
    step(&mut f);
    std::mem::take(&mut f.log)
}

// Making an effect.

/// When a script makes an effect with an engine constructor, the effect commands shall immediately give it the
/// constructor's type, its caller as creator, and the arguments in the effect's lists. [`CGameEffect` 0x00A652A0; the
/// script commands EffectDamage, EffectImpact, EffectAreaOfEffect, EffectModifyPropertyHostile]
#[test]
fn a_constructor_gives_the_effect_its_type_creator_and_arguments() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    let weapon = world.add(ObjectType::Item, "w", "w", world.module(), Vec3::ZERO);
    // EffectDamage(12.5, 3, 4, 5); EffectImpact(7.0, weapon, 8, 9, 2);
    // EffectAreaOfEffect(11, R"aoe_test", 0); EffectModifyPropertyHostile(5, 1.0, 0, 2.0, 6, 3.0).
    let stack = run(
        &mut world,
        c,
        vec![
            Op::Const(I(5)),
            Op::Const(I(4)),
            Op::Const(I(3)),
            Op::Const(F(12.5)),
            Op::Action {
                command: EFFECT_DAMAGE,
                args: 4,
            },
            Op::Const(I(2)),
            Op::Const(I(9)),
            Op::Const(I(8)),
            Op::Const(O(weapon)),
            Op::Const(F(7.0)),
            Op::Action {
                command: EFFECT_IMPACT,
                args: 5,
            },
            Op::Const(I(0)),
            Op::Const(Value::Resource(Arc::from("aoe_test"))),
            Op::Const(I(11)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Const(F(3.0)),
            Op::Const(I(6)),
            Op::Const(F(2.0)),
            Op::Const(I(0)),
            Op::Const(F(1.0)),
            Op::Const(I(5)),
            Op::Action {
                command: EFFECT_MODIFY_PROPERTY_HOSTILE,
                args: 6,
            },
            Op::Retn,
        ],
    );
    let damage = data_of(&world, &stack[0]);
    assert_eq!((damage.kind, damage.creator), (TYPE_DAMAGE, c), "damage");
    assert_eq!(
        (damage.script.floats.as_slice(), damage.script.ints.as_slice()),
        (&[12.5][..], &[3, 4, 5][..]),
        "damage"
    );
    let impact = data_of(&world, &stack[1]);
    assert_eq!(impact.kind, TYPE_IMPACT, "impact");
    assert_eq!(
        (
            impact.script.floats.as_slice(),
            impact.script.objects.as_slice(),
            impact.script.ints.as_slice()
        ),
        (&[7.0][..], &[weapon][..], &[8, 9, 2][..]),
        "impact"
    );
    let aoe = data_of(&world, &stack[2]);
    assert_eq!(
        (aoe.kind, aoe.script.ints.as_slice()),
        (TYPE_AOE, &[11][..]),
        "area of effect"
    );
    assert_eq!(aoe.script.strings, ["aoe_test"], "area of effect");
    let hostile = data_of(&world, &stack[3]);
    assert_eq!(hostile.kind, TYPE_DECREASE_PROPERTY, "hostile property");
    assert_eq!(
        (hostile.script.ints.as_slice(), hostile.script.floats.as_slice()),
        (&[5][..], &[1.0][..]),
        "a pair whose property is 0 and the pairs after it are left out"
    );
}

/// When a script makes EffectAreaOfEffect with a script name, the effect commands shall immediately keep in its string
/// 0 the name lower-cased with its first ".ncs" cut out. [`String::ToLowerAscii` at 0x0066271C, then
/// `ECString::ReplaceFirst` 0x004C2FC0 called at 0x00662765: 0x004C2FCF, 0x004C2FDF, 0x004C2FE7, 0x004C2FF4]
#[test]
fn an_area_of_effects_script_name_is_kept_lower_cased_without_its_first_ncs() {
    // (case, the name given, the name kept)
    const CASES: [(&str, &str, &str); 11] = [
        ("the .ncs goes", "aoe_fire.ncs", "aoe_fire"),
        ("a second .ncs stays", "a.ncs.ncs", "a.ncs"),
        ("the cut is the pattern's length, what follows kept", "x.ncsy", "xy"),
        ("a .ncs at the start is found", ".ncsaoe", "aoe"),
        ("a name without it is kept", "aoe_test", "aoe_test"),
        ("an empty name stays empty", "", ""),
        ("a part of the pattern is not it", "aoe.nc", "aoe.nc"),
        ("its letters without the dot are not it", "aoencs", "aoencs"),
        ("the pattern broken by a space is not it", "aoe. ncs", "aoe. ncs"),
        (
            "an upper-case .NCS is found in the lower-cased name",
            "AOE_Fire.NCS",
            "aoe_fire",
        ),
        ("the first of two in mixed case goes", "AOE.Ncs.NCS", "aoe.ncs"),
    ];
    for (case, given, kept) in CASES {
        assert_eq!(aoe_script_kept(given), kept, "{case}");
    }
}

/// When a script makes an effect of a type, the effect commands shall immediately give it the next id of the one
/// game-wide counter, which GetEffectID answers. [the counter 0x00C1CF10; GetEffectID, IsEffectValid]
#[test]
fn a_new_effect_takes_the_next_id_of_the_game_wide_counter() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let first = call(&mut w, c, EFFECT, &[I(BARE)]).remove(0);
    let second = call(&mut w, c, EFFECT, &[I(BARE)]).remove(0);
    let none = call(&mut w, c, EFFECT, &[I(0)]).remove(0);
    // (case, the effect, its id, IsEffectValid)
    let cases = [
        ("the first effect made", first.clone(), 1, 1),
        ("the second effect made", second, 2, 1),
        ("an effect of type 0", none, 0, 0),
    ];
    for (case, e, id, valid) in cases {
        assert_eq!(
            call(&mut w, c, GET_EFFECT_ID, std::slice::from_ref(&e)),
            [I(id)],
            "{case}"
        );
        assert_eq!(call(&mut w, c, IS_EFFECT_VALID, &[e]), [I(valid)], "{case}");
    }
    let copy = call(&mut w, c, SET_EFFECT_INTEGER, &[first, I(0), I(9)]).remove(0);
    assert_eq!(data_of(&w, &copy).id, 1, "a setter's copy keeps the id");
}

/// When a game is saved and loaded, the effects shall immediately give the next effect made the saved counter's id, 1
/// for a counter of 0. [the counter 0x00C1CF10, the save's SavegameEffectStartingID 16626]
#[test]
fn the_effect_id_counter_goes_on_from_the_saved_one() {
    const SAVED: i32 = 40;
    let id_of = |w: &mut World, e: Value| match cmd(w, None, OBJECT_INVALID, GET_EFFECT_ID, &[e]).0[..] {
        [Value::Int(id)] => id,
        ref other => panic!("{other:?}"),
    };
    let (mut w, c) = holder("");
    let next = crate::game::effects::effect_counter(&w);
    let e = made(&mut w, None, c, TYPE_DAMAGE);
    assert_eq!(id_of(&mut w, e), next, "the id the save would keep");
    assert_eq!(
        crate::game::effects::effect_counter(&w),
        next + 1,
        "the counter moves on"
    );
    // (case, the counter loaded, the next id)
    for (case, saved, id) in [("a saved counter", SAVED, SAVED), ("a save with none", 0, 1)] {
        let (mut loaded, c) = holder("");
        crate::game::effects::restore_effect_counter(&mut loaded, saved);
        let e = made(&mut loaded, None, c, TYPE_DAMAGE);
        assert_eq!(id_of(&mut loaded, e), id, "{case}");
    }
}

/// When a script asks a command of the null effect, the effect commands shall immediately answer IsEffectValid 0, a
/// type, id and integer of -1, a creator OBJECT_INVALID, and a setter the null effect. [the null handle an RSADD of an
/// effect pushes and GetCurrentEffect answers outside an effect's event]
#[test]
fn the_null_effect_answers_as_none() {
    let mut world = World::default();
    let c = scripted_creature(&mut world, "");
    let null = Op::RsAdd(crate::scripting::value::Kind::Engine(EFFECT_KIND));
    let ask = |command: u16, args: u8| Op::Action { command, args };
    let stack = run(
        &mut world,
        c,
        vec![
            null.clone(),
            ask(IS_EFFECT_VALID, 1),
            null.clone(),
            ask(GET_EFFECT_TYPE, 1),
            null.clone(),
            ask(GET_EFFECT_ID, 1),
            null.clone(),
            ask(GET_EFFECT_CREATOR, 1),
            Op::Const(I(0)),
            null.clone(),
            ask(GET_EFFECT_INTEGER, 2),
            Op::Const(I(5)),
            null,
            ask(SET_EFFECT_FLAGS, 2),
            Op::Const(I(0)),
            ask(EFFECT, 1),
            ask(GET_EFFECT_TYPE, 1),
            Op::Retn,
        ],
    );
    let null_effect = crate::game::effects::script_commands::null_effect();
    assert_eq!(
        stack,
        [I(0), I(-1), I(-1), O(OBJECT_INVALID), I(-1), null_effect, I(0)],
        "valid, type, id, creator, integer, a setter's answer, and Effect(0)'s type 0"
    );
    let keeper = scripted_creature(&mut world, "keeper");
    // PrintInteger(GetEffectType(GetCurrentEffect()), 0) outside an effect's event.
    let log = run_with(
        &mut world,
        keeper,
        vec![
            Op::Const(I(0)),
            ask(GET_CURRENT_EFFECT, 0),
            ask(GET_EFFECT_TYPE, 1),
            ask(PRINT_INTEGER, 2),
            Op::Retn,
        ],
    );
    assert_eq!(log, ["-1"], "GetCurrentEffect outside an event is the null effect");
}

/// When a script sets an effect's integer at an index, the effect commands shall immediately write it at that index of
/// the script's or the engine's list alone, padding with 0. [SetEffectInteger, SetEffectEngineInteger,
/// GetEffectInteger; the rows: index -1 empties the list, -2 writes nothing]
#[test]
fn an_effects_integer_is_written_at_its_index_of_its_own_list() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let e = call(&mut w, c, EFFECT, &[I(BARE)]).remove(0);
    let e = call(&mut w, c, SET_EFFECT_INTEGER, &[e, I(2), I(5)]).remove(0);
    let e = call(&mut w, c, SET_EFFECT_ENGINE_INTEGER, &[e, I(2), I(9)]).remove(0);
    let d = data_of(&w, &e);
    assert_eq!(
        (d.script.ints.as_slice(), d.engine.ints.as_slice()),
        (&[0, 0, 5][..], &[0, 0, 9][..]),
        "each list its own, padded"
    );
    assert_eq!(
        call(&mut w, c, GET_EFFECT_INTEGER, &[e.clone(), I(2)]),
        [I(5)],
        "the script's read back"
    );
    let e = call(&mut w, c, SET_EFFECT_INTEGER, &[e, I(-2), I(1)]).remove(0);
    assert_eq!(data_of(&w, &e).script.ints, [0, 0, 5], "index -2 writes nothing");
    let e = call(&mut w, c, SET_EFFECT_INTEGER, &[e, I(-1), I(1)]).remove(0);
    assert!(
        data_of(&w, &e).script.ints.is_empty(),
        "index -1 empties the list, the write lost"
    );
}

/// When a script sets an effect's engine vector at an index, the effect commands shall immediately write its three
/// floats there as one vector, padding with the zero vector. [SetEffectEngineVector: a vector is one argument]
#[test]
fn an_effects_engine_vector_is_one_argument_of_three_floats() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let e = call(&mut w, c, EFFECT, &[I(BARE)]).remove(0);
    let mut ops = [F(1.0), F(2.0), F(3.0), I(1), e].map(Op::Const).to_vec();
    ops.extend([
        Op::Action {
            command: SET_EFFECT_ENGINE_VECTOR,
            args: 3,
        },
        Op::Retn,
    ]);
    let e = run(&mut w, c, ops).remove(0);
    assert_eq!(data_of(&w, &e).engine.vectors, [Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0)]);
}

/// When a script makes EffectImpact, the effect commands shall immediately make its caller the effect's creator when
/// the caller is an object, and OBJECT_INVALID otherwise. [EffectImpact: OBJECT_SELF as the creator]
#[test]
fn an_impacts_creator_is_its_caller_when_that_is_an_object() {
    const NO_OBJECT: u32 = 0x7777;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let args = [F(1.0), O(OBJECT_INVALID), I(0), I(0), I(0)];
    // (case, the caller, the creator)
    for (case, caller, creator) in [("a creature", c, c), ("an id of no object", NO_OBJECT, OBJECT_INVALID)] {
        let e = call(&mut w, caller, EFFECT_IMPACT, &args).remove(0);
        assert_eq!(data_of(&w, &e).creator, creator, "{case}");
    }
}

/// When an effect is made, the effect shall immediately take its Priority, Animation and Flags from its type's
/// effects.gda row for a type above 11, and none for a type of 11 or below. [`ReadEffectRow` 0x00A650C0: `CMP EAX, 0xC;
/// JL` at 0x00A650DF, the call at 0x00A6533E]
#[test]
fn a_new_effect_reads_its_types_row_only_for_a_scripted_type() {
    /// The row of effects.gda with no Animation.
    const NO_ANIMATION_ROW: i32 = 1300;
    /// effects.gda (m2da 0x88): each row's Priority, Animation and Flags are its number plus 1, 2 and 3; the row
    /// `NO_ANIMATION_ROW` has no Animation cell.
    struct EffectRows;
    impl Data for EffectRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::game::effects::TABLE_EFFECTS {
                return None;
            }
            match column {
                "Priority" => Some(row + 1),
                "Animation" if row != NO_ANIMATION_ROW => Some(row + 2),
                "Flags" => Some(row + 3),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    let first = crate::game::effects::LAST_NATIVE + 1;
    // (case, the type, its priority, animation and flags)
    let cases = [
        ("a negative type reads no row", -1, (0, 0, 0)),
        ("the engine's first type reads no row", 1, (0, 0, 0)),
        ("the movement rate reads no row", 9, (0, 0, 0)),
        (
            "the engine's last type reads no row",
            crate::game::effects::LAST_NATIVE,
            (0, 0, 0),
        ),
        (
            "the first scripted type reads its own",
            first,
            (first + 1, first + 2, first + 3),
        ),
        (
            "a cell the row lacks is left at 0",
            NO_ANIMATION_ROW,
            (NO_ANIMATION_ROW + 1, 0, NO_ANIMATION_ROW + 3),
        ),
    ];
    for (case, kind, read) in cases {
        let mut w = World::default();
        let mut f = Functions::new(&mut w);
        f.data = Some(&EffectRows);
        let e = f.new_effect(kind, 0);
        assert_eq!((e.priority, e.animation, e.flags), read, "{case}");
    }
}

/// When another rule asks whether an effect type is hostile, the effect shall answer true exactly when the type's
/// effects.gda BConsiderHostile is not 0, a missing table, row or cell reading 0. [`CGameEffect::ConsidersHostile`
/// 0x00A653B0: NEG/SBB/NEG at 0x00A653BC; `GetEffectsTableInt` 0x00A65260: 0x00A6526A, 0x00A6527B, 0x00A65294]
#[test]
fn an_effect_type_is_hostile_when_its_row_says_so() {
    /// effects.gda's BConsiderHostile: 1, -1, 2 and 0 at rows 1058 to 1060 and 1012, row 1061 without the cell; another
    /// table holds a 1 at row 1012.
    struct HostileRows;
    impl Data for HostileRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            const EFFECTS: i32 = crate::game::effects::TABLE_EFFECTS;
            match (table, column, row) {
                (EFFECTS, "BConsiderHostile", 1058) => Some(1),
                (EFFECTS, "BConsiderHostile", 1059) => Some(-1),
                (EFFECTS, "BConsiderHostile", 1060) => Some(2),
                (EFFECTS, "BConsiderHostile", 1012) => Some(0),
                (EFFECTS, "Other", 1061) => Some(1),
                (_, "BConsiderHostile", 1012) => Some(1),
                _ => None,
            }
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }
    // (case, the table, the type, hostile)
    let cases: [(&str, Option<&dyn Data>, i32, bool); 8] = [
        ("a 1 is hostile", Some(&HostileRows), 1058, true),
        ("a -1 is hostile", Some(&HostileRows), 1059, true),
        ("a 2 is hostile", Some(&HostileRows), 1060, true),
        (
            "a 0 is not, whatever another table holds",
            Some(&HostileRows),
            1012,
            false,
        ),
        ("a row without the cell is not", Some(&HostileRows), 1061, false),
        ("a type with no row is not", Some(&HostileRows), 77, false),
        ("no table: a hostile row is not", None, 1058, false),
        ("no table: any type is not", None, 1012, false),
    ];
    for (case, data, kind, answer) in cases {
        assert_eq!(
            crate::game::effects::queries::considers_hostile(data, kind),
            answer,
            "{case}"
        );
    }
}

/// When a death removes all of a creature's effects, the effect commands shall immediately spare each effect whose own
/// type's effects.gda IgnoreDeath is not 0, a missing table or cell reading 0. [`CGameEffect::GetEffectsTableInt`
/// 0x00A65260: 0x00A6526A, 0x00A6527B, 0x00A65282, 0x00A65294; `GetIgnoreDeath` 0x00A653A0]
#[test]
fn a_deaths_removal_spares_the_types_that_ignore_death() {
    // (case, the effects held as (type, ability), the table, the ids left)
    let cases: [(&str, [(i32, i32); 2], Option<&dyn Data>, &[i32]); 3] = [
        (
            "the type's own row is read, not the ability's",
            [(1013, 1014), (1014, 0)],
            Some(&IgnoreDeathRows),
            &[2],
        ),
        ("with no table every effect is taken", [(1013, 0), (1014, 0)], None, &[]),
        (
            "a type without the cell is taken",
            [(1015, 0), (1014, 0)],
            Some(&IgnoreDeathRows),
            &[2],
        ),
    ];
    for (case, held_effects, data, left) in cases {
        let mut w = World::default();
        let c = scripted_creature(&mut w, "");
        w.get_mut(c).unwrap().effects = held_effects
            .iter()
            .zip(1..)
            .map(|(&(kind, ability), id)| held(kind, DURATION_PERMANENT, ability, c, id))
            .collect::<Vec<_>>()
            .into();
        assert_eq!(left_after_death_removal(&mut w, c, data), left, "{case}");
    }
}

// Applying an effect and its events.

/// When a script applies an effect of a scripted type, the holder's script shall run APPLY_EFFECT before the command
/// returns, with the effect as its effect and the effect not yet listed. [`RaiseApplyEffect` 0x0079FE90;
/// `EffectsManager::AddEffect` 0x007A1920: `ApplyEffect` at 0x007A19DD, `EffectList::AddEffect` at 0x007A19FA]
#[test]
fn a_scripted_type_runs_apply_effect_before_it_is_listed() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "listed once the command returned"
    );
    let id = w.get(c).unwrap().effects[0].id;
    // The event's type; the event's effect's type, integer 0 and id; GetHasEffects on the holder during the event.
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.to_string().as_str(), "0"]);
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(
        log,
        [APPLY_EFFECT, "1013", "42", (id + 1).to_string().as_str(), "1"],
        "an instant one alike, the earlier one seen listed"
    );
}

/// When an effect of an engine type other than 7 is applied, the holder's script shall never run APPLY_EFFECT for it.
/// [`EffectsManager::InitHandlerTables` 0x007A1820; `ApplyEffect` 0x007A0E30 answering its handler's result]
#[test]
fn the_engines_types_raise_no_apply_effect() {
    for kind in [1, 2, 4, 5, 6, 8, 9, 10, 11] {
        let (mut w, c) = holder("keeper");
        let log = apply_kind(&mut w, None, c, kind, DURATION_TEMPORARY, 5.0);
        assert!(log.is_empty(), "type {kind}: {log:?}");
        assert_eq!(w.get(c).unwrap().effects.len(), 1, "type {kind} is listed");
    }
}

/// When a death effect (7) is applied or removed, its handler shall immediately run APPLY_EFFECT or REMOVE_EFFECT on
/// the holder's script. [`ApplyDeathEffectHandler` 0x007A12E0 stored at 0x007A18BC, `RemoveDeathEffectHandler`
/// 0x007A1410 at 0x007A18C6]
#[test]
fn the_deaths_handlers_raise_both_events() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"], "applied by a script");
    let mut w = World::default();
    let c = scripted_creature(&mut w, "keeper");
    let log = hold_logged(&mut w, c, held(TYPE_DEATH, DURATION_PERMANENT, 0, c, 1), None);
    assert_eq!(log.first().map(String::as_str), Some(APPLY_EFFECT), "handed: {log:?}");
    let mut w = World::default();
    let c = scripted_creature(&mut w, "keeper");
    w.get_mut(c)
        .unwrap()
        .effects
        .push(held(TYPE_DEATH, DURATION_DEATH, 0, c, 1));
    let log = logged(&mut w, |f| f.remove_effect(c, 1));
    assert_eq!(
        log.first().map(String::as_str),
        Some(REMOVE_EFFECT_EVENT),
        "removed: {log:?}"
    );
}

/// When the holder's event script runs for an effect, the effects holder shall run the script of the object the holder
/// is, not the effect creator's. [the holder's slot 10, `CCObject::RunEventScript` adjustor 0x0069A130 into 0x00698960]
#[test]
fn the_event_runs_on_the_holders_script_not_the_creators() {
    let (mut w, area) = world();
    let creator = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(creator).unwrap().script = "rejecter".into();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().script = "keeper".into();
    let log = apply_by(&mut w, creator, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "the creator's script did not run"
    );
    let id = w.get(c).unwrap().effects[0].id.to_string();
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.as_str(), "0"]);
    assert_eq!(remove_kind(&mut w, c, TYPE_DAMAGE)[0], REMOVE_EFFECT_EVENT);
}

/// When APPLY_EFFECT or REMOVE_EFFECT runs, GetEventCreator shall answer OBJECT_INVALID, whoever made the effect. [the
/// plain `CScriptEvent` constructor 0x0069BAC0 from `RaiseApplyEffect` 0x0079FE90 and `RaiseRemoveEffect` 0x007A0840]
#[test]
fn the_apply_and_remove_events_carry_no_creator() {
    // PrintObject(GetEventCreator(GetCurrentEvent()), 0)
    let prints_creator = Script::assemble(
        "holder",
        vec![
            Op::Const(I(0)),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_CREATOR,
                args: 1,
            },
            Op::Action {
                command: PRINT_OBJECT,
                args: 2,
            },
            Op::Retn,
        ],
    );
    let mut scripts = Always(Arc::new(prints_creator));
    let (mut w, area) = world();
    let creator = creature(&mut w, area, 0, Vec3::ZERO);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().script = "holder".into();
    let e = made(&mut w, None, creator, TYPE_DAMAGE);
    let args = [I(DURATION_PERMANENT), e, O(c), F(0.0), O(creator), I(0)];
    let (_, applied) = cmd_with(
        &mut w,
        None,
        creator,
        ENGINE_APPLY_EFFECT_ON_OBJECT,
        &args,
        &mut scripts,
    );
    assert_eq!(applied, [format!("{OBJECT_INVALID:x}")], "APPLY_EFFECT");
    let args = [O(c), I(TYPE_DAMAGE), I(0), O(OBJECT_INVALID)];
    let (_, removed) = cmd_with(&mut w, None, creator, REMOVE_EFFECTS_BY_PARAMETERS, &args, &mut scripts);
    assert_eq!(removed, [format!("{OBJECT_INVALID:x}")], "REMOVE_EFFECT");
}

/// How a holder is when an effect is handed to it.
#[derive(Clone, Copy, PartialEq)]
enum Holder {
    Active,
    Inactive,
    /// Already holding a valid death-duration effect.
    Dead,
}

/// A case of an effect handed to its holder: the holder's script and state, the effect; then whether it is listed
/// valid, whether the script was told of the apply, and how many shakes the camera was handed.
struct Handed(&'static str, &'static str, Holder, EffectData, bool, bool, usize);

/// When an effect is handed to its holder, the effects manager shall immediately append it to the holder's list, valid
/// exactly when its apply holds it. [`EffectsManager::AddEffect` 0x007A1920: 0x007A1978, 0x007A19A3, 0x007A19F0,
/// 0x007A19FA; `ApplyEffect` 0x007A0E30: type 0 or invalid refused at 0x007A0E58, slot 27 the holder's active]
#[test]
fn every_effect_handed_is_listed_valid_only_if_its_apply_holds_it() {
    use Holder::{Active, Dead, Inactive};
    let ended = EffectData {
        invalid: true,
        ..fx(1, BARE, DURATION_DEATH)
    };
    let (shake, alpha) = (TYPE_CAMERA_SHAKE, TYPE_ALPHA);
    let mut cases = vec![
        Handed(
            "a type 0 is refused, unheard",
            "keeper",
            Active,
            fx(1, 0, DURATION_DEATH),
            false,
            false,
            0,
        ),
        Handed(
            "one that comes invalid is applied in no part",
            "keeper",
            Active,
            ended,
            false,
            false,
            0,
        ),
        Handed(
            "a scripted type is told and stands",
            "keeper",
            Active,
            fx(1, BARE, 3),
            true,
            true,
            0,
        ),
        Handed(
            "type 3 is the scripts' too",
            "keeper",
            Active,
            fx(1, 3, DURATION_PERMANENT),
            true,
            true,
            0,
        ),
        Handed(
            "one its script refuses is told",
            "rejecter",
            Active,
            fx(1, BARE, 3),
            false,
            true,
            0,
        ),
        Handed(
            "a second death is refused, unheard",
            "keeper",
            Dead,
            fx(1, BARE, DURATION_DEATH),
            false,
            false,
            0,
        ),
        Handed(
            "another duration beside a death stands",
            "keeper",
            Dead,
            fx(1, BARE, 3),
            true,
            true,
            0,
        ),
        Handed(
            "a shake not temporary is refused",
            "keeper",
            Active,
            fx(1, shake, 3),
            false,
            false,
            0,
        ),
        Handed(
            "a temporary shake stands and shakes",
            "keeper",
            Active,
            fx(1, shake, 2),
            true,
            false,
            1,
        ),
        Handed(
            "an engine type on an inactive holder waits",
            "keeper",
            Inactive,
            fx(1, shake, 2),
            true,
            false,
            0,
        ),
        Handed(
            "an engine type's own step alone judges it",
            "keeper",
            Active,
            fx(1, alpha, 6),
            true,
            false,
            0,
        ),
    ];
    for engine_type in [1, 2, 4, 8, 9, 10, 11] {
        cases.push(Handed(
            "an engine type tells no script",
            "keeper",
            Active,
            fx(1, engine_type, 2),
            true,
            false,
            0,
        ));
    }
    for Handed(name, script, state, handed, stands, told, shakes) in cases {
        let (mut w, c) = holder(script);
        match state {
            Active => {}
            Inactive => w.get_mut(c).unwrap().active = false,
            Dead => w.get_mut(c).unwrap().effects = vec![fx(9, BARE, DURATION_DEATH)].into(),
        }
        let kind = handed.kind;
        let queued_before = animation_queued(&w, c);
        let log = logged(&mut w, |f| f.hold_effect(c, handed));
        assert_eq!(
            ids_valid(&w, c).last(),
            Some(&(1, stands)),
            "{name} (type {kind}): listed, valid or not"
        );
        let expected: &[&str] = if told { &[APPLY_EFFECT] } else { &[] };
        assert_eq!(events(&log), expected, "{name} (type {kind}): the script");
        assert_eq!(w.camera_shakes.len(), shakes, "{name}: shakes");
        if !stands {
            assert_eq!(animation_queued(&w, c), queued_before, "{name}: no animation queued");
        }
    }
}

/// When an effect is handed to its holder, the effects holder shall immediately tell the holder its effects changed,
/// for an effect it refuses too. [`AddEffect` 0x007A1920: the holder's slot 0x34 after the list's add]
#[test]
fn an_effect_handed_marks_the_holders_effects_changed_refused_or_not() {
    // (case, the holder's script, a death held already, the effect's duration type, listed valid)
    let cases = [
        (
            "a scripted effect that stands",
            "keeper",
            false,
            DURATION_PERMANENT,
            true,
        ),
        ("one its script refuses", "rejecter", false, DURATION_PERMANENT, false),
        ("a second death", "keeper", true, DURATION_DEATH, false),
    ];
    for (case, script, dead, duration_type, stands) in cases {
        let (mut w, c) = holder(script);
        if dead {
            w.get_mut(c).unwrap().effects = vec![fx(9, BARE, DURATION_DEATH)].into();
        }
        w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
        logged(&mut w, |f| f.hold_effect(c, fx(1, BARE, duration_type)));
        assert_eq!(ids_valid(&w, c).last(), Some(&(1, stands)), "{case}");
        assert!(w.get(c).unwrap().creature.timers.effects_dirty, "{case}");
    }
}

/// When a temporary camera shake is applied to an active holder, the effects holder shall immediately hand the camera
/// the effect itself with its holder, and a shake of another duration type never. [`ApplyCameraShake` 0x0079F300
/// answering 1 for a shake not temporary; the holder's slot 0x48]
#[test]
fn a_temporary_shake_is_handed_to_the_camera_with_its_holder() {
    let (mut w, c) = holder("");
    let mut shake = fx(2, TYPE_CAMERA_SHAKE, DURATION_TEMPORARY);
    shake.duration_ms = 1500;
    shake.script.floats = vec![1.0, 2.0, 0.5, 0.25];
    Functions::new(&mut w).hold_effect(c, shake);
    let (shaken, handed) = &w.camera_shakes[0];
    assert_eq!(
        (*shaken, handed.id, handed.duration_ms),
        (c, 2, 1500),
        "the holder and the effect"
    );
    assert_eq!(
        handed.script.floats,
        [1.0, 2.0, 0.5, 0.25],
        "the shake's time and strengths"
    );
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_CAMERA_SHAKE, DURATION_PERMANENT, 0.0);
    assert!(w.camera_shakes.is_empty(), "a permanent shake shakes nothing");
}

/// If an effect's apply or its APPLY_EFFECT script refuses it, then the effects holder shall never make its visual nor
/// queue its animation. [`GetEffectVisualRow` 0x0079FC10 for a valid effect alone: engine int 2 written 0 at
/// 0x0079FC55, 0x0079FCD5; `AddEffect` 0x007A1920]
#[test]
fn a_refused_effect_has_no_visual_and_no_animation() {
    let shown = |script: &str| {
        let (mut w, c) = holder(script);
        let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
        let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
        let log = apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
        assert_eq!(log[0], APPLY_EFFECT);
        (w, c)
    };
    let (w, c) = shown("keeper");
    assert_eq!(w.visuals.shown().len(), 1, "a standing effect's visual is made");
    assert!(
        animation_queued(&w, c) && top(&w, c).is_some(),
        "a standing effect's animation"
    );
    let (w, c) = shown("rejecter");
    assert!(
        w.visuals.shown().is_empty() && held_pictures(&w, c).is_empty(),
        "refused: no visual"
    );
    assert!(
        !animation_queued(&w, c) && top(&w, c).is_none(),
        "refused: no animation"
    );
    assert_eq!(
        w.get(c).unwrap().effects[0].engine.ints.get(2),
        Some(&0),
        "refused: its visual row cleared"
    );
}

/// A way an effect comes to be listed invalid: it puts one on the holder given.
type Refusal = (&'static str, fn(&mut World, u32));

/// The ways an effect comes to be listed invalid.
fn refusals() -> [Refusal; 4] {
    [
        ("its script refuses it", |w, c| {
            w.get_mut(c).unwrap().script = "rejecter".into();
            apply_kind(w, Some(&SHOWN), c, SCRIPTED, DURATION_PERMANENT, 0.0);
        }),
        ("its apply refuses it, a shake not temporary", |w, c| {
            let e = made(w, None, c, TYPE_CAMERA_SHAKE);
            let e = cmd(w, None, c, SET_EFFECT_FLAGS, &[e, Value::Int(SHOWN_FLAGS)])
                .0
                .remove(0);
            apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
        }),
        ("it is of type 0", |w, c| {
            apply_kind(w, None, c, 0, DURATION_PERMANENT, 0.0);
        }),
        ("it is marked invalid on its handle", |w, c| {
            let e = EffectData {
                invalid: true,
                flags: 4,
                ability: 3,
                ..fx(1, BARE, DURATION_PERMANENT)
            };
            w.get_mut(c).unwrap().effects.push(e);
        }),
    ]
}

/// If an effect is listed invalid, then the effects holder shall never give it to GetEffects, GetHasEffects or
/// GetEffectsFlags. [`CollectMatchingEffects` 0x00A64950 with includeInvalid 0; the flags 0x00A646E0]
#[test]
fn an_invalid_effect_is_passed_over_by_the_queries() {
    for (case, refuse) in refusals() {
        let (mut w, c) = holder("keeper");
        refuse(&mut w, c);
        assert!(
            w.get(c).unwrap().effects.iter().all(|e| e.invalid),
            "{case}: listed invalid"
        );
        assert!(get_effects(&mut w, c).is_empty(), "{case}: GetEffects");
        assert!(!has_effects(&mut w, c), "{case}: GetHasEffects");
        assert_eq!(flags(&mut w, Some(&SHOWN), c), 0, "{case}: GetEffectsFlags");
    }
    // The same effect valid is given: GetHasEffects asked of any ability (-1), and not of another.
    let (mut w, c) = holder("keeper");
    w.get_mut(c).unwrap().effects.push(EffectData {
        flags: 4,
        ability: 3,
        ..fx(1, BARE, DURATION_PERMANENT)
    });
    assert_eq!(get_effects(&mut w, c).len(), 1, "valid: GetEffects");
    assert_eq!(
        call(&mut w, c, GET_HAS_EFFECTS, &[O(c), I(0), I(-1)]),
        [I(1)],
        "valid: any ability"
    );
    assert_eq!(
        call(&mut w, c, GET_HAS_EFFECTS, &[O(c), I(0), I(4)]),
        [I(0)],
        "valid: another ability"
    );
    assert_eq!(flags(&mut w, None, c), 4, "valid: its flags");
}

/// If an effect is listed invalid, then the holder's next update shall drop it, and no script shall hear of it.
/// [`AgeEffect` 0x007A0B10 answering 1 at its head for an invalid effect]
#[test]
fn an_invalid_effect_leaves_at_the_holders_next_update_unheard() {
    for (case, refuse) in refusals() {
        let (mut w, c) = holder("keeper");
        refuse(&mut w, c);
        assert!(!w.get(c).unwrap().effects.is_empty(), "{case}: listed until the update");
        assert!(update(&mut w, Some(&SHOWN), c).is_empty(), "{case}: no REMOVE_EFFECT");
        assert!(w.get(c).unwrap().effects.is_empty(), "{case}: dropped");
    }
    // A holder whose update is held (a conversation's freeze) keeps it until it updates.
    let mut w = World::default();
    let keeper = scripted_creature(&mut w, "keeper");
    let rejecter = scripted_creature(&mut w, "rejecter");
    apply_by(&mut w, keeper, rejecter, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    w.frozen.insert(rejecter);
    assert!(expire(&mut w).is_empty());
    assert_eq!(w.get(rejecter).unwrap().effects.len(), 1, "a frozen holder keeps it");
    w.frozen.remove(&rejecter);
    assert!(expire(&mut w).is_empty(), "no REMOVE_EFFECT");
    assert!(
        w.get(rejecter).unwrap().effects.is_empty(),
        "dropped at its first update after"
    );
}

/// When a script applies an effect on an object, the effect commands shall immediately list it on a creature,
/// placeable or area of effect, and on no other object. [ApplyEffectOnObject 0x0065CA20: 0x0065CAFB-0x0065CB07]
#[test]
fn an_effect_on_an_object_is_listed_on_a_creature_placeable_or_area_of_effect() {
    let mut w = World::default();
    let keeper = scripted_creature(&mut w, "keeper");
    let bare = scripted_creature(&mut w, "");
    let module = w.module();
    let chest = w.add(ObjectType::Placeable, "p", "", module, Vec3::ZERO);
    let sword = w.add(ObjectType::Item, "i", "", module, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "wp", "", module, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "", module, Vec3::ZERO);
    // (case, the target, listed)
    let cases = [
        ("a creature with no script, nothing run", bare, true),
        ("a placeable", chest, true),
        ("an area of effect", aoe, true),
        ("an item", sword, false),
        ("the module", module, false),
        ("a waypoint", wp, false),
    ];
    for (case, target, listed_on) in cases {
        let log = apply_by(&mut w, keeper, target, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        assert!(log.is_empty(), "{case}: {log:?}");
        assert_eq!(w.get(target).unwrap().effects.len(), usize::from(listed_on), "{case}");
    }
}

/// When a script applies an effect at a location, the effect commands shall immediately list it on the location's area,
/// created by the creator given or by the area. [ApplyEffectAtLocation 0x0065C830: vector 1 the location's orientation
/// vector, 0x0065C9AF; the row: a creator in another area lists it nowhere]
#[test]
fn an_effect_at_a_location_is_listed_on_its_area() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
    let e = call(&mut w, c, EFFECT, &[I(BARE)]).remove(0);
    let at = |w: &mut World| {
        let l = crate::game::commands::Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 90.0,
            orientation: None,
        };
        Functions::new(w).keep_location(l)
    };
    let l = at(&mut w);
    call(
        &mut w,
        c,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(3), e.clone(), l, F(0.0), O(far), I(0)],
    );
    assert!(effect_on(&w, area).is_empty(), "a creator in another area: dropped");
    let l = at(&mut w);
    call(
        &mut w,
        c,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(3), e, l, F(0.0), O(OBJECT_INVALID), I(4)],
    );
    let on = effect_on(&w, area);
    assert_eq!(
        (on[0].creator, on[0].ability),
        (area, 4),
        "no creator: the area is the creator"
    );
    assert_eq!(
        on[0].script.vectors[0],
        Vec3::new(1.0, 2.0, 3.0),
        "vector 0 the position"
    );
    // A facing of 90's orientation vector is (-1, 0, 0).
    let v = on[0].script.vectors[1];
    assert!(
        (v.x + 1.0).abs() < 1e-5 && v.y.abs() < 1e-5 && v.z == 0.0,
        "vector 1 the orientation: {v:?}"
    );
}

/// When a script applies ApplyEffectVisualEffect, the effect commands shall immediately list on the object, an area
/// excepted, a type-4 effect of the duration type's low byte showing its row. [`ScriptCommand::EFFECTVISUALEFFECT`
/// 0x0065D300: no `Prepare`, no death test, the row in script int 0 and engine int 2; `AddEffect` 0x007A1A20]
#[test]
fn a_visual_effect_is_listed_on_any_object_but_an_area() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "wp", "", area, Vec3::new(4.0, 5.0, 0.0));
    call(
        &mut w,
        c,
        APPLY_EFFECT_VISUAL_EFFECT,
        &[O(c), O(wp), I(77), I(258), F(3.0), I(9)],
    );
    let on = effect_on(&w, wp);
    assert_eq!(
        (on[0].kind, on[0].duration_type, on[0].script.ints.as_slice()),
        (TYPE_VISUAL_EFFECT, DURATION_TEMPORARY, &[77][..]),
        "a waypoint: 258's low byte"
    );
    assert_eq!(
        (on[0].script.objects.as_slice(), on[0].engine.ints.get(2)),
        (&[wp][..], Some(&77))
    );
    call(
        &mut w,
        c,
        APPLY_EFFECT_VISUAL_EFFECT,
        &[O(c), O(area), I(77), I(3), F(0.0), I(0)],
    );
    assert!(effect_on(&w, area).is_empty(), "not on an area");
    w.get_mut(c)
        .unwrap()
        .effects
        .push(held(TYPE_DEATH, DURATION_DEATH, 0, c, 99));
    call(
        &mut w,
        c,
        APPLY_EFFECT_VISUAL_EFFECT,
        &[O(c), O(c), I(77), I(DURATION_INNATE), F(0.0), I(0)],
    );
    let on = effect_on(&w, c);
    assert_eq!(on.len(), 2, "an innate one under a death is listed all the same");
    assert_eq!((on[1].kind, on[1].duration_type), (TYPE_VISUAL_EFFECT, DURATION_INNATE));
}

/// When a script applies an effect, the effect commands shall immediately keep a duration type of 1 to 4 or 6 and
/// store any other as permanent (3), a temporary one alone keeping its seconds as milliseconds.
/// [`CGameEffect::Prepare` 0x0065C760: 0x0065C767 to 0x0065C783, 0x0065C78F]
#[test]
fn an_applied_effects_duration_type_is_prepared() {
    // (case, the duration type given, the stored duration type and duration)
    let cases = [
        ("0 is made permanent", 0, (DURATION_PERMANENT, 0)),
        ("instant is kept", DURATION_INSTANT, (DURATION_INSTANT, 0)),
        (
            "temporary is kept with its seconds",
            DURATION_TEMPORARY,
            (DURATION_TEMPORARY, 9000),
        ),
        (
            "permanent is kept, its seconds not",
            DURATION_PERMANENT,
            (DURATION_PERMANENT, 0),
        ),
        ("4 is kept", DURATION_4, (DURATION_4, 0)),
        ("innate is made permanent", DURATION_INNATE, (DURATION_PERMANENT, 0)),
        ("death is kept", DURATION_DEATH, (DURATION_DEATH, 0)),
        ("7 is made permanent", 7, (DURATION_PERMANENT, 0)),
    ];
    for (case, given, stored) in cases {
        let (mut w, c) = holder("");
        apply_kind(&mut w, None, c, TYPE_DAMAGE, given, 9.0);
        let e = &w.get(c).unwrap().effects[0];
        assert_eq!((e.duration_type, e.duration_ms), stored, "{case}");
    }
}

/// When a script applies an effect on the party, the effect commands shall immediately list it, one id, on each
/// active member, the creator left out when asked. [ApplyEffectOnParty 0x00672200]
#[test]
fn an_effect_on_the_party_is_listed_on_each_active_member() {
    let mut w = World::default();
    let hero = w.hero();
    let a = w.add(ObjectType::Creature, "a", "", w.module(), Vec3::ZERO);
    let pooled = w.add(ObjectType::Creature, "p", "", w.module(), Vec3::ZERO);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(1)]);
    call(&mut w, hero, SET_FOLLOWER_STATE, &[O(pooled), I(2)]);
    let e = call(&mut w, hero, EFFECT, &[I(BARE)]).remove(0);
    call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(0), e.clone(), F(9.0), O(hero), I(7), I(1)],
    );
    assert!(effect_on(&w, hero).is_empty(), "the creator left out");
    assert!(effect_on(&w, pooled).is_empty(), "a member not active");
    let on = effect_on(&w, a);
    assert_eq!(
        (on[0].duration_type, on[0].duration_ms, on[0].ability),
        (3, 0, 7),
        "prepared"
    );
    call(
        &mut w,
        hero,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(2), e, F(9.0), O(hero), I(7), I(0)],
    );
    let (h, a2) = (effect_on(&w, hero), effect_on(&w, a));
    assert_eq!(
        (h[0].id, a2[1].id, h[0].duration_ms),
        (a2[0].id, h[0].id, 9000),
        "not left out: one id"
    );
    // A creator outside the party.
    let mut w = World::default();
    let hero = w.hero();
    let c = w.add(ObjectType::Creature, "c", "c", w.module(), Vec3::ZERO);
    let e = call(&mut w, c, EFFECT, &[I(BARE)]).remove(0);
    call(
        &mut w,
        c,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(3), e, F(0.0), O(c), I(0), I(0)],
    );
    let on = &w.get(hero).unwrap().effects;
    assert_eq!(
        (on.len(), on[0].kind, on[0].creator, on[0].id),
        (1, BARE, c, 1),
        "the hero, by a stranger"
    );
    assert!(effect_on(&w, c).is_empty(), "the stranger is no member");
}

/// When a script applies EffectModifyProperty, the effect commands shall immediately add each pair's amount to the
/// property's modifier, all attributes' for -1000, and its removal shall take it off. [EffectModifyProperty,
/// ApplyEffectModifyProperty, RemoveEffectModifyProperty]
#[test]
fn a_modify_property_effect_moves_the_properties_modifier_until_it_is_removed() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    world.get_mut(c).unwrap().properties.store(5, VALUE_BASE, 10.0);
    // e = EffectModifyProperty(5, 2.0, -1000, 1.5, 0, 0.0); ApplyEffectModifyProperty(e).
    let stack = run(
        &mut world,
        c,
        vec![
            Op::Const(F(0.0)),
            Op::Const(I(0)),
            Op::Const(F(1.5)),
            Op::Const(I(ALL_ATTRIBUTES)),
            Op::Const(F(2.0)),
            Op::Const(I(5)),
            Op::Action {
                command: EFFECT_MODIFY_PROPERTY,
                args: 6,
            },
            Op::CpTopSp { offset: -4, size: 4 },
            Op::Action {
                command: APPLY_EFFECT_MODIFY_PROPERTY,
                args: 1,
            },
            Op::Retn,
        ],
    );
    assert_eq!(
        data_of(&world, &stack[0]).script.ints,
        [5],
        "the constructor keeps -1000 out: it is above 0 for none"
    );
    let o = world.get(c).unwrap();
    let total = crate::game::combat::property(o, 5, VALUE_TOTAL);
    assert_eq!(
        (o.properties.value(5, VALUE_MODIFIER), total),
        (2.0, 12.0),
        "one property"
    );
    let mut all = data_of(&world, &stack[0]);
    all.script.ints.push(ALL_ATTRIBUTES);
    all.script.floats.push(1.5);
    let all = Value::Engine(Engine {
        kind: EFFECT_KIND,
        id: world.keep(EngineData::Effect(all)),
    });
    let one = |command: u16, e: Value| vec![Op::Const(e), Op::Action { command, args: 1 }, Op::Retn];
    run(&mut world, c, one(APPLY_EFFECT_MODIFY_PROPERTY, all.clone()));
    let p = &world.get(c).unwrap().properties;
    assert_eq!(
        (
            p.value(5, VALUE_MODIFIER),
            p.value(1, VALUE_MODIFIER),
            p.value(6, VALUE_MODIFIER)
        ),
        (5.5, 1.5, 1.5),
        "all attributes"
    );
    run(&mut world, c, one(REMOVE_EFFECT_MODIFY_PROPERTY, all));
    run(&mut world, c, one(REMOVE_EFFECT_MODIFY_PROPERTY, stack[0].clone()));
    let o = world.get(c).unwrap();
    assert_eq!(
        (
            o.properties.value(5, VALUE_MODIFIER),
            crate::game::combat::property(o, 5, VALUE_TOTAL),
            o.properties.value(1, VALUE_MODIFIER)
        ),
        (0.0, 10.0, 0.0),
        "both removed: back where they were"
    );
}

/// When an effect of type 1 is applied and removed, the effects holder shall list it valid and take it off, making no
/// visual and queuing no command. [`InitHandlerTables` 0x007A1820: `ReturnZero` 0x007A185D, `ReturnTrue` 0x007A1867]
#[test]
fn a_type_1_effect_is_held_and_removed_with_nothing_done() {
    let mut w = World::default();
    let c = scripted_creature(&mut w, "keeper");
    w.visuals.forget_shown();
    hold_logged(&mut w, c, held(TYPE_ONE, DURATION_PERMANENT, 0, c, 1), None);
    let o = w.get(c).unwrap();
    assert!(!o.effects[0].invalid, "listed valid");
    assert!(o.current.is_none() && o.commands.is_empty(), "no command");
    assert!(w.visuals.shown().is_empty(), "no visual");
    logged(&mut w, |f| f.remove_effect(c, 1));
    assert!(effect_on(&w, c).is_empty(), "removed");
    assert!(w.visuals.stops().is_empty(), "no visual to stop");
}

// The camera's follow.

/// When an effect of a type whose effects.gda row sets CameraFollow is applied, the effects holder shall immediately
/// append its holder to the explore camera's follow list, once for each such effect. [`ApplyEffect` 0x007A0E30:
/// 0x007A0EB8, `SetObjectFollowed(id, true)` at 0x007A0ED7, before the handlers; `SetObjectFollowed` 0x007EED00]
#[test]
fn a_camera_follow_types_holder_is_appended_to_the_follow_list() {
    const FOLLOWED: Tables = Tables {
        ints: &[(136, "CameraFollow", SCRIPTED, 1), (136, "CameraFollow", TYPE_ALPHA, 1)],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert!(w.interface.camera_followed.is_empty(), "a type without the column");
    assert!(
        w.get(c)
            .unwrap()
            .effects
            .iter()
            .all(|e| e.engine.flags.get(3) != Some(&1)),
        "its flag 3 clear"
    );
    apply_kind(&mut w, Some(&FOLLOWED), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface.camera_followed, [c], "a scripted type");
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_ALPHA, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface.camera_followed, [c], "a type with an engine handler");
    let mut w = World::default();
    let c = scripted_creature(&mut w, "keeper");
    let other = scripted_creature(&mut w, "keeper");
    w.interface.camera_followed.push(other);
    hold_logged(&mut w, c, held(1014, DURATION_PERMANENT, 0, c, 1), Some(&FOLLOW_ROWS));
    assert_eq!(w.interface.camera_followed, [other, c], "after those listed");
    hold_logged(&mut w, c, held(1014, DURATION_PERMANENT, 0, c, 2), Some(&FOLLOW_ROWS));
    assert_eq!(
        w.interface.camera_followed,
        [other, c, c],
        "an id followed twice is listed twice"
    );
    hold_logged(&mut w, c, held(1014, DURATION_PERMANENT, 0, c, 3), None);
    assert_eq!(w.interface.camera_followed.len(), 3, "no table: no follow");
}

/// How a case of [`an_effect_with_flag_3_takes_its_holder_off_the_follow_list_at_its_removal`] removes the effect.
type Remove = fn(&mut World, u32);
/// A follow list of a case, from the holder and two other creatures.
type Followed = fn(u32, u32, u32) -> Vec<u32>;

/// When an effect that put its holder on the follow list is removed, kept or ended, the effects holder shall
/// immediately take every copy of the holder off the list, the others kept in order. [`RemoveEffect` 0x007A08E0:
/// flag 3 at 0x007A0928; `ListRemoveValue` 0x00745230 at 0x007EED1C]
#[test]
fn an_effect_with_flag_3_takes_its_holder_off_the_follow_list_at_its_removal() {
    let by_id: Remove = |w, c| Functions::new(w).remove_effect(c, 1);
    let by_script: Remove = |w, c| {
        remove_kind(w, c, TYPE_DAMAGE);
    };
    let kept: Remove = |w, c| Functions::new(w).remove_all_effects_keep(c);
    let any: Remove = |w, c| Functions::new(w).remove_effects_where(c, |_| true);
    // (case, the follow list before, how the effect is removed, the list after)
    let cases: [(&str, Followed, Remove, Followed); 6] = [
        ("removed by a script", |c, _, _| vec![c], by_script, |_, _, _| vec![]),
        (
            "every copy goes, the others stay in order",
            |c, a, b| vec![a, c, b, c],
            by_id,
            |_, a, b| vec![a, b],
        ),
        ("a list without it is left", |_, a, _| vec![a], by_id, |_, a, _| vec![a]),
        ("an empty list is left", |_, _, _| vec![], by_id, |_, _, _| vec![]),
        ("removed and kept", |c, _, _| vec![c], kept, |_, _, _| vec![]),
        ("removed by a rule's pick", |c, _, _| vec![c], any, |_, _, _| vec![]),
    ];
    for (case, before, remove, after) in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (a, b) = (
            creature(&mut w, area, 0, Vec3::ZERO),
            creature(&mut w, area, 0, Vec3::ZERO),
        );
        apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        w.get_mut(c).unwrap().effects[0].engine.flags = vec![0, 0, 0, 1];
        w.interface.camera_followed = before(c, a, b);
        remove(&mut w, c);
        assert_eq!(w.interface.camera_followed, after(c, a, b), "{case}");
    }
}

// The totals.

/// When an upkeep effect (1016) is applied or removed, the effects holder shall immediately give the creature the sum
/// of its listed upkeep effects' script float 0, ended ones counted. [the apply's sum 0x007A1114..0x007A11C9,
/// 0x007A119C; the removal's in `RemoveEffect` 0x007A08E0, its loop 0x007A09B2 asking no validity]
#[test]
fn upkeep_effects_give_the_creature_the_sum_of_their_cost() {
    let upkeep = |w: &mut World, c: u32, cost: f32| {
        let e = made(w, None, c, TYPE_UPKEEP);
        let e = set(w, c, SET_EFFECT_FLOAT, e, 0, Value::Float(cost));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    let cost = |w: &World| w.get(c).unwrap().creature.ability_upkeep_cost;
    upkeep(&mut w, c, -20.0);
    assert_eq!(cost(&w), -20.0, "the first costs its own");
    upkeep(&mut w, c, -30.0);
    assert_eq!(cost(&w), -50.0, "a second adds its own");
    apply_kind(&mut w, None, c, 1014, DURATION_PERMANENT, 0.0);
    assert_eq!(cost(&w), -50.0, "another type changes nothing");
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(cost(&w), -30.0, "the removed one's left out");
    let second = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, second);
    assert_eq!(
        cost(&w),
        -20.0,
        "the last removed: the first, ended but listed until the update, still costs"
    );

    let with_cost = |c: u32, id: i32, cost: f32| EffectData {
        script: crate::game::effects::Arguments {
            floats: vec![cost],
            ..Default::default()
        },
        ..held(TYPE_UPKEEP, DURATION_PERMANENT, 0, c, id)
    };
    let mut w = World::default();
    let rejecter = scripted_creature(&mut w, "rejecter");
    w.get_mut(rejecter).unwrap().effects.push(with_cost(rejecter, 2, -30.0));
    hold_logged(&mut w, rejecter, with_cost(rejecter, 1, -20.0), None);
    let o = w.get(rejecter).unwrap();
    assert!(o.effects.iter().find(|e| e.id == 1).unwrap().invalid);
    assert_eq!(
        o.creature.ability_upkeep_cost, -50.0,
        "one its script refused is counted"
    );
    let quiet = scripted_creature(&mut w, "keeper");
    w.get_mut(quiet).unwrap().effects.push(with_cost(quiet, 3, -20.0));
    apply_all_logged(&mut w, quiet, Notify::Quiet);
    assert_eq!(
        w.get(quiet).unwrap().creature.ability_upkeep_cost,
        -20.0,
        "applied again, counted once"
    );

    // A sync upkeep effect refused under a stronger top effect never reaches the sum (0x007A1103).
    let c = scripted_creature(&mut w, "keeper");
    w.get_mut(c).unwrap().effects.push(EffectData {
        priority: 50,
        animation: 1,
        ..held(1014, DURATION_PERMANENT, 0, c, 1)
    });
    w.get_mut(c).unwrap().creature.ability_upkeep_cost = 7.0;
    let e = EffectData {
        priority: 10,
        animation: 5,
        ability: 90133,
        ..with_cost(c, 2, -20.0)
    };
    let log = hold_logged(&mut w, c, e, Some(&SYNC_ROWS));
    assert!(log.iter().all(|l| l != APPLY_EFFECT), "{log:?}");
    let o = w.get(c).unwrap();
    assert!(o.effects.iter().find(|e| e.id == 2).unwrap().invalid);
    assert_eq!(o.creature.ability_upkeep_cost, 7.0, "a sync refusal leaves the cost");
}

/// When a movement rate effect (9 or 11) is applied or removed, the effects holder shall immediately give the
/// creature's speed the product of its valid ones' engine float 1. [`GetEffectFloatProduct` 0x0079F910,
/// `ApplyMovementRate` 0x007A0610, `RemoveMovementRate` 0x007A0690; `MovementController::GetSpeed` 0x00A63120]
#[test]
fn movement_rate_effects_multiply_the_creatures_speed() {
    let factor = |w: &mut World, c: u32, kind: i32, by: f32| {
        let e = made(w, None, c, kind);
        let e = set(w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(by));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    let speed = |w: &World| w.get(c).unwrap().creature.speed_multiplier;
    factor(&mut w, c, TYPE_MOVEMENT_RATE, 1.5);
    assert_eq!(speed(&w), Some(1.5));
    factor(&mut w, c, TYPE_MOVEMENT_RATE_DEBUFF, 0.5);
    assert_eq!(speed(&w), Some(0.75), "both types in one product");
    remove_kind(&mut w, c, TYPE_MOVEMENT_RATE);
    assert_eq!(speed(&w), Some(0.5), "without the removed one");
    remove_kind(&mut w, c, TYPE_MOVEMENT_RATE_DEBUFF);
    assert_eq!(speed(&w), Some(1.0));

    // What the creature's controller moves at: the table speed plus the catch-up, times the product (0x00A63195,
    // 0x00A6319D, 0x00A631A4).
    const RUN: f32 = 4.0;
    const CATCH_UP: f32 = 1.0;
    let mut w = World::default();
    let c = scripted_creature(&mut w, "");
    let rate = |kind: i32, id: i32, by: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, c, id);
        e.engine.floats = vec![0.0, by];
        e
    };
    let moves = |w: &World| crate::ai::movement::get_speed(w, c, RUN);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(moves(&w), RUN), "no effect: the table speed");
    Functions::new(&mut w).hold_effect(c, rate(TYPE_MOVEMENT_RATE, 1, 1.5));
    assert!(near(moves(&w), RUN * 1.5), "a haste: {}", moves(&w));
    Functions::new(&mut w).hold_effect(c, rate(TYPE_MOVEMENT_RATE_DEBUFF, 2, 0.5));
    assert!(near(moves(&w), RUN * 1.5 * 0.5), "a haste and a slow: {}", moves(&w));
    w.party_state.catch_up.insert(c, CATCH_UP);
    assert!(
        near(moves(&w), (RUN + CATCH_UP) * 1.5 * 0.5),
        "the catch-up before the product: {}",
        moves(&w)
    );
    w.party_state.catch_up.remove(&c);
    Functions::new(&mut w).remove_effect(c, 1);
    assert!(near(moves(&w), RUN * 0.5), "the haste removed: {}", moves(&w));
    Functions::new(&mut w).remove_effect(c, 2);
    assert!(near(moves(&w), RUN), "none left: {}", moves(&w));
}

/// When an alpha effect (10) is applied or removed, the effects holder shall immediately give the holder's fade the
/// product of its valid ones' engine float 1, a missing float reading 0. [`ApplyAlpha` 0x007A06F0, `RemoveAlpha`
/// 0x0079FA30, `GetEffectFloatProduct` 0x0079F910]
#[test]
fn alpha_effects_multiply_the_holders_fade() {
    let factor = |w: &mut World, c: u32, by: f32| {
        let e = made(w, None, c, TYPE_ALPHA);
        let e = set(w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(by));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    factor(&mut w, c, 0.5);
    factor(&mut w, c, 0.5);
    assert_eq!(w.get(c).unwrap().fade_scale, 0.25, "two in one product");
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(w.get(c).unwrap().fade_scale, 0.5, "without the removed one");
    remove_kind(&mut w, c, TYPE_ALPHA);
    assert_eq!(w.get(c).unwrap().fade_scale, 1.0, "none left");

    let alpha = |id: i32, floats: &[f32], invalid: bool| {
        let mut e = fx(id, TYPE_ALPHA, DURATION_PERMANENT);
        e.engine.floats = floats.to_vec();
        e.invalid = invalid;
        e
    };
    let other = |id: i32, kind: i32| {
        let mut e = fx(id, kind, DURATION_PERMANENT);
        e.engine.floats = vec![0.0, 0.25];
        e
    };
    let ended_and_others = vec![
        alpha(2, &[0.0, 0.25], true),
        other(3, TYPE_MOVEMENT_RATE),
        other(4, TYPE_MOVEMENT_RATE_DEBUFF),
    ];
    // (case, a placeable, the effects listed, the alpha handed, the fade after)
    let cases = [
        (
            "ended alphas and other types add nothing",
            false,
            ended_and_others,
            alpha(1, &[0.0, 0.5], false),
            0.5,
        ),
        (
            "one with no engine floats fades out",
            false,
            vec![alpha(1, &[0.0, 0.5], false)],
            alpha(2, &[], false),
            0.0,
        ),
        (
            "engine float 0 alone is no factor",
            false,
            vec![alpha(1, &[0.0, 0.5], false)],
            alpha(2, &[0.5], false),
            0.0,
        ),
        (
            "a placeable fades as a creature does",
            true,
            vec![],
            alpha(1, &[0.0, 0.5], false),
            0.5,
        ),
    ];
    for (case, placeable, held_effects, handed, fade) in cases {
        let (mut w, area) = world();
        let o = if placeable {
            let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
            w.get_mut(p).unwrap().active = true;
            p
        } else {
            creature(&mut w, area, 0, Vec3::ZERO)
        };
        w.get_mut(o).unwrap().effects = held_effects.into();
        Functions::new(&mut w).hold_effect(o, handed);
        assert_eq!(w.get(o).unwrap().fade_scale, fade, "{case}");
        assert_eq!(
            w.get(o).unwrap().creature.speed_multiplier,
            None,
            "{case}: the speed left alone"
        );
    }
}

/// If a movement rate effect's holder is not a creature, then the effects holder shall never change the holder's
/// speed or fade for it. [the holder's slot 0x58: `CCCreature::SetMovementSpeedMultiplier` 0x006A3700, the base's empty
/// slot 0x00455850 elsewhere; CALL EDX at 0x007A067A and 0x007A06E0]
#[test]
fn a_placeables_movement_rate_effects_change_nothing() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.get_mut(p).unwrap().active = true;
    let fade = w.get(p).unwrap().fade_scale;
    let rate = |id: i32, kind: i32, by: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, p, id);
        e.engine.floats = vec![0.0, by];
        e
    };
    // (case, the effect handed)
    let cases = [
        ("a haste", rate(1, TYPE_MOVEMENT_RATE, 1.5)),
        ("a slow", rate(2, TYPE_MOVEMENT_RATE_DEBUFF, 0.5)),
        ("a negative debuff", rate(3, TYPE_MOVEMENT_RATE_DEBUFF, -3.0)),
    ];
    for (case, e) in cases {
        Functions::new(&mut w).hold_effect(p, e);
        let o = w.get(p).unwrap();
        assert_eq!((o.creature.speed_multiplier, o.fade_scale), (None, fade), "{case}");
    }
    assert!(
        w.get(p).unwrap().effects.iter().all(|e| !e.invalid),
        "held all the same"
    );
    Functions::new(&mut w).remove_effect(p, 1);
    assert_eq!(w.get(p).unwrap().creature.speed_multiplier, None, "removed");
}

// The time.

/// When a holder's update brings a started temporary effect's elapsed time to its duration, the effects holder shall
/// immediately end it with REMOVE_EFFECT and drop it in that update. [`AgeEffect` 0x007A0B10, `CGameEffect::AddElapsed`
/// 0x0079F2A0, `EndEffect` 0x007A0A90, `RaiseRemoveEffect` 0x007A0840, the answer 1 at 0x007A0BF6]
#[test]
fn a_temporary_effect_ends_at_the_update_that_reaches_its_duration() {
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    let id = w.get(c).unwrap().effects[0].id.to_string();
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty(), "short of its duration");
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    w.now = 15.0;
    // REMOVE_EFFECT with the effect as its effect; GetHasEffects passes over it: it is invalid already.
    assert_eq!(
        update(&mut w, None, c),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert!(w.get(c).unwrap().effects.is_empty(), "gone when that update returns");

    const S: i32 = 1000;
    const T: i32 = DURATION_TEMPORARY;
    // (case, duration type, duration, elapsed before, the timer's step, elapsed after; none for one ended and gone)
    let cases = [
        (
            "a permanent effect counts no time",
            DURATION_PERMANENT,
            0,
            0,
            5 * S,
            Some(0),
        ),
        ("an innate effect counts no time", DURATION_INNATE, 0, 0, 5 * S, Some(0)),
        ("a temporary effect is given the step", T, 10 * S, 0, 4 * S, Some(4 * S)),
        ("the step adds to the time before", T, 10 * S, 5 * S, 4 * S, Some(9 * S)),
        (
            "a millisecond short it stays",
            T,
            10 * S,
            5 * S,
            5 * S - 1,
            Some(10 * S - 1),
        ),
        ("the step that reaches it ends it", T, 10 * S, 5 * S, 5 * S, None),
        ("a step past it ends it", T, 10 * S, 5 * S, 60 * S, None),
        ("no duration ends at the first update", T, 0, 0, 0, None),
        ("a save's elapsed past it ends at once", T, 10 * S, 25 * S, 0, None),
    ];
    for (case, duration_type, duration_ms, elapsed_ms, step_ms, after) in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        update(&mut w, None, c);
        w.get_mut(c).unwrap().effects = vec![EffectData {
            duration_ms,
            elapsed_ms,
            creator: c,
            ..fx(1, TYPE_DAMAGE, duration_type)
        }]
        .into();
        w.now += f64::from(step_ms) / f64::from(crate::ai::ai_slice::MS_PER_SECOND);
        update(&mut w, None, c);
        let left: Vec<i32> = w
            .get(c)
            .unwrap()
            .effects
            .with_invalid()
            .iter()
            .map(|e| e.elapsed_ms)
            .collect();
        assert_eq!(left, after.into_iter().collect::<Vec<i32>>(), "{case}");
    }
}

/// When a holder's update adds its step to a temporary effect, the effect bar shall immediately be given the effect's
/// duration less its elapsed time as the time left. [`CGameEffect::AddElapsed` 0x0079F2A0, ADD at 0x0079F2A7]
#[test]
fn the_time_left_the_effect_bar_shows_is_the_duration_less_the_elapsed_time() {
    let mut w = World::default();
    let c = timed_holder(&mut w);
    w.now = 1.0;
    expire(&mut w);
    let effects = &w.get(c).unwrap().effects;
    let icons = crate::gui::views::effect_icons(effects, |_| false);
    assert_eq!(icons[0].remaining_ms, 3000, "4 s less 1 s");
    assert!((icons[0].remaining_percent - 0.75).abs() < 1e-6);
}

/// When a holder updates, the effects holder shall add to each started temporary effect the holder's own timer step,
/// which counts no time before its first update, while inactive, or while frozen. [`AgeEffect`
/// 0x007A0B10; `ObjectTimer::Update` 0x006FA1D0, 0x006FA211; `CCObject::SetActive` 0x00698CD0, 0x00698E17]
#[test]
fn an_effect_counts_its_holders_own_time() {
    // A creature made inactive for ten seconds of the world's clock.
    let (mut w, c) = holder("keeper");
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.set_active(c, false);
    assert!(requested(&mut w, None).is_empty());
    w.now = 10.0;
    w.set_active(c, true);
    assert!(requested(&mut w, None).is_empty());
    assert!(
        update(&mut w, None, c).is_empty(),
        "inactive: the world's ten seconds are not the holder's"
    );
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    w.now = 15.0;
    assert_eq!(update(&mut w, None, c)[0], REMOVE_EFFECT_EVENT, "its own five seconds");

    // A placeable, whose own update takes its timer's step before its effects (`CCPlaceable::Update` 0x0074DA40).
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    w.get_mut(p).unwrap().active = true;
    w.get_mut(p).unwrap().script = "keeper".into();
    update(&mut w, None, p);
    apply_kind(&mut w, None, p, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.set_active(p, false);
    assert!(requested(&mut w, None).is_empty());
    w.now = 10.0;
    assert!(
        update(&mut w, None, p).is_empty(),
        "an inactive placeable has no update"
    );
    w.set_active(p, true);
    assert!(requested(&mut w, None).is_empty());
    assert!(update(&mut w, None, p).is_empty(), "inactive: not the placeable's time");
    w.now = 14.9;
    assert!(update(&mut w, None, p).is_empty());
    w.now = 15.0;
    assert_eq!(
        update(&mut w, None, p)[0],
        REMOVE_EFFECT_EVENT,
        "the placeable's own five seconds"
    );

    // The holder's first update only sets its timer.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().effects = vec![fx(1, TYPE_DAMAGE, DURATION_TEMPORARY)].into();
    w.now = 60.0;
    update(&mut w, None, c);
    assert_eq!(
        w.get(c).unwrap().effects.with_invalid()[0].elapsed_ms,
        0,
        "the first update"
    );

    // A conversation's participant, whose update returns before its timer is read; then the creature inactive.
    let mut w = World::default();
    let c = scripted_creature(&mut w, "");
    w.set_dead_for_test(c, false);
    expire(&mut w);
    w.get_mut(c).unwrap().effects.push(fx(1, BARE, DURATION_TEMPORARY));
    w.now = 2.0;
    w.frozen.insert(c);
    expire(&mut w);
    assert_eq!(
        w.get(c).unwrap().effects.len(),
        1,
        "frozen: a participant's effect waits"
    );
    w.frozen.clear();
    expire(&mut w);
    assert!(
        w.get(c).unwrap().effects.is_empty(),
        "and ends at its first update after"
    );
    let long = EffectData {
        duration_ms: 3000,
        ..fx(2, BARE, DURATION_TEMPORARY)
    };
    w.get_mut(c).unwrap().effects.push(long);
    w.set_active(c, false);
    w.now = 7.0;
    w.set_active(c, true);
    expire(&mut w);
    let effects = &w.get(c).unwrap().effects;
    assert_eq!(
        (effects.len(), effects[0].elapsed_ms),
        (1, 0),
        "the five inactive seconds are in no step"
    );
}

/// After an instant effect is applied, the effects holder shall keep it listed and valid until the holder's next
/// update and drop it there with no REMOVE_EFFECT. [`AgeEffect` 0x007A0B10: started, then the answer 1 for duration
/// type 1 at 0x007A0C0B]
#[test]
fn an_instant_effect_lives_until_its_holders_next_update() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(log[0], APPLY_EFFECT);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    assert_eq!(get_effects(&mut w, c).len(), 1, "valid: a script is given it");
    assert!(update(&mut w, None, c).is_empty(), "no REMOVE_EFFECT");
    assert!(w.get(c).unwrap().effects.is_empty(), "dropped at that update");
}

/// A creature that has had its first update.
fn updated_creature() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    update(&mut w, None, c);
    (w, c)
}

/// Whether the holder's effect `id` is started and the time it has elapsed; none once it is off the list.
fn started_and_elapsed(w: &World, holder: u32, id: i32) -> Option<(bool, i32)> {
    let listed = w.get(holder).unwrap().effects.with_invalid();
    listed.iter().find(|e| e.id == id).map(|e| (e.started, e.elapsed_ms))
}

/// The holder's update `seconds` after the last, with `data` at hand.
fn update_after(w: &mut World, c: u32, seconds: f64, data: Option<&dyn Data>) {
    w.now += seconds;
    update(w, data, c);
}

/// While an effect's visual is made and not begun, the effects holder shall neither start the effect nor count its
/// time, nor drop it if it is instant. [`AgeEffect` 0x007A0B10: the start put off at 0x007A0B55 while
/// `IsVisualUnstarted` 0x0079F330 answers true, the time added to a started effect at 0x007A0B7A, 0x007A0C0B]
#[test]
fn an_effect_whose_visual_has_not_begun_waits() {
    let (mut w, c) = updated_creature();
    let id = crate::game::effects::engine_adds::add_conjure_effect(&mut Functions::new(&mut w), c, 12, 7, 2000);
    update_after(&mut w, c, 5.0, None);
    assert_eq!(
        started_and_elapsed(&w, c, id),
        Some((false, 0)),
        "a conjure held: not started"
    );
    crate::game::effects::start_held_visual_effect(&mut w, c, id);
    update_after(&mut w, c, 0.5, None);
    assert_eq!(
        started_and_elapsed(&w, c, id),
        Some((true, 500)),
        "started by the first update after its visual"
    );
    update_after(&mut w, c, 1.5, None);
    assert_eq!(
        started_and_elapsed(&w, c, id),
        None,
        "ended at its duration, counted from its start"
    );

    let (mut w, c) = updated_creature();
    let mut held_ints = vec![0; crate::game::effects::HELD + 1];
    held_ints[crate::game::effects::HELD] = 1;
    let instant = EffectData {
        engine: crate::game::effects::Arguments {
            ints: held_ints,
            ..Default::default()
        },
        script: crate::game::effects::Arguments {
            ints: vec![12],
            ..Default::default()
        },
        creator: c,
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INSTANT)
    };
    Functions::new(&mut w).hold_effect(c, instant);
    update(&mut w, None, c);
    assert_eq!(
        started_and_elapsed(&w, c, 1),
        Some((false, 0)),
        "an instant one held is not dropped"
    );
    assert!(w.visuals.played_once().is_empty());
    crate::game::effects::start_held_visual_effect(&mut w, c, 1);
    assert_eq!(w.visuals.played_once().len(), 1, "played once from its start");
    update(&mut w, None, c);
    assert_eq!(started_and_elapsed(&w, c, 1), None, "started, so over at this update");
}

/// When a held visual is started, the effects holder shall immediately hand it to the host, once; at its apply it shall
/// hand nothing. [`GetVisualParams` 0x0079F540 handing engine int 5 to the creation; `StartHeldVisualCallback`
/// 0x0079F3B0]
#[test]
fn a_held_visual_is_handed_to_the_host_at_its_start() {
    let (mut w, c) = updated_creature();
    let id = crate::game::effects::engine_adds::add_conjure_effect(&mut Functions::new(&mut w), c, 12, 7, 2000);
    assert!(w.visuals.shown().is_empty(), "made unbegun: nothing to draw yet");
    crate::game::effects::start_held_visual_effect(&mut w, c, id);
    assert_eq!(w.visuals.shown(), [(c, id, 12)], "at its start");
    crate::game::effects::start_held_visual_effect(&mut w, c, id);
    assert_eq!(w.visuals.shown().len(), 1, "a visual begun is not begun again");
}

/// When a holder's first update after an instant visual effect's apply comes, the effects holder shall make the
/// effect temporary for its visual's impact and duration clips, counted from that update. [`FitDurationToVisual`
/// 0x0079FA70, called by `AgeEffect` at 0x007A0B6C; the duration type read after the fit at 0x007A0B75, 0x007A0BFC]
#[test]
fn an_instant_visual_effect_whose_visual_lasts_stays_for_its_clips() {
    /// The game's files, answering every visual's clips: an impact of 1 s and a duration clip of 4 s.
    struct Files;
    impl Data for Files {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn visual_clip_seconds(&self, _: i32) -> Option<crate::game::effects::visuals::Clips> {
            Some(crate::game::effects::visuals::Clips::new([0.0, 1.0, 4.0, 0.0]))
        }
    }
    let (mut w, c) = updated_creature();
    let e = EffectData {
        script: crate::game::effects::Arguments {
            ints: vec![12],
            ..Default::default()
        },
        creator: c,
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INSTANT)
    };
    Functions::new(&mut w).hold_effect(c, e);
    update_after(&mut w, c, 0.5, Some(&Files));
    assert_eq!(
        started_and_elapsed(&w, c, 1),
        Some((true, 500)),
        "fitted and started, given that update's step"
    );
    let listed = &w.get(c).unwrap().effects.with_invalid()[0];
    assert_eq!(
        (listed.duration_type, listed.duration_ms),
        (DURATION_TEMPORARY, 5000),
        "the two clips"
    );
    update_after(&mut w, c, 4.0, Some(&Files));
    assert_eq!(started_and_elapsed(&w, c, 1), Some((true, 4500)), "still held at 4.5 s");
    update_after(&mut w, c, 1.0, Some(&Files));
    assert_eq!(
        started_and_elapsed(&w, c, 1),
        None,
        "ended once its visual's clips are over"
    );
}

// Removal: the manager's walk.

/// When a rule removes an effect by its id, the effects manager shall immediately end the valid effect of that id,
/// duration types 4, 5 and 6 spared, leaving it listed invalid. [`RemoveMatchingEffects` 0x007A0C90 with `IdIs`
/// 0x006517B0; `EndEffect` 0x007A0A90: 0x007A0A9D]
#[test]
fn a_removal_by_id_ends_the_valid_effect_of_that_id() {
    const ASKED: i32 = 1;
    const OTHER: i32 = 2;
    let ended_already = EffectData {
        invalid: true,
        ..fx(ASKED, BARE, DURATION_PERMANENT)
    };
    let two = vec![fx(ASKED, BARE, DURATION_TEMPORARY), fx(OTHER, BARE, DURATION_PERMANENT)];
    // (case, the effects held, the list after as (id, valid), the script told of a removal)
    let mut cases = vec![
        (
            "the effect of the id is ended, the others left".to_string(),
            two,
            vec![(ASKED, false), (OTHER, true)],
            true,
        ),
        (
            "type 3 is the scripts' at its removal".to_string(),
            vec![fx(ASKED, 3, 3)],
            vec![(ASKED, false)],
            true,
        ),
        (
            "one ended already is not ended again".to_string(),
            vec![ended_already],
            vec![(ASKED, false)],
            false,
        ),
        (
            "an id not held changes nothing".to_string(),
            vec![fx(OTHER, BARE, 3)],
            vec![(OTHER, true)],
            false,
        ),
    ];
    for engine_type in [1, 2, 4, 6, 8, 9, 10, 11] {
        cases.push((
            format!("the engine's type {engine_type} is ended and tells no script"),
            vec![fx(ASKED, engine_type, DURATION_TEMPORARY)],
            vec![(ASKED, false)],
            false,
        ));
    }
    for (duration_type, what) in [
        (DURATION_EQUIPPED, "equipped"),
        (DURATION_INNATE, "innate"),
        (DURATION_DEATH, "death"),
    ] {
        cases.push((
            format!("an effect of the {what} duration type is spared"),
            vec![fx(ASKED, TYPE_VISUAL_EFFECT, duration_type)],
            vec![(ASKED, true)],
            false,
        ));
    }
    for (name, held_effects, after, told) in cases {
        let (mut w, c) = holder("keeper");
        w.get_mut(c).unwrap().effects = held_effects.into();
        let log = logged(&mut w, |f| remove_effect_by_id(f, c, ASKED));
        assert_eq!(ids_valid(&w, c), after, "{name}");
        let expected: &[&str] = if told { &[REMOVE_EFFECT_EVENT] } else { &[] };
        assert_eq!(events(&log), expected, "{name}: the script");
    }
}

/// When a script removes an effect by a handle whose duration type is innate or death, the effect commands shall
/// immediately end nothing. [RemoveEffect 0x00674590]
#[test]
fn a_removal_by_an_innate_or_death_handle_ends_nothing() {
    let mut world = World::default();
    let keeper = scripted_creature(&mut world, "keeper");
    apply_by(&mut world, keeper, keeper, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    let id = world.get(keeper).unwrap().effects[0].id;
    for (case, duration_type) in [
        ("an innate handle", DURATION_INNATE),
        ("a death handle", DURATION_DEATH),
    ] {
        let handle = Value::Engine(Engine {
            kind: EFFECT_KIND,
            id: world.keep(EngineData::Effect(EffectData {
                id,
                duration_type,
                ..EffectData::default()
            })),
        });
        let log = run_with(
            &mut world,
            keeper,
            vec![
                Op::Const(handle),
                Op::Const(O(keeper)),
                Op::Action {
                    command: REMOVE_EFFECT,
                    args: 2,
                },
                Op::Retn,
            ],
        );
        assert!(log.is_empty(), "{case}: no REMOVE_EFFECT");
        assert_eq!(
            effect_on(&world, keeper).len(),
            1,
            "{case}: the listed permanent effect stands"
        );
    }
}

/// The filter of a row, built when the row runs.
type Filter = fn() -> EffectFilter<'static>;

/// When a rule removes the effects a filter picks, the effects manager shall immediately end each valid effect that
/// passes every test of the filter, sparing duration types 4, 5 and 6 unless asked. [`RemoveMatchingEffects`
/// 0x007A0C90, 0x007A0AF0; `MatchesAll` 0x00A64770; `TypeIs` 0x00651810, `IdIs` 0x006517B0, `DurationTypeIs`
/// 0x00695400]
#[test]
fn a_filtered_removal_ends_each_valid_effect_every_test_passes() {
    const T: i32 = DURATION_TEMPORARY;
    let id_2: Filter = || EffectFilter::default().require(Test::Id(2));
    let id_7: Filter = || EffectFilter::default().require(Test::Id(7));
    let type_1014: Filter = || EffectFilter::default().require(Test::Type(1014));
    let not_1014: Filter = || EffectFilter::default().exclude(Test::Type(1014));
    let temporary: Filter = || EffectFilter::default().require(Test::DurationType(T));
    let neither: Filter = || {
        EffectFilter::default()
            .exclude(Test::DurationType(DURATION_INSTANT))
            .exclude(Test::DurationType(DURATION_PERMANENT))
    };
    let all: Filter = EffectFilter::default;
    // (case, the effects held as (id, type, duration type), the filter, the protected asked, the ids ended)
    let cases: [(&str, &[(i32, i32, i32)], Filter, bool, &[i32]); 11] = [
        ("the id asked", &[(1, 1013, T), (2, 1013, T)], id_2, false, &[2]),
        (
            "an id one off is not it",
            &[(6, 1013, T), (8, 1013, T)],
            id_7,
            false,
            &[],
        ),
        ("a type that is the id asked is no id", &[(6, 7, T)], id_7, false, &[]),
        (
            "the type asked, not its neighbours",
            &[(1, 1013, T), (2, 1014, T), (3, 1015, T)],
            type_1014,
            false,
            &[2],
        ),
        (
            "an excluded type is spared",
            &[(1, 1013, T), (2, 1014, T)],
            not_1014,
            false,
            &[1],
        ),
        (
            "the duration type asked",
            &[(1, 1013, T), (2, 1013, 3)],
            temporary,
            false,
            &[1],
        ),
        (
            "excluded duration types are spared",
            &[(1, 1013, 1), (2, 1013, T), (3, 1013, 3)],
            neither,
            false,
            &[2],
        ),
        (
            "the protected are spared unless asked",
            &[(1, 1013, 4), (2, 1013, 5), (3, 1013, 6), (4, 1013, T)],
            all,
            false,
            &[4],
        ),
        (
            "asked, the protected are ended too",
            &[(1, 1013, 4), (2, 1013, 5), (3, 1013, 6)],
            all,
            true,
            &[1, 2, 3],
        ),
        (
            "asked, what the caller's filter refuses stays",
            &[(1, 1013, T), (2, 1013, T), (3, 1013, 4)],
            id_2,
            true,
            &[2],
        ),
        (
            "not asked, what the filter refuses stays",
            &[(1, 1013, T), (2, 1013, T), (3, 1013, 4)],
            id_2,
            false,
            &[2],
        ),
    ];
    for (case, held_effects, filter, include_protected, ended) in cases {
        let (mut w, c) = holder("");
        let list: Vec<EffectData> = held_effects.iter().map(|&(id, kind, dt)| fx(id, kind, dt)).collect();
        w.get_mut(c).unwrap().effects = list.into();
        Functions::new(&mut w).remove_matching_effects(c, filter(), include_protected);
        let after: Vec<(i32, bool)> = held_effects
            .iter()
            .map(|&(id, _, _)| (id, !ended.contains(&id)))
            .collect();
        assert_eq!(ids_valid(&w, c), after, "{case}");
    }
}

/// A creature holding an alpha effect (multiplier 0.5) of each validity given, ids from 1, its fade set as the alpha
/// handler left it, its effects marked unchanged.
fn alphas(valid: &[bool]) -> (World, u32) {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let o = w.get_mut(c).unwrap();
    o.effects = valid
        .iter()
        .zip(1..)
        .map(|(&valid, id)| {
            let mut e = fx(id, TYPE_ALPHA, DURATION_TEMPORARY);
            e.engine.floats = vec![0.0, 0.5];
            e.invalid = !valid;
            e
        })
        .collect::<Vec<_>>()
        .into();
    o.fade_scale = 0.5;
    o.creature.timers.effects_dirty = false;
    (w, c)
}

/// A case of the walk: the alphas' validity, the filter, the step at each match; then the list after as (id, valid),
/// the fade, and whether the holder was told its effects changed (none where the case does not ask it).
struct Walk(
    &'static str,
    &'static [bool],
    Filter,
    Callback,
    &'static [(i32, bool)],
    f32,
    Option<bool>,
);

/// When a rule walks the effects a filter picks, the effects manager shall immediately take off the list each one its
/// step is done with, ending it first if valid. [`ForEachMatchingEffect` 0x0079F5D0: 0x0079F630..0x0079F686, JZ
/// 0x0079F683, JNZ 0x0079F673, CALL 0x0079F67C, BL at 0x0079F681 and 0x0079F688, CALL 0x0079F694 (the holder told once
/// if any went); `RemoveEffectAndDrop` 0x007A0C20: 0x007A0C2F, 0x007A0C3B, 0x007A0C3D]
#[test]
fn the_walk_drops_each_match_its_step_is_done_with() {
    use Callback::{Apply, RemoveAndDrop, RemoveKeep};
    let all: Filter = EffectFilter::default;
    let not_2: Filter = || EffectFilter::default().exclude(Test::Id(2));
    let id_9: Filter = || EffectFilter::default().require(Test::Id(9));
    let ended: Filter = || EffectFilter::default().require(Test::Invalid(true));
    let valid: Filter = || EffectFilter::default().require(Test::Invalid(false));
    let cases = [
        Walk(
            "a valid one is ended and dropped",
            &[true],
            all,
            RemoveAndDrop,
            &[],
            1.0,
            Some(true),
        ),
        Walk(
            "an ended one is dropped, its handler not run again",
            &[false],
            all,
            RemoveAndDrop,
            &[],
            0.5,
            Some(true),
        ),
        Walk(
            "an ended and a valid one go",
            &[false, true],
            all,
            RemoveAndDrop,
            &[],
            1.0,
            Some(true),
        ),
        Walk(
            "one the filter refuses stays",
            &[true, true, true],
            not_2,
            RemoveAndDrop,
            &[(2, true)],
            0.5,
            Some(true),
        ),
        Walk(
            "a filter refusing all changes nothing",
            &[true, true],
            id_9,
            RemoveAndDrop,
            &[(1, true), (2, true)],
            0.5,
            Some(false),
        ),
        Walk(
            "no effects: nothing done",
            &[],
            all,
            RemoveAndDrop,
            &[],
            0.5,
            Some(false),
        ),
        Walk(
            "the invalid word set picks an ended one",
            &[false, true],
            ended,
            RemoveAndDrop,
            &[(2, true)],
            0.5,
            Some(true),
        ),
        Walk(
            "the invalid word clear picks a valid one",
            &[false, true],
            valid,
            RemoveAndDrop,
            &[(1, false)],
            1.0,
            Some(true),
        ),
        Walk(
            "an apply's step keeps it listed",
            &[true],
            all,
            Apply,
            &[(1, true)],
            0.5,
            None,
        ),
        Walk(
            "a kept removal keeps it listed, valid",
            &[true],
            all,
            RemoveKeep,
            &[(1, true)],
            1.0,
            Some(true),
        ),
    ];
    for Walk(case, validity, filter, step, after, fade, changed) in cases {
        let (mut w, c) = alphas(validity);
        Functions::new(&mut w).for_each_matching_effect(c, &filter(), step, Notify::Told);
        let o = w.get(c).unwrap();
        assert_eq!(ids_valid(&w, c), after, "{case}");
        assert_eq!(o.fade_scale, fade, "{case}: the fade");
        if let Some(changed) = changed {
            assert_eq!(o.creature.timers.effects_dirty, changed, "{case}: the holder told");
        }
    }
}

/// When the walk reaches an effect, the effects manager shall test it as the earlier steps have left it. [`MatchesAll`
/// CALL 0x0079F659 inside the loop; `RemoveDeathEffectHandler` 0x007A1410 starting the innate visual again]
#[test]
fn the_walk_tests_each_effect_when_it_reaches_it() {
    let mut w = World::default();
    // The hero in the same area, as for any creature whose visuals are made (`ShouldStartEffectVisual`'s level).
    let (hero, module) = (w.hero(), w.module());
    w.put_in_area(hero, module);
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let death = EffectData {
        creator: c,
        ..fx(4, TYPE_DEATH, DURATION_DEATH)
    };
    let crust = EffectData {
        creator: c,
        visual: crate::game::effects::Visual::None,
        script: crate::game::effects::Arguments {
            ints: vec![VISUAL],
            ..Default::default()
        },
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INNATE)
    };
    w.get_mut(c).unwrap().effects = vec![death, crust].into();
    let stopped = |e: &EffectData| e.kind == TYPE_DEATH || !e.visual.is_made();
    let filter = EffectFilter::default().require(Test::When(&stopped));
    Functions::new(&mut w).for_each_matching_effect(c, &filter, Callback::RemoveAndDrop, Notify::Quiet);
    assert_eq!(w.visuals.shown(), [(c, 1, VISUAL)], "the death's end showed the crust");
    assert_eq!(ids_valid(&w, c), [(1, true)], "so the crust no longer passed: it stays");
}

/// When a holder is emptied quietly, the effects manager shall immediately take every effect off its list, the
/// protected too, running each valid one's handler and no REMOVE_EFFECT. [`RemoveAllEffectsAndDropQuiet` 0x007A16F0;
/// `RemoveAllEffectsAndDrop` 0x007A1570 with `RemoveEffectAndDrop` 0x007A0C20]
#[test]
fn a_quiet_drop_empties_the_holder() {
    let protected = [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH, DURATION_TEMPORARY];
    // (case, the alphas' validity, the fade after)
    let cases: [(&str, &[bool], f32); 2] = [
        ("valid ones' handlers run", &[true, true, true, true], 1.0),
        ("ended ones' handlers are not run again", &[false, false], 0.5),
    ];
    for (case, validity, fade) in cases {
        let (mut w, c) = alphas(validity);
        for (e, dt) in w.get_mut(c).unwrap().effects.iter_mut().zip(protected) {
            e.duration_type = dt;
        }
        Functions::new(&mut w).remove_all_effects_and_drop_quiet(c);
        assert!(ids_valid(&w, c).is_empty(), "{case}");
        assert_eq!(w.get(c).unwrap().fade_scale, fade, "{case}");
    }
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    let log = logged(&mut w, |f| f.remove_all_effects_and_drop_quiet(c));
    assert!(log.is_empty(), "no REMOVE_EFFECT: {log:?}");
    assert!(w.get(c).unwrap().effects.is_empty(), "an innate one too");
}

/// When a holder's effects are removed and kept, the effects manager shall immediately run each valid one's remove
/// handler, keep it listed and valid, and tell the holder its effects changed if it held any. [`RemoveAllEffectsKeep`
/// 0x007A15E0 with `RemoveEffectKeep` 0x007A0C50: CMP at 0x007A0C64, CALL EDX at 0x007A0C70]
#[test]
fn a_kept_removal_runs_each_handler_and_keeps_the_effects() {
    // (case, the alphas' validity, the list after, the fade after, the holder told)
    let cases: [(&str, &[bool], &[(i32, bool)], f32, bool); 3] = [
        ("one effect: its handler runs", &[true], &[(1, true)], 1.0, true),
        (
            "two effects: the holder told",
            &[true, true],
            &[(1, true), (2, true)],
            0.5,
            true,
        ),
        ("no effect: the holder not told", &[], &[], 0.5, false),
    ];
    for (case, validity, after, fade, changed) in cases {
        let (mut w, c) = alphas(validity);
        Functions::new(&mut w).remove_all_effects_keep(c);
        let o = w.get(c).unwrap();
        assert_eq!(ids_valid(&w, c), after, "{case}");
        assert_eq!(
            (o.fade_scale, o.creature.timers.effects_dirty),
            (fade, changed),
            "{case}"
        );
    }
}

/// When a holder's effects are removed and kept, the effects manager shall immediately stop the visual of each effect
/// of type 2, 4, 5 or 8, and of no effect of type 6, 9, 10 or 11. [`InitHandlerTables` 0x007A1820: 0x007A187A,
/// 0x007A188D, 0x007A18A0, 0x007A18D9, 0x007A18B3; `RemoveVisualEffect` 0x007A0150; `RemoveAreaOfEffect` 0x007A0520,
/// `RemoveParalyze` 0x007A05F0]
#[test]
fn a_kept_removal_stops_the_visuals_of_the_types_that_show_one() {
    let paralyze = crate::game::effects::animation::TYPE_PARALYZE;
    // (case, the type, its visual stopped)
    let cases = [
        ("the interactive marker", 2, true),
        ("a visual effect", TYPE_VISUAL_EFFECT, true),
        ("an area of effect", TYPE_AOE, true),
        ("a paralysis", paralyze, true),
        ("a camera shake", TYPE_CAMERA_SHAKE, false),
        ("a movement rate", TYPE_MOVEMENT_RATE, false),
        ("an alpha", TYPE_ALPHA, false),
        ("a movement rate debuff", TYPE_MOVEMENT_RATE_DEBUFF, false),
    ];
    for (case, kind, stopped) in cases {
        let mut w = World::default();
        let c = scripted_creature(&mut w, "");
        w.get_mut(c).unwrap().effects.push(listed_with_visual(kind, c, 1));
        Functions::new(&mut w).remove_all_effects_keep(c);
        let stops: Vec<(u32, i32, bool)> = if stopped { vec![(c, 1, true)] } else { vec![] };
        assert_eq!(w.visuals.stops(), stops, "{case}");
        let e = &w.get(c).unwrap().effects[0];
        assert_eq!((e.visual.is_made(), e.invalid), (!stopped, false), "{case}: kept valid");
    }
}

/// When a holder's effects are applied again with the events off, the effects holder shall immediately make again the
/// visual of each effect whose engine int 2 is above 0, with no APPLY_EFFECT. [`RaiseApplyEffect` 0x0079FE90: JZ at
/// 0x0079FED9, the visual's start at 0x007A0070; `ApplyAllEffects` 0x007A17D0]
#[test]
fn applying_again_quietly_makes_the_visuals_again_with_no_event() {
    let mut w = World::default();
    let c = scripted_creature(&mut w, "keeper");
    let d = scripted_creature(&mut w, "keeper");
    hold_scripted(&mut w, c, 10);
    hold_scripted(&mut w, d, 0);
    w.get_mut(d).unwrap().effects[0].engine.ints[2] = -5;
    w.visuals.forget_shown();
    let mut log = apply_all_logged(&mut w, c, Notify::Quiet);
    log.extend(apply_all_logged(&mut w, d, Notify::Quiet));
    assert!(log.is_empty(), "no event: {log:?}");
    let id = w.get(c).unwrap().effects[0].id;
    assert_eq!(w.visuals.shown(), [(c, id, 10)], "a row above 0 made again");
    assert_eq!(
        w.get(d).unwrap().effects[0].engine.ints.get(2),
        Some(&0),
        "a row below 0 written 0"
    );
}

// Suspend, resume, save and load.

/// If an engine-type effect is applied to an inactive holder, then the effects holder shall list it and run its
/// handler only when the holder's effects are applied again. [`ApplyEffect` 0x007A0E30: the handler only if slot 27
/// answers active]
#[test]
fn an_engine_effect_on_an_inactive_holder_waits_for_its_effects_applied_again() {
    let (mut w, c) = holder("");
    w.set_active(c, false);
    requested(&mut w, None);
    let e = made(&mut w, None, c, TYPE_MOVEMENT_RATE);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_FLOAT, e, 1, Value::Float(1.5));
    apply(&mut w, None, c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_MOVEMENT_RATE, false)], "listed, valid");
    let speed = w.get(c).unwrap().creature.speed_multiplier;
    assert!(speed.is_none_or(|by| by == 1.0), "its handler has not run: {speed:?}");
    w.set_active(c, true);
    requested(&mut w, None);
    assert_eq!(
        w.get(c).unwrap().creature.speed_multiplier,
        Some(1.5),
        "run once active"
    );
}

/// When a holder is suspended and resumed, the effects holder shall stop and make again its effects' visuals, keeping
/// them listed and valid, and never run a script. [`RemoveAllEffects` 0x007A1710 and `ApplyAllEffects` 0x007A17D0 with
/// the events off]
#[test]
fn a_holder_suspended_and_resumed_runs_no_script() {
    let (mut w, c) = holder("keeper");
    let e = made(&mut w, Some(&SHOWN), c, SCRIPTED);
    let e = set(&mut w, c, SET_EFFECT_ENGINE_INTEGER, e, 2, Value::Int(VISUAL));
    let log = apply(&mut w, Some(&SHOWN), c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(log[0], APPLY_EFFECT);
    w.visuals.forget_shown();
    w.set_active(c, false);
    assert!(requested(&mut w, Some(&SHOWN)).is_empty(), "no REMOVE_EFFECT");
    assert!(held_pictures(&w, c).is_empty(), "suspended: its visual is stopped");
    w.set_active(c, true);
    assert!(requested(&mut w, Some(&SHOWN)).is_empty(), "no APPLY_EFFECT");
    assert_eq!(w.visuals.shown().len(), 1, "resumed: its visual is made again");
    assert_eq!(listed(&w, c), [(SCRIPTED, false)]);
}

/// When a holder's effects are applied again, the effects holder shall never start a temporary effect's time again,
/// nor show an innate visual under a standing death. [`ApplyAllEffects` 0x007A17D0; `ApplyVisualEffect` 0x007A00A0
/// answering 0 for an innate one under a death]
#[test]
fn a_resume_starts_no_effects_time_again_and_shows_no_innate_visual_under_a_death() {
    let (mut w, c) = holder("keeper");
    w.now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.now = 12.0;
    crate::game::effects::suspend::request_resume_effects(&mut w, c);
    assert!(requested(&mut w, None).is_empty());
    w.now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    w.now = 15.0;
    assert_eq!(
        update(&mut w, None, c)[0],
        REMOVE_EFFECT_EVENT,
        "five seconds from its add"
    );

    let (mut w, c) = holder("");
    write_health(&mut w, c, 20.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    write_health(&mut w, c, 0.0);
    w.visuals.forget_shown();
    crate::game::effects::suspend::request_resume_effects(&mut w, c);
    requested(&mut w, None);
    assert!(
        w.visuals.shown().iter().all(|v| v.2 != VISUAL),
        "{:?}",
        w.visuals.shown()
    );
    assert!(held_pictures(&w, c).is_empty());
}

/// When a game is saved, the effects shall immediately give the save each object's list without its invalid effects.
/// [`EffectList::Save` 0x00A64E20]
#[test]
fn a_save_is_given_the_list_without_its_invalid_effects() {
    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_CAMERA_SHAKE, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false), (TYPE_CAMERA_SHAKE, true)]);
    let saved: Vec<i32> = crate::game::effects::queries::saved_effects(&w.get(c).unwrap().effects)
        .map(|e| e.kind)
        .collect();
    assert_eq!(saved, [TYPE_DAMAGE]);
}

/// When a loaded object is placed, the effects holder shall immediately apply its loaded effects, making their
/// visuals, with no APPLY_EFFECT. [`EffectList::Load` 0x00A64B10 fills the list; the placement's `ApplyAllEffects`
/// 0x007A17D0 called with 0]
#[test]
fn a_loaded_effect_raises_no_event_when_its_holders_placement_applies_it() {
    let (mut w, c) = holder("keeper");
    let mut loaded = EffectData {
        id: 7,
        kind: SCRIPTED,
        duration_type: DURATION_PERMANENT,
        ..EffectData::default()
    };
    loaded.engine.ints = vec![0, 0, VISUAL];
    w.get_mut(c).unwrap().effects.push(loaded);
    crate::game::effects::suspend::request_resume_effects(&mut w, c);
    assert!(requested(&mut w, None).is_empty(), "no APPLY_EFFECT");
    assert_eq!(w.visuals.shown(), [(c, 7, VISUAL)], "applied all the same");
    assert_eq!(listed(&w, c), [(SCRIPTED, false)]);
}

// A summon's link, as the interface asks it.

/// A summon link (type 0x3F1) holding the objects given.
fn link(id: i32, objects: Vec<u32>) -> EffectData {
    EffectData {
        script: crate::game::effects::Arguments {
            objects,
            ..Default::default()
        },
        ..fx(id, crate::game::effects::holder::SUMMON_LINK, DURATION_PERMANENT)
    }
}

/// When the interface asks a creature's summon link object, the effects shall answer the first object of its one
/// summon link, and OBJECT_INVALID for no link, two, or one without objects. [`CCCreature::GetSummonEffectObject`
/// 0x006BCE50: 0x006BCEF9, 0x006BCF04, 0x006BCF18; `CDataArrays::GetObject` 0x00A5A2B0 past the end, 0x00A5A2D9]
#[test]
fn a_summons_link_object_is_its_one_links_first_object() {
    use crate::game::effects::holder::summon_effect_object;
    // (case, the effects, the answer)
    let cases = [
        (
            "one link among others",
            vec![fx(2, 4, 3), link(1, vec![42, 7]), fx(3, 5, 3)],
            42,
        ),
        ("no link", vec![fx(2, 4, 3)], OBJECT_INVALID),
        ("no effects", vec![], OBJECT_INVALID),
        ("two links", vec![link(1, vec![42]), link(2, vec![43])], OBJECT_INVALID),
        ("one link without objects", vec![link(1, vec![])], OBJECT_INVALID),
    ];
    for (case, effects, answer) in cases {
        assert_eq!(summon_effect_object(&effects), answer, "{case}");
    }
}

/// When the interface opens its screens in the GUI mode on a summoned controlled pool member, it shall open them on
/// its link's object, and on the creature itself otherwise. [`SelectDefaultCharacter` 0x0060C890: 0x0060C8F2,
/// 0x0060C902, 0x0060C906-0x0060C910; `RefreshPoolMemberState` 0x006BBCB0: 0x006BBE89]
#[test]
fn a_summons_screens_open_on_its_links_object() {
    use crate::game::effects::holder::{is_summoned_creature, summon_redirect};
    const SUMMON: u32 = 7;
    // (case, the effects, in the pool, in the GUI mode, the creature redirected to)
    let cases = [
        (
            "a summon in the GUI mode",
            vec![link(1, vec![42])],
            true,
            true,
            Some(42),
        ),
        ("outside the GUI mode", vec![link(1, vec![42])], true, false, None),
        ("out of the pool", vec![link(1, vec![42])], false, true, None),
        ("no link", vec![], true, true, None),
        ("no link but another effect", vec![fx(1, 4, 3)], true, true, None),
        (
            "two links",
            vec![link(1, vec![42]), link(2, vec![43])],
            true,
            true,
            None,
        ),
        (
            "a link naming the creature itself",
            vec![link(1, vec![SUMMON])],
            true,
            true,
            None,
        ),
        ("a link without objects", vec![link(1, vec![])], true, true, None),
        (
            "a link to OBJECT_INVALID",
            vec![link(1, vec![OBJECT_INVALID])],
            true,
            true,
            None,
        ),
    ];
    for (case, effects, in_pool, gui_mode, redirected) in cases {
        assert_eq!(
            summon_redirect(&effects, SUMMON, in_pool, gui_mode),
            redirected,
            "{case}"
        );
    }
    assert!(
        is_summoned_creature(&[link(1, vec![])], SUMMON),
        "a link without objects still marks a summon"
    );
    assert_eq!(
        summon_redirect(&[link(1, vec![42])], 42, true, true),
        None,
        "the link's own object is no summon"
    );
}
