use super::slot::next_slot;
use super::{Made, Target, new_hero_folder, quirks, write_slot};
use paragon_formats::save::{Meta, Save, SavedCreature};
use std::path::{Path, PathBuf};

use crate::save::test_support::{empty_save, hero_save, saved_hero};
use paragon_formats::save::{SavedArea, SavedMusic, SavedPlaceable, SavedSound, SavedTrigger};

/// CCObject::SaveToStruct (0x00697EE0) suppresses exactly matching tags and
/// writes a pending deactivation as inactive, for creatures and placeables alike.
#[test]
fn save_to_struct_compares_tags_case_sensitively_and_respects_deactivation() {
    for (tag, template, pending, written, active) in [
        ("player", "default_player", false, "player", true),
        ("plc_a", "plc_a", false, "", true),
        ("door", "plc_b", true, "door", false),
        ("GEN00FL_Alistair", "gen00fl_alistair", false, "GEN00FL_Alistair", true),
        ("PLC_A", "plc_a", false, "PLC_A", true),
    ] {
        let mut save = empty_save();
        save.hero = Some(SavedCreature {
            template: Some(template.into()),
            tag: Some(tag.into()),
            ..saved_hero(1)
        });
        save.areas.push(SavedArea {
            placeables: vec![SavedPlaceable {
                id: Some(2),
                template: Some(template.into()),
                tag: Some(tag.into()),
                active: Some(true),
                ..Default::default()
            }],
            ..Default::default()
        });
        quirks(&mut save, &|id| pending && matches!(id, 1 | 2));
        let hero = save.hero.unwrap();
        let placeable = &save.areas[0].placeables[0];
        let expected = (Some(written), Some(active));
        assert_eq!((hero.tag.as_deref(), hero.active), expected, "hero {tag}");
        assert_eq!(
            (placeable.tag.as_deref(), placeable.active),
            expected,
            "placeable {tag}"
        );
    }
}

/// A save written over core's blank holds the hero, the party's id and an area as given, and reads back.
#[test]
fn a_save_over_the_blank_reads_back() {
    let mut save = hero_save();
    save.hero.as_mut().unwrap().name = Some("Lyna".into());
    save.party.as_mut().unwrap().id = 3;
    let area = SavedArea {
        tag: "bhn100ar_castle_cousland".into(),
        id: 9,
        ..Default::default()
    };
    save.areas.push(area);
    let (_, back) = over_blank(&save);
    assert_eq!(back.hero.as_ref().unwrap().template.as_deref(), Some("default_player"));
    assert_eq!(back.hero.as_ref().unwrap().name.as_deref(), Some("Lyna"));
    assert_eq!(back.party.as_ref().unwrap().id, 3);
    assert_eq!(back.area_tags().collect::<Vec<_>>(), vec!["bhn100ar_castle_cousland"]);
}

/// ForScript_SetCheatUsedFlag (0x00643570) marks the VERS record. Reading and writing again preserves
/// the flag, including the unmarked file's original bytes.
#[test]
fn the_cheat_flag_survives_rewriting_a_save() {
    for used in [false, true] {
        let mut save = hero_save();
        save.version.cheat_used = used;
        let (first, back) = over_blank(&save);
        assert_eq!(back.version.cheat_used, used);
        let second = back.write_original(&first).expect("rewrite").bytes;
        assert_eq!(crate::savegame::parse(&second).expect("reads").version.cheat_used, used);
        assert!(first == second, "the rewrite changed the file with cheat_used={used}");
    }
}

/// `save` written over core's blank: the file's bytes, and the save read back from them.
fn over_blank(save: &Save) -> (Vec<u8>, Save) {
    let blank = paragon_formats::save::blank();
    let bytes = save.write_original(&blank).expect("written").bytes;
    let back = crate::savegame::parse(&bytes).expect("reads");
    (bytes, back)
}

/// Fort Drakon strips the hero before the escape. After a reload and a weapon switch,
/// armour still belongs on the hero and the two matching quivers must stay separate.
#[test]
fn fort_drakon_reclaims_armour_and_both_quivers_after_a_reload_and_switch() {
    use crate::save::savegame::{saved_objects::apply_placeable, world_restore::restore_party_settings};
    use crate::save::test_support::{PARTY_AREA, area_in, captured, party_area, through_das, with_install_data};
    use paragon_core::game::items::saved::{Holding, SavedItem, restore_item};
    use paragon_core::game::items::{SLOT_MAIN, SLOT_RANGEDAMMO, switch_weapon_set};
    use paragon_core::scripting::commands::Functions;
    use paragon_core::scripting::commands::names::{RESTORE_FOLLOWER_INVENTORY, STORE_FOLLOWER_INVENTORY};
    use paragon_core::scripting::machine::{Host, Machine};
    use paragon_core::scripting::value::Value;
    use paragon_core::world::state::object::ObjectType;

    const BOOTS: i32 = 6;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let scene = || {
        let (mut world, area) = party_area();
        let name = "den400ip_player_chest";
        let chest = world.add(ObjectType::Placeable, name, name, area, Default::default());
        (world, chest)
    };
    let (mut world, chest) = scene();
    let hero = world.hero();
    let command = |f: &mut Functions<'_>, id| {
        let mut m = Machine::default();
        m.caller = hero;
        m.push(Value::Object(chest));
        m.push(Value::Object(hero));
        f.call(&mut m, id, 2).unwrap();
    };
    let (boots, loadouts) = with_install_data(&mut world, &install, |f| {
        let mut wear = |resref: &str, slot, set, stack| {
            let item = SavedItem {
                resref: resref.into(),
                stack,
                ..Default::default()
            };
            restore_item(&mut f.game, hero, &item, Holding::Slot { slot, set }).unwrap()
        };
        let boots = wear("gen_im_arm_bot_lgt_ltr", BOOTS, 0, 1);
        let loadouts = [(0, 40), (1, 50)].map(|(set, count)| {
            let bow = wear("gen_im_wep_rng_sbw_sbw", SLOT_MAIN, set, 1);
            let arrows = wear("gen_im_wep_rng_amm_far", SLOT_RANGEDAMMO, set, count);
            (bow, arrows, count)
        });
        command(f, STORE_FOLLOWER_INVENTORY);
        (boots, loadouts)
    });
    let save = through_das(&captured(&world));
    let record = &area_in(&save, PARTY_AREA).placeables[0];
    assert_eq!(record.items.len(), 5);
    let (mut loaded, id) = scene();
    assert_eq!((loaded.hero(), id), (hero, chest));
    restore_party_settings(&mut loaded, save.party.as_ref().unwrap());
    with_install_data(&mut loaded, &install, |f| {
        apply_placeable(f, chest, record, None);
        assert_eq!(f.game.world.backpack(chest).len(), 5);
        switch_weapon_set(&mut f.game, hero, 1);
        command(f, RESTORE_FOLLOWER_INVENTORY);
    });
    let worn = loaded.holdings(hero).unwrap();
    let [(bow, arrows, _), (spare, quiver, _)] = loadouts;
    assert_eq!(worn.equipped[&SLOT_MAIN], bow);
    assert_eq!(worn.equipped[&SLOT_RANGEDAMMO], arrows);
    assert_eq!(worn.equipped[&BOOTS], boots);
    assert_eq!(loaded.item(boots).unwrap().owner, hero);
    assert_eq!(worn.weapon_sets[&(0, SLOT_MAIN)], spare);
    assert_eq!(worn.weapon_sets[&(0, SLOT_RANGEDAMMO)], quiver);
    assert!(loaded.backpack(chest).is_empty());
    for (_, item, count) in loadouts {
        assert_eq!(loaded.item(item).unwrap().stack, count);
    }
    assert!(loaded.party_state().stored_items.is_empty());
}

/// The sword and rune are drops from urn210cr_lieutenant_3 and pre440cr_ogre.
/// Bodahn must pay the same for the enchanted sword after saving and loading.
#[test]
fn bodahn_pays_for_the_socketed_rune_after_a_das_round_trip() {
    use crate::save::savegame::world_restore::restore_inventory;
    use crate::save::test_support::{captured, party_area, through_das, with_install_data};
    use paragon_core::game::items::{inventory::create_items, runes};
    use paragon_core::game::store::{Store, pays, trade};
    use paragon_core::world::state::object::ObjectType;

    const SHOP: &str = "store_camp_bodahn";
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let stock = crate::templates::store_template(&install, SHOP).unwrap();
    let scene = || {
        let (mut w, area) = party_area();
        let shop = w.add(ObjectType::Store, SHOP, SHOP, area, Default::default());
        *w.store_mut(shop).unwrap() = Store::from_fields(&stock.fields);
        (w, shop)
    };
    let (mut world, shop) = scene();
    let hero = world.hero();
    let (sword, rune_value, quote) = with_install_data(&mut world, &install, |f| {
        let game = &mut f.game;
        let sword = create_items(game, "gen_im_wep_mel_lsw_arw", hero, 1, "", true);
        let rune = create_items(game, "gen_im_upg_run_jny_chr", hero, 1, "", true);
        let plain = pays(game.world, shop, sword, 1);
        assert!(runes::attach_rune(game, sword, rune, 0));
        let quote = pays(game.world, shop, sword, 1);
        let rune_value = game.world.item(rune).unwrap().value;
        assert!(quote > plain);
        assert_eq!(quote - plain, rune_value / 4, "Bodahn pays 25%");
        assert!(runes::detach_rune(game, sword, 0));
        assert_eq!(pays(game.world, shop, sword, 1), plain);
        assert!(runes::attach_rune(game, sword, rune, 0));
        assert_eq!(pays(game.world, shop, sword, 1), quote);
        (sword, rune_value, quote)
    });
    let save = through_das(&captured(&world));
    let sell = |f: &mut paragon_core::scripting::commands::Functions<'_>| {
        let game = &mut f.game;
        let rune = game.world.item(sword).unwrap().runes[0];
        assert_eq!(game.world.item(rune).unwrap().value, rune_value);
        let money = game.world.money(hero);
        assert_eq!(trade::sell(game, shop, hero, sword, 1).refused, None);
        game.world.money(hero) - money
    };
    let before = with_install_data(&mut world, &install, sell);
    assert_eq!(before, quote);
    let (mut loaded, _) = scene();
    let party = loaded.party();
    let after = with_install_data(&mut loaded, &install, |f| {
        restore_inventory(f, party, save.party.as_ref().unwrap());
        sell(f)
    });
    assert_eq!(after, before, "a reload changed the sale proceeds");
}

/// Exercise the installed merchant's full stock, including infinite supplies and
/// the merges on CloseStoreMessage (0x007EC8B0), through a published save slot.
#[test]
fn bodahn_and_party_keep_every_item_after_bulk_sales_and_a_disk_reload() {
    use crate::save::savegame::{SavedObject, saved_objects, world_restore};
    use crate::save::test_support::{PARTY_AREA, area_in, captured, party_area, with_install_data};
    use paragon_core::game::items::inventory::create_items;
    use paragon_core::game::store::{load, trade, visit};
    use paragon_core::world::state::object::ObjectType;

    const SHOP: &str = "store_camp_bodahn";
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let template = crate::templates::store_template(&install, SHOP).expect("Bodahn's stock");
    let (mut world, area) = party_area();
    world.module_lists_mut().module_name = crate::save::campaign::SINGLE_PLAYER_MODULE.into();
    let merchant = world.add(ObjectType::Store, SHOP, SHOP, area, Default::default());
    let hero = world.hero();
    with_install_data(&mut world, &install, |f| {
        let game = &mut f.game;
        assert!(load::load(
            game,
            merchant,
            Some(&template),
            load::Source::Area(&Default::default())
        ));
        assert!(game.world.backpack(merchant).len() > 30);
        assert!(visit::open(game.world, merchant));
        let mut sell = |name: &str, count, sold| {
            let id = create_items(game, name, hero, count, "", true);
            let sale = trade::sell(game, merchant, hero, id, sold);
            assert_eq!((sale.count, sale.refused), (sold, None), "{name}");
        };
        for n in 6..=19 {
            sell(&format!("gen_im_acc_amu_am{n}"), 1, 1);
        }
        for name in install
            .names()
            .filter(|s| s.starts_with("gen_im_cft_reg_") && s.ends_with(".uti"))
        {
            sell(name.trim_end_matches(".uti"), 17, 11);
        }
        for rank in 1..=4 {
            sell(&format!("gen_im_qck_health_{rank}01"), 20, 13);
        }
        for i in 0..260 {
            let item = create_items(game, "gen_im_acc_amu_am6", hero, 1, &format!("sale_{i}"), true);
            let sale = trade::sell(game, merchant, hero, item, 1);
            assert_eq!((sale.count, sale.refused), (1, None));
        }
        visit::close(game);
    });

    let dir = scratch("bodahn");
    let mut previous: Option<std::sync::Arc<[u8]>> = None;
    for slot in ["Slot_1", "Slot_2"] {
        if previous.is_some() {
            // Change a large stock between saves. The second write must match the
            // old records by ID even when items move or share a template.
            with_install_data(&mut world, &install, |f| {
                let game = &mut f.game;
                assert!(visit::open(game.world, merchant));
                let stack = game
                    .world
                    .party_backpack()
                    .into_iter()
                    .find(|&id| game.world.item(id).is_some_and(|item| item.stack > 2))
                    .unwrap();
                assert_eq!(trade::sell(game, merchant, hero, stack, 2).count, 2);
                visit::close(game);
            });
        }
        let before = captured(&world);
        assert!(world.party_backpack().len() > 15);
        let target = Target {
            characters: Some(&dir),
            base_bytes: previous.clone(),
            hero_folder: Some("Hero"),
            ..Target::default()
        };
        let made = write_slot(
            before.clone(),
            None,
            Some(slot),
            "Bulk sale",
            &|_| false,
            Meta::default(),
            &target,
        )
        .unwrap();
        let bytes = std::fs::read(made.das).unwrap();
        let save = crate::savegame::parse(&bytes).unwrap();
        previous = Some(std::sync::Arc::from(bytes));
        let (mut loaded, area) = party_area();
        loaded.module_lists_mut().module_name = crate::save::campaign::SINGLE_PLAYER_MODULE.into();
        let party = loaded.party();
        let shop = loaded.add(ObjectType::Store, SHOP, SHOP, area, Default::default());
        assert_eq!((shop, loaded.hero()), (merchant, hero));
        let record = SavedObject::Store(Box::new(area_in(&save, PARTY_AREA).stores[0].clone()));
        with_install_data(&mut loaded, &install, |f| {
            world_restore::restore_inventory(f, party, save.party.as_ref().unwrap());
            saved_objects::apply_saved(f, shop, &record, None);
        });
        let after = captured(&loaded);
        let (a, b) = (before.party.as_ref().unwrap(), after.party.as_ref().unwrap());
        assert_eq!(a.money, b.money);
        assert_eq!(a.backpack, b.backpack);
        assert_eq!(a.plot_items, b.plot_items);
        let (a, b) = (
            &area_in(&before, PARTY_AREA).stores[0],
            &area_in(&after, PARTY_AREA).stores[0],
        );
        assert_eq!(a.gold, b.gold);
        assert_eq!(a.items.len(), b.items.len());
        for (expected, actual) in a.items.iter().zip(&b.items) {
            assert_eq!(expected, actual, "merchant item {:?}", expected.template);
        }
        assert_eq!(
            b.items
                .iter()
                .filter(|i| i.tag.as_deref().is_some_and(|t| t.starts_with("sale_")))
                .count(),
            260
        );
        world = loaded;
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// A slot is built beside the old one and swapped in: a second write to it is refused and leaves the first as it
/// was, a replacing one swaps it, and no staging folder is left either way.
#[test]
fn a_slot_is_swapped_in_and_one_that_exists_is_not_touched() {
    let dir = std::env::temp_dir().join(format!("paragon-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let write = |name: &str, replace: bool| write_with(&dir, name, Meta::default(), replace, Some("TestHero"));
    let first = write("First", false).expect("written");
    assert_eq!(first.character, "TestHero");
    let before = std::fs::read(&first.das).unwrap();
    assert!(write("Second", false).is_err());
    assert_eq!(
        std::fs::read(&first.das).unwrap(),
        before,
        "a refused write leaves the slot"
    );
    let second = write("Second", true).expect("replaced");
    assert!(second.das.ends_with("Second.das") && second.das.is_file());
    assert!(!first.das.exists(), "the old file went with the old slot");
    let saves = dir.join("TestHero").join("Saves");
    let left: Vec<String> = std::fs::read_dir(&saves)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left, vec!["Slot_1".to_owned()]);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A characters folder of its own for one test, empty.
fn scratch(test: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("paragon-sgw-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// `write_slot` into `characters` as `save_own` writes, the hero folder `TestHero`, slot `Slot_1`.
fn write_own(characters: &Path, name: &str) -> Result<Made, String> {
    write_with(characters, name, Meta::default(), true, Some("TestHero"))
}

/// `write_slot` of [`hero_save`] into `characters`, slot `Slot_1`, with `meta` for the character "Test Hero",
/// replacing a slot there where `replace` is set, into the hero folder `hero_folder`.
fn write_with(
    characters: &Path,
    name: &str,
    meta: Meta,
    replace: bool,
    hero_folder: Option<&str>,
) -> Result<Made, String> {
    let meta = Meta {
        character: "Test Hero".into(),
        ..meta
    };
    let target = Target {
        characters: Some(characters),
        replace,
        hero_folder,
        ..Target::default()
    };
    write_slot(hero_save(), None, Some("Slot_1"), name, &|_| false, meta, &target)
}

/// The host assigns the hero folder before calling the slot writer
/// (prepare_own_slot_inner performs SaveGame::CreateSlotFolder's naming step, 0x006460E0).
#[test]
fn a_write_into_a_characters_folder_requires_the_hosts_hero_folder() {
    let dir = scratch("unnamed");
    assert!(write_with(&dir, "Name", Meta::default(), true, None).is_err());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `SaveGame::Write` (0x00646280): where the slot folder cannot be made (`CreateSlotFolder` false, 0x0064634F)
/// nothing is written: no `.das`, no `.met`, no picture.
#[test]
fn save_game_write_0x00646280_writes_nothing_where_the_slot_folder_cannot_be_made() {
    let dir = scratch("nofolder");
    // The characters folder is a file: no folder can be made under it.
    let blocked = dir.join("Characters");
    std::fs::write(&blocked, b"x").unwrap();
    assert!(write_own(&blocked, "Camp").is_err());
    assert_eq!(std::fs::read(&blocked).unwrap(), b"x");
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "nothing else made");
    let _ = std::fs::remove_dir_all(&dir);
}

/// SaveGame::Write (0x00646280) uses a cleaned file name, falling back to
/// savegame.das. Failure to copy a missing portrait still leaves both files.
/// WriteMetadata (0x00648110) keeps the original display name and the game's
/// level, area and story in fresh metadata beside the save.
#[test]
fn a_slot_without_a_portrait_contains_the_save_and_its_metadata() {
    let dir = scratch("files");
    let folder = dir.join("TestHero/Saves/Slot_1");
    for (name, das, area, level, story) in [
        ("Before: the tower!", "Beforethetower.das", "", 0, ""),
        ("Camp", "Camp.das", "Lothering", 7, ""),
        (
            "StorySlot",
            "StorySlot.das",
            "Ostagar",
            3,
            "The Joining awaits at Ostagar.",
        ),
        ("", "savegame.das", "", 0, ""),
    ] {
        let meta = Meta {
            area: area.into(),
            level,
            story: story.into(),
            ..Default::default()
        };
        let made = write_with(&dir, name, meta, true, Some("TestHero")).expect("written");
        assert_eq!((made.character.as_str(), made.slot.as_str()), ("TestHero", "Slot_1"));
        assert_eq!(made.folder, folder);
        assert_eq!(made.das, folder.join(das));
        assert_eq!(std::fs::read(&made.das).unwrap(), made.written.bytes);
        let met = std::fs::read(folder.join(format!("{das}.met"))).expect("the .met beside it");
        let meta = crate::savegame::meta(&met).expect("the metadata reads");
        assert_eq!(
            (meta.name.as_str(), meta.area.as_str(), meta.level, meta.story.as_str()),
            (name, area, level, story)
        );
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2, "{das}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// 0x00646549 to 0x00646607: the hero's picture `<characters>\<hero>\<hero>.jpg` is copied into the slot as
/// `<hero>.jpg`, over the one a save before left there (`failIfExists` 0, 0x006465F5).
#[test]
fn save_game_write_0x00646280_copies_the_heros_picture_into_the_slot_over_an_old_one() {
    let dir = scratch("picture");
    let hero = dir.join("TestHero");
    std::fs::create_dir_all(&hero).unwrap();
    std::fs::write(hero.join("TestHero.jpg"), b"first").unwrap();
    let made = write_own(&dir, "Camp").expect("written");
    assert_eq!(std::fs::read(made.folder.join("TestHero.jpg")).unwrap(), b"first");
    std::fs::write(hero.join("TestHero.jpg"), b"second").unwrap();
    let made = write_own(&dir, "Camp").expect("written again");
    assert_eq!(std::fs::read(made.folder.join("TestHero.jpg")).unwrap(), b"second");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `SaveGame::MakeNewHeroFolderName` 0x00645A60: a name is free where its folder is not there, or has no `Saves`
/// and no `.gff`; else 1, 2, ... follow the cleaned name.
#[test]
fn make_new_hero_folder_name_counts_up_past_a_character_that_has_saves() {
    let dir = std::env::temp_dir().join(format!("paragon-hero-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let name = |hero: &str| new_hero_folder(&dir, hero)();
    assert_eq!(name("Ana Maria"), "AnaMaria");
    std::fs::create_dir_all(dir.join("AnaMaria").join("Saves")).unwrap();
    assert_eq!(name("Ana Maria"), "AnaMaria1");
    std::fs::create_dir_all(dir.join("AnaMaria1")).unwrap();
    assert_eq!(name("Ana Maria"), "AnaMaria1", "no Saves, no .gff: free");
    std::fs::write(dir.join("AnaMaria1").join("x.gff"), b"").unwrap();
    assert_eq!(name("Ana Maria"), "AnaMaria2");
    assert_eq!(name("!!"), "Hero");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `GatherSaves` 0x006D0A50: the lowest manual slot from 1 no `Slot_` folder holding a save has; an autosave's folder
/// takes none.
#[test]
fn the_next_slot_is_the_lowest_free() {
    let dir = std::env::temp_dir().join(format!("paragon-slots-{}", std::process::id()));
    for slot in ["Slot_1", "Slot_10", "AutoSave_2"] {
        std::fs::create_dir_all(dir.join(slot)).unwrap();
        std::fs::write(dir.join(slot).join("a.das"), b"save").unwrap();
    }
    assert_eq!(next_slot(&dir, false), "Slot_2");
    let _ = std::fs::remove_dir_all(&dir);
}

fn sound(tag: &str, active: bool) -> SavedSound {
    SavedSound {
        tag: tag.into(),
        event: format!("global_amb_wal/3d_placeables/{tag}"),
        position: [1.0, 2.0, 3.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        active,
        volume: -4.0,
        fade_out_ms: 100,
        max_distance_mult: 0.8,
        cone_inside: 360.0,
        cone_outside: 360.0,
        cone_volume: 1.0,
        priority: 221,
        ..Default::default()
    }
}

fn audio_save() -> Save {
    let mut save = hero_save();
    save.areas.push(SavedArea {
        tag: "tst100ar_audio".into(),
        id: 9,
        sound_objects: vec![sound("amb_a", true), sound("amb_b", false)],
        triggers: vec![
            SavedTrigger {
                id: Some(0x7F00_0001),
                kind: "TRAV".into(),
                tag: Some("sounds_region".into()),
                reverb: Some("cave".into()),
                sounds: vec![sound("in_region", true)],
                ..Default::default()
            },
            SavedTrigger {
                id: Some(0x7F00_0002),
                kind: "TRAM".into(),
                tag: Some("music_region".into()),
                music: Some(SavedMusic {
                    enter_state: Some(3),
                    exit_state: Some(1),
                    enter_delay_s: Some(0.5),
                    exit_delay_s: Some(2.0),
                }),
                ..Default::default()
            },
        ],
        ..Default::default()
    });
    save
}

/// A sound object's Active flag a script changed, a region's reverb preset and sound list and a music region's
/// states and delays survive a `.das` written and read again (SND1 writer 0x007C2970, TRAR 0x0079A450, TRAV
/// 0x0079A600, TRAM 0x00799FA0): a rewrite with nothing changed is the same bytes, and a changed Active and reverb
/// reach the file.
#[test]
fn a_sound_objects_active_flag_and_the_audio_regions_survive_a_das() {
    let (first, back) = over_blank(&audio_save());
    let area = back.area("tst100ar_audio").expect("the area");
    let flags: Vec<(&str, bool)> = area.sound_objects.iter().map(|s| (s.tag.as_str(), s.active)).collect();
    assert_eq!(flags, [("amb_a", true), ("amb_b", false)]);
    assert_eq!(area.sound_objects[0].priority, 221);
    let region = area
        .triggers
        .iter()
        .find(|t| t.tag.as_deref() == Some("sounds_region"))
        .expect("sounds region");
    assert_eq!((region.kind.as_str(), region.reverb.as_deref()), ("TRAV", Some("cave")));
    assert_eq!(region.sounds.len(), 1);
    let music = area
        .triggers
        .iter()
        .find(|t| t.tag.as_deref() == Some("music_region"))
        .expect("music region");
    assert_eq!(
        music.music.map(|m| (m.enter_state, m.exit_state)),
        Some((Some(3), Some(1)))
    );
    assert_eq!(music.music.and_then(|m| m.enter_delay_s), Some(0.5));
    // Nothing changed: the same bytes.
    let same = back.write_original(&first).expect("written");
    assert!(same.bytes == first, "an unchanged rewrite changed the file");
    // A script's ActivateSoundByTag and a changed preset.
    let mut area = back.area("tst100ar_audio").expect("area").clone();
    area.sound_objects[1].active = true;
    area.triggers[0].reverb = Some("hall".into());
    let mut changed = back;
    let held = changed
        .areas
        .iter_mut()
        .find(|a| a.tag == "tst100ar_audio")
        .expect("the area is held");
    *held = area;
    let second = changed.write_original(&first).expect("written");
    let parsed = crate::savegame::parse(&second.bytes).expect("reads");
    let area = parsed.area("tst100ar_audio").expect("area");
    assert!(area.sound_objects.iter().all(|s| s.active));
    let region = area
        .triggers
        .iter()
        .find(|t| t.tag.as_deref() == Some("sounds_region"))
        .expect("sounds region");
    assert_eq!(region.reverb.as_deref(), Some("hall"));
    assert_eq!(area.sound_objects.len(), 2, "no sound was made or lost by the change");
}

/// The one sound object `s` of an area, as a `.das` written over a blank and read again holds it (the SND1 struct
/// the writer 0x007C2970 fills).
fn sound_back(s: SavedSound) -> SavedSound {
    let mut save = hero_save();
    save.areas.push(SavedArea {
        tag: "tst200ar_sound".into(),
        id: 9,
        sound_objects: vec![s],
        ..Default::default()
    });
    let (_, back) = over_blank(&save);
    let area = back.area("tst200ar_sound").expect("the area");
    assert_eq!(area.sound_objects.len(), 1);
    area.sound_objects[0].clone()
}

/// The SND1 writer (0x007C2970) writes each of a sound object's fields so that it reads back, one row a field and a
/// value of it.
#[test]
fn save_to_struct_0x007c2970_writes_each_field() {
    type Row = (&'static str, fn(&mut SavedSound), fn(&SavedSound) -> bool);
    let rows: [Row; 14] = [
        (
            "the object's own fields first (CCObject::SaveToStruct 0x00697EE0): its id is kept",
            |s| s.id = 0x1234,
            |s| s.id == 0x1234,
        ),
        (
            "0x4204 (SoundTag) is the object's tag as it stands",
            |s| s.tag = "amb_cave_drip".into(),
            |s| s.tag == "amb_cave_drip",
        ),
        (
            "0x4205 is the Active byte as an int, 1 or 0: 1",
            |s| s.active = true,
            |s| s.active,
        ),
        ("0x4205: 0", |s| s.active = false, |s| !s.active),
        (
            "0x4206 (SoundName) is the event's path",
            |s| s.event = "global_amb/wind/gust".into(),
            |s| s.event == "global_amb/wind/gust",
        ),
        (
            "0x4207-0x4209 are the position's x, y and z, each its own",
            |s| s.position = [10.5, -20.25, 3.75],
            |s| s.position == [10.5, -20.25, 3.75],
        ),
        (
            "0x420A-0x420C are the orientation's x, y and z, each its own",
            |s| s.orientation = [0.25, 0.5, 0.75, 1.0],
            |s| s.orientation[..3] == [0.25, 0.5, 0.75],
        ),
        (
            "0x420D, the orientation's w, is written as 1.0 whatever the object holds (FLD1 at 0x007C2A32)",
            |s| s.orientation = [0.0, 0.0, 0.6, 0.8],
            |s| s.orientation == [0.0, 0.0, 0.6, 1.0],
        ),
        (
            "0x420E and 0x420F are the volume and the pitch",
            |s| (s.volume, s.pitch) = (-6.5, 1.25),
            |s| (s.volume, s.pitch) == (-6.5, 1.25),
        ),
        (
            "0x4210 and 0x4211 are the fade-in and fade-out in ms, as ints",
            |s| (s.fade_in_ms, s.fade_out_ms) = (250, 1500),
            |s| (s.fade_in_ms, s.fade_out_ms) == (250, 1500),
        ),
        (
            "0x4212-0x4215 are the max distance multiplier and the cone's inside, outside and volume, each its own",
            |s| (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume) = (1.5, 90.0, 180.0, 0.25),
            |s| (s.max_distance_mult, s.cone_inside, s.cone_outside, s.cone_volume) == (1.5, 90.0, 180.0, 0.25),
        ),
        ("0x4216 is the priority", |s| s.priority = 77, |s| s.priority == 77),
        (
            "0x4217 is the Occludable byte as an int, 1 or 0: 1",
            |s| s.occludable = true,
            |s| s.occludable,
        ),
        ("0x4217: 0", |s| s.occludable = false, |s| !s.occludable),
    ];
    for (case, set, check) in rows {
        let mut s = sound("amb", true);
        set(&mut s);
        assert!(check(&sound_back(s)), "{case}");
    }
}

#[test]
fn auto_slot_allocation_respects_mixed_case_slot_and_enforces_create_only() {
    let dir = scratch("mixed-case-slot");
    let saves = dir.join("TestHero").join("Saves");
    let lower = saves.join("slot_1");
    std::fs::create_dir_all(&lower).unwrap();
    std::fs::write(lower.join("original.das"), b"keep-me").unwrap();

    // Even when `replace` is true, an auto-allocated (`slot: None`) save must pick Slot_2 and never overwrite `slot_1`.
    let target = Target {
        characters: Some(&dir),
        replace: true,
        hero_folder: Some("TestHero"),
        ..Target::default()
    };
    let made = write_slot(
        hero_save(),
        None,
        None,
        "AutoAlloc",
        &|_| false,
        Meta::default(),
        &target,
    )
    .unwrap();
    assert_eq!(made.slot, "Slot_2");
    assert_eq!(std::fs::read(lower.join("original.das")).unwrap(), b"keep-me");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn concurrent_create_only_and_auto_allocated_writes_do_not_collide_or_overwrite() {
    use std::sync::{Arc, Barrier};

    // 1. Concurrent auto-allocated saves must land in distinct slots without clobbering staging dirs.
    let dir = scratch("concurrent-auto");
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();
    for i in 0..4 {
        let dir = dir.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let target = Target {
                characters: Some(&dir),
                replace: false,
                hero_folder: Some("TestHero"),
                ..Target::default()
            };
            write_slot(
                hero_save(),
                None,
                None,
                &format!("Save{i}"),
                &|_| false,
                Meta::default(),
                &target,
            )
            .map(|m| m.slot)
        }));
    }
    let mut slots: Vec<String> = handles.into_iter().map(|h| h.join().unwrap().unwrap()).collect();
    slots.sort();
    assert_eq!(slots, ["Slot_1", "Slot_2", "Slot_3", "Slot_4"]);
    let _ = std::fs::remove_dir_all(&dir);

    // 2. Concurrent explicit create-only writes to the same slot must let exactly one succeed.
    let dir = scratch("concurrent-create-only");
    let barrier = Arc::new(Barrier::new(4));
    let mut handles = Vec::new();
    for i in 0..4 {
        let dir = dir.clone();
        let barrier = barrier.clone();
        handles.push(std::thread::spawn(move || {
            barrier.wait();
            let target = Target {
                characters: Some(&dir),
                replace: false,
                hero_folder: Some("TestHero"),
                ..Target::default()
            };
            write_slot(
                hero_save(),
                None,
                Some("Slot_1"),
                &format!("Winner{i}"),
                &|_| false,
                Meta::default(),
                &target,
            )
        }));
    }
    let results: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
    let successes: Vec<_> = results.into_iter().filter_map(Result::ok).collect();
    assert_eq!(successes.len(), 1, "exactly one create-only writer may publish Slot_1");
    assert!(successes[0].das.is_file(), "winner's .das remains intact");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn interrupted_overwrite_recovers_backup_before_allocation_or_retry() {
    let dir = scratch("interrupted-recovery");
    let saves = dir.join("TestHero").join("Saves");

    // Simulate a crash right after moving Slot_1 into `.staging/backup.Slot_1` and before publishing the new copy.
    let backup = saves.join(".staging").join("backup.Slot_1");
    std::fs::create_dir_all(&backup).unwrap();
    std::fs::write(backup.join("Good.das"), b"precious-save").unwrap();

    // An auto-allocated write must first restore Slot_1 from backup and allocate Slot_2 — never deleting the backup!
    let target = Target {
        characters: Some(&dir),
        replace: false,
        hero_folder: Some("TestHero"),
        ..Target::default()
    };
    let made = write_slot(hero_save(), None, None, "Retry", &|_| false, Meta::default(), &target).unwrap();
    assert_eq!(made.slot, "Slot_2");
    assert_eq!(
        std::fs::read(saves.join("Slot_1").join("Good.das")).unwrap(),
        b"precious-save",
        "interrupted backup was restored before slot allocation"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recovery_leaves_user_backups_and_non_slot_directories_alone() {
    let saves = scratch("user-backups");
    for name in [
        "Slot_1.old",
        "Slot_1.new",
        "MyCampaign.OLD",
        "Notes.new",
        ".staging/backup.Notes",
        ".staging/backup.Slot_3_Copy",
    ] {
        let folder = saves.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("Mine.das"), b"keep").unwrap();
        super::recover_saves_dir(&saves);
        assert_eq!(std::fs::read(folder.join("Mine.das")).unwrap(), b"keep", "{name}");
    }
    let _ = std::fs::remove_dir_all(&saves);
}

#[test]
fn recovery_handles_each_slot_kind_and_keeps_ambiguous_live_files() {
    let saves = scratch("multiple-save-files");
    let staging = saves.join(".staging");
    let mut save = hero_save();
    save.campaign.resource = "single player".into();
    let (bytes, _) = over_blank(&save);
    let custom = staging.join("paragon-custom-backup.My-Remote_Save");
    std::fs::create_dir_all(&custom).unwrap();
    std::fs::write(custom.join("Remote.das"), &bytes).unwrap();
    super::recover_saves_dir(&saves);
    assert_eq!(std::fs::read(saves.join("My-Remote_Save/Remote.das")).unwrap(), bytes);
    for slot in ["Slot_23", "AutoSave_3", "quickSave_1", "PostCampaign_1"] {
        let backup = staging.join(format!("backup.{slot}"));
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("Backup.das"), &bytes).unwrap();
        super::recover_saves_dir(&saves);
        let live = saves.join(slot);
        assert_eq!(std::fs::read(live.join("Backup.das")).unwrap(), bytes);
        std::fs::create_dir_all(&backup).unwrap();
        std::fs::write(backup.join("Other.das"), &bytes).unwrap();
        std::fs::write(live.join("A.das"), b"").unwrap();
        super::recover_saves_dir(&saves);
        assert_eq!(std::fs::read(live.join("Backup.das")).unwrap(), bytes);
        assert_eq!(std::fs::read(backup.join("Other.das")).unwrap(), bytes);
    }
    let _ = std::fs::remove_dir_all(&saves);
}

#[cfg(unix)]
#[test]
fn recovery_and_writes_do_not_follow_a_staging_symlink() {
    let dir = scratch("redirected-staging");
    let saves = dir.join("TestHero/Saves");
    let elsewhere = dir.join("elsewhere");
    std::fs::create_dir_all(&saves).unwrap();
    std::fs::create_dir_all(elsewhere.join("backup.Slot_1")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, saves.join(".staging")).unwrap();
    super::recover_saves_dir(&saves);
    assert!(write_own(&dir, "No").is_err());
    assert!(elsewhere.join("backup.Slot_1").exists());
    assert!(!saves.join("Slot_1").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn cosave_sidecar_is_staged_and_replaced_atomically_with_slot() {
    let dir = scratch("atomic-cosave");
    let payload = br#"{"turn_based":{"mode":"tactical"}}"#;
    let target = Target {
        characters: Some(&dir),
        replace: true,
        hero_folder: Some("TestHero"),
        cosave: Some(payload),
        ..Target::default()
    };
    let made = write_slot(
        hero_save(),
        None,
        Some("Slot_1"),
        "Camp",
        &|_| false,
        Meta::default(),
        &target,
    )
    .unwrap();
    let sidecar = made.folder.join("Camp.das.cosave.json");
    assert_eq!(std::fs::read(&sidecar).unwrap(), payload);

    // Overwriting the slot with no mod cosave atomically removes any stale sidecar.
    let target_empty = Target {
        characters: Some(&dir),
        replace: true,
        hero_folder: Some("TestHero"),
        cosave: None,
        ..Target::default()
    };
    let made2 = write_slot(
        hero_save(),
        None,
        Some("Slot_1"),
        "Camp",
        &|_| false,
        Meta::default(),
        &target_empty,
    )
    .unwrap();
    assert!(!made2.folder.join("Camp.das.cosave.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn recover_saves_dir_restores_valid_backup_over_truncated_live_and_cleans_dead_pid_staging() {
    let dir = scratch("safe-recovery");
    let saves = dir.join("TestHero").join("Saves");
    let staging = saves.join(".staging");
    let mut save = hero_save();
    save.campaign.resource = "single player".into();
    let (valid_das, _) = over_blank(&save);

    // 1. Live slot has a truncated/corrupt `.das`, backup has a valid GFF4 `SAVE` -> backup must replace live!
    let live_corrupt = saves.join("Slot_1");
    let backup_valid = staging.join("backup.Slot_1");
    std::fs::create_dir_all(&live_corrupt).unwrap();
    std::fs::create_dir_all(&backup_valid).unwrap();
    std::fs::write(live_corrupt.join("Bad.das"), b"GFF truncated").unwrap();
    std::fs::write(backup_valid.join("Good.das"), &valid_das).unwrap();

    // 2. Live slot is corrupt AND backup is also corrupt -> preserve BOTH (never delete live blindly).
    let live_bad2 = saves.join("Slot_2");
    let backup_bad2 = staging.join("backup.Slot_2");
    std::fs::create_dir_all(&live_bad2).unwrap();
    std::fs::create_dir_all(&backup_bad2).unwrap();
    std::fs::write(live_bad2.join("Bad.das"), b"corrupt1").unwrap();
    std::fs::write(backup_bad2.join("Bad.das"), b"corrupt2").unwrap();

    // 3. A released lock identifies an interrupted write. A different PID alone tells us nothing.
    let marker = ".paragon-writing";
    let dead_pid = std::process::id().wrapping_add(1);
    let dead_stage = staging.join(format!("stage-{dead_pid}-99"));
    let live_stage = staging.join(format!("stage-{}-100", std::process::id()));
    std::fs::create_dir_all(&dead_stage).unwrap();
    std::fs::write(dead_stage.join("Partial.das"), b"abandoned").unwrap();
    std::fs::write(dead_stage.join(marker), b"").unwrap();
    let other_writer = staging.join(format!("stage-{dead_pid}-101"));
    std::fs::create_dir_all(&other_writer).unwrap();
    let lock = std::fs::File::create_new(other_writer.join(marker)).unwrap();
    lock.try_lock().unwrap();
    let finished = staging.join(format!("stage-{dead_pid}-102"));
    std::fs::create_dir_all(&finished).unwrap();
    std::fs::write(finished.join(marker), b"").unwrap();
    std::fs::write(finished.join("Complete.das"), &valid_das).unwrap();
    std::fs::create_dir_all(&live_stage).unwrap();
    std::fs::write(live_stage.join("Active.das"), b"in-flight").unwrap();

    super::recover_saves_dir(&saves);

    assert_eq!(std::fs::read(saves.join("Slot_1").join("Good.das")).unwrap(), valid_das);
    assert!(!backup_valid.exists());
    assert!(
        live_bad2.join("Bad.das").is_file(),
        "corrupt live preserved when backup invalid"
    );
    assert!(
        backup_bad2.join("Bad.das").is_file(),
        "corrupt backup preserved when both invalid"
    );
    assert!(!dead_stage.exists(), "interrupted stage reclaimed");
    assert!(other_writer.join(marker).exists());
    drop(lock);
    assert_eq!(std::fs::read(finished.join("Complete.das")).unwrap(), valid_das);
    let preserved = std::fs::read_dir(&staging)
        .unwrap()
        .flatten()
        .find(|e| e.file_name().to_string_lossy().starts_with("preserved-"))
        .unwrap()
        .path();
    assert_eq!(
        std::fs::read(preserved.join("Slot_1/Bad.das")).unwrap(),
        b"GFF truncated"
    );
    assert!(
        live_stage.join("Active.das").is_file(),
        "current-PID staging dir preserved"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_slot_preserves_meta_story_inactive_placeable_inline_name_and_id_pools() {
    let dir = scratch("story-pools-name");
    let blank = paragon_formats::save::blank();

    // First save: an inactive area with a placeable carrying an inline display name, plus all 3 ID pools.
    let mut base_save = hero_save();
    base_save.id_pools = vec![(0, 100), (1, 200), (2, 300)];
    base_save.areas.push(SavedArea {
        tag: "inactive_area".into(),
        id: 10,
        whole: true,
        placeables: vec![SavedPlaceable {
            id: Some(50),
            template: Some("plc_chest".into()),
            tag: Some("chest_custom".into()),
            name_strref: None,
            name_text: Some("Ornate Relic Chest".into()),
            ..Default::default()
        }],
        ..Default::default()
    });
    let first_bytes = base_save.write_original(&blank).expect("first").bytes;

    // Resave over `first_bytes` with updated seconds_played and advanced ID pools 1 & 2.
    let mut resaved = crate::savegame::parse(&first_bytes).expect("parse first");
    resaved.seconds_played = 42;
    resaved.id_pools = vec![(0, 105), (1, 250), (2, 390)];
    let second_bytes = resaved.write_original(&first_bytes).expect("resave").bytes;
    let back = crate::savegame::parse(&second_bytes).expect("parse second");

    let area = back.area("inactive_area").expect("inactive area");
    assert_eq!(area.placeables[0].name_text.as_deref(), Some("Ornate Relic Chest"));
    assert_eq!(back.id_pools, vec![(0, 105), (1, 250), (2, 390)]);

    // Meta::write(None) preserves non-empty story text on newly written slots.
    let meta = Meta {
        area: "Ostagar".into(),
        character: "Warden".into(),
        story: "The Joining awaits at Ostagar.".into(),
        level: 3,
        ..Default::default()
    };
    let made = write_with(&dir, "StorySlot", meta, true, Some("TestHero")).expect("write_slot");
    let met_bytes = std::fs::read(made.folder.join("StorySlot.das.met")).expect("met");
    let met_back = crate::savegame::meta(&met_bytes).expect("parse met");
    assert_eq!(met_back.story, "The Joining awaits at Ostagar.");

    let _ = std::fs::remove_dir_all(&dir);
}

/// When a character's slot folder is empty, its number shall be free for the next
/// manual save in Paragon's own characters folder; where every folder counts (a collection Paragon only adds to, A34)
/// it stays taken. [`SaveLoadProxy::GatherSaves` 0x006D0A50 counts a folder only with a nonempty first `*.das`,
/// 0x006D0D1B, 0x006D0D25]
#[test]
fn audit_save_empty_slot_does_not_reserve_a_number() {
    let dir = scratch("empty_manual_slot");
    std::fs::create_dir_all(dir.join("Slot_1")).unwrap();
    std::fs::create_dir_all(dir.join("Slot_2")).unwrap();
    std::fs::write(dir.join("Slot_2").join("a.das"), b"").unwrap();
    assert_eq!(next_slot(&dir, false), "Slot_1");
    assert_eq!(next_slot(&dir, true), "Slot_3");
}

#[test]
fn an_empty_first_das_cannot_authorize_replacing_the_rest_of_a_slot() {
    let dir = scratch("empty-first-das");
    let saves = dir.join("TestHero/Saves");
    let original = saves.join("slot_1");
    std::fs::create_dir_all(&original).unwrap();
    std::fs::write(original.join("a.das"), []).unwrap();
    std::fs::write(original.join("b.das"), b"keep-me").unwrap();
    std::fs::create_dir_all(saves.join("Slot_2")).unwrap();
    let target = Target {
        characters: Some(&dir),
        hero_folder: Some("TestHero"),
        ..Target::default()
    };
    let made = write_slot(hero_save(), None, None, "New", &|_| false, Meta::default(), &target).unwrap();
    assert_eq!(made.slot, "Slot_2");
    assert_eq!(std::fs::read(original.join("b.das")).unwrap(), b"keep-me");
    let replacement = write_own(&dir, "Replacement").unwrap();
    assert_eq!(replacement.slot, "Slot_3");
    assert!(replacement.das.is_file());
    assert_eq!(std::fs::read(original.join("b.das")).unwrap(), b"keep-me");
    assert_eq!(std::fs::metadata(original.join("a.das")).unwrap().len(), 0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn overwrite_replaces_only_the_catalogued_save_and_its_sidecars() {
    let dir = scratch("shared-folder");
    let made = write_own(&dir, "Alpha").unwrap();
    let slot = &made.folder;
    let kept = ["Beta.das", "Beta.das.met", "Beta.das.cosave.json", "notes.txt"];
    for name in kept {
        std::fs::write(slot.join(name), name.as_bytes()).unwrap();
    }
    std::fs::write(slot.join("Alpha.das.cosave.json"), b"stale").unwrap();
    let replaced = write_own(&dir, "Zulu").unwrap();
    assert_eq!(replaced.das, made.das);
    assert_eq!(paragon_assets::save::slot_file(slot).unwrap(), replaced.das);
    let meta = std::fs::read(slot.join("Alpha.das.met")).unwrap();
    assert_eq!(crate::savegame::meta(&meta).unwrap().name, "Zulu");
    assert!(!slot.join("Alpha.das.cosave.json").exists());
    for name in kept {
        assert_eq!(std::fs::read(slot.join(name)).unwrap(), name.as_bytes());
    }
    let _ = std::fs::remove_dir_all(dir);
}
