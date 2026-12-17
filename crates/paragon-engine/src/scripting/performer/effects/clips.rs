//! Clip timing, root motion, and animation events for effect poses.

use crate::scripting::install_data::InstallData;
use crate::scripting::performer::{
    Performer,
    clips::{clip_events, row_file},
};
use crate::vector::ToCore;
use bevy::prelude::*;
use paragon_core::game::effects::animation::PoseClip;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::time::Duration;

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

/// A pose's clip with a gob track moves its holder (`RootMotion::Update` 0x00A65ED0 runs for a clip holding one, field
/// 4008, 0x00A38F20): the root motion from the holder's place and facing now, lerped to the placement's target by
/// `ApplyAnimationPlacement` (0x007A3370, from `PlayClipTimed` 0x007A4D50: the end time `max(101, ftol(percentage x the
/// clip's ms))`, [`paragon_core::game::sync::end_ms`]) and its output stepped by the movement controller, so walls stop
/// it (creature/root_motion.rs). A clip with none (the loops) moves nobody: the play lets go of the clip the record
/// held. The root motion starts at the holder's place and facing as the clip is played (`AnimBase::PlayAnimationById`
/// 0x00A5E670 hands `RootMotion::Start` 0x00A65BD0 the object's current position and orientation); Start sets both
/// scales (+0x34, +0x38) to 1.0 and the rate (+0x30) to the play call's speed, 1.0 for an effect's clip
/// (`PlayClipTimed`'s call); `RootMotion::Reset` (0x00A65CF0) leaves the place alone. `seconds` is the clip's step
/// length (`clip_step_seconds`). Byte +0x6A (an update with no clip) is cleared when an effect is applied
/// (`SEffectsHolder_OnSyncEffectApplied` 0x006B9237) and set only by `StartRootMotionLunge` (0x006A3C86) and
/// `DisableControllerCollision` (0x006A0DFB), a swing's lunge and a death's controller-off, not by an effect's own
/// start, which leaves it with the targets and the end time (`RootMotion::Start` 0x00A65BD0 writes neither); a placed
/// play then writes the placement's (`ApplyAnimationPlacement` 0x007A3370, the record's `place_toward`), and a placement
/// that turns the creature clears its movement controller's desired facing (`SetDesiredFacing` of the zero vector at
/// 0x007A33CB), so the controller does not turn it back.
pub(in crate::scripting) fn start_motion(
    entity: Entity,
    install: &paragon_assets::Index,
    tree: &crate::world::level::ClipTree,
    performer: &Performer,
    row: i32,
    seconds: f32,
    from: Vec3,
    orientation: paragon_core::math::Vec3,
    placed: Option<paragon_core::game::sync::Placement>,
) -> impl FnOnce(&mut World) + Send + 'static {
    let gad = row_file(install, *tree, performer, row)
        .and_then(|(file, _)| crate::creature::root_motion::gad(install, &file))
        .filter(|g| g.has_gob_anim());
    let end = paragon_core::game::sync::end_ms(placed.map_or(0.0, |p| p.percentage), (seconds * 1000.0) as i32);
    debug!(
        "object's clip row {row}: gob track {}, root motion from {from:.2}, lerp end {end} ms",
        gad.is_some()
    );
    move |world: &mut World| {
        crate::creature::root_motion::write_record(world, entity, move |record| {
            let held = gad.is_some();
            record.play(
                gad.map(crate::creature::root_motion::record_clip),
                from.core(),
                orientation,
                1.0,
            );
            // The clip held is the row's (its +0xC), which a stop of the clip by name tests (`AnimBase::StopAnimation`
            // 0x00A606B0).
            if held {
                record.name_row(row);
            }
            if let Some(p) = placed {
                record.place_toward(p.position, p.facing, end);
            }
        });
        if placed.is_some_and(|p| p.facing.is_some())
            && let Some(mut walker) = world.get_mut::<crate::world::level::Walker>(entity)
        {
            walker.desired_facing = paragon_core::math::Vec3::ZERO;
        }
    }
}

/// The length `PlayClipTimed` (0x007A4D50) times an effect's one-shot by: `AnimationStepLength` of its row
/// (0x006957A0), the clip and what its `TransitionTo`s lead on to up to the first loop (core's
/// `animation_step_length`), the placement's end time (`ApplyAnimationPlacement` 0x007A3370) and the step's duration.
/// `lengths` are the chain's clip lengths (`paragon_core::game::performing::death_chain_lengths`); `killer` the
/// killer's rows the world gives the creature (`paragon_core::game::effects::death::killer_rows`).
pub(in crate::scripting) fn clip_step_seconds(
    install: &paragon_assets::Index,
    data: &InstallData,
    tree: crate::world::level::ClipTree,
    trees: &paragon_core::animation::trees::TreeSet,
    performer: &Performer,
    killer: Option<(i32, i32)>,
    row: i32,
    lengths: &HashMap<i32, i32>,
) -> f32 {
    let event_ms = clip_event_times(install, || {
        row_file(install, tree, performer, row).map(|(file, _)| file)
    });
    let ms = paragon_core::animation::animation_step_length(
        &paragon_core::animation::StepRows {
            length_ms: &|r| lengths.get(&r).copied().unwrap_or(0),
            has_node: &|r| lengths.contains_key(&r),
            loops: &|r| paragon_core::animation::body_animation_loops(data, Some(trees), r),
            transition_to: &|r| paragon_core::game::performing::row_transition(data, r),
            event_ms: &|r, id| (r == row).then(|| event_ms(id as u32)).flatten(),
            killer,
        },
        row,
    );
    Duration::from_millis(u64::try_from(ms).unwrap_or(0)).as_secs_f32()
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
        .into_iter()
        .filter(|e| e.id == paragon_core::game::combat::ability::ANIMATION_EVENT_ABILITY_IMPACT)
        .map(|e| (e.time as f32, e.text))
        .collect();
    impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
    impacts
}

/// Resolve and parse one clip's events on the first timing lookup.
pub(in crate::scripting) fn clip_event_times(
    install: &paragon_assets::Index,
    clip_file: impl Fn() -> Option<String>,
) -> impl Fn(u32) -> Option<i32> {
    let events = OnceCell::new();
    move |id| {
        let events = events.get_or_init(|| clip_events(install, &clip_file()?)).as_ref()?;
        paragon_core::animation::event_time_ms(events.iter().map(|event| (event.id, event.time)), id)
    }
}

/// Fill the retained clip lengths for the six-row chain that AnimationStepLength can read.
pub(super) fn load_chain_lengths(
    lengths: &mut HashMap<i32, i32>,
    data: &InstallData,
    mut row: i32,
    mut seconds: impl FnMut(i32) -> Option<f32>,
) {
    lengths.clear();
    for _ in 0..6 {
        if let Some(seconds) = seconds(row) {
            lengths.insert(row, (seconds * 1000.0) as i32);
        }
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

    #[test]
    fn loop_impacts_match_core_across_cycles_and_repeated_ticks() {
        let clip = || {
            PoseClip::new(
                vec![(0.0, "Left hand".into()), (0.5, "Right".into()), (1.0, String::new())],
                1.0,
                true,
                1.0,
            )
        };
        let (mut core, mut host) = (clip(), clip());
        let mut impacts = Vec::new();
        for now in [1.0, 1.5, 4.0, 4.0, 3.5, 4.5] {
            let expected: Vec<_> = core
                .passed(now)
                .into_iter()
                .map(|text| match text.as_str() {
                    "Left hand" => Some(0),
                    "Right" => Some(1),
                    "" => None,
                    _ => unreachable!(),
                })
                .collect();
            passed_impacts(&mut host, now, &mut impacts);
            assert_eq!(impacts, expected);
        }
    }
}
