//! The abilities' requirements: the lists a script reads (GetAbilityList over `CCCreatureStats::GetAbilityList`
//! 0x0071D920, GetAbilityCount over `CountAbilities` 0x0071A2F0, GetAbilitiesDueToAOEs 0x006734B0) and the lists a
//! template gives (`LoadTemplateAbilityLists` 0x0071F1F0). GetAbilitiesDueToAOEs reads the creature's region list; it
//! is lodged here, with the other lists of abilities a script reads, until the world's rollout.

use super::*;
use crate::game::abilities::giving::Acquisition;
use crate::game::abilities::lists::{give_template_abilities, template_ability_order};
use crate::scripting::commands::names::{GET_ABILITIES_DUE_TO_AOES, GET_ABILITY_COUNT, GET_ABILITY_LIST};
use crate::scripting::value::INTS;

/// A second spell (21), a second skill (31), an ability of AbilityType 9 (45), with [`rows`]' types.
const SPELL_B: i32 = 21;
const SKILL_B: i32 = 31;
const ODD_TYPE: i32 = 45;

fn list_rows() -> TableRows {
    rows()
        .int(abi_base::ID, "AbilityType", SPELL_B, 2)
        .int(abi_base::ID, "AbilityType", SKILL_B, 3)
        .int(abi_base::ID, "AbilityType", ODD_TYPE, 9)
}

/// GetAbilityList of `o`'s abilities of `kind`, cooling ones only for a non-zero `cooling`.
fn ability_list(w: &mut World, o: u32, kind: i32, cooling: i32) -> Vec<i32> {
    ints(&run_with(
        w,
        &list_rows(),
        OBJECT_INVALID,
        GET_ABILITY_LIST,
        &[O(o), I(kind), I(cooling)],
    ))
}

/// A creature with party data holding `abilities`, in that order.
fn lister(w: &mut World, area: u32, abilities: &[i32]) -> u32 {
    let c = creature(w, area);
    holding(w, &list_rows(), c, abilities);
    party_data(w, c);
    c
}

/// When a script asks GetAbilityList of a type, the abilities shall immediately answer that type's list in order, for
/// type 0 in this order: talents, spells, skills; for 4 or more none. [`GetAbilityList` 0x0071D920: 0x0071D95E,
/// 0x0071D96E, 0x0071D973..0x0071D9A6; `GetAbilityVector` 0x007199D0]
#[test]
fn an_ability_list_is_each_types_list_in_order() {
    struct Case {
        name: &'static str,
        held: &'static [i32],
        kind: i32,
        list: &'static [i32],
    }
    const GIVEN: &[i32] = &[SPELL_B, SKILL, PLAIN_TALENT, POTION, SPELL, TOUGH];
    #[rustfmt::skip]
    let cases = [
        Case { name: "type 0: talents, then spells, then skills", held: GIVEN, kind: 0, list: &[PLAIN_TALENT, TOUGH, SPELL_B, SPELL, SKILL] },
        Case { name: "type 1: the talents", held: GIVEN, kind: 1, list: &[PLAIN_TALENT, TOUGH] },
        Case { name: "type 2: the spells", held: GIVEN, kind: 2, list: &[SPELL_B, SPELL] },
        Case { name: "type 3: the skills", held: GIVEN, kind: 3, list: &[SKILL] },
        Case { name: "type 4: none", held: GIVEN, kind: 4, list: &[] },
        Case { name: "a negative type: none", held: GIVEN, kind: -1, list: &[] },
        Case { name: "type 5: none", held: GIVEN, kind: 5, list: &[] },
        Case { name: "type 9 among the talents, by type 1", held: &[TOUGH, ODD_TYPE, NO_ROW, SPELL], kind: 1, list: &[TOUGH, ODD_TYPE] },
        Case { name: "type 9 among the talents, by type 0", held: &[TOUGH, ODD_TYPE, NO_ROW, SPELL], kind: 0, list: &[TOUGH, ODD_TYPE, SPELL] },
    ];
    for c in cases {
        let (mut w, area) = world();
        let l = lister(&mut w, area, c.held);
        assert_eq!(ability_list(&mut w, l, c.kind, 0), c.list, "{}", c.name);
    }
}

/// When GetAbilityList is asked for the cooling ones, the abilities shall immediately keep those with time left under
/// the empty tag, in the order of a swap-removal from the end. [`GetAbilityList` 0x0071D920:
/// `ForScript_GetRemainingCooldown(ability, "")` 0x0071DA35, kept above 0 at 0x0071DA46; `SwapRemoveAt` 0x0071D580:
/// 0x0071D5FF..0x0071D61F]
#[test]
fn the_cooling_filter_keeps_those_with_time_left_in_the_swap_order() {
    struct Case {
        name: &'static str,
        held: &'static [i32],
        cooling: &'static [i32],
        kind: i32,
        list: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the first goes, the last takes its place", held: &[TOUGH, DUAL_FINESSE, PLAIN_TALENT], cooling: &[DUAL_FINESSE, PLAIN_TALENT], kind: 1, list: &[PLAIN_TALENT, DUAL_FINESSE] },
        Case { name: "the last goes in place", held: &[TOUGH, DUAL_FINESSE, PLAIN_TALENT], cooling: &[TOUGH, DUAL_FINESSE], kind: 1, list: &[TOUGH, DUAL_FINESSE] },
        Case { name: "across the types", held: &[TOUGH, DUAL_FINESSE, PLAIN_TALENT, SPELL_B, SPELL], cooling: &[TOUGH, SPELL_B], kind: 0, list: &[TOUGH, SPELL_B] },
        Case { name: "none cooling", held: &[TOUGH, SPELL], cooling: &[], kind: 0, list: &[] },
        Case { name: "a type with none", held: &[TOUGH, SPELL], cooling: &[TOUGH, SPELL], kind: 4, list: &[] },
    ];
    for c in cases {
        let (mut w, area) = world();
        let l = lister(&mut w, area, &[]);
        for &a in c.held {
            run_with(&mut w, &list_rows(), OBJECT_INVALID, ADD_ABILITY, &[O(l), I(a)]);
        }
        for &a in c.cooling {
            set_cooldown(&mut w, l, a, 5.0, "");
        }
        assert_eq!(ability_list(&mut w, l, c.kind, 1), c.list, "{}", c.name);
    }
    let (mut w, area) = world();
    let l = lister(&mut w, area, &[]);
    for a in [TOUGH, PLAIN_TALENT, SPELL] {
        give(&mut w, l, a);
    }
    set_cooldown(&mut w, l, TOUGH, 10.0, "");
    set_cooldown(&mut w, l, PLAIN_TALENT, 10.0, "potion");
    set_cooldown(&mut w, l, SPELL, 5.0, "");
    client_update(&mut w, l, 5.0);
    assert_eq!(
        ability_list(&mut w, l, 0, 1),
        [TOUGH],
        "run out, or under another tag: out"
    );
    assert_eq!(
        ability_list(&mut w, l, 0, 0),
        [TOUGH, PLAIN_TALENT, SPELL],
        "without the filter, all"
    );
    let ring = item(&mut w, "ring", 0);
    give_with_item(&mut w, l, POTION, ring);
    set_cooldown(&mut w, l, POTION, 5.0, "ring");
    assert_eq!(
        ability_list(&mut w, l, 0, 1),
        [TOUGH],
        "an item's ability cooling under its tag is no type 0's"
    );
    client_update(&mut w, l, 10.0);
    assert!(ability_list(&mut w, l, 0, 1).is_empty(), "every time run out: none");
}

/// When a script asks GetAbilityList, the abilities shall immediately pop the object, the type and the flag, any
/// non-zero flag filtering, and push one int array, empty for no creature or one without party data. [`GetAbilityList`
/// 0x00673080: 0x006730B8, 0x006730ED, 0x00673109, 0x00673139, 0x00673144, 0x00673146..0x0067314F, 0x00673203]
#[test]
fn get_ability_list_pops_object_type_flag_and_pushes_one_array() {
    let (mut w, area) = world();
    let l = lister(&mut w, area, &[]);
    for a in [TOUGH, PLAIN_TALENT, SPELL] {
        give(&mut w, l, a);
    }
    set_cooldown(&mut w, l, TOUGH, 5.0, "");
    let beneath = |w: &mut World, kind: i32, cooling: i32| {
        run_counted(w, &list_rows(), GET_ABILITY_LIST, &[O(l), I(kind), I(cooling), I(7)], 3)
    };
    let all = Value::array(INTS, vec![I(TOUGH), I(PLAIN_TALENT)]);
    assert_eq!(
        beneath(&mut w, 1, 0),
        [I(7), all],
        "type 1, no filter, over the cell beneath"
    );
    for flag in [1, 2, -1] {
        assert_eq!(ability_list(&mut w, l, 1, flag), [TOUGH], "flag {flag} filters");
    }
    w.interface_mut().quickbars.remove(&l); // its party data gone: GetStats 0x0069FE20 answers none
    for (kind, cooling) in [(0, 0), (1, 0), (0, 1)] {
        assert!(
            ability_list(&mut w, l, kind, cooling).is_empty(),
            "no party data: type {kind}, flag {cooling}"
        );
    }
    let p = placeable(&mut w, area);
    holding(&mut w, &list_rows(), p, &[TOUGH]);
    party_data(&mut w, p);
    for o in [p, OBJECT_INVALID, 0x7777] {
        assert!(ability_list(&mut w, o, 0, 0).is_empty(), "object {o}");
    }
}

/// abi_base and guitypes for `CountAbilities`: 1 a talent, 2 a spell, 4 an item's ability, 5 of AbilityType 9, all of
/// GUIType 5; 3 a skill of GUIType 6; 6 of AbilityType 0 and 7 with no row; 8 a talent of GUIType 7, which has no
/// guitypes row.
fn count_rows() -> TableRows {
    let mut rows = TableRows::default()
        .int(0x6F, "CombatTraining", 5, 0)
        .int(0x6F, "CombatTraining", 6, 0);
    for (ability, kind, gui) in [
        (1, 1, 5),
        (8, 1, 7),
        (2, 2, 5),
        (3, 3, 6),
        (4, 4, 5),
        (5, 9, 5),
        (6, 0, 5),
    ] {
        rows = rows
            .int(abi_base::ID, "AbilityType", ability, kind)
            .int(abi_base::ID, "GUIType", ability, gui);
    }
    rows
}

/// When a script asks GetAbilityCount of a type and a GUIType, the abilities shall immediately count that type's list,
/// only the records of the GUIType when it is not 0. [`CountAbilities` 0x0071A2F0: 0x0071A379; `GetAbilityVector`
/// 0x007199D0; `GuiAbilityRecords::Find` 0x0062C730]
#[test]
fn get_ability_count_counts_a_types_list() {
    struct Case {
        name: &'static str,
        held: &'static [i32],
        kind: i32,
        gui: i32,
        count: i32,
    }
    const ALL: &[i32] = &[1, 2, 3, 4, 5, 6, 7, 8];
    #[rustfmt::skip]
    let cases = [
        Case { name: "type 0: all four lists", held: ALL, kind: 0, gui: 0, count: 6 },
        Case { name: "the talents (9 among them)", held: ALL, kind: 1, gui: 0, count: 3 },
        Case { name: "the spells", held: ALL, kind: 2, gui: 0, count: 1 },
        Case { name: "the skills", held: ALL, kind: 3, gui: 0, count: 1 },
        Case { name: "the item abilities", held: ALL, kind: 4, gui: 0, count: 1 },
        Case { name: "type 5: the talents", held: &[1, 2, 3, 4, 5, 8], kind: 5, gui: 0, count: 3 },
        Case { name: "type 9: the talents", held: &[1, 2, 3, 4, 5, 8], kind: 9, gui: 0, count: 3 },
        Case { name: "type -1: the talents", held: &[1, 2, 3, 4, 5, 8], kind: -1, gui: 0, count: 3 },
        Case { name: "AbilityType 9 alone is a talent", held: &[5], kind: 1, gui: 0, count: 1 },
        Case { name: "AbilityType 9 alone, all", held: &[5], kind: 0, gui: 0, count: 1 },
        Case { name: "AbilityType 9 is no spell", held: &[5], kind: 2, gui: 0, count: 0 },
        Case { name: "AbilityType 9 is no item's", held: &[5], kind: 4, gui: 0, count: 0 },
        Case { name: "no type: in no list", held: &[6, 7], kind: 0, gui: 0, count: 0 },
        Case { name: "no type: no talent", held: &[6, 7], kind: 1, gui: 0, count: 0 },
        Case { name: "GUIType 5 of all", held: ALL, kind: 0, gui: 5, count: 4 },
        Case { name: "GUIType 5 of the talents", held: ALL, kind: 1, gui: 5, count: 2 },
        Case { name: "GUIType 5 of the skills", held: ALL, kind: 3, gui: 5, count: 0 },
        Case { name: "GUIType 6 of the skills", held: ALL, kind: 3, gui: 6, count: 1 },
        Case { name: "GUIType 6 of all", held: ALL, kind: 0, gui: 6, count: 1 },
        Case { name: "the talents' fallback, filtered too", held: ALL, kind: 9, gui: 5, count: 2 },
        Case { name: "no GUI record: not counted", held: &[8], kind: 1, gui: 7, count: 0 },
        Case { name: "no GUI record, all", held: &[8], kind: 0, gui: 7, count: 0 },
        Case { name: "GUIType 0 asks no record", held: &[8], kind: 1, gui: 0, count: 1 },
    ];
    for c in cases {
        let (mut w, area) = world();
        let cr = creature(&mut w, area);
        holding(&mut w, &count_rows(), cr, c.held);
        let count = run_with(
            &mut w,
            &count_rows(),
            OBJECT_INVALID,
            GET_ABILITY_COUNT,
            &[O(cr), I(c.kind), I(c.gui)],
        );
        assert_eq!(count, [I(c.count)], "{}", c.name);
    }
    let (mut w, area) = world();
    let p = placeable(&mut w, area);
    listed_talent(&mut w, p, 1);
    for o in [p, OBJECT_INVALID] {
        let count = run_with(
            &mut w,
            &count_rows(),
            OBJECT_INVALID,
            GET_ABILITY_COUNT,
            &[O(o), I(0), I(0)],
        );
        assert_eq!(count, [I(0)], "object {o}");
    }
}

/// `ability` put straight in `o`'s talents.
fn listed_talent(w: &mut World, o: u32, ability: i32) {
    listed(w, o, AbilityType::Talent, ability);
}

/// An object of `kind` in `area` carrying area-of-effect data whose ability is `ability`.
fn aoe_of(w: &mut World, area: u32, kind: ObjectType, ability: i32) -> u32 {
    let id = w.add(kind, "a", "a", area, Vec3::ZERO);
    w.insert_part(
        id,
        crate::game::combat::aoe::AoeData {
            ability,
            ..Default::default()
        },
    );
    id
}

/// `o`'s region list (`CCCreature` +0xBA8), as its walks into areas of effect left it; an object of another class has
/// none.
fn in_regions(w: &mut World, o: u32, regions: &[u32]) {
    if let Some(c) = w.creature_mut(o) {
        c.regions = regions.to_vec();
    }
}

/// When a script asks GetAbilitiesDueToAOEs, the abilities shall immediately push the ability of each area of effect in
/// the creature's region list, in list order, 0 skipped. [`GetAbilitiesDueToAOEs` 0x006734B0: 0x006734E0, 0x00673529,
/// 0x00673540..0x00673599, 0x0067356F, 0x0067357D, 0x00673588, 0x006735D0; `GetAreaOfEffectObjectById` 0x005D5B90]
#[test]
fn the_abilities_due_to_areas_of_effect_follow_the_region_list() {
    /// A region of the case: an area of effect of an ability, another object, or an id the world does not have.
    #[derive(Clone, Copy)]
    enum Region {
        Aoe(i32),
        Placeable(i32),
        Trigger,
        Gone,
    }
    use Region::{Aoe, Gone, Placeable, Trigger};
    struct Case {
        name: &'static str,
        regions: &'static [Region],
        abilities: &'static [i32],
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "in region order, not sorted", regions: &[Aoe(30), Aoe(11), Aoe(22)], abilities: &[30, 11, 22] },
        Case { name: "another order", regions: &[Aoe(22), Aoe(30), Aoe(11)], abilities: &[22, 30, 11] },
        Case { name: "a trigger, a placeable with aoe data and a gone id skipped", regions: &[Aoe(11), Trigger, Placeable(33), Gone, Aoe(22)], abilities: &[11, 22] },
        Case { name: "ability 0 skipped, repeats kept", regions: &[Aoe(11), Aoe(0), Aoe(11)], abilities: &[11, 11] },
    ];
    for c in cases {
        let (mut w, area) = world();
        let cr = creature(&mut w, area);
        let ids: Vec<u32> = c
            .regions
            .iter()
            .map(|r| match *r {
                Aoe(a) => aoe_of(&mut w, area, ObjectType::AreaOfEffect, a),
                Placeable(a) => aoe_of(&mut w, area, ObjectType::Placeable, a),
                Trigger => w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO),
                Gone => 0x7777,
            })
            .collect();
        in_regions(&mut w, cr, &ids);
        assert_eq!(
            ints(&run(&mut w, GET_ABILITIES_DUE_TO_AOES, &[O(cr)])),
            c.abilities,
            "{}",
            c.name
        );
    }
    let (mut w, area) = world();
    let a = aoe_of(&mut w, area, ObjectType::AreaOfEffect, 11);
    let cr = creature(&mut w, area);
    in_regions(&mut w, cr, &[a]);
    let stack = run_counted(&mut w, &rows(), GET_ABILITIES_DUE_TO_AOES, &[O(cr), I(7)], 1);
    assert_eq!(
        stack,
        [I(7), Value::array(INTS, vec![I(11)])],
        "one array over the cell beneath"
    );
    let p = placeable(&mut w, area);
    let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    for o in [p, t] {
        in_regions(&mut w, o, &[a]);
    }
    for o in [p, t, OBJECT_INVALID, 0x7777] {
        assert!(
            ints(&run(&mut w, GET_ABILITIES_DUE_TO_AOES, &[O(o)])).is_empty(),
            "object {o}"
        );
    }
}

/// When a creature is made from its template, the abilities shall immediately give its lists in this order: SpellList,
/// TalentList, SkillList, each in file order, each passive on. [`LoadTemplateAbilityLists` 0x0071F1F0;
/// `LoadTemplateAbilityList` 0x0071ECD0: 0x0071ED66, 0x0071ED7A; `AddAbility` 0x0071EAC0]
#[test]
fn a_templates_lists_are_given_spells_talents_skills() {
    let order: Vec<i32> = template_ability_order(|kind| match kind {
        2 => vec![SPELL, SPELL_B],
        1 => vec![
            TOUGH,
            crate::game::abilities::lists::NO_TEMPLATE_ABILITY,
            PLAIN_TALENT,
            TOUGH,
        ],
        _ => vec![SKILL],
    })
    .collect();
    assert_eq!(order, [SPELL, SPELL_B, TOUGH, PLAIN_TALENT, TOUGH, SKILL]);
    let (mut w, c) = scene();
    rule_with(&mut w, &list_rows(), |f| {
        give_template_abilities(&mut f.game, c, &order, Acquisition::Live);
    });
    assert_eq!(held(&w, c, AbilityType::Spell), [SPELL, SPELL_B]);
    assert_eq!(held(&w, c, AbilityType::Talent), [TOUGH, PLAIN_TALENT]);
    assert_eq!(modifier(&w, c, ARMOUR), 11.0, "both passives, once each");
    let (mut w, c) = scene();
    rule_with(&mut w, &list_rows(), |f| {
        give_template_abilities(&mut f.game, c, &order, Acquisition::FromSave);
    });
    assert!(has(&mut w, c, TOUGH));
    assert_eq!(modifier(&w, c, ARMOUR), 0.0, "read from a save: no passive");
    assert!(told(&mut w).is_empty(), "read from a save: no event");
}
