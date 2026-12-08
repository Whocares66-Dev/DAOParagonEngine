//! The hero's stats file, `<players><folder>\<folder>.xml`: what `GUI::WriteHeroStatsXml` (0x007B8ED0) writes beside
//! the hero's pictures at creation's end (0x007FCD0D), at the inventory's close (`GUIInventory::Close` 0x007315E0) and
//! after a character file (`WriteCharFile` 0x007BE490). The document is TinyXML's, printed by its own `Print`
//! functions; what is here of those is what this one document needs: a declaration, and elements with attributes and
//! child elements.

mod equipment;
mod lists;
#[cfg(test)]
mod tests;
mod xml;

pub use xml::{Element, HeroStatsXml};

use std::path::{Path, PathBuf};

use crate::game::abilities::gate::CURRENT_CLASS;
use crate::game::combat::{HEALTH, MANA_STAMINA};
use crate::game::creature_update::LEVEL;
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::{BASE, CURRENT, TOTAL};
use crate::world::state::object::Object;
use lists::{ability_lists, attribute_list, heroic_lists};

/// The experience property, whose total is the file's `XP` (`PUSH 0x13` at 0x007B9232, its slot +0xC).
pub(crate) const EXPERIENCE: i32 = 19;
/// The background's property, whose base `CCCreatureStats::GetBackground` (0x0071AFB0, `PUSH 0x25`) truncates.
pub const BACKGROUND: i32 = 37;

/// What follows the hero's folder in the `Portrait` attribute (0x00B21CA4, pushed at 0x007B939D) and in the `Avatar`
/// attribute (0x00B21C90, pushed at 0x007B9459): the names of the two pictures `UpdateCharacterPortrait` (0x007B2AF0,
/// [`crate::interface::paperdoll::update_character_portrait`](crate::gui::paperdoll::update_character_portrait)) writes
/// in the same folder.
const PORTRAIT_SUFFIX: &str = "_portrait.png";
const AVATAR_SUFFIX: &str = ".jpg";
/// What follows the folder in the file's own name (0x00AF2B74, appended at 0x007B904A).
const FILE_SUFFIX: &str = ".xml";

/// The backdrop a hero's portrait record holds before `SetPortraitBackground` (0x007FF450) writes it: the tint's
/// starting value, which `PortraitRenderer::ReadPortraitRow` leaves the hero's record with no read (0x007F379B).
const PORTRAIT_TINT_START: f32 = 1.0;

/// `GUI::WriteHeroStatsXml` (0x007B8ED0): the party hero's stats as an XML document, and the file it is saved to.
/// Nothing where the party's hero is no creature (`GetCreatureById` 0x005D58C0, the `JZ` at 0x007B8F7A). `players` is
/// the `PLAYERS` alias (0x00ADFBE8 through `Aliases::Find` 0x004CA8D0), the characters' folder, and `folder` the save
/// game's character folder (`g_clientExoApp` +0x14C, its string at +0x18, 0x007B8F88).
///
/// The `PlayerCharacter` element's attributes, in order:
/// - `Name`, the hero's name (its LocString at +0xD4, 0x007B92D9); `Folder`, the folder; `Portrait` and `Avatar`, the
///   folder with [`PORTRAIT_SUFFIX`] and with [`AVATAR_SUFFIX`];
/// - `Race` (stats +0xB0, 0x00719EA0), `Class` (`GetClass` 0x0071B010), `Gender` (the appearance's byte +0x50,
///   0x007B9549);
/// - `Area`, the name of the module's current area (`CCModule::CurrentArea` 0x005FE470, the area's LocString at +0x158,
///   0x007B91EB), empty with none; `Origin` (`GetBackground` 0x0071AFB0); `SoundSet` (creature +0x96C);
/// - `Money`, the purse of the hero's inventory (+0xBF0, +0x28, +0x90: the party's);
/// - `CurrentHealth` and `MaxHealth`, health's current (slot +0x24) and total (slot +0xC), and `CurrentStamina` and
///   `MaxStamina`, the same of mana or stamina, each truncated;
/// - `Level` (`GetLevel` 0x00630460), `XP` (the experience's total, truncated) and `XPNeeded`: the experience table's
///   rows are read in order into one int, the walk stopping at the first above the hero's experience (`JG` at
///   0x007B92CC), so it is the next level's threshold, the last row's where the hero is past every one, and 0 with no
///   table or no row (0x007B920D);
/// - `Platform`, `PC` (0x00AE1CD4);
/// - `Tint`, the backdrop of the hero's portrait record (+0x598, +0x6C), truncated.
///
/// Its children, in order:
/// - `SpellList`, `TalentList` and `SkillList`: the hero's abilities of types 2, 1 and 3 (`GetAbilityVector`
///   0x007199D0), each a `Spell`, `Talent` or `Skill` with its `Index` in the vector and its `ID`;
/// - `StatList`: for each of the six attributes, an element named by the property's label in properties.gda, with the
///   property's `Base` and `Modifier`, truncated;
/// - `HeroicStatList` and `HeroicPartyStatList`: for each row of HeroicStats and of HeroicPartyStats from row index 1,
///   an element named by the row's label with the row's `ID` and that property's `Current`, `Base` and `Total` on the
///   hero (0x006437A0, 0x006436B0, 0x006435C0), truncated; a table not found gives an empty list (0x007B9E64,
///   0x007BA07E). The label is read into one string for the whole list (made at 0x007B9E6A), so a row with none takes
///   the row before's;
/// - `EquippedItems`, with `ActiveSet` the equipment's active weapon set (0x00797410): a `Slot` for each item of the
///   hero's equipment as its iterator walks it (`EquipmentItemIteratorImpl` 0x00797510: the live slots, then set 0's
///   store, then set 1's). `Index` is the item's slot. In a slot of 0, 1 or 2 (0x007BA3C9 to 0x007BA3D5) `Set` is the
///   active set, or for an item among the stored ones (`Equipment::GetStoredItemIds` 0x00798190, compared by id at
///   0x007BA412) the other set: 1 where the active one is 0, else 0 (`SETZ` at 0x007BA421). `ResRef` is the item's tag
///   (+0xB8), `StackSize` its stack (+0x5F0) where that is above 1 (0x007BA49B). An item with properties
///   (`ForScript_GetItemProperties` 0x00756950 with its sub-items, `PUSH 0x1` at 0x007BA4C2) has an `ItemPropertyList`
///   and an `ItemPropertyPowerList`, the one an `ItemProperty` and the other an `ItemPropertyPower` for each property:
///   its `Index` in the list and as `ID` the property, or its power (`ForScript_GetItemPropertyPower` 0x007556D0 with
///   the sub-items).
///
/// Left:
/// - the tests of the party (0x007B8F45), of the hero's appearance and stats (0x007B91AD, 0x007B91B5) and of the save
///   game (0x007B8F82, then the path's length at 0x007B90D6): the party is the player's from the start, every creature
///   is made with its appearance and stats, and the client is made with its `SaveGame`, so the game cannot reach a
///   miss;
/// - the test of the hero's portrait record (0x007B97E0), without which no `Tint` is set: `CCCreature::InitMembers`
///   (0x006B4070) makes every creature its record;
/// - an ability with no row in abi_base, whose `ID` would stay 0 (`CRules::GetInt` 0x00A2CCC0 at 0x007B98B0 writes only
///   a cell it finds): `AddAbility` (0x0071EAC0) keeps no ability without its row's type, so each `ID` is the ability's
///   own;
/// - properties.gda not found (0x007B9CEF, whose answer is called through untested): the install never lacks it;
/// - `operator new` answering null for an element (0x007B910C and its like): the exe's own allocation failure;
/// - the abilities' labels (`CRules::GetString` 0x00A2CC40 at 0x007B98EC) and each item's name (0x007BA36C), read and
///   used for nothing.
pub fn write_hero_stats_xml(
    world: &World,
    data: Option<&dyn Data>,
    players: &Path,
    folder: &str,
) -> Option<HeroStatsXml> {
    let hero = world.hero();
    let h = world.get(hero)?;
    let abilities = world.abilities(hero)?;
    let hc = world.creature(hero)?;
    // `LocString::GetText` (0x004D1EB0): the talk table's text of a name's string reference.
    let text = |o: &Object| {
        let strref = o.name.strref.filter(|&id| id >= 0);
        strref.and_then(|id| data?.string(id))
    };
    let value = |id: i32, kind: crate::world::properties::PropertyValue| world.property(hero, id, kind) as i32;

    let area = crate::game::party::selection::current_area(world)
        .and_then(|a| world.get(a))
        .and_then(text)
        .unwrap_or_default();
    let xp = value(EXPERIENCE, TOTAL);
    let xp_needed = lists::xp_needed(data, xp);

    let mut root = Element::new("PlayerCharacter");
    let name = h.name.text.clone().or_else(|| text(h)).unwrap_or_default();
    root.set_text_attribute("Name", name);
    root.set_text_attribute("Folder", folder);
    root.set_text_attribute("Portrait", [folder, PORTRAIT_SUFFIX].concat());
    root.set_text_attribute("Avatar", [folder, AVATAR_SUFFIX].concat());
    root.set_attribute("Race", hc.identity.race);
    root.set_attribute("Class", value(CURRENT_CLASS, BASE));
    root.set_attribute("Gender", crate::world::creature::appearance::gender(Some(hc)) as u8);
    root.set_text_attribute("Area", area);
    root.set_attribute("Origin", value(BACKGROUND, BASE));
    root.set_text_attribute("SoundSet", hc.voice.sound_set.as_str());
    root.set_attribute("Money", world.money(hero));
    root.set_attribute("CurrentHealth", value(HEALTH, CURRENT));
    root.set_attribute("MaxHealth", value(HEALTH, TOTAL));
    root.set_attribute("CurrentStamina", value(MANA_STAMINA, CURRENT));
    root.set_attribute("MaxStamina", value(MANA_STAMINA, TOTAL));
    root.set_attribute("Level", value(LEVEL, TOTAL));
    root.set_attribute("XP", xp);
    root.set_attribute("XPNeeded", xp_needed);
    root.set_text_attribute("Platform", "PC");
    let tint = hc.portrait_background.unwrap_or(PORTRAIT_TINT_START);
    root.set_attribute("Tint", tint as i32);

    root.children.extend(ability_lists(abilities));
    root.children.push(attribute_list(data, value));
    root.children.extend(heroic_lists(data, value));
    root.children.push(equipment::equipped_items(world, hero)?);

    let mut wide = players.join(folder);
    wide.push([folder, FILE_SUFFIX].concat());
    let narrow: String = wide
        .to_string_lossy()
        .encode_utf16()
        .map(|unit| char::from(unit as u8))
        .collect();
    Some(HeroStatsXml {
        path: PathBuf::from(narrow),
        player_character: root,
    })
}
