//! Script effect constructors, fields, and type data.

use super::*;
use crate::game::effects::{TYPE_AOE, TYPE_DECREASE_PROPERTY, TYPE_IMPACT};
use crate::scripting::commands::names::{
    EFFECT_AREA_OF_EFFECT, EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY_HOSTILE, GET_CURRENT_EFFECT,
    GET_EFFECT_CREATOR, GET_EFFECT_INTEGER, GET_EFFECT_TYPE, IS_EFFECT_VALID, PRINT_INTEGER, SET_EFFECT_ENGINE_VECTOR,
};

/// EffectAreaOfEffect(1, script, 0) on a creature and the script name its effect keeps in string 0: the name
/// lower-cased, then ECString::ReplaceFirst (0x004C2FC0, called at 0x00662765 with ".ncs", "" and start 0) on it.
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
    struct Case {
        case: &'static str,
        e: Value,
        id: i32,
        valid: i32,
    }

    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "", w.module(), Vec3::ZERO);
    let first = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let second = cmd(&mut w, None, c, EFFECT, &[I(BARE)]).0.remove(0);
    let none = cmd(&mut w, None, c, EFFECT, &[I(0)]).0.remove(0);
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
    struct Case {
        case: &'static str,
        kind: i32,
        read: (i32, i32, i32),
    }

    /// The row of effects.gda with no Animation.
    const NO_ANIMATION_ROW: i32 = 1300;
    /// effects.gda (m2da 0x88): each row's Priority, Animation and Flags are its number plus 1, 2 and 3; the row
    /// `NO_ANIMATION_ROW` has no Animation cell.
    struct EffectRows;
    impl Data for EffectRows {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table != crate::tables::TABLE_EFFECTS {
                return None;
            }
            match column {
                "Priority" => Some(row + 1),
                "Animation" if row != NO_ANIMATION_ROW => Some(row + 2),
                "Flags" => Some(row + 3),
                _ => None,
            }
        }
    }
    let first = crate::game::effects::LAST_NATIVE + 1;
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
    const EFFECTS: i32 = crate::tables::TABLE_EFFECTS;
    /// effects.gda's BConsiderHostile: 1, -1, 2 and 0 at rows 1058 to 1060 and 1012, row 1061 without the cell; another
    /// table holds a 1 at row 1012.
    const HOSTILE: Tables = Tables {
        ints: &[
            (EFFECTS, "BConsiderHostile", 1058, 1),
            (EFFECTS, "BConsiderHostile", 1059, -1),
            (EFFECTS, "BConsiderHostile", 1060, 2),
            (EFFECTS, "BConsiderHostile", 1012, 0),
            (EFFECTS, "Other", 1061, 1),
            (ANY, "BConsiderHostile", 1012, 1),
        ],
        ..Tables::NONE
    };
    struct Case {
        case: &'static str,
        data: Option<&'static dyn Data>,
        kind: i32,
        answer: bool,
    }
    #[rustfmt::skip]
    let cases: [Case; 8] = [
        Case { case: "a 1 is hostile", data: Some(&HOSTILE), kind: 1058, answer: true },
        Case { case: "a -1 is hostile", data: Some(&HOSTILE), kind: 1059, answer: true },
        Case { case: "a 2 is hostile", data: Some(&HOSTILE), kind: 1060, answer: true },
        Case { case: "a 0 is not, whatever another table holds", data: Some(&HOSTILE), kind: 1012, answer: false },
        Case { case: "a row without the cell is not", data: Some(&HOSTILE), kind: 1061, answer: false },
        Case { case: "a type with no row is not", data: Some(&HOSTILE), kind: 77, answer: false },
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
            crate::game::effects::queries::considers_hostile(data.unwrap_or(&crate::game::NO_TABLES), kind),
            answer,
            "{case}"
        );
    }
}
