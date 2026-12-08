//! A creature's properties in its save record and back.
//!
//! What happens on a save (`CreatureProperties::WriteToSave` 0x00797000): three lists, the creature's own properties
//! (0x3FDE), its heroic ones (0x3FDF) and, in the hero's record alone, the party-wide set (0x3FE0); each gets an
//! element for every property of its list that has changed since it was last cleared (`WriteToSaveList` 0x00796CD0
//! asking each `IsModified`), with its index (0x3FE1) and what its class writes. The own properties were cleared as the
//! template loaded, so only what changed since is written; the heroic and party-wide ones never were, so each is
//! written once it is held. On a load (`CreatureProperties::Load` 0x00795E30) each element is handed to the property at
//! its index in its list, which reads it as written, nothing clamped; an index past the list is skipped, and the
//! party-wide list is read for the hero alone (`CCCreature::IsHero` 0x00660A20).

use super::property::SavedProperty;
use super::set::{CreatureProperties, List, saved_list};
use crate::world::World;

/// The three lists of a creature's save record.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavedProperties {
    /// The own properties (list 0x3FDE, 0x00797024).
    pub own: Vec<SavedProperty>,
    /// The heroic ones (list 0x3FDF, 0x00797069).
    pub heroic: Vec<SavedProperty>,
    /// The party-wide set (list 0x3FE0, 0x007970B6), the hero's record's alone.
    pub party: Vec<SavedProperty>,
}

/// `CreatureProperties::WriteToSave` (0x00797000): a creature's properties into its save record; the party-wide set
/// only where `is_hero` (`CMP byte ptr [ESP + 0x28], 0x0` at 0x0079707E; `CCCreatureStats::SaveToStruct` 0x0071BA40
/// passes the creature's +0x7D4 being 1, at 0x0071BB5F). `properties` are the creature's as they are written (its
/// passives swapped, `crate::game::abilities::passives::saved_properties`).
pub fn write_to_save(world: &World, properties: &CreatureProperties, is_hero: bool) -> SavedProperties {
    SavedProperties {
        own: properties.saved(List::Own),
        heroic: properties.saved(List::Heroic),
        party: if is_hero {
            party_properties_saved(world)
        } else {
            Vec::new()
        },
    }
}

/// The party-wide set as the hero's record keeps it (list 0x3FE0).
pub fn party_properties_saved(world: &World) -> Vec<SavedProperty> {
    saved_list(&world.party_properties().properties)
}

/// `CreatureProperties::Load` (0x00795E30): a creature's properties read from its saved record, each element handed to
/// the property at its index in its list (the own list's `ReadFromSave` at 0x00795F23, the heroic at 0x00796032, the
/// party-wide at 0x0079614B), the party-wide list only for the hero (`CMP byte [EBP+0xC], 1` at 0x00796058, the flag
/// `CCCreatureStats::LoadFromStruct` 0x0071EDC0 hands it).
pub fn load(world: &mut World, o: u32, own: &[SavedProperty], heroic: &[SavedProperty], party: &[SavedProperty]) {
    if let Some(x) = world.properties_mut(o) {
        for saved in own {
            x.read_saved(List::Own, saved);
        }
        for saved in heroic {
            x.read_saved(List::Heroic, saved);
        }
    }
    if !party.is_empty() && world.is_hero(o) {
        let party_props = &mut world.party_properties_mut().properties;
        for saved in party {
            if let Ok(index) = usize::try_from(saved.index)
                && let Some(Some(p)) = party_props.get_mut(index)
            {
                p.read_saved(saved);
            }
        }
    }
}

/// A saved party-wide property read back into the one set: its base as read; an index past the set is skipped.
pub fn restore_party_property(world: &mut World, saved: &SavedProperty) {
    let index = usize::try_from(saved.index).ok();
    let party = &mut world.party_properties_mut().properties;
    if let Some(p) = index.and_then(|i| party.get_mut(i)).and_then(Option::as_mut) {
        p.read_saved(saved);
    }
}
