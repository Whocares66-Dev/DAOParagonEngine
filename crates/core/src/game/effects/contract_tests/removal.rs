//! The effects' requirements: what a removal ends and what it spares, by a script's command (by parameters, all at
//! once, by handle, by creator, an item's visual effects), by an ability's use's end and by a holder's update.

use super::*;
use crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER;
use crate::game::effects::{DURATION_EQUIPPED, TABLE_EFFECTS};
use crate::scripting::commands::names::{
    REMOVE_ALL_ITEM_VISUAL_EFFECTS, REMOVE_EFFECTS_BY_CREATOR, REMOVE_ITEM_VISUAL_EFFECT,
};
/// The first and last ability `EffectMatcher::AbilityIsInjury` (0x00651850) counts as an injury: above 500000 (JLE at
/// 0x0065185C) and below 0x7A184 (JGE at 0x00651863).
const FIRST_INJURY: i32 = 500_001;
const LAST_INJURY: i32 = 500_099;
/// Fixture: an ability inside the injuries' range.
const INJURY: i32 = 500_050;

/// `RemoveAllEffects(o, bIgnoreInjuries, bDeath)` with `data` at hand: what the scripts printed.
fn remove_all(w: &mut World, data: Option<&dyn Data>, o: u32, ignore_injuries: bool, death: bool) -> Vec<String> {
    let args = [
        Value::Object(o),
        Value::Int(ignore_injuries.into()),
        Value::Int(death.into()),
    ];
    cmd(w, data, o, REMOVE_ALL_EFFECTS, &args).1
}

/// When a script removes effects by parameters, all at once or by handle, the effects holder shall immediately leave
/// every effect of duration type 4, 5 or 6 listed and valid. [RemoveMatchingEffects 0x007A0C90, REMOVEEFFECT
/// 0x00674590]
#[test]
fn a_removal_spares_the_duration_types_4_5_and_6() {
    // (case, the removal)
    let cases: [(&str, fn(&mut World, u32)); 4] = [
        ("by parameters", |w, c| {
            remove_kind(w, c, 0);
        }),
        ("all at once", |w, c| {
            remove_all(w, None, c, false, false);
        }),
        ("all at once, injuries and death asked", |w, c| {
            remove_all(w, None, c, true, true);
        }),
        ("by each handle", |w, c| {
            for handle in get_effects(w, c) {
                remove_handle(w, c, handle);
            }
        }),
    ];
    for (case, removal) in cases {
        let (mut w, c) = holder("");
        for duration_type in [DURATION_PERMANENT, DURATION_4] {
            apply_kind(&mut w, None, c, TYPE_DAMAGE, duration_type, 0.0);
        }
        apply_visual(&mut w, c, VISUAL, DURATION_INNATE);
        apply_kind(&mut w, None, c, TYPE_DEATH, DURATION_DEATH, 0.0);
        removal(&mut w, c);
        let left: Vec<i32> = effect_on(&w, c).iter().map(|e| e.duration_type).collect();
        assert_eq!(left, [DURATION_4, DURATION_INNATE, DURATION_DEATH], "{case}");
    }
    // A handle whose own duration type is 5 or 6 removes nothing, though its id is a listed effect's (0x00674590).
    for duration_type in [DURATION_INNATE, DURATION_DEATH] {
        let (mut w, c) = holder("keeper");
        apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
        let id = list_of(&w, c)[0].id;
        let handle = Value::Engine(Engine {
            kind: crate::game::effects::EFFECT,
            id: w.keep(EngineData::Effect(EffectData {
                id,
                duration_type,
                ..EffectData::default()
            })),
        });
        assert!(
            remove_handle(&mut w, c, handle).is_empty(),
            "a handle of duration type {duration_type}"
        );
        assert_eq!(
            listed(&w, c),
            [(TYPE_DAMAGE, false)],
            "a handle of duration type {duration_type}"
        );
    }
}

/// When a script removes an effect by its handle, the effects holder shall immediately run REMOVE_EFFECT for it once; a
/// later removal of the ended effect, by handle or by filter, shall run none. [REMOVEEFFECT 0x00674590, EndEffect
/// 0x007A0A90]
#[test]
fn removing_an_effect_by_its_handle_runs_remove_effect_once() {
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    let id = list_of(&w, c)[0].id.to_string();
    let handle = get_effects(&mut w, c).remove(0);
    assert_eq!(
        remove_handle(&mut w, c, handle.clone()),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, true)]);
    assert!(remove_handle(&mut w, c, handle).is_empty(), "by handle again: no event");
    assert!(remove_kind(&mut w, c, TYPE_DAMAGE).is_empty(), "by filter: no event");
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, true)]);
}

/// When a script removes all effects with bIgnoreInjuries, the effects holder shall immediately spare each effect whose
/// ability is from 500001 to 500099. [RemoveAllEffects 0x00673AB0, AbilityIsInjury 0x00651850]
#[test]
fn removing_all_effects_with_injuries_ignored_spares_an_injury() {
    struct Case {
        case: &'static str,
        kind: i32,
        ability: i32,
        ignore_injuries: bool,
        spared: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "an injury is spared", kind: PLAIN, ability: INJURY, ignore_injuries: true, spared: true },
        Case { case: "another ability goes", kind: PLAIN, ability: 7, ignore_injuries: true, spared: false },
        Case { case: "the first injury is spared", kind: PLAIN, ability: FIRST_INJURY, ignore_injuries: true, spared: true },
        Case { case: "the last injury is spared", kind: PLAIN, ability: LAST_INJURY, ignore_injuries: true, spared: true },
        Case { case: "the one below the first goes", kind: PLAIN, ability: FIRST_INJURY - 1, ignore_injuries: true, spared: false },
        Case { case: "the one past the last goes", kind: PLAIN, ability: LAST_INJURY + 1, ignore_injuries: true, spared: false },
        Case { case: "a negative injury number goes", kind: PLAIN, ability: -INJURY, ignore_injuries: true, spared: false },
        Case { case: "-1 goes", kind: PLAIN, ability: -1, ignore_injuries: true, spared: false },
        Case { case: "0 goes", kind: PLAIN, ability: 0, ignore_injuries: true, spared: false },
        Case { case: "the least int goes", kind: PLAIN, ability: i32::MIN, ignore_injuries: true, spared: false },
        Case { case: "the type is not the ability", kind: INJURY, ability: 7, ignore_injuries: true, spared: false },
        Case { case: "without the flag an injury goes", kind: PLAIN, ability: INJURY, ignore_injuries: false, spared: false },
        Case { case: "without the flag the first injury goes", kind: PLAIN, ability: FIRST_INJURY, ignore_injuries: false, spared: false },
    ];
    for Case {
        case,
        kind,
        ability,
        ignore_injuries,
        spared,
    } in cases
    {
        let (mut w, c) = holder("");
        w.get_mut(c).unwrap().effects = vec![held(kind, DURATION_PERMANENT, ability, c, FIRST_ID)].into();
        remove_all(&mut w, None, c, ignore_injuries, false);
        assert_eq!(valid_ids(&w, c) == [FIRST_ID], spared, "{case}");
    }
}

/// effects.gda's IgnoreDeath cells for the death removal's cases, and cells elsewhere it passes over: 1 for 1014, -1
/// for 1016, 2 for 1017, 0 for 1018; 1013 has BConsiderHostile set and an IgnoreDeath only in another table.
const IGNORE_DEATH: Tables = Tables {
    ints: &[
        (TABLE_EFFECTS, "IgnoreDeath", 1014, 1),
        (TABLE_EFFECTS, "IgnoreDeath", 1016, -1),
        (TABLE_EFFECTS, "IgnoreDeath", 1017, 2),
        (TABLE_EFFECTS, "IgnoreDeath", 1018, 0),
        (TABLE_EFFECTS, "BConsiderHostile", PLAIN, 1),
        (crate::TABLE_APPEARANCE, "IgnoreDeath", PLAIN, 1),
    ],
    ..Tables::NONE
};

/// When a script removes all effects with bDeath, the effects holder shall immediately spare each effect whose type's
/// effects.gda IgnoreDeath is not 0, a missing table or cell reading 0. [RemoveAllEffects 0x00673AB0 at 0x00673B66,
/// IgnoreDeathIs 0x00651830, `GetIgnoreDeath` 0x00A653A0, GetEffectsTableInt 0x00A65260: 0x00A6526A, 0x00A6527B,
/// 0x00A65282, 0x00A65294]
#[test]
fn removing_all_effects_for_a_death_spares_a_type_that_ignores_death() {
    struct Case {
        case: &'static str,
        kind: i32,
        ability: i32,
        tables: bool,
        death: bool,
        spared: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "IgnoreDeath 1 is spared", kind: 1014, ability: 0, tables: true, death: true, spared: true },
        Case { case: "IgnoreDeath -1 is spared", kind: 1016, ability: 0, tables: true, death: true, spared: true },
        Case { case: "IgnoreDeath 2 is spared", kind: 1017, ability: 0, tables: true, death: true, spared: true },
        Case { case: "IgnoreDeath 0 goes", kind: 1018, ability: 0, tables: true, death: true, spared: false },
        Case { case: "a type with no cell goes", kind: 1015, ability: 0, tables: true, death: true, spared: false },
        Case { case: "with no tables every type goes", kind: 1014, ability: 0, tables: false, death: true, spared: false },
        Case { case: "the row is the type's, not the ability's", kind: PLAIN, ability: 1014, tables: true, death: true, spared: false },
        Case { case: "another table's IgnoreDeath counts for nothing", kind: PLAIN, ability: 0, tables: true, death: true, spared: false },
        Case { case: "without bDeath IgnoreDeath -1 goes", kind: 1016, ability: 0, tables: true, death: false, spared: false },
        Case { case: "without bDeath IgnoreDeath 1 goes", kind: 1014, ability: 0, tables: true, death: false, spared: false },
    ];
    for Case {
        case,
        kind,
        ability,
        tables,
        death,
        spared,
    } in cases
    {
        let (mut w, c) = holder("");
        w.get_mut(c).unwrap().effects = vec![held(kind, DURATION_PERMANENT, ability, c, FIRST_ID)].into();
        let data: Option<&dyn Data> = if tables { Some(&IGNORE_DEATH) } else { None };
        remove_all(&mut w, data, c, false, death);
        assert_eq!(valid_ids(&w, c) == [FIRST_ID], spared, "{case}");
    }
}

/// When a script removes all effects with both bIgnoreInjuries and bDeath, the effects holder shall immediately end
/// only the effects neither flag spares. [RemoveAllEffects 0x00673AB0: 0x00673B75, 0x00673BAC; MatchesAll 0x00A64770]
#[test]
fn removing_all_effects_with_both_flags_ends_what_neither_spares() {
    let (mut w, c) = holder("");
    w.get_mut(c).unwrap().effects = vec![
        held(PLAIN, DURATION_PERMANENT, INJURY, c, 1),
        held(1014, DURATION_PERMANENT, 7, c, 2),
        held(PLAIN, DURATION_PERMANENT, 7, c, 3),
        held(1014, DURATION_PERMANENT, INJURY, c, 4),
    ]
    .into();
    remove_all(&mut w, Some(&IGNORE_DEATH), c, true, true);
    assert_eq!(
        valid_ids(&w, c),
        [1, 2, 4],
        "an injury, a type that ignores death, and both stay"
    );
}

/// The effects the removals by parameters and by creator are asked over: one of each protected duration type, an injury
/// and one of a negative ability, all made by `creator`.
fn removal_set(creator: u32) -> Vec<EffectData> {
    vec![
        held(PLAIN, DURATION_PERMANENT, 0, creator, 1),
        held(PLAIN, DURATION_4, 0, creator, 2),
        held(PLAIN, DURATION_INNATE, 0, creator, 3),
        held(PLAIN, DURATION_DEATH, 0, creator, 4),
        held(PLAIN, DURATION_TEMPORARY, INJURY, creator, 5),
        held(PLAIN, DURATION_PERMANENT, -5, creator, 6),
    ]
}

/// When a script removes effects by parameters, the effects holder shall immediately take an ability of 0 or below as
/// any ability and any other exactly. [`ScriptCommand::REMOVEEFFECTSBYPARAMETERS` 0x00673940: `AbilityIs` pushed only
/// for an ability above 0, `TypeIs` for a type not 0, `CreatorIs` for a creator not -1]
#[test]
fn removing_by_parameters_takes_an_ability_of_0_or_below_as_any() {
    struct Case {
        case: &'static str,
        ability: i32,
        left: &'static [i32],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "0 is any", ability: 0, left: &[2, 3, 4] },
        Case { case: "a negative ability is any", ability: -5, left: &[2, 3, 4] },
        Case { case: "a positive ability exactly", ability: INJURY, left: &[1, 2, 3, 4, 6] },
    ];
    for Case { case, ability, left } in cases {
        let (mut w, c) = holder("");
        w.get_mut(c).unwrap().effects = removal_set(c).into();
        let args = [
            Value::Object(c),
            Value::Int(0),
            Value::Int(ability),
            Value::Object(OBJECT_INVALID),
        ];
        cmd(&mut w, None, c, REMOVE_EFFECTS_BY_PARAMETERS, &args);
        assert_eq!(valid_ids(&w, c), left, "{case}");
    }
}

/// When a script removes effects by creator, the effects manager shall immediately end the creator's effects on the
/// holders of the creator's area alone, an ability of 0 any and any other exactly. [RemoveEffectsByCreator 0x00674690]
#[test]
fn removing_by_creator_ends_the_creators_effects_in_its_area() {
    struct Case {
        case: &'static str,
        ability: i32,
        left: &'static [i32],
    }
    #[rustfmt::skip]
    let cases: [Case; 2] = [
        Case { case: "a negative ability exactly", ability: -5, left: &[1, 2, 3, 4, 5] },
        Case { case: "0 is any", ability: 0, left: &[2, 3, 4] },
    ];
    for Case { case, ability, left } in cases {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = removal_set(c).into();
        w.get_mut(far).unwrap().effects = removal_set(c).into();
        cmd(
            &mut w,
            None,
            c,
            REMOVE_EFFECTS_BY_CREATOR,
            &[Value::Object(c), Value::Int(ability)],
        );
        assert_eq!(valid_ids(&w, c), left, "{case}");
        assert_eq!(
            valid_ids(&w, far).len(),
            6,
            "{case}: another area's holder keeps them all"
        );
    }
}

/// When a script removes effects by creator, the effects manager shall stop the ended effects' visuals in this order:
/// the holders of the creator's area by ascending x. [RemoveEffectsByCreator 0x00674690, the area's list +0x690 at
/// 0x0067471F]
#[test]
fn removing_by_creator_stops_the_visuals_holder_by_holder_in_x_order() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::new(9.0, 0.0, 0.0));
    let right = w.add(ObjectType::Creature, "r", "", area, Vec3::new(5.0, 0.0, 0.0));
    let left = w.add(ObjectType::Creature, "l", "", area, Vec3::new(1.0, 0.0, 0.0));
    for (holder, id) in [(right, FIRST_ID), (left, SECOND_ID)] {
        let mut e = held(SCRIPTED_TYPE, DURATION_PERMANENT, 0, c, id);
        e.engine.set_ints(vec![0, 0, START_ROW]);
        e.visual = Visual::Made;
        w.get_mut(holder).unwrap().effects.push(e);
    }
    cmd(
        &mut w,
        None,
        c,
        REMOVE_EFFECTS_BY_CREATOR,
        &[Value::Object(c), Value::Int(0)],
    );
    assert_eq!(w.visuals.stops(), [(left, SECOND_ID, false), (right, FIRST_ID, false)]);
    assert!(effect_on(&w, left).is_empty() && effect_on(&w, right).is_empty());
}

/// When an ability's use ends, the effects holder shall immediately end its visual effects whose engine int 2 is the
/// use's row and whose ability is the use's, 0 and negatives no wildcard. [0x00746BA0, AbilityIs 0x006517F0, VfxIs
/// 0x00742D10]
#[test]
fn a_uses_end_ends_its_own_visual_effects_of_its_row() {
    struct Case {
        case: &'static str,
        effects: &'static [(i32, i32, i32, i32)],
        row: i32,
        ability: i32,
        left: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "the use's own row and ability", effects: &[(1, 7, 12, 0), (2, 8, 12, 0), (3, 7, 13, 0)], row: 12, ability: 7, left: &[2, 3] },
        Case { case: "an ability none has", effects: &[(1, 7, 12, 0), (2, 8, 12, 0)], row: 12, ability: 9, left: &[1, 2] },
        Case { case: "ability 0 is only 0", effects: &[(1, 0, 12, 0), (2, 7, 12, 0), (3, -1, 12, 0)], row: 12, ability: 0, left: &[2, 3] },
        Case { case: "a negative ability is its own", effects: &[(1, 0, 12, 0), (2, 7, 12, 0), (3, -1, 12, 0)], row: 12, ability: -1, left: &[1, 2] },
        Case { case: "the engine int 2 equal to the row", effects: &[(1, 7, 12, 12), (2, 7, 13, 13), (3, 7, 12, 12)], row: 12, ability: 7, left: &[2] },
        Case { case: "the script int 0 is not the row", effects: &[(1, 7, 13, 12), (2, 7, 12, 99)], row: 12, ability: 7, left: &[1] },
    ];
    for Case {
        case,
        effects,
        row,
        ability,
        left,
    } in cases
    {
        let held_visuals = effects
            .iter()
            .map(|&(id, a, engine, script)| visual(id, a, engine, script));
        let (mut w, c) = holding(held_visuals.collect());
        rule(&mut w, None, |f| {
            crate::game::effects::engine_adds::remove_visual_effects(&mut f.game, c, row, ability)
        });
        assert_eq!(valid_ids(&w, c), left, "{case}");
    }
}

/// When a holder's update ends a temporary effect, the effects holder shall immediately run its REMOVE_EFFECT with the
/// instant effects listed before it dropped and those listed after it still held. [EffectsManager::Update 0x007A1500,
/// AgeEffect 0x007A0B10: 0x007A0BAC, 0x007A0C02]
#[test]
fn an_ending_effects_remove_effect_sees_the_instant_effects_after_it_and_none_before() {
    struct Case {
        case: &'static str,
        before: bool,
        after: bool,
        has_effects: &'static str,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "an instant effect after it is still listed", before: false, after: true, has_effects: "1" },
        Case { case: "one before it was dropped at its own turn", before: true, after: false, has_effects: "0" },
        Case { case: "none but it", before: false, after: false, has_effects: "0" },
    ];
    for Case {
        case,
        before,
        after,
        has_effects,
    } in cases
    {
        let mut w = World::default();
        let keeper = drawn(&mut w, "keeper");
        let mut effects = Vec::new();
        if before {
            effects.push(held(TYPE_DAMAGE, DURATION_INSTANT, 0, keeper, 2));
        }
        effects.push(held(TYPE_DAMAGE, DURATION_TEMPORARY, 0, keeper, FIRST_ID));
        if after {
            effects.push(held(TYPE_DAMAGE, DURATION_INSTANT, 0, keeper, 3));
        }
        w.get_mut(keeper).unwrap().effects = effects.into();
        let log = frame(&mut w, None);
        assert_eq!(log[0], REMOVE_EFFECT_EVENT, "{case}");
        // The keeper's handler prints GetHasEffects(OBJECT_SELF) last.
        assert_eq!(log.last().map(String::as_str), Some(has_effects), "{case}");
        assert!(listed_ids(&w, keeper).is_empty(), "{case}: all gone in the one update");
    }
}

/// When a script removes an item's visual effect by id, the effects holder shall immediately end the item's unprotected
/// type-4 effect of that id, its visual stopped at once. [REMOVEITEMVFX 0x006747F0, RemoveMatchingEffects 0x007A0C90]
#[test]
fn removing_an_items_visual_effect_ends_that_one_and_stops_its_visual() {
    struct Case {
        case: &'static str,
        id: i32,
        left: &'static [i32],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "that id's visual effect", id: FIRST_ID, left: &[SECOND_ID, 3] },
        Case { case: "an effect of another type", id: 3, left: &[FIRST_ID, SECOND_ID, 3] },
        Case { case: "the visual's row is no id", id: VISUAL, left: &[FIRST_ID, SECOND_ID, 3] },
    ];
    for Case { case, id, left } in cases {
        let mut w = World::default();
        let item = item_holding_visuals(&mut w, &[FIRST_ID, SECOND_ID]);
        rule(&mut w, None, |f| {
            crate::game::effects::life::hold_effect(
                &mut f.game,
                item,
                held(TYPE_INTERACTIVE_MARKER, DURATION_PERMANENT, 0, item, 3),
            )
        });
        w.visuals.forget_stops();
        cmd(
            &mut w,
            None,
            item,
            REMOVE_ITEM_VISUAL_EFFECT,
            &[Value::Object(item), Value::Int(id)],
        );
        assert_eq!(listed_ids(&w, item), left, "{case}");
        let stops: Vec<(u32, i32, bool)> = if id == FIRST_ID {
            vec![(item, FIRST_ID, true)]
        } else {
            Vec::new()
        };
        assert_eq!(w.visuals.stops(), stops, "{case}");
    }
    for duration in [DURATION_EQUIPPED, DURATION_INNATE, DURATION_DEATH] {
        let mut w = World::default();
        let item = item_holding_visuals(&mut w, &[]);
        w.get_mut(item)
            .unwrap()
            .effects
            .push(held(TYPE_VISUAL_EFFECT, duration, 0, item, FIRST_ID));
        cmd(
            &mut w,
            None,
            item,
            REMOVE_ITEM_VISUAL_EFFECT,
            &[Value::Object(item), Value::Int(FIRST_ID)],
        );
        assert_eq!(valid_ids(&w, item), [FIRST_ID], "duration type {duration} is spared");
    }
    // What is no item: a creature's visual effect of that id stays, and an id of no object is passed over.
    let mut w = World::default();
    let c = drawn(&mut w, "");
    hold_visual(&mut w, c, FIRST_ID);
    for o in [c, 0xDEAD] {
        cmd(
            &mut w,
            None,
            c,
            REMOVE_ITEM_VISUAL_EFFECT,
            &[Value::Object(o), Value::Int(FIRST_ID)],
        );
    }
    assert_eq!(listed_ids(&w, c), [FIRST_ID]);
    assert!(w.visuals.stops().is_empty());
}

/// When a script removes all of an item's visual effects, the effects holder shall immediately end each of its
/// unprotected type-4 effects, each visual stopped at once. [REMOVEALLITEMVFXS 0x006748E0, RemoveMatchingEffects
/// 0x007A0C90]
#[test]
fn removing_all_of_an_items_visual_effects_ends_each_and_stops_its_visual() {
    let mut w = World::default();
    let item = item_holding_visuals(&mut w, &[FIRST_ID, SECOND_ID, 7]);
    rule(&mut w, None, |f| {
        crate::game::effects::life::hold_effect(
            &mut f.game,
            item,
            held(TYPE_INTERACTIVE_MARKER, DURATION_PERMANENT, 0, item, 3),
        )
    });
    for (id, duration) in [(4, DURATION_EQUIPPED), (5, DURATION_INNATE), (6, DURATION_DEATH)] {
        w.get_mut(item)
            .unwrap()
            .effects
            .push(held(TYPE_VISUAL_EFFECT, duration, 0, item, id));
    }
    w.visuals.forget_stops();
    cmd(
        &mut w,
        None,
        item,
        REMOVE_ALL_ITEM_VISUAL_EFFECTS,
        &[Value::Object(item)],
    );
    assert_eq!(
        listed_ids(&w, item),
        [3, 4, 5, 6],
        "another type and the protected ones stay"
    );
    assert!(list_of(&w, item).iter().all(|e| !e.invalid));
    let mut stops = w.visuals.stops();
    stops.sort();
    assert_eq!(
        stops,
        [(item, FIRST_ID, true), (item, SECOND_ID, true), (item, 7, true)]
    );
    // What is no item: a creature's visual effects stay, and an id of no object is passed over.
    let mut w = World::default();
    let c = drawn(&mut w, "");
    hold_visual(&mut w, c, FIRST_ID);
    hold_visual(&mut w, c, SECOND_ID);
    for o in [c, 0xDEAD] {
        cmd(&mut w, None, c, REMOVE_ALL_ITEM_VISUAL_EFFECTS, &[Value::Object(o)]);
    }
    assert_eq!(listed_ids(&w, c), [FIRST_ID, SECOND_ID]);
    assert!(w.visuals.stops().is_empty());
}

/// The cells of an item visual removal's script before its call, the last on top.
type Cells = fn(u32) -> Vec<Value>;

/// When a script calls an item visual removal, the effect commands shall immediately pop the item, then for
/// RemoveItemVisualEffect the id, and push nothing, failing before any removal if one is missing. [REMOVEITEMVFX
/// 0x006747F0: 0x0067481F, 0x0067484B; REMOVEALLITEMVFXS 0x006748E0: 0x0067490F]
#[test]
fn the_item_visual_removals_pop_their_arguments_and_push_nothing() {
    const BY_ID: u16 = REMOVE_ITEM_VISUAL_EFFECT;
    const ALL: u16 = REMOVE_ALL_ITEM_VISUAL_EFFECTS;
    const BOTH: &[i32] = &[FIRST_ID, SECOND_ID];
    let id_on_item: Cells = |item| vec![Value::Int(SECOND_ID), Value::Object(item)];
    let item_alone: Cells = |item| vec![Value::Object(item)];
    let int_under_item: Cells = |item| vec![Value::Int(42), Value::Object(item)];
    let no_item: Cells = |_| vec![Value::Int(FIRST_ID)];
    struct Case {
        case: &'static str,
        command: u16,
        cells: Cells,
        args: u8,
        fails: bool,
        left: &'static [i32],
        stack: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "by id: the item, then the id", command: BY_ID, cells: id_on_item, args: 2, fails: false, left: &[FIRST_ID], stack: &[] },
        Case { case: "by id with no id", command: BY_ID, cells: item_alone, args: 2, fails: true, left: BOTH, stack: &[] },
        Case { case: "all: the item alone, a cell under it kept", command: ALL, cells: int_under_item, args: 1, fails: false, left: &[], stack: &[42] },
        Case { case: "all with no item", command: ALL, cells: no_item, args: 1, fails: true, left: BOTH, stack: &[] },
    ];
    for Case {
        case,
        command,
        cells,
        args,
        fails,
        left,
        stack,
    } in cases
    {
        let mut w = World::default();
        let item = item_holding_visuals(&mut w, &[FIRST_ID, SECOND_ID]);
        w.visuals.forget_stops();
        let mut ops: Vec<Op> = cells(item).into_iter().map(Op::Const).collect();
        ops.extend([Op::Action { command, args }, Op::Retn]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = item;
        let ran = machine.run(&script, &mut crate::scripting::delivery::functions(&mut w));
        assert_eq!(ran.is_err(), fails, "{case}");
        assert_eq!(listed_ids(&w, item), left, "{case}");
        if fails {
            assert!(w.visuals.stops().is_empty(), "{case}");
        } else {
            let pushed: Vec<Value> = stack.iter().map(|&i| Value::Int(i)).collect();
            assert_eq!(machine.stack(), &pushed[..], "{case}");
        }
    }
}

// The set-up and rows these requirements alone use.

/// A visual effect of the ability whose engine int 2 and script int 0 are the given rows.
fn visual(id: i32, ability: i32, engine_row: i32, script_row: i32) -> EffectData {
    let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, ability, OBJECT_INVALID, id);
    e.engine.set_ints(vec![0, 0, engine_row]);
    e.script.set_ints(vec![script_row]);
    e
}

/// While an item's visual effects are being removed, the effects manager shall tell the host to stop each visual at
/// once, with no fade. [RemoveVisualEffect 0x007A0150: 0x007A0169; REMOVEITEMVFX 0x006747F0 at 0x006748B1,
/// REMOVEALLITEMVFXS 0x006748E0 at 0x00674953]
#[test]
fn an_items_visual_removal_stops_at_once() {
    let mut w = World::default();
    let item = item_holding_visuals(&mut w, &[1, 2]);
    rule(&mut w, None, |f| {
        crate::game::effects::property_vfx::remove_item_visual_effects(&mut f.game, item, Some(1))
    });
    assert_eq!(w.visuals.stops(), [(item, 1, true)], "an item's by its id");
    w.visuals.forget_stops();
    rule(&mut w, None, |f| {
        crate::game::effects::property_vfx::remove_item_visual_effects(&mut f.game, item, None)
    });
    assert_eq!(w.visuals.stops(), [(item, 2, true)], "all an item's");
}

/// After an item's visual removal returns, the effects manager shall tell the host to stop a visual removed later with
/// its fade. [REMOVEITEMVFX 0x006747F0 at 0x006748BE]
#[test]
fn after_an_items_visual_removal_a_stop_fades_again() {
    let mut w = World::default();
    let item = item_holding_visuals(&mut w, &[1, 2]);
    rule(&mut w, None, |f| {
        crate::game::effects::property_vfx::remove_item_visual_effects(&mut f.game, item, Some(1))
    });
    w.visuals.forget_stops();
    rule(&mut w, None, |f| {
        crate::game::effects::life::remove_effect(&mut f.game, item, 2)
    });
    assert_eq!(w.visuals.stops(), [(item, 2, false)], "an item's later removal");
}
