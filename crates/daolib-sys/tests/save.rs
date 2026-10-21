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
