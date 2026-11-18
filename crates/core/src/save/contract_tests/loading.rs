//! The saves' requirements: a saved game's load (`GameModeLoading::UpdateGameLoad`, its steps as core makes them): the
//! events the scripts hear and their order, the regions a load fills in silence, the selection, the ids, the clocks,
//! and a load that fails.

use super::*;
use crate::game::party::membership::{ACTIVE, set_follower_state};
use crate::game::party::selection::controlled;

/// When a saved game is loaded, the loading mode shall give its first drain in this order: MODULE_LOAD, the module's
/// ENTER for the hero, the saved events as filed, the area's ENTER; never MODULE_START.
/// [CCModule::Load 0x00605430, RaiseEntryEvents 0x0069DA70, AIMaster::Load 0x0064AAD0 at step 0x12, AddObject
/// 0x0068BF90 at step 0x15]
#[test]
fn a_saved_games_load_raises_module_load_the_heros_enter_the_saved_events_then_the_areas_enter() {
    let module = world().module();
    let (mut w, area) = loaded(&[(module, 1001), (module, 1002)], |_, _| OBJECT_INVALID);
    assert_eq!(w.module(), module);
    let hero = w.hero();
    let saved = w.save_marks.loaded_from_save();
    let stage = crate::world::area::send_module_events(&mut w, saved);
    assert_eq!(
        stage.kind,
        crate::world::area::MODULE_GETCHARSTAGE,
        "GETCHARSTAGE is run at once, not queued"
    );
    assert!(crate::game::party::player::load_from_savegame(&mut w));
    assert_eq!(w.place_party_after_load(area, arrive(area)), 2);
    let heard: Vec<(u32, i32, u32)> = std::iter::from_fn(|| w.next_due_to())
        .map(|(to, q)| (to, q.event.kind, q.event.creator))
        .collect();
    assert_eq!(
        heard,
        [
            (module, MODULE_LOAD, module),
            (module, ENTER, hero),
            (module, 1001, OBJECT_INVALID),
            (module, 1002, OBJECT_INVALID),
            (area, ENTER, hero),
        ]
    );
    assert!(heard.iter().all(|e| e.1 != MODULE_START));
}

/// When a saved game's load places the party, the loading mode shall list each creature standing in an area effect
/// with no ENTER, so that its leaving later raises EXIT. (Lodged: combat's area effects.) [0x00698850 with the word set
/// at 0x0068B36D, cleared at step 0x16 (0x006C82BC) after the placement at step 0x15; 0x007E5950]
#[test]
fn a_load_lists_the_creatures_inside_a_region_in_silence_and_their_leaving_raises_exit() {
    let (mut w, area) = loaded(&[], |_, _| OBJECT_INVALID);
    let inside = standing(&mut w, area, 1.0);
    let aoe = sphere(&mut w, area);
    w.save_marks.area_built_from_tree(area);
    w.place_party_after_load(area, |_| {});
    assert!(
        region_events(&w, aoe).is_empty(),
        "no ENTER for a creature the load put inside"
    );
    assert!(
        w.get(inside).unwrap().creature.regions.contains(&aoe),
        "listed all the same"
    );
    assert!(
        !w.save_marks.built_from_tree(area),
        "the word cleared after the placement"
    );
    w.get_mut(inside).unwrap().position = Vec3::new(9.0, 0.0, 0.0);
    crate::game::combat::aoe::creatures_moved(&mut w);
    assert_eq!(region_events(&w, aoe), [crate::game::combat::aoe::EXIT]);
}

/// When a list left is come back to, the loading mode shall keep the area's own creatures in an area effect silent and
/// give ENTER for the party's members standing in it. (Lodged: combat's area effects.) [UpdateAreaListSwap: the word
/// cleared at 0x006C8DFC before the placement]
#[test]
fn a_list_come_back_to_keeps_its_own_creatures_silent_and_hears_the_partys_arrival() {
    let mut w = world();
    let module = w.module();
    let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
    let own = standing(&mut w, area, 1.0);
    let member = standing(&mut w, area, -1.0);
    set_follower_state(&mut w, member, ACTIVE);
    let aoe = sphere(&mut w, area);
    w.save_marks.area_built_from_tree(area);
    w.place_party_after_load(area, |_| {});
    assert!(w.get(own).unwrap().creature.regions.contains(&aoe) && region_events(&w, aoe).is_empty());
    crate::game::combat::aoe::creatures_moved(&mut w);
    let entered: Vec<u32> = w
        .pending_events()
        .into_iter()
        .filter(|(to, q)| *to == aoe && q.event.kind == crate::game::combat::aoe::ENTER)
        .map(|(_, q)| q.event.target)
        .collect();
    assert_eq!(entered, [member], "only the party's arrival is heard");
}

/// When a saved game's load places the party, the loading mode shall select the saved creature after the placement,
/// the area's ENTER coming from whoever the joins left controlled. (Lodged: the party.) [PlaceParty 0x006C73C0, then
/// CCParty::RestoreSelection 0x00638560]
#[test]
fn the_saved_selection_is_applied_after_the_party_is_placed() {
    let mut other = OBJECT_INVALID;
    let (mut w, area) = loaded(&[], |w, area| {
        other = standing(w, area, 5.0);
        set_follower_state(w, other, ACTIVE);
        other
    });
    let hero = w.hero();
    let mut at_arrival = OBJECT_INVALID;
    w.place_party_after_load(area, |w| at_arrival = controlled(w));
    assert_eq!(at_arrival, hero, "the placement sees the joins' selection");
    assert_eq!(controlled(&w), other, "then the saved one");
}

/// When a load reads the save's id pools and effect counter, the world database shall number new objects on from the
/// pools and new effects on from the counter. [WorldDatabase::ReadFromSave 0x004D5D00; the counter 0x40F2 at step 5]
#[test]
fn a_loaded_world_numbers_new_objects_and_effects_on_from_the_save() {
    let mut w = world();
    w.load_id_pool(0, 5000);
    let made = w.add(ObjectType::Creature, "new", "", OBJECT_INVALID, Vec3::ZERO);
    assert!(made > 5000, "{made:x}");
    crate::game::effects::restore_effect_counter(&mut w, 77);
    assert_eq!(w.effect_events.last_id, 76, "the next effect is 77");
}

/// If a save's file fails the GFF V4.0 PC header test, then the save proxy shall never begin its load. [SaveGame::Read
/// 0x00645650 through LoadGameFromSlot 0x005DA500]
#[test]
fn a_file_failing_the_header_test_loads_nothing() {
    use crate::gui::panels::saves::has_pc_v40_header;
    assert!(!has_pc_v40_header(b"GFF V3.2PC  "));
}

/// If the hero cannot be made at step 0xB, then the loading mode shall fail the load with FAILED CHARACTER LOAD and
/// the front end be entered at the next update. [FailLoad 0x006C5A60, code 0x23; UpdateGameLoad 0x006C76F0 step 0xB]
#[test]
fn a_hero_that_cannot_be_made_ends_the_load_at_the_start_menu() {
    let mut w = world_in(Setting::LoadUnderWay);
    let failure = w.fail_load(crate::gui::mode_effects::FAIL_CHARACTER);
    assert_eq!(failure.reason, Some("FAILED CHARACTER LOAD"));
    update(&mut w, 1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
}

/// When a loaded game's clocks are read, the player shall count the play time on from the saved value and the world
/// timer answer the saved day and millisecond, each within 1 s. [CCPlayer::LoadFromSavegame 0x0069DBB0;
/// EC::WorldTimer::Load 0x00A36010]
#[test]
fn a_loaded_games_clocks_go_on_from_the_save() {
    let mut w = world();
    w.now = 30.0;
    w.set_clocks(12, 3_000, 4_000.0);
    assert_eq!(w.world_timer(), (12, 3_000));
    assert!((w.play_time() - 4_000.0).abs() < 1.0, "{}", w.play_time());
    w.now += 10.0;
    assert!((w.play_time() - 4_010.0).abs() < 1.0, "{}", w.play_time());
}
