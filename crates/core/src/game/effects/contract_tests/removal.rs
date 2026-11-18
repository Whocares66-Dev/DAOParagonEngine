//! The effects' requirements: what a removal ends and what it spares, by a script's command (by parameters, all at
//! once, by handle, by creator, an item's visual effects), by an ability's use's end and by a holder's update.

use super::*;
use crate::game::combat::tests::call;
use crate::game::effects::hand_items::{GHOST_ABILITY, GHOST_VFX, STEALTH_ABILITY, reapply_hand_item_effects};
use crate::game::effects::paperdoll::{
    FIRE_CRUST_APPEARANCE, FIRE_CRUST_ROW, PAPER_COPY_FLAGS, PAPER_PRESIMULATE, PaperEmitter, paper_copy_flags,
    paper_emitter, paperdoll_effect_rows,
};
use crate::game::effects::queries::{common_effect_flags, saved_effects};
use crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER;
use crate::game::effects::suspend::{
    request_equipped_items_effects_active, request_resume_effects, set_effects_active,
    set_equipped_items_effects_active,
};
use crate::game::effects::tests_support::{
    FIRST_ID, SCRIPTED_TYPE, SECOND_ID, START_ROW, collected, creature as drawn_creature, drain, effect_on, expire,
    held, hold_started_visual, hold_visual, holding, ids_on, item_holding_visuals, listed_ids, remove_logged, stopped,
    visual, wearing_two,
};
use crate::game::effects::{
    DURATION_EQUIPPED, EffectList, FLAG_DISABLE_COMBAT, FLAG_DISABLE_INPUT, FLAG_DISABLE_ITEMS, FLAG_DISABLE_SKILLS,
    FLAG_DISABLE_SPELLS, FLAG_DISABLE_TALENTS, TABLE_EFFECTS, TYPE_VISUAL_EFFECT, Visual,
};
use crate::scripting::commands::names::{
    GET_EFFECTS_BY_CREATOR, REMOVE_ALL_ITEM_VISUAL_EFFECTS, REMOVE_EFFECTS_BY_CREATOR, REMOVE_ITEM_VISUAL_EFFECT,
};
use crate::scripting::value::Engine;
use crate::world::state::effects_holder::HolderEffects;
use crate::world::state::engine_structures::EngineData;

/// Fixture: a scripted type the removals' tests hold (no engine handler, no table row).
const PLAIN: i32 = 1013;
/// Fixture: the visual effects row [`hold_visual`] names.
const HELD_ROW: i32 = 77;
/// The first and last ability `EffectMatcher::AbilityIsInjury` (0x00651850) counts as an injury: above 500000 (JLE at
/// 0x0065185C) and below 0x7A184 (JGE at 0x00651863).
const FIRST_INJURY: i32 = 500_001;
const LAST_INJURY: i32 = 500_099;
/// Fixture: an ability inside the injuries' range.
const INJURY: i32 = 500_050;

/// The ids of the effects on `o` that are listed and valid.
fn valid_ids(w: &World, o: u32) -> Vec<i32> {
    effect_on(w, o).iter().map(|e| e.id).collect()
}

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
        let id = w.get(c).unwrap().effects[0].id;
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
    let id = w.get(c).unwrap().effects[0].id.to_string();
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
    struct Case(&'static str, i32, i32, bool, bool);
    // (case, type, ability, bIgnoreInjuries, spared)
    let cases = [
        Case("an injury is spared", PLAIN, INJURY, true, true),
        Case("another ability goes", PLAIN, 7, true, false),
        Case("the first injury is spared", PLAIN, FIRST_INJURY, true, true),
        Case("the last injury is spared", PLAIN, LAST_INJURY, true, true),
        Case("the one below the first goes", PLAIN, FIRST_INJURY - 1, true, false),
        Case("the one past the last goes", PLAIN, LAST_INJURY + 1, true, false),
        Case("a negative injury number goes", PLAIN, -INJURY, true, false),
        Case("-1 goes", PLAIN, -1, true, false),
        Case("0 goes", PLAIN, 0, true, false),
        Case("the least int goes", PLAIN, i32::MIN, true, false),
        Case("the type is not the ability", INJURY, 7, true, false),
        Case("without the flag an injury goes", PLAIN, INJURY, false, false),
        Case(
            "without the flag the first injury goes",
            PLAIN,
            FIRST_INJURY,
            false,
            false,
        ),
    ];
    for Case(case, kind, ability, ignore_injuries, spared) in cases {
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
    struct Case(&'static str, i32, i32, bool, bool, bool);
    // (case, type, ability, the tables at hand, bDeath, spared)
    let cases = [
        Case("IgnoreDeath 1 is spared", 1014, 0, true, true, true),
        Case("IgnoreDeath -1 is spared", 1016, 0, true, true, true),
        Case("IgnoreDeath 2 is spared", 1017, 0, true, true, true),
        Case("IgnoreDeath 0 goes", 1018, 0, true, true, false),
        Case("a type with no cell goes", 1015, 0, true, true, false),
        Case("with no tables every type goes", 1014, 0, false, true, false),
        Case(
            "the row is the type's, not the ability's",
            PLAIN,
            1014,
            true,
            true,
            false,
        ),
        Case(
            "another table's IgnoreDeath counts for nothing",
            PLAIN,
            0,
            true,
            true,
            false,
        ),
        Case("without bDeath IgnoreDeath -1 goes", 1016, 0, true, false, false),
        Case("without bDeath IgnoreDeath 1 goes", 1014, 0, true, false, false),
    ];
    for Case(case, kind, ability, tables, death, spared) in cases {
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
/// any ability and any other exactly. [RemoveEffectsByParameters, scripting/commands/effects/applying.rs]
#[test]
fn removing_by_parameters_takes_an_ability_of_0_or_below_as_any() {
    // (case, ability asked, ids left)
    let cases: [(&str, i32, &[i32]); 3] = [
        ("0 is any", 0, &[2, 3, 4]),
        ("a negative ability is any", -5, &[2, 3, 4]),
        ("a positive ability exactly", INJURY, &[1, 2, 3, 4, 6]),
    ];
    for (case, ability, left) in cases {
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
    // (case, ability asked, ids left on the holder in the creator's area)
    let cases: [(&str, i32, &[i32]); 2] = [
        ("a negative ability exactly", -5, &[1, 2, 3, 4, 5]),
        ("0 is any", 0, &[2, 3, 4]),
    ];
    for (case, ability, left) in cases {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = removal_set(c).into();
        w.get_mut(far).unwrap().effects = removal_set(c).into();
        call(
            &mut w,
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
        e.engine.ints = vec![0, 0, START_ROW];
        e.visual = Visual::Made;
        w.get_mut(holder).unwrap().effects.push(e);
    }
    call(&mut w, c, REMOVE_EFFECTS_BY_CREATOR, &[Value::Object(c), Value::Int(0)]);
    assert_eq!(w.visuals.stops(), [(left, SECOND_ID, false), (right, FIRST_ID, false)]);
    assert!(effect_on(&w, left).is_empty() && effect_on(&w, right).is_empty());
}

/// When an ability's use ends, the effects holder shall immediately end its visual effects whose engine int 2 is the
/// use's row and whose ability is the use's, 0 and negatives no wildcard. [0x00746BA0, AbilityIs 0x006517F0, VfxIs
/// 0x00742D10]
#[test]
fn a_uses_end_ends_its_own_visual_effects_of_its_row() {
    struct Case(&'static str, &'static [(i32, i32, i32, i32)], i32, i32, &'static [i32]);
    // (case, the visual effects (id, ability, engine int 2, script int 0), the row, the ability, ids left)
    let cases = [
        Case(
            "the use's own row and ability",
            &[(1, 7, 12, 0), (2, 8, 12, 0), (3, 7, 13, 0)],
            12,
            7,
            &[2, 3],
        ),
        Case("an ability none has", &[(1, 7, 12, 0), (2, 8, 12, 0)], 12, 9, &[1, 2]),
        Case(
            "ability 0 is only 0",
            &[(1, 0, 12, 0), (2, 7, 12, 0), (3, -1, 12, 0)],
            12,
            0,
            &[2, 3],
        ),
        Case(
            "a negative ability is its own",
            &[(1, 0, 12, 0), (2, 7, 12, 0), (3, -1, 12, 0)],
            12,
            -1,
            &[1, 2],
        ),
        Case(
            "the engine int 2 equal to the row",
            &[(1, 7, 12, 12), (2, 7, 13, 13), (3, 7, 12, 12)],
            12,
            7,
            &[2],
        ),
        Case(
            "the script int 0 is not the row",
            &[(1, 7, 13, 12), (2, 7, 12, 99)],
            12,
            7,
            &[1],
        ),
    ];
    for Case(case, effects, row, ability, left) in cases {
        let held_visuals = effects
            .iter()
            .map(|&(id, a, engine, script)| visual(id, a, engine, script));
        let (mut w, c) = holding(held_visuals.collect());
        crate::game::effects::engine_adds::remove_visual_effects(&mut Functions::new(&mut w), c, row, ability);
        assert_eq!(valid_ids(&w, c), left, "{case}");
    }
}

/// When a holder's update ends a temporary effect, the effects holder shall immediately run its REMOVE_EFFECT with the
/// instant effects listed before it dropped and those listed after it still held. [EffectsManager::Update 0x007A1500,
/// AgeEffect 0x007A0B10: 0x007A0BAC, 0x007A0C02]
#[test]
fn an_ending_effects_remove_effect_sees_the_instant_effects_after_it_and_none_before() {
    // (case, an instant effect before it, one after it, GetHasEffects in its REMOVE_EFFECT)
    let cases = [
        ("an instant effect after it is still listed", false, true, "1"),
        ("one before it was dropped at its own turn", true, false, "0"),
        ("none but it", false, false, "0"),
    ];
    for (case, before, after, has_effects) in cases {
        let mut w = World::default();
        let keeper = drawn_creature(&mut w, "keeper");
        let mut effects = Vec::new();
        if before {
            effects.push(held(TYPE_DAMAGE, DURATION_INSTANT, 0, keeper, 2));
        }
        effects.push(held(TYPE_DAMAGE, DURATION_TEMPORARY, 0, keeper, FIRST_ID));
        if after {
            effects.push(held(TYPE_DAMAGE, DURATION_INSTANT, 0, keeper, 3));
        }
        w.get_mut(keeper).unwrap().effects = effects.into();
        let log = expire(&mut w);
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
    // (case, the id asked, ids left; the item holds visual effects 1 and 2 and an interactive marker 3)
    let cases: [(&str, i32, &[i32]); 3] = [
        ("that id's visual effect", FIRST_ID, &[SECOND_ID, 3]),
        ("an effect of another type", 3, &[FIRST_ID, SECOND_ID, 3]),
        ("the visual's row is no id", HELD_ROW, &[FIRST_ID, SECOND_ID, 3]),
    ];
    for (case, id, left) in cases {
        let mut w = World::default();
        let item = item_holding_visuals(&mut w, &[FIRST_ID, SECOND_ID]);
        Functions::new(&mut w).hold_effect(item, held(TYPE_INTERACTIVE_MARKER, DURATION_PERMANENT, 0, item, 3));
        w.visuals.forget_stops();
        call(
            &mut w,
            item,
            REMOVE_ITEM_VISUAL_EFFECT,
            &[Value::Object(item), Value::Int(id)],
        );
        assert_eq!(ids_on(&w, item), left, "{case}");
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
        call(
            &mut w,
            item,
            REMOVE_ITEM_VISUAL_EFFECT,
            &[Value::Object(item), Value::Int(FIRST_ID)],
        );
        assert_eq!(valid_ids(&w, item), [FIRST_ID], "duration type {duration} is spared");
    }
    // What is no item: a creature's visual effect of that id stays, and an id of no object is passed over.
    let mut w = World::default();
    let c = drawn_creature(&mut w, "");
    hold_visual(&mut w, c, FIRST_ID);
    for o in [c, 0xDEAD] {
        call(
            &mut w,
            c,
            REMOVE_ITEM_VISUAL_EFFECT,
            &[Value::Object(o), Value::Int(FIRST_ID)],
        );
    }
    assert_eq!(ids_on(&w, c), [FIRST_ID]);
    assert!(w.visuals.stops().is_empty());
}

/// When a script removes all of an item's visual effects, the effects holder shall immediately end each of its
/// unprotected type-4 effects, each visual stopped at once. [REMOVEALLITEMVFXS 0x006748E0, RemoveMatchingEffects
/// 0x007A0C90]
#[test]
fn removing_all_of_an_items_visual_effects_ends_each_and_stops_its_visual() {
    let mut w = World::default();
    let item = item_holding_visuals(&mut w, &[FIRST_ID, SECOND_ID, 7]);
    Functions::new(&mut w).hold_effect(item, held(TYPE_INTERACTIVE_MARKER, DURATION_PERMANENT, 0, item, 3));
    for (id, duration) in [(4, DURATION_EQUIPPED), (5, DURATION_INNATE), (6, DURATION_DEATH)] {
        w.get_mut(item)
            .unwrap()
            .effects
            .push(held(TYPE_VISUAL_EFFECT, duration, 0, item, id));
    }
    w.visuals.forget_stops();
    call(&mut w, item, REMOVE_ALL_ITEM_VISUAL_EFFECTS, &[Value::Object(item)]);
    assert_eq!(
        ids_on(&w, item),
        [3, 4, 5, 6],
        "another type and the protected ones stay"
    );
    assert!(w.get(item).unwrap().effects.iter().all(|e| !e.invalid));
    let mut stops = w.visuals.stops();
    stops.sort();
    assert_eq!(
        stops,
        [(item, FIRST_ID, true), (item, SECOND_ID, true), (item, 7, true)]
    );
    // What is no item: a creature's visual effects stay, and an id of no object is passed over.
    let mut w = World::default();
    let c = drawn_creature(&mut w, "");
    hold_visual(&mut w, c, FIRST_ID);
    hold_visual(&mut w, c, SECOND_ID);
    for o in [c, 0xDEAD] {
        call(&mut w, c, REMOVE_ALL_ITEM_VISUAL_EFFECTS, &[Value::Object(o)]);
    }
    assert_eq!(ids_on(&w, c), [FIRST_ID, SECOND_ID]);
    assert!(w.visuals.stops().is_empty());
}

/// The cells of an item visual removal's script before its call, the last on top.
type Cells = fn(u32) -> Vec<Value>;

/// When a script calls an item visual removal, the script command shall immediately pop the item, then for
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
    struct Case(&'static str, u16, Cells, u8, bool, &'static [i32], &'static [i32]);
    // (case, the command, the cells, the argument count, fails, ids left, the stack after)
    let cases = [
        Case(
            "by id: the item, then the id",
            BY_ID,
            id_on_item,
            2,
            false,
            &[FIRST_ID],
            &[],
        ),
        Case("by id with no id", BY_ID, item_alone, 2, true, BOTH, &[]),
        Case(
            "all: the item alone, a cell under it kept",
            ALL,
            int_under_item,
            1,
            false,
            &[],
            &[42],
        ),
        Case("all with no item", ALL, no_item, 1, true, BOTH, &[]),
    ];
    for Case(case, command, cells, args, fails, left, stack) in cases {
        let mut w = World::default();
        let item = item_holding_visuals(&mut w, &[FIRST_ID, SECOND_ID]);
        w.visuals.forget_stops();
        let mut ops: Vec<Op> = cells(item).into_iter().map(Op::Const).collect();
        ops.extend([Op::Action { command, args }, Op::Retn]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = item;
        let ran = machine.run(&script, &mut Functions::new(&mut w));
        assert_eq!(ran.is_err(), fails, "{case}");
        assert_eq!(ids_on(&w, item), left, "{case}");
        if fails {
            assert!(w.visuals.stops().is_empty(), "{case}");
        } else {
            let pushed: Vec<Value> = stack.iter().map(|&i| Value::Int(i)).collect();
            assert_eq!(machine.stack(), &pushed[..], "{case}");
        }
    }
}
