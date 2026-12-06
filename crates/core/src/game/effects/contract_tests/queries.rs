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
fn handle_ids(answer: &[Value]) -> Vec<i32> {
    let [Value::Array(_, handles)] = answer else {
        panic!("{answer:?}")
    };
    handles
        .to_vec()
        .iter()
        .map(|h| match h {
            Value::Engine(Engine { data: id, .. }) => match id.as_deref() {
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
    struct Case {
        case: &'static str,
        kind: i32,
        ability: i32,
        creator: u32,
        duration_type: i32,
        id: i32,
        answer: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "every filter open: the valid ones in list order", kind: 0, ability: 0, creator: EVERYONE, duration_type: 0, id: -1, answer: &[1, 2, 3, 4, 5, 0] },
        Case { case: "ability -1 is any", kind: 0, ability: -1, creator: EVERYONE, duration_type: 0, id: -1, answer: &[1, 2, 3, 4, 5, 0] },
        Case { case: "a type exactly", kind: 1014, ability: 0, creator: EVERYONE, duration_type: 0, id: -1, answer: &[2] },
        Case { case: "a type none has", kind: 1016, ability: 0, creator: EVERYONE, duration_type: 0, id: -1, answer: &[] },
        Case { case: "a creator exactly", kind: 0, ability: 0, creator: 6, duration_type: 0, id: -1, answer: &[3, 4, 5] },
        Case { case: "a creator none has", kind: 0, ability: 0, creator: 7, duration_type: 0, id: -1, answer: &[] },
        Case { case: "an ability exactly", kind: 0, ability: 7, creator: EVERYONE, duration_type: 0, id: -1, answer: &[2, 3, 5] },
        Case { case: "a negative ability exactly", kind: 0, ability: -2, creator: EVERYONE, duration_type: 0, id: -1, answer: &[4] },
        Case { case: "a duration type exactly", kind: 0, ability: 0, creator: EVERYONE, duration_type: DURATION_TEMPORARY, id: -1, answer: &[3] },
        Case { case: "id 0 exactly", kind: 0, ability: 0, creator: EVERYONE, duration_type: 0, id: 0, answer: &[0] },
        Case { case: "an id exactly", kind: 0, ability: 0, creator: EVERYONE, duration_type: 0, id: 5, answer: &[5] },
        Case { case: "every filter together", kind: PLAIN, ability: 7, creator: 6, duration_type: DURATION_PERMANENT, id: -1, answer: &[5] },
        Case { case: "one filter failing leaves it out", kind: PLAIN, ability: 7, creator: 6, duration_type: DURATION_PERMANENT, id: 2, answer: &[] },
        Case { case: "a creator's value asked as the ability", kind: 0, ability: 5, creator: EVERYONE, duration_type: 0, id: -1, answer: &[] },
        Case { case: "a duration type asked as the type", kind: DURATION_PERMANENT, ability: 0, creator: EVERYONE, duration_type: 0, id: -1, answer: &[] },
    ];
    for Case {
        case,
        kind,
        ability,
        creator,
        duration_type,
        id,
        answer,
    } in cases
    {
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
    *w.effects_mut(c).unwrap() = vec![
        held(PLAIN, DURATION_PERMANENT, 0, c, 1),
        held(PLAIN, DURATION_PERMANENT, 7, c, 2),
        held(PLAIN, DURATION_PERMANENT, -1, c, 3),
        gone,
    ]
    .into();
    *w.effects_mut(far).unwrap() = vec![held(PLAIN, DURATION_PERMANENT, 0, c, 4)].into();
    struct Case {
        case: &'static str,
        ability: i32,
        answer: &'static [i32],
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "0 is any", ability: 0, answer: &[1, 2, 3] },
        Case { case: "7 exactly", ability: 7, answer: &[2] },
        Case { case: "-1 exactly", ability: -1, answer: &[3] },
    ];
    for Case { case, ability, answer } in cases {
        let v = cmd(
            &mut w,
            None,
            c,
            GET_EFFECTS_BY_CREATOR,
            &[Value::Object(c), Value::Int(ability), Value::Int(0)],
        )
        .0;
        assert_eq!(handle_ids(&v), answer, "{case}");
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
    struct Case {
        case: &'static str,
        class: ObjectType,
        default: Option<i32>,
        effects: &'static [(i32, bool)],
        answer: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "no effect: the default", class: C, default: Some(3), effects: &[], answer: 3 },
        Case { case: "the whole default word, its sign bit too", class: C, default: Some(WHOLE), effects: &[], answer: WHOLE },
        Case { case: "the default ORed with an effect's", class: C, default: Some(WHOLE), effects: &[(1, false)], answer: WHOLE | 1 },
        Case { case: "no appearance cell: a base of 0", class: C, default: None, effects: &[(FLAG_DISABLE_ITEMS, false)], answer: FLAG_DISABLE_ITEMS },
        Case { case: "a bit of both is set once", class: C, default: Some(COMBAT_SKILLS), effects: &[(COMBAT_TALENTS, false)], answer: BOTH_PAIRS },
        Case { case: "several effects ORed", class: C, default: None, effects: &[(FLAG_DISABLE_SPELLS, false), (SPELLS_ITEMS, false), (FLAG_DISABLE_INPUT, false)], answer: SPELLS_ITEMS | FLAG_DISABLE_INPUT },
        Case { case: "an invalid effect's flags are left out", class: C, default: Some(3), effects: &[(0x40, false), (0x100, true)], answer: 3 | 0x40 },
        Case { case: "a placeable has no default", class: P, default: Some(FLAG_DISABLE_INPUT), effects: &[(FLAG_DISABLE_TALENTS, false), (FLAG_DISABLE_COMBAT, true)], answer: FLAG_DISABLE_TALENTS },
    ];
    for Case {
        case,
        class,
        default,
        effects,
        answer,
    } in cases
    {
        let (mut w, area) = world();
        let o = w.add(class, "o", "o", area, Vec3::ZERO);
        w.model_state_mut(o).unwrap().appearance = FLAGS_APPEARANCE;
        *w.effects_mut(o).unwrap() = effects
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
    w.model_state_mut(c).unwrap().appearance = FLAGS_APPEARANCE;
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
    w.script_state_mut(faker)
        .unwrap()
        .locals
        .ints
        .insert(spawn_dead.into(), 2);
    rule(&mut w, None, |f| {
        crate::game::effects::death::spawn_dead(&mut f.game, faker)
    });
    let e = &list_of(&w, faker)[0];
    assert_eq!(
        (e.kind, e.engine.flags().get(4).copied()),
        (TYPE_SIMULATE_DEATH, Some(1))
    );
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
    *w.effects_mut(a).unwrap() = vec![stun(FLAG_DISABLE_COMBAT | FLAG_DISABLE_SPELLS, a, 1)].into();
    struct Case {
        case: &'static str,
        selected: Vec<u32>,
        b_flags: Option<i32>,
        answer: i32,
    }
    #[rustfmt::skip]
    let cases: [Case; 4] = [
        Case { case: "nobody selected: all ones", selected: vec![], b_flags: None, answer: -1 },
        Case { case: "one selected: its flags", selected: vec![a], b_flags: None, answer: FLAG_DISABLE_COMBAT | FLAG_DISABLE_SPELLS },
        Case { case: "one with nothing on it clears every bit", selected: vec![a, b], b_flags: None, answer: 0 },
        Case { case: "the bits both have", selected: vec![a, b], b_flags: Some(FLAG_DISABLE_COMBAT), answer: FLAG_DISABLE_COMBAT },
    ];
    for Case {
        case,
        selected,
        b_flags,
        answer,
    } in cases
    {
        let b_effects: Vec<EffectData> = b_flags.map(|f| vec![stun(f, b, 2)]).unwrap_or_default();
        *w.effects_mut(b).unwrap() = b_effects.into();
        w.party_state_mut().selection.put(&selected);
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
    let saved: Vec<i32> = saved_effects(list_of(&w, c)).map(|e| e.kind).collect();
    assert_eq!(saved, [TYPE_DAMAGE], "the refused shake left out");
}

// The set-up and rows these requirements alone use.

/// The ids `GetEffects` gives back for one holder, its filters in the order the script command pops them: type, ability,
/// creator, duration type, id (`EffectsHolder::CollectMatchingEffects` 0x00A64D10 into `EffectList::CollectMatchingEffects`
/// 0x00A64950, includeInvalid 0).
fn collected(w: &mut World, o: u32, kind: i32, ability: i32, creator: u32, duration_type: i32, id: i32) -> Vec<i32> {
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
    handles.to_vec().iter().map(|h| effect_of(h).id).collect()
}
