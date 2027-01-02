use super::{HeroEntry, PartyHero, SaveEntry, SaveView};

#[path = "tests_book.rs"]
mod book;
#[path = "tests_drag.rs"]
mod drag;
#[path = "tests_hud.rs"]
mod hud;
#[path = "tests_items.rs"]
mod items;
#[path = "tests_movies.rs"]
mod movies;
#[path = "tests_party.rs"]
mod party;
#[path = "tests_save_import.rs"]
mod save_import;
#[path = "tests_save_metadata.rs"]
mod save_metadata;
#[path = "tests_save_modes.rs"]
mod save_modes;
#[path = "tests_save_selection.rs"]
mod save_selection;
#[path = "tests_text.rs"]
mod text;

/// The 11 attribute names `HeroInfo::HeroInfo` (0x006CCF30) registers, in its order (0x006CD187 to 0x006CD555).
const HERO_INFO_NAMES: [&str; 11] = [
    "Level",
    "Name",
    "Class",
    "ClassID",
    "Race",
    "Gender",
    "Background",
    "LastPlayed",
    "TimePlayed",
    "LastLocation",
    "Screenshot",
];

fn new_hero(folder: &str) -> HeroEntry {
    HeroEntry {
        folder: folder.into(),
        ..Default::default()
    }
}

/// A save and load screen as it stands open: the mode given, a hero chosen, two heroes and two saves listed, a free
/// slot named.
fn open_save_load(mode: i32) -> SaveView {
    SaveView {
        mode,
        hero: "Surana".into(),
        heroes: vec![new_hero("Surana"), new_hero("Tabris")],
        files: vec![SaveEntry::default(), SaveEntry::default()],
        open_slot: 3,
        import_item_issues: true,
        can_import_character: false,
        hero_name: None,
        save_name: String::new(),
    }
}

/// The party's hero kept in `folder`, its own name `name`.
fn party_named(folder: &str, name: &str) -> PartyHero {
    PartyHero {
        folder: folder.into(),
        name: name.into(),
    }
}

/// The party's hero kept in `folder`, named as its folder.
fn party(folder: &str) -> PartyHero {
    party_named(folder, folder)
}

/// A listed hero of `name` (HeroInfo +0x70) kept in `folder` (+0x98).
fn listed(name: &str, folder: &str) -> HeroEntry {
    HeroEntry {
        name: name.into(),
        folder: folder.into(),
        ..Default::default()
    }
}
