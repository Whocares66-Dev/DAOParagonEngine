//! A saved game of the original, read through core's typed reader (DAOLib #202) over one of the profile's saves:
//! PARAGON_TEST_SAVE names it (`<character>/<slot>`); skipped where it is not set or there is no such save.

use daolib_sys::save::{Meta, Save, find_save};

fn the_save() -> Option<std::path::PathBuf> {
    std::env::var("PARAGON_TEST_SAVE").ok().and_then(|n| find_save(&n))
}

#[test]
fn a_save_of_the_original_reads() {
    let Some(path) = the_save() else {
        return;
    };
    let save = Save::open(&path).expect("save");
    assert!(!save.campaign.entry_area.is_empty());
    assert!(
        save.area_tags
            .iter()
            .any(|t| t.eq_ignore_ascii_case(&save.campaign.entry_area))
    );
    let hero = &save.hero;
    assert_eq!(hero.template, "default_player");
    assert_eq!(hero.tag, "player");
    assert!(!hero.equipment.is_empty());
    assert!(!hero.stats.is_empty());
    assert!(!hero.morph.is_empty());
    assert!(!save.party.plots.is_empty());
    let area = save.area(&save.campaign.entry_area).expect("area");
    assert!(!area.creatures.is_empty());
    assert!(area.creatures.iter().all(|c| c.id != 0));
}

/// What core's reader gives beyond the first test: the hero's own name, the area looked up whatever its case, the
/// area map and the journal's map fields, and the stats of a creature that has them.
#[test]
fn the_typed_reader_gives_the_rest_of_the_save() {
    let Some(path) = the_save() else {
        return;
    };
    let save = Save::open(&path).expect("save");
    // The hero's name is the save's own text (the player typed it): core keeps the string reference only.
    assert!(save.hero.name.as_ref().is_some_and(|n| !n.is_empty()));
    assert!(save.hero.has_stats);
    assert!(
        save.hero.stats.iter().any(|s| s.current.is_some()),
        "a depletable's current value"
    );
    assert!(save.party.pool.iter().all(|m| m.id != 0));
    assert!(save.last_object_id > 0);
    assert!(save.next_effect_id > 0);
    let tag = save.campaign.entry_area.to_ascii_uppercase();
    let area = save.area(&tag).expect("an area is found whatever the case of its tag");
    assert!(area.id != u32::MAX && area.id != 0);
    // The kept areas all read, and the explored grid is in bytes where the save has one.
    let mut explored = 0;
    for t in &save.area_tags {
        if let Some(a) = save.area(t) {
            explored += usize::from(!a.explored.is_empty());
        }
    }
    assert!(explored > 0, "some area has a map");
}

/// What core's reader gives of the creatures' commands and tactics and of the game state (the clocks and the event
/// queue): the party's tactics have rows, a queued event is due on a day of the world timer, and the commands read with
/// their data.
#[test]
fn the_save_carries_commands_tactics_and_the_clock() {
    let Some(path) = the_save() else {
        return;
    };
    let save = Save::open(&path).expect("save");
    // The world timer is a day and the milliseconds into it; every save seen has a day well past 0.
    assert!(
        save.world_timer.0 > 0 && save.world_timer.1 >= 0,
        "{:?}",
        save.world_timer
    );
    assert!(save.seconds_played >= 0);
    for e in &save.events {
        assert!(e.day >= save.world_timer.0 - 1 && e.id != 0, "{e:?}");
    }
    let party: Vec<_> = std::iter::once(&save.hero).chain(&save.party.pool).collect();
    let with_tactics: Vec<_> = party.iter().filter_map(|c| c.tactics.as_ref()).collect();
    if save.party.pool.iter().any(|m| m.party_member) {
        assert!(!with_tactics.is_empty(), "a party member has a tactics table");
    }
    assert!(with_tactics.iter().all(|t| !t.entries.is_empty()));
    // A command is its type and its parameter block; the hero's wait of every save is 1000 ms or 2000 in one.
    let commands = party
        .iter()
        .flat_map(|c| c.current_command.iter().chain(&c.commands))
        .count();
    let area = save.area(&save.campaign.entry_area).expect("area");
    let of_area = area
        .creatures
        .iter()
        .flat_map(|c| c.current_command.iter().chain(&c.commands))
        .count()
        + area
            .placeables
            .iter()
            .flat_map(|p| p.current_command.iter().chain(&p.commands))
            .count();
    println!("{commands} commands in the party, {of_area} in the entry area");
    for c in party
        .iter()
        .flat_map(|c| c.current_command.iter().chain(&c.commands))
        .chain(
            area.creatures
                .iter()
                .flat_map(|c| c.current_command.iter().chain(&c.commands)),
        )
    {
        assert!(c.kind != 0, "{c:?}");
    }
}

#[test]
fn a_saves_metadata_reads() {
    let Some(path) = the_save() else {
        return;
    };
    let Ok(bytes) = std::fs::read(path.with_extension("das.met")) else {
        return;
    };
    let meta = Meta::parse(&bytes).expect("metadata");
    assert!(meta.level >= 1);
    assert!(!meta.character.is_empty());
}
