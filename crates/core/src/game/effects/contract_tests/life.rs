//! The effects' requirements: an effect's life on its holder (`SEffectsHolder` and `EffectsManager`): an effect made by
//! the script commands, applied and told to the holder's script, the totals it gives, the time it counts, its removal
//! by the manager's walk, the camera's follow, the id counter a save keeps, and a summon's link as the interface asks.

use super::*;
use crate::game::effects::EFFECT as EFFECT_KIND;
use crate::game::effects::life::Notify;
use crate::game::effects::manager::{Callback, EffectFilter, Test};
use crate::game::effects::modify_property::{ALL_ATTRIBUTES, VALUE_BASE, VALUE_MODIFIER, VALUE_TOTAL};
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

/// The event types among the lines the holders' scripts printed.
fn events(log: &[String]) -> Vec<&str> {
    log.iter()
        .map(String::as_str)
        .filter(|l| [APPLY_EFFECT, REMOVE_EFFECT_EVENT].contains(l))
        .collect()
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
        None,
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
    )
    .0;
    let damage = effect_of(&stack[0]);
    assert_eq!((damage.kind, damage.creator), (TYPE_DAMAGE, c), "damage");
    assert_eq!(
        (damage.script.floats(), damage.script.ints()),
        (&[12.5][..], &[3, 4, 5][..]),
        "damage"
    );
    let impact = effect_of(&stack[1]);
    assert_eq!(impact.kind, TYPE_IMPACT, "impact");
    assert_eq!(
        (impact.script.floats(), impact.script.objects(), impact.script.ints()),
        (&[7.0][..], &[weapon][..], &[8, 9, 2][..]),
        "impact"
    );
    let aoe = effect_of(&stack[2]);
    assert_eq!((aoe.kind, aoe.script.ints()), (TYPE_AOE, &[11][..]), "area of effect");
    assert_eq!(aoe.script.strings(), ["aoe_test"], "area of effect");
    let hostile = effect_of(&stack[3]);
    assert_eq!(hostile.kind, TYPE_DECREASE_PROPERTY, "hostile property");
    assert_eq!(
        (hostile.script.ints(), hostile.script.floats()),
        (&[5][..], &[1.0][..]),
        "a pair whose property is 0 and the pairs after it are left out"
    );
}

/// When a script makes EffectAreaOfEffect with a script name, the effect commands shall immediately keep in its string
/// 0 the name lower-cased with its first ".ncs" cut out. [`String::ToLowerAscii` at 0x0066271C, then
/// `ECString::ReplaceFirst` 0x004C2FC0 called at 0x00662765: 0x004C2FCF, 0x004C2FDF, 0x004C2FE7, 0x004C2FF4]
#[test]
fn an_area_of_effects_script_name_is_kept_lower_cased_without_its_first_ncs() {
    struct Case {
        case: &'static str,
        given: &'static str,
        kept: &'static str,
    }
    #[rustfmt::skip]
    const CASES: [Case; 11] = [
        Case { case: "the .ncs goes", given: "aoe_fire.ncs", kept: "aoe_fire" },
        Case { case: "a second .ncs stays", given: "a.ncs.ncs", kept: "a.ncs" },
        Case { case: "the cut is the pattern's length, what follows kept", given: "x.ncsy", kept: "xy" },
        Case { case: "a .ncs at the start is found", given: ".ncsaoe", kept: "aoe" },
        Case { case: "a name without it is kept", given: "aoe_test", kept: "aoe_test" },
        Case { case: "an empty name stays empty", given: "", kept: "" },
        Case { case: "a part of the pattern is not it", given: "aoe.nc", kept: "aoe.nc" },
        Case { case: "its letters without the dot are not it", given: "aoencs", kept: "aoencs" },
        Case { case: "the pattern broken by a space is not it", given: "aoe. ncs", kept: "aoe. ncs" },
        Case { case: "an upper-case .NCS is found in the lower-cased name", given: "AOE_Fire.NCS", kept: "aoe_fire" },
        Case { case: "the first of two in mixed case goes", given: "AOE.Ncs.NCS", kept: "aoe.ncs" },
    ];
    for Case { case, given, kept } in CASES {
        assert_eq!(aoe_script_kept(given), kept, "{case}");
    }
}

/// When a script makes an effect of a type, the effect commands shall immediately give it the next id of the one
/// game-wide counter, which GetEffectID answers. [the counter 0x00C1CF10; GetEffectID, IsEffectValid]
#[test]
fn a_new_effect_takes_the_next_id_of_the_game_wide_counter() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let first = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let second = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let none = cmd(&mut w, None, c, EFFECT, &[I(0)]).0.remove(0);
    struct Case {
        case: &'static str,
        e: Value,
        id: i32,
        valid: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "the first effect made", e: first.clone(), id: 1, valid: 1 },
        Case { case: "the second effect made", e: second, id: 2, valid: 1 },
        Case { case: "an effect of type 0", e: none, id: 0, valid: 0 },
    ];
    for Case { case, e, id, valid } in cases {
        assert_eq!(
            cmd(&mut w, None, c, GET_EFFECT_ID, std::slice::from_ref(&e)).0,
            [I(id)],
            "{case}"
        );
        assert_eq!(cmd(&mut w, None, c, IS_EFFECT_VALID, &[e]).0, [I(valid)], "{case}");
    }
    let copy = cmd(&mut w, None, c, SET_EFFECT_INTEGER, &[first, I(0), I(9)])
        .0
        .remove(0);
    assert_eq!(effect_of(&copy).id, 1, "a setter's copy keeps the id");
}

/// When a game is saved and loaded, the effect commands shall immediately give the next effect made the saved counter's
/// id, a counter of 0 included, and 1 for a counter of -1 alone. [the counter 0x00C1CF10, taken by the effect's
/// constructor at 0x00A65321..0x00A65334; the save's SavegameEffectStartingID 16626]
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
    for (case, saved, id) in [
        ("a saved counter", SAVED, SAVED),
        ("a counter of 0", 0, 0),
        ("a counter of -1", -1, 1),
    ] {
        let (mut loaded, c) = holder("");
        crate::game::effects::restore_effect_counter(&mut loaded, saved);
        let e = made(&mut loaded, None, c, TYPE_DAMAGE);
        assert_eq!(id_of(&mut loaded, e), id, "{case}");
    }
}

/// When a script asks a command of the null effect, the effect commands shall immediately answer IsEffectValid 0, a
/// type, id and integer of -1, a creator OBJECT_INVALID, and a setter the null effect. [the null handle an RSADD of an
/// effect pushes and `GETCURRENTEFFECT` 0x006604D0 answers outside an effect's event; `GETEFFECTVALID` 0x0065D290
/// answers 0 for it; `GetEffectValue` 0x00651270 pushes -1 for a null effect's integer (0x2AB) and float]
#[test]
fn the_null_effect_answers_as_none() {
    let mut world = World::default();
    let c = drawn(&mut world, "");
    let null = Op::RsAdd(crate::scripting::value::Kind::Engine(EFFECT_KIND));
    let ask = |command: u16, args: u8| Op::Action { command, args };
    let stack = run(
        &mut world,
        None,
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
    )
    .0;
    let null_effect = crate::game::effects::script_commands::null_effect();
    assert_eq!(
        stack,
        [I(0), I(-1), I(-1), O(OBJECT_INVALID), I(-1), null_effect, I(0)],
        "valid, type, id, creator, integer, a setter's answer, and Effect(0)'s type 0"
    );
    let keeper = drawn(&mut world, "keeper");
    // PrintInteger(GetEffectType(GetCurrentEffect()), 0) outside an effect's event.
    let log = run(
        &mut world,
        None,
        keeper,
        vec![
            Op::Const(I(0)),
            ask(GET_CURRENT_EFFECT, 0),
            ask(GET_EFFECT_TYPE, 1),
            ask(PRINT_INTEGER, 2),
            Op::Retn,
        ],
    )
    .1;
    assert_eq!(log, ["-1"], "GetCurrentEffect outside an event is the null effect");
}

/// When a script sets an effect's integer at an index, the effect commands shall immediately write it at that index of
/// the script's or the engine's list alone, padding with 0. [`SetEffectValue` 0x00651430 (0x2AC) and
/// `SetEffectEngineValue` 0x00660650 (0x28F) into `CDataArrays::SetInteger` 0x00A5B710; `GetEffectValue` 0x00651270
/// (0x2AB); the rows: index -1 empties the list, -2 writes nothing]
#[test]
fn an_effects_integer_is_written_at_its_index_of_its_own_list() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let e = cmd(&mut w, None, c, SET_EFFECT_INTEGER, &[e, I(2), I(5)]).0.remove(0);
    let e = cmd(&mut w, None, c, SET_EFFECT_ENGINE_INTEGER, &[e, I(2), I(9)])
        .0
        .remove(0);
    let d = effect_of(&e);
    assert_eq!(
        (d.script.ints(), d.engine.ints()),
        (&[0, 0, 5][..], &[0, 0, 9][..]),
        "each list its own, padded"
    );
    assert_eq!(
        cmd(&mut w, None, c, GET_EFFECT_INTEGER, &[e.clone(), I(2)]).0,
        [I(5)],
        "the script's read back"
    );
    let e = cmd(&mut w, None, c, SET_EFFECT_INTEGER, &[e, I(-2), I(1)]).0.remove(0);
    assert_eq!(effect_of(&e).script.ints(), [0, 0, 5], "index -2 writes nothing");
    let e = cmd(&mut w, None, c, SET_EFFECT_INTEGER, &[e, I(-1), I(1)]).0.remove(0);
    assert!(
        effect_of(&e).script.ints().is_empty(),
        "index -1 empties the list, the write lost"
    );
}

/// When a script sets an effect's engine vector at an index, the effect commands shall immediately write its three
/// floats there as one vector, padding with the zero vector. [`SetEffectEngineValue` 0x00660650: case 0x2D7 pops one
/// vector, `StackPopVector`]
#[test]
fn an_effects_engine_vector_is_one_argument_of_three_floats() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let mut ops = [F(1.0), F(2.0), F(3.0), I(1), e].map(Op::Const).to_vec();
    ops.extend([
        Op::Action {
            command: SET_EFFECT_ENGINE_VECTOR,
            args: 3,
        },
        Op::Retn,
    ]);
    let e = run(&mut w, None, c, ops).0.remove(0);
    assert_eq!(effect_of(&e).engine.vectors(), [Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0)]);
}

/// When a script makes EffectImpact, the effect commands shall immediately make its caller the effect's creator when
/// the caller is an object, and OBJECT_INVALID otherwise. [`ScriptCommand::EFFECTIMPACT` 0x00662A00:
/// `CGameEffect::SetCreatorFromObjectId` 0x0079F410 with the caller]
#[test]
fn an_impacts_creator_is_its_caller_when_that_is_an_object() {
    const NO_OBJECT: u32 = 0x7777;
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let args = [F(1.0), O(OBJECT_INVALID), I(0), I(0), I(0)];
    // (case, the caller, the creator)
    for (case, caller, creator) in [("a creature", c, c), ("an id of no object", NO_OBJECT, OBJECT_INVALID)] {
        let e = cmd(&mut w, None, caller, EFFECT_IMPACT, &args).0.remove(0);
        assert_eq!(effect_of(&e).creator, creator, "{case}");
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
    struct Case {
        case: &'static str,
        kind: i32,
        read: (i32, i32, i32),
    }
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "a negative type reads no row", kind: -1, read: (0, 0, 0) },
        Case { case: "the engine's first type reads no row", kind: 1, read: (0, 0, 0) },
        Case { case: "the movement rate reads no row", kind: 9, read: (0, 0, 0) },
        Case { case: "the engine's last type reads no row", kind: crate::game::effects::LAST_NATIVE, read: (0, 0, 0) },
        Case { case: "the first scripted type reads its own", kind: first, read: (first + 1, first + 2, first + 3) },
        Case { case: "a cell the row lacks is left at 0", kind: NO_ANIMATION_ROW, read: (NO_ANIMATION_ROW + 1, 0, NO_ANIMATION_ROW + 3) },
    ];
    for Case { case, kind, read } in cases {
        let mut w = World::default();
        let e = rule(&mut w, Some(&EffectRows), |f| {
            crate::game::effects::record::new_effect(f.game.world, f.game.tables, kind, 0)
        })
        .0;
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
    struct Case {
        case: &'static str,
        data: Option<&'static dyn Data>,
        kind: i32,
        answer: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 8] = [
        Case { case: "a 1 is hostile", data: Some(&HostileRows), kind: 1058, answer: true },
        Case { case: "a -1 is hostile", data: Some(&HostileRows), kind: 1059, answer: true },
        Case { case: "a 2 is hostile", data: Some(&HostileRows), kind: 1060, answer: true },
        Case { case: "a 0 is not, whatever another table holds", data: Some(&HostileRows), kind: 1012, answer: false },
        Case { case: "a row without the cell is not", data: Some(&HostileRows), kind: 1061, answer: false },
        Case { case: "a type with no row is not", data: Some(&HostileRows), kind: 77, answer: false },
        Case { case: "no table: a hostile row is not", data: None, kind: 1058, answer: false },
        Case { case: "no table: any type is not", data: None, kind: 1012, answer: false },
    ];
    for Case {
        case,
        data,
        kind,
        answer,
    } in cases
    {
        assert_eq!(
            crate::game::effects::queries::considers_hostile(data, kind),
            answer,
            "{case}"
        );
    }
}

// Applying an effect and its events.

/// When a script applies an effect of a scripted type, the effects manager shall run the holder's APPLY_EFFECT before
/// the command returns, with the effect as its effect and the effect not yet listed. [`RaiseApplyEffect` 0x0079FE90;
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
    let id = list_of(&w, c)[0].id;
    // The event's type; the event's effect's type, integer 0 and id; GetHasEffects on the holder during the event.
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.to_string().as_str(), "0"]);
    let log = apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_INSTANT, 0.0);
    assert_eq!(
        log,
        [APPLY_EFFECT, "1013", "42", (id + 1).to_string().as_str(), "1"],
        "an instant one alike, the earlier one seen listed"
    );
}

/// When an effect of an engine type other than 7 is applied, the effects manager shall never run the holder's
/// APPLY_EFFECT for it. [`EffectsManager::InitHandlerTables` 0x007A1820; `ApplyEffect` 0x007A0E30 answering its
/// handler's result]
#[test]
fn the_engines_types_raise_no_apply_effect() {
    for kind in [1, 2, 4, 5, 6, 8, 9, 10, 11] {
        let (mut w, c) = holder("keeper");
        let log = apply_kind(&mut w, None, c, kind, DURATION_TEMPORARY, 5.0);
        assert!(log.is_empty(), "type {kind}: {log:?}");
        assert_eq!(list_of(&w, c).len(), 1, "type {kind} is listed");
    }
}

/// When a death effect (7) is applied, the effects manager shall immediately run APPLY_EFFECT on the holder's script.
/// [`ApplyDeathEffectHandler` 0x007A12E0 stored at 0x007A18BC]
#[test]
fn the_deaths_apply_handler_runs_apply_effect() {
    let (mut w, c) = holder("keeper");
    let log = apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_PERMANENT, 0.0);
    assert_eq!(log[..2], [APPLY_EFFECT, "7"], "applied by a script");
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let log = rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, held(TYPE_DEATH, DURATION_PERMANENT, 0, c, 1))
    })
    .1;
    assert_eq!(log.first().map(String::as_str), Some(APPLY_EFFECT), "handed: {log:?}");
}

/// When a death effect (7) is removed, the effects manager shall immediately run REMOVE_EFFECT on the holder's script.
/// [`RemoveDeathEffectHandler` 0x007A1410 stored at 0x007A18C6]
#[test]
fn the_deaths_remove_handler_runs_remove_effect() {
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    w.effects_mut(c)
        .unwrap()
        .push(held(TYPE_DEATH, DURATION_DEATH, 0, c, 1));
    let log = rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, c, 1)
    })
    .1;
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
    w.script_state_mut(creator).unwrap().script = "rejecter".into();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.script_state_mut(c).unwrap().script = "keeper".into();
    let log = apply_by(&mut w, None, creator, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    assert_eq!(
        listed(&w, c),
        [(TYPE_DAMAGE, false)],
        "the creator's script did not run"
    );
    let id = list_of(&w, c)[0].id.to_string();
    assert_eq!(log, [APPLY_EFFECT, "1013", "42", id.as_str(), "0"]);
    assert_eq!(remove_kind(&mut w, c, TYPE_DAMAGE)[0], REMOVE_EFFECT_EVENT);
}

/// When APPLY_EFFECT or REMOVE_EFFECT runs, the effects manager shall immediately give the event no creator:
/// GetEventCreator answers OBJECT_INVALID, whoever made the effect. [the plain `CScriptEvent` constructor 0x0069BAC0
/// from `RaiseApplyEffect` 0x0079FE90 and `RaiseRemoveEffect` 0x007A0840]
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
    w.script_state_mut(c).unwrap().script = "holder".into();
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
struct Handed {
    name: &'static str,
    script: &'static str,
    state: Holder,
    handed: EffectData,
    stands: bool,
    told: bool,
    shakes: usize,
}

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
    #[rustfmt::skip]
    let mut cases = vec![
        Handed { name: "a type 0 is refused, unheard", script: "keeper", state: Active, handed: fx(1, 0, DURATION_DEATH), stands: false, told: false, shakes: 0 },
        Handed { name: "one that comes invalid is applied in no part", script: "keeper", state: Active, handed: ended, stands: false, told: false, shakes: 0 },
        Handed { name: "a scripted type is told and stands", script: "keeper", state: Active, handed: fx(1, BARE, 3), stands: true, told: true, shakes: 0 },
        Handed { name: "type 3 is the scripts' too", script: "keeper", state: Active, handed: fx(1, 3, DURATION_PERMANENT), stands: true, told: true, shakes: 0 },
        Handed { name: "one its script refuses is told", script: "rejecter", state: Active, handed: fx(1, BARE, 3), stands: false, told: true, shakes: 0 },
        Handed { name: "a second death is refused, unheard", script: "keeper", state: Dead, handed: fx(1, BARE, DURATION_DEATH), stands: false, told: false, shakes: 0 },
        Handed { name: "another duration beside a death stands", script: "keeper", state: Dead, handed: fx(1, BARE, 3), stands: true, told: true, shakes: 0 },
        Handed { name: "a shake not temporary is refused", script: "keeper", state: Active, handed: fx(1, shake, 3), stands: false, told: false, shakes: 0 },
        Handed { name: "a temporary shake stands and shakes", script: "keeper", state: Active, handed: fx(1, shake, 2), stands: true, told: false, shakes: 1 },
        Handed { name: "an engine type on an inactive holder waits", script: "keeper", state: Inactive, handed: fx(1, shake, 2), stands: true, told: false, shakes: 0 },
        Handed { name: "an engine type's own step alone judges it", script: "keeper", state: Active, handed: fx(1, alpha, 6), stands: true, told: false, shakes: 0 },
    ];
    for engine_type in [1, 2, 4, 8, 9, 10, 11] {
        cases.push(Handed {
            name: "an engine type tells no script",
            script: "keeper",
            state: Active,
            handed: fx(1, engine_type, 2),
            stands: true,
            told: false,
            shakes: 0,
        });
    }
    for Handed {
        name,
        script,
        state,
        handed,
        stands,
        told,
        shakes,
    } in cases
    {
        let (mut w, c) = holder(script);
        match state {
            Active => {}
            Inactive => w.activity_mut(c).unwrap().active = false,
            Dead => *w.effects_mut(c).unwrap() = vec![fx(9, BARE, DURATION_DEATH)].into(),
        }
        let kind = handed.kind;
        let queued_before = animation_queued(&w, c);
        let log = rule(&mut w, None, |f| {
            crate::game::effects::life::hold_effect(&mut f.game, c, handed)
        })
        .1;
        assert_eq!(
            ids_valid(&w, c).last(),
            Some(&(1, stands)),
            "{name} (type {kind}): listed, valid or not"
        );
        let expected: &[&str] = if told { &[APPLY_EFFECT] } else { &[] };
        assert_eq!(events(&log), expected, "{name} (type {kind}): the script");
        assert_eq!(
            w.told::<crate::game::effects::CameraShakeApplied>().len(),
            shakes,
            "{name}: shakes"
        );
        if !stands {
            assert_eq!(animation_queued(&w, c), queued_before, "{name}: no animation queued");
        }
    }
}

/// When an effect is handed to its holder, the effects holder shall immediately tell the holder its effects changed,
/// for an effect it refuses too. [`AddEffect` 0x007A1920: the holder's slot 0x34 after the list's add]
#[test]
fn an_effect_handed_marks_the_holders_effects_changed_refused_or_not() {
    struct Case {
        case: &'static str,
        script: &'static str,
        dead: bool,
        duration_type: i32,
        stands: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "a scripted effect that stands", script: "keeper", dead: false, duration_type: DURATION_PERMANENT, stands: true },
        Case { case: "one its script refuses", script: "rejecter", dead: false, duration_type: DURATION_PERMANENT, stands: false },
        Case { case: "a second death", script: "keeper", dead: true, duration_type: DURATION_DEATH, stands: false },
    ];
    for Case {
        case,
        script,
        dead,
        duration_type,
        stands,
    } in cases
    {
        let (mut w, c) = holder(script);
        if dead {
            *w.effects_mut(c).unwrap() = vec![fx(9, BARE, DURATION_DEATH)].into();
        }
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .timers
            .effects_dirty = false;
        rule(&mut w, None, |f| {
            crate::game::effects::life::hold_effect(&mut f.game, c, fx(1, BARE, duration_type))
        });
        assert_eq!(ids_valid(&w, c).last(), Some(&(1, stands)), "{case}");
        assert!(
            crate::test_support::creature_data(object_of(&w, c))
                .timers
                .effects_dirty,
            "{case}"
        );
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
    shake.script.set_floats(vec![1.0, 2.0, 0.5, 0.25]);
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, shake)
    });
    let shakes = w.told::<crate::game::effects::CameraShakeApplied>();
    let crate::game::effects::CameraShakeApplied {
        holder: shaken,
        effect: handed,
    } = &shakes[0];
    assert_eq!(
        (*shaken, handed.id, handed.duration_ms),
        (c, 2, 1500),
        "the holder and the effect"
    );
    assert_eq!(
        handed.script.floats(),
        [1.0, 2.0, 0.5, 0.25],
        "the shake's time and strengths"
    );
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_CAMERA_SHAKE, DURATION_PERMANENT, 0.0);
    assert!(
        w.told::<crate::game::effects::CameraShakeApplied>().is_empty(),
        "a permanent shake shakes nothing"
    );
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
        list_of(&w, c)[0].engine.ints().get(2),
        Some(&0),
        "refused: its visual row cleared"
    );
}

/// A way an effect comes to be listed invalid: it puts one on the holder given.
type Refusal = (&'static str, fn(&mut World, u32));

/// The ways an effect comes to be listed invalid.
fn refusals() -> [Refusal; 5] {
    [
        ("a script removed it", |w, c| {
            apply_kind(w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
            remove_kind(w, c, TYPE_DAMAGE);
        }),
        ("its script refuses it", |w, c| {
            w.script_state_mut(c).unwrap().script = "rejecter".into();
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
            w.effects_mut(c).unwrap().push(e);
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
        assert!(list_of(&w, c).iter().all(|e| e.invalid), "{case}: listed invalid");
        assert!(get_effects(&mut w, c).is_empty(), "{case}: GetEffects");
        assert!(!has_effects(&mut w, c), "{case}: GetHasEffects");
        assert_eq!(flags(&mut w, Some(&SHOWN), c), 0, "{case}: GetEffectsFlags");
    }
    // The same effect valid is given: GetHasEffects asked of any ability (-1), and not of another.
    let (mut w, c) = holder("keeper");
    w.effects_mut(c).unwrap().push(EffectData {
        flags: 4,
        ability: 3,
        ..fx(1, BARE, DURATION_PERMANENT)
    });
    assert_eq!(get_effects(&mut w, c).len(), 1, "valid: GetEffects");
    assert_eq!(
        cmd(&mut w, None, c, GET_HAS_EFFECTS, &[O(c), I(0), I(-1)]).0,
        [I(1)],
        "valid: any ability"
    );
    assert_eq!(
        cmd(&mut w, None, c, GET_HAS_EFFECTS, &[O(c), I(0), I(4)]).0,
        [I(0)],
        "valid: another ability"
    );
    assert_eq!(flags(&mut w, None, c), 4, "valid: its flags");
}

/// If an effect is listed invalid, then the effects holder shall drop it at the holder's next update, no script hearing
/// of it. [`AgeEffect` 0x007A0B10 answering 1 at its head for an invalid effect; `EndEffect` 0x007A0A90]
#[test]
fn an_invalid_effect_leaves_at_the_holders_next_update_unheard() {
    for (case, refuse) in refusals() {
        let (mut w, c) = holder("keeper");
        refuse(&mut w, c);
        assert!(!list_of(&w, c).is_empty(), "{case}: listed until the update");
        assert!(update(&mut w, Some(&SHOWN), c).is_empty(), "{case}: no REMOVE_EFFECT");
        assert!(list_of(&w, c).is_empty(), "{case}: dropped");
    }
    // A holder whose update is held (a conversation's freeze) keeps it until it updates.
    let mut w = World::default();
    let keeper = drawn(&mut w, "keeper");
    let rejecter = drawn(&mut w, "rejecter");
    apply_by(&mut w, None, keeper, rejecter, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    w.frozen.insert(rejecter);
    assert!(frame(&mut w, None).is_empty());
    assert_eq!(list_of(&w, rejecter).len(), 1, "a frozen holder keeps it");
    w.frozen.remove(&rejecter);
    assert!(frame(&mut w, None).is_empty(), "no REMOVE_EFFECT");
    assert!(list_of(&w, rejecter).is_empty(), "dropped at its first update after");
}

/// When a script applies an effect on an object, the effect commands shall immediately list it on a creature,
/// placeable or area of effect, and on no other object. [ApplyEffectOnObject 0x0065CA20: 0x0065CAFB-0x0065CB07]
#[test]
fn an_effect_on_an_object_is_listed_on_a_creature_placeable_or_area_of_effect() {
    let mut w = World::default();
    let keeper = drawn(&mut w, "keeper");
    let bare = drawn(&mut w, "");
    let module = w.module();
    let chest = w.add(ObjectType::Placeable, "p", "", module, Vec3::ZERO);
    let sword = w.add(ObjectType::Item, "i", "", module, Vec3::ZERO);
    let wp = w.add(ObjectType::Waypoint, "wp", "", module, Vec3::ZERO);
    let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "", module, Vec3::ZERO);
    struct Case {
        case: &'static str,
        target: u32,
        listed_on: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "a creature with no script, nothing run", target: bare, listed_on: true },
        Case { case: "a placeable", target: chest, listed_on: true },
        Case { case: "an area of effect", target: aoe, listed_on: true },
        Case { case: "an item", target: sword, listed_on: false },
        Case { case: "the module", target: module, listed_on: false },
        Case { case: "a waypoint", target: wp, listed_on: false },
    ];
    for Case {
        case,
        target,
        listed_on,
    } in cases
    {
        let log = apply_by(&mut w, None, keeper, target, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        assert!(log.is_empty(), "{case}: {log:?}");
        assert_eq!(list_of(&w, target).len(), usize::from(listed_on), "{case}");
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
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let at = || {
        crate::game::commands::script_commands::location_value(crate::game::commands::Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 90.0,
            orientation: None,
        })
    };
    let l = at();
    cmd(
        &mut w,
        None,
        c,
        ENGINE_APPLY_EFFECT_AT_LOCATION,
        &[I(3), e.clone(), l, F(0.0), O(far), I(0)],
    );
    assert!(effect_on(&w, area).is_empty(), "a creator in another area: dropped");
    let l = at();
    cmd(
        &mut w,
        None,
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
        on[0].script.vectors()[0],
        Vec3::new(1.0, 2.0, 3.0),
        "vector 0 the position"
    );
    // A facing of 90's orientation vector is (-1, 0, 0).
    let v = on[0].script.vectors()[1];
    assert!(
        (v.x + 1.0).abs() < 1e-5 && v.y.abs() < 1e-5 && v.z == 0.0,
        "vector 1 the orientation: {v:?}"
    );
}

/// When a script applies an effect, the effect commands shall immediately keep a duration type of 1 to 4 or 6 and
/// store any other as permanent (3), a temporary one alone keeping its seconds as milliseconds.
/// [`CGameEffect::Prepare` 0x0065C760: 0x0065C767 to 0x0065C783, 0x0065C78F]
#[test]
fn an_applied_effects_duration_type_is_prepared() {
    struct Case {
        case: &'static str,
        given: i32,
        stored: (i32, i32),
    }
    #[rustfmt::skip]
    let cases: [Case; 8] = [
        Case { case: "0 is made permanent", given: 0, stored: (DURATION_PERMANENT, 0) },
        Case { case: "instant is kept", given: DURATION_INSTANT, stored: (DURATION_INSTANT, 0) },
        Case { case: "temporary is kept with its seconds", given: DURATION_TEMPORARY, stored: (DURATION_TEMPORARY, 9000) },
        Case { case: "permanent is kept, its seconds not", given: DURATION_PERMANENT, stored: (DURATION_PERMANENT, 0) },
        Case { case: "4 is kept", given: DURATION_4, stored: (DURATION_4, 0) },
        Case { case: "innate is made permanent", given: DURATION_INNATE, stored: (DURATION_PERMANENT, 0) },
        Case { case: "death is kept", given: DURATION_DEATH, stored: (DURATION_DEATH, 0) },
        Case { case: "7 is made permanent", given: 7, stored: (DURATION_PERMANENT, 0) },
    ];
    for Case { case, given, stored } in cases {
        let (mut w, c) = holder("");
        apply_kind(&mut w, None, c, TYPE_DAMAGE, given, 9.0);
        let e = &list_of(&w, c)[0];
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
    cmd(&mut w, None, hero, SET_FOLLOWER_STATE, &[O(a), I(1)]);
    cmd(&mut w, None, hero, SET_FOLLOWER_STATE, &[O(pooled), I(2)]);
    let e = cmd(&mut w, None, hero, EFFECT, &[I(BARE)]).0.remove(0);
    cmd(
        &mut w,
        None,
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
    cmd(
        &mut w,
        None,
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
    let e = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    cmd(
        &mut w,
        None,
        c,
        ENGINE_APPLY_EFFECT_ON_PARTY,
        &[I(3), e, F(0.0), O(c), I(0), I(0)],
    );
    let on = &list_of(&w, hero);
    assert_eq!(
        (on.len(), on[0].kind, on[0].creator, on[0].id),
        (1, BARE, c, 1),
        "the hero, by a stranger"
    );
    assert!(effect_on(&w, c).is_empty(), "the stranger is no member");
}

/// When a script applies EffectModifyProperty, the effect commands shall immediately add each pair's amount to the
/// property's modifier, all attributes' for -1000, and its removal shall take it off.
/// [`ScriptCommand::EffectModifyProperty` 0x00662BB0; `ApplyOrRemoveEffectModifyProperty` 0x0066B3C0: the amounts
/// negated for the removal (0x357), -1000 (0xFFFFFC18) the five attributes and the sixth]
#[test]
fn a_modify_property_effect_moves_the_properties_modifier_until_it_is_removed() {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    world.get_mut(c).unwrap().properties.store(5, VALUE_BASE, 10.0);
    // e = EffectModifyProperty(5, 2.0, -1000, 1.5, 0, 0.0); ApplyEffectModifyProperty(e).
    let stack = run(
        &mut world,
        None,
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
    )
    .0;
    assert_eq!(
        effect_of(&stack[0]).script.ints(),
        [5],
        "the constructor keeps -1000 out: it is above 0 for none"
    );
    let o = object_of(&world, c);
    let total = crate::game::combat::property(o, 5, VALUE_TOTAL);
    assert_eq!(
        (o.properties.value(5, VALUE_MODIFIER), total),
        (2.0, 12.0),
        "one property"
    );
    let mut all = effect_of(&stack[0]);
    all.script.push_int(ALL_ATTRIBUTES);
    all.script.push_float(1.5);
    let all = Value::Engine(Engine::new(EFFECT_KIND, EngineData::Effect(all)));
    let one = |command: u16, e: Value| vec![Op::Const(e), Op::Action { command, args: 1 }, Op::Retn];
    run(&mut world, None, c, one(APPLY_EFFECT_MODIFY_PROPERTY, all.clone()));
    let p = &object_of(&world, c).properties;
    assert_eq!(
        (
            p.value(5, VALUE_MODIFIER),
            p.value(1, VALUE_MODIFIER),
            p.value(6, VALUE_MODIFIER)
        ),
        (5.5, 1.5, 1.5),
        "all attributes"
    );
    run(&mut world, None, c, one(REMOVE_EFFECT_MODIFY_PROPERTY, all));
    run(
        &mut world,
        None,
        c,
        one(REMOVE_EFFECT_MODIFY_PROPERTY, stack[0].clone()),
    );
    let o = object_of(&world, c);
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
    let c = drawn(&mut w, "keeper");
    w.visuals.forget_shown();
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, held(TYPE_ONE, DURATION_PERMANENT, 0, c, 1))
    });
    assert!(!w.effects(c).unwrap()[0].invalid, "listed valid");
    assert!(
        w.orders(c).unwrap().current.is_none() && w.orders(c).unwrap().commands.is_empty(),
        "no command"
    );
    assert!(w.visuals.shown().is_empty(), "no visual");
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, c, 1)
    });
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
        list_of(&w, c).iter().all(|e| e.engine.flags().get(3) != Some(&1)),
        "its flag 3 clear"
    );
    apply_kind(&mut w, Some(&FOLLOWED), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface.camera_followed, [c], "a scripted type");
    let (mut w, c) = holder("");
    apply_kind(&mut w, Some(&FOLLOWED), c, TYPE_ALPHA, DURATION_PERMANENT, 0.0);
    assert_eq!(w.interface.camera_followed, [c], "a type with an engine handler");
    let mut w = World::default();
    let c = drawn(&mut w, "keeper");
    let other = drawn(&mut w, "keeper");
    w.interface.camera_followed.push(other);
    rule(&mut w, Some(&FOLLOW_ROWS), |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, held(1014, DURATION_PERMANENT, 0, c, 1))
    });
    assert_eq!(w.interface.camera_followed, [other, c], "after those listed");
    rule(&mut w, Some(&FOLLOW_ROWS), |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, held(1014, DURATION_PERMANENT, 0, c, 2))
    });
    assert_eq!(
        w.interface.camera_followed,
        [other, c, c],
        "an id followed twice is listed twice"
    );
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, held(1014, DURATION_PERMANENT, 0, c, 3))
    });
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
    let by_id: Remove = |w, c| {
        rule(w, None, |f| {
            crate::game::effects::life::remove_effect(&mut f.game, c, 1)
        })
        .0
    };
    let by_script: Remove = |w, c| {
        remove_kind(w, c, TYPE_DAMAGE);
    };
    let kept: Remove = |w, c| {
        rule(w, None, |f| {
            crate::game::effects::suspend::remove_all_effects_keep(&mut f.game, c)
        })
        .0
    };
    let any: Remove = |w, c| {
        rule(w, None, |f| {
            crate::game::effects::life::remove_effects_where(&mut f.game, c, |_| true)
        })
        .0
    };
    struct Case {
        case: &'static str,
        before: Followed,
        remove: Remove,
        after: Followed,
    }
    #[rustfmt::skip]
    let cases: [Case; 6] = [
        Case { case: "removed by a script", before: |c, _, _| vec![c], remove: by_script, after: |_, _, _| vec![] },
        Case { case: "every copy goes, the others stay in order", before: |c, a, b| vec![a, c, b, c], remove: by_id, after: |_, a, b| vec![a, b] },
        Case { case: "a list without it is left", before: |_, a, _| vec![a], remove: by_id, after: |_, a, _| vec![a] },
        Case { case: "an empty list is left", before: |_, _, _| vec![], remove: by_id, after: |_, _, _| vec![] },
        Case { case: "removed and kept", before: |c, _, _| vec![c], remove: kept, after: |_, _, _| vec![] },
        Case { case: "removed by a rule's pick", before: |c, _, _| vec![c], remove: any, after: |_, _, _| vec![] },
    ];
    for Case {
        case,
        before,
        remove,
        after,
    } in cases
    {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (a, b) = (
            creature(&mut w, area, 0, Vec3::ZERO),
            creature(&mut w, area, 0, Vec3::ZERO),
        );
        apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        w.effects_mut(c).unwrap()[0].engine.set_flags(vec![0, 0, 0, 1]);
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
fn upeffect_values_give_the_creature_the_sum_of_their_cost() {
    let upkeep = |w: &mut World, c: u32, cost: f32| {
        let e = made(w, None, c, TYPE_UPKEEP);
        let e = set(w, c, SET_EFFECT_FLOAT, e, 0, Value::Float(cost));
        apply(w, None, c, c, e, DURATION_PERMANENT, 0.0);
    };
    let (mut w, c) = holder("");
    let cost = |w: &World| upkeep_of(w, c);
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

    {
        // The applied effect's own cost first, then the listed ones in their order.
        let (mut w, c) = holder("");
        upkeep(&mut w, c, 0.1);
        upkeep(&mut w, c, 0.1);
        upkeep(&mut w, c, 0.6);
        assert_eq!(
            upkeep_of(&w, c),
            (0.6_f32 + 0.1) + 0.1,
            "the new one's own, then the listed in order"
        );
    }

    let with_cost = |c: u32, id: i32, cost: f32| EffectData {
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            floats: vec![cost],
            ..Default::default()
        }),
        ..held(TYPE_UPKEEP, DURATION_PERMANENT, 0, c, id)
    };
    let mut w = World::default();
    let rejecter = drawn(&mut w, "rejecter");
    w.effects_mut(rejecter).unwrap().push(with_cost(rejecter, 2, -30.0));
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, rejecter, with_cost(rejecter, 1, -20.0))
    });
    let o = object_of(&w, rejecter);
    assert!(w.effects(rejecter).unwrap().iter().find(|e| e.id == 1).unwrap().invalid);
    assert_eq!(
        crate::test_support::creature_data(o).ability_upkeep_cost,
        -50.0,
        "one its script refused is counted"
    );
    let quiet = drawn(&mut w, "keeper");
    w.effects_mut(quiet).unwrap().push(with_cost(quiet, 3, -20.0));
    rule(&mut w, None, |f| {
        crate::game::effects::suspend::apply_all_effects(&mut f.game, quiet, Notify::Quiet)
    });
    assert_eq!(upkeep_of(&w, quiet), -20.0, "applied again, counted once");

    // A sync upkeep effect refused under a stronger top effect never reaches the sum (0x007A1103).
    let c = drawn(&mut w, "keeper");
    w.effects_mut(c).unwrap().push(EffectData {
        priority: 50,
        animation: 1,
        ..held(1014, DURATION_PERMANENT, 0, c, 1)
    });
    crate::test_support::creature_data_mut(w.get_mut(c).unwrap()).ability_upkeep_cost = 7.0;
    let e = EffectData {
        priority: 10,
        animation: 5,
        ability: 90133,
        ..with_cost(c, 2, -20.0)
    };
    let log = rule(&mut w, Some(&SYNC_ROWS), |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, e)
    })
    .1;
    assert!(log.iter().all(|l| l != APPLY_EFFECT), "{log:?}");
    let o = object_of(&w, c);
    assert!(w.effects(c).unwrap().iter().find(|e| e.id == 2).unwrap().invalid);
    assert_eq!(
        crate::test_support::creature_data(o).ability_upkeep_cost,
        7.0,
        "a sync refusal leaves the cost"
    );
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
    let speed = |w: &World| speed_of(w, c);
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
    let c = drawn(&mut w, "");
    let rate = |kind: i32, id: i32, by: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, c, id);
        e.engine.set_floats(vec![0.0, by]);
        e
    };
    /// The creature's appearance runs at [`RUN`].
    const RUNS: Tables = Tables {
        floats: &[(crate::tables::apr_base::ID, "Game_RunSpeed", ANY, RUN)],
        ..Tables::NONE
    };
    let moves = |w: &World| crate::ai::movement::get_speed(w, &RUNS, c, crate::ai::movement::SpeedColumn::Run);
    let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
    assert!(near(moves(&w), RUN), "no effect: the table speed");
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, rate(TYPE_MOVEMENT_RATE, 1, 1.5))
    });
    assert!(near(moves(&w), RUN * 1.5), "a haste: {}", moves(&w));
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, rate(TYPE_MOVEMENT_RATE_DEBUFF, 2, 0.5))
    });
    assert!(near(moves(&w), RUN * 1.5 * 0.5), "a haste and a slow: {}", moves(&w));
    w.party_state.catch_up.insert(c, CATCH_UP);
    assert!(
        near(moves(&w), (RUN + CATCH_UP) * 1.5 * 0.5),
        "the catch-up before the product: {}",
        moves(&w)
    );
    w.party_state.catch_up.remove(&c);
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, c, 1)
    });
    assert!(near(moves(&w), RUN * 0.5), "the haste removed: {}", moves(&w));
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, c, 2)
    });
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
    assert_eq!(fade_of(&w, c), 0.25, "two in one product");
    let first = get_effects(&mut w, c).remove(0);
    remove_handle(&mut w, c, first);
    assert_eq!(fade_of(&w, c), 0.5, "without the removed one");
    remove_kind(&mut w, c, TYPE_ALPHA);
    assert_eq!(fade_of(&w, c), 1.0, "none left");

    let alpha = |id: i32, floats: &[f32], invalid: bool| {
        let mut e = fx(id, TYPE_ALPHA, DURATION_PERMANENT);
        e.engine.set_floats(floats.to_vec());
        e.invalid = invalid;
        e
    };
    let other = |id: i32, kind: i32| {
        let mut e = fx(id, kind, DURATION_PERMANENT);
        e.engine.set_floats(vec![0.0, 0.25]);
        e
    };
    let ended_and_others = vec![
        alpha(2, &[0.0, 0.25], true),
        other(3, TYPE_MOVEMENT_RATE),
        other(4, TYPE_MOVEMENT_RATE_DEBUFF),
    ];
    struct Case {
        case: &'static str,
        placeable: bool,
        held_effects: Vec<EffectData>,
        handed: EffectData,
        fade: f32,
    }
    #[rustfmt::skip]
    let cases: [Case; 4] = [
        Case { case: "ended alphas and other types add nothing", placeable: false, held_effects: ended_and_others, handed: alpha(1, &[0.0, 0.5], false), fade: 0.5 },
        Case { case: "one with no engine floats fades out", placeable: false, held_effects: vec![alpha(1, &[0.0, 0.5], false)], handed: alpha(2, &[], false), fade: 0.0 },
        Case { case: "engine float 0 alone is no factor", placeable: false, held_effects: vec![alpha(1, &[0.0, 0.5], false)], handed: alpha(2, &[0.5], false), fade: 0.0 },
        Case { case: "a placeable fades as a creature does", placeable: true, held_effects: vec![], handed: alpha(1, &[0.0, 0.5], false), fade: 0.5 },
    ];
    for Case {
        case,
        placeable,
        held_effects,
        handed,
        fade,
    } in cases
    {
        let (mut w, area) = world();
        let o = if placeable {
            let p = w.add(ObjectType::Placeable, "p", "", area, Vec3::ZERO);
            w.activity_mut(p).unwrap().active = true;
            p
        } else {
            creature(&mut w, area, 0, Vec3::ZERO)
        };
        *w.effects_mut(o).unwrap() = held_effects.into();
        rule(&mut w, None, |f| {
            crate::game::effects::life::hold_effect(&mut f.game, o, handed)
        });
        assert_eq!(fade_of(&w, o), fade, "{case}");
        assert_eq!(speed_of(&w, o), None, "{case}: the speed left alone");
    }
}

/// If a movement rate effect's holder is not a creature, then the effects holder shall never change the holder's
/// speed or fade for it. [the holder's slot 0x58: `CCCreature::SetMovementSpeedMultiplier` 0x006A3700, the base's empty
/// slot 0x00455850 elsewhere; CALL EDX at 0x007A067A and 0x007A06E0]
#[test]
fn a_placeables_movement_rate_effects_change_nothing() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    w.activity_mut(p).unwrap().active = true;
    let fade = fade_of(&w, p);
    let rate = |id: i32, kind: i32, by: f32| {
        let mut e = held(kind, DURATION_PERMANENT, 0, p, id);
        e.engine.set_floats(vec![0.0, by]);
        e
    };
    // (case, the effect handed)
    let cases = [
        ("a haste", rate(1, TYPE_MOVEMENT_RATE, 1.5)),
        ("a slow", rate(2, TYPE_MOVEMENT_RATE_DEBUFF, 0.5)),
        ("a negative debuff", rate(3, TYPE_MOVEMENT_RATE_DEBUFF, -3.0)),
    ];
    for (case, e) in cases {
        rule(&mut w, None, |f| {
            crate::game::effects::life::hold_effect(&mut f.game, p, e)
        });
        let o = object_of(&w, p);
        assert_eq!(
            (
                o.creature_data().and_then(|c| c.speed_multiplier),
                w.model_state(p).unwrap().fade_scale
            ),
            (None, fade),
            "{case}"
        );
    }
    assert!(list_of(&w, p).iter().all(|e| !e.invalid), "held all the same");
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, p, 1)
    });
    assert_eq!(speed_of(&w, p), None, "removed");
}

// The time.

/// When a holder's update brings a started temporary effect's elapsed time to its duration, the effects holder shall
/// immediately end it with REMOVE_EFFECT and drop it in that update. [`AgeEffect` 0x007A0B10, `CGameEffect::AddElapsed`
/// 0x0079F2A0, `EndEffect` 0x007A0A90, `RaiseRemoveEffect` 0x007A0840, the answer 1 at 0x007A0BF6]
#[test]
fn a_temporary_effect_ends_at_the_update_that_reaches_its_duration() {
    let (mut w, c) = holder("keeper");
    w.clock_mut().now = 10.0;
    update(&mut w, None, c);
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    let id = list_of(&w, c)[0].id.to_string();
    w.clock_mut().now = 14.9;
    assert!(update(&mut w, None, c).is_empty(), "short of its duration");
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false)]);
    w.clock_mut().now = 15.0;
    // REMOVE_EFFECT with the effect as its effect; GetHasEffects passes over it: it is invalid already.
    assert_eq!(
        update(&mut w, None, c),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert!(list_of(&w, c).is_empty(), "gone when that update returns");

    const S: i32 = 1000;
    const T: i32 = DURATION_TEMPORARY;
    struct Case {
        case: &'static str,
        duration_type: i32,
        duration_ms: i32,
        elapsed_ms: i32,
        step_ms: i32,
        after: Option<i32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 9] = [
        Case { case: "a permanent effect counts no time", duration_type: DURATION_PERMANENT, duration_ms: 0, elapsed_ms: 0, step_ms: 5 * S, after: Some(0) },
        Case { case: "an innate effect counts no time", duration_type: DURATION_INNATE, duration_ms: 0, elapsed_ms: 0, step_ms: 5 * S, after: Some(0) },
        Case { case: "a temporary effect is given the step", duration_type: T, duration_ms: 10 * S, elapsed_ms: 0, step_ms: 4 * S, after: Some(4 * S) },
        Case { case: "the step adds to the time before", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 4 * S, after: Some(9 * S) },
        Case { case: "a millisecond short it stays", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 5 * S - 1, after: Some(10 * S - 1) },
        Case { case: "the step that reaches it ends it", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 5 * S, after: None },
        Case { case: "a step past it ends it", duration_type: T, duration_ms: 10 * S, elapsed_ms: 5 * S, step_ms: 60 * S, after: None },
        Case { case: "no duration ends at the first update", duration_type: T, duration_ms: 0, elapsed_ms: 0, step_ms: 0, after: None },
        Case { case: "a save's elapsed past it ends at once", duration_type: T, duration_ms: 10 * S, elapsed_ms: 25 * S, step_ms: 0, after: None },
    ];
    for Case {
        case,
        duration_type,
        duration_ms,
        elapsed_ms,
        step_ms,
        after,
    } in cases
    {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        update(&mut w, None, c);
        *w.effects_mut(c).unwrap() = vec![EffectData {
            duration_ms,
            elapsed_ms,
            creator: c,
            ..fx(1, TYPE_DAMAGE, duration_type)
        }]
        .into();
        w.clock_mut().now += f64::from(step_ms) / f64::from(crate::ai::ai_slice::MS_PER_SECOND);
        update(&mut w, None, c);
        let left: Vec<i32> = list_of(&w, c).with_invalid().iter().map(|e| e.elapsed_ms).collect();
        assert_eq!(left, after.into_iter().collect::<Vec<i32>>(), "{case}");
    }
}

/// When a holder's update adds its step to a temporary effect, the effects holder shall immediately give the effect bar
/// the effect's duration less its elapsed time as the time left. [`CGameEffect::AddElapsed` 0x0079F2A0, ADD at
/// 0x0079F2A7]
#[test]
fn the_time_left_the_effect_bar_shows_is_the_duration_less_the_elapsed_time() {
    let mut w = World::default();
    let c = timed_holder(&mut w);
    w.clock_mut().now = 1.0;
    frame(&mut w, None);
    let effects = list_of(&w, c);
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
    w.clock_mut().now = 10.0;
    w.set_active(c, true);
    assert!(requested(&mut w, None).is_empty());
    assert!(
        update(&mut w, None, c).is_empty(),
        "inactive: the world's ten seconds are not the holder's"
    );
    w.clock_mut().now = 14.9;
    assert!(update(&mut w, None, c).is_empty());
    w.clock_mut().now = 15.0;
    assert_eq!(update(&mut w, None, c)[0], REMOVE_EFFECT_EVENT, "its own five seconds");

    // A placeable, whose own update takes its timer's step before its effects (`CCPlaceable::Update` 0x0074DA40).
    let (mut w, area) = world();
    let p = w.add(ObjectType::Placeable, "chest", "", area, Vec3::ZERO);
    w.activity_mut(p).unwrap().active = true;
    w.script_state_mut(p).unwrap().script = "keeper".into();
    update(&mut w, None, p);
    apply_kind(&mut w, None, p, TYPE_DAMAGE, DURATION_TEMPORARY, 5.0);
    w.set_active(p, false);
    assert!(requested(&mut w, None).is_empty());
    w.clock_mut().now = 10.0;
    assert!(
        update(&mut w, None, p).is_empty(),
        "an inactive placeable has no update"
    );
    w.set_active(p, true);
    assert!(requested(&mut w, None).is_empty());
    assert!(update(&mut w, None, p).is_empty(), "inactive: not the placeable's time");
    w.clock_mut().now = 14.9;
    assert!(update(&mut w, None, p).is_empty());
    w.clock_mut().now = 15.0;
    assert_eq!(
        update(&mut w, None, p)[0],
        REMOVE_EFFECT_EVENT,
        "the placeable's own five seconds"
    );

    // The holder's first update only sets its timer.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    *w.effects_mut(c).unwrap() = vec![fx(1, TYPE_DAMAGE, DURATION_TEMPORARY)].into();
    w.clock_mut().now = 60.0;
    update(&mut w, None, c);
    assert_eq!(list_of(&w, c).with_invalid()[0].elapsed_ms, 0, "the first update");

    // A conversation's participant, whose update returns before its timer is read; then the creature inactive.
    let mut w = World::default();
    let c = drawn(&mut w, "");
    w.set_dead_for_test(c, false);
    frame(&mut w, None);
    w.effects_mut(c).unwrap().push(fx(1, BARE, DURATION_TEMPORARY));
    w.clock_mut().now = 2.0;
    w.frozen.insert(c);
    frame(&mut w, None);
    assert_eq!(list_of(&w, c).len(), 1, "frozen: a participant's effect waits");
    w.frozen.clear();
    frame(&mut w, None);
    assert!(list_of(&w, c).is_empty(), "and ends at its first update after");
    let long = EffectData {
        duration_ms: 3000,
        ..fx(2, BARE, DURATION_TEMPORARY)
    };
    w.effects_mut(c).unwrap().push(long);
    w.set_active(c, false);
    w.clock_mut().now = 7.0;
    w.set_active(c, true);
    frame(&mut w, None);
    let effects = &list_of(&w, c);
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
    assert!(list_of(&w, c).is_empty(), "dropped at that update");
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
    let listed = list_of(w, holder).with_invalid();
    listed.iter().find(|e| e.id == id).map(|e| (e.started, e.elapsed_ms))
}

/// The holder's update `seconds` after the last, with `data` at hand.
fn update_after(w: &mut World, c: u32, seconds: f64, data: Option<&dyn Data>) {
    w.clock_mut().now += seconds;
    update(w, data, c);
}

/// While an effect's visual is made and not begun, the effects holder shall neither start the effect nor count its
/// time, nor drop it if it is instant. [`AgeEffect` 0x007A0B10: the start put off at 0x007A0B55 while
/// `IsVisualUnstarted` 0x0079F330 answers true, the time added to a started effect at 0x007A0B7A, 0x007A0C0B]
#[test]
fn an_effect_whose_visual_has_not_begun_waits() {
    let (mut w, c) = updated_creature();
    let id = rule(&mut w, None, |f| {
        crate::game::effects::engine_adds::add_conjure_effect(&mut f.game, c, 12, 7, 2000)
    })
    .0;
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
    let mut held_ints = vec![0; crate::game::effects::HELD.index() + 1];
    held_ints[crate::game::effects::HELD.index()] = 1;
    let instant = EffectData {
        engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: held_ints,
            ..Default::default()
        }),
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![12],
            ..Default::default()
        }),
        creator: c,
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INSTANT)
    };
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(&mut f.game, c, instant)
    });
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
    struct Case {
        name: String,
        held_effects: Vec<EffectData>,
        after: Vec<(i32, bool)>,
        told: bool,
    }
    #[rustfmt::skip]
    let mut cases: Vec<Case> = vec![
        Case { name: "the effect of the id is ended, the others left".to_string(), held_effects: two, after: vec![(ASKED, false), (OTHER, true)], told: true },
        Case { name: "type 3 is the scripts' at its removal".to_string(), held_effects: vec![fx(ASKED, 3, 3)], after: vec![(ASKED, false)], told: true },
        Case { name: "one ended already is not ended again".to_string(), held_effects: vec![ended_already], after: vec![(ASKED, false)], told: false },
        Case { name: "an id not held changes nothing".to_string(), held_effects: vec![fx(OTHER, BARE, 3)], after: vec![(OTHER, true)], told: false },
    ];
    for engine_type in [1, 2, 4, 6, 8, 9, 10, 11] {
        cases.push(Case {
            name: format!("the engine's type {engine_type} is ended and tells no script"),
            held_effects: vec![fx(ASKED, engine_type, DURATION_TEMPORARY)],
            after: vec![(ASKED, false)],
            told: false,
        });
    }
    for (duration_type, what) in [
        (DURATION_EQUIPPED, "equipped"),
        (DURATION_INNATE, "innate"),
        (DURATION_DEATH, "death"),
    ] {
        cases.push(Case {
            name: format!("an effect of the {what} duration type is spared"),
            held_effects: vec![fx(ASKED, TYPE_VISUAL_EFFECT, duration_type)],
            after: vec![(ASKED, true)],
            told: false,
        });
    }
    for Case {
        name,
        held_effects,
        after,
        told,
    } in cases
    {
        let (mut w, c) = holder("keeper");
        *w.effects_mut(c).unwrap() = held_effects.into();
        let log = rule(&mut w, None, |f| {
            crate::game::effects::life::remove_effect_by_id(&mut f.game, c, ASKED)
        })
        .1;
        assert_eq!(ids_valid(&w, c), after, "{name}");
        let expected: &[&str] = if told { &[REMOVE_EFFECT_EVENT] } else { &[] };
        assert_eq!(events(&log), expected, "{name}: the script");
    }
}

/// When a rule removes an effect by its id and the holder lists copies of it, the effects manager shall immediately
/// end each copy the filter passes on its own and stop that copy's visual, leaving a copy of duration type 4, 5 or 6
/// valid with its visual beside an ended one. [`SEffectsHolder::RemoveEffectById` 0x007A1740 through
/// `RemoveMatchingEffects` 0x007A0C90; `ForEachMatchingEffect` 0x0079F5D0 walks the list's pointers; `EndEffect`
/// 0x007A0A90 and `RemoveVisualEffect` 0x007A0150 are given the effect itself, 0x007A017E clearing its own handle]
#[test]
fn a_removal_by_id_ends_each_copy_of_the_id_on_its_own() {
    const ID: i32 = 1;
    const T: i32 = DURATION_TEMPORARY;
    const E: i32 = DURATION_EQUIPPED;
    struct Case {
        case: &'static str,
        durations: &'static [i32],
        /// Each copy after, in list order: (valid, its visual made).
        after: &'static [(bool, bool)],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "an equipped copy listed first: the timed one after it ends", durations: &[E, T], after: &[(true, true), (false, false)] },
        Case { case: "an equipped copy listed last: the timed one before it ends", durations: &[T, E], after: &[(false, false), (true, true)] },
        Case { case: "two timed copies: both end", durations: &[T, T], after: &[(false, false), (false, false)] },
    ];
    for Case { case, durations, after } in cases {
        let (mut w, c) = holder("");
        let copies: Vec<EffectData> = durations
            .iter()
            .map(|&duration_type| EffectData {
                visual: crate::game::effects::Visual::Made,
                ..fx(ID, TYPE_VISUAL_EFFECT, duration_type)
            })
            .collect();
        *w.effects_mut(c).unwrap() = copies.into();
        rule(&mut w, None, |f| {
            crate::game::effects::life::remove_effect_by_id(&mut f.game, c, ID)
        });
        let got: Vec<(bool, bool)> = w
            .effects(c)
            .unwrap()
            .with_invalid()
            .iter()
            .map(|e| (!e.invalid, e.visual.is_made()))
            .collect();
        assert_eq!(got, after, "{case}");
    }
}

/// When a holder's walk removes its effects and keeps them listed, the effects manager shall immediately stop the
/// visual of each copy of an id, both copies staying listed and valid. [`ForEachMatchingEffect` 0x0079F5D0 walks the
/// list's pointers, each once; `RemoveEffectKeep` 0x007A0C50; `RemoveVisualEffect` 0x007A0150]
#[test]
fn a_kept_removal_stops_the_visual_of_each_copy() {
    const ID: i32 = 1;
    let (mut w, c) = holder("");
    let copy = EffectData {
        visual: crate::game::effects::Visual::Made,
        ..fx(ID, TYPE_VISUAL_EFFECT, DURATION_TEMPORARY)
    };
    *w.effects_mut(c).unwrap() = vec![copy.clone(), copy].into();
    rule(&mut w, None, |f| {
        crate::game::effects::manager::for_each_matching_effect(
            &mut f.game,
            c,
            &EffectFilter::default(),
            Callback::RemoveKeep,
            Notify::Told,
        )
    });
    let got: Vec<(bool, bool)> = w
        .effects(c)
        .unwrap()
        .with_invalid()
        .iter()
        .map(|e| (!e.invalid, e.visual.is_made()))
        .collect();
    assert_eq!(got, [(true, false), (true, false)]);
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
    struct Case {
        case: &'static str,
        held_effects: &'static [(i32, i32, i32)],
        filter: Filter,
        include_protected: bool,
        ended: &'static [i32],
    }
    #[rustfmt::skip]
    let cases: [Case; 11] = [
        Case { case: "the id asked", held_effects: &[(1, 1013, T), (2, 1013, T)], filter: id_2, include_protected: false, ended: &[2] },
        Case { case: "an id one off is not it", held_effects: &[(6, 1013, T), (8, 1013, T)], filter: id_7, include_protected: false, ended: &[] },
        Case { case: "a type that is the id asked is no id", held_effects: &[(6, 7, T)], filter: id_7, include_protected: false, ended: &[] },
        Case { case: "the type asked, not its neighbours", held_effects: &[(1, 1013, T), (2, 1014, T), (3, 1015, T)], filter: type_1014, include_protected: false, ended: &[2] },
        Case { case: "an excluded type is spared", held_effects: &[(1, 1013, T), (2, 1014, T)], filter: not_1014, include_protected: false, ended: &[1] },
        Case { case: "the duration type asked", held_effects: &[(1, 1013, T), (2, 1013, 3)], filter: temporary, include_protected: false, ended: &[1] },
        Case { case: "excluded duration types are spared", held_effects: &[(1, 1013, 1), (2, 1013, T), (3, 1013, 3)], filter: neither, include_protected: false, ended: &[2] },
        Case { case: "the protected are spared unless asked", held_effects: &[(1, 1013, 4), (2, 1013, 5), (3, 1013, 6), (4, 1013, T)], filter: all, include_protected: false, ended: &[4] },
        Case { case: "asked, the protected are ended too", held_effects: &[(1, 1013, 4), (2, 1013, 5), (3, 1013, 6)], filter: all, include_protected: true, ended: &[1, 2, 3] },
        Case { case: "asked, what the caller's filter refuses stays", held_effects: &[(1, 1013, T), (2, 1013, T), (3, 1013, 4)], filter: id_2, include_protected: true, ended: &[2] },
        Case { case: "not asked, what the filter refuses stays", held_effects: &[(1, 1013, T), (2, 1013, T), (3, 1013, 4)], filter: id_2, include_protected: false, ended: &[2] },
    ];
    for Case {
        case,
        held_effects,
        filter,
        include_protected,
        ended,
    } in cases
    {
        let (mut w, c) = holder("");
        let list: Vec<EffectData> = held_effects.iter().map(|&(id, kind, dt)| fx(id, kind, dt)).collect();
        *w.effects_mut(c).unwrap() = list.into();
        rule(&mut w, None, |f| {
            crate::game::effects::life::remove_matching_effects(&mut f.game, c, filter(), include_protected)
        });
        let after: Vec<(i32, bool)> = held_effects
            .iter()
            .map(|&(id, _, _)| (id, !ended.contains(&id)))
            .collect();
        assert_eq!(ids_valid(&w, c), after, "{case}");
    }
}

/// A case of the walk: the alphas' validity, the filter, the step at each match; then the list after as (id, valid),
/// the fade, and whether the holder was told its effects changed (none where the case does not ask it).
struct Walk {
    case: &'static str,
    validity: &'static [bool],
    filter: Filter,
    step: Callback,
    after: &'static [(i32, bool)],
    fade: f32,
    changed: Option<bool>,
}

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
    #[rustfmt::skip]
    let cases = [
        Walk { case: "a valid one is ended and dropped", validity: &[true], filter: all, step: RemoveAndDrop, after: &[], fade: 1.0, changed: Some(true) },
        Walk { case: "an ended one is dropped, its handler not run again", validity: &[false], filter: all, step: RemoveAndDrop, after: &[], fade: 0.5, changed: Some(true) },
        Walk { case: "an ended and a valid one go", validity: &[false, true], filter: all, step: RemoveAndDrop, after: &[], fade: 1.0, changed: Some(true) },
        Walk { case: "one the filter refuses stays", validity: &[true, true, true], filter: not_2, step: RemoveAndDrop, after: &[(2, true)], fade: 0.5, changed: Some(true) },
        Walk { case: "a filter refusing all changes nothing", validity: &[true, true], filter: id_9, step: RemoveAndDrop, after: &[(1, true), (2, true)], fade: 0.5, changed: Some(false) },
        Walk { case: "no effects: nothing done", validity: &[], filter: all, step: RemoveAndDrop, after: &[], fade: 0.5, changed: Some(false) },
        Walk { case: "the invalid word set picks an ended one", validity: &[false, true], filter: ended, step: RemoveAndDrop, after: &[(2, true)], fade: 0.5, changed: Some(true) },
        Walk { case: "the invalid word clear picks a valid one", validity: &[false, true], filter: valid, step: RemoveAndDrop, after: &[(1, false)], fade: 1.0, changed: Some(true) },
        Walk { case: "an apply's step keeps it listed", validity: &[true], filter: all, step: Apply, after: &[(1, true)], fade: 0.5, changed: None },
        Walk { case: "a kept removal keeps it listed, valid", validity: &[true], filter: all, step: RemoveKeep, after: &[(1, true)], fade: 1.0, changed: Some(true) },
    ];
    for Walk {
        case,
        validity,
        filter,
        step,
        after,
        fade,
        changed,
    } in cases
    {
        let (mut w, c) = alphas(validity);
        rule(&mut w, None, |f| {
            crate::game::effects::manager::for_each_matching_effect(&mut f.game, c, &filter(), step, Notify::Told)
        });
        let o = object_of(&w, c);
        assert_eq!(ids_valid(&w, c), after, "{case}");
        assert_eq!(w.model_state(c).unwrap().fade_scale, fade, "{case}: the fade");
        if let Some(changed) = changed {
            assert_eq!(
                crate::test_support::creature_data(o).timers.effects_dirty,
                changed,
                "{case}: the holder told"
            );
        }
    }
}

/// If a walk's earlier step leaves a later effect outside the walk's filter, then the effects manager shall never drop
/// that effect in the walk: it stays listed and valid, its visual told to the host once. [`MatchesAll` CALL 0x0079F659
/// inside the loop; `RemoveDeathEffectHandler` 0x007A1410 starting the innate visual again]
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
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![VISUAL],
            ..Default::default()
        }),
        ..fx(1, TYPE_VISUAL_EFFECT, DURATION_INNATE)
    };
    *w.effects_mut(c).unwrap() = vec![death, crust].into();
    let stopped = |e: &EffectData| e.kind == TYPE_DEATH || !e.visual.is_made();
    let filter = EffectFilter::default().require(Test::When(&stopped));
    rule(&mut w, None, |f| {
        crate::game::effects::manager::for_each_matching_effect(
            &mut f.game,
            c,
            &filter,
            Callback::RemoveAndDrop,
            Notify::Quiet,
        )
    });
    assert_eq!(w.visuals.shown(), [(c, 1, VISUAL)], "the death's end showed the crust");
    assert_eq!(ids_valid(&w, c), [(1, true)], "so the crust no longer passed: it stays");
}

/// When a holder is emptied quietly, the effects manager shall immediately take every effect off its list, the
/// protected too, running each valid one's handler and no REMOVE_EFFECT. [`RemoveAllEffectsAndDropQuiet` 0x007A16F0;
/// `RemoveAllEffectsAndDrop` 0x007A1570 with `RemoveEffectAndDrop` 0x007A0C20]
#[test]
fn a_quiet_drop_empties_the_holder() {
    let protected = [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH, DURATION_TEMPORARY];
    struct Case {
        case: &'static str,
        validity: &'static [bool],
        fade: f32,
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "valid ones' handlers run", validity: &[true, true, true, true], fade: 1.0 },
        Case { case: "ended ones' handlers are not run again", validity: &[false, false], fade: 0.5 },
    ];
    for Case { case, validity, fade } in cases {
        let (mut w, c) = alphas(validity);
        for (e, dt) in w.effects_mut(c).unwrap().iter_mut().zip(protected) {
            e.duration_type = dt;
        }
        rule(&mut w, None, |f| {
            crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c)
        });
        assert!(ids_valid(&w, c).is_empty(), "{case}");
        assert_eq!(fade_of(&w, c), fade, "{case}");
    }
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
    let log = rule(&mut w, None, |f| {
        crate::game::effects::suspend::remove_all_effects_and_drop_quiet(&mut f.game, c)
    })
    .1;
    assert!(log.is_empty(), "no REMOVE_EFFECT: {log:?}");
    assert!(list_of(&w, c).is_empty(), "an innate one too");
}

// A summon's link, as the interface asks it.

/// A summon link (type 0x3F1) holding the objects given.
fn link(id: i32, objects: Vec<u32>) -> EffectData {
    EffectData {
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            objects,
            ..Default::default()
        }),
        ..fx(id, crate::game::effects::holder::SUMMON_LINK, DURATION_PERMANENT)
    }
}

/// When the interface asks a creature's summon link object, the effects holder shall answer the first object of its one
/// summon link, and OBJECT_INVALID for no link, two, or one without objects. [`CCCreature::GetSummonEffectObject`
/// 0x006BCE50: 0x006BCEF9, 0x006BCF04, 0x006BCF18; `CDataArrays::GetObject` 0x00A5A2B0 past the end, 0x00A5A2D9]
#[test]
fn a_summons_link_object_is_its_one_links_first_object() {
    use crate::game::effects::holder::summon_effect_object;
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        answer: u32,
    }
    #[rustfmt::skip]
    let cases: [Case; 5] = [
        Case { case: "one link among others", effects: vec![fx(2, 4, 3), link(1, vec![42, 7]), fx(3, 5, 3)], answer: 42 },
        Case { case: "no link", effects: vec![fx(2, 4, 3)], answer: OBJECT_INVALID },
        Case { case: "no effects", effects: vec![], answer: OBJECT_INVALID },
        Case { case: "two links", effects: vec![link(1, vec![42]), link(2, vec![43])], answer: OBJECT_INVALID },
        Case { case: "one link without objects", effects: vec![link(1, vec![])], answer: OBJECT_INVALID },
    ];
    for Case { case, effects, answer } in cases {
        assert_eq!(summon_effect_object(&effects), answer, "{case}");
    }
}

/// When the interface opens its screens in the GUI mode on a summoned controlled pool member, the effects holder shall
/// have them opened on its link's object, and on the creature itself otherwise. [`SelectDefaultCharacter` 0x0060C890:
/// 0x0060C8F2, 0x0060C902, 0x0060C906-0x0060C910; `RefreshPoolMemberState` 0x006BBCB0: 0x006BBE89]
#[test]
fn a_summons_screens_open_on_its_links_object() {
    use crate::game::effects::holder::{is_summoned_creature, summon_redirect};
    const SUMMON: u32 = 7;
    struct Case {
        case: &'static str,
        effects: Vec<EffectData>,
        in_pool: bool,
        gui_mode: bool,
        redirected: Option<u32>,
    }
    #[rustfmt::skip]
    let cases: [Case; 9] = [
        Case { case: "a summon in the GUI mode", effects: vec![link(1, vec![42])], in_pool: true, gui_mode: true, redirected: Some(42) },
        Case { case: "outside the GUI mode", effects: vec![link(1, vec![42])], in_pool: true, gui_mode: false, redirected: None },
        Case { case: "out of the pool", effects: vec![link(1, vec![42])], in_pool: false, gui_mode: true, redirected: None },
        Case { case: "no link", effects: vec![], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "no link but another effect", effects: vec![fx(1, 4, 3)], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "two links", effects: vec![link(1, vec![42]), link(2, vec![43])], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "a link naming the creature itself", effects: vec![link(1, vec![SUMMON])], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "a link without objects", effects: vec![link(1, vec![])], in_pool: true, gui_mode: true, redirected: None },
        Case { case: "a link to OBJECT_INVALID", effects: vec![link(1, vec![OBJECT_INVALID])], in_pool: true, gui_mode: true, redirected: None },
    ];
    for Case {
        case,
        effects,
        in_pool,
        gui_mode,
        redirected,
    } in cases
    {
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

// The set-up and rows these requirements alone use.

/// EffectAreaOfEffect(1, script, 0) on a creature and the script name its effect keeps in string 0: the name lower-cased,
/// then ECString::ReplaceFirst (0x004C2FC0, called at 0x00662765 with ".ncs", "" and start 0) on it.
fn aoe_script_kept(script: &str) -> String {
    let mut world = World::default();
    let c = world.add(ObjectType::Creature, "c", "c", world.module(), Vec3::ZERO);
    let stack = run(
        &mut world,
        None,
        c,
        vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Resource(Arc::from(script))),
            Op::Const(Value::Int(1)),
            Op::Action {
                command: EFFECT_AREA_OF_EFFECT,
                args: 3,
            },
            Op::Retn,
        ],
    )
    .0;
    let e = effect_of(&stack[0]);
    assert_eq!(e.script.strings().len(), 1);
    e.script.strings()[0].clone()
}

/// effects.gda's CameraFollow, set on rows 1014 and 10.
const FOLLOW_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[(136, "CameraFollow", 1014, 1), (136, "CameraFollow", 10, 1)],
    ..crate::test_support::Tables::NONE
};

/// A creature that has had its first update, holding a temporary effect of 4 s (ability 7) none of which has elapsed.
fn timed_holder(world: &mut World) -> u32 {
    let c = drawn(world, "");
    frame(world, None);
    let mut timed = held(1014, DURATION_TEMPORARY, 7, c, 1);
    timed.duration_ms = 4000;
    *world.effects_mut(c).unwrap() = vec![timed].into();
    c
}
