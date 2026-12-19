//! The saves' requirements: a save written (`GameModeLoading::Worker`), the marks the holders read while it is, and
//! where each kind of save goes.

use super::*;
use crate::gui::mode_effects::LoadKind;
use crate::gui::panels::saves::{autosave_slot_of, free_manual_slot, slot_prefix};
use crate::save::ask::SaveAsked;
use crate::save::worker::SaveWorker;

/// A manual save of slot 1's worker, as the loading mode makes it when it takes the save (`AcceptData` 0x006C6D90).
fn worker() -> SaveWorker {
    SaveWorker::new(SaveAsked {
        kind: SaveKind::Manual,
        slot: 1,
        description: String::new(),
    })
}

/// A case of the save's wait: the frames' seconds, the frame the key frame arrives in, the frame written on.
struct Wait {
    case: &'static str,
    frames: &'static [f32],
    key_frame: Option<usize>,
    written: Option<usize>,
}

/// When the loading mode's save worker runs, it shall write the save at the frame whose sum of seconds since the mode's
/// start or the key frame passes 0.5, and never at a sum of 0.5 or under. [Worker 0x006C6520 step 1; the key-frame
/// timer 0x006CB330, zeroed at 0x006CB370]
#[test]
fn the_save_is_written_half_a_second_after_the_key_frame() {
    #[rustfmt::skip]
    let cases = [
        Wait { case: "no key frame: half a second from the start", frames: &[0.25, 0.25, 0.01], key_frame: None, written: Some(2) },
        Wait { case: "the frames add up below the wait", frames: &[0.125, 0.125, 0.125, 0.125, 0.125], key_frame: None, written: Some(4) },
        Wait { case: "exactly the wait is not past it", frames: &[0.25, 0.25], key_frame: None, written: None },
        Wait { case: "one long frame is past it at once", frames: &[0.75], key_frame: None, written: Some(0) },
        Wait { case: "later frames and a key frame cannot write twice", frames: &[1.0, 1.0, 0.0], key_frame: Some(2), written: Some(0) },
        Wait { case: "the key frame starts the wait again", frames: &[0.3, 0.1, 0.4, 0.1], key_frame: Some(1), written: Some(3) },
        Wait { case: "a sum already past the wait waits again from the key frame", frames: &[0.375, 0.25, 0.25, 0.125], key_frame: Some(1), written: Some(3) },
    ];
    for Wait {
        case,
        frames,
        key_frame,
        written,
    } in cases
    {
        let mut w = worker();
        let at: Vec<usize> = (0..frames.len())
            .filter(|&n| w.update(frames[n], key_frame == Some(n)))
            .collect();
        assert_eq!(
            at,
            written.into_iter().collect::<Vec<_>>(),
            "{case}: once, at that frame"
        );
    }
}

/// When the save is finished, the loading mode shall at the next update give the game back to the mode the save was
/// asked from, and never before. [Worker 0x006C6520 step 11; TakeRequest 0x00640C60]
#[test]
fn a_finished_save_hands_the_game_back_at_the_next_update() {
    let mut w = world();
    let asked = ask(&mut w, SaveKind::Quick, -1, 1).expect("begun");
    w.ask_save(asked);
    update(&mut w, 1.0);
    assert_eq!(w.interface().loading_kind, LoadKind::Save as i32);
    let written: Vec<bool> = [0.25, 0.25, 0.25]
        .iter()
        .map(|&s| w.save_worker_mut().expect("the worker").update(s, false))
        .collect();
    assert_eq!(written, [false, false, true]);
    update(&mut w, 2.0);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Loading,
        "nothing hands the game back before the finish"
    );
    assert!(!crate::gui::may_autosave(&w));
    w.finish_save();
    assert_eq!(w.interface().loading_kind, 1);
    assert!(crate::gui::may_autosave(&w));
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Loading,
        "finished; the next update leaves it"
    );
    update(&mut w, 3.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
}

/// When a save finishes, the controller shall take at its next update a request filed during the save before its base
/// mode, and leave its base request as the save found it. [Worker 0x006C6520 step 11: `SetLoadKind(1)` alone;
/// `TakeRequest` 0x00640C60 takes the queue's back, else the base request]
#[test]
fn a_saves_finish_files_nothing_and_a_request_made_meanwhile_comes_first() {
    let mut w = world();
    let base = (
        w.game_mode_controller().base_request_mode(),
        w.game_mode_controller().base_request_force(),
    );
    let asked = ask(&mut w, SaveKind::Manual, 1, 1).expect("begun");
    w.ask_save(asked);
    update(&mut w, 1.0);
    w.ask_gui_mode();
    w.finish_save();
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force()
        ),
        base,
        "the base request as it was"
    );
    update(&mut w, 2.0);
    assert_eq!(
        w.game_mode_controller().mode(),
        GameMode::Gui,
        "the request filed meanwhile"
    );
}

/// From the frame the loading mode takes a save until the save is finished, the game shall be paused, and unpaused at
/// the finish whoever paused it before. [Worker 0x006C6520: `SetPaused(1, 0)` in step 1, `SetPaused(0, 0)` in step 11]
#[test]
fn a_save_pauses_the_game_from_its_taking_to_its_finish() {
    let mut w = world();
    let asked = ask(&mut w, SaveKind::Manual, 1, 1).expect("begun");
    w.ask_save(asked);
    assert!(!w.paused(), "asked, not taken");
    update(&mut w, 1.0);
    assert!(w.paused(), "taken");
    update(&mut w, 2.0);
    assert!(w.paused(), "written over frames");
    w.finish_save();
    assert!(!w.paused(), "finished");
    let mut w = world();
    w.set_paused(true, false);
    let asked = ask(&mut w, SaveKind::Manual, 1, 1).expect("begun");
    w.ask_save(asked);
    update(&mut w, 1.0);
    w.finish_save();
    assert!(!w.paused(), "a pause the player had taken before the save");
}

/// After the loading mode takes a save until the save is finished, the loading mode shall mark a save as being written,
/// and never under a load of another kind. [GameModeLoadingState +0x70: SetLoadKind 0x006C63F0 sets 1; Begin 0x006C50B0
/// zeroes; Worker 0x006C6520]
#[test]
fn a_save_is_marked_being_written_from_its_taking_to_its_end() {
    let mut w = world();
    let asked = ask(&mut w, SaveKind::Manual, 1, 1).expect("begun");
    w.ask_save(asked);
    assert!(!w.save_marks().writing(), "asked, not taken");
    update(&mut w, 1.0);
    assert!(w.save_marks().writing() && !w.save_marks().loaded_from_save());
    w.finish_save();
    assert!(!w.save_marks().writing());
    let mut w = world_in(Setting::LoadUnderWay);
    assert!(!w.save_marks().writing(), "a saved game's load");
    w.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    update(&mut w, 1.0);
    assert!(!w.save_marks().writing(), "a transition");
}

/// After the loading mode takes a saved game's load until any later load begins, the loading mode shall mark the game
/// as loaded from a save. [GameModeLoadingState +0x68: AcceptData 0x006C6D90 copies the flag; Begin 0x006C50B0 zeroes]
#[test]
fn a_saved_games_load_is_marked_until_the_next_load_begins() {
    let mut w = world();
    w.hold_for_game_load(Vec::new(), crate::scripting::value::OBJECT_INVALID);
    w.ask_game_load();
    assert!(!w.save_marks().loaded_from_save(), "asked, not taken");
    update(&mut w, 1.0);
    assert!(w.save_marks().loaded_from_save());
    w.mark_loading_finished();
    update(&mut w, 2.0);
    assert!(
        w.save_marks().loaded_from_save(),
        "kept through the play after the load"
    );
    w.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    update(&mut w, 3.0);
    assert!(!w.save_marks().loaded_from_save(), "a transition's begin clears it");
}

/// A case of the autosave's slot: the autosaves taken (slot, age), the slot chosen.
struct Autosave {
    case: &'static str,
    taken: &'static [(u32, u32)],
    slot: u32,
}

/// When an autosave's slot is chosen, the save screen shall choose the lowest unused of slots 1 to 4, else the oldest
/// autosave's. [GatherSaves 0x006D0A50]
#[test]
fn an_autosave_goes_to_the_lowest_unused_slot_else_over_the_oldest() {
    #[rustfmt::skip]
    let cases = [
        Autosave { case: "the lowest unused", taken: &[(1, 5), (3, 2)], slot: 2 },
        Autosave { case: "all used: the oldest", taken: &[(1, 5), (2, 9), (3, 2), (4, 7)], slot: 3 },
    ];
    for Autosave { case, taken, slot } in cases {
        let age = |n: u32| taken.iter().find(|t| t.0 == n).map(|t| t.1);
        assert_eq!(autosave_slot_of(age), slot, "{case}");
    }
}

/// GatherSaves (0x006D0A50) searches manual slots 1 through 500 in ascending order.
#[test]
fn a_manual_save_of_no_slot_goes_to_the_lowest_unused() {
    assert_eq!(free_manual_slot([1, 2, 4]), 3);
    assert_eq!(free_manual_slot(1..500), 500);
}

/// A full list of 500 manual saves still opens the next slot, skipping one taken past it. Improvement over the exe
/// (A33): `GatherSaves` 0x006D0A50 stops at 0x1F5 (0x006D0AB3), so `RefreshSaves` 0x006D1160 leaves the open slot 0
/// and a 501st manual save cannot be made.
#[test]
fn a_full_manual_list_opens_the_slot_past_500() {
    assert_eq!(free_manual_slot(1..=500), 501);
    assert_eq!(free_manual_slot((1..=500).chain([501, 503])), 502);
}

/// A case of a kind's folder: its prefix, whether a picture is taken.
struct Folder {
    kind: SaveKind,
    prefix: &'static str,
    picture: bool,
}

/// When a save is written, the save screen shall name its folder by its kind's prefix, Slot_, AutoSave_, QuickSave_ or
/// PostCampaign_, and take a picture for every kind but post-campaign. [SaveGame 0x00642C70, 0x00643DD0; Worker
/// 0x006C6520 step 10, 0x006CB7A0]
#[test]
fn each_kind_of_save_has_its_folders_prefix_and_its_picture() {
    #[rustfmt::skip]
    let cases = [
        Folder { kind: SaveKind::Manual, prefix: "Slot_", picture: true },
        Folder { kind: SaveKind::Auto, prefix: "AutoSave_", picture: true },
        Folder { kind: SaveKind::Quick, prefix: "QuickSave_", picture: true },
        Folder { kind: SaveKind::PostCampaign, prefix: "PostCampaign_", picture: false },
    ];
    for Folder { kind, prefix, picture } in cases {
        assert_eq!(slot_prefix(kind.number()), prefix, "{kind:?}");
        assert_eq!(kind.takes_picture(), picture, "{kind:?}");
    }
}

/// The host reports a failed write to the player and must release the loading mode even on error.
#[test]
fn a_failed_save_unpauses_finishes_loading_records_outcome_and_alerts_the_player() {
    use crate::gui::FloatyRequest;
    use crate::save::worker::SaveOutcome;

    let mut w = world();
    let asked = ask(&mut w, SaveKind::Manual, 3, 1).expect("begun");
    w.ask_save(asked);
    update(&mut w, 1.0);
    assert!(w.paused());
    assert!(w.save_marks().writing());

    let outcome = SaveOutcome::Failed {
        slot: "Slot_3".into(),
        error: "permission denied".into(),
    };
    w.finish_save_with(outcome.clone());
    assert_eq!(w.interface().loading_kind, 0);
    assert!(crate::gui::may_autosave(&w));

    assert!(!w.paused(), "game unpaused after save failure");
    assert!(!w.save_marks().writing(), "writing mark cleared");
    assert!(w.interface().loading.is_finished(), "loading mode finished");
    assert_eq!(w.loading_mode().last_save(), Some(&outcome));

    let alerts = &w.interface().floaties;
    assert!(
        alerts.iter().any(|req| matches!(
            req,
            FloatyRequest::Status { text, .. } if text.contains("Slot_3") && text.contains("permission denied")
        )),
        "expected visible failure alert naming Slot_3, got {alerts:?}"
    );
    update(&mut w, 2.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Explore);
}

/// `AddInsManager::WriteToSave` (0x005F03D0) writes only enabled add-ins that either require no authorization or are
/// authorized, preserving order and all ten localized titles.
#[test]
fn write_add_ins_to_save_keeps_only_enabled_authorized_records_with_titles() {
    use crate::save::worker::write_add_ins_to_save;
    use paragon_formats::addins::AddInRecord;

    let make = |uid: &str, enabled: bool, requires_auth: bool, authorized: bool| {
        let mut titles: [String; 10] = Default::default();
        titles[0] = format!("{uid} EN");
        titles[1] = format!("{uid} FR");
        AddInRecord {
            uid: uid.into(),
            titles,
            enabled,
            requires_authorization: requires_auth,
            authorized,
            ..AddInRecord::default()
        }
    };
    let records = [
        make("free_enabled", true, false, false),
        make("disabled_free", false, false, false),
        make("auth_ok", true, true, true),
        make("auth_missing", true, true, false),
        make("disabled_auth", false, true, true),
    ];
    let saved = write_add_ins_to_save(&records);
    let uids: Vec<&str> = saved.iter().map(|a| a.uid.as_str()).collect();
    assert_eq!(uids, ["free_enabled", "auth_ok"]);
    assert_eq!(saved[0].names.len(), 10);
    assert_eq!(saved[0].names[0], "free_enabled EN");
    assert_eq!(saved[0].names[1], "free_enabled FR");
    assert_eq!(saved[1].names[0], "auth_ok EN");
}

/// `property_has_modifier` distinguishes simple properties (which omit `Modifier` so `SMPL` is written) from
/// attribute and depletable properties. A property's id is its row's index in properties.gda (`LoadDefinitions`
/// 0x007964F0 pushes them in the table's order), so the table here has a row for each id up to the last asked, each
/// row's id its index as the game's are.
#[test]
fn property_has_modifier_distinguishes_simple_from_attribute_and_depletable() {
    use crate::save::worker::property_has_modifier;
    use crate::world::properties::read_property_tables;

    /// The table's rows: ids 0 to 11, the last the simple property asked.
    const ROWS: i32 = 12;
    struct Tables;
    impl crate::world::game::Data for Tables {
        fn m2da_rows(&self, table: i32, _: &str) -> Option<i32> {
            (table == crate::tables::TABLE_PROPERTIES).then_some(ROWS)
        }
        fn m2da_row_id(&self, table: i32, index: i32, _: &str) -> Option<i32> {
            (table == crate::tables::TABLE_PROPERTIES && (0..ROWS).contains(&index)).then_some(index)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            (table == crate::tables::TABLE_PROPERTIES && column.eq_ignore_ascii_case("Type")).then(|| match row {
                1 => "ATTRIBUTE".into(),
                7 => "DEPLETABLE".into(),
                _ => "SIMPLE".into(),
            })
        }
    }

    let mut w = crate::world::World::default();
    read_property_tables(&mut w, &Tables);
    let hero = w.hero();
    assert!(property_has_modifier(&w, hero, 1), "ATTRIBUTE has a modifier");
    assert!(property_has_modifier(&w, hero, 7), "DEPLETABLE has a modifier");
    assert!(!property_has_modifier(&w, hero, 11), "SIMPLE omits Modifier");
    assert!(!property_has_modifier(&w, hero, 2000), "party-wide property is SIMPLE");
}
