//! The game modes' requirements: the controller's requests, its take and its switch (`GameModeController::SetGameMode`
//! 0x006414A0, `TakeRequest` 0x00640C60, `SwitchMode` 0x00641D30, at the head of `Update` 0x00641F90).

use super::*;
use crate::gui::views::Hud;
use crate::gui::{ConversationRequest, ModeData, ModeRequest};
use crate::math::Vec3;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;
use crate::world::state::tests_support::{Conversations, ask_conversation};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

/// A conversation request whose file is `file`.
fn conversation(file: &str) -> ConversationRequest {
    ConversationRequest {
        owner: 7,
        other: OBJECT_INVALID,
        tag: "talker".to_owned(),
        file: file.to_owned(),
        forced: false,
    }
}

/// A case of a request asked or a fact reported: the mode the world starts in, what is done, the mode entered.
struct Asked {
    case: &'static str,
    start: GameMode,
    act: fn(&mut World),
    entered: GameMode,
}

/// When a mode is asked for, or the current mode reports it is finished, the game mode controller shall at the next
/// update enter the mode asked or the one the finished mode gives way to, and none in the call.
/// [SetGameMode 0x006414A0, Update 0x00641F90: SwitchMode 0x00641D30 at 0x00641F9A; IsFinished, slot +0x2C]
#[test]
fn a_mode_asked_for_or_given_way_to_is_entered_at_the_next_update() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Asked { case: "a base mode asked for", start: Explore, act: |w| w.set_game_mode(Combat, false), entered: Combat },
        Asked { case: "a queued mode asked for", start: Explore, act: |w| w.set_game_mode(PartyPicker, false), entered: PartyPicker },
        Asked { case: "a panel opened", start: Explore, act: |w| w.ask_gui_mode(), entered: Gui },
        Asked { case: "a saved game's load asked for", start: Explore, act: |w| w.ask_game_load(), entered: Loading },
        Asked { case: "a cut loaded", start: Explore, act: |w| w.load_cutscene("cut".into(), Vec::new()), entered: Cutscene },
        Asked { case: "a movie asked for", start: Explore, act: |w| w.play_movie(""), entered: Movie },
        Asked { case: "a conversation asked for", start: Explore, act: ask_conversation, entered: Dialog },
        Asked { case: "the last panel closed", start: Gui, act: |w| assert!(w.finish_gui_mode()), entered: Explore },
        Asked { case: "a cut's player done", start: Cutscene, act: |w| assert!(w.mark_cutscene_finished()), entered: Explore },
        Asked { case: "a movie finished", start: Movie, act: |w| w.finish_movie(), entered: Explore },
        Asked { case: "a conversation over", start: Dialog, act: |w| assert!(w.mark_dialogue_finished()), entered: Explore },
        Asked { case: "the picker's closing done", start: PartyPicker, act: |w| w.finish_party_picker(), entered: Explore },
        Asked { case: "character creation done", start: CharGen, act: |w| assert!(w.finish_chargen(true)), entered: Explore },
    ];
    for Asked {
        case,
        start,
        act,
        entered,
    } in cases
    {
        let mut w = world_in(start);
        let trace = timeline(&mut w, act, 1);
        trace.at_next_update(&Shown::Mode(entered));
        let told = Shown::Changed(entered as i32, start as i32);
        trace.at_next_update(&told);
        assert_eq!(trace.count(&told), 1, "{case}");
    }
}

/// When a load's end is reported, the loading mode shall be left at the next update for its forced base request,
/// Explore. [GameModeLoading::AreaLoadSteps 0x006C8EF0: SetGameMode(0, 1, 0) at 0x006C8F91; IsFinished 0x006C51E0]
#[test]
fn a_load_over_gives_way_to_explore_at_the_next_update() {
    let mut w = world_in(GameMode::Loading);
    w.set_game_mode(GameMode::Explore, true);
    let trace = timeline(&mut w, crate::world::World::mark_loading_finished, 1);
    trace.at_next_update(&Shown::Mode(GameMode::Explore));
}

/// When several requests wait under a mode that gives way, the game mode controller shall enter one an update: the
/// oldest at the next update and the one behind it at the update after.
/// [Update 0x00641F90: one SwitchMode 0x00641D30 a frame; TakeRequest 0x00640C60 pops the oldest at 0x00640D0F]
#[test]
fn one_switch_an_update_the_oldest_request_first() {
    let mut w = world();
    let trace = timeline(
        &mut w,
        |w| {
            w.set_game_mode(GameMode::Movie, false);
            w.set_game_mode(GameMode::PartyPicker, false);
        },
        2,
    );
    trace.at_next_update(&Shown::Mode(GameMode::Movie));
    trace.within_updates(2, 2, &Shown::Mode(GameMode::PartyPicker));
}

/// When a base mode that disables saving is asked for, the game mode controller shall immediately turn the saving flag
/// off, the mode not yet changed. [SetGameMode 0x006414A0: SaveLoadProxy +0x58 := 0 at 0x006416B6]
#[test]
fn a_no_saving_base_mode_asked_for_turns_saving_off_in_the_call() {
    for asked in [GameMode::Combat, GameMode::Dead] {
        let mut w = world();
        w.interface_mut().saving_flag = true;
        w.set_game_mode(asked, false);
        assert_eq!(mode(&w), GameMode::Explore, "{asked:?}");
        assert!(!w.interface().saving_flag, "{asked:?}");
    }
}

/// When the controller switches modes, it shall immediately give the module event 60 created by the module, its object
/// the module and its ints the mode entered and the mode left. [SwitchMode 0x00641D30: 0x00641F19..0x00641F72]
#[test]
fn a_switch_gives_the_module_event_60_with_the_mode_entered_and_left() {
    let mut w = world();
    w.set_game_mode(GameMode::Movie, false);
    update(&mut w, 1.0);
    let module = w.module();
    let (to, q) = w.next_given_to().expect("event 60");
    assert_eq!((to, q.event.kind), (module, GAMEMODE_CHANGE));
    assert_eq!((q.event.target, q.event.creator), (OBJECT_INVALID, module));
    assert_eq!(q.event.data.objects(), [module]);
    assert_eq!(q.event.data.ints(), [10, 0]); // script.ldf GM_MOVIE, GM_EXPLORE
}

/// When the controller switches modes, it shall immediately record the mode left as the previous mode.
/// [SwitchMode 0x00641D30: +0x88 at 0x00641DA4]
#[test]
fn a_switch_records_the_mode_left() {
    let mut w = world();
    w.set_game_mode(GameMode::Dead, false);
    update(&mut w, 1.0);
    assert_eq!(w.game_mode_controller().previous_mode(), GameMode::Explore);
    update(&mut w, 2.0);
    assert_eq!(
        w.game_mode_controller().previous_mode(),
        GameMode::Explore,
        "an update with no switch records none"
    );
}

/// If there is no module, then the controller shall make the switch and never give event 60.
/// [SwitchMode 0x00641D30: GetModule 0 at 0x00641EE7]
#[test]
fn with_no_module_the_switch_is_made_and_no_event_given() {
    let mut w = world();
    w.ecs_mut().resource_mut::<crate::world::ActiveModule>().0 = OBJECT_INVALID;
    let trace = timeline(&mut w, |w| w.set_game_mode(GameMode::Dead, false), 1);
    trace.at_next_update(&Shown::Mode(GameMode::Dead));
    trace.never(&Shown::Changed(GameMode::Dead as i32, GameMode::Explore as i32));
}

/// When queued and base requests wait, the controller shall enter them in this order: the queued ones oldest first,
/// each when the mode before it is finished, then the last base request asked. [SetGameMode 0x006414A0, TakeRequest
/// 0x00640C60]
#[test]
fn queued_requests_come_in_order_then_the_last_base_request() {
    use GameMode::*;
    let mut w = world();
    w.set_game_mode(Combat, false);
    w.set_game_mode(Dead, false);
    w.play_movie("");
    w.set_game_mode(PartyPicker, false);
    let finish: [fn(&mut World); 4] = [|_| {}, World::finish_movie, |_| {}, World::finish_party_picker];
    let mut entered = Vec::new();
    for (n, finish) in finish.into_iter().enumerate() {
        finish(&mut w);
        update(&mut w, n as f64 + 1.0);
        entered.push(mode(&w));
    }
    assert_eq!(entered, [Movie, PartyPicker, PartyPicker, Dead]);
    assert_eq!(
        w.game_mode_controller().previous_mode(),
        PartyPicker,
        "combat was never entered"
    );
}

/// A case of a request for the current mode: the mode current, the requests filed in order (mode, forced), what is
/// reported finished, the mode after the next update, whether a switch was made.
struct Same {
    case: &'static str,
    start: GameMode,
    filed: &'static [(GameMode, bool)],
    finish: fn(&mut World),
    after: GameMode,
    switched: bool,
}

/// When the take meets an unforced request for the current mode, the controller shall drop it and go on to the next
/// queued one, or from the base request make no switch; a forced one shall be entered again.
/// [TakeRequest 0x00640C60: the drop at 0x00640D45, the forced test at 0x00640D3E, the end at 0x00640D86]
#[test]
fn a_request_for_the_current_mode_is_dropped_unless_forced() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Same { case: "from the queue, the next is taken", start: PartyPicker, filed: &[(PartyPicker, false), (Movie, false)], finish: World::finish_party_picker, after: Movie, switched: true },
        Same { case: "from the base request, no switch", start: Explore, filed: &[(Explore, false)], finish: |_| {}, after: Explore, switched: false },
        Same { case: "forced, entered again", start: Explore, filed: &[(Explore, true)], finish: |_| {}, after: Explore, switched: true },
        Same { case: "the only one under a finished conversation: the base request", start: Dialog, filed: &[(Dialog, false)], finish: |w| assert!(w.mark_dialogue_finished()), after: Explore, switched: true },
    ];
    for Same {
        case,
        start,
        filed,
        finish,
        after,
        switched,
    } in cases
    {
        let mut w = world_in(start);
        for &(m, force) in filed {
            w.set_game_mode(m, force);
        }
        finish(&mut w);
        update(&mut w, 1.0);
        assert_eq!(mode(&w), after, "{case}");
        assert!(w.game_mode_controller().requests().is_empty(), "{case}: dropped");
        assert_eq!(mode_changes(&due_events(&mut w)).len(), usize::from(switched), "{case}");
    }
}

/// A case of an interruptible mode: what is asked under it, the mode after the next update, the base request then.
struct Under {
    case: &'static str,
    start: GameMode,
    ask: fn(&mut World),
    after: GameMode,
    base: GameMode,
}

/// While the front end or an unfinished panel is current, the controller shall take a queued request at the next update
/// and never the base request. [TakeRequest 0x00640C60: the gate at 0x00640C80..0x00640CC1; IsInterruptible slot +0x30]
#[test]
fn under_an_interruptible_mode_a_queued_request_is_taken_and_a_base_request_waits() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Under { case: "the front end: a base request waits", start: Pregame, ask: |w| w.set_game_mode(Combat, false), after: Pregame, base: Combat },
        Under { case: "the front end: a queued request is taken", start: Pregame, ask: |w| w.set_game_mode(Movie, false), after: Movie, base: Explore },
        Under { case: "a panel: its own request dropped, no fall to the base", start: Gui, ask: |w| w.set_game_mode(Gui, false), after: Gui, base: Explore },
        Under { case: "a panel: a base request waits", start: Gui, ask: |w| w.set_game_mode(Combat, false), after: Gui, base: Combat },
    ];
    for Under {
        case,
        start,
        ask,
        after,
        base,
    } in cases
    {
        let mut w = world_in(start);
        ask(&mut w);
        update(&mut w, 1.0);
        assert_eq!(mode(&w), after, "{case}");
        assert_eq!(w.game_mode_controller().base_request_mode(), base, "{case}");
    }
}

/// If a conversation offered under an unfinished panel is refused, then the controller shall keep the panel and never
/// take the base request for it. [TakeRequest 0x00640C60: 0x00640DEC to 0x00640C70, 0x00640CC1]
#[test]
fn a_refused_conversation_under_a_panel_leaves_the_panel() {
    let mut w = world_in(GameMode::Gui);
    w.game_mode_controller_mut().insert_request(ModeRequest {
        mode: GameMode::Dialog,
        force: true,
        data: Some(ModeData::Conversation(conversation("talk"))),
    });
    let mut host = Conversations {
        refuse: vec!["talk"],
        ..Default::default()
    };
    w.update_game_mode(&mut host);
    assert_eq!(host.offered, ["talk"]);
    assert_eq!(mode(&w), GameMode::Gui);
    assert_eq!(w.game_mode_controller().base_request_mode(), GameMode::Explore);
}

/// While a conversation, a cut, a movie, the party picker or a saved game's load is not finished, the controller shall
/// never take a request. [TakeRequest 0x00640C60; IsFinished: 0x00561A60, 0x006922D0, 0x006DC3A0, 0x0076AAB0,
/// 0x006C51E0]
#[test]
fn an_unfinished_holding_mode_takes_no_request() {
    for start in [
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Movie,
        GameMode::PartyPicker,
        GameMode::Loading,
    ] {
        let mut w = world_in(start);
        let trace = timeline(
            &mut w,
            |w| {
                w.set_game_mode(GameMode::Gui, false);
                w.set_game_mode(GameMode::Combat, false);
            },
            3,
        );
        trace.never(&Shown::Mode(GameMode::Gui));
        trace.never(&Shown::Mode(GameMode::Combat));
        assert_eq!(waiting(&w), [GameMode::Gui], "{start:?}: the queued request kept");
        assert_eq!(
            w.game_mode_controller().base_request_mode(),
            GameMode::Combat,
            "{start:?}"
        );
    }
}

/// A case of a holding mode's end: the mode, what is asked during it, the mode entered at the end.
struct Ended {
    case: &'static str,
    start: GameMode,
    during: fn(&mut World),
    entered: GameMode,
}

/// When a holding mode is finished, the controller shall at the next update enter the oldest queued request, else the
/// base request, which stays filed. [TakeRequest 0x00640C60: the queue at 0x00640CDF, the base request at 0x00640D17]
#[test]
fn a_finished_holding_mode_gives_way_to_the_queue_then_the_base_request() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Ended { case: "a cut: a panel asked during it", start: Cutscene, during: |w| { w.set_game_mode(Gui, false); w.set_game_mode(Combat, false) }, entered: Gui },
        Ended { case: "a cut: the base request filed during it", start: Cutscene, during: |w| w.set_game_mode(Combat, false), entered: Combat },
        Ended { case: "a cut: a conversation asked during it", start: Cutscene, during: |w| { ask_conversation(w); w.set_game_mode(Combat, false) }, entered: Dialog },
        Ended { case: "a cut: the explore it was asked from", start: Cutscene, during: |_| {}, entered: Explore },
        Ended { case: "a conversation: the front end asked during it", start: Dialog, during: |w| { w.ask_mode(Pregame, false); w.set_game_mode(Combat, false) }, entered: Pregame },
    ];
    for Ended {
        case,
        start,
        during,
        entered,
    } in cases
    {
        let mut w = world_in(start);
        during(&mut w);
        let base = w.game_mode_controller().base_request_mode();
        assert!(w.mark_cutscene_finished() || w.mark_dialogue_finished(), "{case}");
        update(&mut w, 1.0);
        assert_eq!(mode(&w), entered, "{case}");
        assert_eq!(
            w.game_mode_controller().base_request_mode(),
            base,
            "{case}: the base request stays"
        );
    }
}

/// A case of a mode entered with requests waiting: what is asked, the mode entered, the requests left after its enter.
struct Cleared {
    case: &'static str,
    ask: fn(&mut World),
    entered: GameMode,
    kept: usize,
}

/// When the front end, or a load that is not a save, is entered, the controller shall immediately discard every queued
/// request; any other mode shall keep them. [SwitchMode 0x00641D30: ClearRequests at 0x00641EAB, the tests at
/// 0x00641EA0 and 0x00641EA7]
#[test]
fn entering_the_front_end_or_a_load_discards_the_queue() {
    use crate::save::ask::{SaveAsked, SaveKind};
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Cleared { case: "the front end", ask: |w| w.ask_mode(Pregame, false), entered: Pregame, kept: 0 },
        Cleared { case: "an area transition", ask: |w| w.ask_area_transition("a", "w", OBJECT_INVALID), entered: Loading, kept: 0 },
        Cleared { case: "a post-campaign save", ask: |w| w.ask_save(SaveAsked { kind: SaveKind::PostCampaign, slot: 1, description: String::new() }), entered: Loading, kept: 1 },
        Cleared { case: "a panel", ask: |w| w.set_game_mode(Gui, false), entered: Gui, kept: 1 },
    ];
    for Cleared {
        case,
        ask,
        entered,
        kept,
    } in cases
    {
        let mut w = world_in(Dialog);
        ask(&mut w);
        w.set_game_mode(Movie, false);
        end_conversation(&mut w, &mut Recorder::default());
        assert_eq!(mode(&w), entered, "{case}");
        assert_eq!(w.game_mode_controller().requests().len(), kept, "{case}");
    }
}

/// If a request for a mode that takes data comes with none, then the controller shall drop it and make no switch at
/// that update; the request behind it is the next update's. [TakeRequest 0x00640C60: the return 0 after slot 0x24]
#[test]
fn a_data_modes_request_with_no_data_is_dropped_and_ends_the_take() {
    let mut w = world();
    let trace = timeline(
        &mut w,
        |w| {
            w.set_game_mode(GameMode::Cutscene, true);
            w.set_game_mode(GameMode::Movie, false);
        },
        2,
    );
    trace.never(&Shown::Mode(GameMode::Cutscene));
    trace.within_updates(2, 2, &Shown::Mode(GameMode::Movie));
}

/// If the start menu is asked for with no data, as a script's SetGameMode(GM_PREGAME) asks for it, then the controller
/// shall drop the request at the next update and stay in the mode; asked with its data, as ReturnToStartMenu asks, it
/// shall enter the start menu at the next update. [GameModePregame slot 9 `Stub::ReturnTrue`; TakeRequest 0x00640C60:
/// the return 0 after slot 0x24; ScriptCommand::SETGAMEMODE 0x0065E4E0 `SetGameMode(mode, 0, 0)`; ReturnToStartMenu
/// 0x005DD310 at 0x005DD51F]
#[test]
fn the_start_menu_asked_without_its_data_is_dropped() {
    let mut w = world();
    w.set_game_mode(GameMode::Pregame, false);
    update(&mut w, 1.0);
    assert_eq!(mode(&w), GameMode::Explore);
    assert!(waiting(&w).is_empty(), "dropped by the take");
    w.return_to_start_menu(false);
    update(&mut w, 2.0);
    assert_eq!(mode(&w), GameMode::Pregame);
}

/// If the dialogue mode refuses a conversation offered, then the controller shall at that update enter the next queued
/// request, else the base request. [TakeRequest 0x00640C60: AcceptData false at 0x00640DC4, again from 0x00640DEC]
#[test]
fn a_refused_conversation_gives_way_to_the_next_request() {
    for (case, behind, entered) in [
        ("the next request", Some(GameMode::Movie), GameMode::Movie),
        ("the base request", None, GameMode::Explore),
    ] {
        let mut w = world_in(GameMode::Cutscene);
        w.ask_conversation(conversation("talk"));
        if let Some(m) = behind {
            w.set_game_mode(m, false);
        }
        assert!(w.mark_cutscene_finished());
        let mut host = Conversations {
            refuse: vec!["talk"],
            ..Default::default()
        };
        w.update_game_mode(&mut host);
        assert_eq!(host.offered, ["talk"], "{case}");
        assert_eq!(mode(&w), entered, "{case}");
    }
}

/// When a cut's request is taken, the controller shall immediately hand that cut to the cutscene mode it enters.
/// [TakeRequest 0x00640C60: AcceptData, slot 5, at 0x00640DC4]
#[test]
fn a_cut_is_handed_to_the_cutscene_mode_with_its_request() {
    let mut w = world_in(GameMode::Dialog);
    w.load_cutscene("cut_a".to_owned(), Vec::new());
    end_conversation(&mut w, &mut Recorder::default());
    assert_eq!(mode(&w), GameMode::Cutscene);
    assert_eq!(
        w.conversation_state().cutscene_mode.request().map(|r| r.name.as_str()),
        Some("cut_a")
    );
}

/// A case of a request the dialogue mode's leave files: what is filed before, what the leave files, the mode entered,
/// the queue after, the base request and its force after.
struct Second {
    case: &'static str,
    before: fn(&mut World),
    files: fn(&mut World),
    entered: GameMode,
    queue: &'static [GameMode],
    base: (GameMode, bool),
}

/// When the mode left gives way to its base request and its leave files a request, the controller shall enter the
/// leave's oldest request in that same switch. [SwitchMode 0x00641D30: the second TakeRequest at 0x00641DE9, the force
/// at 0x00641EB7]
#[test]
fn a_request_the_leave_files_replaces_the_base_request_in_the_same_switch() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Second { case: "one request in the end action", before: |_| {}, files: |w| w.set_game_mode(Movie, false), entered: Movie, queue: &[], base: (Explore, false) },
        Second { case: "the oldest the leave filed", before: |_| {}, files: |w| { w.set_game_mode(Movie, false); w.set_game_mode(Gui, false) }, entered: Movie, queue: &[Gui], base: (Explore, false) },
        Second { case: "the base request filed before kept with its force", before: |w| w.set_game_mode(Combat, true), files: |w| w.set_game_mode(Movie, false), entered: Movie, queue: &[], base: (Combat, true) },
        Second { case: "all dropped: the base request the leave left, its force zeroed", before: |_| {}, files: |w| { w.set_game_mode(Dialog, false); w.set_game_mode(Combat, true) }, entered: Combat, queue: &[], base: (Combat, false) },
        Second { case: "a forced base request the leave filed, its force zeroed", before: |_| {}, files: |w| w.set_game_mode(Explore, true), entered: Explore, queue: &[], base: (Explore, false) },
        Second { case: "a queued request taken first gets no second take", before: |w| w.set_game_mode(Movie, false), files: |w| w.set_game_mode(Gui, false), entered: Movie, queue: &[Gui], base: (Explore, false) },
    ];
    for Second {
        case,
        before,
        files,
        entered,
        queue,
        base,
    } in cases
    {
        let mut w = world_in(Dialog);
        before(&mut w);
        let mut host = Recorder {
            during: Some(files),
            ..Recorder::default()
        };
        end_conversation(&mut w, &mut host);
        assert_eq!(mode(&w), entered, "{case}");
        assert_eq!(waiting(&w), queue, "{case}");
        let c = w.game_mode_controller();
        assert_eq!((c.base_request_mode(), c.base_request_force()), base, "{case}");
        assert_eq!(
            mode_changes(&due_events(&mut w)),
            [(entered as i32, Dialog as i32)],
            "{case}: one switch"
        );
    }
}

/// When the request taken is for no mode, the controller shall enter none and give event 60 with -1 and the mode left.
/// [SwitchMode 0x00641D30: 0x00641E50..0x00641E69, event 60 at 0x00641F72]
#[test]
fn a_switch_to_no_mode_enters_none_and_tells_the_module() {
    let mut w = world_in(GameMode::Dialog);
    w.set_game_mode(GameMode::Invalid, false);
    end_conversation(&mut w, &mut Recorder::default());
    assert_eq!(mode(&w), GameMode::Invalid);
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Invalid as i32, GameMode::Dialog as i32)]
    );
}

/// A case of a mode entered: the mode before, how the next is asked, whether a mode's enter runs.
struct Entered {
    case: &'static str,
    start: GameMode,
    act: fn(&mut World),
    destination: Option<GameMode>,
    enters: bool,
}

/// When a mode is entered, the mode shall immediately ask the band pass and count one more entry for the idle cursor;
/// a switch to no mode shall do neither. [GameMode::Enter 0x00694AE0: 0x00694B99, +0x74 at 0x00694BE0; 0x00641E50]
#[test]
fn each_enter_requests_the_band_pass_and_seeds_the_idle_cursor() {
    struct Pointer;
    impl FrameHost for Pointer {
        fn cursor_position(&self, _: &World) -> (i32, i32) {
            (10, 20)
        }
    }
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Entered { case: "the front end", start: Explore, act: |w| w.return_to_start_menu(false), destination: Some(Pregame), enters: true },
        Entered { case: "into a movie", start: Explore, act: |w| w.set_game_mode(Movie, true), destination: Some(Movie), enters: true },
        Entered { case: "explore again", start: Explore, act: |w| w.set_game_mode(Explore, true), destination: Some(Explore), enters: true },
        Entered { case: "no switch", start: Explore, act: |_| {}, destination: None, enters: false },
        Entered { case: "a panel", start: Combat, act: |w| w.ask_gui_mode(), destination: Some(Gui), enters: true },
        Entered { case: "the current mode forced again", start: Combat, act: |w| w.set_game_mode(Combat, true), destination: Some(Combat), enters: true },
        Entered { case: "a cut", start: Explore, act: |w| w.load_cutscene("cut".into(), Vec::new()), destination: Some(Cutscene), enters: true },
        Entered { case: "a conversation", start: Explore, act: ask_conversation, destination: Some(Dialog), enters: true },
        Entered { case: "no mode", start: Dialog, act: |w| { w.set_game_mode(Invalid, false); assert!(w.mark_dialogue_finished()) }, destination: Some(Invalid), enters: false },
    ];
    for Entered {
        case,
        start,
        act,
        destination,
        enters,
    } in cases
    {
        let mut w = world_in(start);
        w.forget_band_pass();
        act(&mut w);
        let switch = w.update_game_mode(&mut Pointer);
        let cursor = w.input_mut().idle_cursor.step((10, 20), 0.01);
        assert_eq!(
            cursor,
            Some(if enters { "hidden_cursor" } else { "standard" }),
            "{case}"
        );
        // The rig consumes the published switch, even on forced re-entry (0x00641E7E).
        assert_eq!(
            switch.map(|s| (s.entered, s.left)),
            destination.map(|to| (to, start)),
            "{case}"
        );
        assert_eq!(switch.is_some_and(|s| s.entered.has_enter()), enters, "{case}");
        assert_eq!(w.band_pass_asked(), enters, "{case}");
        let changes = mode_changes(&due_events(&mut w));
        assert_eq!(changes.len(), usize::from(destination.is_some()), "{case}");
        if let Some(to) = destination {
            assert_eq!(changes, [(to as i32, start as i32)], "{case}");
        }
    }
}

/// When a mode is entered, the controller shall immediately set the HUD the new mode has, before event 60 is given.
/// [SwitchMode 0x00641D30: OnGameModeChanged at 0x00641ED4, before event 60 at 0x00641F72]
#[test]
fn a_switch_sets_the_huds_state_for_the_mode_entered() {
    for (entered, hud) in [
        (GameMode::Movie, (Hud::Down, true)),
        (GameMode::Explore, (Hud::Up, false)),
    ] {
        let mut w = world_in(GameMode::Dialog);
        if entered != GameMode::Explore {
            w.set_game_mode(entered, false);
        }
        end_conversation(&mut w, &mut Recorder::default());
        assert_eq!(mode(&w), entered);
        assert_eq!((w.interface().hud, w.interface().hud_closed), hud, "{entered:?}");
        assert_eq!(due_events(&mut w), [(60, vec![entered as i32, 4])], "{entered:?}");
    }
}

/// A hostile creature (group 1) in the controlled creature's area, its hostility cached; the world in explore.
fn hostile_nearby(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::delivery::functions(w).game, hero, false);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.standing_mut(c).unwrap().allegiance.group = 1;
    crate::game::combat::perception::cache_hostility(w, c);
    w.set_dead_for_test(c, false);
    c
}

/// When the dialogue mode is left, it shall in this order: reactivate the hostiles, delete the conversation under
/// mode 4 with no event 60 given, then let the next mode be entered and event 60 given.
/// [GameModeDialog::Leave 0x006910D0: ReactivateHostiles 0x00691200, ~Conversation 0x007F0F50 at 0x006912D0]
#[test]
fn leaving_a_conversation_reactivates_the_hostiles_then_deletes_it_under_mode_4() {
    static HOSTILE: AtomicU32 = AtomicU32::new(0);
    static AT_DELETION: Mutex<Vec<(bool, usize)>> = Mutex::new(Vec::new());
    let mut w = world();
    let c = hostile_nearby(&mut w);
    HOSTILE.store(c, Ordering::Relaxed);
    enter(&mut w, GameMode::Dialog);
    // The conversation begins at its first shown line (`BeginConversation` 0x006913E0), which sets `began` and
    // deactivates the hostiles; the mode's enter does not.
    w.mode_states_mut().dialog.began = true;
    crate::world::objects::script_commands::deactivate_hostiles(
        &mut crate::scripting::delivery::functions(&mut w).game,
    );
    assert!(
        !w.activity(c).unwrap().active,
        "fixture: the conversation's beginning deactivated it"
    );
    due_events(&mut w);
    let mut host = Recorder {
        during: Some(|w| {
            let filed = w
                .pending_events()
                .iter()
                .filter(|(_, q)| q.event.kind == GAMEMODE_CHANGE)
                .count();
            let active = w.activity(HOSTILE.load(Ordering::Relaxed)).unwrap().active;
            AT_DELETION.lock().unwrap().push((active, filed));
        }),
        ..Recorder::default()
    };
    end_conversation(&mut w, &mut host);
    assert_eq!(
        host.calls,
        [("delete conversation", GameMode::Dialog)],
        "once, under mode 4"
    );
    assert_eq!(
        *AT_DELETION.lock().unwrap(),
        [(true, 0)],
        "the hostiles active, no event 60 yet"
    );
    assert_eq!(mode(&w), GameMode::Explore);
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Explore as i32, GameMode::Dialog as i32)]
    );
}

/// When a finished cut is left and its end script loads a cut, the controller shall enter that cut in the same switch:
/// the end script run under mode 5, one event 60 (5, 5). [GameModeCutscene::Leave 0x00692450, SwitchMode 0x00641D30's
/// second take at 0x00641DE9]
#[test]
fn a_cut_its_end_script_loads_follows_the_cut_directly() {
    let mut w = world_in(GameMode::Cutscene);
    let mut host = Recorder {
        end_loads: Some("second"),
        ..Recorder::default()
    };
    assert!(w.mark_cutscene_finished());
    assert!(mode_changes(&due_events(&mut w)).is_empty(), "marked, not left");
    w.update_game_mode(&mut host);
    assert_eq!(host.calls, [("end cutscene", GameMode::Cutscene)]);
    assert_eq!(mode(&w), GameMode::Cutscene);
    assert!(w.world_held(), "the second cut holds the world");
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Cutscene as i32, GameMode::Cutscene as i32)]
    );
}

/// When a conversation's request is taken, the controller shall in this order: offer it to the dialogue mode with the
/// old mode current, enter mode 4 and play its start line, give event 60. [TakeRequest 0x00640C60: AcceptData
/// 0x0068FDA0 at 0x00640DC6; GameModeDialog::Enter 0x0068FE40: PlayStartLine at 0x0068FE81; SwitchMode 0x00641D30]
#[test]
fn a_conversation_is_accepted_inside_the_take_and_its_start_line_played_by_the_enter() {
    let mut w = world();
    ask_conversation(&mut w);
    assert_eq!(mode(&w), GameMode::Explore, "asked, not taken");
    let mut host = Recorder::default();
    w.update_game_mode(&mut host);
    assert_eq!(
        host.calls,
        [("accept", GameMode::Explore), ("start line", GameMode::Dialog)]
    );
    assert_eq!(
        mode_changes(&due_events(&mut w)),
        [(GameMode::Dialog as i32, GameMode::Explore as i32)]
    );
}

/// When an area transition is asked while another waits on the queue, the controller shall immediately put the newer in
/// the older's place. [SetGameMode 0x006414A0: the loop 0x00641534 to 0x006415A7, the kinds tested at 0x0064150B]
#[test]
fn a_transition_asked_while_another_waits_replaces_it() {
    let mut w = world();
    w.set_game_mode(GameMode::Movie, false);
    w.ask_area_transition("first", "wp", OBJECT_INVALID);
    w.ask_area_transition("second", "wp", OBJECT_INVALID);
    assert_eq!(waiting(&w), [GameMode::Movie, GameMode::Loading]);
    assert_eq!(w.transition_asked(), Some(("second".into(), "wp".into())));
}

/// `GameModeCutscene::MarkFinished` (0x00691F40) sets the rig's pose again at once (0x00691FA3 to 0x00691FD2) as it
/// marks the mode: core tells the host, whose rig it is, once per mark; in another mode nothing.
#[test]
fn marking_a_cut_finished_tells_the_host_to_hold_the_rig() {
    use crate::game_modes::game_mode_controller::CutsceneMarkedFinished;
    let mut w = world_in(GameMode::Cutscene);
    assert!(w.mark_cutscene_finished());
    assert_eq!(w.take_told::<CutsceneMarkedFinished>(), [CutsceneMarkedFinished]);
    let mut w = world_in(GameMode::Explore);
    assert!(!w.mark_cutscene_finished());
    assert!(w.take_told::<CutsceneMarkedFinished>().is_empty());
}

/// `GameModeCharGen::Enter` (0x00719540) opens `GUI_LEVEL_UP` (a full-screen panel) or `GUI_CHAR_GEN` (not a panel)
/// before `OnGameModeChanged` (0x0060BC60), and `GameModeGUI::Leave` (0x007188C0) clears `full_screen_panel` when
/// popping full screens so the next mode's HUD decision never reads a stale panel flag.
#[test]
fn chargen_enter_and_gui_leave_update_full_screen_panel_before_hud_mode_change() {
    use crate::gui::views::Hud;

    // Entering Level-Up from Explore sets full_screen_panel=true and keeps Hud::Panel (not Hud::Down).
    let mut w = world_in(GameMode::Explore);
    w.interface_mut().full_screen_panel = false;
    w.interface_mut().chargen.level_up = true;
    w.ask_and_take(GameMode::CharGen, false);
    assert!(w.interface().full_screen_panel);
    assert_eq!(w.interface().hud, Hud::Panel);
    assert!(!w.interface().hud_closed);

    // Entering Character Creation (level_up == false) clears full_screen_panel and closes HUD.
    let mut w = world_in(GameMode::Explore);
    w.interface_mut().full_screen_panel = true;
    w.interface_mut().chargen.level_up = false;
    w.ask_and_take(GameMode::CharGen, false);
    assert!(!w.interface().full_screen_panel);
    assert_eq!(w.interface().hud, Hud::Down);
    assert!(w.interface().hud_closed);

    // Leaving GameMode::Gui clears full_screen_panel before on_game_mode_changed runs for the next mode.
    let mut w = world_in(GameMode::Gui);
    w.interface_mut().full_screen_panel = true;
    w.ask_and_take(GameMode::Dialog, false);
    assert!(!w.interface().full_screen_panel);
}

/// Manual save triggered from `GameMode::Gui` (opened while unpaused) leaves `GameMode::Gui` first and then enters
/// `GameMode::Loading` with `LoadKind::Save`, staying paused with `loading_lod = true` (`GameModeLoading::Worker`
/// 0x006C6520 step 1 `SaveWaitForKeyFrame`).
#[test]
fn manual_save_from_unpaused_gui_mode_stays_paused_with_loading_lod() {
    use crate::save::ask::{SaveAsked, SaveKind};

    let mut w = world_in(GameMode::Explore);
    assert!(!w.paused());
    // Enter GameMode::Gui while unpaused: gui_was_paused == false, game paused while menu is up.
    w.ask_and_take(GameMode::Gui, false);
    assert!(w.paused());
    assert!(!w.interface().gui_was_paused);

    w.ask_save(SaveAsked {
        kind: SaveKind::Manual,
        slot: 1,
        description: String::new(),
    });
    update(&mut w, 1.0);

    assert_eq!(mode(&w), GameMode::Loading);
    assert!(
        w.paused(),
        "GameModeGUI::Leave must not leave the game unpaused during SaveWaitForKeyFrame"
    );
    assert!(
        w.interface().loading_lod,
        "SaveWaitForKeyFrame enables LOD updates (loading_lod = true)"
    );
}

/// `GameModeDialog::Leave` (0x006910D0) only reactivates hostiles when `dialog.began` is set, and keeps
/// `dialog.leaving` true while restoring pause before clearing it at the end of `Leave`.
#[test]
fn dialog_leave_gates_reactivate_hostiles_on_began() {
    let mut w = world();
    let c = hostile_nearby(&mut w);
    enter(&mut w, GameMode::Dialog);
    // Deactivate a hostile without setting `dialog.began = true`.
    crate::world::objects::script_commands::deactivate_hostiles(
        &mut crate::scripting::delivery::functions(&mut w).game,
    );
    assert!(!w.activity(c).unwrap().active);
    assert!(!w.mode_states().dialog.began);

    let mut host = Recorder::default();
    end_conversation(&mut w, &mut host);
    assert_eq!(mode(&w), GameMode::Explore);
    assert!(
        !w.activity(c).unwrap().active,
        "when dialog.began was false, Leave must not call ReactivateHostiles"
    );
    assert!(!w.mode_states().dialog.leaving);
}
