//! A party creature's portrait record, module history and folded ability headers through a load, a change in play and
//! a save, with no loaded game to keep them: every capture here is over no base save.

use super::{CreatureLoad, read_creature};
use crate::save::test_support::{captured, party_area, through_das};
use paragon_core::game_modes::chargen::gui_paperdoll::{PortraitRecord, set_portrait_background};
use paragon_core::scripting::delivery::functions;
use paragon_core::world::World;
use paragon_core::world::creature::minimized_headers::{
    MinimizedHeaders, handle_message_hide_ability_header_message, handle_message_show_ability_header_message,
};
use paragon_core::world::creature::module_history::ModuleHistory;
use paragon_formats::save::{SavedCreature, SavedPortrait};

/// Fixture: the portrait record character creation's sliders left, each float its own and none the constructor's.
const CHOSEN: PortraitRecord = PortraitRecord {
    pitch: 0.15,
    yaw: -0.25,
    distance: 0.62,
    move_h: -0.1,
    move_v: 0.2,
    background: 4.0,
    expression: 0.75,
};

/// Fixture: abi_base's ability types of a skill and of a talent, as the header messages carry them.
const SKILL: i32 = 3;
const TALENT: i32 = 1;

/// `record` as a save's struct holds it, all seven fields set.
fn saved(record: PortraitRecord) -> SavedPortrait {
    SavedPortrait {
        pitch: Some(record.pitch),
        yaw: Some(record.yaw),
        tint: Some(record.background),
        expression: Some(record.expression),
        distance: Some(record.distance),
        position_h: Some(record.move_h),
        position_v: Some(record.move_v),
    }
}

/// The fields of `c` these tests are about, on a record that has nothing else.
fn profile_of(c: &SavedCreature) -> SavedCreature {
    SavedCreature {
        portrait: c.portrait,
        minimized_skill_headers: c.minimized_skill_headers.clone(),
        minimized_talent_headers: c.minimized_talent_headers.clone(),
        has_quickbar: c.has_quickbar,
        module_names: c.module_names.clone(),
        module_overrides: c.module_overrides.clone(),
        ..Default::default()
    }
}

/// A new world whose hero has read `record`'s profile as `load` reads a creature.
fn reloaded(record: &SavedCreature, load: CreatureLoad) -> World {
    let (mut world, _) = party_area();
    let hero = world.hero();
    read_creature(&mut functions(&mut world), hero, &profile_of(record), load);
    world
}

fn history(names: &str, overrides: &str) -> ModuleHistory {
    ModuleHistory {
        names: names.into(),
        overrides: overrides.into(),
    }
}

/// When character creation gives a new game's hero its portrait record, the first save shall write all seven floats,
/// a load of that save shall give them back to the hero, and a backdrop changed in play shall be the one the next save
/// writes, with no loaded game held. [`SavePortraitSettingsToPlayerChar` 0x007FECF0 and `ApplySavedPortraitSettings`
/// 0x006ADA50 put the paper creature's record on the hero; `SaveToStruct` 0x006B2470 writes it (0x006B2AE1 to
/// 0x006B2C11); `LoadFromStruct` 0x006BE980 reads it (0x006BF0C6 to 0x006BF271); `SetPortraitBackground` 0x007FF450
/// writes the hero's backdrop]
#[test]
fn a_new_games_portrait_record_is_saved_loaded_changed_and_saved_again() {
    let (mut world, _) = party_area();
    let hero = world.hero();
    assert!(world.set_portrait_record(hero, CHOSEN));
    let first = through_das(&captured(&world));
    let record = first.hero.as_ref().expect("the hero's record");
    assert_eq!(record.portrait, Some(saved(CHOSEN)));

    let mut loaded = reloaded(record, CreatureLoad::SavedGame);
    assert_eq!(loaded.portrait_record(loaded.hero()), Some(CHOSEN));
    assert!(set_portrait_background(&mut loaded, 2.0));
    let changed = PortraitRecord {
        background: 2.0,
        ..CHOSEN
    };
    let second = through_das(&captured(&loaded));
    let record = second.hero.as_ref().expect("the hero's record");
    assert_eq!(record.portrait, Some(saved(changed)));

    let again = reloaded(record, CreatureLoad::SavedGame);
    assert_eq!(again.portrait_record(again.hero()), Some(changed));
}

/// When a hero is imported into a new campaign, its module history shall come with it, the campaign's first save
/// shall write that history with the campaign's module added, and an import of that save into a third campaign shall
/// carry both on, with no loaded game held. [`LoadQuickbars` 0x0062C3D0 reads 0x3FD3 and 0x3FD4 whatever the load is
/// for; `SaveQuickbars` 0x0062B1E0 writes `GetModuleListWithCurrent` 0x0062A3B0 and
/// `GetModuleOverrideListWithCurrent` 0x0062A560, which `WriteMetadata` 0x00648110 shows]
#[test]
fn an_imported_heros_module_history_grows_by_each_campaign_it_is_saved_in() {
    let origins = SavedCreature {
        has_quickbar: true,
        module_names: Some("single player;".into()),
        module_overrides: Some("SP;".into()),
        portrait: Some(saved(CHOSEN)),
        minimized_skill_headers: Some(vec![6]),
        minimized_talent_headers: Some(vec![9, 24]),
        ..Default::default()
    };
    let awakening = reloaded(&origins, CreatureLoad::HeroImport);
    let hero = awakening.hero();
    assert_eq!(awakening.module_history(hero), Some(&history("single player;", "SP;")));
    assert_eq!(awakening.portrait_record(hero), Some(CHOSEN));
    assert_eq!(
        awakening.minimized_headers(hero),
        Some(&MinimizedHeaders {
            skills: vec![6],
            talents: vec![9, 24],
        })
    );

    let mut save = captured(&awakening);
    let meta = crate::save::savewrite::metadata::prepare(&awakening, &mut save, Some(("DAO_PRC_EP_1", "E1")), None);
    assert_eq!(
        (meta.modules.as_str(), meta.module_overrides.as_str()),
        ("single player;DAO_PRC_EP_1;", "SP;E1;")
    );
    let written = through_das(&save);
    let record = written.hero.as_ref().expect("the hero's record");
    assert_eq!(record.module_names.as_deref(), Some("single player;DAO_PRC_EP_1;"));
    assert_eq!(record.module_overrides.as_deref(), Some("SP;E1;"));
    assert_eq!(record.portrait, Some(saved(CHOSEN)));

    let golems = reloaded(record, CreatureLoad::HeroImport);
    assert_eq!(
        golems.module_history(golems.hero()),
        Some(&history("single player;DAO_PRC_EP_1;", "SP;E1;"))
    );
    let mut save = captured(&golems);
    let meta = crate::save::savewrite::metadata::prepare(&golems, &mut save, Some(("DAO_PRC_GIB", "GIB")), None);
    assert_eq!(
        (meta.modules.as_str(), meta.module_overrides.as_str()),
        ("single player;DAO_PRC_EP_1;DAO_PRC_GIB;", "SP;E1;GIB;")
    );
    let record = save.hero.as_ref().expect("the hero's record");
    assert_eq!(
        record.module_names.as_deref(),
        Some("single player;DAO_PRC_EP_1;DAO_PRC_GIB;")
    );
}

/// When a save's folded ability headers are loaded and the player then folds one header and unfolds another, the next
/// save shall write the lists as they then stand, and a load of it shall give them back, with no loaded game held.
/// [`LoadFromStruct` 0x006BE980 reads 0x4057 and 0x4058 (0x006BF309 to 0x006BF462); the hide 0x006B75B0 and the show
/// 0x006B0980 change the creature's lists; `SaveToStruct` 0x006B2470 writes them (0x006B2C72 to 0x006B2E02)]
#[test]
fn folded_headers_are_loaded_changed_in_play_and_saved_as_they_stand() {
    let saved_lists = SavedCreature {
        minimized_skill_headers: Some(vec![6, 7]),
        minimized_talent_headers: Some(vec![9]),
        ..Default::default()
    };
    let mut world = reloaded(&saved_lists, CreatureLoad::SavedGame);
    let hero = world.hero();
    assert!(handle_message_hide_ability_header_message(&mut world, hero, 24, TALENT));
    assert!(handle_message_show_ability_header_message(&mut world, hero, 6, SKILL));
    let stand = MinimizedHeaders {
        skills: vec![7],
        talents: vec![9, 24],
    };
    assert_eq!(world.minimized_headers(hero), Some(&stand));

    let written = through_das(&captured(&world));
    let record = written.hero.as_ref().expect("the hero's record");
    assert_eq!(record.minimized_skill_headers, Some(stand.skills.clone()));
    assert_eq!(record.minimized_talent_headers, Some(stand.talents.clone()));

    let again = reloaded(record, CreatureLoad::SavedGame);
    assert_eq!(again.minimized_headers(again.hero()), Some(&stand));
}

/// A creature nothing gave a portrait record, a module history or a folded header shall save the constructor's
/// portrait and empty lists. [`PortraitProperties::PortraitProperties` 0x006A9F10; `SaveToStruct` 0x006B2470 writes
/// each under its `HasField` alone]
#[test]
fn a_creature_given_none_of_them_saves_the_constructed_portrait_and_empty_lists() {
    let (world, _) = party_area();
    let save = captured(&world);
    let record = save.hero.as_ref().expect("the hero's record");
    assert_eq!(record.portrait, Some(SavedPortrait::CONSTRUCTED));
    assert_eq!(record.module_names.as_deref(), Some(""));
    assert_eq!(record.module_overrides.as_deref(), Some(""));
    assert_eq!(record.minimized_skill_headers, Some(Vec::new()));
    assert_eq!(record.minimized_talent_headers, Some(Vec::new()));
}
