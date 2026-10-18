//! Cutscenes (issue #22): a cutscene a script loads (LoadCutscene, `World.cutscene`) is read
//! (core's cutscene::CutsceneOf) and, as Paragon does not play them yet (their actors, camera,
//! animations and lines are read, not drawn), skipped as the game skips one: its end script run by
//! ExecuteScript on no object, with no event (DAOLib dev/CUTSCENES.md), and the game back to
//! exploring. The end script (gen00cs_cutscene_end and kin, through CS_CutsceneEnd) sets the plot
//! flag the cutscene was loaded with and has its speaker talk.

use crate::scripting::{ScriptCache, ScriptWorld};
use bevy::prelude::*;

pub struct CutscenePlugin;

impl Plugin for CutscenePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, skip_cutscenes);
    }
}

fn skip_cutscenes(
    install: Res<crate::level::Install>,
    talks: Option<Res<crate::dialogue::Talks>>,
    mut world: ResMut<ScriptWorld>,
    mut cache: ResMut<ScriptCache>,
) {
    let Some(name) = world.0.cutscene.take() else { return };
    let stem = name.strip_suffix(".cut").unwrap_or(&name).to_owned();
    let cutscene = install
        .0
        .read(&format!("{stem}.cut"))
        .and_then(|b| daolib_sys::Cutscene::parse(&b));
    // Back to exploring (the mode the engine returns to is not read).
    world.0.interface.game_mode = 0;
    let cutscene = match cutscene {
        Ok(c) => c,
        Err(e) => {
            warn!("cutscene {stem}: {e}");
            return;
        }
    };
    info!(
        "cutscene {stem} ({:.1} s, {} actors) skipped: its end script {}",
        cutscene.run_time,
        cutscene.actors,
        if cutscene.end_script.is_empty() {
            "(none)"
        } else {
            &cutscene.end_script
        }
    );
    if cutscene.end_script.is_empty() {
        return;
    }
    if let Err(e) = crate::scripting::run_now(
        &mut world,
        &install.0,
        &mut cache,
        talks.as_deref(),
        &cutscene.end_script,
        paragon_script::OBJECT_INVALID,
    ) {
        warn!("cutscene {stem}'s end script {}: {e}", cutscene.end_script);
    }
}
