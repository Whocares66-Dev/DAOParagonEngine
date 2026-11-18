//! The effects' requirements: what a removal ends and what it spares, what the queries a script and the interface ask
//! answer, a holder's effects suspended and resumed whole, the items' visual effects (the hand items' marks, the item
//! visual removals), and what the paperdoll's figure is given of the hero's visuals.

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

/// The ids of the effect handles a script command answered as an array.
fn handle_ids(w: &World, answer: &[Value]) -> Vec<i32> {
    let [Value::Array(_, handles)] = answer else {
        panic!("{answer:?}")
    };
    handles
        .to_vec()
        .iter()
        .map(|h| match h {
            Value::Engine(Engine { id, .. }) => match w.engine(*id) {
                Some(EngineData::Effect(e)) => e.id,
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        })
        .collect()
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

/// When a removal ends an effect, the effects holder shall keep it listed, invalid and passed over by every query,
/// until the holder's next update drops it with no second event. [EndEffect 0x007A0A90, AgeEffect 0x007A0B10]
#[test]
fn an_ended_effect_stays_listed_invalid_until_the_holders_next_update() {
    let (mut w, c) = holder("keeper");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    let id = w.get(c).unwrap().effects[0].id.to_string();
    // REMOVE_EFFECT with the effect as its effect; GetHasEffects during it passes over the effect.
    assert_eq!(
        remove_kind(&mut w, c, TYPE_DAMAGE),
        [REMOVE_EFFECT_EVENT, "1013", "42", id.as_str(), "0"]
    );
    assert!(get_effects(&mut w, c).is_empty());
    assert!(!has_effects(&mut w, c));
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, true)], "listed until the holder's update");
    assert!(update(&mut w, None, c).is_empty(), "dropped with no second event");
    assert!(w.get(c).unwrap().effects.is_empty());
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

/// After a holder's effects are suspended or resumed, the effects holder shall immediately run APPLY_EFFECT for a later
/// apply and REMOVE_EFFECT for a later removal, the visual's stop played out. [RemoveAllEffects 0x007A1710 at
/// 0x007A172C and 0x007A1730, ApplyAllEffects 0x007A17D0 at 0x007A17EB]
#[test]
fn after_a_suspension_or_a_resume_the_holders_events_run_again() {
    // (case, what the host is asked)
    for (case, asked) in [
        ("after a suspension", HolderEffects::Remove),
        ("after a resume", HolderEffects::Apply),
    ] {
        let mut w = World::default();
        let c = drawn_creature(&mut w, "keeper");
        hold_started_visual(&mut w, c, SCRIPTED_TYPE, FIRST_ID);
        w.effects_requests.push((c, asked));
        assert!(requested(&mut w, None).is_empty(), "{case}: no event in the walk");
        w.visuals.forget_stops();
        let log = apply_kind(&mut w, None, c, SCRIPTED, DURATION_PERMANENT, 0.0);
        assert_eq!(log.first().map(String::as_str), Some(APPLY_EFFECT), "{case}: {log:?}");
        hold_started_visual(&mut w, c, SCRIPTED_TYPE, SECOND_ID);
        let log = remove_logged(&mut w, c, SECOND_ID);
        assert_eq!(
            log.first().map(String::as_str),
            Some(REMOVE_EFFECT_EVENT),
            "{case}: {log:?}"
        );
        assert_eq!(w.visuals.stops(), [(c, SECOND_ID, false)], "{case}: not at once");
    }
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
/// effects.gda IgnoreDeath is not 0. [RemoveAllEffects 0x00673AB0 at 0x00673B66, IgnoreDeathIs 0x00651830,
/// GetEffectsTableInt 0x00A65260]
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

/// When a script asks for the effects by creator, the effects manager shall immediately answer the creator's valid
/// effects on its area's holders, an ability of 0 any and any other exactly. [GetEffectsByCreator 0x00673FB0,
/// 0x00A64950]
#[test]
fn the_effects_by_creator_are_the_creators_valid_ones_in_its_area() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let far = w.add(ObjectType::Creature, "f", "", elsewhere, Vec3::ZERO);
    let mut gone = held(PLAIN, DURATION_PERMANENT, 0, c, 9);
    gone.invalid = true;
    w.get_mut(c).unwrap().effects = vec![
        held(PLAIN, DURATION_PERMANENT, 0, c, 1),
        held(PLAIN, DURATION_PERMANENT, 7, c, 2),
        held(PLAIN, DURATION_PERMANENT, -1, c, 3),
        gone,
    ]
    .into();
    w.get_mut(far).unwrap().effects = vec![held(PLAIN, DURATION_PERMANENT, 0, c, 4)].into();
    // (case, ability asked, ids answered)
    let cases: [(&str, i32, &[i32]); 3] = [
        ("0 is any", 0, &[1, 2, 3]),
        ("7 exactly", 7, &[2]),
        ("-1 exactly", -1, &[3]),
    ];
    for (case, ability, answer) in cases {
        let v = call(
            &mut w,
            c,
            GET_EFFECTS_BY_CREATOR,
            &[Value::Object(c), Value::Int(ability), Value::Int(0)],
        );
        assert_eq!(handle_ids(&w, &v), answer, "{case}");
    }
}

/// When a script asks GetEffects, the effects holder shall immediately answer, in list order, the valid effects that
/// pass every filter, a filter's any value passing all. [EffectsHolder::CollectMatchingEffects 0x00A64D10,
/// EffectList::CollectMatchingEffects 0x00A64950, GETEFFECTS 0x00673DD0: type 0, creator invalid, ability 0 or -1,
/// duration type 0 and id -1 are the any values]
#[test]
fn get_effects_answers_the_valid_effects_every_filter_passes_in_list_order() {
    const EVERYONE: u32 = OBJECT_INVALID;
    let mut gone = held(PLAIN, DURATION_PERMANENT, 0, 5, 6);
    gone.invalid = true;
    // Id 0 last, so the list's order shows.
    let (mut w, c) = holding(vec![
        held(PLAIN, DURATION_PERMANENT, 0, 5, 1),
        held(1014, DURATION_PERMANENT, 7, 5, 2),
        held(PLAIN, DURATION_TEMPORARY, 7, 6, 3),
        held(PLAIN, DURATION_PERMANENT, -2, 6, 4),
        held(PLAIN, DURATION_PERMANENT, 7, 6, 5),
        held(1015, DURATION_PERMANENT, 0, 5, 0),
        gone,
    ]);
    struct Case(&'static str, i32, i32, u32, i32, i32, &'static [i32]);
    // (case, type, ability, creator, duration type, id, ids answered)
    let cases = [
        Case(
            "every filter open: the valid ones in list order",
            0,
            0,
            EVERYONE,
            0,
            -1,
            &[1, 2, 3, 4, 5, 0],
        ),
        Case("ability -1 is any", 0, -1, EVERYONE, 0, -1, &[1, 2, 3, 4, 5, 0]),
        Case("a type exactly", 1014, 0, EVERYONE, 0, -1, &[2]),
        Case("a type none has", 1016, 0, EVERYONE, 0, -1, &[]),
        Case("a creator exactly", 0, 0, 6, 0, -1, &[3, 4, 5]),
        Case("a creator none has", 0, 0, 7, 0, -1, &[]),
        Case("an ability exactly", 0, 7, EVERYONE, 0, -1, &[2, 3, 5]),
        Case("a negative ability exactly", 0, -2, EVERYONE, 0, -1, &[4]),
        Case("a duration type exactly", 0, 0, EVERYONE, DURATION_TEMPORARY, -1, &[3]),
        Case("id 0 exactly", 0, 0, EVERYONE, 0, 0, &[0]),
        Case("an id exactly", 0, 0, EVERYONE, 0, 5, &[5]),
        Case("every filter together", PLAIN, 7, 6, DURATION_PERMANENT, -1, &[5]),
        Case(
            "one filter failing leaves it out",
            PLAIN,
            7,
            6,
            DURATION_PERMANENT,
            2,
            &[],
        ),
        Case("a creator's value asked as the ability", 0, 5, EVERYONE, 0, -1, &[]),
        Case(
            "a duration type asked as the type",
            DURATION_PERMANENT,
            0,
            EVERYONE,
            0,
            -1,
            &[],
        ),
    ];
    for Case(case, kind, ability, creator, duration_type, id, answer) in cases {
        assert_eq!(
            collected(&mut w, c, kind, ability, creator, duration_type, id),
            answer,
            "{case}"
        );
    }
    assert!(
        collected(&mut w, 0x7777, 0, 0, EVERYONE, 0, -1).is_empty(),
        "no object: an empty list"
    );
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

/// Fixture: an appearance row whose `DefaultEffectFlags` is a creature's base flags (0x006A9000, the record's +0xA0).
const FLAGS_APPEARANCE: i32 = 10;

/// When a script asks an object's effect flags, the effects holder shall immediately answer its class's default flags
/// ORed with every valid effect's flags. [GetEffectsFlags 0x00A64740, GetEffectFlags 0x00A646E0, 0x006A9000]
#[test]
fn the_effect_flags_are_the_class_default_ored_with_every_valid_effects() {
    use ObjectType::{Creature as C, Placeable as P};
    const WHOLE: i32 = i32::MIN | 0x0012_3400;
    const COMBAT_SKILLS: i32 = FLAG_DISABLE_COMBAT | FLAG_DISABLE_SKILLS;
    const COMBAT_TALENTS: i32 = FLAG_DISABLE_COMBAT | FLAG_DISABLE_TALENTS;
    const SPELLS_ITEMS: i32 = FLAG_DISABLE_SPELLS | FLAG_DISABLE_ITEMS;
    const BOTH_PAIRS: i32 = COMBAT_SKILLS | COMBAT_TALENTS;
    struct Case(&'static str, ObjectType, Option<i32>, &'static [(i32, bool)], i32);
    // (case, the holder's class, its appearance's DefaultEffectFlags, its effects (flags, invalid), the flags)
    let cases = [
        Case("no effect: the default", C, Some(3), &[], 3),
        Case("the whole default word, its sign bit too", C, Some(WHOLE), &[], WHOLE),
        Case(
            "the default ORed with an effect's",
            C,
            Some(WHOLE),
            &[(1, false)],
            WHOLE | 1,
        ),
        Case(
            "no appearance cell: a base of 0",
            C,
            None,
            &[(FLAG_DISABLE_ITEMS, false)],
            FLAG_DISABLE_ITEMS,
        ),
        Case(
            "a bit of both is set once",
            C,
            Some(COMBAT_SKILLS),
            &[(COMBAT_TALENTS, false)],
            BOTH_PAIRS,
        ),
        Case(
            "several effects ORed",
            C,
            None,
            &[
                (FLAG_DISABLE_SPELLS, false),
                (SPELLS_ITEMS, false),
                (FLAG_DISABLE_INPUT, false),
            ],
            SPELLS_ITEMS | FLAG_DISABLE_INPUT,
        ),
        Case(
            "an invalid effect's flags are left out",
            C,
            Some(3),
            &[(0x40, false), (0x100, true)],
            3 | 0x40,
        ),
        Case(
            "a placeable has no default",
            P,
            Some(FLAG_DISABLE_INPUT),
            &[(FLAG_DISABLE_TALENTS, false), (FLAG_DISABLE_COMBAT, true)],
            FLAG_DISABLE_TALENTS,
        ),
    ];
    for Case(case, class, default, effects, answer) in cases {
        let (mut w, area) = world();
        let o = w.add(class, "o", "o", area, Vec3::ZERO);
        let object = w.get_mut(o).unwrap();
        object.appearance = FLAGS_APPEARANCE;
        object.effects = effects
            .iter()
            .zip(1..)
            .map(|(&(flags, invalid), id)| EffectData {
                flags,
                invalid,
                ..held(1014, DURATION_PERMANENT, 0, OBJECT_INVALID, id)
            })
            .collect();
        let rows = default.map_or_else(TableRows::default, |word| {
            TableRows::default().int(crate::TABLE_APPEARANCE, "DefaultEffectFlags", FLAGS_APPEARANCE, word)
        });
        assert_eq!(flags(&mut w, Some(&rows), o), answer, "{case}");
    }
    // Through a script's applies: a camera shake the apply refuses lays none of its flags.
    const OTHER: i32 = 1501;
    const OTHER_FLAGS: i32 = 0x40;
    const REFUSED_FLAGS: i32 = 0x100;
    const ROWS: Tables = Tables {
        ints: &[
            (2, "DefaultEffectFlags", FLAGS_APPEARANCE, 3),
            (136, "Flags", SCRIPTED, SHOWN_FLAGS),
            (136, "Flags", OTHER, OTHER_FLAGS),
        ],
        ..Tables::NONE
    };
    let (mut w, c) = holder("");
    w.get_mut(c).unwrap().appearance = FLAGS_APPEARANCE;
    apply_kind(&mut w, Some(&ROWS), c, SCRIPTED, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, Some(&ROWS), c, OTHER, DURATION_PERMANENT, 0.0);
    let e = made(&mut w, Some(&ROWS), c, TYPE_CAMERA_SHAKE);
    let e = cmd(&mut w, None, c, SET_EFFECT_FLAGS, &[e, Value::Int(REFUSED_FLAGS)])
        .0
        .remove(0);
    apply(&mut w, Some(&ROWS), c, c, e, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c)[2], (TYPE_CAMERA_SHAKE, true));
    assert_eq!(
        flags(&mut w, Some(&ROWS), c),
        3 | SHOWN_FLAGS | OTHER_FLAGS,
        "applied by a script"
    );
    // Placed dead (CREATURE_SPAWN_DEAD 2): its SimulateDeath carries the mark at engine flag 4 and lays flags 0.
    let faker = drawn_creature(&mut w, "");
    let spawn_dead = crate::game::effects::death::SPAWN_DEAD;
    w.get_mut(faker).unwrap().locals.ints.insert(spawn_dead.into(), 2);
    Functions::new(&mut w).spawn_dead(faker);
    let e = &w.get(faker).unwrap().effects[0];
    assert_eq!((e.kind, e.engine.flags.get(4).copied()), (TYPE_SIMULATE_DEATH, Some(1)));
    assert_eq!(flags(&mut w, None, faker), 0, "the spawned-dead mark is no flag");
}

/// When the interface asks the selection's common effect flags, the party shall immediately answer the AND of each
/// selected creature's effect flags, all ones with nobody selected. [CCParty::GetCommonEffectFlags 0x0062FFC0]
#[test]
fn the_common_effect_flags_are_the_and_of_the_selections() {
    let mut w = World::default();
    let a = drawn_creature(&mut w, "");
    let b = drawn_creature(&mut w, "");
    let stun = |flags, c, id| EffectData {
        flags,
        ..held(1014, DURATION_PERMANENT, 0, c, id)
    };
    w.get_mut(a).unwrap().effects = vec![stun(FLAG_DISABLE_COMBAT | FLAG_DISABLE_SPELLS, a, 1)].into();
    // (case, the selection, b's effect's flags, the answer)
    let cases: [(&str, &[u32], Option<i32>, i32); 4] = [
        ("nobody selected: all ones", &[], None, -1),
        (
            "one selected: its flags",
            &[a],
            None,
            FLAG_DISABLE_COMBAT | FLAG_DISABLE_SPELLS,
        ),
        ("one with nothing on it clears every bit", &[a, b], None, 0),
        (
            "the bits both have",
            &[a, b],
            Some(FLAG_DISABLE_COMBAT),
            FLAG_DISABLE_COMBAT,
        ),
    ];
    for (case, selected, b_flags, answer) in cases {
        let b_effects: Vec<EffectData> = b_flags.map(|f| vec![stun(f, b, 2)]).unwrap_or_default();
        w.get_mut(b).unwrap().effects = b_effects.into();
        w.party_state.selection.put(selected);
        assert_eq!(common_effect_flags(&w, None), answer, "{case}");
    }
}

/// When a save writes a holder's effects, the effect list shall give every effect not invalid, in list order, an
/// instant one too. [EffectsHolder::WriteToSave 0x00A64E20 at 0x00A64F33]
#[test]
fn a_save_writes_every_effect_not_invalid_in_list_order() {
    let effect = |id, duration_type, invalid| EffectData {
        id,
        kind: TYPE_VISUAL_EFFECT,
        duration_type,
        invalid,
        ..EffectData::default()
    };
    let list: EffectList = vec![
        effect(4, DURATION_TEMPORARY, false),
        effect(2, DURATION_INSTANT, false),
        effect(3, DURATION_TEMPORARY, true),
        effect(1, DURATION_TEMPORARY, false),
    ]
    .into();
    let ids: Vec<i32> = saved_effects(&list).map(|e| e.id).collect();
    assert_eq!(ids, [4, 2, 1]);
}

/// When the host suspends a holder's effects, the effects holder shall immediately stop each made visual at once and
/// keep every effect listed and valid, running no event. [RemoveAllEffects 0x007A1710, RemoveEffectKeep 0x007A0C50]
#[test]
fn a_suspension_stops_the_visuals_at_once_and_keeps_every_effect() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "keeper");
    hold_started_visual(&mut w, c, SCRIPTED_TYPE, FIRST_ID);
    hold_visual(&mut w, c, SECOND_ID);
    w.visuals.forget_stops();
    w.effects_requests.push((c, HolderEffects::Remove));
    assert!(requested(&mut w, None).is_empty(), "no event");
    assert_eq!(w.visuals.stops(), [(c, FIRST_ID, true), (c, SECOND_ID, true)]);
    assert_eq!(listed_ids(&w, c), [FIRST_ID, SECOND_ID]);
    assert_eq!(valid_ids(&w, c), [FIRST_ID, SECOND_ID]);
    assert!(w.get(c).unwrap().effects.iter().all(|e| !e.visual.is_made()));
}

/// When the host resumes a holder's effects, the effects holder shall immediately make each listed valid effect's
/// unmade visual, in list order, with no APPLY_EFFECT, leaving an invalid effect as it is. [ApplyAllEffects 0x007A17D0,
/// EffectsManager::ApplyAllEffects 0x007A1650, ApplyEffect 0x007A0E30 at 0x007A0E58]
#[test]
fn a_resume_makes_the_listed_visuals_in_order_with_no_event() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "keeper");
    let other = drawn_creature(&mut w, "keeper");
    let mut stale = held(1014, DURATION_PERMANENT, 0, c, 9);
    stale.invalid = true;
    let unmade = |id, row| {
        let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, c, id);
        e.script.ints = vec![row];
        e
    };
    w.get_mut(c).unwrap().effects = vec![
        unmade(3, 30),
        held(TYPE_ALPHA, DURATION_PERMANENT, 0, c, 2),
        stale.clone(),
        unmade(1, 10),
    ]
    .into();
    hold_visual(&mut w, other, 5);
    w.visuals.forget_shown();
    w.get_mut(c).unwrap().creature.timers.effects_dirty = false;
    w.effects_requests.push((c, HolderEffects::Apply));
    assert!(requested(&mut w, None).is_empty(), "no APPLY_EFFECT");
    assert_eq!(
        w.visuals.shown(),
        [(c, 3, 30), (c, 1, 10)],
        "the holder's own, in list order"
    );
    assert_eq!(listed_ids(&w, c), [3, 2, 9, 1], "every effect stays listed");
    assert_eq!(w.get(c).unwrap().effects[2], stale, "the invalid one as it was");
    assert!(
        w.get(c).unwrap().creature.timers.effects_dirty,
        "its effects marked changed (slot 0x34, 0x007A16C5)"
    );
}

/// After a holder's effects are resumed, the effects holder shall never make a visual it has made again, until a
/// suspension stops it. [ApplyVisualEffect 0x007A00A0, RemoveVisualEffect 0x007A0150]
#[test]
fn a_made_visual_is_made_again_only_after_a_suspension() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "");
    hold_visual(&mut w, c, FIRST_ID);
    assert_eq!(w.visuals.shown(), [(c, FIRST_ID, HELD_ROW)], "made at the add");
    w.visuals.forget_shown();
    w.effects_requests.push((c, HolderEffects::Apply));
    drain(&mut w);
    assert!(w.visuals.shown().is_empty(), "made already, not again");
    w.effects_requests.push((c, HolderEffects::Remove));
    drain(&mut w);
    w.effects_requests.push((c, HolderEffects::Apply));
    drain(&mut w);
    assert_eq!(
        w.visuals.shown(),
        [(c, FIRST_ID, HELD_ROW)],
        "made once more after the suspension"
    );
}

/// When a hidden object is shown, the effects holder shall make, at the host's drain, the visual of each effect whose
/// visual is not made, once; a show of an object shown makes none. [CCObject::SetVisible 0x0069A950, the holder's slot
/// 0x14 with 0 at 0x0069AA02]
#[test]
fn a_shown_objects_unmade_visuals_are_made_once() {
    use crate::world::objects::scene::set_visible;
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let mut vfx = EffectData {
        id: FIRST_ID,
        kind: TYPE_VISUAL_EFFECT,
        duration_type: DURATION_TEMPORARY,
        visual: Visual::None,
        ..EffectData::default()
    };
    vfx.script.ints = vec![HELD_ROW];
    w.get_mut(c).unwrap().effects.push(vfx);
    set_visible(&mut w, c, false, 0.0, 0.0);
    set_visible(&mut w, c, true, 0.0, 0.0);
    assert_eq!(
        w.effects_requests,
        [(c, HolderEffects::Apply)],
        "the show's apply asked of the host"
    );
    drain(&mut w);
    assert!(w.get(c).unwrap().effects[0].visual.is_made());
    assert_eq!(w.visuals.shown(), [(c, FIRST_ID, HELD_ROW)], "made once at the drain");
    w.visuals.forget_shown();
    set_visible(&mut w, c, true, 0.0, 0.0);
    drain(&mut w);
    assert!(w.visuals.shown().is_empty(), "shown as it was, nothing made");
}

/// When an inactive object is made active, the effects holder shall immediately ask the host to resume its effects; an
/// object made active that already was shall ask nothing. [CCObject::SetActive 0x00698CD0 at 0x00698E22, ResumeEffects
/// 0x006978F0]
#[test]
fn an_activation_asks_the_host_to_resume_the_objects_effects() {
    let mut w = World::default();
    let c = drawn_creature(&mut w, "");
    w.set_active(c, false);
    w.effects_requests.clear();
    w.set_active(c, true);
    assert!(w.effects_requests.contains(&(c, HolderEffects::Resume)));
    w.effects_requests.clear();
    w.set_active(c, true);
    assert!(w.effects_requests.is_empty(), "no change: nothing asked");
    request_resume_effects(&mut w, c);
    assert_eq!(w.effects_requests, [(c, HolderEffects::Resume)]);
}

/// When a cutscene hides or shows an actor, the effects holder shall suspend or resume, in this order: the actor's own
/// effects, then those of the items in its active set's slots 0 to 0x13 in slot order. [CCCreature::SetEffectsActive
/// 0x006A0F10]
#[test]
fn a_cutscene_actors_effects_follow_its_hide_and_show_then_its_items() {
    let mut w = World::default();
    let (c, a, b) = wearing_two(&mut w);
    let area = w.get(c).unwrap().area;
    let spare = w.add(ObjectType::Item, "s", "s", area, Vec3::ZERO);
    let beyond = w.add(ObjectType::Item, "t", "t", area, Vec3::ZERO);
    w.get_mut(c).unwrap().weapon_sets.insert((1, 0), spare);
    w.get_mut(c).unwrap().equipped.insert(0x14, beyond);
    hold_visual(&mut w, c, 4);
    hold_visual(&mut w, spare, 3);
    hold_visual(&mut w, beyond, 5);
    // (case, run, what the host is asked of each)
    for (case, run, what) in [
        ("a hide", false, HolderEffects::Remove),
        ("a show", true, HolderEffects::Apply),
    ] {
        w.visuals.forget_shown();
        set_effects_active(&mut w, c, run);
        assert_eq!(
            w.effects_requests,
            [(c, what), (a, what), (b, what)],
            "{case}: the empty slots skipped"
        );
        drain(&mut w);
        for holder in [c, a, b] {
            assert_eq!(stopped(&w, holder), !run, "{case}");
            assert_eq!(valid_ids(&w, holder).len(), 1, "{case}: kept");
        }
        assert!(
            !stopped(&w, spare) && !stopped(&w, beyond),
            "{case}: another set and slot 0x14 left running"
        );
    }
    assert_eq!(
        w.visuals.shown(),
        [(c, 4, HELD_ROW), (a, 1, HELD_ROW), (b, 2, HELD_ROW)]
    );
    let bare = drawn_creature(&mut w, "");
    for run in [false, true] {
        set_effects_active(&mut w, bare, run);
    }
    assert_eq!(
        w.effects_requests,
        [(bare, HolderEffects::Remove), (bare, HolderEffects::Apply)],
        "nothing worn"
    );
}

/// When a creature leaves its area or is placed in another, the effects holder shall immediately suspend or resume its
/// equipped items' effects in slot order, its own and another set's untouched. [SetEquippedItemsEffectsActive
/// 0x006A00D0]
#[test]
fn a_creatures_equipped_items_effects_follow_its_moves_between_areas() {
    let mut w = World::default();
    let (c, a, b) = wearing_two(&mut w);
    let area = w.get(c).unwrap().area;
    let spare = w.add(ObjectType::Item, "s", "s", area, Vec3::ZERO);
    w.get_mut(c).unwrap().weapon_sets.insert((1, 0), spare);
    hold_visual(&mut w, spare, 3);
    hold_visual(&mut w, c, 4);
    set_equipped_items_effects_active(&mut Functions::new(&mut w), c, false);
    assert!(stopped(&w, a) && stopped(&w, b), "suspended");
    assert_eq!(valid_ids(&w, a).len() + valid_ids(&w, b).len(), 2, "kept");
    assert!(
        !stopped(&w, spare) && !stopped(&w, c),
        "another set's and the creature's own left running"
    );
    w.visuals.forget_shown();
    set_equipped_items_effects_active(&mut Functions::new(&mut w), c, true);
    assert_eq!(
        w.visuals.shown(),
        [(a, 1, HELD_ROW), (b, 2, HELD_ROW)],
        "slot 1's item, then slot 4's"
    );
    // A creature's show asks the same of the host.
    request_equipped_items_effects_active(&mut w, c, false);
    assert_eq!(
        w.effects_requests,
        [(a, HolderEffects::Remove), (b, HolderEffects::Remove)]
    );
    // Nothing equipped: nothing done or asked.
    w.effects_requests.clear();
    let bare = drawn_creature(&mut w, "");
    hold_visual(&mut w, bare, 1);
    w.visuals.forget_shown();
    for active in [false, true] {
        set_equipped_items_effects_active(&mut Functions::new(&mut w), bare, active);
        request_equipped_items_effects_active(&mut w, bare, active);
    }
    assert!(w.effects_requests.is_empty() && w.visuals.shown().is_empty() && !stopped(&w, bare));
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

/// A world whose hero wears an item in its main hand: the world, the hero and the item.
fn armed() -> (World, u32, u32) {
    let mut w = World::default();
    let creature = w.hero();
    let area = w.get(creature).unwrap().area;
    let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
    w.get_mut(creature).unwrap().equipped.insert(0, item);
    (w, creature, item)
}

/// The abilities of an item's valid effects.
fn marks(w: &World, item: u32) -> Vec<i32> {
    effect_on(w, item).iter().map(|e| e.ability).collect()
}

/// When a creature becomes a ghost, the effects holder shall immediately put on each hand item a ghost visual effect of
/// row 3007, ability 150004 and a fresh id, and take it off when it stops being one. [SetGhost 0x006BBFC0,
/// ApplyGhostVfxToItem 0x006A6690, RemoveItemGhostEffect 0x006BBF10]
#[test]
fn a_ghosts_hand_items_wear_the_ghost_visual_until_it_stops_being_one() {
    let (mut w, creature, item) = armed();
    let mut f = Functions::new(&mut w);
    f.ghost_changed(creature, true);
    assert_eq!(marks(f.world, item), [GHOST_ABILITY]);
    let e = &f.world.get(item).unwrap().effects[0];
    let mark = (e.kind, e.duration_type, e.script.ints.first().copied());
    assert_eq!(mark, (TYPE_VISUAL_EFFECT, DURATION_EQUIPPED, Some(GHOST_VFX)));
    f.ghost_changed(creature, false);
    assert!(marks(f.world, item).is_empty());
    // Each mark a fresh, nonzero id (`CGameEffect` 0x00A652A0 for a nonzero type).
    f.ghost_changed(creature, true);
    f.apply_ghost_vfx_to_item(item);
    let ids = valid_ids(f.world, item);
    assert!(
        ids.len() == 2 && ids[0] != 0 && ids[1] != 0 && ids[0] != ids[1],
        "{ids:?}"
    );
}

/// When a party creature's stealth changes, the effects holder shall at the creature's next update put the stealth
/// visual effect on each hand item once, or take it off. [SetStealthEnabled 0x006A2400, RefreshHandItemStealth
/// 0x006BC420, ApplyHandItemStealth 0x006BC360, ClearHandItemStealth 0x006BC340]
#[test]
fn a_stealthed_party_creatures_hand_items_wear_the_stealth_mark_once() {
    use crate::game::effects::{refresh_hand_item_stealth, set_stealth_enabled};
    let (mut w, creature, item) = armed();
    let mut f = Functions::new(&mut w);
    // (case, the stealth int, the marks after the change and before the update, after the update)
    let cases: [(&str, i32, &[i32], &[i32]); 3] = [
        ("stealth on", 1, &[], &[STEALTH_ABILITY]),
        ("stealth on again: one mark", 1, &[STEALTH_ABILITY], &[STEALTH_ABILITY]),
        ("stealth off", 0, &[STEALTH_ABILITY], &[]),
    ];
    for (case, stealth, before, after) in cases {
        f.world.get_mut(creature).unwrap().state.insert("stealth", stealth);
        set_stealth_enabled(f.world, creature);
        assert_eq!(marks(f.world, item), before, "{case}: not before the update");
        refresh_hand_item_stealth(&mut f, creature);
        assert_eq!(marks(f.world, item), after, "{case}");
    }
}

/// When a party creature's stealth ends, the effects holder shall at the creature's next client update show its hand
/// item's on-hit property visual again, the property's row read from the game's itemprps.gda. [RefreshHandItemStealth
/// 0x006BC420, run by the client update at 0x006BD6E3; ClearHandItemStealth 0x006BC340: ApplyLastOnHitPropertyVfx
/// 0x00759880 at 0x006BC351]
#[test]
fn a_party_creatures_stealth_ending_shows_its_weapons_property_visual_again_at_its_client_update() {
    /// Property 10 is an on-hit property (itemprps.gda, 107) whose visual is row 5000.
    const ON_HIT: i32 = 10;
    const ROWS: Tables = Tables {
        ints: &[(107, "IPType", ON_HIT, 2), (107, "VFX", ON_HIT, 5000)],
        ..Tables::NONE
    };
    let (mut w, creature, item) = armed();
    crate::test_support::install_scripts(&mut w, table(), Some(&ROWS));
    let mut data = crate::game::items::ItemData::of(&Default::default());
    data.owner = creature;
    data.props.properties = vec![ON_HIT];
    data.props.powers = vec![1];
    data.props.property_effects = vec![-1];
    w.get_mut(item).unwrap().item = Some(data);
    w.get_mut(creature).unwrap().state.insert("stealth", 0);
    w.get_mut(creature).unwrap().creature.timers.stealth_dirty = true;
    crate::game::creature_update::refresh_hand_item_stealth(&mut w, creature);
    assert_eq!(marks(&w, item), [ON_HIT]);
}

/// A world whose hero wears an item in each hand slot (main hand, off hand, ranged ammunition), each with the ghost
/// mark.
fn three_hand_items() -> (World, u32, [u32; 3]) {
    let (mut w, creature, main) = armed();
    let area = w.get(creature).unwrap().area;
    let off = w.add(ObjectType::Item, "o", "o", area, Vec3::ZERO);
    let ammo = w.add(ObjectType::Item, "a", "a", area, Vec3::ZERO);
    let equipped = &mut w.get_mut(creature).unwrap().equipped;
    equipped.insert(crate::game::items::SLOT_OFFHAND, off);
    equipped.insert(crate::game::items::SLOT_RANGEDAMMO, ammo);
    let items = [main, off, ammo];
    let mut f = Functions::new(&mut w);
    for item in items {
        f.apply_ghost_vfx_to_item(item);
    }
    (w, creature, items)
}

/// When a creature's weapon models are rebuilt, the effects holder shall immediately suspend its hand items' effects
/// and, for an active creature, resume them. [ReapplyGoreThreshold 0x006B19B0: 0x006B1A07, 0x006B1B92, 0x006B1BA2]
#[test]
fn a_weapon_model_rebuild_suspends_the_hand_items_and_resumes_an_active_creatures() {
    // (case, the creature active)
    for (case, active) in [("an active creature", true), ("an inactive creature", false)] {
        let (mut w, creature, items) = three_hand_items();
        let area = w.get(creature).unwrap().area;
        let worn = w.add(ObjectType::Item, "c", "c", area, Vec3::ZERO);
        w.get_mut(creature).unwrap().equipped.insert(5, worn);
        let mut f = Functions::new(&mut w);
        f.apply_ghost_vfx_to_item(worn);
        f.apply_ghost_vfx_to_item(creature);
        f.world.get_mut(creature).unwrap().active = active;
        f.world.visuals.forget_shown();
        f.world.visuals.forget_stops();
        reapply_hand_item_effects(&mut f, creature);
        let mark = |w: &World, item| valid_ids(w, item)[0];
        let at_once: Vec<_> = items.iter().map(|&item| (item, mark(f.world, item), true)).collect();
        assert_eq!(f.world.visuals.stops(), at_once, "{case}: each hand item's, at once");
        let made: Vec<_> = items
            .iter()
            .map(|&item| (item, mark(f.world, item), GHOST_VFX))
            .collect();
        assert_eq!(
            f.world.visuals.shown(),
            if active { made } else { Vec::new() },
            "{case}"
        );
        for item in items {
            assert_eq!(marks(f.world, item), [GHOST_ABILITY], "{case}: kept");
            assert_eq!(f.world.get(item).unwrap().effects[0].visual.is_made(), active, "{case}");
        }
        assert!(
            f.world.get(worn).unwrap().effects[0].visual.is_made(),
            "{case}: another slot's left"
        );
        let own = &f.world.get(creature).unwrap().effects;
        assert!(
            own.iter().all(|e| e.visual.is_made()),
            "{case}: the creature's own left"
        );
    }
}

/// When a creature's model is built for a changed appearance, the effects holder shall immediately resume the
/// creature's effects and its equipped items', except in the loading mode. [CCCreature::BuildModel 0x006BDC70:
/// 0x006BE004, 0x006BE09F, 0x006BE0AF, 0x006BE0F0]
#[test]
fn a_model_built_for_a_changed_appearance_resumes_the_creatures_and_items_effects() {
    use crate::gui::GameMode::{Explore, Loading};
    let unmade = |holder| {
        let mut e = held(TYPE_VISUAL_EFFECT, DURATION_PERMANENT, 0, holder, FIRST_ID);
        e.script.ints = vec![HELD_ROW];
        e
    };
    // (case, the appearance changed, the game mode, the creature's and the item's visuals made)
    let cases = [
        ("the same appearance", false, Explore, false),
        ("a changed appearance", true, Explore, true),
        ("a changed appearance while loading", true, Loading, false),
    ];
    for (case, changed, mode, made) in cases {
        let mut w = World::default();
        let creature = w.hero();
        let area = w.get(creature).unwrap().area;
        // Worn outside the hand slots, so only the build's own resume reaches it.
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.get_mut(creature).unwrap().equipped.insert(5, item);
        w.get_mut(creature).unwrap().effects.push(unmade(creature));
        w.get_mut(item).unwrap().effects.push(unmade(item));
        w.game_mode_controller.set_mode_for_test(mode);
        crate::game::items::equipment::build_model(&mut Functions::new(&mut w), creature, changed);
        assert_eq!(
            w.get(creature).unwrap().effects[0].visual.is_made(),
            made,
            "{case}: the creature's"
        );
        assert_eq!(
            w.get(item).unwrap().effects[0].visual.is_made(),
            made,
            "{case}: the item's"
        );
    }
}

/// When a creature's model is built, the effects holder shall immediately resume its hand items' effects if its
/// appearance's CombatModelTree is combat_humanoid.anb and its ModelType is not S. [BuildModel 0x006BDC70: 0x006BDD55,
/// 0x006BDD57, 0x006BDD61]
#[test]
fn a_model_build_resumes_a_combat_humanoids_hand_items_unless_its_model_type_is_s() {
    let cells = [
        (5, "CombatModelTree", "combat_humanoid.anb"),
        (5, "ModelType", "P"),
        (6, "CombatModelTree", "combat_humanoid.anb"),
        (7, "CombatModelTree", "c_wolf_combat.anb"),
        (7, "ModelType", "p"),
        (8, "CombatModelTree", "combat_humanoid.anb"),
        (8, "ModelType", "S"),
        (0, "CombatModelTree", "combat_humanoid.anb"),
        (0, "ModelType", "p"),
    ];
    let rows = cells.iter().fold(TableRows::default(), |t, &(row, column, value)| {
        t.text(crate::TABLE_APPEARANCE, column, row, value)
    });
    // (case, the creature's apr_base row, its hand item's effects resumed)
    let cases = [
        ("a combat humanoid of model type P", 5, true),
        ("a combat humanoid of no model type", 6, true),
        ("another combat tree", 7, false),
        ("a combat humanoid of model type S, lowered", 8, false),
        ("row 0, model kind 1", 0, false),
    ];
    for (case, row, resumed) in cases {
        let (mut w, creature, item) = armed();
        w.get_mut(creature).unwrap().appearance = row;
        let mut f = Functions::new(&mut w);
        f.data = Some(&rows);
        f.apply_ghost_vfx_to_item(item);
        f.world.visuals.forget_shown();
        crate::game::items::equipment::build_model(&mut f, creature, false);
        assert_eq!(!f.world.visuals.shown().is_empty(), resumed, "{case}");
    }
}

/// When the interface dresses the paperdoll, the paperdoll shall immediately give the figure the hero's visual rows
/// marked ShowInPaperDoll, in the hero's order, and for appearance 0x1C the hero's fire crust.
/// [GUI::CopyEquipmentToPaperCreature 0x007B8950: 0x007B89D5, 0x007B8A9F, 0x007B8AF2, 0x007B8B3F]
#[test]
fn the_paperdoll_figure_wears_the_heros_marked_visuals_and_the_crust_for_its_appearance() {
    const CRUST: i32 = FIRE_CRUST_APPEARANCE;
    const OTHER: i32 = FIRE_CRUST_APPEARANCE + 1;
    const FIRE: i64 = FIRE_CRUST_ROW;
    struct Case(&'static str, &'static [i64], bool, i32, &'static [i64]);
    // (case, the hero's rows, every row marked (else 1087 and 7 alone), the figure's appearance, the figure's rows)
    let cases = [
        Case("a hero with none: none, not even the crust", &[], true, CRUST, &[]),
        Case("a hero with none, another appearance", &[], true, 1, &[]),
        Case(
            "the marked rows in order, repeats kept",
            &[3006, 1087, 55, 1087, 7],
            false,
            1,
            &[1087, 1087, 7],
        ),
        Case(
            "appearance 0x1C: the unmarked crust too",
            &[1087, FIRE],
            false,
            CRUST,
            &[1087, FIRE],
        ),
        Case(
            "another appearance: no unmarked crust",
            &[1087, FIRE],
            false,
            OTHER,
            &[1087],
        ),
        Case("appearance 1: no unmarked crust", &[1087, FIRE], false, 1, &[1087]),
        Case(
            "appearance 0x1C: no crust the hero lacks",
            &[1087],
            true,
            CRUST,
            &[1087],
        ),
        Case(
            "appearance 0x1C, nothing marked, no crust: none",
            &[55],
            false,
            CRUST,
            &[],
        ),
        Case("a marked crust for any appearance", &[FIRE], true, 1, &[FIRE]),
        Case("nothing marked: none", &[3006, 55, FIRE], false, 1, &[]),
    ];
    for Case(case, hero_rows, all_marked, appearance, figure) in cases {
        let marked = |r: i64| all_marked || r == 1087 || r == 7;
        assert_eq!(paperdoll_effect_rows(hero_rows, marked, appearance), figure, "{case}");
    }
}

/// When the paperdoll copies an effect onto the figure, it shall immediately set 0x3020 on the copy's model flags, its
/// own kept, so the copy is stepped by the real clock. [0x007B8950 at 0x007B8BD2, Object::GetFrameDelta 0x005502D0]
#[test]
fn a_paperdoll_copy_is_flagged_to_play_on_the_real_clock() {
    use crate::rendering::scene_object::{ANIMATION_SPEED, SHOWN, frame_delta};
    // (case, the copy's own flags, after)
    let cases = [
        ("no flags of its own", 0, PAPER_COPY_FLAGS),
        ("its own kept", SHOWN, SHOWN | PAPER_COPY_FLAGS),
        ("set already", PAPER_COPY_FLAGS, PAPER_COPY_FLAGS),
    ];
    for (case, own, after) in cases {
        assert_eq!(paper_copy_flags(own), after, "{case}");
    }
    assert_eq!(
        frame_delta(0, 0.0, 0.25, ANIMATION_SPEED),
        0.0,
        "unflagged: the game's clock, standing"
    );
    assert_eq!(
        frame_delta(paper_copy_flags(0), 0.0, 0.25, ANIMATION_SPEED),
        0.25,
        "flagged: the real clock"
    );
}

/// When the paperdoll copies an effect onto the figure, it shall immediately hide each burst emitter, the ones a burst
/// event arms, and presimulate every other for 2 s. [0x007B8950: 0x007B8C7A-0x007B8CCF, TriggerEmitterBurst 0x00549800]
#[test]
fn a_paperdoll_copy_hides_its_burst_emitters_and_presimulates_the_rest() {
    use crate::rendering::visual_effect::clip::{BURST_EMIT_TYPE, trigger_emitter_burst};
    // (case, the emit type, what the copy does)
    let cases = [
        ("a burst emitter is hidden", BURST_EMIT_TYPE, PaperEmitter::Hidden),
        (
            "the rate emitter is presimulated",
            0,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
        (
            "type 2 is presimulated",
            2,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
        (
            "type 4 is presimulated",
            4,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
        (
            "the last type is presimulated",
            u32::MAX,
            PaperEmitter::Presimulated(PAPER_PRESIMULATE),
        ),
    ];
    for (case, emit_type, done) in cases {
        assert_eq!(paper_emitter(emit_type), done, "{case}");
    }
    assert_eq!(BURST_EMIT_TYPE, 1, "the emit type +0x414 compared at 0x007B8C7A");
    assert_eq!(PAPER_PRESIMULATE, 2.0, "the float at 0x00AE1998");
    let types = [0u32, 1, 2, 1];
    let armed: Vec<usize> = trigger_emitter_burst(types.iter().map(|&t| (t, "spark")), "").collect();
    let hidden: Vec<usize> = (0..types.len())
        .filter(|&at| paper_emitter(types[at]) == PaperEmitter::Hidden)
        .collect();
    assert_eq!(hidden, armed);
    assert_eq!(hidden, [1, 3]);
}
