//! The hero's stats file, `<players><folder>\<folder>.xml`: what `GUI::WriteHeroStatsXml` (0x007B8ED0) writes beside the
//! hero's pictures at creation's end (0x007FCD0D), at the inventory's close (`GUIInventory::Close` 0x007315E0) and after a
//! character file (`WriteCharFile` 0x007BE490). The document is TinyXML's, printed by its own `Print` functions; what is
//! here of those is what this one document needs: a declaration, and elements with attributes and child elements.

use std::path::{Path, PathBuf};

use crate::TABLE_ABILITIES;
use crate::game::combat::abilities::{SKILL, SPELL, TALENT};
use crate::game::combat::{HEALTH, MANA_STAMINA};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO};
use crate::scripting::commands::Functions;
use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL, property};
use crate::world::state::object::Object;
use crate::world::state::object::ObjectType;

/// The experience property, whose total is the file's `XP` (`PUSH 0x13` at 0x007B9232, its slot +0xC).
const EXPERIENCE: i32 = 19;
/// The level's property: `CCCreature::GetLevel` (0x00630460) truncates the total (+0x78) of the creature's sixteenth
/// attribute record (`CMP EAX, 0xf` at 0x0063047D), which mirrors property 15.
const LEVEL: i32 = 15;
/// The class's property, whose base `CCCreatureStats::GetClass` (0x0071B010) truncates.
const CLASS: i32 = 27;
/// The background's property, whose base `CCCreatureStats::GetBackground` (0x0071AFB0, `PUSH 0x25`) truncates.
const BACKGROUND: i32 = 37;

/// The experience table, which the exe finds by its name `exptable` (0x00B21CBC, `GdaStore::FindTableByName` 0x004E0590
/// at 0x007B9284): m2da_base's row 164, the table `CCParty::CCParty` reads the level cap from by that number.
const TABLE_EXPERIENCE: i32 = 164;
/// The experience table's column each row's threshold is read from (`PUSH 0xa0f02e99` at 0x007B92BE).
const XP_COLUMN: i32 = 0xA0F0_2E99_u32 as i32;
/// properties.gda (`PUSH 0x62` at 0x007B9CE5), whose labels name the `StatList`'s elements.
const TABLE_PROPERTIES: i32 = 98;
/// HeroicStats (`PUSH 0x10d` at 0x007B9E56) and HeroicPartyStats (`PUSH 0x10e` at 0x007BA070).
const TABLE_HEROIC: i32 = 269;
const TABLE_HEROIC_PARTY: i32 = 270;
/// The label column of those three tables (`PUSH 0x1f872a59` at 0x007B9D05, 0x007B9E7B and 0x007BA095): its text is the
/// element's name.
const LABEL_COLUMN: i32 = 0x1F87_2A59;
/// The properties the `StatList` lists, in its order: the six attributes (the dwords stored at 0x007B9C95 to
/// 0x007B9CBD).
const STAT_LIST: [i32; 6] = [1, 2, 3, 4, 5, 6];
/// The row index the two heroic lists start at (`MOV EBP, 0x1` at 0x007B9EA9 and 0x007BA0C3): row 0 is in neither.
const HEROIC_FIRST_ROW: i32 = 1;

/// What follows the hero's folder in the `Portrait` attribute (0x00B21CA4, pushed at 0x007B939D) and in the `Avatar`
/// attribute (0x00B21C90, pushed at 0x007B9459): the names of the two pictures `UpdateCharacterPortrait` (0x007B2AF0,
/// [`crate::interface::paperdoll::update_character_portrait`]) writes in the same folder.
const PORTRAIT_SUFFIX: &str = "_portrait.png";
const AVATAR_SUFFIX: &str = ".jpg";
/// What follows the folder in the file's own name (0x00AF2B74, appended at 0x007B904A).
const FILE_SUFFIX: &str = ".xml";

/// The backdrop a hero's portrait record holds before `SetPortraitBackground` (0x007FF450) writes it: the tint's starting
/// value, which `PortraitRenderer::ReadPortraitRow` leaves the hero's record with no read (0x007F379B).
const PORTRAIT_TINT_START: f32 = 1.0;

/// One indent of TinyXML's print (the string at 0x00AEEAB0, written once for each level at 0x004B5EE4 and 0x004B5FF0).
const INDENT: &str = "    ";
/// The declaration as `TiXmlDeclaration`'s print writes it (0x004B6890) for the version `1.0` (0x00AEB35C) and the
/// encoding `UTF-8` (0x00AEF1AC) the function gives it (0x007B9116 to 0x007B9127); its empty standalone (0x00ADFF52) is
/// not printed (the length's test at 0x004B6962).
const DECLARATION: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>";

/// A `TiXmlElement`: its name, its attributes in the order first set, and its child elements in the order linked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Element {
    pub name: String,
    pub attributes: Vec<(String, String)>,
    pub children: Vec<Element>,
}

impl Element {
    fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    /// `TiXmlElement::SetAttribute` (0x004B5DE0): the value of the attribute of that name where the element has one
    /// (0x004B5E31), else a new attribute after the others (0x004B5E6D). An int is given as its decimal text (0x004B6E90).
    fn set_attribute(&mut self, name: &str, value: impl ToString) {
        let value = value.to_string();
        match self.attributes.iter_mut().find(|(n, _)| n == name) {
            Some(held) => held.1 = value,
            None => self.attributes.push((name.to_owned(), value)),
        }
    }

    /// The value of the attribute of that name.
    pub fn attribute(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, value)| value.as_str())
    }

    /// The first child element of that name.
    pub fn child(&self, name: &str) -> Option<&Element> {
        self.children.iter().find(|c| c.name == name)
    }

    /// `TiXmlElement`'s print (0x004B5ED0) at `depth`: the indent, `<` and the name as it is, each attribute after a
    /// space, then ` />` for an element with no child (0x004B5F4D), else `>`, each child on a line of its own one level
    /// in (0x004B5FB5, 0x004B5FCF), and the closing tag on its own line at the element's indent (0x004B5FD8 to
    /// 0x004B6010).
    fn print(&self, out: &mut String, depth: usize) {
        out.push_str(&INDENT.repeat(depth));
        out.push('<');
        out.push_str(&self.name);
        for (name, value) in &self.attributes {
            out.push(' ');
            print_attribute(out, name, value);
        }
        if self.children.is_empty() {
            out.push_str(" />");
            return;
        }
        out.push('>');
        for child in &self.children {
            out.push('\n');
            child.print(out, depth + 1);
        }
        out.push('\n');
        out.push_str(&INDENT.repeat(depth));
        out.push_str("</");
        out.push_str(&self.name);
        out.push('>');
    }
}

/// `TiXmlAttribute`'s print (0x004B64F0): the name and the value, both encoded, the value between double quotes, or
/// between single ones where the value as held has a double quote in it (the search from 0x004B654B).
fn print_attribute(out: &mut String, name: &str, value: &str) {
    let quote = if value.contains('"') { '\'' } else { '"' };
    out.push_str(&encode_string(name));
    out.push('=');
    out.push(quote);
    out.push_str(&encode_string(value));
    out.push(quote);
}

/// `TiXmlBase::EncodeString` (0x004B5AA0): `&`, `<`, `>`, `"` and `'` as their entities, a character below 0x20 as
/// `&#xNN;` (the format at 0x004B5B8F), any other as it is. An `&` that begins `&#x` with a character after it is a
/// character reference kept as written: it is copied up to its `;`, or to the string's last character where it has none.
fn encode_string(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '&' && i + 2 < chars.len() && chars[i + 1] == '#' && chars[i + 2] == 'x' {
            while i + 1 < chars.len() {
                out.push(chars[i]);
                i += 1;
                if chars[i] == ';' {
                    break;
                }
            }
            continue;
        }
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("&#x{:02X};", u32::from(c))),
            c => out.push(c),
        }
        i += 1;
    }
    out
}

/// What `GUI::WriteHeroStatsXml` (0x007B8ED0) saves: the file's path and its `PlayerCharacter` element.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeroStatsXml {
    /// `<players><folder>\<folder>.xml` (0x007B8FF3 to 0x007B904A) as `TiXmlDocument::SaveFile` (0x004B63B0) is given it:
    /// narrowed from the wide string by keeping each character's low byte (0x004C3AE0 at 0x007BA6EF, the byte copied at
    /// 0x004C3B8D), the bytes taken here as Latin-1.
    pub path: PathBuf,
    /// The document's one element, after its declaration.
    pub player_character: Element,
}

impl HeroStatsXml {
    /// The document as `TiXmlDocument`'s print writes it (0x004B5710): the declaration and the element, a line end
    /// after each (0x004B572D). No byte order mark comes first: the document is made with its flag clear (+0x44 at
    /// 0x004B6181, tested at 0x004B56B3).
    pub fn text(&self) -> String {
        let mut out = format!("{DECLARATION}\n");
        self.player_character.print(&mut out, 0);
        out.push('\n');
        out
    }

    /// The file's bytes: [`Self::text`] through the text stream `SaveFile` opens (`fopen_s` with the mode at 0x00AE0C04,
    /// 0x004B53E0), which writes each line end as a carriage return and a line feed.
    pub fn file_bytes(&self) -> Vec<u8> {
        self.text().replace('\n', "\r\n").into_bytes()
    }
}

/// `GUI::WriteHeroStatsXml` (0x007B8ED0): the party hero's stats as an XML document, and the file it is saved to.
/// Nothing where the party's hero is no creature (`GetCreatureById` 0x005D58C0, the `JZ` at 0x007B8F7A). `players` is the
/// `PLAYERS` alias (0x00ADFBE8 through `Aliases::Find` 0x004CA8D0), the characters' folder, and `folder` the save game's
/// character folder (`g_clientExoApp` +0x14C, its string at +0x18, 0x007B8F88).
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
/// - `StatList`: for each of [`STAT_LIST`], an element named by the property's label in properties.gda, with the
///   property's `Base` and `Modifier`, truncated;
/// - `HeroicStatList` and `HeroicPartyStatList`: for each row of HeroicStats and of HeroicPartyStats from row index 1, an
///   element named by the row's label with the row's `ID` and that property's `Current`, `Base` and `Total` on the hero
///   (0x006437A0, 0x006436B0, 0x006435C0), truncated; a table not found gives an empty list (0x007B9E64, 0x007BA07E).
///   The label is read into one string for the whole list (made at 0x007B9E6A), so a row with none takes the row
///   before's;
/// - `EquippedItems`, with `ActiveSet` the equipment's active weapon set (0x00797410): a `Slot` for each item of the
///   hero's equipment as its iterator walks it (`EquipmentItemIteratorImpl` 0x00797510: the live slots, then set 0's
///   store, then set 1's). `Index` is the item's slot. In a slot of 0, 1 or 2 (0x007BA3C9 to 0x007BA3D5) `Set` is the
///   active set, or for an item among the stored ones (`Equipment::GetStoredItemIds` 0x00798190, compared by id at
///   0x007BA412) the other set: 1 where the active one is 0, else 0 (`SETZ` at 0x007BA421). `ResRef` is the item's tag
///   (+0xB8), `StackSize` its stack (+0x5F0) where that is above 1 (0x007BA49B). An item with properties
///   (`ForScript_GetItemProperties` 0x00756950 with its sub-items, `PUSH 0x1` at 0x007BA4C2) has an `ItemPropertyList`
///   and an `ItemPropertyPowerList`, the one an `ItemProperty` and the other an `ItemPropertyPower` for each property:
///   its `Index` in the list and as `ID` the property, or its power (`ForScript_GetItemPropertyPower` 0x007556D0 with the
///   sub-items).
///
/// Left:
/// - the tests of the party (0x007B8F45), of the hero's appearance and stats (0x007B91AD, 0x007B91B5) and of the save
///   game (0x007B8F82, then the path's length at 0x007B90D6): the party is the player's from the start, every creature
///   is made with its appearance and stats, and the client is made with its `SaveGame`, so the game cannot reach a miss;
/// - the test of the hero's portrait record (0x007B97E0), without which no `Tint` is set: `CCCreature::InitMembers`
///   (0x006B4070) makes every creature its record;
/// - an ability with no row in abi_base, whose `ID` would stay 0 (`CRules::GetInt` 0x00A2CCC0 at 0x007B98B0 writes only
///   a cell it finds): `AddAbility` (0x0071EAC0) keeps no ability without its row's type, so each `ID` is the ability's
///   own;
/// - properties.gda not found (0x007B9CEF, whose answer is called through untested): the install never lacks it;
/// - `operator new` answering null for an element (0x007B910C and its like): the exe's own allocation failure;
/// - the abilities' labels (`CRules::GetString` 0x00A2CC40 at 0x007B98EC) and each item's name (0x007BA36C), read and
///   used for nothing.
pub fn write_hero_stats_xml(f: &Functions<'_>, players: &Path, folder: &str) -> Option<HeroStatsXml> {
    let world = &*f.world;
    let data = f.data;
    let hero = world.hero();
    let h = world.get(hero).filter(|h| h.kind == ObjectType::Creature)?;
    // `LocString::GetText` (0x004D1EB0): the talk table's text of a name's string reference.
    let text = |o: &Object| {
        let strref = o.state.get("name_strref").copied().filter(|&id| id >= 0);
        strref.and_then(|id| data?.string(id))
    };
    let value = |id: i32, kind: i32| property(world, hero, id, kind) as i32;

    let area = crate::game::party::selection::current_area(world)
        .and_then(|a| world.get(a))
        .and_then(text)
        .unwrap_or_default();
    let xp = value(EXPERIENCE, TOTAL);
    let mut xp_needed = 0;
    if let Some(d) = data {
        for index in 0..d.m2da_rows(TABLE_EXPERIENCE, "").unwrap_or(0) {
            // A read that writes nothing leaves the int as the row before left it (the one local at [ESP+0x50]).
            let read = d
                .m2da_row_id(TABLE_EXPERIENCE, index, "")
                .and_then(|row| d.m2da_int_hashed(TABLE_EXPERIENCE, XP_COLUMN, row));
            xp_needed = read.unwrap_or(xp_needed);
            if xp_needed > xp {
                break;
            }
        }
    }

    let mut root = Element::new("PlayerCharacter");
    let name = h.strings.get("name").cloned().or_else(|| text(h)).unwrap_or_default();
    root.set_attribute("Name", name);
    root.set_attribute("Folder", folder);
    root.set_attribute("Portrait", format!("{folder}{PORTRAIT_SUFFIX}"));
    root.set_attribute("Avatar", format!("{folder}{AVATAR_SUFFIX}"));
    root.set_attribute("Race", h.state.get("race").copied().unwrap_or(0));
    root.set_attribute("Class", value(CLASS, BASE));
    root.set_attribute("Gender", h.state.get("gender").copied().unwrap_or(0) as u8);
    root.set_attribute("Area", area);
    root.set_attribute("Origin", value(BACKGROUND, BASE));
    let sound_set = h.strings.get(crate::world::creature::set_sound_set::SOUND_SET);
    root.set_attribute("SoundSet", sound_set.map_or("", String::as_str));
    root.set_attribute("Money", world.money(hero));
    root.set_attribute("CurrentHealth", value(HEALTH, CURRENT));
    root.set_attribute("MaxHealth", value(HEALTH, TOTAL));
    root.set_attribute("CurrentStamina", value(MANA_STAMINA, CURRENT));
    root.set_attribute("MaxStamina", value(MANA_STAMINA, TOTAL));
    root.set_attribute("Level", value(LEVEL, TOTAL));
    root.set_attribute("XP", xp);
    root.set_attribute("XPNeeded", xp_needed);
    root.set_attribute("Platform", "PC");
    let tint = h.creature.portrait_background.unwrap_or(PORTRAIT_TINT_START);
    root.set_attribute("Tint", tint as i32);

    let type_of = |ability: i32| data?.m2da_int(TABLE_ABILITIES, "AbilityType", ability, "");
    for (list, entry, kind) in [
        ("SpellList", "Spell", SPELL),
        ("TalentList", "Talent", TALENT),
        ("SkillList", "Skill", SKILL),
    ] {
        let mut list = Element::new(list);
        for (index, ability) in h.abilities.of_type(kind, type_of).into_iter().enumerate() {
            let mut e = Element::new(entry);
            e.set_attribute("Index", index);
            e.set_attribute("ID", ability);
            list.children.push(e);
        }
        root.children.push(list);
    }

    let mut stats = Element::new("StatList");
    for id in STAT_LIST {
        let label = data.and_then(|d| d.m2da_string_hashed(TABLE_PROPERTIES, LABEL_COLUMN, id));
        let mut e = Element::new(label.unwrap_or_default());
        e.set_attribute("Base", value(id, BASE));
        e.set_attribute("Modifier", value(id, MODIFIER));
        stats.children.push(e);
    }
    root.children.push(stats);

    for (list, table) in [
        ("HeroicStatList", TABLE_HEROIC),
        ("HeroicPartyStatList", TABLE_HEROIC_PARTY),
    ] {
        let mut list = Element::new(list);
        if let Some(d) = data
            && let Some(rows) = d.m2da_rows(table, "")
        {
            let (mut label, mut id) = (String::new(), 0);
            for index in HEROIC_FIRST_ROW..rows {
                // The row's ID column (0x66FBC936, its int by the row's index at 0x007B9EE9) is the row's id.
                id = d.m2da_row_id(table, index, "").unwrap_or(id);
                if let Some(read) = d.m2da_string_hashed(table, LABEL_COLUMN, id) {
                    label = read;
                }
                let mut e = Element::new(label.clone());
                e.set_attribute("ID", id);
                e.set_attribute("Current", value(id, CURRENT));
                e.set_attribute("Base", value(id, BASE));
                e.set_attribute("Total", value(id, TOTAL));
                list.children.push(e);
            }
        }
        root.children.push(list);
    }

    let active = crate::game::items::active_set(world, hero);
    let mut equipped = Element::new("EquippedItems");
    equipped.set_attribute("ActiveSet", active);
    let worn = h.equipped.iter().map(|(&slot, &item)| (slot, item, false));
    let stored = h.weapon_sets.iter().map(|(&(_, slot), &item)| (slot, item, true));
    for (slot, item, stored) in worn.chain(stored) {
        let Some(o) = world.get(item) else { continue };
        let mut e = Element::new("Slot");
        e.set_attribute("Index", slot);
        if [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO].contains(&slot) {
            let set = if stored { i32::from(active == 0) } else { active };
            e.set_attribute("Set", set);
        }
        e.set_attribute("ResRef", &o.tag);
        let stack = o.item.as_ref().map_or(0, |i| i.stack);
        if stack > 1 {
            e.set_attribute("StackSize", stack);
        }
        let properties = f.item_property_ids(item, true);
        if !properties.is_empty() {
            let mut ids = Element::new("ItemPropertyList");
            let mut powers = Element::new("ItemPropertyPowerList");
            for (index, item_property) in properties.into_iter().enumerate() {
                let mut id = Element::new("ItemProperty");
                id.set_attribute("Index", index);
                id.set_attribute("ID", item_property);
                ids.children.push(id);
                let mut power = Element::new("ItemPropertyPower");
                power.set_attribute("Index", index);
                power.set_attribute("ID", f.item_property_power(item, item_property, true));
                powers.children.push(power);
            }
            e.children.push(ids);
            e.children.push(powers);
        }
        equipped.children.push(e);
    }
    root.children.push(equipped);

    let wide = players.join(folder).join(format!("{folder}{FILE_SUFFIX}"));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::World;
    use crate::world::game::Data;
    use std::collections::HashMap;

    /// Fixture: the tables the function reads, by what it asks them.
    #[derive(Default)]
    struct Tables {
        /// A table's row ids in index order.
        rows: HashMap<i32, Vec<i32>>,
        /// An int cell by (table, column hash, row id).
        ints: HashMap<(i32, i32, i32), i32>,
        /// A string cell by (table, column hash, row id).
        labels: HashMap<(i32, i32, i32), String>,
        /// abi_base's AbilityType by ability.
        types: HashMap<i32, i32>,
        /// The talk table.
        strings: HashMap<i32, String>,
    }

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            if table == TABLE_ABILITIES && column == "AbilityType" {
                return self.types.get(&row).copied();
            }
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn string(&self, id: i32) -> Option<String> {
            self.strings.get(&id).cloned()
        }
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            self.rows.get(&table).map(|r| r.len() as i32)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            self.rows.get(&table)?.get(usize::try_from(index).ok()?).copied()
        }
        fn m2da_int_hashed(&self, table: i32, column: i32, row: i32) -> Option<i32> {
            self.ints.get(&(table, column, row)).copied()
        }
        fn m2da_string_hashed(&self, table: i32, column: i32, row: i32) -> Option<String> {
            self.labels.get(&(table, column, row)).cloned()
        }
    }

    impl Tables {
        /// A table of those rows, each an id and its label.
        fn labelled(mut self, table: i32, rows: &[(i32, &str)]) -> Self {
            self.rows.insert(table, rows.iter().map(|r| r.0).collect());
            for (id, label) in rows {
                self.labels.insert((table, LABEL_COLUMN, *id), (*label).to_owned());
            }
            self
        }

        /// The experience table with a row for each threshold, ids from 0.
        fn experience(mut self, thresholds: &[i32]) -> Self {
            self.rows
                .insert(TABLE_EXPERIENCE, (0..thresholds.len() as i32).collect());
            for (id, xp) in thresholds.iter().enumerate() {
                self.ints.insert((TABLE_EXPERIENCE, XP_COLUMN, id as i32), *xp);
            }
            self
        }
    }

    /// What the function answers for the world's hero, the characters' folder `players`.
    fn written(w: &mut World, data: &Tables, folder: &str) -> Option<HeroStatsXml> {
        let mut f = Functions::new(w);
        f.data = Some(data);
        write_hero_stats_xml(&f, Path::new("players"), folder)
    }

    /// The `PlayerCharacter` element written for the folder `Ana`.
    fn player(w: &mut World, data: &Tables) -> Element {
        written(w, data, "Ana")
            .expect("the hero is a creature")
            .player_character
    }

    fn set(w: &mut World, id: i32, kind: i32, value: f32) {
        let hero = w.hero();
        w.get_mut(hero).unwrap().properties.insert((id, kind), value);
    }

    /// An item tagged `tag` with that stack and those (property, power) entries.
    fn item(w: &mut World, tag: &str, stack: i32, properties: &[(i32, i32)]) -> u32 {
        let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack,
            properties: properties.to_vec(),
            ..ItemTemplate::default()
        });
        w.get_mut(i).unwrap().item = Some(data);
        i
    }

    fn pairs(e: &Element) -> Vec<(&str, &str)> {
        e.attributes.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect()
    }

    fn names(elements: &[Element]) -> Vec<&str> {
        elements.iter().map(|e| e.name.as_str()).collect()
    }

    /// Each child of a list as its name, its Index and its ID.
    fn entries(list: &Element) -> Vec<(&str, Option<&str>, Option<&str>)> {
        list.children
            .iter()
            .map(|e| (e.name.as_str(), e.attribute("Index"), e.attribute("ID")))
            .collect()
    }

    /// 0x007B8F7A: the party's hero found as no creature (`GetCreatureById` null) leaves the function with nothing made.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_makes_nothing_where_the_hero_is_no_creature() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().kind = ObjectType::Placeable;
        assert_eq!(written(&mut w, &Tables::default(), "Ana"), None);
    }

    /// 0x007B8FF3 to 0x007B904A: the file is `<players><folder>\<folder>.xml`.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_names_the_file_by_the_folder_inside_it() {
        let mut w = World::default();
        let made = written(&mut w, &Tables::default(), "Ana").unwrap();
        assert_eq!(made.path, Path::new("players").join("Ana").join("Ana.xml"));
    }

    /// 0x007BA6EF (0x004C3AE0, the byte copied at 0x004C3B8D): the path SaveFile is given keeps each wide character's low
    /// byte, so one above 0xFF becomes another character and one below is itself; the Folder attribute keeps the name.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_narrows_the_path_to_each_characters_low_byte() {
        let mut w = World::default();
        // U+0142 keeps its low byte 0x42, `B`; U+00E9 is its own low byte.
        let made = written(&mut w, &Tables::default(), "E\u{142}k\u{e9}").unwrap();
        let narrow = "EBk\u{e9}";
        assert_eq!(
            made.path,
            Path::new("players").join(narrow).join(format!("{narrow}.xml"))
        );
        assert_eq!(made.player_character.attribute("Folder"), Some("E\u{142}k\u{e9}"));
    }

    /// 0x007B9116 to 0x007B918B and 0x004B5710: the declaration of version 1.0 and encoding UTF-8 on the first line, with
    /// no byte order mark before it (+0x44 clear), then the one `PlayerCharacter` element, a line end after each.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_prints_the_declaration_then_the_one_element() {
        let mut w = World::default();
        let text = written(&mut w, &Tables::default(), "Ana").unwrap().text();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>");
        assert!(lines[1].starts_with("<PlayerCharacter "));
        assert_eq!(lines.last(), Some(&"</PlayerCharacter>"));
        assert!(text.ends_with("</PlayerCharacter>\n"));
        assert_eq!(text.matches("<PlayerCharacter").count(), 1);
    }

    /// 0x007B9320 to 0x007B9800 and the seven LinkEndChild calls after: the attributes and the children in the exe's order.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_sets_the_attributes_and_children_in_order() {
        let mut w = World::default();
        let root = player(&mut w, &Tables::default());
        let attributes: Vec<&str> = root.attributes.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(
            attributes,
            [
                "Name",
                "Folder",
                "Portrait",
                "Avatar",
                "Race",
                "Class",
                "Gender",
                "Area",
                "Origin",
                "SoundSet",
                "Money",
                "CurrentHealth",
                "MaxHealth",
                "CurrentStamina",
                "MaxStamina",
                "Level",
                "XP",
                "XPNeeded",
                "Platform",
                "Tint"
            ]
        );
        assert_eq!(
            names(&root.children),
            [
                "SpellList",
                "TalentList",
                "SkillList",
                "StatList",
                "HeroicStatList",
                "HeroicPartyStatList",
                "EquippedItems"
            ]
        );
    }

    /// 0x007B92D9, 0x007B939D, 0x007B9459, 0x007B97C0: the hero's name, the folder, the folder with `_portrait.png` and
    /// with `.jpg`, and the platform `PC`.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_names_the_hero_the_folder_and_its_pictures() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().strings.insert("name", "Ana Maria".to_owned());
        let root = player(&mut w, &Tables::default());
        assert_eq!(root.attribute("Name"), Some("Ana Maria"));
        assert_eq!(root.attribute("Folder"), Some("Ana"));
        assert_eq!(root.attribute("Portrait"), Some("Ana_portrait.png"));
        assert_eq!(root.attribute("Avatar"), Some("Ana.jpg"));
        assert_eq!(root.attribute("Platform"), Some("PC"));
    }

    /// 0x007B951F to 0x007B95F9: the racial type, the class's and the background's base truncated, the appearance's
    /// gender byte and the sound set's name.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_race_class_gender_origin_and_sound_set() {
        let mut w = World::default();
        let hero = w.hero();
        {
            let h = w.get_mut(hero).unwrap();
            h.state.insert("race", 3);
            h.state.insert("gender", 2);
            h.strings.insert(
                crate::world::creature::set_sound_set::SOUND_SET,
                "ss_pc_fhuman_wise".to_owned(),
            );
        }
        set(&mut w, CLASS, BASE, 2.9);
        set(&mut w, BACKGROUND, BASE, 4.2);
        let root = player(&mut w, &Tables::default());
        assert_eq!(root.attribute("Race"), Some("3"));
        assert_eq!(root.attribute("Class"), Some("2"));
        assert_eq!(root.attribute("Gender"), Some("2"));
        assert_eq!(root.attribute("Origin"), Some("4"));
        assert_eq!(root.attribute("SoundSet"), Some("ss_pc_fhuman_wise"));
    }

    /// 0x007B91EB to 0x007B9202: the current area's name text; 0x007B91E9: empty where the module has no current area.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_the_current_areas_name_or_none() {
        let mut data = Tables::default();
        data.strings.insert(55, "Ostagar".to_owned());
        let mut w = World::default();
        let module = w.module();
        let area = w.add(ObjectType::Area, "ost100ar", "ost100ar", module, Vec3::ZERO);
        w.get_mut(area).unwrap().state.insert("name_strref", 55);
        w.stage_area = Some(area);
        assert_eq!(player(&mut w, &data).attribute("Area"), Some("Ostagar"));

        let mut nowhere = World::default();
        let hero = nowhere.hero();
        nowhere.stage_area = None;
        nowhere.get_mut(hero).unwrap().area = OBJECT_INVALID;
        assert_eq!(player(&mut nowhere, &data).attribute("Area"), Some(""));
    }

    /// 0x007B9621 to 0x007B9649: the purse of the hero's inventory.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_the_heros_money() {
        let mut w = World::default();
        let hero = w.hero();
        w.set_money(hero, 10_203);
        assert_eq!(player(&mut w, &Tables::default()).attribute("Money"), Some("10203"));
    }

    /// 0x007B9680, 0x007B96CE, 0x007B971C, 0x007B976A: health's and stamina's current (slot +0x24) and total (slot +0xC),
    /// each truncated toward zero.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_health_and_stamina_current_and_total_truncated() {
        let mut w = World::default();
        set(&mut w, HEALTH, BASE, 40.7);
        set(&mut w, HEALTH, CURRENT, 25.9);
        set(&mut w, MANA_STAMINA, BASE, 30.5);
        set(&mut w, MANA_STAMINA, CURRENT, 10.2);
        let root = player(&mut w, &Tables::default());
        assert_eq!(root.attribute("CurrentHealth"), Some("25"));
        assert_eq!(root.attribute("MaxHealth"), Some("40"));
        assert_eq!(root.attribute("CurrentStamina"), Some("10"));
        assert_eq!(root.attribute("MaxStamina"), Some("30"));
    }

    /// 0x007B978C and 0x007B9232 to 0x007B9250: the level (`GetLevel` 0x00630460) and the experience's total truncated.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_the_level_and_the_experience() {
        let mut w = World::default();
        set(&mut w, LEVEL, BASE, 7.0);
        set(&mut w, EXPERIENCE, BASE, 2_000.8);
        let root = player(&mut w, &Tables::default());
        assert_eq!(root.attribute("Level"), Some("7"));
        assert_eq!(root.attribute("XP"), Some("2000"));
    }

    /// 0x007B92B4 to 0x007B92D3: the rows are read in order and the walk stops at the first above the hero's experience
    /// (`JG` at 0x007B92CC), an equal one passed over; past every row the last read stays; no table, 0 (0x007B920D).
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_xp_needed_is_the_first_threshold_above_the_experience() {
        let needed = |xp: f32, data: &Tables| {
            let mut w = World::default();
            set(&mut w, EXPERIENCE, BASE, xp);
            player(&mut w, data).attribute("XPNeeded").map(str::to_owned)
        };
        let table = Tables::default().experience(&[0, 2_000, 5_000]);
        assert_eq!(needed(100.0, &table).as_deref(), Some("2000"));
        assert_eq!(
            needed(2_000.0, &table).as_deref(),
            Some("5000"),
            "an equal threshold is passed"
        );
        assert_eq!(
            needed(9_000.0, &table).as_deref(),
            Some("5000"),
            "past every row: the last"
        );
        assert_eq!(needed(100.0, &Tables::default()).as_deref(), Some("0"), "no table");
        assert_eq!(needed(100.0, &Tables::default().experience(&[])).as_deref(), Some("0"));
    }

    /// 0x007B97E2 to 0x007B9800: the portrait record's backdrop (+0x6C), truncated toward zero.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_the_portraits_backdrop_as_the_tint() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().creature.portrait_background = Some(3.9);
        assert_eq!(player(&mut w, &Tables::default()).attribute("Tint"), Some("3"));
    }

    /// 0x007B9845, 0x007B99B3, 0x007B9B1C: the vectors of types 2, 1 and 3, each ability an element with its place in
    /// its vector and its id; a type the hero has none of leaves its list empty.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_lists_spells_talents_and_skills_by_their_vectors() {
        let mut data = Tables::default();
        data.types.extend([(10, TALENT), (11, SPELL), (13, TALENT)]);
        let mut w = World::default();
        let hero = w.hero();
        for ability in [10, 11, 13] {
            w.get_mut(hero).unwrap().abilities.add_ability(ability);
        }
        let root = player(&mut w, &data);
        assert_eq!(
            entries(root.child("SpellList").unwrap()),
            [("Spell", Some("0"), Some("11"))]
        );
        assert_eq!(
            entries(root.child("TalentList").unwrap()),
            [("Talent", Some("0"), Some("10")), ("Talent", Some("1"), Some("13"))]
        );
        assert!(root.child("SkillList").unwrap().children.is_empty());
    }

    /// 0x007B9C95 to 0x007B9E07: six elements for properties 1 to 6, named by table 0x62's label, each with the base and
    /// the modifier truncated, in that order.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_lists_the_six_attributes_by_label_with_base_and_modifier() {
        let labels = ["Strength", "Dexterity", "Willpower", "Magic", "Cunning", "Constitution"];
        let rows: Vec<(i32, &str)> = (1..).zip(labels).collect();
        let data = Tables::default().labelled(TABLE_PROPERTIES, &rows);
        let mut w = World::default();
        set(&mut w, 1, BASE, 15.7);
        set(&mut w, 1, MODIFIER, 2.9);
        set(&mut w, 6, BASE, 12.0);
        let root = player(&mut w, &data);
        let stats = root.child("StatList").unwrap();
        assert_eq!(names(&stats.children), labels);
        assert_eq!(pairs(&stats.children[0]), [("Base", "15"), ("Modifier", "2")]);
        assert_eq!(pairs(&stats.children[5]), [("Base", "12"), ("Modifier", "0")]);
    }

    /// 0x007B9EA9 to 0x007BA00E and 0x007BA0C3 on: an element for each row from index 1, named by its label, with the row's
    /// ID and that property's Current, Base and Total; row 0 is in neither list, and a table not found (0x007B9E64,
    /// 0x007BA07E) or of one row leaves its list empty.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_lists_the_heroic_rows_from_the_second() {
        let data = Tables::default()
            .labelled(TABLE_HEROIC, &[(1000, "Zero"), (1001, "Kills"), (1002, "Deaths")])
            .labelled(TABLE_HEROIC_PARTY, &[(2000, "Only")]);
        let mut w = World::default();
        set(&mut w, 1001, BASE, 4.6);
        set(&mut w, 1001, MODIFIER, 1.0);
        let with = player(&mut w, &data);
        let heroic = with.child("HeroicStatList").unwrap();
        assert_eq!(names(&heroic.children), ["Kills", "Deaths"]);
        let kills = &heroic.children[0];
        let attributes: Vec<&str> = kills.attributes.iter().map(|a| a.0.as_str()).collect();
        assert_eq!(attributes, ["ID", "Current", "Base", "Total"]);
        assert_eq!(kills.attribute("ID"), Some("1001"));
        assert_eq!(kills.attribute("Base"), Some("4"));
        assert_eq!(kills.attribute("Total"), Some("5"));
        assert_eq!(heroic.children[1].attribute("ID"), Some("1002"));
        assert!(with.child("HeroicPartyStatList").unwrap().children.is_empty());

        let without = player(&mut w, &Tables::default());
        assert!(without.child("HeroicStatList").unwrap().children.is_empty());
        assert!(without.child("HeroicPartyStatList").unwrap().children.is_empty());
    }

    /// 0x007BA24D, 0x007BA2C6 and the walk from 0x007BA2EE: ActiveSet is the equipment's active set, and the slots come
    /// in the equipment iterator's order (0x00797510): the live slots, then set 0's store, then set 1's.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_lists_the_equipment_live_slots_then_each_stored_set() {
        let mut w = World::default();
        let hero = w.hero();
        let worn = item(&mut w, "worn", 1, &[]);
        let set0 = item(&mut w, "set0", 1, &[]);
        let set1 = item(&mut w, "set1", 1, &[]);
        {
            let h = w.get_mut(hero).unwrap();
            h.weapon_sets.insert((1, SLOT_MAIN), set1);
            h.weapon_sets.insert((0, SLOT_OFFHAND), set0);
            h.equipped.insert(5, worn);
            h.state.insert(crate::world::state::object::WEAPON_SET, 1);
        }
        let root = player(&mut w, &Tables::default());
        let equipped = root.child("EquippedItems").unwrap();
        assert_eq!(pairs(equipped), [("ActiveSet", "1")]);
        assert_eq!(names(&equipped.children), ["Slot", "Slot", "Slot"]);
        let tags: Vec<_> = equipped.children.iter().map(|s| s.attribute("ResRef")).collect();
        assert_eq!(tags, [Some("worn"), Some("set0"), Some("set1")]);
    }

    /// 0x007BA3C9 to 0x007BA433: only slots 0, 1 and 2 have Set; a worn item's is the active set (0x007BA427), a stored
    /// item's the other one, 1 where the active set is 0 and else 0 (`SETZ` at 0x007BA421).
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_set_is_the_active_set_or_the_other_for_a_stored_item() {
        let slots = |active: i32| -> Vec<(String, Option<String>)> {
            let mut w = World::default();
            let hero = w.hero();
            let sword = item(&mut w, "sword", 1, &[]);
            let arrows = item(&mut w, "arrows", 1, &[]);
            let armour = item(&mut w, "armour", 1, &[]);
            let bow = item(&mut w, "bow", 1, &[]);
            {
                let h = w.get_mut(hero).unwrap();
                h.equipped.insert(SLOT_MAIN, sword);
                h.equipped.insert(SLOT_RANGEDAMMO, arrows);
                h.equipped.insert(3, armour);
                h.weapon_sets.insert((1 - active, SLOT_OFFHAND), bow);
                h.state.insert(crate::world::state::object::WEAPON_SET, active);
            }
            let root = player(&mut w, &Tables::default());
            let equipped = root.child("EquippedItems").unwrap();
            equipped
                .children
                .iter()
                .map(|s| {
                    (
                        s.attribute("Index").unwrap().to_owned(),
                        s.attribute("Set").map(str::to_owned),
                    )
                })
                .collect()
        };
        let slot = |index: &str, set: Option<&str>| (index.to_owned(), set.map(str::to_owned));
        assert_eq!(
            slots(0),
            [
                slot("0", Some("0")),
                slot("2", Some("0")),
                slot("3", None),
                slot("1", Some("1"))
            ]
        );
        assert_eq!(
            slots(1),
            [
                slot("0", Some("1")),
                slot("2", Some("1")),
                slot("3", None),
                slot("1", Some("0"))
            ]
        );
    }

    /// 0x007BA444 to 0x007BA4A8: ResRef is the item's tag, after Index and Set; StackSize is set only for a stack above 1.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_writes_the_items_tag_and_a_stack_above_one() {
        let mut w = World::default();
        let hero = w.hero();
        let sword = item(&mut w, "gen_im_wep_mel_lsw", 1, &[]);
        let arrows = item(&mut w, "gen_im_wep_rng_amm", 20, &[]);
        {
            let h = w.get_mut(hero).unwrap();
            h.equipped.insert(SLOT_MAIN, sword);
            h.equipped.insert(SLOT_RANGEDAMMO, arrows);
        }
        let root = player(&mut w, &Tables::default());
        let slots = &root.child("EquippedItems").unwrap().children;
        assert_eq!(
            pairs(&slots[0]),
            [("Index", "0"), ("Set", "0"), ("ResRef", "gen_im_wep_mel_lsw")]
        );
        assert_eq!(
            pairs(&slots[1]),
            [
                ("Index", "2"),
                ("Set", "0"),
                ("ResRef", "gen_im_wep_rng_amm"),
                ("StackSize", "20")
            ]
        );
    }

    /// 0x007BA4C2 to 0x007BA69C: an item with properties has an ItemPropertyList and an ItemPropertyPowerList, an entry in
    /// each for every property, its sub-items' too (`PUSH 0x1` at 0x007BA4C2), the power summed over them (`PUSH 0x1` at
    /// 0x007BA663); an item with none has neither list (0x007BA4DE).
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_lists_an_items_properties_and_their_powers() {
        let mut w = World::default();
        let hero = w.hero();
        let rune = item(&mut w, "rune", 1, &[(5, 3), (9, 1)]);
        let sword = item(&mut w, "sword", 1, &[(5, 2)]);
        w.get_mut(sword).unwrap().item.as_mut().unwrap().runes = vec![rune];
        let plain = item(&mut w, "plain", 1, &[]);
        {
            let h = w.get_mut(hero).unwrap();
            h.equipped.insert(SLOT_MAIN, sword);
            h.equipped.insert(4, plain);
        }
        let root = player(&mut w, &Tables::default());
        let slots = &root.child("EquippedItems").unwrap().children;
        assert_eq!(names(&slots[0].children), ["ItemPropertyList", "ItemPropertyPowerList"]);
        assert_eq!(
            entries(&slots[0].children[0]),
            [
                ("ItemProperty", Some("0"), Some("5")),
                ("ItemProperty", Some("1"), Some("9"))
            ]
        );
        assert_eq!(
            entries(&slots[0].children[1]),
            [
                ("ItemPropertyPower", Some("0"), Some("5")),
                ("ItemPropertyPower", Some("1"), Some("1"))
            ]
        );
        assert!(slots[1].children.is_empty());
    }

    /// 0x004B5ED0: an element is printed on its own line, four spaces in for each level, ` />` closing one with no child
    /// (0x004B5F4D) and a closing tag on its own line at the element's indent for one with children (0x004B5FD8).
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_prints_each_element_on_a_line_indented_by_its_depth() {
        let mut data = Tables::default();
        data.types.insert(10, TALENT);
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().abilities.add_ability(10);
        let text = written(&mut w, &data, "Ana").unwrap().text();
        let lines: Vec<&str> = text.lines().collect();
        let at = lines
            .iter()
            .position(|l| *l == "    <SpellList />")
            .expect("an empty list closes itself");
        assert_eq!(
            lines[at + 1..at + 5].to_vec(),
            [
                "    <TalentList>",
                "        <Talent Index=\"0\" ID=\"10\" />",
                "    </TalentList>",
                "    <SkillList />"
            ]
        );
        assert!(lines[1].starts_with("<PlayerCharacter Name=\"") && lines[1].ends_with('>'));
        assert!(!lines[1].ends_with("/>"));
    }

    /// 0x004B5AA0 and 0x004B64F0: an attribute's value is encoded as it is printed (the five entities, a character below
    /// 0x20 as `&#xNN;`), and one holding a double quote is written between single quotes.
    #[test]
    fn write_hero_stats_xml_0x007b8ed0_encodes_an_attributes_value() {
        let mut w = World::default();
        let hero = w.hero();
        let name = "A&B <\"x\"> 'y'\t";
        w.get_mut(hero).unwrap().strings.insert("name", name.to_owned());
        let made = written(&mut w, &Tables::default(), "It's").unwrap();
        assert_eq!(made.player_character.attribute("Name"), Some(name));
        let text = made.text();
        assert!(text.contains(" Name='A&amp;B &lt;&quot;x&quot;&gt; &apos;y&apos;&#x09;' "));
        assert!(text.contains(" Folder=\"It&apos;s\" "));
    }
}
