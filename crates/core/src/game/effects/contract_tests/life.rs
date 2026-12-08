//! The effects' requirements: an effect's life on its holder (`SEffectsHolder` and `EffectsManager`): an effect made by
//! the script commands, applied and told to the holder's script, the totals it gives, the time it counts, its removal
//! by the manager's walk, the camera's follow, the id counter a save keeps, and a summon's link as the interface asks.

use super::*;
use crate::game::effects::EFFECT as EFFECT_KIND;
use crate::game::effects::TYPE_VISUAL_EFFECT;
use Value::{Float as F, Int as I, Object as O};

mod aging;
mod application;
mod camera_follow;
mod creation;
mod holder_events;
mod removal;
mod script_application;
mod summon_link;
mod totals;

/// A scripted type of these tests that no table has a row for.
const BARE: i32 = 1013;

/// An effect of `kind` and duration type with id `id`, lasting a second, for the rules that are handed an effect.
fn fx(id: i32, kind: i32, duration_type: i32) -> EffectData {
    EffectData {
        id,
        kind,
        duration_type,
        duration_ms: 1000,
        ..EffectData::default()
    }
}

/// The event types among the lines the holders' scripts printed.
fn events(log: &[String]) -> Vec<&str> {
    log.iter()
        .map(String::as_str)
        .filter(|l| [APPLY_EFFECT, REMOVE_EFFECT_EVENT].contains(l))
        .collect()
}
