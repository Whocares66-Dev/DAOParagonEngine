//! The game modes' requirements: what each mode's enter and leave do (the pause a mode keeps, the saving flag, the
//! explore mode's party and training rules, the area slots a scene lets go, the movie's finish).

use super::*;
use crate::gui::sound::SoundRequest;
use crate::save::ask::{SaveAsked, SaveKind};
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::tests_support::ask_conversation;

/// A world in `start` entered over a game paused as `paused` says.
fn entered_over(start: GameMode, paused: bool) -> World {
    let mut w = world();
    assert!(w.set_paused(paused));
    enter(&mut w, start);
    w
}

/// A case of a mode that keeps the pause: whether the game was paused when it was entered, paused while it lasts,
/// paused after its leave.
struct Pause {
    case: &'static str,
    paused_before: bool,
    during: bool,
    after: bool,
}

/// When the GUI mode is left, the GUI mode shall immediately unpause the game only if it was not paused when the mode
/// was entered. [GameModeGUI::Enter 0x007187D0: +0x94 at 0x00718869; GameModeGUI::Leave 0x007188C0 at 0x007189A4]
#[test]
fn a_panel_unpauses_on_leaving_only_if_the_game_was_not_paused_before() {
    #[rustfmt::skip]
    let cases = [
        Pause { case: "entered unpaused, paused by the host", paused_before: false, during: true, after: false },
        Pause { case: "entered paused", paused_before: true, during: true, after: true },
    ];
    for Pause {
        case,
        paused_before,
        during,
        after,
    } in cases
    {
        let mut w = entered_over(GameMode::Gui, paused_before);
        // The pause over a panel is the host's (scene_host.rs), the GUI mode keeping only what it found.
        assert!(w.set_paused(during));
        assert!(w.finish_gui_mode());
        w.update_game_mode(&mut NoHost);
        assert_eq!(mode(&w), GameMode::Explore, "{case}");
        assert_eq!(w.paused(), after, "{case}");
    }
}

/// When a panel is opened while the GUI mode is current, the GUI mode shall never be entered again: no event 60, and
/// the pause it kept at its first enter stands. [SetFullScreenGUIMessage 0x0060B260; TakeRequest 0x00640C60: the drop
/// at 0x00640D45]
#[test]
fn a_second_panel_is_no_second_enter() {
    let mut w = entered_over(GameMode::Gui, false);
    due_events(&mut w);
    assert!(w.set_paused(true));
    w.ask_gui_mode();
    update(&mut w, 1.0);
    assert!(mode_changes(&due_events(&mut w)).is_empty());
    assert!(w.finish_gui_mode());
    update(&mut w, 2.0);
    assert!(!w.paused(), "the first enter's record: entered unpaused");
}

/// When the character creation mode is entered, it shall immediately pause the game, and on leaving unpause it only if
/// it was not paused when entered. [GameModeCharGen::Enter 0x00719540; GameModeCharGen::Leave 0x00719690]
#[test]
fn character_creation_pauses_the_game_and_unpauses_on_leaving_only_if_it_was_not_paused() {
    #[rustfmt::skip]
    let cases = [
        Pause { case: "entered unpaused", paused_before: false, during: true, after: false },
        Pause { case: "entered paused", paused_before: true, during: true, after: true },
    ];
    for Pause {
        case,
        paused_before,
        during,
        after,
    } in cases
    {
        let mut w = entered_over(GameMode::CharGen, paused_before);
        assert_eq!(w.paused(), during, "{case}: while it lasts");
        assert!(w.finish_chargen(true));
        update(&mut w, 1.0);
        assert_eq!(mode(&w), GameMode::Explore, "{case}");
        assert_eq!(w.paused(), after, "{case}: after the leave");
    }
}

/// When a conversation is entered over a paused game, the dialogue mode shall immediately unpause it, and pause it again
/// when it is left. [GameModeDialog::Enter 0x0068FE40: SetPaused(0); GameModeDialog::Leave 0x006910D0: SetPaused(1)]
#[test]
fn a_conversation_entered_while_paused_runs_unpaused_and_the_pause_comes_back() {
    #[rustfmt::skip]
    let cases = [
        Pause { case: "entered paused", paused_before: true, during: false, after: true },
        Pause { case: "entered unpaused", paused_before: false, during: false, after: false },
    ];
    for Pause {
        case,
        paused_before,
        during,
        after,
    } in cases
    {
        let mut w = entered_over(GameMode::Dialog, paused_before);
        assert_eq!(w.paused(), during, "{case}: the conversation runs unpaused");
        end_conversation(&mut w, &mut Recorder::default());
        assert_eq!(mode(&w), GameMode::Explore, "{case}");
        assert_eq!(w.paused(), after, "{case}: after the leave");
    }
}

/// A case of a mode entered and the saving flag after its enter: on, off, or as it was.
struct Saving {
    entered: GameMode,
    from: GameMode,
    after: Option<bool>,
}

/// When a mode is entered, the mode's base shall immediately turn saving on for Explore, off for Combat, Dead, Dialog,
/// Cutscene, Pregame, Loading and Movie, and leave it for GUI, CharGen and PartyPicker. [GameMode::Enter 0x00694AE0:
/// +0x68 at 0x00694BB0, +0x69 at 0x00694BC8; the modes' constructors]
#[test]
fn entering_a_mode_sets_clears_or_leaves_the_saving_flag() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Saving { entered: Explore, from: Combat, after: Some(true) },
        Saving { entered: Combat, from: Explore, after: Some(false) },
        Saving { entered: Dead, from: Explore, after: Some(false) },
        Saving { entered: Dialog, from: Explore, after: Some(false) },
        Saving { entered: Cutscene, from: Explore, after: Some(false) },
        Saving { entered: Pregame, from: Explore, after: Some(false) },
        Saving { entered: Loading, from: Explore, after: Some(false) },
        Saving { entered: Movie, from: Explore, after: Some(false) },
        Saving { entered: Gui, from: Explore, after: None },
        Saving { entered: CharGen, from: Explore, after: None },
        Saving { entered: PartyPicker, from: Explore, after: None },
    ];
    for Saving { entered, from, after } in cases {
        for before in [false, true] {
            let mut w = world_in(from);
            w.interface_mut().saving_flag = before;
            enter(&mut w, entered);
            // A base mode's request turns the flag off at the ask already (`SetGameMode` 0x006416B6).
            let expected = after.unwrap_or(before);
            assert_eq!(w.interface().saving_flag, expected, "{entered:?} from {before}");
        }
    }
}

/// When Explore is entered, the explore mode shall immediately send each party member set to auto-level its level-up;
/// Combat's enter shall never. [GameModeExplore::Enter 0x0070E820: AutoLevelUpParty 0x0070D760 unless 1, at 0x0070E95E]
#[test]
fn entering_explore_auto_levels_the_party_and_entering_combat_does_not() {
    let mut w = world();
    let hero = w.hero();
    w.interface_mut().can_level_up.insert(hero);
    w.interface_mut().auto_level_up.insert(hero, 1);
    enter(&mut w, GameMode::Combat);
    assert!(w.interface().auto_level_requests.is_empty(), "combat");
    enter(&mut w, GameMode::Explore);
    assert_eq!(w.interface().auto_level_requests, [hero], "explore");
}

/// While the party's auto level-up walks its members, each member shall be tested when its turn comes, after the member
/// before it was sent its level-up: one that gained the level-up meanwhile is sent, one that lost it is passed over.
/// [GameModeExplore::AutoLevelUpParty 0x0070D760: the test inside its loop; GUICharGenBase::HandleMessage 0x007FCF60
/// delivers the event at once]
#[test]
fn the_auto_level_up_tests_each_member_when_its_turn_comes() {
    use crate::game::party::membership;
    use crate::gui::explore_targeting::auto_level_up_next;
    let mut w = world();
    let hero = w.hero();
    let area = w.place(hero).unwrap().area;
    let other = w.add(
        crate::world::state::object::ObjectType::Creature,
        "m",
        "m",
        area,
        crate::math::Vec3::ZERO,
    );
    membership::set_follower_state(&mut w, hero, membership::ACTIVE);
    membership::set_follower_state(&mut w, other, membership::ACTIVE);
    let order = membership::members(&w);
    assert_eq!(order.len(), 2, "fixture: a party of two");
    let (first, second) = (order[0], order[1]);
    for o in [first, second] {
        w.interface_mut().auto_level_up.insert(o, 1);
    }
    w.interface_mut().can_level_up.insert(first);
    assert_eq!(auto_level_up_next(&w, 0, 2), Some((1, first)));
    // The first member's level-up script gave the second its level-up: it is sent at its turn.
    w.interface_mut().can_level_up.insert(second);
    assert_eq!(auto_level_up_next(&w, 1, 2), Some((2, second)));
    // And took it away again: a walk from the same place passes it over.
    w.interface_mut().can_level_up.remove(&second);
    assert_eq!(auto_level_up_next(&w, 1, 2), None);
}

/// Fixture: a training session's number (the tutorial control's +0x88).
const SESSION: i32 = 3;

/// A case of the explore mode's enter: the mode entered, whether a training is under way, paused after.
struct Training {
    entered: GameMode,
    training: bool,
    paused: bool,
}

/// When Explore or Combat is entered with a training under way, the explore mode shall immediately pause the game;
/// with none it shall leave it running. [GameModeExplore::Enter 0x0070E820: +0x88 at 0x0070EA35, SetPaused(1, 0) at
/// 0x0070EA46; GameModeCombat::Enter 0x0076E5B0]
#[test]
fn entering_explore_or_combat_pauses_the_game_for_a_training_under_way() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Training { entered: Explore, training: true, paused: true },
        Training { entered: Combat, training: true, paused: true },
        Training { entered: Explore, training: false, paused: false },
        Training { entered: Combat, training: false, paused: false },
    ];
    for Training {
        entered,
        training,
        paused,
    } in cases
    {
        let mut w = world_in(if entered == Explore { Combat } else { Explore });
        w.interface_mut().training_mode = if training { SESSION } else { 0 };
        enter(&mut w, entered);
        assert_eq!(w.paused(), paused, "{entered:?}, training {training}");
    }
}

/// If the host unpauses while a training's pause stands, then the explore mode's pause shall refuse it: the game stays
/// paused. [GameModeExplore::Enter 0x0070E820: SetPaused with byPlayer 0; CClientExoApp::SetPaused 0x005D6780]
#[test]
fn a_trainings_pause_refuses_the_hosts_unpause() {
    let mut w = world_in(GameMode::Combat);
    w.interface_mut().training_mode = SESSION;
    enter(&mut w, GameMode::Explore);
    assert!(!w.set_paused(false));
    assert!(w.paused());
}

/// When Explore or Combat is entered, the explore mode shall immediately turn the tutorials on, whatever turned them
/// off. [GameModeExplore::Enter 0x0070E820: TutorialControl::SetEnabled(1) at 0x0070E89C]
#[test]
fn entering_explore_or_combat_turns_the_tutorials_on() {
    let mut w = world();
    for entered in [GameMode::Combat, GameMode::Explore] {
        w.interface_mut().tutorials.enabled = false;
        enter(&mut w, entered);
        assert!(w.interface().tutorials.enabled, "{entered:?}");
    }
}

/// A case of Explore left for a load: the load asked, the tutorials after.
struct Tutorials {
    case: &'static str,
    load: fn(&mut World),
    enabled: bool,
}

/// When Explore is left for the loading mode, the explore mode shall immediately turn the tutorials off unless the load
/// is a save. [GameModeExplore::Leave 0x00711480: the kind 3 test at 0x007114D1]
#[test]
fn leaving_explore_for_a_load_turns_the_tutorials_off_unless_it_is_a_save() {
    #[rustfmt::skip]
    let cases = [
        Tutorials { case: "an area transition", load: |w| w.ask_area_transition("a", "w", OBJECT_INVALID), enabled: false },
        Tutorials { case: "a saved game's load", load: |w| w.ask_game_load(), enabled: false },
        Tutorials { case: "a save", load: |w| w.ask_save(SaveAsked { kind: SaveKind::Manual, slot: 1, description: String::new() }), enabled: true },
    ];
    for Tutorials { case, load, enabled } in cases {
        let mut w = world();
        w.interface_mut().tutorials.enabled = true;
        load(&mut w);
        update(&mut w, 1.0);
        assert_eq!(mode(&w), GameMode::Loading, "{case}");
        assert_eq!(w.interface().tutorials.enabled, enabled, "{case}");
    }
}

/// A case of a mode entered: how, and whether its enter lets the party's area slots go.
struct Slots {
    case: &'static str,
    start: GameMode,
    entered: fn(&mut World),
    released: bool,
}

/// When a conversation or a cut is entered, the dialogue or cutscene mode shall immediately let the party's area slots
/// go, at each enter, a cut following a cut too; Explore's enter shall never. [CCParty::RemoveMembersAreaEntries
/// 0x006300B0 at GameModeCutscene::Enter 0x00692BFA and GameModeDialog::Enter 0x0068FE40]
#[test]
fn a_scenes_enter_lets_the_partys_area_slots_go() {
    use GameMode::*;
    #[rustfmt::skip]
    let cases = [
        Slots { case: "explore", start: Combat, entered: |w| enter(w, Explore), released: false },
        Slots { case: "a cut", start: Explore, entered: |w| enter(w, Cutscene), released: true },
        Slots { case: "a conversation", start: Explore, entered: |w| enter(w, Dialog), released: true },
        Slots { case: "explore after a cut", start: Cutscene, entered: |w| { assert!(w.mark_cutscene_finished()); w.update_game_mode(&mut NoHost); }, released: false },
        Slots { case: "a cut following a cut", start: Cutscene, entered: |w| { w.load_cutscene("second".into(), Vec::new()); assert!(w.mark_cutscene_finished()); w.update_game_mode(&mut NoHost); }, released: true },
    ];
    for Slots {
        case,
        start,
        entered,
        released,
    } in cases
    {
        let mut w = world_in(start);
        area_slots_released(&mut w);
        entered(&mut w);
        assert_eq!(area_slots_released(&mut w), released, "{case}");
        assert!(!area_slots_released(&mut w), "{case}: taken once");
    }
}

/// If a conversation's end is reported in another mode, then the dialogue mode shall never be marked finished and the
/// controller's update takes requests as it does without it. [GameModeDialog::MarkFinished 0x0068D810: +0x2BC]
#[test]
fn only_the_dialogue_mode_is_marked_finished() {
    let mut w = world_in(GameMode::Movie);
    assert!(!w.mark_dialogue_finished());
    w.set_game_mode(GameMode::Gui, false);
    update(&mut w, 1.0);
    assert_eq!(mode(&w), GameMode::Movie, "the movie still plays");
    ask_conversation(&mut w);
    assert!(!w.dialogue_finished());
}

/// The movie's ducking stop, as the movie mode asks it.
fn stop_on_movie() -> SoundRequest {
    SoundRequest::Stop {
        event: crate::audio::ducking::ON_MOVIE.into(),
    }
}

/// When a movie's queue runs out, the movie mode shall immediately ask the OnMovie ducking stopped, at each call.
/// [GameModeMovie::Finish 0x006DC040: ForScript_StopSound at 0x006DC0DC; GameModeMovie::Update 0x006DC200]
#[test]
fn a_finished_movie_stops_the_ducking_at_each_call() {
    let mut w = world_in(GameMode::Movie);
    w.forget_told::<crate::gui::sound::SoundRequest>();
    w.finish_movie();
    w.finish_movie();
    assert_eq!(
        w.told::<crate::gui::sound::SoundRequest>(),
        [stop_on_movie(), stop_on_movie()]
    );
}

/// A case of a movie's finish: whether the start-up list asked for it, paused before, the requests filed after.
struct StartUp {
    case: &'static str,
    start_up: bool,
    paused_after: bool,
    filed: &'static [GameMode],
}

/// When a movie the start-up list asked for finishes, the movie mode shall immediately unpause and file the front end
/// unforced, once; any other movie's finish shall file nothing. [GameModeMovie::Finish 0x006DC040: +0x98 at 0x006DC102,
/// ReturnToStartMenu(0) at 0x006DC111; SetGameMode at 0x005DD51F]
#[test]
fn a_start_up_movie_returns_to_the_start_menu_once() {
    #[rustfmt::skip]
    let cases = [
        StartUp { case: "the start-up list's", start_up: true, paused_after: false, filed: &[GameMode::Pregame] },
        StartUp { case: "another movie", start_up: false, paused_after: true, filed: &[] },
    ];
    for StartUp {
        case,
        start_up,
        paused_after,
        filed,
    } in cases
    {
        let mut w = world_in(GameMode::Movie);
        w.interface_mut().movie.return_to_start_menu = start_up;
        assert!(w.set_paused(true));
        w.interface_mut().pregame_scene = 7;
        w.finish_movie();
        w.finish_movie();
        assert_eq!(w.paused(), paused_after, "{case}");
        assert_eq!(waiting(&w), filed, "{case}: filed once, not switched");
        assert!(w.game_mode_controller().requests().iter().all(|r| !r.force), "{case}");
        if start_up {
            assert_eq!(w.interface().pregame_scene, -1, "{case}: no scene");
            update(&mut w, 1.0);
            assert_eq!(mode(&w), GameMode::Pregame, "{case}");
        }
    }
}
