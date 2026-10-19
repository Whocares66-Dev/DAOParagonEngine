//! A saved game of the original, read over one of the profile's saves: PARAGON_TEST_SAVE names it
//! (`<character>/<slot>`); skipped where it is not set or there is no such save.

use daolib_sys::save::{Save, find_save};

#[test]
fn a_save_of_the_original_reads() {
    let Some(path) = std::env::var("PARAGON_TEST_SAVE").ok().and_then(|n| find_save(&n)) else {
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
