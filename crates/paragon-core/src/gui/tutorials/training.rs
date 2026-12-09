//! Training event delivery and the player pause exception.

use super::TutorialControl;
use crate::game::Game;
use crate::gui::views::Invoke;
use crate::scripting::commands::Functions;
use crate::world::World;

impl Functions<'_> {
    /// See [`send_training_event`].
    pub fn send_training_event(&mut self, kind: i32, event: Option<u64>) -> bool {
        send_training_event(&mut self.game, kind, event)
    }

    /// See [`user_set_paused`].
    pub fn user_set_paused(&mut self, paused: bool) -> bool {
        user_set_paused(&mut self.game, paused)
    }
}

/// `TutorialControl::SendEvent(kind, event)` (0x00693290) on the module's control. Past its gates
/// ([`TutorialControl::send_event`]) it asks for the controlled creature (0x005D5CC0) and sends nothing where there
/// is none (0x006932F8). Else the event, made with no creator and no target (`CScriptEvent::CScriptEvent`
/// 0x0069BAC0) and the mode as its int 0, is delivered at once on that creature to the script named
/// `genev_tutorial` (`CCObject::DeliverEventScript` 0x006985F0, which gives it the creature as its target): the
/// script has run, on the creature as its OBJECT_SELF, before the call returns. Whether it was delivered. A caller
/// holding only the world (`CCParty::SetSelection` 0x006368F0, at 0x00636B73) reaches it with the installed machine
/// ([`World::with_script_host`]).
pub fn send_training_event(game: &mut Game<'_>, kind: i32, event: Option<u64>) -> bool {
    let mode = game.world.interface().training_mode;
    let Some(mode) = game.world.interface().tutorials.send_event(mode, kind, event) else {
        return false;
    };
    let controlled = crate::game::party::selection::controlled(game.world.party_state());
    if game.world.get(controlled).is_none() {
        return false;
    }
    let mut posted = crate::scripting::events::EventData::new(kind);
    posted.data.set_ints(vec![mode]);
    if let Err(error) =
        crate::scripting::delivery::through_functions(game, |f| f.deliver(controlled, posted, TUTORIAL_EVENT_SCRIPT))
    {
        game.print(format!("training event {kind}: {error}"));
    }
    true
}

/// `CClientExoApp::SetPaused(paused, byPlayer = 1)` (0x005D6740), the one call that passes byPlayer
/// (`UserTogglePauseMessage`, 0x006403C7). The exe's one function differs by the flag in one test alone (`ev !=
/// 0x42d || byPlayer == paused` at 0x005D6780): in a training mode whose step waits for
/// `EVENT_TYPE_TRAINING_UNPAUSE` (1069, 0x42D), the player's unpause is let through after `SendEvent(1069, 0)`
/// (0x005D67CF), whatever that sent, its script run before the game goes on. That exception is made here, where a
/// script can run; every other case is [`crate::world::World::set_paused`]'s, byPlayer 0, which holds the rest of
/// the function once (the change-only drop, the training mode's refusal, the pause set).
pub fn user_set_paused(game: &mut Game<'_>, paused: bool) -> bool {
    let world = &*game.world;
    let waits_for_unpause = world.interface().training_session().is_some()
        && world
            .interface()
            .tutorials
            .waiting
            .is_some_and(|w| w.kind == crate::world::TRAINING_UNPAUSE);
    if !paused && world.paused() && waits_for_unpause {
        send_training_event(game, crate::world::TRAINING_UNPAUSE, None);
        game.world.apply_paused(paused, true);
        return true;
    }
    game.world.set_paused_by(paused, true)
}

/// The script `SendEvent` runs on the controlled creature.
pub const TUTORIAL_EVENT_SCRIPT: &str = "genev_tutorial";

/// The movie of scene 0x1E, the popup layer, the scene `RefreshPopup` calls into (the id pushed at 0x00693246).
pub(super) const POPUP_LAYER_MOVIE: &str = "popuplayer";

/// The object and the method `RefreshPopup` calls in that movie: `PopupLayer.RefreshTrainingTutorial` (the string at
/// 0x00B0E8B0, pushed at 0x00693221).
pub(super) const REFRESH_TRAINING_TUTORIAL: (&str, &str) = ("PopupLayer", "RefreshTrainingTutorial");

/// `TutorialControl::RefreshPopup` (0x006931E0): with a GUI system (`[ClientExoApp+0x158]`, tested at 0x0069320F), the
/// popup layer's movie (scene 0x1E) is told to run `PopupLayer.RefreshTrainingTutorial` with the empty string as its
/// one argument (0x00ADEF14; the system's slot +0x58, called at 0x0069324F): the [`Invoke`] told to the host, which
/// hands it to the movie; where no interface plays the movies nothing reads it.
pub fn refresh_popup(world: &mut World) {
    let (object, method) = REFRESH_TRAINING_TUTORIAL;
    world.tell(Invoke {
        argument: Some(String::new()),
        ..Invoke::new(POPUP_LAYER_MOVIE, object, method)
    });
}

impl TutorialControl {
    /// The gates of `TutorialControl::SendEvent` (0x00693290; DAOLib dev/PLOTS.md, "Training mode"): the argument is 0
    /// (None) or the one event waited for (+0xA0; 0x006932BE, 0x006932C6), a training mode is set (`mode`, the
    /// control's +0x88, not the step; 0x006932D3) and the event is the type waited for (+0x9C; 0x006932E3). The answer
    /// is the mode, the event's int; none where nothing is to be sent. The delivery is
    /// [`Functions::send_training_event`].
    pub fn send_event(&self, mode: i32, kind: i32, event: Option<u64>) -> Option<i32> {
        let w = self.waiting.filter(|w| mode != 0 && w.kind == kind)?;
        (event.is_none() || event == w.event).then_some(mode)
    }
}
