//! A creature's movement sounds: the animation-event handler's gates and `PlayMovementSoundInstance`.

use crate::audio::clip_sounds::keep_clip_event_handle;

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

/// `PlayMovementSoundInstance` (0x006AA940), the parameters of a movement slot's sound: `walk/run` at the creature's
/// gait (+0x954, `SetParameter` at 0x006AAA1B), its only one.
pub fn movement_sound_parameters(gait: f32) -> [(&'static str, f32); 1] {
    [(WALK_RUN_PARAMETER, gait)]
}

/// `PlayMovementSoundInstance` (0x006AA940), its slot, once its caller has an event path to play: the sound the slot
/// held goes into `stopped` first (`SoundEventInstance::Stop(instance, 0)` at 0x006AA9A7, before `Resolve` and
/// `Start`), whether or not the new one starts. Where `started` holds a sound (`Start` succeeded, 0x006AAA39) it is the
/// slot's and is kept under the clip `name` ([`keep_clip_event_handle`], the handle `GetEvent` 0x006AAA3F wrote), and
/// the answer is true (0x006AAA5B); else the slot is left empty, nothing is kept, and the answer is false (0x006AAA70).
pub fn play_movement_sound_slot<V: Copy + PartialEq>(
    slot: &mut Vec<V>,
    attached: &mut Vec<(std::sync::Arc<str>, V)>,
    name: &std::sync::Arc<str>,
    started: Vec<V>,
    stopped: &mut Vec<V>,
) -> bool {
    stopped.append(slot);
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
    use crate::audio::clip_sounds::clip_name;

    // 0x006AA9A7: Stop(instance, 0) comes before Resolve and Start, so the slot's old sound goes whether or not one
    // starts.
    #[test]
    fn the_slots_old_sound_is_stopped_first_even_when_nothing_new_starts() {
        let walk = clip_name("mh_walk");
        let (mut slot, mut attached, mut stopped) = (vec![1u32, 2], Vec::new(), Vec::new());
        assert!(!play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            Vec::new(),
            &mut stopped
        ));
        assert_eq!(stopped, vec![1, 2]);
        assert!(slot.is_empty() && attached.is_empty());
        let mut stopped = Vec::new();
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            vec![3],
            &mut stopped
        ));
        assert!(stopped.is_empty(), "an empty slot has nothing to stop");
        let mut stopped = Vec::new();
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            vec![4],
            &mut stopped
        ));
        assert_eq!(stopped, vec![3], "the one before is stopped as the next plays");
        assert_eq!(slot, vec![4]);
    }

    // 0x006AAA1B: SetParameter("walk/run", +0x954) before Start; the string at 0x00B0FC08.
    #[test]
    fn a_movement_sound_takes_the_creatures_gait_as_its_walk_run() {
        assert_eq!(WALK_RUN_PARAMETER, "walk/run");
        assert_eq!(movement_sound_parameters(0.0), [(WALK_RUN_PARAMETER, 0.0)]);
        assert_eq!(movement_sound_parameters(0.75), [(WALK_RUN_PARAMETER, 0.75)]);
        assert_eq!(movement_sound_parameters(1.0), [(WALK_RUN_PARAMETER, 1.0)]);
    }

    // 0x006AAA39..0x006AAA5B: only a Start that succeeds writes the handle (GetEvent, kept under the clip) and answers
    // true; 0x006AAA70 answers false and keeps nothing.
    #[test]
    fn the_handle_is_kept_and_the_answer_true_only_when_the_start_succeeds() {
        let (walk, run) = (clip_name("mh_walk"), clip_name("mh_run"));
        let (mut slot, mut attached, mut stopped) = (Vec::new(), Vec::new(), Vec::new());
        assert!(!play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            Vec::<u32>::new(),
            &mut stopped
        ));
        assert!(attached.is_empty());
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &walk,
            vec![7, 8],
            &mut stopped
        ));
        assert_eq!(attached, vec![(walk.clone(), 7), (walk.clone(), 8)]);
        assert!(play_movement_sound_slot(
            &mut slot,
            &mut attached,
            &run,
            vec![9],
            &mut stopped
        ));
        assert_eq!(attached.last(), Some(&(run, 9)), "kept under the clip that played it");
        assert_eq!(
            stopped,
            vec![7, 8],
            "the old sounds are stopped but stay kept until their clip's release"
        );
        assert_eq!(attached.len(), 3);
    }
}
