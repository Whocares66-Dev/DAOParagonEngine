//! Tests of the game mode's requests, its change, loads and the conversation and cutscene queue.

use super::*;

#[test]
fn a_game_mode_change_is_told_to_the_module() {
    let mut world = World::default();
    let module = world.module();
    // SetGameMode(GM_COMBAT) twice, then SetGameMode(GM_EXPLORE) in one run: the base slot holds the last, the mode it
    // is already in, so the update's take switches nothing and tells no one (0x006414A0, 0x00640D45).
    let set = |world: &mut World, modes: &[i32]| {
        let mut ops = Vec::new();
        for m in modes {
            ops.push(int(*m));
            ops.push(action(SET_GAME_MODE, 1));
        }
        ops.push(Op::Retn);
        run(world, ops);
    };
    set(&mut world, &[1, 1, 0]);
    world.tick(1.0);
    assert!(world.next_given_to().is_none());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    // Combat asked in one run is told at the next update: the new mode and the old.
    set(&mut world, &[1]);
    assert!(world.next_given_to().is_none());
    world.tick(2.0);
    let (to, q) = world.next_given_to().expect("event 60");
    assert_eq!(
        (to, q.event.kind, q.event.data.ints().to_vec()),
        (module, GAMEMODE_CHANGE, vec![1, 0])
    );
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
}

/// SetGameMode with a number script.ldf does not name is dropped: the exe's controller would index its mode table past
/// its end (0x006414D8); GM_INVALID (-1) is a mode like the others here.
#[test]
fn set_game_mode_drops_a_number_with_no_mode() {
    let mut world = World::default();
    let (log, _) = run(&mut world, vec![int(13), action(SET_GAME_MODE, 1), Op::Retn]);
    assert_eq!(log, ["SetGameMode: no game mode 13, dropped"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(world.next_given_to().is_none());
}

/// SetGameMode(-1) switches nothing and files -1 in the base slot over a waiting base request (0x0064165A).
#[test]
fn set_game_mode_invalid_only_fills_the_base_slot() {
    let mut world = World::default();
    world.set_game_mode(GameMode::Invalid, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Invalid);
    assert!(world.next_given_to().is_none());
}

/// A full-screen screen is GameModeGUI (#202): GetGameMode answers 3, the event goes to the module on enter and on
/// leave (new, old), the standing base mode comes back, a second screen is no switch and the pause is given back only
/// if the mode took it (0x007189A4).
#[test]
fn a_full_screen_screen_is_the_gui_mode() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Combat, false);
    told(&mut world);
    world.enter_gui_mode(false);
    let ask = vec![action(GET_GAME_MODE, 0), Op::Retn];
    assert_eq!(run(&mut world, ask).1, [Value::Int(3)]);
    world.enter_gui_mode(false);
    assert_eq!(told(&mut world), [(change, GameMode::Gui, vec![GameMode::Combat])]);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Combat);
    // A script's request for explore waits under the screen: it is the standing base the leave goes to.
    world.ask_and_take(GameMode::Explore, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert!(told(&mut world).is_empty());
    assert!(world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);
    assert_eq!(told(&mut world), [(change, GameMode::Explore, vec![GameMode::Gui])]);
    // Leaving again is nothing; a game paused before the screen stays paused.
    assert!(!world.leave_gui_mode());
    world.enter_gui_mode(true);
    assert!(!world.leave_gui_mode());
}

/// A conversation (a stacked mode) takes the mode from the screen at once; the host's later close is nothing.
#[test]
fn a_conversation_interrupts_the_gui_mode() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.enter_gui_mode(false);
    told(&mut world);
    world.ask_and_take(GameMode::Dialog, true);
    assert_eq!(told(&mut world), [(change, GameMode::Dialog, vec![GameMode::Gui])]);
    assert!(!world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    // The conversation ends (`MarkFinished` 0x0068D810): the take goes to the standing base.
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Explore, vec![GameMode::Dialog])]);
}

/// `GameModeGUI::SetFinished` (0x00717BA0) only marks the mode finished: the controller's take goes to the standing
/// base slot (+0x8C), so the screen entered from combat goes back to combat and one entered from explore to explore.
#[test]
fn set_finished_0x00717ba0_leaves_for_the_standing_base_mode() {
    for base in [GameMode::Explore, GameMode::Combat] {
        let mut world = World::default();
        world.ask_and_take(base, true);
        world.enter_gui_mode(false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        world.leave_gui_mode();
        assert_eq!(world.game_mode_controller().mode(), base);
    }
}

/// A base request filed under the screen (`SetGameMode` of combat into the base slot while GameModeGUI, not finished,
/// holds it) is what the finish leaves for: SetFinished chooses no mode of its own.
#[test]
fn set_finished_0x00717ba0_takes_a_base_filed_under_the_screen() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.enter_gui_mode(false);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Gui,
        "the base waits under the screen"
    );
    world.leave_gui_mode();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
}

/// The finish is the GUI mode's: once a cutscene took mode 3 away there is no GUI mode to finish, and the cutscene
/// stays.
#[test]
fn set_finished_0x00717ba0_finishes_nothing_once_the_gui_mode_is_gone() {
    let mut world = World::default();
    world.enter_gui_mode(false);
    world.ask_and_take(GameMode::Cutscene, true);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(!world.leave_gui_mode());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
}

/// A script's cutscene takes no request while it plays (GameModeCutscene's slots 10 and 12 false, 11 only once ended:
/// DAOLib dev/CUTSCENES.md "Who takes it"): a conversation asked during it waits on the stack, the world stays held,
/// and the cut's end takes it before the base slot, cutscene to dialogue with no explore between (event 60: 4, 5). A
/// base request is filed and waits; with nothing on the stack the end takes the standing base.
#[test]
fn a_request_made_in_a_cutscene_waits_for_its_end() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    crate::world::state::tests_support::ask_conversation(&mut world);
    // Any request waits, a second cut's too (C5: `IsFinished` 0x006922D0 holds the take until the first has ended).
    assert!(!world.takes_request_now());
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(world.world_held(), "the hold stands");
    assert!(told(&mut world).is_empty());
    // The cut's end: the next update offers the conversation to the dialogue mode, which accepts it.
    assert!(world.mark_cutscene_finished());
    world.update_game_mode(&mut Conversations::default());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert!(!world.world_held());
    assert_eq!(told(&mut world), [(change, GameMode::Dialog, vec![GameMode::Cutscene])]);
    // The conversation's end (a cut asked in it would wait for it), to the base asked meanwhile (combat).
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Dialog])]);
    // A cut with only a base request filed: its end goes to the base asked meanwhile (combat).
    world.ask_and_take(GameMode::Cutscene, true);
    world.ask_and_take(GameMode::Combat, false);
    told(&mut world);
    world.leave_cutscene();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Cutscene])]);
    // A load asked during a cut waits for its end like any request, and what waited with it goes once it is entered.
    world.ask_and_take(GameMode::Cutscene, true);
    world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    world.set_game_mode(GameMode::Movie, false);
    world.update_game_mode(&mut Conversations::default());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
    assert!(world.mark_cutscene_finished());
    world.update_game_mode(&mut Conversations::default());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(world.game_mode_controller().requests().is_empty() && !world.world_held());
}

/// `GameModeLoadingState::Begin` (0x006C50B0) returns at once where the active byte is set (0x006C50B9): a begin during
/// a load keeps the flags the load has set. The interruptible byte is the mode's, not Begin's: the forced request the
/// begin files takes the mode through `SwitchMode` (0x00641D30) again, and the loading mode's enter clears it
/// (0x006C5966).
#[test]
fn game_mode_loading_state_begin_keeps_the_fields_of_a_load_under_way() {
    /// Fixture: a load's request kind.
    const FIXTURE_KIND: i32 = 7;
    let mut world = World::default();
    world.begin_loading(FIXTURE_KIND);
    world.interface_mut().loading.interruptible = true;
    world.begin_loading(FIXTURE_KIND);
    assert!(world.interface().loading.active);
    assert!(!world.interface().loading.interruptible);
}

/// A load's routine ends by setting the kind 6 (`SetLoadKind` 0x006C63F0 through the mode's slot +0x38: a game load's
/// last phase 0x006C8328, the light loading's end 0x006C868D, the area list swap's 0x006C8E57), whose case runs
/// `BeginFade` (0x006C64C4): the camera's re-target at the controlled creature is due, for a saved game's load and an
/// area transition alike.
#[test]
fn the_area_load_steps_kind_runs_the_fade_after_every_load() {
    let area_load_steps = crate::gui::mode_effects::LoadKind::AreaLoadSteps as i32;
    for begun in [
        crate::gui::mode_effects::LoadKind::GameLoad,
        crate::gui::mode_effects::LoadKind::AreaTransition,
    ] {
        let mut world = World::default();
        world.begin_loading(begun as i32);
        assert!(world.begin_area_load_steps(), "{begun:?}");
        assert_eq!(world.interface().loading_kind, area_load_steps);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Loading,
            "the steps run in the mode"
        );
    }
    // The kinds a load begins with run no fade.
    let mut world = World::default();
    for kind in 2..=8 {
        assert_eq!(world.set_load_kind(kind), kind == area_load_steps, "kind {kind}");
    }
}

/// Only the loading mode sets a kind: an area shown with no load under way runs no fade and keeps its kind.
#[test]
fn no_fade_without_a_load() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(!world.begin_area_load_steps());
    assert_eq!(world.interface().loading_kind, 0);
}

/// `SetLoadKind`'s case 6 calls neither `UseWorldMapAsScreen` (0x006C6060) nor `SetScreen`: a transition's world map
/// stays the load's screen through its load steps, and a saved game's load (its case sets screen 0x0E) never asks for
/// it.
#[test]
fn the_area_load_steps_keep_the_screen_the_load_chose() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::AreaTransition as i32);
    assert!(world.interface().loading_world_map_asked);
    world.begin_area_load_steps();
    assert!(world.interface().loading_world_map_asked, "kind 6 leaves the screen");
    world.mark_loading_finished();
    world.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
    assert!(!world.interface().loading_world_map_asked);
    world.begin_area_load_steps();
    assert!(!world.interface().loading_world_map_asked);
}

/// The game mode controller's save gate (0x006CB740) refuses the loading states 2 and 3 alone: once a saved game's load
/// has reached its area's load steps (kind 6), a script's DoAutoSave in the area's load events is taken, as in the
/// game.
#[test]
fn an_autosave_is_taken_in_a_saved_games_load_steps() {
    let mut world = World::default();
    world.begin_loading(crate::gui::mode_effects::LoadKind::GameLoad as i32);
    assert!(!crate::gui::may_autosave(&world));
    world.begin_area_load_steps();
    assert!(crate::gui::may_autosave(&world));
}

/// `CanSaveOrLoad` (0x006CB740): a request for 9 on the controller's stack (`HasLoadingRequest` 0x00640360, the JNZ at
/// 0x006CB75C) shuts the gate, from explore as from any mode. `HasLoadingRequest` walks the whole stack (the loop at
/// 0x00640370 sets BL at 0x006403AC and goes on): a request for 9 behind another mode's still shuts the gate. An area
/// transition asked for and not yet begun is the engine's queued request for 9: the gate is shut.
#[test]
fn can_save_or_load_0x006cb740_is_shut_by_a_loading_request_on_the_stack() {
    let mut world = World::default();
    assert!(crate::gui::may_autosave(&world));
    world.set_game_mode(GameMode::Loading, false);
    assert!(!crate::gui::may_autosave(&world));
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.set_game_mode(GameMode::Movie, false);
    world.set_game_mode(GameMode::Loading, false);
    assert_eq!(
        world.game_mode_controller().requests().front().map(|r| r.mode),
        Some(GameMode::PartyPicker)
    );
    assert!(!crate::gui::may_autosave(&world));
    let mut world = World::default();
    world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
    assert!(!crate::gui::may_autosave(&world));
    world.game_mode_controller_mut().clear_requests();
    assert!(crate::gui::may_autosave(&world));
}

/// With no request for 9 and the current mode not loading (`IsLoading` 0x00640070 false), the gate is open (MOV AL,1 at
/// 0x006CB76A), whatever the mode.
#[test]
fn can_save_or_load_0x006cb740_is_open_in_every_mode_away_from_loading() {
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Gui,
        GameMode::PartyPicker,
    ] {
        let mut world = World::default();
        world.game_mode_controller_mut().set_mode_for_test(mode);
        assert!(crate::gui::may_autosave(&world), "mode {mode:?}");
    }
}

/// `CanSaveOrLoad` (0x006CB740) in loading: the kind 2, a saved game's load, shuts the gate (`CMP AX,0x2` / JZ at
/// 0x006CB782); the kind 3, saving, shuts it (`CMP AX,0x3` / JNZ at 0x006CB788); every other kind leaves it open
/// (MOV AL,1 at 0x006CB78C): the area list swap, the light loading, the area load steps, an area transition and a new
/// game. `HasLoadingRequest` is asked before `IsLoading` (0x006CB755, then 0x006CB760): in a loading kind that lets a
/// save, a second request for 9 waiting on the stack still shuts the gate.
#[test]
fn can_save_or_load_0x006cb740_is_shut_in_a_saved_games_load_and_while_saving_and_open_in_other_kinds() {
    use crate::gui::mode_effects::LoadKind;
    for kind in [LoadKind::GameLoad, LoadKind::Save] {
        let mut world = World::default();
        world.begin_loading(kind as i32);
        assert!(!crate::gui::may_autosave(&world), "kind {kind:?}");
    }
    for kind in [
        LoadKind::AreaListSwap,
        LoadKind::LightLoading,
        LoadKind::AreaLoadSteps,
        LoadKind::AreaTransition,
        LoadKind::NewGame,
    ] {
        let mut world = World::default();
        world.begin_loading(kind as i32);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
        assert!(crate::gui::may_autosave(&world), "kind {kind:?}");
    }
    let mut world = World::default();
    world.begin_loading(LoadKind::AreaTransition as i32);
    assert!(crate::gui::may_autosave(&world));
    world.set_game_mode(GameMode::Loading, false);
    assert!(!crate::gui::may_autosave(&world));
}

/// `GameModeLoading::GetLoadKind` (0x006C58D0, `MOV AX,[ECX+0x84]; RET`) answers the kind last set, as stored, and
/// changes nothing: the gate that reads it (0x006CB740) leaves it as it was, and asking twice answers the same.
#[test]
fn get_load_kind_0x006c58d0_answers_the_kind_last_set_and_changes_nothing() {
    use crate::gui::mode_effects::LoadKind;
    for kind in [
        LoadKind::GameLoad,
        LoadKind::Save,
        LoadKind::AreaTransition,
        LoadKind::NewGame,
    ] {
        let mut world = World::default();
        world.begin_loading(kind as i32);
        assert_eq!(world.interface().loading_kind, kind as i32);
        let first = crate::gui::may_autosave(&world);
        assert_eq!(crate::gui::may_autosave(&world), first, "kind {kind:?}");
        assert_eq!(world.interface().loading_kind, kind as i32);
        assert_eq!(LoadKind::from_i32(world.interface().loading_kind), Some(kind));
    }
    let mut world = World::default();
    world.begin_loading(LoadKind::Save as i32);
    world.set_load_kind(LoadKind::AreaTransition as i32);
    assert_eq!(world.interface().loading_kind, LoadKind::AreaTransition as i32);
    assert!(crate::gui::may_autosave(&world));
}

/// Only a request for 9 counts (`CMP dword ptr [EAX], 0x9` at 0x006403A7): a cutscene's, a movie's or the party
/// picker's waiting on the stack leaves the gate open.
#[test]
fn can_save_or_load_0x006cb740_ignores_requests_for_other_modes() {
    let mut world = World::default();
    world.set_game_mode(GameMode::PartyPicker, false);
    world.set_game_mode(GameMode::Movie, false);
    world.load_cutscene("c".into(), vec![]);
    assert_eq!(world.game_mode_controller().requests().len(), 3);
    assert!(crate::gui::may_autosave(&world));
}

/// `GameModeController::TakeRequest` (0x00640C60) with the loading mode current: it takes a request only when slot 11
/// (`IsFinished` 0x006C51E0) or slot 12 (`IsInterruptible` 0x006C58C0, with the stack not empty) answers true; a load
/// under way answers false to both, so a stack mode's request waits on the stack and a base mode's in the base slot
/// until the load ends, and the stack is taken first.
#[test]
fn a_request_made_in_a_load_waits_for_the_loads_end() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    assert!(world.takes_base_request_now(), "a base mode gives way to any request");
    world.begin_loading(7);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(!world.takes_request_now(), "the load takes none");
    world.ask_and_take(GameMode::Movie, false);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Loading,
        "neither is taken during the load"
    );
    // The load's end: the stack first (the movie), the base slot after.
    world.leave_loading();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    assert!(!world.interface().loading.active);
}

/// A conversation request for `file`, as a script's StartConversation files it.
fn conversation_request(file: &str) -> crate::gui::ConversationRequest {
    crate::gui::ConversationRequest {
        file: file.into(),
        ..Default::default()
    }
}

/// `GameModeDialog::AcceptData` (0x0068FDA0) answering false (no conversation in the data, 0x0068FDBE): the controller
/// does not switch, and a conversation asked in explore leaves the mode as it was, with no event 60.
#[test]
fn accept_data_0x0068fda0_refused_switches_no_mode() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    told(&mut world);
    world.ask_conversation(conversation_request("gone"));
    let mut host = Conversations {
        refuse: vec!["gone"],
        ..Default::default()
    };
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["gone"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(told(&mut world).is_empty());
    assert!(world.game_mode_controller().requests().is_empty());
}

/// `AcceptData` (0x0068FDA0) answering true (`Conversation::Start` accepted it, 0x0068FE3A): the take's switch to
/// dialogue mode (4), forced, its event 60 telling the mode left.
#[test]
fn accept_data_0x0068fda0_accepted_enters_dialogue_mode() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    told(&mut world);
    world.ask_conversation(conversation_request("talk"));
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Explore,
        "asked, not yet taken"
    );
    let mut host = Conversations::default();
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["talk"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert_eq!(
        told(&mut world),
        [(GAMEMODE_CHANGE, GameMode::Dialog, vec![GameMode::Explore])]
    );
}

/// A conversation asked during a cut waits on the queue (the cut takes no request until it is finished, `IsFinished`
/// 0x006922D0) and is offered to the dialogue mode's acceptance at the cut's end, before the base request: accepted, it
/// follows the cut directly.
#[test]
fn accept_data_0x0068fda0_takes_a_request_off_the_queue_at_a_cuts_end() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    world.ask_conversation(crate::gui::ConversationRequest {
        file: "slides".into(),
        forced: true,
        ..Default::default()
    });
    let mut host = Conversations::default();
    world.update_game_mode(&mut host);
    assert!(host.offered.is_empty(), "it waits for the cut");
    assert!(world.mark_cutscene_finished());
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["slides"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert_eq!(
        told(&mut world),
        [(GAMEMODE_CHANGE, GameMode::Dialog, vec![GameMode::Cutscene])]
    );
}

/// A refusal of a conversation taken off the queue (an ambient opening, or none, 0x0068FE33 false): the take drops it
/// and goes on to the next request on the queue, here a second conversation, accepted in the same take.
#[test]
fn accept_data_0x0068fda0_refused_off_the_queue_takes_the_next() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    world.ask_conversation(conversation_request("bark"));
    world.ask_conversation(conversation_request("talk"));
    assert!(world.mark_cutscene_finished());
    let mut host = Conversations {
        refuse: vec!["bark"],
        ..Default::default()
    };
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["bark", "talk"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert_eq!(
        told(&mut world),
        [(GAMEMODE_CHANGE, GameMode::Dialog, vec![GameMode::Cutscene])]
    );
}

/// `GameModeDialog::EndConversation` (0x0068F640): the mode's own conversation gone ambient marks the mode finished
/// (`MarkFinished` 0x0068D810 at 0x0068F6A2), so the controller's take leaves dialogue mode for the mode asked during
/// it, and with nothing asked for the standing base slot.
#[test]
fn end_conversation_0x0068f640_finished_mode_is_left_for_the_next_request() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Dialog, true);
    world.ask_and_take(GameMode::Pregame, false);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![GameMode::Dialog])]);
    // The start menu is interruptible: a conversation asked there is taken, and its end goes to the standing base.
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(told(&mut world), [(change, GameMode::Explore, vec![GameMode::Dialog])]);
}

/// Conversations and cuts share the controller's one queue (#367 review 1.5): first in, first out across them, a
/// conversation asked during a cut taken at the cut's end with no explore between, one that `Conversation::Start`
/// refuses (0x0068FDA0) dropped with no switch and the take going on to the next.
#[test]
fn conversations_and_modes_share_one_queue() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Cutscene, true);
    told(&mut world);
    world.ask_conversation(conversation_request("first"));
    world.ask_and_take(GameMode::Pregame, false);
    world.ask_conversation(conversation_request("second"));
    assert!(world.mark_cutscene_finished());
    let mut host = Conversations {
        refuse: vec!["first"],
        ..Default::default()
    };
    world.update_game_mode(&mut host);
    // The oldest request first: a conversation, refused, so the take goes on to the mode asked next.
    assert_eq!(host.offered, ["first"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(
        told(&mut world),
        [(change, GameMode::Pregame, vec![GameMode::Cutscene])]
    );
    // The second waited behind, and the pregame mode's enter dropped it (`ClearRequests`, 0x00641EA7).
    assert!(world.game_mode_controller().requests().is_empty());
    // One conversation waits for the one playing, and accepted enters mode 4 again once that one is finished (the first
    // asked at the start menu, which is interruptible).
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    world.ask_conversation(conversation_request("third"));
    let mut host = Conversations::default();
    world.update_game_mode(&mut host);
    assert!(host.offered.is_empty(), "a conversation waits for the one playing");
    assert!(world.mark_dialogue_finished());
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["third"]);
    assert_eq!(told(&mut world), [(change, GameMode::Dialog, vec![GameMode::Dialog])]);
    // Asked in explore, the next update takes it.
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    world.ask_conversation(conversation_request("fourth"));
    world.update_game_mode(&mut host);
    assert_eq!(host.offered, ["third", "fourth"]);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
}

/// A conversation takes no request until it is over (GameModeDialog's slots 10 and 12 false, 11 its +0x2BC; the
/// controller's take 0x00640C60): ShowStartMenu's unforced GM_PREGAME asked from the epilogue's last reply waits on the
/// stack, and the conversation's end takes it before the base slot (event 60: 8, 4), so the host sees mode 8 and goes
/// to the credits (#251). A base request made meanwhile is filed and waits; with nothing on the stack the end takes it.
#[test]
fn a_request_made_in_a_conversation_waits_for_its_end() {
    let mut world = World::default();
    let change = GAMEMODE_CHANGE;
    world.ask_and_take(GameMode::Explore, true);
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    assert!(
        !world.takes_request_now(),
        "the conversation takes no request until it ends"
    );
    let (log, _) = run(&mut world, vec![int(1), action(SHOW_START_MENU, 1), Op::Retn]);
    assert_eq!(log, ["gui: start menu, credits first"]);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Dialog,
        "the conversation holds the mode"
    );
    assert!(told(&mut world).is_empty());
    // The conversation's end (the host's: dialogue.rs).
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Dialog);
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![GameMode::Dialog])]);
    assert!(world.game_mode_controller().requests().is_empty());
    assert_eq!(
        world.game_mode_controller().base_request_mode(),
        GameMode::Combat,
        "the base slot is kept"
    );
    // A conversation with only a base request filed: its end goes to the base asked meanwhile (combat). The start menu
    // is interruptible, so the conversation asked there is taken.
    world.ask_and_take(GameMode::Dialog, true);
    world.ask_and_take(GameMode::Combat, false);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Dialog])]);
    // Nothing filed: back to the standing base; leaving again is nothing.
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    world.leave_dialogue();
    assert_eq!(told(&mut world), [(change, GameMode::Combat, vec![GameMode::Dialog])]);
    world.leave_dialogue();
    assert!(told(&mut world).is_empty());
    // A cutscene a reply loads (LoadCutscene's forced 5) waits too, its cut with it, and so does a request for the
    // conversation's own mode: at the end the unforced 4 is dropped (the same mode) and the take goes on to the next,
    // the cut, handed to the host as the mode is entered (event 60: 5, 4); the request behind it stays for the cut's
    // end, which takes it before the base slot.
    world.ask_and_take(GameMode::Dialog, true);
    told(&mut world);
    let cut = GameMode::Cutscene;
    world.ask_and_take(GameMode::Dialog, false);
    world.load_cutscene("intro_cutscene".into(), vec![("ALISTAIR".into(), 7)]);
    world.ask_and_take(GameMode::Pregame, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Dialog);
    assert!(
        world.conversation_state().cutscene_mode.request().is_none(),
        "the cut waits for the conversation's end"
    );
    assert!(!world.world_held());
    world.leave_dialogue();
    assert_eq!(world.game_mode_controller().mode(), cut);
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("intro_cutscene")
    );
    assert_eq!(
        world.conversation_state().cutscene_mode.request().unwrap().pairs,
        [("ALISTAIR".to_owned(), 7)]
    );
    assert!(world.world_held());
    assert_eq!(told(&mut world), [(change, cut, vec![GameMode::Dialog])]);
    assert_eq!(world.game_mode_controller().requests().len(), 1);
    world.leave_cutscene();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(told(&mut world), [(change, GameMode::Pregame, vec![cut])]);
    // Outside a conversation the cut is the host's at once.
    let mut world = World::default();
    world.load_cutscene("other".into(), Vec::new());
    world.tick(world.clock().now); // the controller's update takes it (0x00641F9A)
    assert_eq!(world.game_mode_controller().mode(), cut);
    assert_eq!(
        world
            .conversation_state()
            .cutscene_mode
            .request()
            .map(|r| r.name.as_str()),
        Some("other")
    );
}

/// `GameModeCharGen::IsInterruptible` (0x00719260, the CMP at 0x00719262): character creation takes a request filed on
/// the stack while its finished byte is clear, and not once it is finished, which `IsFinished` (0x00719250) takes
/// instead. The byte is set by `SetFinished` (0x00719290) and cleared by each enter (0x0071956A).
#[test]
fn game_mode_chargen_is_interruptible_lets_the_controller_take_a_request() {
    let mut world = World::default();
    world.ask_and_take(GameMode::CharGen, true);
    assert_eq!(world.game_mode_controller().mode(), GameMode::CharGen);
    assert!(
        !world.interface().chargen.finished,
        "the enter clears the finished byte"
    );
    world.set_game_mode(GameMode::Movie, false);
    assert!(world.takes_request_now(), "interruptible with a request on the stack");
    world.game_mode_controller_mut().clear_requests();
    assert!(!world.takes_request_now(), "interruptible but nothing waits");

    // `SetFinished` (0x00719290) sets the byte: `SETZ` answers false from then on.
    assert!(world.interface().chargen.is_interruptible());
    assert!(world.finish_chargen(true));
    assert!(
        !world.interface().chargen.is_interruptible(),
        "finished: not interruptible"
    );
    // A finished mode takes nothing as interruptible; slot 11 alone takes it.
    assert!(!GameMode::CharGen.take_request(false, world.interface().chargen.is_interruptible(), true));
    // The enter clears the byte again (0x0071956A), so the mode is interruptible again.
    world.ask_and_take(GameMode::CharGen, true);
    assert!(
        world.interface().chargen.is_interruptible(),
        "entered again: interruptible"
    );
}

/// `GameModeCharGen::IsFinished` (0x00719250, `MOV AL, [ECX + 0x86]`) answers the mode's finished byte as it is: clear
/// after the enter (0x0071956A), so the take's gate (`TakeRequest` 0x00640C60, slot 11 at 0x00640C92) does not take a
/// request on its word; set by `SetFinished` (0x00719290, through the full screen's finish), so the gate takes it, with
/// or without a request on the stack, though the mode is no longer interruptible.
#[test]
fn game_mode_chargen_is_finished_answers_the_finished_byte() {
    let mut world = World::default();
    world.ask_and_take(GameMode::CharGen, true);
    assert!(!world.interface().chargen.finished);
    assert!(!world.takes_request_now(), "not finished, nothing on the stack");

    assert!(world.finish_chargen(true));
    assert!(world.interface().chargen.finished);
    assert!(!world.interface().chargen.is_interruptible());
    assert!(world.takes_request_now(), "finished: taken with nothing on the stack");
    world.set_game_mode(GameMode::Movie, false);
    assert!(world.takes_request_now(), "finished: taken with a request on the stack");
    world.tick(0.0);
    assert_eq!(
        world.game_mode_controller().mode(),
        GameMode::Movie,
        "the stack's request is taken first"
    );
}

/// `GameModeLoading::IsInterruptible` (0x006C58C0, `MOV AL, [ECX+0x148]`) is the loading mode's slot 12, which the
/// take's gate (`TakeRequest` 0x00640C60, 0x00640CAE and 0x00640CC1) asks of a mode not finished: with the byte set, a
/// request waiting on the stack is taken during the load; with it clear, the request waits. With the stack empty the
/// base slot still waits.
#[test]
fn game_mode_loading_is_interruptible_lets_the_take_have_a_stacked_request() {
    /// Fixture: a load's request kind.
    const FIXTURE_KIND: i32 = 7;
    let mut world = World::default();
    world.begin_loading(FIXTURE_KIND);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(!world.interface().loading.is_finished());

    world.set_game_mode(GameMode::Movie, false);
    assert!(!world.game_mode_controller().requests().is_empty());
    assert!(!world.takes_request_now(), "the byte clear: the request waits");

    world.interface_mut().loading.interruptible = true;
    assert!(world.takes_request_now(), "interruptible with a request on the stack");
    assert!(
        !world.takes_base_request_now(),
        "interruptible alone does not take the base slot"
    );

    world.game_mode_controller_mut().clear_requests();
    assert!(!world.takes_request_now(), "interruptible but nothing waits");
}

/// `GameModeLoading::Enter` (0x006C5950) clears the interruptible byte (+0x148, the store at 0x006C5966).
#[test]
fn game_mode_loading_enter_clears_the_interruptible_byte() {
    let mut world = World::default();
    world.interface_mut().loading.interruptible = true;
    world.ask_and_take(GameMode::Loading, true);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert!(!world.interface().loading.interruptible);
}

/// `GameModeController::SetGameMode` (0x006414A0) switches nothing in the call: a base mode and a stack mode are both
/// filed, and the current mode stays until the controller's update takes them.
#[test]
fn set_game_mode_0x006414a0_switches_nothing_in_the_call() {
    let mut w = World::default();
    let before = w.game_mode_controller().mode();
    w.set_game_mode(GameMode::Combat, true);
    w.set_game_mode(GameMode::Movie, false);
    assert_eq!(w.game_mode_controller().mode(), before);
}

/// `SetGameMode` (0x006414A0): a base mode (slot +0x28, `JNZ` at 0x006414E4) is written to the base slot with its force
/// (0x00641666..0x00641672), replacing the request it held; the next take acts on the last one.
#[test]
fn set_game_mode_0x006414a0_files_a_base_mode_in_the_base_slot_replacing_the_last() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Combat, true);
    w.set_game_mode(GameMode::Dead, false);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force()
        ),
        (GameMode::Dead, false)
    );
    assert!(w.game_mode_controller().requests().is_empty());
    w.tick(1.0);
    assert_eq!(w.game_mode_controller().mode(), GameMode::Dead);
}

/// `SetGameMode` (0x006414A0): a base mode whose +0x68 byte is set (combat) turns saving off as it is asked for, before
/// any take (0x006416B2..0x006416C8); explore's leaves the flag as it was.
#[test]
fn set_game_mode_0x006414a0_turns_saving_off_for_a_no_saving_base_mode_at_once() {
    let mut w = World::default();
    w.interface_mut().saving_flag = true;
    w.set_game_mode(GameMode::Explore, false);
    assert!(w.interface().saving_flag);
    w.set_game_mode(GameMode::Combat, false);
    assert!(!w.interface().saving_flag);
    assert_ne!(w.game_mode_controller().mode(), GameMode::Combat, "not taken yet");
    w.set_game_mode(GameMode::Explore, false);
    assert!(!w.interface().saving_flag, "explore's request does not turn it back on");
    w.interface_mut().saving_flag = true;
    w.set_game_mode(GameMode::Dead, false);
    assert!(!w.interface().saving_flag, "dead's byte is set too");
}

/// `SetGameMode(-1, ...)` (0x006414A0): straight to the base slot's store (`JZ` at 0x006414CF), its force word with it
/// (0x00641672), replacing a waiting request's force; no saving test (0x006416AA), nothing on the stack.
#[test]
fn set_game_mode_0x006414a0_files_minus_one_with_its_force_in_the_base_slot() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Combat, true);
    w.interface_mut().saving_flag = true;
    w.set_game_mode(GameMode::Invalid, false);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force()
        ),
        (GameMode::Invalid, false)
    );
    assert!(w.interface().saving_flag);
    assert!(w.game_mode_controller().requests().is_empty());
}

/// `SetGameMode` (0x006414A0): a mode that is no base mode goes on the controller's stack with its force
/// (`InsertRequest` at 0x006415B6), and the base slot is left as it was.
#[test]
fn set_game_mode_0x006414a0_puts_a_stack_mode_on_the_stack_leaving_the_base_slot() {
    let mut w = World::default();
    let base = (
        w.game_mode_controller().base_request_mode(),
        w.game_mode_controller().base_request_force(),
    );
    w.set_game_mode(GameMode::PartyPicker, true);
    assert_eq!(
        (
            w.game_mode_controller().base_request_mode(),
            w.game_mode_controller().base_request_force(),
        ),
        base
    );
    let filed: Vec<_> = w
        .game_mode_controller()
        .requests()
        .iter()
        .map(|r| (r.mode, r.force))
        .collect();
    assert_eq!(filed, [(GameMode::PartyPicker, true)]);
}

/// `SetGameMode` (0x006414A0) files with `InsertRequest(request, 0)` (0x00641220: at the front of a non-empty stack)
/// and the take reads the back, so the stack is first in, first out: the first asked is the first taken.
#[test]
fn set_game_mode_0x006414a0_stack_requests_are_taken_first_in_first_out() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Movie, false);
    w.set_game_mode(GameMode::Pregame, false);
    let order: Vec<_> = w.game_mode_controller().requests().iter().map(|r| r.mode).collect();
    assert_eq!(order, [GameMode::Movie, GameMode::Pregame]);
}

/// A world in a conversation (which takes no request until it is over) with an empty stack.
fn in_dialogue_with_an_empty_stack() -> World {
    let mut w = World::default();
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    w.game_mode_controller_mut().clear_requests();
    w
}

/// `InsertRequest` (0x00641220) on an empty stack (no storage, `JZ` at 0x0064122D): `push_back` (0x00641285) files the
/// request, and it is the one the take hands over.
#[test]
fn insert_request_0x00641220_files_a_request_on_an_empty_stack() {
    let mut w = in_dialogue_with_an_empty_stack();
    w.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| r.mode)
            .collect::<Vec<_>>(),
        [GameMode::PartyPicker]
    );
    w.leave_dialogue();
    assert_eq!(w.game_mode_controller().mode(), GameMode::PartyPicker);
    assert!(w.game_mode_controller().requests().is_empty());
}

/// `InsertRequest(request, 0)` (0x00641220) puts a request in front of those waiting (`insert` at begin, 0x00641270),
/// and the take reads the back: the first asked is the first taken, the later one left waiting.
#[test]
fn insert_request_0x00641220_the_first_asked_is_the_first_taken() {
    for (first, second) in [
        (GameMode::PartyPicker, GameMode::Gui),
        (GameMode::Gui, GameMode::PartyPicker),
    ] {
        let mut w = in_dialogue_with_an_empty_stack();
        w.set_game_mode(first, false);
        w.set_game_mode(second, false);
        w.leave_dialogue();
        assert_eq!(w.game_mode_controller().mode(), first);
        assert_eq!(
            w.game_mode_controller()
                .requests()
                .iter()
                .map(|r| r.mode)
                .collect::<Vec<_>>(),
            [second]
        );
    }
}

/// `InsertRequest` (0x00641220) only inserts: a request for a mode already waiting is filed beside it, none is
/// replaced.
#[test]
fn insert_request_0x00641220_never_drops_a_waiting_request() {
    let mut w = in_dialogue_with_an_empty_stack();
    for n in 1..=3 {
        w.set_game_mode(GameMode::Gui, false);
        assert_eq!(w.game_mode_controller().requests().len(), n);
    }
    w.set_game_mode(GameMode::Gui, true);
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| r.force)
            .collect::<Vec<_>>(),
        [false, false, false, true]
    );
}

/// `InsertRequest` (0x00641220) files the request whole (its pointer handed to `insert`/`push_back`, 0x00641262,
/// 0x0064127E): its force and its data are those it was asked with, and a cut's data reaches the take.
#[test]
fn insert_request_0x00641220_keeps_the_request_whole() {
    let mut w = in_dialogue_with_an_empty_stack();
    w.set_game_mode(GameMode::Gui, true);
    w.set_game_mode(GameMode::PartyPicker, false);
    assert_eq!(
        w.game_mode_controller()
            .requests()
            .iter()
            .map(|r| (r.mode, r.force))
            .collect::<Vec<_>>(),
        [(GameMode::Gui, true), (GameMode::PartyPicker, false)]
    );
    let mut w = in_dialogue_with_an_empty_stack();
    w.load_cutscene("a_cut".into(), vec![("ALISTAIR".into(), 7)]);
    w.leave_dialogue();
    assert_eq!(w.game_mode_controller().mode(), GameMode::Cutscene);
    assert_eq!(
        w.conversation_state().cutscene_mode.request().map(|r| r.name.as_str()),
        Some("a_cut")
    );
    assert_eq!(
        w.conversation_state().cutscene_mode.request().unwrap().pairs,
        [("ALISTAIR".to_owned(), 7)]
    );
}
