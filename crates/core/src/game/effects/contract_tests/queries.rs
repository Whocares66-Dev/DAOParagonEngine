//! The effects' requirements: what the queries over a holder's list answer a script, the interface and a save
//! (`EffectList::CollectMatchingEffects` 0x00A64950, the effect flags `EffectsHolder::GetEffectsFlags` 0x00A64740, the
//! party's common flags, `EffectsHolder::WriteToSave` 0x00A64E20).

use super::*;
use crate::game::effects::queries::{common_effect_flags, saved_effects};
use crate::game::effects::{
    EffectList, FLAG_DISABLE_COMBAT, FLAG_DISABLE_INPUT, FLAG_DISABLE_ITEMS, FLAG_DISABLE_SKILLS, FLAG_DISABLE_SPELLS,
    FLAG_DISABLE_TALENTS,
};
use crate::scripting::commands::names::GET_EFFECTS_BY_CREATOR;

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
        let v = cmd(&mut w, None, c, GET_EFFECTS_BY_CREATOR, &[Value::Object(c), Value::Int(ability), Value::Int(0)]).0;
        assert_eq!(handle_ids(&w, &v), answer, "{case}");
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
    let faker = drawn(&mut w, "");
    let spawn_dead = crate::game::effects::death::SPAWN_DEAD;
    w.get_mut(faker).unwrap().locals.ints.insert(spawn_dead.into(), 2);
    rule(&mut w, None, |f| f.spawn_dead(faker));
    let e = &w.get(faker).unwrap().effects[0];
    assert_eq!((e.kind, e.engine.flags.get(4).copied()), (TYPE_SIMULATE_DEATH, Some(1)));
    assert_eq!(flags(&mut w, None, faker), 0, "the spawned-dead mark is no flag");
}

/// When the interface asks the selection's common effect flags, the party shall immediately answer the AND of each
/// selected creature's effect flags, all ones with nobody selected. [CCParty::GetCommonEffectFlags 0x0062FFC0]
#[test]
fn the_common_effect_flags_are_the_and_of_the_selections() {
    let mut w = World::default();
    let a = drawn(&mut w, "");
    let b = drawn(&mut w, "");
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
/// instant one too. [EffectsHolder::WriteToSave 0x00A64E20 at 0x00A64F33; `EffectList::Save` 0x00A64E20]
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
    // Through a script's applies: a shake not temporary, refused by its apply, is not written.
    let (mut w, c) = holder("");
    apply_kind(&mut w, None, c, TYPE_DAMAGE, DURATION_PERMANENT, 0.0);
    apply_kind(&mut w, None, c, TYPE_CAMERA_SHAKE, DURATION_PERMANENT, 0.0);
    assert_eq!(listed(&w, c), [(TYPE_DAMAGE, false), (TYPE_CAMERA_SHAKE, true)]);
    let saved: Vec<i32> = saved_effects(&w.get(c).unwrap().effects).map(|e| e.kind).collect();
    assert_eq!(saved, [TYPE_DAMAGE], "the refused shake left out");
}

// The set-up and rows these requirements alone use.

/// The ids `GetEffects` gives back for one holder, its filters in the order the script command pops them: type, ability,
/// creator, duration type, id (`EffectsHolder::CollectMatchingEffects` 0x00A64D10 into `EffectList::CollectMatchingEffects`
/// 0x00A64950, includeInvalid 0).
fn collected(
    w: &mut World,
    o: u32,
    kind: i32,
    ability: i32,
    creator: u32,
    duration_type: i32,
    id: i32,
) -> Vec<i32> {
    let args = [
        Value::Object(o),
        Value::Int(kind),
        Value::Int(ability),
        Value::Object(creator),
        Value::Int(duration_type),
        Value::Int(id),
    ];
    let v = cmd(w, None, o, GET_EFFECTS, &args).0;
    let [Value::Array(_, handles)] = &v[..] else {
        panic!("{v:?}")
    };
    handles.to_vec().iter().map(|h| effect_of(w, h).id).collect()
}
