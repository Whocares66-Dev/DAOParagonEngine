use super::Element;
use crate::game::abilities::held::{Abilities, AbilityType};
use crate::world::game::Data;
use crate::world::properties::{BASE, CURRENT, MODIFIER, PropertyValue, TOTAL};

/// The experience table, which the exe finds by its name `exptable` (0x00B21CBC, `GdaStore::FindTableByName` 0x004E0590
/// at 0x007B9284): m2da_base's row 164, the table `CCParty::CCParty` reads the level cap from by that number.
pub(super) const TABLE_EXPERIENCE: i32 = 164;
/// The experience table's column each row's threshold is read from (`PUSH 0xa0f02e99` at 0x007B92BE).
pub(super) const XP_COLUMN: i32 = 0xA0F0_2E99_u32 as i32;
/// properties.gda (`PUSH 0x62` at 0x007B9CE5), whose labels name the `StatList`'s elements.
pub(super) const TABLE_PROPERTIES: i32 = 98;
/// HeroicStats (`PUSH 0x10d` at 0x007B9E56) and HeroicPartyStats (`PUSH 0x10e` at 0x007BA070).
pub(super) const TABLE_HEROIC: i32 = 269;
pub(super) const TABLE_HEROIC_PARTY: i32 = 270;
/// The label column of those three tables (`PUSH 0x1f872a59` at 0x007B9D05, 0x007B9E7B and 0x007BA095): its text is the
/// element's name.
pub(super) const LABEL_COLUMN: i32 = 0x1F87_2A59;
/// The properties the `StatList` lists, in its order: the six attributes (the dwords stored at 0x007B9C95 to
/// 0x007B9CBD).
const STAT_LIST: [i32; 6] = [1, 2, 3, 4, 5, 6];
/// The row index the two heroic lists start at (`MOV EBP, 0x1` at 0x007B9EA9 and 0x007BA0C3): row 0 is in neither.
const HEROIC_FIRST_ROW: i32 = 1;

pub(super) fn xp_needed(data: Option<&dyn Data>, xp: i32) -> i32 {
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
    xp_needed
}

pub(super) fn ability_lists(abilities: &Abilities) -> [Element; 3] {
    [
        ("SpellList", "Spell", AbilityType::Spell),
        ("TalentList", "Talent", AbilityType::Talent),
        ("SkillList", "Skill", AbilityType::Skill),
    ]
    .map(|(list, entry, kind)| {
        let mut list = Element::new(list);
        let learned = abilities.of_type(kind);
        list.children.reserve(learned.len());
        for (index, ability) in learned.iter().enumerate() {
            let mut element = Element::new(entry);
            element.set_attribute("Index", index);
            element.set_attribute("ID", ability);
            list.children.push(element);
        }
        list
    })
}

pub(super) fn attribute_list(data: Option<&dyn Data>, value: impl Fn(i32, PropertyValue) -> i32) -> Element {
    let mut stats = Element::new("StatList");
    stats.children.reserve(STAT_LIST.len());
    for id in STAT_LIST {
        let label = data.and_then(|d| d.m2da_string_hashed(TABLE_PROPERTIES, LABEL_COLUMN, id));
        let mut e = Element::new(label.unwrap_or_default());
        e.set_attribute("Base", value(id, BASE));
        e.set_attribute("Modifier", value(id, MODIFIER));
        stats.children.push(e);
    }
    stats
}

pub(super) fn heroic_lists(data: Option<&dyn Data>, value: impl Fn(i32, PropertyValue) -> i32) -> [Element; 2] {
    [
        ("HeroicStatList", TABLE_HEROIC),
        ("HeroicPartyStatList", TABLE_HEROIC_PARTY),
    ]
    .map(|(list, table)| {
        let mut list = Element::new(list);
        if let Some(d) = data
            && let Some(rows) = d.m2da_rows(table, "")
        {
            let mut id = 0;
            for index in HEROIC_FIRST_ROW..rows {
                // The row's ID column (0x66FBC936, its int by the row's index at 0x007B9EE9) is the row's id.
                id = d.m2da_row_id(table, index, "").unwrap_or(id);
                let label = d.m2da_string_hashed(table, LABEL_COLUMN, id).unwrap_or_else(|| {
                    list.children
                        .last()
                        .map_or_else(String::new, |previous| previous.name.clone())
                });
                let mut e = Element::new(label);
                e.set_attribute("ID", id);
                e.set_attribute("Current", value(id, CURRENT));
                e.set_attribute("Base", value(id, BASE));
                e.set_attribute("Total", value(id, TOTAL));
                list.children.push(e);
            }
        }
        list
    })
}
