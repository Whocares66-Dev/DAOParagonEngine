//! The game modes' requirements: the loading mode (`GameModeLoading`): the routine of the load it took, the kinds its
//! state moves through, a load's failure, the transition's and the list swap's steps, and an arrival's area steps.

use super::*;
use crate::game_modes::game_mode_loading::{ArrivalPoint, LoadRoutine};
use crate::gui::load_slot::LOAD_FAILED_TEXT;
use crate::gui::mode_effects::{
    FAIL_BAD_SAVE, FAIL_CHARACTER, FAIL_LOAD_AREA, FAIL_NO_IFO, FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT, FAIL_VERSION,
    LOAD_KIND_NO_ARRIVAL, LoadKind,
};
use crate::save::ask::{SaveAsked, SaveKind};
use crate::scripting::events::{EventData, dispatch_budgeted};
use crate::world::area::{AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, SAVED_LOAD_STEP, area_load_steps};

/// The talk-table strings `FailLoad` (0x006C5A60) gives: a game's load (0x006C5AB5's entries for 2 and 8), a
/// transition (4, 5 and 7), the version and character codes (0x006C5B19).
const GAME_LOAD_FAILED: u32 = 0x609F6;
const TRANSITION_FAILED: u32 = 0x609F8;
const VERSION_FAILED: u32 = 0x609F7;
/// Fixture: a failure code `FailLoad`'s switch has no case for, and one past its table (the `JA` at 0x006C5AE3).
const NO_CASE: i32 = 0x13;
const PAST_THE_TABLE: i32 = 0x24;

/// A case of a load's failure: the kind of the load, the code, the string of the box.
struct Failure {
    kind: i32,
    code: i32,
    string: u32,
}

/// When a load fails, the loading mode shall immediately give the failure its code's string, else its kind's: a game's
/// load 0x609F6, a transition 0x609F8, a save and the area steps none. [GameModeLoading::FailLoad 0x006C5A60: the kind
/// at 0x006C5AA1, 0x006C5AB5; the code at 0x006C5AEC]
#[test]
fn a_failure_takes_its_codes_string_else_its_kinds() {
    #[rustfmt::skip]
    let cases = [
        Failure { kind: 2, code: FAIL_NO_IFO, string: GAME_LOAD_FAILED },
        Failure { kind: 8, code: FAIL_LOAD_AREA, string: GAME_LOAD_FAILED },
        Failure { kind: 4, code: FAIL_LOAD_AREA, string: TRANSITION_FAILED },
        Failure { kind: 5, code: FAIL_NO_IFO, string: TRANSITION_FAILED },
        Failure { kind: 7, code: FAIL_LOAD_AREA, string: TRANSITION_FAILED },
        Failure { kind: 3, code: FAIL_NO_IFO, string: 0 },
        Failure { kind: 6, code: FAIL_LOAD_AREA, string: 0 },
        Failure { kind: 2, code: FAIL_BAD_SAVE, string: LOAD_FAILED_TEXT as u32 },
        Failure { kind: 3, code: FAIL_BAD_SAVE, string: LOAD_FAILED_TEXT as u32 },
        Failure { kind: 7, code: FAIL_VERSION, string: VERSION_FAILED },
        Failure { kind: 3, code: FAIL_CHARACTER, string: VERSION_FAILED },
        Failure { kind: 7, code: NO_CASE, string: TRANSITION_FAILED },
        Failure { kind: 2, code: PAST_THE_TABLE, string: GAME_LOAD_FAILED },
    ];
    for Failure { kind, code, string } in cases {
        let mut w = loading(kind);
        assert_eq!(w.fail_load(code).string, string, "kind {kind} code {code:#x}");
    }
    assert_eq!(
        world().fail_load(FAIL_LOAD_AREA).string,
        0,
        "no load under way: no kind's string"
    );
}

/// When a load fails, the loading mode shall immediately keep its code as the load's error until the next load
/// begins. [FailLoad 0x006C5A60: MOV [EBP], EBX at 0x006C5B3D; GameModeLoadingState::Begin 0x006C50B0 at 0x006C50C3]
#[test]
fn a_failures_code_is_the_loads_error_until_the_next_load() {
    for code in [FAIL_NO_IFO, FAIL_BAD_SAVE, FAIL_CHARACTER, NO_CASE] {
        let mut w = loading(2);
        w.fail_load(code);
        assert_eq!(w.interface().loading_error, code, "{code:#x}");
        update(&mut w, 1.0);
        w.ask_game_load();
        update(&mut w, 2.0);
        assert_eq!(mode(&w), GameMode::Loading);
        assert_eq!(w.interface().loading_error, 0, "{code:#x}: the next load's begin");
    }
}

/// When a load fails, the loading mode shall immediately end the load and file the front end unforced with no scene,
/// the mode still Loading. [FailLoad 0x006C5A60: SetLoadKind(0) at 0x006C5B49, the scene -1 at 0x006C5BC0,
/// SetGameMode(8, 0, data) at 0x006C5BD5]
#[test]
fn a_failure_ends_the_load_and_files_the_front_end() {
    let mut w = loading(2);
    w.fail_load(FAIL_BAD_SAVE);
    assert!(w.interface().loading.is_finished());
    assert_eq!(w.interface().loading_kind, 0);
    assert_eq!(mode(&w), GameMode::Loading, "filed, not switched");
    assert_eq!(waiting(&w), [GameMode::Pregame]);
    assert!(!w.game_mode_controller().requests()[0].force);
    assert_eq!(
        w.pregame_asked().map(|d| d.scene),
        Some(-1),
        "the request carries the data"
    );
    assert_eq!(w.interface().popup_pending, None, "the box is the front end's to show");
}

/// When a load fails, the game mode controller shall at the next update enter the requests filed during the load,
/// oldest first, before the front end. [TakeRequest 0x00640C60; IsFinished 0x006C51E0; FailLoad 0x006C5A60]
#[test]
fn a_failure_lets_the_requests_filed_during_the_load_go_first() {
    let mut w = loading(2);
    w.set_game_mode(GameMode::Movie, false);
    update(&mut w, 1.0);
    assert_eq!(mode(&w), GameMode::Loading, "the load under way takes none");
    w.fail_load(FAIL_NO_IFO);
    update(&mut w, 2.0);
    assert_eq!(mode(&w), GameMode::Movie);
    assert_eq!(waiting(&w), [GameMode::Pregame]);
}

/// A case of a failure shown: the kind and code, whether the front end shows a box.
struct Shown {
    kind: i32,
    code: i32,
    boxed: bool,
}

/// A host whose talk table has the failure box's button label, and nothing else of its own.
struct Talking(crate::test_support::Strings);

impl FrameHost for Talking {
    fn data(&self) -> &dyn crate::world::game::Data {
        &self.0
    }
}

/// When the front end is entered after a failure, it shall immediately show the failure's box once; a failure with no
/// string shall show none. [GameModePregame::Enter 0x0064CB50: ShowPopup at 0x0064CCC4; FailLoad 0x006C5A60 at
/// 0x006C5B4F]
#[test]
fn the_front_end_shows_the_failures_box_once() {
    #[rustfmt::skip]
    let cases = [
        Shown { kind: 2, code: FAIL_BAD_SAVE, boxed: true },
        Shown { kind: 3, code: FAIL_NO_IFO, boxed: false },
    ];
    // The talk table has the box's button label, which ShowPopup tests (0x00606BEB).
    let mut host = Talking(crate::test_support::Strings::default().string(FAIL_POPUP_BUTTON as i32, "OK"));
    for Shown { kind, code, boxed } in cases {
        let mut w = loading(kind);
        w.fail_load(code);
        for now in [1.0, 2.0] {
            w.advance_clock(now);
            w.update_game_mode(&mut host);
            assert_eq!(mode(&w), GameMode::Pregame);
        }
        assert_eq!(w.interface().popup_pending.is_some(), boxed, "kind {kind}: once");
        assert_eq!(w.interface().pregame.popup, None, "handed to the GUI system");
    }
}

/// A host that unloads as the engine's does: the world made again (`UnloadModule` 0x005D6A50), counted.
struct Unloading(crate::test_support::Strings, u32);

impl FrameHost for Unloading {
    fn data(&self) -> &dyn crate::world::game::Data {
        &self.0
    }
    fn pregame_unload(&mut self, world: &mut World) {
        self.1 += 1;
        assert_eq!(world.input().modes.slot(crate::input::modes::Slot::GameMode), None);
        world.unload_module(World::default());
    }
}

#[test]
fn returning_from_the_pause_menu_keeps_title_bindings_across_unload() {
    use crate::input::bindings::{ActionKeys, Event, Mapper};
    use crate::input::tables::{Action, Trigger};

    let mut w = world();
    w.ask_and_take(GameMode::Gui, true);
    w.return_to_start_menu(false);
    let mut host = Unloading(Default::default(), 0);
    w.update_game_mode(&mut host);
    assert_eq!(host.1, 1);
    assert_eq!(mode(&w), GameMode::Pregame);

    assert!(w.band_pass_asked(), "common mode setup must survive unloading");
    let keys = ActionKeys::load(Vec::new(), None);
    let mapper = Mapper::build(&keys);
    let press = |action| {
        let event = Event {
            word: keys.get(action, 0),
            trigger: Trigger::Press,
        };
        mapper.collect_messages(event, &w.input().modes).collect::<Vec<_>>()
    };
    assert_eq!(press(Action::ToggleMainMenu), ["PopGUIScreenMessage"]);
    assert!(press(Action::ToggleInventory).is_empty());
}

#[test]
fn loading_a_save_does_not_enable_exploration_input_during_unload() {
    use crate::input::modes::Slot;
    let mut w = loading(LoadKind::Save as i32);
    w.unload_module(World::default());
    assert_eq!(mode(&w), GameMode::Loading);
    assert_eq!(w.input().modes.slot(Slot::GameMode), None);
}

/// When the front end is entered after a failure, it shall first unload the module and then show the failure's box over
/// the start menu, so the box survives the unload. [GameModePregame::Enter 0x0064CB50: UnloadModule at 0x0064CB9F,
/// then ShowPopup at 0x0064CCC4]
#[test]
fn the_front_end_unloads_before_it_shows_the_failures_box() {
    let mut host = Unloading(
        crate::test_support::Strings::default().string(FAIL_POPUP_BUTTON as i32, "OK"),
        0,
    );
    let mut w = loading(2);
    w.fail_load(FAIL_BAD_SAVE);
    w.advance_clock(1.0);
    w.update_game_mode(&mut host);
    assert_eq!(mode(&w), GameMode::Pregame);
    assert_eq!(host.1, 1, "the enter unloads once");
    assert!(w.interface().popup_pending.is_some(), "the box shown after the unload");
}

/// When a failure has a string, the loading mode shall immediately build its box: that text, no input field, one button
/// 0x4F76B that sends GUI.DialogBoxClosed. [FailLoad 0x006C5A60: 0x006C5B51 to 0x006C5BA4]
#[test]
fn a_failures_box_has_its_text_and_one_button() {
    let mut w = loading(2);
    w.fail_load(FAIL_CHARACTER);
    let popup = w
        .pregame_asked()
        .and_then(|d| d.popup.as_ref())
        .expect("a string: a box");
    assert_eq!(popup.message as u32, VERSION_FAILED);
    assert!(!popup.input);
    assert_eq!(popup.argument, None);
    let button = popup.notice.as_ref().expect("its one button");
    assert_eq!(
        (button.label as u32, button.callback.as_str()),
        (FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT)
    );
    assert_eq!((FAIL_POPUP_BUTTON, FAIL_POPUP_EVENT), (0x4F76B, "GUI.DialogBoxClosed"));
}

/// A case of the transition's routine: the error before, the area named, what reading the arrival does (none: the
/// routine skips `ReadArrivalPoint`), the failure's reason, the kind after, whether the load is finished.
struct Transition {
    case: &'static str,
    error: i32,
    area: &'static str,
    arrival: Option<fn(&mut World) -> bool>,
    failed: Option<&'static str>,
    kind: i32,
    finished: bool,
}

/// When the transition's routine runs, the loading mode shall immediately go on with the arrival's kind, end the load
/// with none found, fail a request naming no area, and do nothing after a failure.
/// [UpdateAreaTransition 0x006C7380: 0x006C738C, 0x006C7395, 0x006C73A7, 0x006C73A9..0x006C73B2]
#[test]
fn the_transitions_routine_reads_the_arrival_or_ends_the_load() {
    let transition = LoadKind::AreaTransition as i32;
    #[rustfmt::skip]
    let cases = [
        Transition { case: "an arrival that swaps the list", error: 0, area: "a", arrival: Some(|w| { w.set_load_kind(LoadKind::AreaListSwap as i32); true }), failed: None, kind: LoadKind::AreaListSwap as i32, finished: false },
        Transition { case: "an arrival with a light load", error: 0, area: "a", arrival: Some(|w| { w.set_load_kind(LoadKind::LightLoading as i32); true }), failed: None, kind: LoadKind::LightLoading as i32, finished: false },
        Transition { case: "no arrival found", error: 0, area: "a", arrival: Some(|_| false), failed: None, kind: LOAD_KIND_NO_ARRIVAL, finished: true },
        Transition { case: "no area named", error: 0, area: "", arrival: None, failed: Some("LOAD AREA FAILED"), kind: 0, finished: true },
        Transition { case: "failed already", error: FAIL_NO_IFO, area: "a", arrival: None, failed: None, kind: transition, finished: false },
        Transition { case: "failed already, no area", error: FAIL_NO_IFO, area: "", arrival: None, failed: None, kind: transition, finished: false },
    ];
    for Transition {
        case,
        error,
        area,
        arrival,
        failed,
        kind,
        finished,
    } in cases
    {
        let mut w = loading(transition);
        w.interface_mut().loading_error = error;
        let mut read = false;
        let failure = w.update_area_transition(area, |w| {
            read = true;
            arrival.is_some_and(|a| a(w))
        });
        assert_eq!(read, arrival.is_some(), "{case}: the arrival read");
        assert_eq!(failure.and_then(|f| f.reason), failed, "{case}");
        assert_eq!(w.interface().loading_kind, kind, "{case}");
        assert_eq!(w.interface().loading.is_finished(), finished, "{case}");
        assert_eq!(
            w.interface().loading_error,
            if failed.is_some() { FAIL_LOAD_AREA } else { error },
            "{case}"
        );
    }
}

/// A case of the list swap: paused before, whether a training is under way, paused once it ends.
struct Swap {
    paused_before: bool,
    training: bool,
    paused_after: bool,
}

/// When the area list swap ends, the loading mode shall immediately unpause the game it paused at its start, unless a
/// training refuses the unpause. [UpdateAreaListSwap 0x006C8800: SetPaused(1, 0) at 0x006C8B15, SetPaused(0, 0) at
/// 0x006C8E30; CClientExoApp::SetPaused 0x005D6780]
#[test]
fn the_list_swap_pauses_the_game_and_unpauses_it_at_its_end() {
    #[rustfmt::skip]
    let cases = [
        Swap { paused_before: false, training: false, paused_after: false },
        Swap { paused_before: true, training: false, paused_after: false },
        Swap { paused_before: false, training: true, paused_after: true },
    ];
    for Swap {
        paused_before,
        training,
        paused_after,
    } in cases
    {
        let mut w = loading(LoadKind::AreaListSwap as i32);
        assert!(w.set_paused(paused_before, false));
        if training {
            w.interface_mut().training_mode = 1;
        }
        w.update_area_list_swap_begin();
        assert!(w.paused(), "paused at the start");
        assert_eq!(
            w.update_area_list_swap_end(),
            paused_after,
            "the answer says the unpause was refused"
        );
        assert_eq!(
            w.paused(),
            paused_after,
            "paused before {paused_before}, training {training}"
        );
    }
}

/// When the area list swap ends, the loading mode shall leave its kind for the area steps to set to 6 and set no LOD
/// gate. [UpdateAreaListSwap 0x006C8800: 0x006C8E18..0x006C8E21, SetLoadKind(6) at 0x006C8E57]
#[test]
fn the_list_swap_ends_with_no_lod_gate_and_the_area_steps_next() {
    let mut w = loading(LoadKind::AreaListSwap as i32);
    w.update_area_list_swap_begin();
    w.update_area_list_swap_end();
    assert!(!w.should_update_lod(false), "no LOD gate");
    assert_eq!(w.interface().loading_kind, LoadKind::AreaListSwap as i32);
    assert!(w.begin_area_load_steps(), "kind 6: the fade begins");
    assert_eq!(w.interface().loading_kind, LoadKind::AreaLoadSteps as i32);
    assert_eq!(w.loading_routine(), Some(LoadRoutine::AreaLoadSteps));
}

/// A kind's case in `SetLoadKind` (0x006C63F0): whether it begins the load, ends it, begins the fade, and what it
/// leaves of the screen choice (asks the world map's, sets its own, or leaves it).
struct KindCase {
    kind: i32,
    begins: bool,
    ends: bool,
    fade: bool,
    world_map: Option<bool>,
}

#[rustfmt::skip]
const KINDS: [KindCase; 13] = [
    KindCase { kind: 0, begins: false, ends: true, fade: false, world_map: None },
    KindCase { kind: 1, begins: false, ends: true, fade: false, world_map: None },
    KindCase { kind: 2, begins: true, ends: false, fade: false, world_map: Some(false) },
    KindCase { kind: 3, begins: true, ends: false, fade: false, world_map: Some(false) },
    KindCase { kind: 4, begins: true, ends: false, fade: false, world_map: Some(true) },
    KindCase { kind: 5, begins: true, ends: false, fade: false, world_map: Some(true) },
    KindCase { kind: 6, begins: false, ends: false, fade: true, world_map: None },
    KindCase { kind: 7, begins: true, ends: false, fade: false, world_map: Some(true) },
    KindCase { kind: 8, begins: true, ends: false, fade: false, world_map: Some(false) },
    KindCase { kind: 9, begins: false, ends: false, fade: false, world_map: None },
    KindCase { kind: 10, begins: false, ends: false, fade: false, world_map: None },
    KindCase { kind: 12, begins: false, ends: false, fade: false, world_map: None },
    KindCase { kind: 100, begins: false, ends: false, fade: false, world_map: None },
];

/// When a load's kind is set, the loading mode shall immediately keep it and begin the load for 2 to 5, 7 and 8 (its
/// error cleared), end it for 0 and 1, and leave it as it was for any other. [SetLoadKind 0x006C63F0: 0x006C63F8,
/// Begin 0x006C50B0 at 0x006C6418..0x006C64DA, 0x006C64EB; the JA at 0x006C6405]
#[test]
fn setting_a_kind_keeps_it_and_begins_or_ends_the_load() {
    for KindCase { kind, begins, ends, .. } in KINDS {
        for under_way in [false, true] {
            let mut w = if under_way { loading(2) } else { world() };
            w.interface_mut().loading_error = FAIL_CHARACTER;
            w.set_load_kind(kind);
            assert_eq!(w.interface().loading_kind, kind);
            let finished = if ends {
                true
            } else if begins {
                false
            } else {
                !under_way
            };
            assert_eq!(
                w.interface().loading.is_finished(),
                finished,
                "kind {kind}, under way {under_way}"
            );
            let cleared = begins && !under_way;
            assert_eq!(
                w.interface().loading_error == 0,
                cleared,
                "kind {kind}, under way {under_way}: a begin under way keeps it"
            );
        }
    }
}

/// When a load's kind is set to 6, the loading mode shall immediately answer that the fade begins; no other kind
/// shall. [SetLoadKind 0x006C63F0: BeginFade at 0x006C64C4]
#[test]
fn only_the_area_steps_kind_begins_the_fade() {
    for KindCase { kind, fade, .. } in KINDS {
        assert_eq!(world().set_load_kind(kind), fade, "kind {kind}");
    }
}

/// When a load's kind is set, the loading mode shall immediately make the world map the screen for 4, 5 and 7 where
/// its scene is up and a journey under way then, set its own for 2, 3 and 8, and leave the choice for any other.
/// [SetLoadKind 0x006C63F0: UseWorldMapAsScreen 0x006C6060 at 0x006C647A, 0x006C64AC, 0x006C64CF; its tests at
/// 0x006C6077 and 0x006C6092]
#[test]
fn a_transitions_kinds_ask_the_world_map_as_the_loading_screen() {
    for KindCase { kind, world_map, .. } in KINDS {
        for before in [false, true] {
            for journey in [false, true] {
                let mut w = world();
                if journey {
                    w.interface_mut()
                        .gui_shown
                        .insert(crate::gui::full_screen::Screen::WorldMap.id());
                    w.world_map_start_travelling("", "", None);
                }
                w.interface_mut().loading_world_map_asked = before;
                w.set_load_kind(kind);
                assert_eq!(
                    w.interface().loading_world_map_asked,
                    world_map.map_or(before, |asks| asks && journey),
                    "kind {kind} from {before}, journey {journey}"
                );
            }
        }
    }
}

/// When the loading mode is entered, it shall immediately close the LOD gate until a load step opens it; every other
/// mode answers open. [GameModeLoading::ShouldUpdateLod 0x006C58E0: +0x14B; Enter at 0x006C5953; Worker 0x006C65C6,
/// UpdateLightLoading 0x006C8650, AreaLoadSteps 0x006C9199]
#[test]
fn the_loading_modes_enter_closes_the_lod_gate_until_a_step_opens_it() {
    let mut w = loading(LoadKind::AreaTransition as i32);
    assert!(!w.should_update_lod(false), "the enter closed it");
    w.set_loading_lod();
    assert!(w.should_update_lod(false), "a load step opened it");
    w.set_game_mode(GameMode::Explore, true);
    w.mark_loading_finished();
    update(&mut w, 1.0);
    assert_eq!(mode(&w), GameMode::Explore);
    assert!(w.should_update_lod(false), "another mode answers open");
    w.ask_game_load();
    update(&mut w, 2.0);
    assert!(!w.should_update_lod(false), "the next enter closes it again");
}

/// A case of a load taken: how it is asked, the routine the loading mode runs, whether it is marked a save's load.
struct Routine {
    case: &'static str,
    ask: fn(&mut World),
    routine: LoadRoutine,
    from_save: bool,
}

/// When the loading mode takes a load's request, it shall at the next update run that request's routine: a game's
/// load, a save's worker, a transition to its arrival. [GameModeLoading::Update 0x006C9680; AcceptData 0x006C6D90]
#[test]
fn the_loading_mode_runs_the_routine_of_the_load_it_took() {
    let arrival = || ArrivalPoint {
        area: "far".into(),
        waypoint: "wp".into(),
        caller: 7,
    };
    #[rustfmt::skip]
    let cases = [
        Routine { case: "a saved game's load", ask: |w| w.ask_game_load(), routine: LoadRoutine::GameLoad, from_save: true },
        Routine { case: "a save", ask: |w| w.ask_save(SaveAsked { kind: SaveKind::Manual, slot: 1, description: String::new() }), routine: LoadRoutine::Save, from_save: false },
        Routine { case: "an area transition", ask: |w| w.ask_area_transition("far", "wp", 7), routine: LoadRoutine::AreaTransition(arrival()), from_save: false },
    ];
    for Routine {
        case,
        ask,
        routine,
        from_save,
    } in cases
    {
        let mut w = world();
        ask(&mut w);
        assert_eq!(w.loading_routine(), None, "{case}: asked, not taken");
        update(&mut w, 1.0);
        assert_eq!(w.loading_routine(), Some(routine), "{case}");
        assert_eq!(w.save_marks().loaded_from_save(), from_save, "{case}");
    }
}

/// While a load's routine runs, the loading mode shall never deliver a queued event; at its area steps it shall.
/// [Update 0x00641F90: slot +0x48; AreaLoadSteps 0x006C8EF0: its drains at steps 4, 5 and 8]
#[test]
fn a_load_delivers_queued_events_only_at_its_area_steps() {
    let mut w = world();
    w.ask_game_load();
    update(&mut w, 1.0);
    let mut waiting_event = EventData::new(1001);
    waiting_event.target = w.module();
    w.add_event_now(waiting_event.target, waiting_event);
    dispatch_budgeted(&mut w, &mut NoScripts, &crate::game::NO_TABLES);
    assert!(w.has_queued(1001), "nothing drained before the area steps");
    w.begin_area_load_steps();
    dispatch_budgeted(&mut w, &mut NoScripts, &crate::game::NO_TABLES);
    assert!(!w.has_queued(1001), "the area steps drain");
}

/// When an area transition is asked during a conversation, the game mode controller shall enter the loading mode at
/// the update after the conversation ends, and never before. [ForScript_DoAreaTransition 0x00600A40, SetGameMode
/// 0x006414A0, TakeRequest 0x00640C60]
#[test]
fn a_load_asked_during_a_conversation_waits_for_its_end() {
    let mut w = world_in(GameMode::Dialog);
    w.ask_area_transition("far", "wp", 7);
    update(&mut w, 1.0);
    update(&mut w, 2.0);
    assert_eq!(mode(&w), GameMode::Dialog, "the conversation takes none");
    assert_eq!(w.loading_routine(), None);
    assert!(w.mark_dialogue_finished());
    update(&mut w, 3.0);
    assert_eq!(mode(&w), GameMode::Loading);
}

/// When New Game is chosen at the start menu, the game mode controller shall at the next update enter the loading mode
/// for a new game's load, with no from-a-save mark. [GuiFSCommand::LoadModule 0x0051B8D0, CClientExoApp::LoadModule
/// 0x005D95C0; UpdateGameLoad 0x006C76F0]
#[test]
fn a_new_game_is_a_load_of_the_module_with_no_save_mark() {
    let mut w = world_in(GameMode::Pregame);
    w.ask_new_game();
    assert_eq!(mode(&w), GameMode::Pregame, "asked, not switched");
    update(&mut w, 1.0);
    assert_eq!(mode(&w), GameMode::Loading);
    assert_eq!(w.interface().loading_kind, LoadKind::NewGame as i32);
    assert_eq!(w.loading_routine(), Some(LoadRoutine::GameLoad));
    assert!(!w.save_marks().loaded_from_save());
}

/// The script of an arrival's area: at each event it prints the event's type, the game mode, and whether `watched` is
/// an object yet.
struct AreaScript(Arc<Script>);

/// Fixture: the name of the area's script.
const AREA_SCRIPT: &str = "area";
/// Fixture: the template of the area's pool.
const POOL_TEMPLATE: &str = "wolf.utc";

impl AreaScript {
    fn watching(watched: u32) -> Self {
        use crate::scripting::commands::names::{
            GET_CURRENT_EVENT, GET_EVENT_TYPE, GET_GAME_MODE, INT_TO_STRING, IS_OBJECT_VALID, PRINT_STRING,
        };
        use crate::scripting::machine::Op;
        use crate::scripting::value::Value;
        let int = |i| Op::Const(Value::Int(i));
        let action = |command, args| Op::Action { command, args };
        let ops = vec![
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_TYPE, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            int(0),
            action(GET_GAME_MODE, 0),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            int(0),
            Op::Const(Value::Object(watched)),
            action(IS_OBJECT_VALID, 1),
            action(INT_TO_STRING, 1),
            action(PRINT_STRING, 2),
            Op::Retn,
        ];
        Self(Arc::new(Script::assemble(AREA_SCRIPT, ops)))
    }
}

impl Scripts for AreaScript {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == AREA_SCRIPT).then(|| self.0.clone())
    }
}

/// Game data with the pool's creature template and nothing else.
struct PoolTemplate;

impl crate::world::game::Data for PoolTemplate {
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == POOL_TEMPLATE).then(Default::default)
    }
}

/// A load of `kind` come to its area's steps: the loading mode entered, the hero controlled in the area, the area's
/// script named, what the load queued so far taken off.
fn arrival(kind: i32) -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    let hero = w.hero();
    assert!(crate::game::party::selection::set_selection_list(&mut w, &[hero], true));
    w.script_state_mut(area).unwrap().script = AREA_SCRIPT.into();
    w.begin_loading(kind);
    w.begin_area_load_steps();
    due_events(&mut w);
    (w, area)
}

/// When an area is arrived in, the loading mode shall give its script in this order: the area-load event with the
/// pool's creatures not made, then the post-load event with them made, both under Loading. [AreaLoadSteps 0x006C8EF0:
/// step 4 0x26 or 0x2A, step 5 CCArea::CreatePoolCreatures, step 8 0x27 or 0x2B]
#[test]
fn an_arrivals_area_sees_its_load_event_then_the_pools_creatures_then_its_post_load_event() {
    use crate::world::state::object::ObjectType;
    for (kind, saved) in [
        (LoadKind::AreaTransition as i32, false),
        (LoadKind::GameLoad as i32, true),
    ] {
        let (mut w, area) = arrival(kind);
        assert!(w.create_pool(area, POOL_TEMPLATE, 1));
        // The pool's creature takes the id after the last given (`WorldDatabase::TakeNextId` 0x004D5DC0).
        let last = w.add(ObjectType::Waypoint, "last", "", area, crate::math::Vec3::ZERO);
        let pooled = last + 1;
        area_load_steps(&mut w, saved, &mut crate::world::World::add_event_now);
        let done = crate::test_support::load_frames(&mut w, &mut AreaScript::watching(pooled), &PoolTemplate);
        assert_eq!(w.pool(area, POOL_TEMPLATE), Some(&[pooled][..]), "the pool's creature");
        let step = SAVED_LOAD_STEP * i32::from(saved);
        let loading = (GameMode::Loading as i32).to_string();
        let load = (AREALOAD_PRELOADEXIT + step).to_string();
        let post = (AREALOAD_POSTLOADEXIT + step).to_string();
        // The script prints numbers alone; the log's other lines are the engine's own (a template that names no items).
        let printed: Vec<String> = done
            .log
            .iter()
            .filter(|line| line.parse::<i32>().is_ok())
            .cloned()
            .collect();
        let exits: Vec<&[String]> = printed
            .chunks(3)
            .filter(|line| line[0] == load || line[0] == post)
            .collect();
        assert_eq!(
            exits,
            [
                &[load, loading.clone(), "0".to_owned()][..],
                &[post, loading, "1".to_owned()][..]
            ],
            "saved: {saved}, all the script printed: {:?}",
            done.log
        );
    }
}

/// After an arrival's post-load event, the game mode controller shall at the next update enter what was queued
/// meanwhile, else Explore, and never before. [AreaLoadSteps 0x006C8EF0: SetGameMode(0, 1, 0) at 0x006C8F91,
/// SetLoadKind(1) at 0x006C9357; TakeRequest 0x00640C60]
#[test]
fn after_the_post_load_event_the_next_update_enters_what_was_queued_else_explore() {
    for queued in [None, Some(GameMode::Movie)] {
        let (mut w, _) = arrival(LoadKind::AreaTransition as i32);
        area_load_steps(&mut w, false, &mut crate::world::World::add_event_now);
        if let Some(m) = queued {
            w.set_game_mode(m, false);
        }
        update(&mut w, 1.0);
        assert_eq!(mode(&w), GameMode::Loading, "not before the post-load event");
        crate::test_support::load_frames(&mut w, &mut NoScripts, &crate::game::NO_TABLES);
        update(&mut w, 2.0);
        assert_eq!(mode(&w), queued.unwrap_or(GameMode::Explore), "{queued:?}");
    }
}

/// During a plain new game's `LoadPhase::NewSave` (0x006C7F70), the loading mode shall become interruptible so a
/// request filed on the queue is taken on the next controller update, and `LoadPhase::AreaList` (0x006C7F9F) shall
/// clear it again; a saved game or a new game with a start arrival shall not become interruptible.
#[test]
fn new_save_phase_interruptible_flag_controls_stacked_request_taking() {
    use crate::gui::mode_effects::LoadPhase;

    // Plain new game: NewSave sets interruptible, allowing a stacked Movie request to interrupt Loading.
    let mut w = world_in(GameMode::Pregame);
    w.ask_new_game();
    update(&mut w, 1.0);
    assert_eq!(mode(&w), GameMode::Loading);
    assert!(!w.interface().loading.is_interruptible());

    w.update_game_load_phase(LoadPhase::NewSave, false);
    assert!(w.interface().loading.is_interruptible());
    w.set_game_mode(GameMode::Movie, false);
    update(&mut w, 2.0);
    assert_eq!(mode(&w), GameMode::Movie, "queued request interrupts NewSave");

    // AreaList clears interruptible before area loading so queued requests wait until load completes.
    let mut w = world_in(GameMode::Pregame);
    w.ask_new_game();
    update(&mut w, 1.0);
    w.update_game_load_phase(LoadPhase::NewSave, false);
    assert!(w.interface().loading.is_interruptible());
    w.update_game_load_phase(LoadPhase::AreaList, false);
    assert!(!w.interface().loading.is_interruptible());
    w.set_game_mode(GameMode::Movie, false);
    update(&mut w, 2.0);
    assert_eq!(mode(&w), GameMode::Loading, "AreaList blocks interruption");

    // Saved game and new game with start arrival: NewSave does not set interruptible.
    let mut saved = world();
    saved.ask_game_load();
    update(&mut saved, 1.0);
    assert!(saved.save_marks().loaded_from_save());
    saved.update_game_load_phase(LoadPhase::NewSave, false);
    assert!(!saved.interface().loading.is_interruptible());

    let mut with_start = world_in(GameMode::Pregame);
    with_start.ask_new_game();
    update(&mut with_start, 1.0);
    with_start.update_game_load_phase(LoadPhase::NewSave, true);
    assert!(!with_start.interface().loading.is_interruptible());
}
