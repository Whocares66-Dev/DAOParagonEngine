//! The saves area's contract, asked at core's boundary: what a script, a player or a save can observe of a save and a load,
//! each property with the exe's addresses. Exact: every property here is an order, a slot, an id or a yes and no.

use crate::gui::GameMode;
use crate::math::Vec3;
use crate::save::ask::{SaveKind, ask_for_save, module_presave_event};
use crate::scripting::events::{EventData, Queued};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::World;
use crate::world::state::ai_master::{ReadEvent, ReadScriptEvent};
use crate::world::state::object::ObjectType;

/// script.ldf's event numbers the load raises.
const ENTER: i32 = 8;
const MODULE_START: i32 = 19;
const MODULE_LOAD: i32 = 20;
/// A saved queue record's id for a script event (`CAIEvent::ReadFromSave` 0x0079C0C0).
const SCRIPT_EVENT_RECORD: i32 = 10;

/// 1. A save asked while a game load or another save runs, or a manual or quick save while the mode's word on saving is off,
///    is not begun, so no PRESAVE runs; an autosave ignores the word, a post-campaign save the gate (0x006D1C60,
///    0x006CB740). A save begun over a base mode that does not allow saving, or with other requests waiting, is dropped by
///    the loading mode after its PRESAVE (0x006C6D90, 0x005D7FC0).
#[test]
fn a_save_is_refused_by_the_gate_and_the_modes_word_or_dropped_after_presave() {
    let saving = || {
        let mut w = World::default();
        w.begin_loading(crate::gui::mode_effects::LoadKind::Save as i32);
        w
    };
    let loading = || {
        let mut w = World::default();
        w.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
        w
    };
    let combat = || {
        let mut w = World::default();
        w.switch_mode_at_once(GameMode::Explore, true);
        w.switch_mode_at_once(GameMode::Combat, true);
        w
    };
    #[rustfmt::skip]
    let asks: [(&str, fn() -> World, SaveKind, bool); 7] = [
        ("a manual save while a save is written", saving, SaveKind::Manual, false),
        ("an autosave while a game loads", loading, SaveKind::Auto, false),
        ("a manual save in combat", combat, SaveKind::Manual, false),
        ("a quick save in combat", combat, SaveKind::Quick, false),
        ("an autosave in combat", combat, SaveKind::Auto, true),
        ("a post-campaign save while a save is written", saving, SaveKind::PostCampaign, true),
        ("a manual save in explore", World::default, SaveKind::Manual, true),
    ];
    for (case, world, kind, begun) in asks {
        let got = ask_for_save(&mut world(), kind.number(), -1, 1, String::new());
        assert_eq!(got.is_some(), begun, "{case}");
    }

    // Begun in explore, then combat asked before the loading mode takes it: the base mode allows no saving.
    let mut w = World::default();
    let asked = ask_for_save(&mut w, SaveKind::Auto.number(), -1, 1, String::new()).expect("begun");
    assert!(module_presave_event(&w).is_some(), "PRESAVE is raised at the ask");
    w.set_game_mode(GameMode::Combat, false);
    w.ask_save(asked);
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Combat, "dropped over combat");
    assert!(!w.save_asked() && w.save_worker_mut().is_none());
    assert!(!w.save_marks.writing());
}

/// 2. A save begins with the module's PRESAVE from the controlled creature, run before the loading mode is entered, so
///    what it changes is in the save (0x005D6C40 before the mode switch at 0x005D7FC0).
#[test]
fn presave_comes_from_the_controlled_creature_before_the_save_begins() {
    let mut w = World::default();
    let area = w.get(w.hero()).unwrap().area;
    let other = w.add(ObjectType::Creature, "a", "", area, Vec3::ZERO);
    assert!(crate::game::party::selection::set_selection(&mut w, other, false));
    let asked = ask_for_save(&mut w, SaveKind::Manual.number(), 2, 1, String::new()).expect("begun");
    let presave = module_presave_event(&w).expect("a controlled creature and a module");
    assert_eq!((presave.creator, presave.target), (other, w.module()));
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Explore,
        "PRESAVE runs before the mode"
    );
    w.ask_save(asked);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Explore,
        "asked, not taken in the call"
    );
    w.tick(1.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Loading);
    assert!(w.save_worker_mut().is_some());
}

/// 3. A save is written once, in the loading mode with the save marked as being written, after the key frame's wait; then
///    the game is handed back to the mode it was asked from (0x006C6520, the wait 0x006CB330).
#[test]
fn a_save_is_written_once_in_the_loading_mode_and_hands_the_game_back() {
    let mut w = World::default();
    w.switch_mode_at_once(GameMode::Explore, true);
    let asked = ask_for_save(&mut w, SaveKind::Quick.number(), -1, 1, String::new()).expect("begun");
    w.ask_save(asked);
    w.tick(1.0);
    assert!(w.save_worker_mut().is_some(), "taken");
    assert!(w.save_marks.writing());
    assert_eq!(
        w.interface.loading_kind,
        crate::gui::mode_effects::LoadKind::Save as i32
    );
    let frames = [0.25, 0.25, 0.25, 0.25];
    let written: Vec<bool> = frames
        .iter()
        .map(|&s| w.save_worker_mut().expect("the worker").update(s, false))
        .collect();
    assert_eq!(written, [false, false, true, false]);
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Loading,
        "nothing hands the game back before the write"
    );
    w.finish_save();
    assert_eq!(
        w.game_mode_controller.mode(),
        GameMode::Loading,
        "finished; the next update leaves it"
    );
    w.tick(2.0);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Explore);
    assert!(!w.save_marks.writing());
}

/// 4. An autosave goes to the lowest unused of slots 1 to 4, else over the oldest; a quick and a post-campaign save to slot
///    1 of their kind; a manual save of no slot to the lowest unused of 1 to 500; each kind's folder has its prefix
///    (0x006D0A50, 0x00642C70, 0x006D1C60).
#[test]
fn each_kind_of_save_goes_to_its_slot_and_folder() {
    use crate::gui::panels::saves::{autosave_slot_of, free_manual_slot, slot_prefix};
    let ages = |taken: &'static [(u32, u32)]| move |n: u32| taken.iter().find(|t| t.0 == n).map(|t| t.1);
    assert_eq!(autosave_slot_of(ages(&[(1, 5), (3, 2)])), 2, "the lowest unused");
    assert_eq!(
        autosave_slot_of(ages(&[(1, 5), (2, 9), (3, 2), (4, 7)])),
        3,
        "all used: the oldest"
    );
    assert_eq!(free_manual_slot([1, 2, 4]), 3);
    assert_eq!(free_manual_slot((1..=500).collect::<Vec<_>>()), 0, "every one taken");
    let mut w = World::default();
    for (kind, proxy_slot, slot) in [
        (SaveKind::Quick, 1, 1),
        (SaveKind::PostCampaign, 1, 1),
        (SaveKind::Auto, 3, 3),
    ] {
        let asked = ask_for_save(&mut w, kind.number(), -1, proxy_slot, String::new()).expect("begun");
        assert_eq!(asked.slot, slot, "{kind:?}");
    }
    let prefixes: Vec<_> = [
        SaveKind::Manual,
        SaveKind::Auto,
        SaveKind::Quick,
        SaveKind::PostCampaign,
    ]
    .into_iter()
    .map(|k| slot_prefix(k.number()))
    .collect();
    assert_eq!(prefixes, ["Slot_", "AutoSave_", "QuickSave_", "PostCampaign_"]);
    assert!(!SaveKind::PostCampaign.takes_picture() && SaveKind::Manual.takes_picture());
}

/// 5. The marks an object's writer and reader read: a save is being written from the loading mode's taking it until it
///    ends, and no other load writes under the mark; a saved game's load is marked from its taking until the next load of
///    any kind begins (0x00697EE0 on the save's step, 0x00698ED0 on the from-a-save mark, `Begin` 0x006C50B0).
#[test]
fn commands_are_written_only_by_a_save_and_read_only_by_a_saved_games_load() {
    let mut w = World::default();
    let asked = ask_for_save(&mut w, SaveKind::Manual.number(), 1, 1, String::new()).expect("begun");
    w.ask_save(asked);
    w.tick(1.0);
    assert!(w.save_marks.writing() && !w.save_marks.loaded_from_save());
    w.finish_save();
    assert!(!w.save_marks.writing());

    let mut w = World::default();
    w.hold_for_game_load(Vec::new(), OBJECT_INVALID);
    w.ask_game_load();
    w.tick(1.0);
    assert!(w.save_marks.loaded_from_save() && !w.save_marks.writing());
    w.mark_loading_finished();
    assert!(w.save_marks.loaded_from_save(), "kept through the play after the load");
    w.ask_area_transition("a", "w", OBJECT_INVALID);
    w.tick(2.0);
    assert!(!w.save_marks.loaded_from_save(), "a transition's begin clears it");
}

/// A world read from a save: an area with the hero in it, the save's script events (to, kind) due now and its selection
/// held, the loading mode taking the load.
fn loaded(saved: &[(u32, i32)], selected: impl FnOnce(&mut World, u32) -> u32) -> (World, u32) {
    let mut w = World::default();
    let module = w.module();
    let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
    crate::world::area::enter_area(&mut w, area);
    let (day, time) = w.world_timer();
    let events = saved
        .iter()
        .map(|&(target, kind)| ReadEvent {
            day,
            time,
            caller: target,
            target,
            id: SCRIPT_EVENT_RECORD,
            data: Some(ReadScriptEvent {
                event: EventData::new(kind),
                script: None,
            }),
        })
        .collect();
    let selected = selected(&mut w, area);
    w.hold_for_game_load(events, selected);
    w.truncate_queue(0);
    w.ask_game_load();
    w.update_game_mode(&mut crate::game_modes::game_mode_controller::NoHost);
    (w, area)
}

/// The area's ENTER as the placement queues it (`CCArea::AddObject` 0x0068BF90).
fn arrive(area: u32) -> impl FnOnce(&mut World) {
    move |w: &mut World| {
        let mut e = EventData::new(ENTER);
        e.target = area;
        e.creator = crate::game::party::selection::controlled(w);
        let at = w.now;
        w.queue_delayed(Queued {
            at,
            event: e,
            script: None,
        });
    }
}

/// 6. A saved game's load gives the scripts, from its first drain, MODULE_LOAD, the module's ENTER for the hero, the events
///    the save carried in the file's order, then the area's ENTER for the controlled creature; never MODULE_START
///    (0x00605430, 0x0069DA70, 0x0064AAD0 at step 0x12, 0x0068BF90 at step 0x15).
#[test]
fn a_saved_games_load_raises_module_load_the_heros_enter_the_saved_events_then_the_areas_enter() {
    let module = World::default().module();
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

/// A creature standing in `area` at `x`, alive and active.
fn standing(w: &mut World, area: u32, x: f32) -> u32 {
    let c = w.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, Vec3::new(x, 0.0, 0.0));
    w.put_in_area(c, area);
    w.set_dead_for_test(c, false);
    c
}

/// A sphere area of effect of radius 2 at the origin of `area`.
fn sphere(w: &mut World, area: u32) -> u32 {
    let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
    w.get_mut(aoe).unwrap().aoe = Some(crate::game::combat::aoe::AoeData {
        shape: b'S',
        radius: 2.0,
        ..Default::default()
    });
    aoe
}

fn region_events(w: &World, region: u32) -> Vec<i32> {
    w.pending_events()
        .into_iter()
        .filter(|(to, _)| *to == region)
        .map(|(_, q)| q.event.kind)
        .collect()
}

/// 7. A saved game's load puts the creatures standing in an area of effect into its list with no ENTER, so that their
///    leaving later raises EXIT (0x00698850 with the word set at 0x0068B36D, cleared at step 0x16 after the placement at
///    step 0x15; 0x007E5950 appends before it raises). A list left and come back to keeps the area's own creatures silent
///    the same way, but clears the word before the party is placed, so the party's arrival raises ENTER (0x006C8DFC).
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

    // A list swap: the area's own creature silent, the party's member standing in it heard once the word is cleared.
    let mut w = World::default();
    let module = w.module();
    let area = w.add(ObjectType::Area, "area", "area", module, Vec3::ZERO);
    let own = standing(&mut w, area, 1.0);
    let member = standing(&mut w, area, -1.0);
    crate::game::party::membership::set_follower_state(&mut w, member, crate::game::party::membership::ACTIVE);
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

/// 8. A saved game's load selects the saved creature once the party is placed, not before (`RestoreSelection` 0x00638560
///    after `PlaceParty` 0x006C73C0): the area's ENTER comes from whoever the joins left controlled.
#[test]
fn the_saved_selection_is_applied_after_the_party_is_placed() {
    let mut other = OBJECT_INVALID;
    let (mut w, area) = loaded(&[], |w, area| {
        other = standing(w, area, 5.0);
        crate::game::party::membership::set_follower_state(w, other, crate::game::party::membership::ACTIVE);
        other
    });
    let hero = w.hero();
    let mut controlled_at_arrival = OBJECT_INVALID;
    w.place_party_after_load(area, |w| {
        controlled_at_arrival = crate::game::party::selection::controlled(w);
    });
    assert_eq!(controlled_at_arrival, hero, "the placement sees the joins' selection");
    assert_eq!(
        crate::game::party::selection::controlled(&w),
        other,
        "then the saved one"
    );
}

/// 9. A load gives back the saved ids and numbers new objects on from the save's pools, new effects from the saved counter
///    (`WorldDatabase::ReadFromSave` 0x004D5D00, 0x40F2 at step 5).
#[test]
fn a_loaded_world_numbers_new_objects_and_effects_on_from_the_save() {
    let mut w = World::default();
    w.load_id_pool(0, 5000);
    let made = w.add(ObjectType::Creature, "new", "", OBJECT_INVALID, Vec3::ZERO);
    assert!(made > 5000, "{made:x}");
    crate::game::effects::restore_effect_counter(&mut w, 77);
    assert_eq!(w.effect_events.last_id, 76);
}

/// 10. A save whose file fails the header test loads nothing (0x00645650 through 0x005DA500); a hero that cannot be made
///     at step 0xB fails the load to the start menu with its text (0x006C5A60, code 0x23).
#[test]
fn a_bad_file_loads_nothing_and_a_failed_hero_ends_at_the_start_menu() {
    assert!(!crate::gui::panels::saves::has_pc_v40_header(b"GFF V3.2PC  "));
    let mut w = World::default();
    w.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
    let failure = w.fail_load(crate::gui::mode_effects::FAIL_CHARACTER);
    assert_eq!(failure.reason, Some("FAILED CHARACTER LOAD"));
    w.tick(w.now);
    assert_eq!(w.game_mode_controller.mode(), GameMode::Pregame);
}

/// 11. A loaded game's play time counts on from the saved value and its world clock answers the saved day and
///     millisecond (`CCPlayer::LoadFromSavegame` 0x0069DBB0, `EC::WorldTimer::Load` 0x00A36010).
#[test]
fn a_loaded_games_clocks_go_on_from_the_save() {
    let mut w = World::default();
    w.now = 30.0;
    w.set_clocks(12, 3_000, 4_000.0);
    assert_eq!(w.world_timer(), (12, 3_000));
    assert!((w.play_time() - 4_000.0).abs() < 1.0, "{}", w.play_time());
    w.now += 10.0;
    assert!((w.play_time() - 4_010.0).abs() < 1.0, "{}", w.play_time());
}
