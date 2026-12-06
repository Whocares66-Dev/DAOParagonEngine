//! The module: its id across a save, what it holds when made, and the events its load queues and runs.

use super::*;
use crate::world::area::{
    DEFAULT_CHAR_STAGE_NAME, DEFAULT_PARTY_PICKER_NAME, MODULE_GETCHARSTAGE, MODULE_LOAD, MODULE_START,
};

/// When a saved game's module is made, the module shall immediately take the save's campaign ObjectID as its id, which no
/// object made later is given; made with no save, it keeps the id the table gave it. [`CCModule::CCModule` 0x00604410: the
/// id set at 0x0060478C before `AddObject` at 0x0060477E; with no campaign struct 0x0060475A]
#[test]
fn a_saved_games_module_takes_the_saves_campaign_id() {
    let mut w = bare_world();
    let own = w.module();
    assert!(
        game_object(&w, own).is_some_and(|(_, kind)| kind == ObjectType::Module),
        "made with no save"
    );
    let probe = object(
        &mut w,
        crate::scripting::value::OBJECT_INVALID,
        ObjectType::Placeable,
        "probe",
        Vec3::ZERO,
    );
    let saved = probe + 1;
    w.restore_module_id(saved);
    assert_eq!(w.module(), saved);
    assert!(game_object(&w, saved).is_some_and(|(_, kind)| kind == ObjectType::Module));
    assert!(!exists(&w, own));
    for _ in 0..4 {
        let later = object(
            &mut w,
            crate::scripting::value::OBJECT_INVALID,
            ObjectType::Placeable,
            "later",
            Vec3::ZERO,
        );
        assert_ne!(later, saved);
    }
}

/// When the module is made, the module shall immediately hold no switched-off event, no listener, no stage area and a
/// tutorial control with no entries, off and waiting for nothing. [`CCModule::CCModule` 0x00604410: +0x178 at 0x006044D0,
/// +0x184, +0x388 at 0x0060479E, the tutorial control 0x00604873]
#[test]
fn the_module_is_made_empty() {
    let w = bare_world();
    let module = w.module();
    assert!(events_switched_off(&w, module).is_empty());
    assert!((0..64).all(|kind| listeners(&w, module, kind).is_empty()));
    assert_eq!(w.module_lists().stage_area, None);
    let tutorials = &w.interface().tutorials;
    assert!(tutorials.entries.is_empty() && !tutorials.enabled);
    assert_eq!((tutorials.waiting, tutorials.training_step()), (None, 0));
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
    let rows = [
        Load {
            name: "a new game",
            from_save: false,
            off: &[],
            queued: &[MODULE_LOAD, MODULE_START],
        },
        Load {
            name: "a saved game: no START",
            from_save: true,
            off: &[],
            queued: &[MODULE_LOAD],
        },
        Load {
            name: "START switched off",
            from_save: false,
            off: &[MODULE_START],
            queued: &[MODULE_LOAD],
        },
        Load {
            name: "both switched off",
            from_save: false,
            off: &[MODULE_LOAD, MODULE_START],
            queued: &[],
        },
        Load {
            name: "a saved game with LOAD off",
            from_save: true,
            off: &[MODULE_LOAD],
            queued: &[],
        },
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
/// +0x364 tested at 0x006057DF, the defaults 0x006057F3, 0x00605803; `Load::s_defaultCharStageName` 0x00C35E00,
/// `g_partyPickerName` 0x00C35E1C]
#[test]
fn an_empty_stage_area_takes_both_defaults() {
    struct Stage {
        given: (&'static str, &'static str),
        named: (&'static str, &'static str),
    }
    let rows = [
        Stage {
            given: ("", "my_table"),
            named: (DEFAULT_CHAR_STAGE_NAME, DEFAULT_PARTY_PICKER_NAME),
        },
        Stage {
            given: ("", ""),
            named: (DEFAULT_CHAR_STAGE_NAME, DEFAULT_PARTY_PICKER_NAME),
        },
        Stage {
            given: ("my_stage", "my_table"),
            named: ("my_stage", "my_table"),
        },
        Stage {
            given: ("my_stage", ""),
            named: ("my_stage", ""),
        },
    ];
    for row in rows {
        let (area, table) = stage_names(row.given);
        assert_eq!((area.as_str(), table.as_str()), row.named, "{:?}", row.given);
    }
}

/// Open item 12 (Paragon's side): when an area is shown, the module shall send its load events only with the first area
/// shown and not while the start menu holds the module unloaded. [the app's gate; `CCModule::Load` 0x00605430 sends them]
#[test]
fn open_12_the_module_events_are_sent_with_the_first_area_alone() {
    struct Shown {
        sent_before: bool,
        held: bool,
        due: bool,
    }
    let rows = [
        Shown {
            sent_before: false,
            held: false,
            due: true,
        },
        Shown {
            sent_before: true,
            held: false,
            due: false,
        },
        Shown {
            sent_before: false,
            held: true,
            due: false,
        },
    ];
    for row in rows {
        assert_eq!(
            crate::world::area::module_events_due(row.sent_before, row.held),
            row.due
        );
    }
}
