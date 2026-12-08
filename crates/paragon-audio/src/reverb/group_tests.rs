use crate::reverb_groups::{ReverbApply, ReverbGroups};
use crate::reverb_regions::REVERB_BLEND_S;

use super::*;

/// [`ReverbProps::OFF`] with `change` made.
fn off_with(change: impl FnOnce(&mut ReverbProps)) -> ReverbProps {
    let mut props = ReverbProps::OFF;
    change(&mut props);
    props
}

// ReverbChannelGroup_SetPreset 0x005C23E0: an empty name asks for nothing (off stays), `force_generic` (exact) is
// built in, an unknown name leaves off, a known one is the event system's.
#[test]
fn reverb_channel_group_set_preset_resolves_empty_generic_unknown_and_known_names() {
    let mut presets = ReverbPresets::default();
    let hall = off_with(|q| q.room = -500);
    presets.by_name.insert("hall".into(), hall);
    let long_lower = "a".repeat(80);
    let long_upper = "A".repeat(80);
    presets.by_name.insert(long_lower.clone(), hall);
    assert_eq!(presets.resolve(""), ReverbProps::OFF);
    assert_eq!(presets.resolve("force_generic"), ReverbProps::GENERIC);
    assert_eq!(presets.resolve("Hall"), hall);
    assert_eq!(presets.resolve(&long_lower), hall);
    assert_eq!(presets.resolve(&long_upper), hall);
    assert_eq!(presets.resolve("nowhere"), ReverbProps::OFF);
    // The generic preset's values (0x005C2515..0x005C259F): room -1000, room HF -100, decay 1.49 s at 0.83.
    assert_eq!((ReverbProps::GENERIC.room, ReverbProps::GENERIC.room_hf), (-1000, -100));
    assert_eq!(ReverbProps::GENERIC.decay_time, 1.49);
    // The starting properties' diffusion and density are 0 (the stack copy at 0x005C2440 sets neither).
    assert_eq!((ReverbProps::OFF.diffusion, ReverbProps::OFF.density), (0.0, 0.0));
}

// ReverbChannelGroup_ApplyToDSP 0x005BFC70 runs only for a group holding a DSP (ReverbChannelGroup_UpdateFade
// 0x005C09A0 tests +0x4 at 0x005C0D01), and none does (0x005BFB40 makes one only on its last argument, 0x005BFBA0,
// which CreateReverbChannelGroup leaves 0, 0x005C41DA). So each group's faded properties go whole to FMOD's
// global instance `group - 1` (vtable +0x5C, 0x005C0D2A..0x005C0D42), and a preset's values reach it as they are.
#[test]
fn reverb_channel_group_apply_to_dsp_never_runs_so_each_group_goes_whole_to_instance_group_minus_one() {
    let mut presets = ReverbPresets::default();
    let props = |room| off_with(|q| (q.room, q.decay_time) = (room, 2.0));
    presets.by_name.insert("a".into(), props(-100));
    presets.by_name.insert("b".into(), props(-200));
    presets.by_name.insert("c".into(), props(-300));
    let mut groups = ReverbGroups::default();
    groups.set_reverb_presets(&["a".to_owned(), "b".to_owned(), "c".to_owned()]);
    groups.update_fade(REVERB_BLEND_S);
    let mut held = GroupProps::default();
    let sent = held.step(&groups, &presets);
    assert_eq!(sent.len(), INSTANCES);
    assert_eq!(sent, [props(-100), props(-200), props(-300)]);
    assert!(sent.iter().all(|p| p.dry == 0));
}

#[test]
fn the_listeners_group_fades_between_presets_and_a_cut_goes_at_once() {
    let mut presets = ReverbPresets::default();
    let hall = off_with(|q| (q.room, q.decay_time) = (-1000, 4.0));
    presets.by_name.insert("hall".into(), hall);
    let mut groups = ReverbGroups::default();
    let mut props = GroupProps::default();
    // An area's cut: at once.
    groups.set_reverb("Hall", 0.0);
    groups.update_fade(0.016);
    let p = props.step(&groups, &presets);
    assert_eq!(p[0], hall);
    // A trigger back to nothing: 0.33 s from the hall to off, halfway at 0.165 s.
    groups.set_reverb("", -1.0);
    groups.update_fade(0.165);
    let p = props.step(&groups, &presets);
    assert!((p[0].room - (-5500)).abs() <= 1, "{}", p[0].room);
    groups.update_fade(0.2);
    assert_eq!(props.step(&groups, &presets)[0], ReverbProps::OFF);
}

// ReverbChannelGroup_UpdateFade 0x005C09A0 mid-fade (0x005C0A16..0x005C0CC6): each field is start + (target -
// start)
// * (1 - remaining). A quarter of the fade run is a quarter of the way, and the integers are cut toward zero.
#[test]
fn update_fade_blends_each_field_at_one_less_the_fade_still_to_run() {
    let mut presets = ReverbPresets::default();
    let a = off_with(|q| (q.room, q.reverb, q.decay_time) = (0, -5, 1.0));
    let b = off_with(|q| (q.room, q.reverb, q.decay_time) = (-10, 5, 3.0));
    presets.by_name.insert("a".into(), a);
    presets.by_name.insert("b".into(), b);
    let mut groups = ReverbGroups::default();
    let mut held = GroupProps::default();
    groups.set_reverb_channel_group_preset(1, "a", 0.0);
    groups.update_fade(REVERB_BLEND_S);
    assert_eq!(held.step(&groups, &presets)[0], a);
    groups.set_reverb_channel_group_preset(1, "b", -1.0);
    assert_eq!(groups.update_fade(REVERB_BLEND_S / 4.0), vec![(1, 0.25)]);
    let p = held.step(&groups, &presets)[0];
    assert_eq!((p.room, p.reverb, p.decay_time), (-2, -2, 1.5));
    assert_eq!(p.room_hf, a.room_hf);
    assert_eq!(p.diffusion, a.diffusion);
}

// When the step takes +0x198 to 0 or below it becomes 0 and the target is copied whole (0x005C0CD0..0x005C0CE7),
// not blended at 1: from 1e30 to 1e-30 the blend at 1 is 0, while the group ends on 1e-30.
#[test]
fn update_fade_ends_on_the_target_whole_not_a_blend() {
    let mut presets = ReverbPresets::default();
    let a = off_with(|q| q.reflect_delay = 1.0e30);
    let b = off_with(|q| q.reflect_delay = 1.0e-30);
    presets.by_name.insert("a".into(), a);
    presets.by_name.insert("b".into(), b);
    assert_ne!(ReverbProps::blend(&a, &b, 1.0), b);
    let mut groups = ReverbGroups::default();
    let mut held = GroupProps::default();
    groups.set_reverb_channel_group_preset(3, "a", 0.0);
    groups.update_fade(REVERB_BLEND_S);
    assert_eq!(held.step(&groups, &presets)[2], a);
    groups.set_reverb_channel_group_preset(3, "b", -1.0);
    assert_eq!(held.step(&groups, &presets)[2], a);
    // More than the fade had left: 0, not below.
    assert_eq!(groups.update_fade(REVERB_BLEND_S * 3.0), vec![(3, 1.0)]);
    assert_eq!(groups.fade_progress(3), None);
    assert_eq!(held.step(&groups, &presets)[2], b);
    assert!(groups.update_fade(REVERB_BLEND_S).is_empty());
    assert_eq!(held.step(&groups, &presets)[2], b);
}

// Every frame of a fade, the last included, the group's current properties go to FMOD instance group - 1 (+0x11C
// set to +0x1A0 - 1, vtable +0x5C, 0x005C0D2A..0x005C0D42); the other instances keep theirs.
#[test]
fn update_fade_sends_the_group_to_instance_group_minus_one_every_frame_including_the_last() {
    let (presets, hall, cave) = hall_and_cave();
    let mut groups = ReverbGroups::default();
    let mut held = GroupProps::default();
    groups.set_reverb_channel_group_preset(2, "hall", 0.0);
    groups.update_fade(REVERB_BLEND_S);
    let before = held.step(&groups, &presets);
    assert_eq!(before[1], hall);
    groups.set_reverb_channel_group_preset(2, "cave", -1.0);
    for (progress, room) in [(0.25, -1250), (0.5, -1500), (0.75, -1750), (1.0, -2000)] {
        assert_eq!(groups.update_fade(REVERB_BLEND_S / 4.0), vec![(2, progress)]);
        let sent = held.step(&groups, &presets);
        assert_eq!(sent[1].room, room, "{progress}");
        assert_eq!((sent[0], sent[2]), (before[0], before[2]), "{progress}");
    }
    assert_eq!(held.step(&groups, &presets)[1], cave);
    assert!(groups.update_fade(REVERB_BLEND_S / 4.0).is_empty());
}

// ReverbChannelGroup_SetPreset 0x005C23E0 compares the name with `force_generic` exactly (std::operator== at
// 0x005C251E): only that name is the built-in generic preset, even over an event-system preset of the same name;
// another casing goes to the event system like any name, and is "off" when it knows none.
#[test]
fn reverb_channel_group_set_preset_matches_force_generic_exactly() {
    let mut presets = ReverbPresets::default();
    assert_eq!(presets.resolve(FORCE_GENERIC), ReverbProps::GENERIC);
    assert_eq!(presets.resolve("Force_Generic"), ReverbProps::OFF);
    assert_eq!(presets.resolve("FORCE_GENERIC"), ReverbProps::OFF);
    let own = off_with(|q| q.room = -300);
    presets.by_name.insert(FORCE_GENERIC.into(), own);
    assert_eq!(presets.resolve(FORCE_GENERIC), ReverbProps::GENERIC);
    assert_eq!(presets.resolve("Force_Generic"), own);
    // Diffusion and density 100 are the generic branch's own (0x005C2656..0x005C2663).
    assert_eq!(
        (ReverbProps::GENERIC.diffusion, ReverbProps::GENERIC.density),
        (100.0, 100.0)
    );
    assert_eq!(
        (ReverbProps::GENERIC.decay_time, ReverbProps::GENERIC.decay_hf_ratio),
        (1.49, 0.83)
    );
}

// Any gate but 0 (a time, the default -1 the caller turns into REVERB_BLEND_S, or NaN, which the FCOMP at
// 0x005C2709 finds unordered) starts from the group's current properties (0x005C275C): nothing changes until the
// fade steps.
#[test]
fn reverb_channel_group_set_preset_fades_from_where_the_group_is_for_any_other_gate() {
    let (presets, hall, cave) = hall_and_cave();
    for time in [2.0, -1.0, f32::NAN] {
        let mut groups = ReverbGroups::default();
        let mut held = GroupProps::default();
        groups.set_reverb_channel_group_preset(1, "hall", 0.0);
        groups.update_fade(REVERB_BLEND_S);
        assert_eq!(held.step(&groups, &presets)[0], hall, "{time}");
        assert_eq!(
            groups.set_reverb_channel_group_preset(1, "cave", time),
            Some(ReverbApply::Fade),
            "{time}"
        );
        assert_eq!(held.step(&groups, &presets)[0], hall, "{time}");
        groups.update_fade(REVERB_BLEND_S / 2.0);
        assert_eq!(held.step(&groups, &presets)[0].room, -1500, "{time}");
        groups.update_fade(REVERB_BLEND_S);
        assert_eq!(held.step(&groups, &presets)[0], cave, "{time}");
    }
}

// The target's instance is the group's index less one (0x005C26F7..0x005C2700): a set on group g reaches FMOD's
// instance g - 1 and no other.
#[test]
fn reverb_channel_group_set_preset_addresses_instance_group_minus_one() {
    let (presets, hall, _) = hall_and_cave();
    for group in 1..=INSTANCES {
        let mut groups = ReverbGroups::default();
        let mut held = GroupProps::default();
        let before = held.step(&groups, &presets);
        groups.set_reverb_channel_group_preset(group, "hall", 0.0);
        let sent = held.step(&groups, &presets);
        for instance in 0..INSTANCES {
            if instance == group - 1 {
                assert_eq!(sent[instance], hall, "{group}");
            } else {
                assert_eq!(sent[instance], before[instance], "{group} {instance}");
            }
        }
    }
}

fn hall_and_cave() -> (ReverbPresets, ReverbProps, ReverbProps) {
    let mut presets = ReverbPresets::default();
    let hall = off_with(|q| (q.room, q.decay_time) = (-1000, 3.0));
    let cave = off_with(|q| (q.room, q.decay_time) = (-2000, 5.0));
    presets.by_name.insert("hall".into(), hall);
    presets.by_name.insert("cave".into(), cave);
    (presets, hall, cave)
}

// SetReverbChannelGroupPreset 0x005C30A0, a gate of 0: start, target and current all take the preset (0x005C2729),
// so it holds at once, before any fade step, all through the fade that still runs, and mid-fade too.
#[test]
fn a_zero_gate_holds_the_preset_at_once_and_all_through_its_fade() {
    let (presets, hall, _) = hall_and_cave();
    let mut groups = ReverbGroups::default();
    let mut props = GroupProps::default();
    groups.set_reverb_channel_group_preset(2, "hall", 0.0);
    assert_eq!(props.step(&groups, &presets)[1], hall);
    groups.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(props.step(&groups, &presets)[1], hall);
    groups.set_reverb_channel_group_preset(2, "cave", -1.0);
    groups.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(props.step(&groups, &presets)[1].room, -1500);
    groups.set_reverb_channel_group_preset(2, "hall", 0.0);
    assert_eq!(props.step(&groups, &presets)[1], hall);
    groups.update_fade(REVERB_BLEND_S / 4.0);
    assert_eq!(props.step(&groups, &presets)[1], hall);
    groups.update_fade(REVERB_BLEND_S);
    assert_eq!(props.step(&groups, &presets)[1], hall);
}

// Any other gate fades from the properties the group has (0x005C275C): nothing changes until the fade steps, and a
// set during a fade goes on from where it had got to.
#[test]
fn a_fade_starts_from_the_properties_the_group_has() {
    let (presets, hall, _) = hall_and_cave();
    let mut groups = ReverbGroups::default();
    let mut props = GroupProps::default();
    groups.set_reverb_channel_group_preset(1, "hall", 0.0);
    props.step(&groups, &presets);
    groups.update_fade(REVERB_BLEND_S);
    assert_eq!(props.step(&groups, &presets)[0], hall);
    groups.set_reverb_channel_group_preset(1, "cave", 2.0);
    assert_eq!(props.step(&groups, &presets)[0], hall);
    groups.update_fade(REVERB_BLEND_S / 2.0);
    let mid = props.step(&groups, &presets)[0];
    assert_eq!((mid.room, mid.decay_time), (-1500, 4.0));
    // Back to the hall mid-fade: from -1500, not from the cave nor from the hall.
    groups.set_reverb_channel_group_preset(1, "hall", -1.0);
    assert_eq!(props.step(&groups, &presets)[0], mid);
    groups.update_fade(REVERB_BLEND_S / 2.0);
    let p = props.step(&groups, &presets)[0];
    assert_eq!((p.room, p.decay_time), (-1250, 3.5));
    groups.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(props.step(&groups, &presets)[0], hall);
}

// Setting the name the group holds is a full set (nothing compares the names, 0x005C26DD, 0x005C2715): mid-fade it
// restarts the fade from where it had got to, never back to the old start; at once, it is the preset straight away.
#[test]
fn setting_the_name_held_restarts_the_fade_from_where_it_is() {
    let (presets, hall, _) = hall_and_cave();
    let mut groups = ReverbGroups::default();
    let mut props = GroupProps::default();
    groups.set_reverb_channel_group_preset(3, "cave", 0.0);
    props.step(&groups, &presets);
    groups.update_fade(REVERB_BLEND_S);
    props.step(&groups, &presets);
    groups.set_reverb_channel_group_preset(3, "hall", -1.0);
    groups.update_fade(REVERB_BLEND_S / 2.0);
    let mid = props.step(&groups, &presets)[2];
    assert_eq!(mid.room, -1500);
    groups.set_reverb_channel_group_preset(3, "hall", -1.0);
    assert_eq!(props.step(&groups, &presets)[2], mid);
    groups.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(props.step(&groups, &presets)[2].room, -1250);
    groups.set_reverb_channel_group_preset(3, "hall", 0.0);
    assert_eq!(props.step(&groups, &presets)[2], hall);
}
