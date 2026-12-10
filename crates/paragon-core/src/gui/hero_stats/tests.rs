use crate::tables::{column_hash, exptable::ID as TABLE_EXPERIENCE};

const LABEL_COLUMN: i32 = column_hash("Stat") as i32;
const XP_COLUMN: i32 = column_hash("XP") as i32;
use super::*;
use crate::TABLE_ABILITIES;
use crate::game::items::{ItemData, ItemTemplate};
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::{TABLE_HEROIC, TABLE_HEROIC_PARTY, TABLE_PROPERTIES};
use crate::test_support::{Fixture, Strings, TableRows};
use crate::world::properties::MODIFIER;
use crate::world::state::object::ObjectType;

/// Fixture: the tables the function reads, by what it asks them.
trait HeroTables {
    /// A table of those rows, each an id and its label.
    fn labelled(self, table: i32, rows: &[(i32, &str)]) -> Self;
    /// The experience table with a row for each threshold, ids from 0.
    fn experience(self, thresholds: &[i32]) -> Self;
}

impl HeroTables for Fixture {
    fn labelled(mut self, table: i32, rows: &[(i32, &str)]) -> Self {
        let ids: Vec<i32> = rows.iter().map(|r| r.0).collect();
        self.tables = self.tables.ids(table, &ids);
        for (id, label) in rows {
            self.tables = self.tables.text_hashed(table, LABEL_COLUMN, *id, label);
        }
        self
    }

    fn experience(mut self, thresholds: &[i32]) -> Self {
        let ids: Vec<i32> = (0..thresholds.len() as i32).collect();
        self.tables = self.tables.ids(TABLE_EXPERIENCE, &ids);
        for (id, xp) in thresholds.iter().enumerate() {
            self.tables = self.tables.int_hashed(TABLE_EXPERIENCE, XP_COLUMN, id as i32, *xp);
        }
        self
    }
}

/// What the function answers for the world's hero, the characters' folder `players`.
fn written(w: &World, data: &Fixture, folder: &str) -> Option<HeroStatsXml> {
    write_hero_stats_xml(w, data, Path::new("players"), folder)
}

/// The `PlayerCharacter` element written for the folder `Ana`.
fn player(w: &World, data: &Fixture) -> Element {
    written(w, data, "Ana")
        .expect("the hero is a creature")
        .player_character
}

fn set(w: &mut World, id: i32, kind: crate::world::properties::PropertyValue, value: f32) {
    let hero = w.hero();
    w.properties_mut(hero).unwrap().store(id, kind, value);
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
    w.insert_part(i, data);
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

/// 0x007B8F7A: the party's hero found as no creature (`GetCreatureById` null) leaves the function with nothing
/// made.
#[test]
fn write_hero_stats_xml_0x007b8ed0_makes_nothing_where_the_hero_is_no_creature() {
    let mut w = World::default();
    let hero = w.hero();
    w.get_mut(hero).unwrap().kind = ObjectType::Placeable;
    w.remove_part::<crate::game::combat::CreatureData>(hero);
    assert_eq!(written(&w, &Fixture::default(), "Ana"), None);
}

/// 0x007B8FF3 to 0x007B904A: the file is `<players><folder>\<folder>.xml`. 0x007BA6EF (0x004C3AE0, the byte copied
/// at 0x004C3B8D): the path SaveFile is given keeps each wide character's low byte, so one above 0xFF becomes
/// another character and one below is itself; the Folder attribute keeps the name.
#[test]
fn write_hero_stats_xml_0x007b8ed0_names_the_file_by_the_folder_narrowed_to_each_characters_low_byte() {
    let w = World::default();
    let made = written(&w, &Fixture::default(), "Ana").unwrap();
    assert_eq!(made.path, Path::new("players").join("Ana").join("Ana.xml"));
    // U+0142 keeps its low byte 0x42, `B`; U+00E9 is its own low byte.
    let made = written(&w, &Fixture::default(), "E\u{142}k\u{e9}").unwrap();
    let narrow = "EBk\u{e9}";
    assert_eq!(
        made.path,
        Path::new("players").join(narrow).join(format!("{narrow}.xml"))
    );
    assert_eq!(made.player_character.attribute("Folder"), Some("E\u{142}k\u{e9}"));
}

/// 0x007B9116 to 0x007B918B and 0x004B5710: the declaration of version 1.0 and encoding UTF-8 on the first line,
/// with no byte order mark before it (+0x44 clear), then the one `PlayerCharacter` element, a line end after each.
#[test]
fn write_hero_stats_xml_0x007b8ed0_prints_the_declaration_then_the_one_element() {
    let w = World::default();
    let text = written(&w, &Fixture::default(), "Ana").unwrap().text();
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(lines[0], "<?xml version=\"1.0\" encoding=\"UTF-8\" ?>");
    assert!(lines[1].starts_with("<PlayerCharacter "));
    assert_eq!(lines.last(), Some(&"</PlayerCharacter>"));
    assert!(text.ends_with("</PlayerCharacter>\n"));
    assert_eq!(text.matches("<PlayerCharacter").count(), 1);
}

/// 0x007B9320 to 0x007B9800 and the seven LinkEndChild calls after: the attributes and the children in the exe's
/// order.
#[test]
fn write_hero_stats_xml_0x007b8ed0_sets_the_attributes_and_children_in_order() {
    let w = World::default();
    let root = player(&w, &Fixture::default());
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
    w.get_mut(hero).unwrap().name.text = Some("Ana Maria".to_owned());
    let root = player(&w, &Fixture::default());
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
        w.creature_data_mut(hero).identity.race = 3;
        w.creature_data_mut(hero).identity.gender = 2;
        w.creature_data_mut(hero).voice.sound_set = "ss_pc_fhuman_wise".to_owned();
    }
    set(&mut w, CURRENT_CLASS, BASE, 2.9);
    set(&mut w, BACKGROUND, BASE, 4.2);
    let root = player(&w, &Fixture::default());
    assert_eq!(root.attribute("Race"), Some("3"));
    assert_eq!(root.attribute("Class"), Some("2"));
    assert_eq!(root.attribute("Gender"), Some("2"));
    assert_eq!(root.attribute("Origin"), Some("4"));
    assert_eq!(root.attribute("SoundSet"), Some("ss_pc_fhuman_wise"));
}

/// 0x007B91EB to 0x007B9202: the current area's name text; 0x007B91E9: empty where the module has no current area.
#[test]
fn write_hero_stats_xml_0x007b8ed0_writes_the_current_areas_name_or_none() {
    let data = Fixture::default().strings(Strings::default().string(55, "Ostagar"));
    let mut w = World::default();
    let module = w.module();
    let area = w.add(ObjectType::Area, "ost100ar", "ost100ar", module, Vec3::ZERO);
    w.get_mut(area).unwrap().name.strref = Some(55);
    w.module_lists_mut().stage_area = Some(area);
    assert_eq!(player(&w, &data).attribute("Area"), Some("Ostagar"));

    let mut nowhere = World::default();
    let hero = nowhere.hero();
    nowhere.module_lists_mut().stage_area = None;
    nowhere.put_in_area(hero, OBJECT_INVALID);
    assert_eq!(player(&nowhere, &data).attribute("Area"), Some(""));
}

/// 0x007B9621 to 0x007B9649: the purse of the hero's inventory. 0x007B9680, 0x007B96CE, 0x007B971C, 0x007B976A:
/// health's and stamina's current (slot +0x24) and total (slot +0xC), each truncated toward zero. 0x007B978C and
/// 0x007B9232 to 0x007B9250: the level (`GetLevel` 0x00630460) and the experience's total truncated. 0x007B97E2 to
/// 0x007B9800: the portrait record's backdrop (+0x6C), truncated toward zero, as the tint.
#[test]
fn write_hero_stats_xml_0x007b8ed0_writes_money_health_stamina_level_experience_and_tint() {
    let mut w = World::default();
    let hero = w.hero();
    w.set_money(hero, 10_203);
    set(&mut w, HEALTH, BASE, 40.7);
    set(&mut w, HEALTH, CURRENT, 25.9);
    set(&mut w, MANA_STAMINA, BASE, 30.5);
    set(&mut w, MANA_STAMINA, CURRENT, 10.2);
    set(&mut w, LEVEL, BASE, 7.0);
    set(&mut w, EXPERIENCE, BASE, 2_000.8);
    w.creature_data_mut(hero).portrait_background = Some(3.9);
    let root = player(&w, &Fixture::default());
    for (attribute, expected) in [
        ("Money", "10203"),
        ("CurrentHealth", "25"),
        ("MaxHealth", "40"),
        ("CurrentStamina", "10"),
        ("MaxStamina", "30"),
        ("Level", "7"),
        ("XP", "2000"),
        ("Tint", "3"),
    ] {
        assert_eq!(root.attribute(attribute), Some(expected), "{attribute}");
    }
}

/// 0x007B92B4 to 0x007B92D3: the rows are read in order and the walk stops at the first above the hero's experience
/// (`JG` at 0x007B92CC), an equal one passed over; past every row the last read stays; no table, 0 (0x007B920D).
#[test]
fn write_hero_stats_xml_0x007b8ed0_xp_needed_is_the_first_threshold_above_the_experience() {
    let needed = |xp: f32, data: &Fixture| {
        let mut w = World::default();
        set(&mut w, EXPERIENCE, BASE, xp);
        player(&w, data).attribute("XPNeeded").map(str::to_owned)
    };
    let table = Fixture::default().experience(&[0, 2_000, 5_000]);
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
    assert_eq!(needed(100.0, &Fixture::default()).as_deref(), Some("0"), "no table");
    assert_eq!(needed(100.0, &Fixture::default().experience(&[])).as_deref(), Some("0"));
}

/// 0x007B9845, 0x007B99B3, 0x007B9B1C: the vectors of types 2, 1 and 3, each ability an element with its place in
/// its vector and its id; a type the hero has none of leaves its list empty.
#[test]
fn write_hero_stats_xml_0x007b8ed0_lists_spells_talents_and_skills_by_their_vectors() {
    let data = Fixture::default().tables(
        TableRows::default()
            .int(TABLE_ABILITIES, "AbilityType", 10, crate::game::abilities::held::TALENT)
            .int(TABLE_ABILITIES, "AbilityType", 11, crate::game::abilities::held::SPELL)
            .int(TABLE_ABILITIES, "AbilityType", 13, crate::game::abilities::held::TALENT),
    );
    let mut w = World::default();
    let hero = w.hero();
    for ability in [10, 11, 13] {
        w.abilities_mut(hero).unwrap().give_by_table(&data, ability);
    }
    let root = player(&w, &data);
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

/// 0x007B9C95 to 0x007B9E07: six elements for properties 1 to 6, named by table 0x62's label, each with the base
/// and the modifier truncated, in that order.
#[test]
fn write_hero_stats_xml_0x007b8ed0_lists_the_six_attributes_by_label_with_base_and_modifier() {
    let labels = ["Strength", "Dexterity", "Willpower", "Magic", "Cunning", "Constitution"];
    let rows: Vec<(i32, &str)> = (1..).zip(labels).collect();
    let data = Fixture::default().labelled(TABLE_PROPERTIES, &rows);
    let mut w = World::default();
    set(&mut w, 1, BASE, 15.7);
    set(&mut w, 1, MODIFIER, 2.9);
    set(&mut w, 6, BASE, 12.0);
    let root = player(&w, &data);
    let stats = root.child("StatList").unwrap();
    assert_eq!(names(&stats.children), labels);
    assert_eq!(pairs(&stats.children[0]), [("Base", "15"), ("Modifier", "2")]);
    assert_eq!(pairs(&stats.children[5]), [("Base", "12"), ("Modifier", "0")]);
}

/// 0x007B9EA9 to 0x007BA00E and 0x007BA0C3 on: an element for each row from index 1, named by its label, with the
/// row's ID and that property's Current, Base and Total; row 0 is in neither list, and a table not found
/// (0x007B9E64, 0x007BA07E) or of one row leaves its list empty.
#[test]
fn write_hero_stats_xml_0x007b8ed0_lists_the_heroic_rows_from_the_second() {
    let data = Fixture::default()
        .labelled(TABLE_HEROIC, &[(1000, "Zero"), (1001, "Kills"), (1002, "Deaths")])
        .labelled(TABLE_HEROIC_PARTY, &[(2000, "Only")]);
    let mut w = World::default();
    set(&mut w, 1001, BASE, 4.6);
    set(&mut w, 1001, MODIFIER, 1.0);
    let with = player(&w, &data);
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

    let without = player(&w, &Fixture::default());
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
        let h = w.holdings_mut(hero).unwrap();
        h.weapon_sets.insert((1, SLOT_MAIN), set1);
        h.weapon_sets.insert((0, SLOT_OFFHAND), set0);
        h.equipped.insert(5, worn);
        w.creature_data_mut(hero).gear.active_weapon_set = 1;
    }
    let root = player(&w, &Fixture::default());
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
            let h = w.holdings_mut(hero).unwrap();
            h.equipped.insert(SLOT_MAIN, sword);
            h.equipped.insert(SLOT_RANGEDAMMO, arrows);
            h.equipped.insert(3, armour);
            h.weapon_sets.insert((1 - active, SLOT_OFFHAND), bow);
            w.creature_data_mut(hero).gear.active_weapon_set = active;
        }
        let root = player(&w, &Fixture::default());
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

/// 0x007BA444 to 0x007BA4A8: ResRef is the item's tag, after Index and Set; StackSize is set only for a stack
/// above 1.
#[test]
fn write_hero_stats_xml_0x007b8ed0_writes_the_items_tag_and_a_stack_above_one() {
    let mut w = World::default();
    let hero = w.hero();
    let sword = item(&mut w, "gen_im_wep_mel_lsw", 1, &[]);
    let arrows = item(&mut w, "gen_im_wep_rng_amm", 20, &[]);
    {
        let h = w.holdings_mut(hero).unwrap();
        h.equipped.insert(SLOT_MAIN, sword);
        h.equipped.insert(SLOT_RANGEDAMMO, arrows);
    }
    let root = player(&w, &Fixture::default());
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

/// 0x007BA4C2 to 0x007BA69C: an item with properties has an ItemPropertyList and an ItemPropertyPowerList, an entry
/// in each for every property, its sub-items' too (`PUSH 0x1` at 0x007BA4C2), the power summed over them (`PUSH
/// 0x1` at 0x007BA663); an item with none has neither list (0x007BA4DE).
#[test]
fn write_hero_stats_xml_0x007b8ed0_lists_an_items_properties_and_their_powers() {
    let mut w = World::default();
    let hero = w.hero();
    let rune = item(&mut w, "rune", 1, &[(5, 3), (9, 1)]);
    let sword = item(&mut w, "sword", 1, &[(5, 2)]);
    w.item_mut(sword).unwrap().runes = vec![rune];
    let plain = item(&mut w, "plain", 1, &[]);
    {
        let h = w.holdings_mut(hero).unwrap();
        h.equipped.insert(SLOT_MAIN, sword);
        h.equipped.insert(4, plain);
    }
    let root = player(&w, &Fixture::default());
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

/// 0x004B5ED0: an element is printed on its own line, four spaces in for each level, ` />` closing one with no
/// child (0x004B5F4D) and a closing tag on its own line at the element's indent for one with children (0x004B5FD8).
#[test]
fn write_hero_stats_xml_0x007b8ed0_prints_each_element_on_a_line_indented_by_its_depth() {
    let data = Fixture::default().tables(TableRows::default().int(
        TABLE_ABILITIES,
        "AbilityType",
        10,
        crate::game::abilities::held::TALENT,
    ));
    let mut w = World::default();
    let hero = w.hero();
    w.abilities_mut(hero)
        .unwrap()
        .give(crate::game::abilities::held::AbilityType::Talent, 10);
    let text = written(&w, &data, "Ana").unwrap().text();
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

/// 0x004B5AA0 and 0x004B64F0: an attribute's value is encoded as it is printed (the five entities, a character
/// below 0x20 as `&#xNN;`), and one holding a double quote is written between single quotes.
#[test]
fn write_hero_stats_xml_0x007b8ed0_encodes_an_attributes_value() {
    let mut w = World::default();
    let hero = w.hero();
    let name = "A&B <\"x\"> 'y'\t";
    w.get_mut(hero).unwrap().name.text = Some(name.to_owned());
    let made = written(&w, &Fixture::default(), "It's").unwrap();
    assert_eq!(made.player_character.attribute("Name"), Some(name));
    let text = made.text();
    assert!(text.contains(" Name='A&amp;B &lt;&quot;x&quot;&gt; &apos;y&apos;&#x09;' "));
    assert!(text.contains(" Folder=\"It&apos;s\" "));
}
