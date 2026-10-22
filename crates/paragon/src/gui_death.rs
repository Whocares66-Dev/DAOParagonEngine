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
//!   the module (module_core resurrects the party and goes back to explore).
//!
//! The load screen shows the movie's contents again as it closes (SaveLoad's own `InvokeCallbackMessage DeathScreen
//! DeathScreen.ShowContents`, seen in play).
//!
//! Inferred: that Load last save loads the newest save (gui_saves' ResumeGame, the start menu's Resume: of any character).

use crate::dialogue::Talks;
use crate::gui::SharedTree;
use crate::level::Install;
use crate::scripting::ScriptWorld;
use bevy::prelude::*;

/// GM_DEAD.
pub const DEAD: i32 = 2;
/// EVENT_TYPE_DEATH_RES_PARTY.
const DEATH_RES_PARTY: i32 = 61;

/// What the screen reads, kept in the tree while the mode lasts; the save list made for the load as the mode is entered.
pub(crate) fn tell(
    tree: Res<SharedTree>,
    world: Res<ScriptWorld>,
    install: Res<Install>,
    talks: Res<Talks>,
    mut was: Local<bool>,
) {
    let dead = world.0.interface.game_mode == DEAD && tree.0.lock().unwrap().front_end == 2;
    if dead && !*was {
        let hint = world
            .0
            .interface
            .death_hint
            .and_then(|(row, table)| install.0.worksheet_cell(table, row, "StrRef").ok())
            .and_then(|c| c.number())
            .and_then(|r| u32::try_from(r as i64).ok())
            .and_then(|r| talks.string(r))
            .unwrap_or_default();
        {
            let mut t = tree.0.lock().unwrap();
            t.death_hint = hint;
            t.saves.mode = 2;
            t.saves.hero.clear();
        }
        crate::gui_saves::refresh(&tree, &world, &install.0, &talks);
        let t = tree.0.lock().unwrap();
        info!(
            "death screen: up ({}captured), hint {:?}, {} saves",
            if world.0.interface.captured_on_death {
                ""
            } else {
                "not "
            },
            t.death_hint,
            t.saves.files.len()
        );
    }
    tree.0.lock().unwrap().captured = world.0.interface.captured_on_death;
    *was = dead;
}

/// Captured's OK: the module told to raise the party (its handler sets explore again).
pub(crate) fn message(message: &str, world: &mut ScriptWorld) -> bool {
    if message != "GameModeController.DeathResurrectPartyMessage" {
        return false;
    }
    let w = &mut world.0;
    if w.interface.game_mode != DEAD {
        return true;
    }
    let module = w.module();
    let mut e = paragon_script::EventData::new(DEATH_RES_PARTY);
    e.creator = module;
    e.target = module;
    let at = w.now;
    w.queue(paragon_script::Queued {
        at,
        event: e,
        script: None,
    });
    w.interface.captured_on_death = false;
    info!("death screen: the party raised (DEATH_RES_PARTY)");
    true
}
