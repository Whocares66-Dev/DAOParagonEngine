//! The module: its id across a save, what it holds when made, and the events its load queues and runs.

use super::*;

// script.ldf event ids used by CCModule::Load (0x00605430).
const MODULE_START: i32 = 19;
const MODULE_LOAD: i32 = 20;
const MODULE_GETCHARSTAGE: i32 = 63;

/// When a saved game's module is made, the module shall immediately take the save's campaign ObjectID as its id, which
/// no object made later is given; made with no save, it keeps the id the table gave it. [`CCModule::CCModule`
/// 0x00604410: the id set at 0x0060478C before `AddObject` at 0x0060477E; with no campaign struct 0x0060475A]
#[test]
fn a_saved_games_module_takes_the_saves_campaign_id() {
    for gap in [1, 5_000] {
        let mut w = bare_world();
        let own = w.module();
        assert_eq!(game_object(&w, own), Some((own, ObjectType::Module)));
        let saved = waypoint(&mut w, None) + gap;
        w.restore_module_id(saved);
        assert_eq!(w.module(), saved);
        assert_eq!(game_object(&w, saved), Some((saved, ObjectType::Module)));
        assert!(!exists(&w, own));
        assert_eq!(w.ids().last(), Some(&saved));
        for _ in 0..4 {
            assert_ne!(waypoint(&mut w, None), saved);
        }
        assert_ne!(waypoint(&mut w, Some(saved)), saved, "the saved id is held");
    }
}

/// When the module is made, the module shall immediately hold no switched-off event, no listener, no stage area and a
/// tutorial control with no entries, off and waiting for nothing. [`CCModule::CCModule` 0x00604410: +0x178 at
/// 0x006044D0, +0x184, +0x388 at 0x0060479E, the tutorial control 0x00604873]
#[test]
fn the_module_is_made_empty() {
    let w = bare_world();
    let module = w.module();
    assert!(events_switched_off(&w, module).is_empty());
    assert!((0..64).all(|kind| listeners(&w, module, kind).is_empty()));
    assert_eq!(w.module_lists().stage_area, None);
    let tutorials = &w.interface().tutorials;
    assert!(tutorials.entries.is_empty() && !tutorials.enabled);
    assert_eq!(
        (tutorials.waiting, tutorials.training_step()),
        (crate::gui::tutorials::Waiting::default(), 0)
    );
}

/// A row of the module's load: a saved game's or not, the events switched off on the module, and what is queued.
struct Load {
    name: &'static str,
    from_save: bool,
    off: &'static [i32],
    queued: &'static [i32],
}

/// When the module loads, the module shall immediately queue MODULE_LOAD and then, for a new game, MODULE_START, none
/// switched off, and answer GETCHARSTAGE to run at once. [`CCModule::Load` 0x00605430: 0x00605653, 0x0060574D, the
/// switched-off count 0x006055FE, the save's test 0x006056A4, `RunEventScripts` at 0x0060576E]
#[test]
fn the_modules_load_queues_load_then_start_and_runs_getcharstage_at_once() {
    #[rustfmt::skip]
    let rows = [
        Load { name: "a new game", from_save: false, off: &[], queued: &[MODULE_LOAD, MODULE_START] },
        Load { name: "a saved game: no START", from_save: true, off: &[], queued: &[MODULE_LOAD] },
        Load { name: "START switched off", from_save: false, off: &[MODULE_START], queued: &[MODULE_LOAD] },
        Load { name: "both switched off", from_save: false, off: &[MODULE_LOAD, MODULE_START], queued: &[] },
        Load { name: "a saved game with LOAD off", from_save: true, off: &[MODULE_LOAD], queued: &[] },
    ];
    for row in rows {
        let mut w = bare_world();
        let module = w.module();
        for &kind in row.off {
            switch_event(&mut w, module, kind, true);
        }
        let stage = module_loads(&mut w, row.from_save);
        // The queued two name no creator and no target of their own: the module is the queue entry's.
        let none = crate::scripting::value::OBJECT_INVALID;
        let want: Vec<(u32, i32, u32, u32)> = row.queued.iter().map(|&k| (module, k, none, none)).collect();
        assert_eq!(due_with_targets(&mut w), want, "{}", row.name);
        assert_eq!(
            (stage.kind, stage.creator, stage.target),
            (MODULE_GETCHARSTAGE, module, module),
            "{}",
            row.name
        );
    }
}

/// When the module's load finds its stage area name empty after GETCHARSTAGE, the module shall immediately give the
/// stage area and the party picker's table their defaults; a name given keeps both. [`CCModule::Load` 0x00605430:
/// +0x364 tested at 0x006057DF, the defaults 0x006057F3, 0x00605803; initializers of `s_defaultCharStageName`
/// 0x00AD1B10 and `g_partyPickerName` 0x00AD1B30]
#[test]
fn an_empty_stage_area_takes_both_defaults() {
    struct Stage {
        given: (&'static str, &'static str),
        named: (&'static str, &'static str),
    }
    #[rustfmt::skip]
    let rows = [
        Stage { given: ("", "my_table"), named: ("char_stage", "partypicker") },
        Stage { given: ("", ""), named: ("char_stage", "partypicker") },
        Stage { given: ("my_stage", "my_table"), named: ("my_stage", "my_table") },
        Stage { given: ("my_stage", ""), named: ("my_stage", "") },
    ];
    for row in rows {
        let (area, table) = stage_names(row.given);
        assert_eq!((area.as_str(), table.as_str()), row.named, "{:?}", row.given);
    }
}

/// The host's prepare_module_events (paragon-engine/world/level/area_contents.rs)
/// must defer while the menu holds the module and send CCModule::Load's events
/// (0x00605430) only once, even when several areas are shown.
#[test]
fn the_host_sends_module_events_once_after_the_menu_releases_the_module() {
    for (sent, held, due) in [
        (false, false, true),
        (true, false, false),
        (false, true, false),
        (true, true, false),
    ] {
        assert_eq!(
            crate::world::area::module_events_due(sent, held),
            due,
            "sent {sent}, held {held}"
        );
    }
}
