//! The story so far: the records the game appends to the save it holds in memory (`SaveGame`'s tree, its
//! `SavegameStorySoFar` struct, 16008, found by `GetStorySoFarStruct` 0x006431B0), which a save writes with the rest of
//! the tree and a load reads back with it, so they go on from game to game of the same hero. The tree of a saved game's
//! load is the file's (`SaveGame::ParseData` 0x006488A0); a new game's is made empty (`SaveGame::CreateFile`
//! 0x006489A0): here the list is the world's, which a load makes from the save and a new game makes empty.
//!
//! Two recorders append to it, never anything else, and no rule of the game reads it back:
//! - a script's `LOGSTORYEVENT` (`ForScript_LogStoryEvent` 0x00643BF0,
//!   [`crate::world::World::for_script_log_story_event`]);
//! - a new level of the hero (`RecordStorySoFarLevelUp` 0x00646740,
//!   [`crate::world::World::record_story_so_far_level_up`]), at character creation's end and at a level-up the hero
//!   ended (`HandleMessage_CharGenEndMessage` 0x007FCA90) and at the hero's automatic level-up (`STARTCHARGEN`
//!   0x0066B0E0).
//!
//! Its export beside the save (`ExportStorySoFar` 0x00643F30, ledger not-needed) feeds the online service.

use crate::game::abilities::held::AbilityType;
use crate::game::combat::{HEALTH, MANA_STAMINA};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO};
use crate::world::World;
use crate::world::game::Data;
use crate::world::properties::{BASE, CURRENT, MODIFIER, TOTAL};

/// One element of the story's event list (`SavegameStorySoFarEventList`, 16970), its fields as
/// `ForScript_LogStoryEvent` (0x00643BF0) sets them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoryEvent {
    /// The event id (field 0x424B, `SetUInt32` at 0x00643CA8).
    pub id: u32,
    /// The play time's whole seconds as `ForScript_GetPlayTime` (0x0069D340) answers it at the log (field 0x424C,
    /// 0x00643CBA).
    pub play_time: u32,
    /// The UTC time of the log, in seconds since 1970 (`_time64` at 0x00643C77; field 0x424D, `SetUInt64` at
    /// 0x00643CDC).
    pub logged_at: u64,
    /// The screenshot's string (field 0x424E, `SetStringById` at 0x00643CEF): "" from a script (`LOGSTORYEVENT`
    /// 0x00666E13).
    pub screenshot: String,
}

/// An item of a level-up's equipment (`SavegameStorySoFarEquipmentList`, 16990).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoryItem {
    /// The slot the equipment's iterator gives it (16991).
    pub slot: u32,
    /// The item's tag (+0xB8, 16992, the field named ResRef).
    pub resref: String,
    /// The item's stack (+0x5F0, 16993).
    pub stack: i32,
    /// Each of its properties, its runes' with them (`CCItem::CollectProperties` 0x00756950 with the sub-items), and
    /// the property's power summed over the item and its runes (`CCItem::SumPropertyPower` 0x007556D0): 16994
    /// and 16995.
    pub properties: Vec<(u32, u32)>,
}

/// One element of the story's level-up list (`SavegameStorySoFarLevelUpList`, 16975), as `RecordStorySoFarLevelUp`
/// (0x00646740) sets it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StoryLevelUp {
    /// [`LEVEL_UP_EVENT_BASE`] and the level (16971); the play time's whole seconds (16972); the UTC time, seconds
    /// since 1970 (16973).
    pub id: u32,
    pub play_time: u32,
    pub logged_at: u64,
    /// The text of the name of the module's current area, "" with none (16976).
    pub area: String,
    /// The hero's level (16977), money (16978), health's current and total (16979, 16980), mana or stamina's (16981,
    /// 16982) and the experience's total (16983), each truncated.
    pub level: i32,
    pub money: i32,
    pub current_health: i32,
    pub total_health: i32,
    pub current_stamina: i32,
    pub total_stamina: i32,
    pub current_xp: i32,
    /// The hero's abilities of types 2, 1 and 3 (16984, 16985, 16986; `GetAbilityVector` 0x007199D0).
    pub spells: Vec<u32>,
    pub talents: Vec<u32>,
    pub skills: Vec<u32>,
    /// The six attributes' base and modifier, truncated (16987: 16988, 16989).
    pub attributes: Vec<(i32, i32)>,
    /// The items the hero wears (16990).
    pub equipment: Vec<StoryItem>,
}

/// The story so far of the game being played.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StorySoFar {
    pub events: Vec<StoryEvent>,
    pub level_ups: Vec<StoryLevelUp>,
}

/// What a level-up's event id is the level over (`RecordStorySoFarLevelUp` 0x00646740: `100000 + hero->GetLevel()`).
pub const LEVEL_UP_EVENT_BASE: u32 = 100_000;

/// The weapon slots, whose items `RecordStorySoFarLevelUp` (0x00646740) leaves out where they are among the stored
/// weapon sets' (`slot == 0 || slot == 1 || slot == 2` and `IsStoredItem`).
const WEAPON_SLOTS: [i32; 3] = [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO];

/// The time now as `_time64` answers it: whole seconds since 1970, UTC.
pub(crate) fn utc_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

impl World {
    /// `SaveGame::RecordStorySoFarLevelUp` (0x00646740): the party's hero's level recorded in the story so far, once
    /// per level. Nothing where the hero is no creature (`GetCreatureById`), or where a record of the list already has
    /// the hero's level (`GetDword(level, SavegameStorySoFarLevel, 0)` against `GetLevel` 0x00630460, the walk over
    /// every element). Else a record appended at the end ([`StoryLevelUp`]):
    /// - its id [`LEVEL_UP_EVENT_BASE`] plus the level, the play time's whole seconds (`ForScript_GetPlayTime`
    ///   0x0069D340) and the UTC time (`_time64`);
    /// - the text of the name of the module's current area (`CCModule::CurrentArea` 0x005FE470, its LocString's
    ///   `GetText`), "" with no area;
    /// - the level, the money of the hero's inventory, health's and mana or stamina's current and total, the
    ///   experience's total (each `int()` of the property's float, 0 for a property the creature lacks);
    /// - its spells, talents and skills (`GetAbilityVector` 2, 1 and 3), each in its list's order;
    /// - the six attributes ([`crate::gui::levelup::ATTRIBUTES`]): base and modifier;
    /// - the items of its equipment as the equipment's iterator walks them (the live slots, then each stored set's), an
    ///   item in a weapon slot that is among the stored sets' (`Equipment::GetStoredItemIds` 0x00798190) left out: each
    ///   its slot, tag, stack and properties with their powers ([`StoryItem`]).
    ///
    /// `data` reads the area's name from the talk tables.
    ///
    /// Left, as the game cannot reach them: the exits for no party and no story-so-far struct or list in the tree (the
    /// party is the player's from the start, and the list here is always there); and the stop after the append where
    /// the app has no player or the hero no stats, inventory or equipment (`!g_clientExoApp->player ||
    /// !hero->stats...`), which would leave a record of nothing but 0xFF: a game is played with its player, and every
    /// creature is made with all three.
    pub fn record_story_so_far_level_up(&mut self, data: &dyn Data) {
        let hero = self.hero();
        let Some(hero_entity) = self.entity_of(hero) else {
            return;
        };
        let ecs = self.ecs();
        if ecs
            .get::<crate::world::state::object::Object>(hero_entity)
            .is_none_or(|o| o.kind != crate::world::state::object::ObjectType::Creature)
        {
            return;
        }
        let hero_props = ecs.get::<crate::world::properties::set::CreatureProperties>(hero_entity);
        let value = |id: i32, kind: crate::world::properties::PropertyValue| -> i32 {
            hero_props.map_or(0.0, |p| p.value(id, kind)) as i32
        };
        let level = value(crate::game::creature_update::LEVEL, TOTAL);
        if self
            .interface()
            .story_so_far
            .level_ups
            .iter()
            .any(|recorded| recorded.level == level)
        {
            return;
        }
        let area = crate::game::party::selection::current_area(self)
            .and_then(|a| self.get(a))
            .map_or_else(String::new, |a| {
                let strref = a.name.strref.filter(|&id| id >= 0);
                a.name
                    .text
                    .clone()
                    .or_else(|| strref.and_then(|id| data.string(id)))
                    .unwrap_or_default()
            });
        let hero_abilities = ecs.get::<crate::game::abilities::held::Abilities>(hero_entity);
        let abilities = |kind: AbilityType| -> Vec<u32> {
            hero_abilities.map_or_else(Vec::new, |a| a.of_type(kind).iter().map(|&id| id as u32).collect())
        };
        let mut equipment = Vec::new();
        if let Some(held) = ecs.get::<crate::game::items::list_item_location::Holdings>(hero_entity) {
            equipment.reserve(held.equipped.len());
            let objects = ecs.resource::<crate::world::state::object_table::Objects>();
            let worn = held.equipped.iter().map(|(&slot, &item)| (slot, item));
            let stored = held.weapon_sets.iter().map(|(&(_, slot), &item)| (slot, item));
            for (slot, item) in worn.chain(stored) {
                if WEAPON_SLOTS.contains(&slot) && held.weapon_sets.values().any(|&s| s == item) {
                    continue;
                }
                let Some(item_entity) = objects.entity(item) else {
                    continue;
                };
                let Some(o) = ecs.get::<crate::world::state::object::Object>(item_entity) else {
                    continue;
                };
                let properties = crate::game::items::item_props::item_property_ids(self, item, true)
                    .into_iter()
                    .map(|p| {
                        let power = crate::game::items::item_props::item_property_power(self, item, p, true);
                        (p as u32, power as u32)
                    })
                    .collect();
                equipment.push(StoryItem {
                    slot: slot as u32,
                    resref: o.tag.clone(),
                    stack: ecs
                        .get::<crate::game::items::ItemData>(item_entity)
                        .map_or(0, |i| i.stack),
                    properties,
                });
            }
        }
        let record = StoryLevelUp {
            id: LEVEL_UP_EVENT_BASE.wrapping_add(level as u32),
            play_time: self.play_time() as u32,
            logged_at: utc_now(),
            area,
            level,
            money: self.money(hero),
            current_health: value(HEALTH, CURRENT),
            total_health: value(HEALTH, TOTAL),
            current_stamina: value(MANA_STAMINA, CURRENT),
            total_stamina: value(MANA_STAMINA, TOTAL),
            current_xp: value(crate::gui::hero_stats::EXPERIENCE, TOTAL),
            spells: abilities(AbilityType::Spell),
            talents: abilities(AbilityType::Talent),
            skills: abilities(AbilityType::Skill),
            attributes: crate::gui::levelup::ATTRIBUTES
                .map(|id| (value(id, BASE), value(id, MODIFIER)))
                .collect(),
            equipment,
        };
        self.interface_mut().story_so_far.level_ups.push(record);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    /// The hero's level set: property 15's base (`GetLevel` 0x00630460 truncates its total).
    fn set_level(w: &mut World, level: f32) {
        let hero = w.hero();
        w.properties_mut(hero)
            .unwrap()
            .store(crate::game::creature_update::LEVEL, BASE, level);
    }

    /// An item of `tag` held by no one, a stack of one with no properties.
    fn item(w: &mut World, tag: &str) -> u32 {
        let i = w.add(ObjectType::Item, tag, tag, OBJECT_INVALID, Vec3::ZERO);
        let data = ItemData::of(&ItemTemplate {
            base_item: 1,
            stack: 1,
            ..ItemTemplate::default()
        });
        w.insert_part(i, data);
        i
    }

    /// A hero's level recorded (0x00646740): one record, its id 100000 plus the level, the level and the play time's
    /// whole seconds, at the end of the list.
    #[test]
    fn record_story_so_far_level_up_0x00646740_records_the_heros_level() {
        let mut w = World::default();
        set_level(&mut w, 3.0);
        w.tick(12.75);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        let [record] = w.interface().story_so_far.level_ups.as_slice() else {
            panic!("one record");
        };
        assert_eq!((record.id, record.level, record.play_time), (100_003, 3, 12));
        assert_eq!(record.attributes.len(), 6, "the six attributes, each recorded");
    }

    /// The walk over the list (0x00646740): a level already recorded is not recorded again; a new level is, after it.
    #[test]
    fn record_story_so_far_level_up_0x00646740_records_each_level_once() {
        let mut w = World::default();
        set_level(&mut w, 2.0);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        set_level(&mut w, 3.0);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        let levels: Vec<i32> = w.interface().story_so_far.level_ups.iter().map(|r| r.level).collect();
        assert_eq!(levels, [2, 3]);
    }

    /// A hero that is no creature (`GetCreatureById` null) records nothing.
    #[test]
    fn record_story_so_far_level_up_0x00646740_records_nothing_for_no_hero_creature() {
        let mut w = World::default();
        let hero = w.hero();
        w.get_mut(hero).unwrap().kind = ObjectType::Placeable;
        w.remove_part::<crate::game::combat::CreatureData>(hero);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        assert!(w.interface().story_so_far.level_ups.is_empty());
    }

    /// The equipment as the iterator walks it (0x00646740): the live slots' items, each with its slot, tag and stack; a
    /// stored weapon set's items in the weapon slots are left out (`IsStoredItem`).
    #[test]
    fn record_story_so_far_level_up_0x00646740_lists_the_worn_items_and_not_the_stored_set() {
        let mut w = World::default();
        let hero = w.hero();
        let sword = item(&mut w, "gen_im_wep_mel_lsw_lsw");
        let armour = item(&mut w, "gen_im_arm_cht_lgt_ltr");
        let spare = item(&mut w, "gen_im_wep_rng_lbw_lbw");
        let held = w.holdings_mut(hero).expect("the hero's equipment");
        held.equipped.insert(SLOT_MAIN, sword);
        held.equipped.insert(4, armour);
        held.weapon_sets.insert((1, SLOT_MAIN), spare);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        let record = &w.interface().story_so_far.level_ups[0];
        let worn: Vec<(u32, &str, i32)> = record
            .equipment
            .iter()
            .map(|i| (i.slot, i.resref.as_str(), i.stack))
            .collect();
        assert_eq!(
            worn,
            [(0, "gen_im_wep_mel_lsw_lsw", 1), (4, "gen_im_arm_cht_lgt_ltr", 1)]
        );
    }

    /// GOG objdump 0x00646807..0x00646852 scans every recorded level, not just the last;
    /// 0x00646913..0x0064692F adds 100000 to the truncated level. Records are snapshots.
    #[test]
    fn revisiting_an_older_fractional_level_does_not_replace_its_snapshot() {
        let mut w = World::default();
        set_level(&mut w, 2.75);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        let first = w.interface().story_so_far.level_ups[0].clone();
        set_level(&mut w, 3.5);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        set_level(&mut w, 2.25);
        w.set_money(w.hero(), 999);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        let records = &w.interface().story_so_far.level_ups;
        assert_eq!(records.len(), 2);
        assert_eq!(records[0], first);
        assert_eq!((records[0].id, records[0].level, records[1].level), (100_002, 2, 3));
    }

    /// GOG objdump 0x00646A20..0x00646BDA reads health/stamina current and total and XP total,
    /// converting via _ftol2; 0x00646BFF, 0x00646C74, 0x00646CE4 select ability types 2, 1, 3.
    #[test]
    fn level_up_snapshots_truncated_properties_and_separate_ability_vectors() {
        let mut w = World::default();
        let hero = w.hero();
        set_level(&mut w, 4.75);
        let props = w.properties_mut(hero).unwrap();
        props.store(HEALTH, BASE, 123.75);
        props.store(HEALTH, CURRENT, 45.875);
        props.store(MANA_STAMINA, BASE, 89.75);
        props.store(MANA_STAMINA, CURRENT, 23.875);
        props.store(crate::gui::hero_stats::EXPERIENCE, BASE, 456.75);
        for id in 1..=6 {
            props.store(id, BASE, 10.75 + id as f32);
            props.store(id, MODIFIER, -1.75);
        }
        let expected_health = w.property(hero, HEALTH, TOTAL) as i32;
        let expected_stamina = w.property(hero, MANA_STAMINA, TOTAL) as i32;
        w.set_money(hero, 12345);
        let abilities = w.abilities_mut(hero).unwrap();
        abilities.give(AbilityType::Spell, 90);
        abilities.give(AbilityType::Spell, 12);
        abilities.give(AbilityType::Talent, 70);
        abilities.give(AbilityType::Skill, 30);
        let before = utc_now();
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        let r = &w.interface().story_so_far.level_ups[0];
        assert_eq!((r.current_health, r.total_health), (45, expected_health));
        assert_eq!((r.current_stamina, r.total_stamina), (23, expected_stamina));
        assert_eq!((r.current_xp, r.money), (456, 12345));
        assert_eq!(r.spells, [90, 12]);
        assert_eq!(r.talents, [70]);
        assert_eq!(r.skills, [30]);
        assert_eq!(
            r.attributes,
            [(11, -1), (12, -1), (13, -1), (14, -1), (15, -1), (16, -1)]
        );
        assert!((before..=utc_now()).contains(&r.logged_at));
        assert_eq!(r.area, "");
    }

    /// GOG objdump 0x00643C2F appends without deduplication; 0x00643CA8/BA/DC/EF writes
    /// id, whole play seconds, UTC and screenshot. Level-up deduplication does not apply to events.
    #[test]
    fn story_events_keep_duplicate_ids_screenshots_and_independent_level_records() {
        let mut w = World::default();
        w.tick(2.75);
        let before = utc_now();
        w.for_script_log_story_event(-1, "first.dds");
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        w.for_script_log_story_event(-1, "second.dds");
        let story = &w.interface().story_so_far;
        assert_eq!(story.events.len(), 2);
        assert_eq!(story.level_ups.len(), 1);
        for (event, screenshot) in story.events.iter().zip(["first.dds", "second.dds"]) {
            assert_eq!(
                (event.id, event.play_time, event.screenshot.as_str()),
                (u32::MAX, 2, screenshot)
            );
            assert!((before..=utc_now()).contains(&event.logged_at));
        }
    }

    /// GOG objdump 0x006470BB calls CollectProperties with subitems; 0x00647168 calls
    /// SumPropertyPower with subitems, so a shared item/rune property appears once with summed power.
    #[test]
    fn equipment_snapshot_includes_rune_powers_and_is_owned() {
        let mut w = World::default();
        let hero = w.hero();
        let sword = item(&mut w, "sword_tag");
        let rune = item(&mut w, "rune_tag");
        w.item_mut(sword).unwrap().props.properties = vec![9, 4];
        w.item_mut(sword).unwrap().props.powers = vec![2, 3];
        w.item_mut(sword).unwrap().runes.push(rune);
        w.item_mut(rune).unwrap().props.properties = vec![9, 7];
        w.item_mut(rune).unwrap().props.powers = vec![5, 6];
        w.item_mut(sword).unwrap().stack = 3;
        w.holdings_mut(hero).unwrap().equipped.insert(SLOT_MAIN, sword);
        w.record_story_so_far_level_up(&crate::game::NO_TABLES);
        w.item_mut(rune).unwrap().props.powers[0] = 100;
        w.item_mut(sword).unwrap().stack = 1;
        let r = &w.interface().story_so_far.level_ups[0].equipment[0];
        assert_eq!((r.slot, r.resref.as_str(), r.stack), (0, "sword_tag", 3));
        assert_eq!(r.properties, [(9, 7), (4, 3), (7, 6)]);
    }

    /// GOG objdump 0x00646994..0x006469CA reads CurrentArea's LocString text and copies it.
    /// The record owns the resolved name, so a later area/name change cannot rewrite history.
    #[test]
    fn level_up_copies_the_current_areas_resolved_name() {
        let mut w = World::default();
        let hero = w.hero();
        let area = w.add(ObjectType::Area, "area", "", w.module(), Vec3::ZERO);
        w.put_in_area(hero, area);
        w.get_mut(area).unwrap().name.strref = Some(123);
        let data = crate::test_support::Fixture::default()
            .strings(crate::test_support::Strings::default().string(123, "Denerim"));
        set_level(&mut w, 2.0);
        w.record_story_so_far_level_up(&data);
        w.get_mut(area).unwrap().name.text = Some("Camp".into());
        set_level(&mut w, 3.0);
        w.record_story_so_far_level_up(&data);
        assert_eq!(w.interface().story_so_far.level_ups[0].area, "Denerim");
        assert_eq!(w.interface().story_so_far.level_ups[1].area, "Camp");
    }
}
