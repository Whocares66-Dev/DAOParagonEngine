use super::training::{POPUP_LAYER_MOVIE, REFRESH_TRAINING_TUTORIAL};
use super::{Tutorial, TutorialControl, Waiting};
use crate::gui::tutorials::user_set_paused;
use crate::gui::views::Invoke;
use crate::world::World;

fn training(mode: i32, kind: i32) -> World {
    let mut w = World::default();
    w.interface_mut().training_mode = mode;
    w.interface_mut().tutorials.waiting = Some(Waiting {
        step: 4,
        kind,
        event: None,
    });
    w.set_paused(true);
    w
}

/// SetPaused (0x005D6740): a training mode refuses every unpause, the player's too unless the step waits for 1069
/// (0x005D6780..0x005D67AF); the player's for that step goes on (its delivery: tests/tutorials.rs).
#[test]
fn a_training_mode_refuses_each_unpause_but_the_players_for_the_step_that_asks() {
    let mut w = training(2, 5);
    assert!(!w.set_paused(false));
    assert!(
        !user_set_paused(&mut crate::game::Game::new(&mut w, None, None), false),
        "the step does not wait for 1069"
    );
    assert!(w.paused());

    let mut w = training(2, 1069);
    assert!(!w.set_paused(false), "no script, load or screen unpauses");
    assert!(w.paused());
    assert!(user_set_paused(&mut crate::game::Game::new(&mut w, None, None), false));
    assert!(!w.paused());
}

/// `GameModeController::HandleMessage_UserTogglePauseMessage` (0x006403C0) as the host makes it: the paused byte
/// read (0x006403CF), its negation (0x006403D6 SETZ) asked of SetPaused with byPlayer 1 (0x006403C7 PUSH 0x1).
/// Whether the world took it, the host's clock following only then.
fn toggle(w: &mut World) -> bool {
    let pause = !w.paused();
    user_set_paused(&mut crate::game::Game::new(w, None, None), pause)
}

/// 0x006403D4-0x006403D6: a running game is asked to pause, and a pause is never refused (in a training mode too:
/// the refusal is only of an unpause, 0x005D6740); outside a training mode a paused game is asked to go on, and
/// does; each toggle reads the flag the last one left (0x006403CF), so two bring the game back where it was.
#[test]
fn user_toggle_pause_0x006403c0_pauses_a_running_game_and_unpauses_one_outside_training() {
    let mut w = World::default();
    assert!(!w.paused());
    assert!(toggle(&mut w));
    assert!(w.paused());
    assert!(toggle(&mut w));
    assert!(!w.paused(), "twice comes back");

    let mut w = World::default();
    w.interface_mut().training_mode = 2;
    assert!(toggle(&mut w));
    assert!(w.paused());

    let mut w = training(0, 5);
    assert!(w.paused());
    assert!(toggle(&mut w));
    assert!(!w.paused());
    assert!(toggle(&mut w));
    assert!(w.paused(), "twice comes back");
}

/// byPlayer 1 (0x006403C7) does not get past a training step that does not wait for 1069: the unpause is refused,
/// the popup refreshed (SetPaused 0x005D68F1), and the game stays paused.
#[test]
fn user_toggle_pause_0x006403c0_is_refused_by_a_training_step_not_waiting_for_the_unpause() {
    let mut w = training(2, crate::world::TRAINING_UNPAUSE + 1);
    assert!(!toggle(&mut w));
    assert!(w.paused());
    assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call()]);
}

/// The step waiting for 1069 takes the player's toggle: the game goes on, with nothing refreshed.
#[test]
fn user_toggle_pause_0x006403c0_goes_on_for_the_step_that_waits_for_the_unpause() {
    let mut w = training(2, crate::world::TRAINING_UNPAUSE);
    assert!(toggle(&mut w));
    assert!(!w.paused());
    assert!(w.told::<crate::gui::views::Invoke>().is_empty());
}

/// Pausing, an unpause of a game not paused, and any unpause outside a training mode are not the refusal's.
#[test]
fn outside_a_training_mode_the_unpause_goes_on() {
    let mut w = training(0, 1069);
    assert!(w.set_paused(false));
    assert!(!w.paused());
    let mut w = training(3, 5);
    w.set_paused(true);
    assert!(w.set_paused(true));
    user_set_paused(&mut crate::game::Game::new(&mut w, None, None), false);
    assert!(w.paused());
    let mut free = World::default();
    free.interface_mut().training_mode = 3;
    assert!(free.set_paused(false), "already unpaused: nothing to refuse");
}

/// The call RefreshPopup (0x006931E0) makes into the popup layer (scene 0x1E): `PopupLayer.RefreshTrainingTutorial`
/// with the empty string as its argument.
fn refresh_call() -> Invoke {
    let (object, method) = REFRESH_TRAINING_TUTORIAL;
    Invoke {
        argument: Some(String::new()),
        ..Invoke::new(POPUP_LAYER_MOVIE, object, method)
    }
}

/// SetPaused's refused unpause (0x005D68F1) runs RefreshPopup: one call into the popup layer each time, by any
/// caller, the player's own included when the step does not wait for 1069.
#[test]
fn a_refused_unpause_refreshes_the_training_popup_once() {
    let mut w = training(2, 5);
    assert!(!w.set_paused(false));
    assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call()]);
    assert!(!user_set_paused(&mut crate::game::Game::new(&mut w, None, None), false));
    assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call(), refresh_call()]);

    let mut w = training(2, 1069);
    assert!(!w.set_paused(false), "byPlayer 0 for the 1069 step is refused too");
    assert_eq!(w.told::<crate::gui::views::Invoke>(), [refresh_call()]);
}

/// RefreshPopup changes nothing but the call: the game stays paused, the tutorial control as it was.
#[test]
fn a_refresh_leaves_the_pause_and_the_tutorials_as_they_were() {
    let mut w = training(2, 5);
    w.interface_mut().tutorials.entries.push(Tutorial {
        title: 1,
        text: 2,
        codex: "tut".into(),
        allow_pausing: true,
    });
    w.interface_mut().tutorials.paused = true;
    let before = w.interface().tutorials.clone();
    assert!(!w.set_paused(false));
    assert!(w.paused());
    let after = &w.interface().tutorials;
    assert_eq!(after.entries, before.entries);
    assert_eq!(after.paused, before.paused);
    assert_eq!(after.waiting, before.waiting);
    assert_eq!(after.enabled, before.enabled);
    assert_eq!(w.told::<crate::gui::views::Invoke>().len(), 1);
}

/// An unpause let through (no training mode, or the player's for the 1069 step) and a call that changes nothing
/// (0x005D6757) do not reach RefreshPopup.
#[test]
fn an_unpause_let_through_or_a_call_that_changes_nothing_refreshes_nothing() {
    let mut w = training(0, 5);
    assert!(w.set_paused(false));
    assert!(w.told::<crate::gui::views::Invoke>().is_empty());

    let mut w = training(2, 1069);
    assert!(user_set_paused(&mut crate::game::Game::new(&mut w, None, None), false));
    assert!(w.told::<crate::gui::views::Invoke>().is_empty());

    let mut w = training(2, 5);
    assert!(w.set_paused(true), "already paused");
    assert!(user_set_paused(&mut crate::game::Game::new(&mut w, None, None), true));
    let mut free = World::default();
    free.interface_mut().training_mode = 2;
    assert!(free.set_paused(false), "already unpaused");
    assert!(w.told::<crate::gui::views::Invoke>().is_empty());
    assert!(free.told::<crate::gui::views::Invoke>().is_empty());
}

/// A training step hears only the event it waits for: its type, and its own event where one is named (SendEvent
/// 0x00693290).
#[test]
fn a_training_step_hears_only_its_event() {
    let mut c = TutorialControl::default();
    assert_eq!(c.send_event(2, 5, None), None);
    c.waiting = Some(Waiting {
        step: 3,
        kind: 5,
        event: Some(7),
    });
    // The event goes with the mode as its int, whatever the step.
    assert_eq!(c.send_event(2, 5, None), Some(2));
    assert_eq!(c.send_event(2, 5, Some(7)), Some(2));
    assert_eq!(c.send_event(2, 5, Some(8)), None);
    assert_eq!(c.send_event(2, 6, None), None);
    // No mode set: nothing is sent.
    assert_eq!(c.send_event(0, 5, None), None);
    c.waiting = Some(Waiting {
        step: 0,
        kind: 5,
        event: None,
    });
    assert_eq!(c.send_event(1, 5, None), Some(1));
}
