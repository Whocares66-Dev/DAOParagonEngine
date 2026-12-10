use super::Element;
use crate::game::abilities::held::{Abilities, AbilityType};
use crate::tables::{exptable, heroicpartystats, heroicstats, properties};
use crate::world::game::Data;
use crate::world::properties::{BASE, CURRENT, MODIFIER, PropertyValue, TOTAL};

/// The properties the `StatList` lists, in its order: the six attributes (the dwords stored at 0x007B9C95 to
/// 0x007B9CBD).
const STAT_LIST: [i32; 6] = [1, 2, 3, 4, 5, 6];

pub(super) fn xp_needed(data: &dyn Data, xp: i32) -> i32 {
    let mut xp_needed = 0;
    for read in exptable::thresholds(data) {
        // A read that writes nothing leaves the int as the row before left it (the one local at [ESP+0x50]).
        xp_needed = read.unwrap_or(xp_needed);
        if xp_needed > xp {
            break;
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

pub(super) fn attribute_list(data: &dyn Data, value: impl Fn(i32, PropertyValue) -> i32) -> Element {
    let mut stats = Element::new("StatList");
    stats.children.reserve(STAT_LIST.len());
    for id in STAT_LIST {
        let mut e = Element::new(properties::stat_list_label(data, id));
        e.set_attribute("Base", value(id, BASE));
        e.set_attribute("Modifier", value(id, MODIFIER));
        stats.children.push(e);
    }
    stats
}

pub(super) fn heroic_lists(data: &dyn Data, value: impl Fn(i32, PropertyValue) -> i32) -> [Element; 2] {
    let list = |name, ids: &mut dyn Iterator<Item = i32>, stat: fn(&dyn Data, i32) -> Option<String>| {
        let mut list = Element::new(name);
        for id in ids {
            let label = stat(data, id).unwrap_or_else(|| {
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
        list
    };
    [
        list("HeroicStatList", &mut heroicstats::stat_ids(data), heroicstats::stat),
        list(
            "HeroicPartyStatList",
            &mut heroicpartystats::stat_ids(data),
            heroicpartystats::stat,
        ),
    ]
}
