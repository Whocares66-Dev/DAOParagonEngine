//! The game-over screen: the game's deathscreen.gfx (scene 0x13, `GUIDeath`), up while the game is in GM_DEAD (2).
//!
//! What was taken from where (DAOLib dev/COMBAT.md, "GM_DEAD", lib-agent-2's reading of GameModeDead; the movie's
//! ActionScript, FFDec export of the install's deathscreen.gfx):
//! - The scripts put the game in GM_DEAD (player_core on the last member's death, SetDeathHint first; ShowDeathScreen
//!   sets CapturedOnDeath and the mode). Entering it rebuilds the save list and shows the scene with
//!   `GUIDeath.DeathHint`, the StrRef of SetDeathHint's row in its table (205 `deathhints`, or 272 `deathhintsrandom`);
//!   leaving it hides it. Saving is off in the mode; the world is not paused (perception stops, the rest goes on).
//! - The movie reads `Party.CapturedOnDeath` (the captured page, its OK) and counts `SaveLoad.SaveFileList` (Load last
//!   save and Load game are disabled with none). Load last save sends `SaveLoad.ResumeGame`; Load game hides the
//!   movie's contents and pushes SaveLoad in load mode over it; Quit sends
//!   `GameModeController.ShutDownToStartMenuMessage`; captured's OK sends
//!   `GameModeController.DeathResurrectPartyMessage`, which queues EVENT_TYPE_DEATH_RES_PARTY (61) to the module with
//!   the controlled creature as object 0 (module_core resurrects the party and goes back to explore). The rules (that
//!   message, saving being off in the mode) are paragon-core's `screens`; `CapturedOnDeath` is never cleared by the
//!   engine.
//!
//! The load screen shows the movie's contents again as it closes (SaveLoad's own `InvokeCallbackMessage DeathScreen
//! DeathScreen.ShowContents`, seen in play).
//!
//! Load last save is saves.rs' ResumeGame: the remembered last game, else the list's head, each tested with
//! `SaveLoadProxy::CanOpenForRead` (0x006CB910) before it loads.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::{GameMode, Interface};

/// Whether the death screen was set up by the mode's enter and not yet taken down by its leave.
#[derive(Resource, Default)]
pub(crate) struct DeathScreenUp(pub(crate) bool);

/// Keeps `tree.captured` in sync with `interface.captured_on_death` without borrowing `&World`.
pub(crate) fn sync_captured(tree: Res<SharedTree>, interface: Res<Interface>) {
    if interface.is_changed() {
        tree.lock().captured = interface.captured_on_death;
    }
}

/// A step of the death mode's switches, in the order made: its leave, or its enter with the hint it shows.
pub(crate) enum DeathStep {
    Leave,
    Enter { hint: String },
}

/// The death mode's enters and leaves (`GameModeDead`, mode 2), read off each switch core made
/// (`StateTransitionEvent<GameMode>`, every frame, so none waits), a forced re-entry of the mode a leave and an enter:
/// at an enter in the game, the hint's text and the save list made for the load (`GameModeDead::Enter`, the save list
/// at 0x0076E239), for [`leave`] to write in order.
pub(crate) fn tell(
    tree: Res<SharedTree>,
    switches: Option<MessageReader<StateTransitionEvent<GameMode>>>,
    interface: Res<Interface>,
    world: &World,
    install: Res<Install>,
    talks: Res<Talks>,
) -> Vec<DeathStep> {
    let mut steps = Vec::new();
    for switch in switches
        .into_iter()
        .flat_map(|mut s| s.read().copied().collect::<Vec<_>>())
    {
        if switch.exited == Some(GameMode::Dead) {
            steps.push(DeathStep::Leave);
        }
        if switch.entered != Some(GameMode::Dead) || tree.lock().front_end != 2 {
            continue;
        }
        // SetDeathHint's row was resolved when it was called (core): the text of the StrRef kept.
        let hint = interface
            .death_hint
            .and_then(|strref| talks.string(strref))
            .unwrap_or_default();
        let world = paragon_core::world::World::from_ecs(world);
        let mut t = tree.lock();
        let (hero, list) = crate::ui::saves::party_listing(&t, world, &install.0, &talks);
        t.saves.choose_hero_and_refresh_saves(hero, list); // CALL 0x006D15D0 at 0x0076E239
        info!(
            "death screen: up ({}captured), hint {:?}, {} saves",
            if interface.captured_on_death { "" } else { "not " },
            hint,
            t.saves.files.len()
        );
        steps.push(DeathStep::Enter { hint });
    }
    steps
}

/// The steps [`tell`] read, in order: a leave of a screen set up (paragon-core's `game_mode_dead_leave`, 0x0076E2D0:
/// the scene closed, its hint emptied, the full-screen screens popped), an enter's hint and the save screen's load
/// mode; then whether the death was captured kept in the tree.
pub(crate) fn leave(
    In(steps): In<Vec<DeathStep>>,
    tree: Res<SharedTree>,
    mut up: ResMut<DeathScreenUp>,
    mut interface: ResMut<paragon_core::gui::Interface>,
) {
    for step in steps {
        match step {
            DeathStep::Leave if up.0 => {
                up.0 = false;
                paragon_core::game_modes::screens::game_mode_dead_leave(&mut interface, &mut tree.lock());
            }
            DeathStep::Leave => {}
            DeathStep::Enter { hint } => {
                up.0 = true;
                let mut t = tree.lock();
                t.death_hint = hint;
                t.saves.mode = 2;
            }
        }
    }
    tree.lock().captured = interface.captured_on_death;
}

/// Captured's OK: the module told to raise the party (its handler sets explore again).
pub(crate) fn message(message: &str, world: &mut paragon_core::world::World) -> bool {
    if message != "GameModeController.DeathResurrectPartyMessage" {
        return false;
    }
    if paragon_core::game_modes::screens::death_resurrect(world) {
        info!("death screen: the party raised (DEATH_RES_PARTY)");
    }
    true
}
