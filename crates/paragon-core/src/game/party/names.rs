//! The party's names, which the dialogue's tokens and the interface's tree read: the hero's first and last name and the
//! dog's (`CCParty` +0x454, +0x470, +0x48C; `GetFirstNameString` 0x0062ECA0, `GetLastNameString` 0x0062ECB0,
//! `GetFullNameString` 0x0062ECC0, `GetDogNameString` 0x0062ED50), set by `CCParty::SetHero` (0x00630240).

use crate::world::World;
use crate::world::game::Data;

/// The talk-table id of the table `background_defaults` (the scripts' 1001, DAOLib dev/script_commands/item_prop.md,
/// `GetBackgroundDefaultsIndex`) and the hashed `LastName` column (`CRC32_UTF16LE("lastname")`) `SetHero` reads the
/// hero's surname from (DAOLib dev/LAST_NAME_TOKEN.md, issue #328).
pub(crate) const BACKGROUND_DEFAULTS: i32 = 1001;
pub(crate) const LAST_NAME_COLUMN: i32 = 0x1873_D3E9;

/// The party's names: the hero's first and last name (`CCParty` +0x454, +0x470) and the dog's (+0x48C).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PartyNames {
    pub first: String,
    pub last: String,
    pub dog: String,
}

impl PartyNames {
    /// First, a space, last (0x0062ECC0; the separator is the one wide space at 0x00AF0CA4): a hero without a surname
    /// has a trailing space, as the exe's has.
    pub fn full(&self) -> String {
        format!("{} {}", self.first, self.last)
    }
}

/// `GetBackgroundDefaultsIndex` (0x0071BE90, DAOLib dev/script_commands/item_prop.md): race x 1000 + class x 100 +
/// background, the race the creature's racial type, the class property 27 and the background property 37 (their base
/// values, truncated): `GetClass` 0x0071B010 and `GetBackground` 0x0071AFB0 each call vtable slot 5 (0x14), the base
/// getter `CreaturePropertySimple::GetBase` 0x00795A10, on property 27 and 37 (0x25), and truncate it by `_ftol2_sse`.
pub fn background_defaults_index(world: &World, o: u32) -> i32 {
    let Some(c) = world.creature(o) else { return -1 };
    // The base as GetBase answers it: the stored one, or the default a property holds before anything sets it.
    let property = |id: i32| world.property(o, id, crate::world::properties::BASE) as i32;
    c.identity.race * 1000 + property(27) * 100 + property(37)
}

/// `CCParty::SetHero` (0x00630240): the first name becomes the hero's name; and, if the hero has stats, the row of
/// `background_defaults` its background index names gives the hero's surname (`LastName`, column hash `0x1873D3E9`,
/// party +0x470 at 0x00630347), kept where the row is not found (a row whose id has no text gives the empty name, as
/// the exe's assignment does). A hero without stats looks row 0 up. The party's hero attribute (+0x1F8) the exe also
/// sets is [`World::hero`] here. No creature: nothing.
pub fn set_hero(world: &mut World, tables: &dyn Data, hero: u32) {
    let Some(h) = world.get(hero) else { return };
    let first = h.name.text.clone().unwrap_or_default();
    let row = if world
        .properties(hero)
        .is_none_or(crate::world::properties::set::CreatureProperties::is_empty)
    {
        0
    } else {
        background_defaults_index(world, hero)
    };
    // The text is assigned whatever it is, an empty one too (0x00630347).
    let last = tables
        .m2da_int_hashed(BACKGROUND_DEFAULTS, LAST_NAME_COLUMN, row)
        .map(|text| tables.string(text).unwrap_or_default());
    let names = &mut world.party_state_mut().names;
    names.first = first;
    if let Some(last) = last {
        names.last = last;
    }
}
