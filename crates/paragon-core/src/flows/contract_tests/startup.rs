//! Startup and load requests across real frame boundaries; the host owns movie playback and module construction.

use crate::frame::{HostPart, OpenHost, walk_frame};
use crate::game_modes::game_mode_controller::NoHost;
use crate::game_modes::game_mode_loading::LoadRoutine;
use crate::gui::GameMode;
use crate::world::World;

/// Walk a frame and observe the mode already installed when the switch's host work runs.
fn frame(world: &mut World, elapsed: f64) -> GameMode {
    let mut mode = GameMode::Invalid;
    let mut f = crate::scripting::delivery::functions(world);
    walk_frame(&mut f, &mut NoHost, elapsed, 0.016, &OpenHost, &mut |f, part| {
        if part == HostPart::Switched {
            mode = f.game.world.game_mode_controller().mode();
        }
    });
    mode
}

/// Startup requests Movie (PlayStartupMovies 0x006DC835 -> PlayMovie 0x006DC6D0). Finish clears active and the
/// return flag (0x006DC0F9, 0x006DC102), asks Pregame once (0x006DC111), and SwitchMode takes it at the next frame
/// head (0x00641F9A). A subsequent new game requests Loading, whose AcceptData is 0x006C6D90.
#[test]
fn startup_finishes_once_then_the_start_menu_can_request_a_new_game() {
    let mut world = World::default();
    assert!(world.play_startup_movies(&["intro.bik".into()]));
    assert_eq!(frame(&mut world, 0.016), GameMode::Movie);
    assert!(world.interface().movie.active);
    world.finish_movie(); // The host reports that its startup queue is empty.
    assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    let waiting = world.game_mode_controller().requests().len();
    assert_eq!(waiting, 1);
    world.finish_movie();
    assert_eq!(world.game_mode_controller().requests().len(), waiting);
    assert_eq!(frame(&mut world, 0.032), GameMode::Pregame);
    assert!(!world.interface().movie.return_to_start_menu);
    world.ask_new_game();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
    assert_eq!(frame(&mut world, 0.048), GameMode::Loading);
    assert_eq!(world.loading_routine(), Some(LoadRoutine::GameLoad));
    assert!(!world.save_marks().loaded_from_save());
}

/// PlayStartupMovies refuses disabled playback or an empty queue (0x006DC730); its caller branches on the result
/// at 0x005DD5E4 and calls ReturnToStartMenu at 0x005DD5EA, without entering Movie first.
#[test]
fn skipped_startup_goes_directly_to_the_start_menu_at_the_next_frame() {
    for (disabled, names) in [(false, Vec::new()), (true, vec!["intro.bik".to_owned()])] {
        let mut world = World::default();
        world.interface_mut().movie.disabled = disabled;
        assert!(!world.play_startup_movies(&names));
        assert!(!world.interface().movie.active);
        world.return_to_start_menu(false);
        assert_eq!(frame(&mut world, 0.016), GameMode::Pregame);
        assert!(!world.interface().movie.return_to_start_menu);
    }
}

/// UnloadModule deletes the old module and clears its events (0x005D6A78, 0x005D6A8A), leaving the app's
/// controller and loading data intact. A mode request arriving during loading remains queued until IsFinished
/// (0x006C51E0) allows TakeRequest (0x00640C60) at the next SwitchMode (0x00641F9A).
#[test]
fn module_replacement_keeps_the_load_and_defers_a_waiting_mode_until_it_finishes() {
    let mut world = World::default();
    world.ask_game_load();
    assert_eq!(frame(&mut world, 0.016), GameMode::Loading);
    let routine = Some(LoadRoutine::GameLoad);
    assert_eq!(world.loading_routine(), routine);
    assert!(world.save_marks().loaded_from_save());
    world.set_game_mode(GameMode::PartyPicker, false);
    world.add_event_now(world.hero(), crate::scripting::events::EventData::new(0x7F));
    assert_eq!(world.queue_len(), 1);
    world.unload_module(World::default());
    assert_eq!(world.loading_routine(), routine);
    assert!(world.save_marks().loaded_from_save());
    assert_eq!(world.queue_len(), 0, "the old module's event cannot reach the new one");
    assert_eq!(frame(&mut world, 0.032), GameMode::Loading);
    world.mark_loading_finished();
    assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
    assert_eq!(frame(&mut world, 0.048), GameMode::PartyPicker);
}

/// DoAreaTransition queues Loading with arrival data (0x00600B9F); SetGameMode finds a queued transition
/// (0x00641534..0x0064159D) and replaces its data. TakeRequest waits for Dialog's IsFinished; AcceptData copies the
/// surviving arrival at 0x006C6E56, and Update calls the transition routine at 0x006C971D -> 0x006C7380.
#[test]
fn an_area_transition_waits_for_dialogue_and_uses_the_latest_arrival() {
    let mut world = World::default();
    world.ask_and_take(GameMode::Dialog, true);
    let hero = world.hero();
    world.ask_area_transition("first", "old_wp", hero);
    world.ask_area_transition("second", "new_wp", hero);
    assert_eq!(frame(&mut world, 0.016), GameMode::Dialog);
    assert!(world.mark_dialogue_finished());
    assert_eq!(frame(&mut world, 0.032), GameMode::Loading);
    let Some(LoadRoutine::AreaTransition(arrival)) = world.loading_routine() else {
        panic!("the accepted arrival selects the transition routine");
    };
    assert_eq!(arrival.area, "second");
    assert_eq!(arrival.waypoint, "new_wp");
    assert_eq!(arrival.caller, hero);
}
