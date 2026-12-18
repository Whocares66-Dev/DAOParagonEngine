//! Loading the rows an effect can transition through.

use crate::scripting::install_data::InstallData;

#[cfg(test)]
use crate::scripting::performer::clips::clip_events;

/// A clip file's ability impacts (event 7), each its seconds and its string, in time order.
#[cfg(test)]
pub(in crate::scripting) fn ability_impacts_of(install: &paragon_assets::Index, file: &str) -> Vec<(f32, String)> {
    let mut impacts: Vec<(f32, String)> = clip_events(install, file)
        .unwrap_or_default()
        .iter()
        .filter(|e| e.id == paragon_core::game::combat::ability::ANIMATION_EVENT_ABILITY_IMPACT)
        .map(|e| (e.time as f32, e.text.clone()))
        .collect();
    impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
    impacts
}

/// The clips of the six-row chain a one-shot's `TransitionTo`s can hand on to, loaded with it (`load`).
pub(super) fn load_chain(data: &InstallData, mut row: i32, mut load: impl FnMut(i32)) {
    for _ in 0..6 {
        load(row);
        row = paragon_core::game::performing::row_transition(data, row);
        if row <= 0 {
            break;
        }
    }
}
