//! Clip timing and animation events for effect poses.

use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{
    Performer,
    clips::{clip_events, row_file},
};
use paragon_core::game::effects::animation::PoseClip;

/// A pose's clip, with its ability impacts read from the creature's clip file of the row
/// (honoring borrowed sync trees and combat trees via `row_file`).
pub(super) fn pose_clip(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
    length: f32,
    repeat: bool,
    now: f32,
) -> PoseClip {
    PoseClip::new(ability_impacts(install, tree, performer, row), length, repeat, now)
}

/// A clip's ability impacts (its `.evt`'s event 7, "Ability Cast Impact"), as the swings' and the casts' events are
/// read (`swing_events`, `cast_events`): for the creature's clip of an animation row, each its seconds and its string,
/// in time order; none for a creature with no clip for the row. Werewolf A's Overwhelm (`c_shka.tal_ovlm_en_w`, row
/// 2019) has six (0.00, 0.60, 1.43, 1.90, 2.53, 3.13 s), its loop (2053) two a cycle (0.27, 0.77) and its exit (2054)
/// two (0.23, 0.97).
fn ability_impacts(
    install: &paragon_assets::Index,
    tree: crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
) -> Vec<(f32, String)> {
    row_file(install, tree, performer, row).map_or_else(Vec::new, |(file, _)| ability_impacts_of(install, &file))
}

/// A clip file's ability impacts (event 7), each its seconds and its string, in time order.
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

/// Advance the clip's impact cursor in cycle order, retaining only the handedness used by the queued events.
pub(super) fn passed_impacts(clip: &mut PoseClip, now: f32, impacts: &mut Vec<Option<i32>>) {
    impacts.clear();
    let to = now - clip.started;
    let from = clip.raised;
    if to <= from {
        return;
    }
    clip.raised = to;
    if clip.impacts.is_empty() {
        return;
    }
    let mut emit = |at, text: &String| {
        if at > from && at <= to {
            impacts.push((!text.is_empty()).then(|| i32::from(!text.starts_with("Left"))));
        }
    };
    if clip.repeat && clip.length > 0.05 {
        let first = (from.max(0.0) / clip.length).floor() as i64;
        let last = (to / clip.length).floor() as i64;
        for cycle in first..=last {
            let base = cycle as f32 * clip.length;
            for (at, text) in &clip.impacts {
                emit(base + at, text);
            }
        }
    } else {
        for (at, text) in &clip.impacts {
            emit(*at, text);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The event queue consumes the end marker before the next cycle's left-hand impact at a wrap.
    #[test]
    fn loop_impacts_are_delivered_in_order_once_even_across_skipped_cycles() {
        let mut host = PoseClip::new(
            vec![(0.0, "Left hand".into()), (0.5, "Right".into()), (1.0, String::new())],
            1.0,
            true,
            1.0,
        );
        let (left, right) = (Some(0), Some(1));
        let mut impacts = Vec::new();
        for (now, expected) in [
            (1.0, &[left][..]),
            (1.5, &[right]),
            (4.0, &[None, left, right, None, left, right, None, left]),
            (4.0, &[]),
            (3.5, &[]),
            (4.5, &[right]),
        ] {
            passed_impacts(&mut host, now, &mut impacts);
            assert_eq!(impacts, expected, "at {now}");
        }
    }
}
