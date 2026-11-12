//! The regeneration contracts of a creature's update (`CCCreatureStats::UpdateRegeneration` 0x0071B0E0): what its
//! script hears when a regeneration step changes its mana or stamina.

mod common;

use common::{creature, events, world};
use paragon_core::{Functions, MANA_STAMINA, World, regenerate_one};

/// properties.gda (table 98) as far as the step reads it: health (7) and mana or stamina (8) depletable, regenerating
/// out of combat by the attributes 14 and 15.
struct Properties;

impl paragon_core::Data for Properties {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (98, "NonCombatEffect", 7) => Some(14),
            (98, "NonCombatEffect", 8) => Some(15),
            (98, _, _) => Some(0),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (98, "Min", 7 | 8) => Some(0.0),
            (98, "Min", _) => Some(-100.0),
            (98, "Max", _) => Some(1000.0),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        match (table, column, row) {
            (98, "Type", 7 | 8) => Some("DEPLETABLE".into()),
            (98, "Type", 14 | 15) => Some("ATTRIBUTE".into()),
            _ => None,
        }
    }
}

/// `MANA_STAM_DEPLETED`, script.ldf's `EVENT_TYPE_MANA_STAM_DEPLETED`.
const MANA_STAM_DEPLETED: i32 = 64;

/// A creature with health 10 of 50 and mana `mana` of 30, its mana regenerating by `rate` a step (property values: 2 the
/// base, 3 the current).
fn regenerating(rate: f32, mana: f32) -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    let p = &mut w.get_mut(c).unwrap().properties;
    p.insert((7, 2), 50.0);
    p.insert((7, 3), 10.0);
    p.insert((MANA_STAMINA, 2), 30.0);
    p.insert((MANA_STAMINA, 3), mana);
    p.insert((15, 2), rate);
    (w, c)
}

fn step(w: &mut World, c: u32) {
    let mut f = Functions::new(w);
    f.data = Some(&Properties);
    regenerate_one(&mut f, c, 3.1);
}

/// `UpdateRegeneration` 0x0071B214: after its steps it always notifies the mana or stamina handler with the current from
/// before them (`NotifyPropertyChanged(8, old, 1)`, 0x00719A00): a negative regeneration that takes it from above 0 to 0
/// raises MANA_STAM_DEPLETED (`OnManaStaminaChanged` 0x006AFB90); one that leaves it above 0 raises nothing.
#[test]
fn update_regeneration_tells_a_creature_its_mana_ran_out() {
    let (mut w, c) = regenerating(-5.0, 3.0);
    step(&mut w, c);
    let depleted = |w: &mut World, c: u32| {
        events(w)
            .iter()
            .filter(|e| e.0 == c && e.1 == MANA_STAM_DEPLETED)
            .count()
    };
    assert_eq!(depleted(&mut w, c), 1);
    let (mut w, c) = regenerating(-5.0, 20.0);
    step(&mut w, c);
    assert_eq!(depleted(&mut w, c), 0);
}

/// `CreaturePropertyDepletable::WriteToSave` (0x0079CA80): a depletable's current is written with no test (`PUSH 0x3fae` at
/// 0x0079CA92), the default where nothing set it; an attribute's stored nothing to write.
#[test]
fn depletable_write_to_save_0x0079ca80_writes_the_current_always() {
    /// Fixture: the property value kinds the test sets and reads (script.ldf's PROPERTY_VALUE_BASE and _CURRENT).
    const BASE: i32 = 2;
    /// Fixture: PROPERTY_VALUE_CURRENT.
    const CURRENT: i32 = 3;
    /// Fixture: the mana's base.
    const MANA: f32 = 30.0;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, [0.0; 3]);
    w.get_mut(c).unwrap().properties.insert((MANA_STAMINA, BASE), MANA);
    let mut f = Functions::new(&mut w);
    f.data = Some(&Properties);
    paragon_core::load_property_rows(&mut f);
    let o = w.get(c).unwrap();
    assert!(
        !o.properties.contains_key(&(MANA_STAMINA, CURRENT)),
        "nothing set the current"
    );
    assert_eq!(
        paragon_core::saved_current(&w, o, MANA_STAMINA),
        Some(paragon_core::property_current(&w, c, MANA_STAMINA))
    );
    /// Fixture: an attribute of the table (Type ATTRIBUTE).
    const ATTRIBUTE: i32 = 15;
    assert_eq!(paragon_core::saved_current(&w, o, ATTRIBUTE), None);
}
