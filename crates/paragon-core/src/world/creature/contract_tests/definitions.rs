//! The creature's requirements: the properties a creature is made with, read once from properties.gda, HeroicStats and
//! HeroicPartyStats (`CreatureProperties::LoadDefinitions`, `LoadHeroicDefinitions`, `CloneDefaultProperties`), and put
//! back to their defaults by its template's load or a script (`ResetToDefaults`).

use super::*;
use crate::scripting::commands::names::{CLEAR_CREATURE_PROPERTIES, GET_CREATURE_PROPERTY_TYPE};
use crate::world::properties::save::write_to_save;

/// `GetCreaturePropertyType(c, id)`.
fn class(w: &mut World, c: u32, id: i32) -> i32 {
    int(w, c, GET_CREATURE_PROPERTY_TYPE, &[O(c), I(id)])
}

/// The ids of a depletable's two regeneration properties, as the save writes them.
fn rate_ids(w: &World, c: u32, id: i32) -> (Option<i32>, Option<i32>) {
    let saved = write_to_save(w, w.properties(c).unwrap(), false);
    let list = if id >= 1000 { saved.heroic } else { saved.own };
    let element = list.into_iter().find(|s| s.index == id % 1000).expect("written");
    (element.regen, element.combat_regen)
}

/// Whether a case's install has the hero set up when its tables are read.
#[derive(Clone, Copy, PartialEq)]
enum Hero {
    SetUp,
    NotYet,
}

/// A case of a class read after the tables: the hero's state, the id, its class.
struct Defined {
    name: &'static str,
    hero: Hero,
    id: i32,
    class: i32,
}

fn defined(name: &'static str, hero: Hero, id: i32, class: i32) -> Defined {
    Defined { name, hero, id, class }
}

/// When the engine reads properties.gda, the properties shall immediately hold one property a row at the row's index,
/// its class by its Type (no Type or an unknown one simple). [`CreatureProperties::LoadDefinitions` 0x007964F0
/// (0x007965CC, FindTable 0x62 at 0x0079652C), `CreatureProperty::Create` 0x00796230]
#[test]
fn each_row_of_properties_gda_is_a_property_at_its_index() {
    use Hero::SetUp;
    #[rustfmt::skip]
    let cases = [
        defined("index 0: attribute", SetUp, 0, 1),
        defined("index 1: Depletable", SetUp, 1, 3),
        defined("index 2: no Type, simple", SetUp, 2, 2),
        defined("index 3: derived", SetUp, 3, 4),
        defined("index 4: DEPLETABLE", SetUp, 4, 3),
        defined("index 5: an unknown Type, simple", SetUp, 5, 2),
        defined("a row's ID is not its id", SetUp, 10, 0),
        defined("past the rows", SetUp, 6, 0),
        defined("no heroic property", SetUp, 1000, 0),
        defined("no party-wide property", SetUp, 2000, 0),
    ];
    let (mut w, area) = world_from_tables(&properties_gda(), true);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for case in cases {
        assert_eq!(class(&mut w, c, case.id), case.class, "{}", case.name);
    }
    let mut ids = crate::world::properties::property_ids(&w);
    ids.sort_unstable();
    assert_eq!(ids, [0, 1, 2, 3, 4, 5], "the interface's list: one a row");
}

/// A case of a limit or link read: the property written and its base, the property read and its total.
struct Limited {
    name: &'static str,
    written: (i32, f32),
    read: i32,
    total: f32,
}

fn limited(name: &'static str, written: (i32, f32), read: i32, total: f32) -> Limited {
    Limited {
        name,
        written,
        read,
        total,
    }
}

/// When the engine reads properties.gda, the properties shall immediately take each row's Min and Max as the limits its
/// total is held within, and its EngineLink. [`LoadDefinitions` 0x007964F0 (`SetLimitsFromRow` 0x0079C390 at
/// 0x007965DC, EngineLink at 0x007965B5)]
#[test]
fn each_property_takes_its_rows_limits_and_link() {
    #[rustfmt::skip]
    let cases = [
        limited("held at the row's Max", (2, 100.0), 2, 50.0),
        limited("held at the row's Min", (2, -20.0), 2, -5.0),
        limited("another row's Max", (0, 2000.0), 0, 1000.0),
        limited("the link: property 2's total above 10", (2, 15.0), 0, 5.0),
        limited("the link: nothing at 10", (2, 10.0), 0, 0.0),
    ];
    for case in cases {
        let (mut w, area) = world_from_tables(&properties_gda(), true);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, case.written.0, BASE, case.written.1);
        assert_eq!(get(&mut w, c, case.read, TOTAL), case.total, "{}", case.name);
    }
}

/// When the engine reads properties.gda, the properties shall immediately give a depletable its row's NonCombatEffect
/// and CombatEffect as its two rate ids, which a save writes. [`LoadDefinitions` 0x007964F0 (SetRegenerationParameter
/// 0x00796685, 0x00796695), `LoadHeroicDefinitions` 0x007966D0 (0x0079CA4E)]
#[test]
fn a_depletables_regeneration_ids_are_its_rows() {
    let (mut w, area) = world_from_tables(&properties_gda(), true);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for id in [1, 4] {
        set(&mut w, c, id, BASE, 3.0);
    }
    assert_eq!(rate_ids(&w, c, 1), (Some(14), Some(28)), "its row's");
    assert_eq!(rate_ids(&w, c, 4), (Some(0), Some(0)), "a row with none");
    let (mut w, area) = world_from_tables(&heroic_stats(), true);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    crate::gui::quickbar::ensure_party_data(&mut w, c);
    set(&mut w, c, 1002, BASE, 3.0);
    assert_eq!(
        rate_ids(&w, c, 1002),
        (Some(0), Some(0)),
        "HeroicStats' rows give no rate ids"
    );
}

/// When the engine reads HeroicStats and HeroicPartyStats, the properties shall immediately hold a property a row from
/// 1000, and from 2000 once the hero is set up. [`CreatureProperties::LoadHeroicDefinitions` 0x007966D0 (0x007967C2,
/// the hero's test at 0x00796809, 0x007968CC)]
#[test]
fn heroic_stats_are_properties_from_1000_and_the_party_wide_set_from_2000() {
    use Hero::{NotYet, SetUp};
    #[rustfmt::skip]
    let cases = [
        defined("heroic index 0: attribute", SetUp, 1000, 1),
        defined("heroic index 1: no Type, simple", SetUp, 1001, 2),
        defined("heroic index 2: Depletable", SetUp, 1002, 3),
        defined("past HeroicStats", SetUp, 1003, 0),
        defined("a heroic row's ID is not its id", SetUp, 1005, 0),
        defined("party-wide index 0: simple", SetUp, 2000, 2),
        defined("party-wide index 1: no Type, simple", SetUp, 2001, 2),
        defined("past HeroicPartyStats", SetUp, 2002, 0),
        defined("a party row's ID is not its id", SetUp, 2003, 0),
        defined("no hero yet: the heroic ones made", NotYet, 1000, 1),
        defined("no hero yet: no party-wide set", NotYet, 2000, 0),
    ];
    for case in cases {
        let (mut w, area) = world_from_tables(&heroic_stats(), case.hero == SetUp);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        crate::gui::quickbar::ensure_party_data(&mut w, c);
        assert_eq!(class(&mut w, c, case.id), case.class, "{}", case.name);
    }

    // Outside the pool, heroic ids 1000..1999 are absent (`GetCreaturePropertyType` answers 0).
    let (mut w, area) = world_from_tables(&heroic_stats(), true);
    let npc = template_creature(&mut w, area, 0, Vec3::ZERO);
    for id in 1000..=1002 {
        assert_eq!(class(&mut w, npc, id), 0, "non-party creature has no heroic stat {id}");
    }

    // The hero set up after the tables were read: the party-wide rows read at the next read of the tables.
    let tables = heroic_stats();
    let (mut w, area) = world_from_tables(&tables, false);
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    set_up_hero(&mut w, &tables);
    assert_eq!(class(&mut w, c, 2000), 2);
}

/// When the engine reads HeroicStats and HeroicPartyStats, the properties shall immediately give each of their
/// properties its row's limits and EngineLink. [`LoadHeroicDefinitions` 0x007966D0 (0x007967AF, `SetLimitsFromRow` at
/// 0x007967D2 and 0x007968DC)]
#[test]
fn heroic_and_party_wide_properties_take_their_rows_limits_and_link() {
    #[rustfmt::skip]
    let cases = [
        limited("a heroic link: property 2's total above 10", (2, 15.0), 1000, 5.0),
        limited("a heroic link's total held at its Max of 15", (2, 40.0), 1000, 15.0),
        limited("nothing above 10: 0", (2, 0.0), 1000, 0.0),
        limited("a heroic Min of -5", (1001, -20.0), 1001, -5.0),
        limited("a party-wide Max of 50", (2000, 100.0), 2000, 50.0),
    ];
    for case in cases {
        let (mut w, area) = world_from_tables(&heroic_stats(), true);
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        crate::gui::quickbar::ensure_party_data(&mut w, c);
        set(&mut w, c, case.written.0, BASE, case.written.1);
        assert_eq!(get(&mut w, c, case.read, TOTAL), case.total, "{}", case.name);
    }
}

/// A case of a default: the property, its base, total, current and modifier.
struct AtDefault {
    name: &'static str,
    id: i32,
    read: [f32; 4],
}

fn at_default(name: &'static str, id: i32, read: [f32; 4]) -> AtDefault {
    AtDefault { name, id, read }
}

/// When a creature is made from its template, the properties shall immediately hold each own property at its default:
/// base and total max(Min, 0) within Max, no modifier. [`CreatureProperties::CloneDefaultProperties` 0x00796170,
/// `ResetToDefaultsFromTemplate` 0x00795E20, `ResetToDefaults` 0x00795C10]
#[test]
fn a_creature_made_from_its_template_holds_each_property_at_its_default() {
    // The reads are base, total, current (-1 for no depletable) and modifier.
    #[rustfmt::skip]
    let cases = [
        at_default("a Min above 0", DEFAULT_MIN_ABOVE, [5.0, 5.0, -1.0, 0.0]),
        at_default("a Min below 0: 0", DEFAULT_MIN_BELOW, [0.0, 0.0, -1.0, 0.0]),
        at_default("a Max below the Min: the Max", DEFAULT_MAX_BELOW_MIN, [10.0, 10.0, -1.0, 0.0]),
        at_default("a depletable: its current the same", DEFAULT_FROM_FIFTY, [50.0, 50.0, 50.0, 0.0]),
        at_default("health from 1", HEALTH, [1.0, 1.0, 1.0, 0.0]),
    ];
    let (mut w, area) = defaults_world();
    let c = template_creature(&mut w, area, 0, Vec3::ZERO);
    for case in cases {
        let read = [BASE, TOTAL, CURRENT, MODIFIER].map(|kind| get(&mut w, c, case.id, kind));
        assert_eq!(read, case.read, "{}", case.name);
    }
    let other = template_creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, DEFAULT_MIN_ABOVE, BASE, 12.0);
    assert_eq!(
        get(&mut w, other, DEFAULT_MIN_ABOVE, BASE),
        5.0,
        "each creature its own copy"
    );
}

/// A case of a clearing: the property, its base, modifier and current written, and after.
struct Cleared {
    name: &'static str,
    id: i32,
    written: [f32; 3],
    after: [f32; 3],
}

fn cleared(name: &'static str, id: i32, written: [f32; 3], after: [f32; 3]) -> Cleared {
    Cleared {
        name,
        id,
        written,
        after,
    }
}

/// When a script clears a creature's properties, the properties shall immediately put each own base back to its default
/// and a depletable's current within its new total. [ClearCreatureProperties 0x0066BE50,
/// `CreatureProperties::ResetToDefaults` 0x00795C10 (SetBase at 0x00795D5A, SetCurrent at 0x00795D88)]
#[test]
fn clearing_the_properties_puts_each_own_one_back_to_its_default() {
    // Base, modifier and current, written and after; -1 the current of no depletable.
    #[rustfmt::skip]
    let cases = [
        cleared("a Min above 0", DEFAULT_MIN_ABOVE, [70.0, 8.0, 0.0], [5.0, 8.0, -1.0]),
        cleared("a Min below 0", DEFAULT_MIN_BELOW, [70.0, 0.0, 0.0], [0.0, 0.0, -1.0]),
        cleared("a Max below the Min", DEFAULT_MAX_BELOW_MIN, [70.0, 0.0, 0.0], [10.0, 0.0, -1.0]),
        cleared("health's current from above", HEALTH, [200.0, 40.0, 150.0], [1.0, 40.0, 1.0]),
        cleared("a depletable's current from below", DEFAULT_FROM_FIFTY, [200.0, 0.0, 60.0], [50.0, 0.0, 50.0]),
        cleared("a negative modifier", DEFAULT_FROM_FIFTY, [200.0, -30.0, 150.0], [50.0, -30.0, 50.0]),
        cleared("a heroic property kept", DEFAULT_HEROIC, [42.0, 0.0, 0.0], [42.0, 0.0, -1.0]),
        cleared("a party-wide property kept", DEFAULT_PARTY_WIDE, [7.0, 0.0, 0.0], [7.0, 0.0, -1.0]),
    ];
    for case in cases {
        let (mut w, area) = defaults_world();
        let c = template_creature(&mut w, area, 0, Vec3::ZERO);
        crate::gui::quickbar::ensure_party_data(&mut w, c);
        for (kind, v) in [BASE, MODIFIER, CURRENT].into_iter().zip(case.written) {
            set(&mut w, c, case.id, kind, v);
        }
        call(&mut w, c, CLEAR_CREATURE_PROPERTIES, &[O(c)]);
        let after = [BASE, MODIFIER, CURRENT].map(|kind| get(&mut w, c, case.id, kind));
        assert_eq!(after, case.after, "{}", case.name);
    }
}

/// When `properties.gda` definitions are installed after a creature already modified one property under the
/// tableless defaults, untouched properties keep their new row's default while explicitly modified properties keep
/// their written values.
#[test]
fn installing_property_definitions_preserves_defaults_for_unmodified_properties() {
    let mut w = World::default();
    let hero = w.hero();
    w.set_property_value(hero, STR, crate::world::properties::BASE, 15.0);
    w.set_property_rows(
        [
            (STR, row(Kind::Attribute, 10.0, 100.0, 0)),
            (DEX, row(Kind::Attribute, 10.0, 100.0, 0)),
        ]
        .into_iter()
        .collect(),
    );
    assert_eq!(w.property(hero, STR, crate::world::properties::BASE), 15.0);
    assert_eq!(w.property(hero, DEX, crate::world::properties::BASE), 10.0);
    let saved = write_to_save(&w, w.properties(hero).unwrap(), true);
    let own_ids: Vec<i32> = saved.own.iter().map(|s| s.index).collect();
    assert_eq!(own_ids, [STR]);
}
