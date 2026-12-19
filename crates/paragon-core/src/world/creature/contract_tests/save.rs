//! The creature's requirements: its properties in its save record and back (`CreatureProperties::WriteToSave`,
//! `WriteToSaveList`, each class's `WriteToSave` and `ReadFromSave`, `CreatureProperties::Load`).

use super::*;
use crate::world::properties::property::SavedProperty;
use crate::world::properties::save::{load, write_to_save};
use Act::{Current, Join, Leave, Plot, Rates, W};
use Write::{Add, Set};

/// The `SAVED_` rows' ids by short names, for the case rows.
const SIMPLE: i32 = SAVED_SIMPLE;
const ATTR: i32 = SAVED_ATTRIBUTE;
const DEPL: i32 = SAVED_DEPLETABLE;
const DERIVED: i32 = SAVED_DERIVED;
const FIVE: i32 = SAVED_FROM_FIVE;
const PARTY: i32 = SAVED_PARTY;
const HEROIC_0: i32 = SAVED_HEROIC_UNLIMITED;
const HEROIC: i32 = SAVED_HEROIC;
const HEROIC_SMALL: i32 = SAVED_HEROIC_SMALL;
const PARTY_0: i32 = SAVED_PARTY_UNLIMITED;
/// The heroic list of a pool member nothing has written, and with its unlimited row's base 3.
const BOTH: &[(i32, f32, f32)] = &[(1, 0.0, 0.0), (2, 0.0, 0.0)];
const WITH_UNLIMITED: &[(i32, f32, f32)] = &[(0, 3.0, 0.0), (1, 0.0, 0.0), (2, 0.0, 0.0)];
/// A simple property's base 3 and modifier 7 written, an attribute's base 14 and modifier 2000, a depletable's base 80
/// and current 60.
const SIMPLE_MODIFIED: &[Act] = &[W(SIMPLE, Set(BASE, 3.0)), W(SIMPLE, Set(MODIFIER, 7.0))];
const ATTR_MODIFIED: &[Act] = &[W(ATTR, Set(BASE, 14.0)), W(ATTR, Set(MODIFIER, 2000.0))];
const DEPL_SPENT: &[Act] = &[W(DEPL, Set(BASE, 80.0)), W(DEPL, Set(CURRENT, 60.0))];

/// What a case does to the creature before the save, each through the root's acts: a script's write, the current or the
/// rate ids a load gives a depletable, SetPlot, joining the active party or leaving the pool.
#[derive(Clone, Copy)]
enum Act {
    W(i32, Write),
    Current(i32, f32),
    Rates(i32, i32, i32),
    Plot,
    Join,
    Leave,
}

fn act(w: &mut World, c: u32, how: Act) {
    match how {
        W(p, how) => write(w, c, p, how),
        Current(p, v) => load_current(w, c, p, v),
        Rates(p, regen, combat_regen) => load_rate_ids(w, c, p, regen, combat_regen),
        Plot => _ = call(w, c, SET_PLOT, &[O(c), I(1)]),
        Join => joins_party(w, c),
        Leave => leave_pool(w, c),
    }
}

/// A case of the own list: what is done, the ids listed.
struct Listed {
    name: &'static str,
    acts: &'static [Act],
    listed: &'static [i32],
}

fn listed(name: &'static str, acts: &'static [Act], listed: &'static [i32]) -> Listed {
    Listed { name, acts, listed }
}

/// When a creature is saved, the properties shall immediately list an own property only where one of its fields differs
/// from what its template's load left, in index order. [`CreatureProperties::WriteToSaveList` 0x00796CD0 (0x00796E6C,
/// 0x00796E7B, 0x00796D82), `IsModified` 0x0079C3F0, 0x0079C430, 0x0079C460, 0x0079C510]
#[test]
fn a_save_lists_the_own_properties_changed_since_the_template() {
    #[rustfmt::skip]
    let cases = [
        listed("nothing written", &[], &[]),
        listed("a simple base off its default", &[W(SIMPLE, Set(BASE, 4.0))], &[SIMPLE]),
        listed("a simple base back to its default", &[W(SIMPLE, Set(BASE, 4.0)), W(SIMPLE, Set(BASE, 0.0))], &[]),
        listed("a simple modifier: none kept", &[W(SIMPLE, Set(MODIFIER, 3.0))], &[]),
        listed("an attribute's base", &[W(ATTR, Set(BASE, 12.0))], &[ATTR]),
        listed("an attribute's modifier", &[W(ATTR, Set(MODIFIER, -2.0))], &[ATTR]),
        listed("an attribute's added modifier", &[W(ATTR, Add(MODIFIER, 2.0))], &[ATTR]),
        listed("a base written as its default", &[W(FIVE, Set(BASE, 5.0))], &[]),
        listed("a depletable's base", &[W(DEPL, Set(BASE, 2.0))], &[DEPL]),
        listed("a depletable's modifier", &[W(DEPL, Set(MODIFIER, 5.0))], &[DEPL]),
        listed("a depletable's current", &[Current(DEPL, 0.5)], &[DEPL]),
        listed("a depletable's rate ids", &[Rates(DEPL, 15, HEALTH_REGEN_COMBAT)], &[DEPL]),
        listed("a derived property, never", &[W(DERIVED, Set(BASE, 20.0)), W(DERIVED, Set(MODIFIER, 3.0))], &[]),
        listed("an id with no row, never", &[W(NO_ROW, Set(BASE, 5.0))], &[]),
        listed("in index order", &[W(SIMPLE, Set(BASE, 4.0)), W(DEX, Set(BASE, 1.0))], &[DEX, SIMPLE]),
    ];
    for case in cases {
        let (mut w, area) = save_world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        for &how in case.acts {
            act(&mut w, c, how);
        }
        let own = write_to_save(&w, w.properties(c).unwrap(), false).own;
        assert_eq!(
            own.iter().map(|s| s.index).collect::<Vec<_>>(),
            case.listed,
            "{}",
            case.name
        );
    }
}

/// A case of a saved element: what is done, the element of its first act's property.
struct Element {
    name: &'static str,
    acts: &'static [Act],
    element: SavedProperty,
}

fn element(name: &'static str, acts: &'static [Act], element: SavedProperty) -> Element {
    Element { name, acts, element }
}

/// A saved element's fields: its id, base, modifier, current (none for no depletable) and rate ids (none likewise).
fn fields(index: i32, base: f32, modifier: f32, current: Option<f32>, rates: Option<(i32, i32)>) -> SavedProperty {
    SavedProperty {
        index,
        base,
        modifier,
        current,
        regen: rates.map(|r| r.0),
        combat_regen: rates.map(|r| r.1),
    }
}

/// When a creature is saved, the properties shall immediately write each listed property's base and modifier as stored
/// and a depletable's current and its two rate ids. [`WriteToSave` 0x0079C9E0, 0x0079CA00, 0x0079CA80 (the current at
/// 0x0079CA99, the ids at 0x0079CAA9 and 0x0079CAB9)]
#[test]
fn a_saved_element_holds_the_fields_of_its_propertys_class() {
    let rates = Some((HEALTH_REGEN, HEALTH_REGEN_COMBAT));
    let plain = |index, base, modifier| fields(index, base, modifier, None, None);
    let full = |index, base, current| fields(index, base, 0.0, Some(current), rates);
    let loaded_rates = Some((MANA_REGEN, 0));
    #[rustfmt::skip]
    let cases = [
        element("a simple base past its Max, as stored", &[W(SIMPLE, Set(BASE, 150.0))], plain(SIMPLE, 150.0, 0.0)),
        element("a simple property: no modifier", SIMPLE_MODIFIED, plain(SIMPLE, 3.0, 0.0)),
        element("an attribute's fields", ATTR_MODIFIED, plain(ATTR, 14.0, 2000.0)),
        element("kept for its modifier: its default base", &[W(FIVE, Set(MODIFIER, 3.0))], plain(FIVE, 5.0, 3.0)),
        element("a modifier never written: 0", &[W(ATTR, Set(BASE, 14.0))], plain(ATTR, 14.0, 0.0)),
        element("a depletable: its current", DEPL_SPENT, full(DEPL, 80.0, 60.0)),
        element("a depletable's modifier", &[W(DEPL, Set(MODIFIER, 5.0))], fields(DEPL, 0.0, 5.0, Some(0.0), rates)),
        element("a current never written: its default", &[W(DEPL, Set(BASE, 80.0))], full(DEPL, 80.0, 0.0)),
        element("the ids a load gave", &[Rates(DEPL, MANA_REGEN, 0)], fields(DEPL, 0.0, 0.0, Some(0.0), loaded_rates)),
        element("SetPlot's hold not saved", &[W(HEALTH, Set(BASE, 80.0)), Plot], full(HEALTH, 80.0, 0.0)),
    ];
    for case in cases {
        let (mut w, area) = save_world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        for &how in case.acts {
            act(&mut w, c, how);
        }
        let own = write_to_save(&w, w.properties(c).unwrap(), false).own;
        let saved = own.into_iter().find(|s| s.index == case.element.index);
        assert_eq!(saved, Some(case.element), "{}", case.name);
    }
}

/// A case of the heroic list: what is done, the list's ids less 1000, bases and modifiers.
struct Heroic {
    name: &'static str,
    acts: &'static [Act],
    listed: &'static [(i32, f32, f32)],
}

fn heroic(name: &'static str, acts: &'static [Act], listed: &'static [(i32, f32, f32)]) -> Heroic {
    Heroic { name, acts, listed }
}

/// When a creature is saved, the properties shall immediately list, by id less 1000, each heroic property it holds
/// whose fields or limits are not all 0. [`WriteToSave` 0x00797000 (0x00797069), `IsModified` 0x0079C3F0, `AddToPool`
/// 0x0063A020 into `EnsurePartyData` 0x0071CCD0, `DeleteHeroicStatList` 0x00796FF0, `Load` 0x00795E30 (0x00796032)]
#[test]
fn a_save_lists_the_heroic_properties_a_pool_member_holds() {
    #[rustfmt::skip]
    let cases = [
        heroic("out of the pool: none", &[], &[]),
        heroic("in the pool: each whose limits are not both 0", &[Join], BOTH),
        heroic("a base written", &[Join, W(HEROIC_SMALL, Set(BASE, 7.0))], &[(1, 0.0, 0.0), (2, 7.0, 0.0)]),
        heroic("limits both 0: for a base not 0", &[Join, W(HEROIC_0, Set(BASE, 3.0))], WITH_UNLIMITED),
        heroic("left the pool: dropped", &[Join, Leave], &[]),
        heroic("out of the pool, a written base: ignored", &[W(HEROIC, Set(BASE, 7.0))], &[]),
        heroic("left the pool, then a written base: stays dropped", &[Join, Leave, W(HEROIC, Set(BASE, 7.0))], &[]),
    ];
    for case in cases {
        let (mut w, area) = save_world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for &how in case.acts {
            act(&mut w, c, how);
        }
        let saved = write_to_save(&w, w.properties(c).unwrap(), false).heroic;
        let saved: Vec<_> = saved.iter().map(|s| (s.index, s.base, s.modifier)).collect();
        assert_eq!(saved, case.listed, "{}", case.name);
    }
}

/// Whose record a case saves: the hero's, or another creature's.
#[derive(Clone, Copy, PartialEq)]
enum Record {
    Hero,
    Other,
}

/// A case of the party-wide list: the writes on the hero, whose record, the list's ids less 2000 and bases.
struct PartyWide {
    name: &'static str,
    acts: &'static [Act],
    record: Record,
    listed: &'static [(i32, f32)],
}

fn party_wide(name: &'static str, acts: &'static [Act], record: Record, listed: &'static [(i32, f32)]) -> PartyWide {
    PartyWide {
        name,
        acts,
        record,
        listed,
    }
}

/// When the hero is saved, the properties shall immediately list in its record each party-wide property whose base or
/// limits are not all 0, by id less 2000; another creature's record lists none. [`WriteToSave` 0x00797000 (`isHero` at
/// 0x0079707E, 0x007970B6), `CCCreatureStats::SaveToStruct` 0x0071BA40 (0x0071BB5F)]
#[test]
fn the_heros_record_alone_lists_the_party_wide_set() {
    use Record::{Hero, Other};
    #[rustfmt::skip]
    let cases = [
        party_wide("nothing written: each whose limits are not both 0", &[], Hero, &[(1, 0.0)]),
        party_wide("a base written", &[W(PARTY, Set(BASE, 5.0))], Hero, &[(1, 5.0)]),
        party_wide("limits both 0: for a base not 0", &[W(PARTY_0, Set(BASE, 3.0))], Hero, &[(1, 0.0), (2, 3.0)]),
        party_wide("past its Max, as stored", &[W(PARTY, Set(BASE, 150.0))], Hero, &[(1, 150.0)]),
        party_wide("another creature's record: none", &[W(PARTY, Set(BASE, 5.0))], Other, &[]),
    ];
    for case in cases {
        let (mut w, area) = save_world();
        let other = template_creature(&mut w, area, 0, Vec3::ZERO);
        let hero = w.hero();
        for &how in case.acts {
            act(&mut w, hero, how);
        }
        let saved = if case.record == Hero { hero } else { other };
        let party = write_to_save(&w, w.properties(saved).unwrap(), case.record == Hero).party;
        let party: Vec<_> = party.iter().map(|s| (s.index, s.base)).collect();
        assert_eq!(party, case.listed, "{}", case.name);
    }
}

/// The list a loaded element is in.
#[derive(Clone, Copy)]
enum List {
    Own,
    Heroic,
    Party,
}

/// A case of a load: the list, its element, whose record (the hero's or another creature's), the id and kind read and
/// the value.
struct Loaded {
    name: &'static str,
    list: List,
    element: SavedProperty,
    record: Record,
    read: (i32, i32),
    value: f32,
}

fn loaded(
    name: &'static str,
    list: List,
    element: SavedProperty,
    record: Record,
    read: (i32, i32),
    value: f32,
) -> Loaded {
    Loaded {
        name,
        list,
        element,
        record,
        read,
        value,
    }
}

/// When a save is loaded, the properties shall immediately read each element into the property at its index as the save
/// wrote it, nothing clamped, and skip an index past its list. [`CreatureProperties::Load` 0x00795E30 (0x00795EF4,
/// 0x00795F23, 0x00796005, 0x00796032, 0x00796058, 0x00796124, 0x0079614B), `ReadFromSave` 0x0079D1E0, 0x0079D200,
/// 0x0079D230]
#[test]
fn a_load_reads_each_element_back_as_written() {
    use List::{Heroic, Own, Party};
    use Record::{Hero, Other};
    let base = |index, base| fields(index, base, 0.0, None, None);
    let plain = |index, base, modifier| fields(index, base, modifier, None, None);
    let spent = |current| fields(DEPL, 45.0, 0.0, Some(current), None);
    #[rustfmt::skip]
    let cases = [
        loaded("a simple base past its Max", Own, base(SIMPLE, 250.0), Other, (SIMPLE, BASE), 250.0),
        loaded("its total still held", Own, base(SIMPLE, 250.0), Other, (SIMPLE, TOTAL), 99.0),
        loaded("a simple base below its Min", Own, base(SIMPLE, -5.0), Other, (SIMPLE, BASE), -5.0),
        loaded("an attribute's modifier replaced", Own, plain(ATTR, 14.0, -3.0), Other, (ATTR, MODIFIER), -3.0),
        loaded("an attribute's total from them", Own, plain(ATTACK, 3.0, 2.0), Other, (ATTACK, TOTAL), 7.0),
        loaded("a current over its total", Own, spent(1e4), Other, (DEPL, CURRENT), 1e4),
        loaded("a current below its Min", Own, spent(-50.0), Other, (DEPL, CURRENT), -50.0),
        loaded("an index past the list skipped", Own, base(5000, 1.0), Other, (SIMPLE, BASE), 0.0),
        loaded("an index with no row skipped", Own, base(NO_ROW, 5.0), Other, (NO_ROW, BASE), 0.0),
        loaded("a heroic element at 1000 plus its index", Heroic, base(1, 7.0), Hero, (HEROIC, BASE), 7.0),
        loaded("a heroic element outside the pool skipped", Heroic, base(1, 7.0), Other, (HEROIC, BASE), 0.0),
        loaded("a heroic index past the list skipped", Heroic, base(40, 7.0), Hero, (HEROIC, BASE), 0.0),
        loaded("a negative heroic index skipped", Heroic, base(-1, 7.0), Hero, (HEROIC, BASE), 0.0),
        loaded("the hero's party-wide element", Party, base(1, 42.0), Hero, (PARTY, BASE), 42.0),
        loaded("another creature's party-wide list skipped", Party, base(1, 42.0), Other, (PARTY, BASE), 0.0),
        loaded("a party-wide index past the set skipped", Party, base(40, 42.0), Hero, (PARTY, BASE), 0.0),
        loaded("a negative party-wide index skipped", Party, base(-1, 42.0), Hero, (PARTY, BASE), 0.0),
    ];
    for case in cases {
        let (mut w, area) = save_world();
        let c = if case.record == Hero {
            w.hero()
        } else {
            template_creature(&mut w, area, 0, Vec3::ZERO)
        };
        set(&mut w, c, STR, BASE, 14.0);
        set(&mut w, c, ATTR, MODIFIER, 7.0);
        let saved = [case.element];
        match case.list {
            Own => load(&mut w, c, &saved, &[], &[]),
            Heroic => load(&mut w, c, &[], &saved, &[]),
            Party => load(&mut w, c, &[], &[], &saved),
        }
        assert_eq!(get(&mut w, c, case.read.0, case.read.1), case.value, "{}", case.name);
    }

    // A creature's own list written and read back into another: each value as written, and the rate ids.
    let (mut w, area) = save_world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    for (p, kind, v) in [
        (HEALTH, BASE, 80.0),
        (HEALTH, MODIFIER, 5.0),
        (HEALTH, CURRENT, 60.0),
        (STR, BASE, 14.0),
    ] {
        set(&mut w, c, p, kind, v);
    }
    load_rate_ids(&mut w, c, HEALTH, MANA_REGEN, 0);
    let saved = write_to_save(&w, w.properties(c).unwrap(), false);
    let again = creature(&mut w, area, 0, Vec3::ZERO);
    load(&mut w, again, &saved.own, &[], &[]);
    for (p, kind, expected) in [
        (HEALTH, BASE, 80.0),
        (HEALTH, MODIFIER, 5.0),
        (HEALTH, CURRENT, 60.0),
        (STR, BASE, 14.0),
        (STR, TOTAL, 14.0),
    ] {
        assert_eq!(get(&mut w, again, p, kind), expected, "{p} {kind}");
    }
    let resaved = write_to_save(&w, w.properties(again).unwrap(), false).own;
    let health = resaved.iter().find(|s| s.index == HEALTH).unwrap();
    assert_eq!(
        (health.regen, health.combat_regen),
        (Some(MANA_REGEN), Some(0)),
        "the ids as read"
    );
}
