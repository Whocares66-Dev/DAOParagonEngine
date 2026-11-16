//! The party's names, which the dialogue's tokens and the interface's tree read: the hero's first and last name and the
//! dog's (`CCParty` +0x454, +0x470, +0x48C; `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0,
//! `GetFullNameString` 0x0062ECC0, `GetDogNameString` 0x0062ED50), set by `CCParty::SetHero` (0x00630240).

use crate::world::World;
use crate::world::game::Data;

/// The talk-table id of the table `background_defaults` (the scripts' 1001, DAOLib dev/script_commands/item_prop.md,
/// `GetBackgroundDefaultsIndex`) and the hashed column `SetHero` reads the dog's name from.
pub const BACKGROUND_DEFAULTS: i32 = 1001;
pub const DOG_NAME_COLUMN: i32 = 0x1873_D3E9;

/// The party's names. The last name stays empty: nothing in `SetHero` sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyNames {
    pub first: String,
    pub last: String,
    pub dog: String,
}

impl PartyNames {
    /// First, a space, last (0x0062ECC0; the separator is the one wide space at 0x00AF0CA4): a hero named alone has a
    /// trailing space, as the exe's has.
    pub fn full(&self) -> String {
        format!("{} {}", self.first, self.last)
    }
}

/// `GetBackgroundDefaultsIndex` (0x0071BE90, DAOLib dev/script_commands/item_prop.md): race x 1000 + class x 100 +
/// background, the race the creature's racial type, the class property 27 and the background property 37 (their base
/// values, truncated): `GetClass` 0x0071B010 and `GetBackground` 0x0071AFB0 each call vtable slot 5 (0x14), the base
/// getter `CreaturePropertySimple::GetBase` 0x00795A10, on property 27 and 37 (0x25), and truncate it by `_ftol2_sse`.
pub fn background_defaults_index(world: &World, o: u32) -> i32 {
    let Some(c) = world.get(o) else { return -1 };
    // The base as GetBase answers it: the stored one, or the default a property holds before anything sets it.
    let property = |id: i32| crate::world::properties::property(world, o, id, crate::world::properties::BASE) as i32;
    c.state.get("race").copied().unwrap_or(0) * 1000 + property(27) * 100 + property(37)
}

/// `CCParty::SetHero` (0x00630240): the first name becomes the hero's name; and, if the hero has stats, the row of
/// `background_defaults` its background index names gives the dog's name (a talk-table id in the hashed column), kept
/// where the row is not found (a row whose id has no text gives the empty name, as the exe's assignment does). A hero without stats looks row 0 up. The party's hero attribute (+0x1F8)
/// the exe also sets is [`World::hero`] here. No creature: nothing.
pub fn set_hero(world: &mut World, data: Option<&dyn Data>, hero: u32) {
    let Some(h) = world.get(hero) else { return };
    let first = h.strings.get("name").cloned().unwrap_or_default();
    let row = if h.properties.is_empty() {
        0
    } else {
        background_defaults_index(world, hero)
    };
    let dog = data.and_then(|d| {
        let text = d.m2da_int_hashed(BACKGROUND_DEFAULTS, DOG_NAME_COLUMN, row)?;
        // The text is assigned whatever it is, an empty one too (0x00630347).
        Some(d.string(text).unwrap_or_default())
    });
    let names = &mut world.party_state.names;
    names.first = first;
    if let Some(dog) = dog {
        names.dog = dog;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Table;
    impl Data for Table {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
            (table == BACKGROUND_DEFAULTS && column == DOG_NAME_COLUMN && row == 2_301).then_some(77)
        }
        fn string(&self, id: i32) -> Option<String> {
            (id == 77).then(|| "Barkspawn".to_string())
        }
    }

    /// The dog is named by the hero's race, class and background, and the hero's own name is the party's first name; a
    /// hero whose row names no dog leaves the dog it had (`SetHero` 0x00630240).
    #[test]
    fn the_dog_is_named_by_the_heros_background_and_kept_when_the_table_has_none() {
        let mut w = World::default();
        let hero = w.hero();
        {
            let h = w.get_mut(hero).unwrap();
            h.strings.insert("name", "Aldric".to_string());
            h.state.insert("race", 2);
            h.properties.insert((27, crate::world::properties::BASE), 3.0);
            h.properties.insert((37, crate::world::properties::BASE), 1.0);
        }
        assert_eq!(background_defaults_index(&w, hero), 2_301);
        set_hero(&mut w, Some(&Table), hero);
        assert_eq!(w.party_state.names.full(), "Aldric ");
        assert_eq!(w.party_state.names.dog, "Barkspawn");
        w.get_mut(hero).unwrap().state.insert("race", 3);
        set_hero(&mut w, Some(&Table), hero);
        assert_eq!(w.party_state.names.dog, "Barkspawn");
    }

    /// `GetClass` (0x0071B010) and `GetBackground` (0x0071AFB0) read the base through `CreaturePropertySimple::GetBase`
    /// (0x00795A10): a class never set is its row's default, max(Min, 0), and a stored base is truncated toward zero.
    #[test]
    fn background_defaults_index_reads_an_unset_class_as_its_default_base() {
        use crate::world::properties::{BASE, Kind, Row};
        let mut w = World::default();
        let hero = w.hero();
        let row = |min| Row {
            kind: Kind::Simple,
            min,
            max: 10.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        w.property_rows = Some(std::sync::Arc::new(
            [(27, row(2.0)), (37, row(0.0))].into_iter().collect(),
        ));
        {
            let h = w.get_mut(hero).unwrap();
            h.state.insert("race", 1);
            h.properties.insert((37, BASE), 3.9);
        }
        assert_eq!(background_defaults_index(&w, hero), 1_203);
    }

    /// `GetClass` (0x0071B010) calls slot 0x14, the base getter, not the total: a modifier on the class (an attribute-kind
    /// row, which keeps one) leaves the index as the base makes it.
    #[test]
    fn background_defaults_index_reads_the_base_and_not_the_modifier() {
        use crate::world::properties::{BASE, Kind, MODIFIER, Row};
        let mut w = World::default();
        let hero = w.hero();
        let row = |kind| Row {
            kind,
            min: 0.0,
            max: 10.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        w.property_rows = Some(std::sync::Arc::new(
            [(27, row(Kind::Attribute)), (37, row(Kind::Attribute))]
                .into_iter()
                .collect(),
        ));
        {
            let h = w.get_mut(hero).unwrap();
            h.state.insert("race", 4);
            h.properties.insert((27, BASE), 2.0);
            h.properties.insert((27, MODIFIER), 5.0);
            h.properties.insert((37, BASE), 1.0);
            h.properties.insert((37, MODIFIER), 3.0);
        }
        assert_eq!(background_defaults_index(&w, hero), 4_201);
    }

    /// A class or background the creature holds no property for counts 0 (`FLDZ` at 0x0071B059, taken where the property
    /// array is too short or its slot empty): only the race and the property held remain.
    #[test]
    fn background_defaults_index_counts_a_property_not_held_as_zero() {
        use crate::world::properties::{BASE, Kind, Row};
        let mut w = World::default();
        let hero = w.hero();
        let row = Row {
            kind: Kind::Simple,
            min: 0.0,
            max: 10.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        };
        // Only the background is a row of the table: the class (27) is no property the creature holds.
        w.property_rows = Some(std::sync::Arc::new([(37, row)].into_iter().collect()));
        {
            let h = w.get_mut(hero).unwrap();
            h.state.insert("race", 3);
            h.properties.insert((27, BASE), 6.0);
            h.properties.insert((37, BASE), 2.0);
        }
        assert_eq!(background_defaults_index(&w, hero), 3_002);
    }
}
