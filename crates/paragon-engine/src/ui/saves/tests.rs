use super::catalog::{hero_class_id, heroes_for_import, list_name};
use super::*;
use crate::conversation::dialogue::talks::Talks;
use paragon_core::game::abilities::gate::CURRENT_CLASS;
use paragon_core::gui::tree::{HeroEntry, SaveEntry};

/// The list's name as 0x006CF550 makes it: no word for a manual save, which shows its own name, else its area, else
/// the fallback; a kind's word would come before ` (<slot>) - ` (here the talk tables are empty, so none).
#[test]
fn list_names_as_the_proxy_makes_them() {
    let talks = Talks::default();
    assert_eq!(
        list_name(&talks, 0, 3, "Before the tower", "The Fade", "slot_3"),
        "Before the tower"
    );
    assert_eq!(list_name(&talks, 0, 3, "", "The Fade", "slot_3"), "The Fade");
    assert_eq!(list_name(&talks, 0, 3, "", "", "slot_3"), "slot_3");
    assert_eq!(list_name(&talks, 1, 2, "", "The Fade", "x"), "The Fade");
}

/// `HandleMessage_RefreshHeroesForImportMessage` 0x006D08A0 does no more than `RefreshHeroes(1)` (0x006D08A6) and
/// the one ImportEnabled call: the hero list is replaced, the hero chosen and the saves' list stay as they were.
#[test]
fn refresh_for_import_changes_nothing_but_the_hero_list_and_import() {
    let mut tree = paragon_core::gui::tree::Tree {
        chargen_import: true,
        ..Default::default()
    };
    tree.saves.mode = 2;
    tree.saves.hero = "Lyna".into();
    tree.saves.files.push(SaveEntry::default());
    tree.saves.heroes.push(HeroEntry {
        name: "Lyna".into(),
        ..Default::default()
    });
    let leliana = HeroEntry {
        name: "Leliana".into(),
        ..Default::default()
    };
    heroes_for_import(&mut tree, vec![leliana]);
    assert_eq!(
        tree.saves.heroes.iter().map(|h| h.name.as_str()).collect::<Vec<_>>(),
        ["Leliana"]
    );
    assert!(tree.chargen_import);
    assert_eq!(tree.saves.hero, "Lyna");
    assert_eq!(tree.saves.files.len(), 1);
    assert_eq!(tree.saves.mode, 2);
    heroes_for_import(&mut tree, Vec::new());
    assert!(tree.saves.heroes.is_empty());
    assert!(!tree.chargen_import);
    assert_eq!(tree.saves.hero, "Lyna");
    assert_eq!(tree.saves.files.len(), 1);
}

/// `RefreshSaves` 0x006D1160: New Save's class is the party hero's (`GetClass` 0x006D13AE into +0xA8) where the
/// hero creature is found (0x006D139F), else the 0 the entry is made with.
#[test]
fn refresh_saves_new_save_class_is_the_party_heros() {
    let mut tree = paragon_core::gui::tree::Tree {
        hero: 5,
        ..Default::default()
    };
    assert_eq!(hero_class_id(&tree), 0);
    let mut member = paragon_core::gui::views::Member {
        id: 5,
        ..Default::default()
    };
    member.attributes.insert(CURRENT_CLASS, (2.0, 2.0));
    tree.members.push(member);
    assert_eq!(hero_class_id(&tree), 2);
    tree.hero = 6;
    assert_eq!(hero_class_id(&tree), 0);
}

/// `GUIInventory::Close` zeroes the screen's tab (+0x1F4, 0x007318C1).
#[test]
fn closing_the_inventory_puts_its_tab_back_to_the_first() {
    let mut tree = paragon_core::gui::tree::Tree::default();
    let mut world = paragon_core::world::World::default();
    tree.category = 3;
    inventory_let_go(&mut tree, &mut world);
    assert_eq!(tree.category, 0);
}

/// `GUIInventory::Close` clears the `Container` token (`ClearObject` at 0x007318ED): the container shown is let go.
#[test]
fn closing_the_inventory_lets_its_container_go() {
    let mut tree = paragon_core::gui::tree::Tree::default();
    let mut world = paragon_core::world::World::default();
    let chest = world.add(
        paragon_core::world::state::object::ObjectType::Placeable,
        "chest",
        "chest",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    world.interface_mut().open_container = Some(chest);
    inventory_let_go(&mut tree, &mut world);
    assert_eq!(world.interface().open_container, None);
    assert!(world.get(chest).is_some(), "the container itself stays");
}

/// A save file in a folder of the test's own under the temp dir, made empty: written with `x` where `there`.
fn scratch(name: &str, there: bool) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("paragon-can-open-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("savegame.das");
    if there {
        std::fs::write(&file, b"x").unwrap();
    }
    (dir, file)
}

/// `CanOpenForRead` 0x006CB910: a file that is there opens for reading (the handle is not -1, 0x006CB931).
/// The handle is closed before the return (~FileAccess at 0x006CB93D): the file can be written over and deleted
/// after.
#[test]
fn a_file_that_is_there_can_be_opened_for_read_and_is_left_free() {
    let (dir, file) = scratch("there", true);
    assert!(can_open_for_read(&file));
    std::fs::write(&file, b"y").unwrap();
    std::fs::remove_file(&file).unwrap();
    assert!(!can_open_for_read(&file));
    let _ = std::fs::remove_dir_all(&dir);
}

/// OPEN_EXISTING (3): a path naming nothing fails, and nothing is made there. An empty path leaves the handle -1
/// (0x004C91DA): it fails.
#[test]
fn a_missing_file_or_an_empty_path_fails_and_nothing_is_created() {
    let (dir, file) = scratch("missing", false);
    assert!(!can_open_for_read(&file));
    assert!(!file.exists());
    assert!(!can_open_for_read(std::path::Path::new("")));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The read shares reading only (FILE_SHARE_READ, 0x004C926B): a file held open for writing elsewhere fails.
#[cfg(windows)]
#[test]
fn a_file_held_for_writing_fails() {
    let (dir, file) = scratch("held", true);
    let writer = std::fs::OpenOptions::new().write(true).open(&file).unwrap();
    assert!(!can_open_for_read(&file));
    drop(writer);
    assert!(can_open_for_read(&file));
    let _ = std::fs::remove_dir_all(&dir);
}
