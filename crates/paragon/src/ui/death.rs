//! The game-over screen: the game's deathscreen.gfx (scene 0x13, `GUIDeath`), up while the game is in GM_DEAD (2).
//!
//! What was taken from where (DAOLib dev/COMBAT.md, "GM_DEAD", lib-agent-2's reading of GameModeDead; the movie's
//! ActionScript, FFDec export of the install's deathscreen.gfx):
//! - The scripts put the game in GM_DEAD (player_core on the last member's death, SetDeathHint first; ShowDeathScreen sets
//!   CapturedOnDeath and the mode). Entering it rebuilds the save list and shows the scene with `GUIDeath.DeathHint`, the
//!   StrRef of SetDeathHint's row in its table (205 `deathhints`, or 272 `deathhintsrandom`); leaving it hides it. Saving is
//!   off in the mode; the world is not paused (perception stops, the rest goes on).
//! - The movie reads `Party.CapturedOnDeath` (the captured page, its OK) and counts `SaveLoad.SaveFileList` (Load last save
//!   and Load game are disabled with none). Load last save sends `SaveLoad.ResumeGame`; Load game hides the movie's
//!   contents and pushes SaveLoad in load mode over it; Quit sends `GameModeController.ShutDownToStartMenuMessage`;
//!   captured's OK sends `GameModeController.DeathResurrectPartyMessage`, which queues EVENT_TYPE_DEATH_RES_PARTY (61) to
//!   the module with the controlled creature as object 0 (module_core resurrects the party and goes back to explore). The rules (that
//!   message, saving being off in the mode) are paragon-core's `screens`; `CapturedOnDeath` is never cleared by the engine.
//!
//! The load screen shows the movie's contents again as it closes (SaveLoad's own `InvokeCallbackMessage DeathScreen
//! DeathScreen.ShowContents`, seen in play).
//!
//! Load last save is saves.rs' ResumeGame: the remembered last game, else the list's head, each tested with
//! `SaveLoadProxy::CanOpenForRead` (0x006CB910) before it loads.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::GameMode;

/// What the screen reads, kept in the tree while the mode lasts; the save list made for the load as the mode is entered.
/// Read over the rules; whether the mode was left this frame is answered for [`leave`], which writes it.
pub(crate) fn tell(
    tree: Res<SharedTree>,
    world: &World,
    install: Res<Install>,
    talks: Res<Talks>,
    mut was: Local<bool>,
) -> bool {
    let world = rules::rules(world);
    let dead = world.game_mode_controller().mode() == GameMode::Dead && tree.0.lock().unwrap().front_end == 2;
    if dead && !*was {
        // SetDeathHint's row was resolved when it was called (core): the text of the StrRef kept.
        let hint = world
            .interface()
            .death_hint
            .and_then(|strref| talks.string(strref))
            .unwrap_or_default();
        {
            let mut t = tree.0.lock().unwrap();
            t.death_hint = hint;
            t.saves.mode = 2;
        }
        crate::ui::saves::choose_hero_and_refresh_saves(&tree, world, &install.0, &talks); // CALL 0x006D15D0 at 0x0076E239
        let t = tree.0.lock().unwrap();
        info!(
            "death screen: up ({}captured), hint {:?}, {} saves",
            if world.interface().captured_on_death {
                ""
            } else {
                "not "
            },
            t.death_hint,
            t.saves.files.len()
        );
    }
    let left = *was && !dead;
    *was = dead;
    left
}

/// The mode's leave as [`tell`] saw it (paragon-core's `game_mode_dead_leave`, 0x0076E2D0): the scene closed, its hint
/// emptied, the full-screen screens popped; then whether the death was captured kept in the tree.
pub(crate) fn leave(In(left): In<bool>, tree: Res<SharedTree>, mut interface: ResMut<paragon_core::gui::Interface>) {
    if left {
        paragon_core::game_modes::screens::game_mode_dead_leave(&mut interface, &mut tree.0.lock().unwrap());
    }
    tree.0.lock().unwrap().captured = interface.captured_on_death;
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
