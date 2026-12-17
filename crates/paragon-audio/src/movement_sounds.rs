//! A creature's movement sounds: the animation-event handler's gates and `PlayMovementSoundInstance`.

use crate::clip_sounds::keep_clip_event_handle;

// --- The creature's movement sounds (the animation-event handler 0x006B6290, SetSoundMaterials 0x006A0910)
// ---------------

/// A foot's steps are more than this many milliseconds apart by `GetTickCount` (the creature's animation-event handler
/// 0x006B6290, event 0xE, the foot down: `last < now - 0x230` for each of the two timestamps +0x940, +0x944, set only
/// when the sound played). It is a literal of the exe: `sound_settings` rows 3 (560) and 4 (260) say the same and are
/// never read ("NOT IMPLEMENTED YET", Settings::Load 0x005B5F20 reads rows 0, 1, 9, 14, 15, 17 and 20 only).
pub const STEP_GAP_MS: u32 = 0x230;
/// The foley's (event 0x11 (17), timestamp +0x964: `last < now - 0x104`; the slot toggle +0x968 flips with the stamp).
pub const FOLEY_GAP_MS: u32 = 0x104;

/// The handler's gate (0x006B6290): a sound is let through when its last was before `now - gap`, in `GetTickCount`'s
/// wrapping milliseconds (the unsigned compare: a clock below the gap wraps and lets it through).
pub fn gap_passed(last: u32, now: u32, gap: u32) -> bool {
    last < now.wrapping_sub(gap)
}

/// The armour material values the sound tables have rows for (AUDIO.md 8.2); the rest is Flesh (16).
pub fn clamp_armour(v: i32) -> i32 {
    if matches!(v, 10..=13 | 16..=18 | 23..=25) {
        v
    } else {
        16
    }
}

/// The parameter a movement slot's sound is given before it starts (`PlayMovementSoundInstance` 0x006AA940: the wide
/// string at 0x00B0FC08, built at 0x006AA9FE).
pub const WALK_RUN_PARAMETER: &str = "walk/run";

/// `CCCreature::PlayMovementSoundInstance` (0x006AA940): a movement slot's instance played again. The slot is one of
/// the four instances the creature keeps on its body's emitter (`InitMembers` 0x006B4070), so between its sounds it
/// keeps whatever the emitter gave it (its reverb preset, `SetReverbPresetName` 0x005B76B0). In order: its occlusion
/// byte set (0x006AA98C, cleared for the controlled creature, [`crate::occlusion::movement_instance_occludable`], the
/// host's as the category is the event's), the sound it holds stopped (`Stop(0)` at 0x006AA9A7) whether or not a new
/// one starts, the event resolved, given `walk/run` at the creature's gait (`SetParameter` at 0x006AAA1B, its only
/// parameter) and started (`Start(0, true)`, 0x006AAA39). `play` is the host's: it is handed what the slot held, to
/// stop first, and the parameters, and answers the sound it started (none where the event did not resolve or start).
/// A sound started is the slot's and is kept under the clip `name` ([`keep_clip_event_handle`], the handle `GetEvent`
/// 0x006AAA3F wrote), and the answer is true (0x006AAA5B); else the slot is left empty and the answer is false
/// (0x006AAA70).
pub fn play_movement_sound_instance<V: Copy + PartialEq>(
    slot: &mut Vec<V>,
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &std::sync::Arc<str>,
    gait: f32,
    play: impl FnOnce(Vec<V>, &[(&'static str, f32)]) -> Vec<V>,
) -> bool {
    let started = play(std::mem::take(slot), &[(WALK_RUN_PARAMETER, gait)]);
    if started.is_empty() {
        return false;
    }
    for &v in &started {
        keep_clip_event_handle(attached, name, v);
    }
    *slot = started;
    true
}

#[cfg(test)]
mod movement_sound_tests {
    use super::*;

    /// 0x006B6290: a step passes when the foot's last was before now - 560 ms (foley 260); a clock below the gap wraps
    /// and lets the first through; a step 560 ms after the last is not past it (the compare is strict).
    #[test]
    fn a_step_and_a_foley_are_gated_by_the_exes_literal_gaps() {
        assert_eq!((STEP_GAP_MS, FOLEY_GAP_MS), (560, 260));
        assert!(gap_passed(0, 100, STEP_GAP_MS));
        assert!(!gap_passed(1000, 1560, STEP_GAP_MS));
        assert!(gap_passed(1000, 1561, STEP_GAP_MS));
        assert!(!gap_passed(1000, 1260, FOLEY_GAP_MS));
        assert!(gap_passed(1000, 1261, FOLEY_GAP_MS));
    }

    #[test]
    fn an_armour_material_the_tables_have_no_row_for_is_flesh() {
        for v in [10, 13, 16, 18, 23, 25] {
            assert_eq!(clamp_armour(v), v);
        }
        for v in [0, 9, 14, 15, 19, 22, 26, 99] {
            assert_eq!(clamp_armour(v), 16);
        }
    }
}

#[cfg(test)]
mod clip_sound_tests {
    use super::*;
    use crate::clip_sounds::clip_name;

    /// The host's play of a slot, recording what it was handed to stop and the parameters, and starting `next`.
    fn play_into(
        slot: &mut Vec<u32>,
        attached: &mut Vec<(std::sync::Arc<str>, u32)>,
        next: Vec<u32>,
    ) -> (bool, Vec<u32>) {
        let mut stopped = Vec::new();
        let walk = clip_name("mh_walk");
        let started = play_movement_sound_instance(slot, attached, &walk, 0.75, |old, parameters| {
            assert_eq!(
                parameters,
                [(WALK_RUN_PARAMETER, 0.75)],
                "0x006AAA1B: walk/run at the gait, before Start"
            );
            stopped = old;
            next
        });
        (started, stopped)
    }

    // 0x006AA9A7: Stop(instance, 0) comes before Resolve and Start, so the slot's old sound goes whether or not one
    // starts.
    #[test]
    fn the_slots_old_sound_is_stopped_first_even_when_nothing_new_starts() {
        let (mut slot, mut attached) = (vec![1u32, 2], Vec::new());
        assert_eq!(play_into(&mut slot, &mut attached, Vec::new()), (false, vec![1, 2]));
        assert!(slot.is_empty() && attached.is_empty());
        assert_eq!(
            play_into(&mut slot, &mut attached, vec![3]),
            (true, vec![]),
            "an empty slot has nothing to stop"
        );
        assert_eq!(
            play_into(&mut slot, &mut attached, vec![4]),
            (true, vec![3]),
            "the one before goes first"
        );
        assert_eq!(slot, vec![4]);
    }
}
