use crate::reverb_regions::REVERB_BLEND_S;

use super::*;

pub(super) fn names(g: &ReverbGroups) -> (&str, &str, &str) {
    (g.name(1), g.name(2), g.name(3))
}

// The groups whose last set fades (a set sent at once runs its fade's clock too, so the clock does not tell).
fn fading(g: &ReverbGroups) -> Vec<usize> {
    (1..REVERB_GROUPS)
        .filter(|&i| g.last_set(i).apply == Some(ReverbApply::Fade))
        .collect()
}

fn list(names: &[&str]) -> Vec<String> {
    names.iter().map(ToString::to_string).collect()
}

/// The groups with the presets `a`, `b`, `c` configured.
pub(super) fn abc() -> ReverbGroups {
    let mut g = ReverbGroups::default();
    g.set_reverb_presets(&list(&["a", "b", "c"]));
    g
}

// SetReverb 0x005C35F0: the listener's preset is group 1's; a preset already on another group swaps that group to
// group 1's old one, fading, so no two groups hold one preset.
#[test]
fn the_listeners_preset_never_sits_on_two_groups() {
    let mut g = abc();
    assert!(g.set_reverb("b", -1.0));
    assert_eq!((g.name(1), g.name(2)), ("b", "a"));
    // The old name not configured: the others are refilled from the configured names.
    assert!(g.set_reverb("z", 0.0));
    assert_eq!(g.name(1), "z");
    assert!(g.set_reverb("a", 0.0));
    assert_eq!(g.name(1), "a");
    assert_ne!(g.name(2), "a");
    assert_ne!(g.name(3), "a");
}

// The fade lasts 0.33 s whatever the frame, and an immediate set runs one too (+0x198 = 1 at 0x005C26FA, before
// the gate is tested): the preset blended with itself.
#[test]
fn a_reverb_fade_lasts_a_third_of_a_second_even_after_a_zero_gate() {
    let mut g = ReverbGroups::default();
    assert_eq!(g.set_reverb_channel_group_preset(1, "x", 0.0), Some(ReverbApply::Now));
    assert_eq!(g.update_fade(0.1).len(), 1);
    for (time, apply) in [(0.0, ReverbApply::Now), (-1.0, ReverbApply::Fade)] {
        assert_eq!(g.set_reverb_channel_group_preset(1, "y", time), Some(apply));
        let mut t = 0.0;
        let mut last = 0.0;
        while let Some(&(_, p)) = g.update_fade(0.1).first() {
            t += 0.1;
            last = p;
        }
        assert!((0.3..0.45).contains(&t) && last == 1.0, "{t} {last}");
    }
}

// CContentRenderer_FMOD::SetReverbPresets 0x005C37F0: name i goes on group i + 1. Each group is set with a time of
// 0: the presets are sent at once, a fade already running included.
#[test]
fn set_reverb_presets_puts_each_name_on_its_group_at_once() {
    let mut g = ReverbGroups::default();
    g.set_reverb_channel_group_preset(1, "x", -1.0);
    g.set_reverb_channel_group_preset(2, "y", -1.0);
    g.set_reverb_presets(&list(&["a", "b", "c"]));
    assert_eq!(names(&g), ("a", "b", "c"));
    assert_eq!(g.name(0), "");
    for group in 1..REVERB_GROUPS {
        assert_eq!(g.last_set(group).apply, Some(ReverbApply::Now), "{group}");
    }
}

// A short list leaves the missing names empty: groups 2 and 3 hold "", and "" is configured (group 2 holding the
// new listener's "" takes the configured old "a").
#[test]
fn set_reverb_presets_leaves_the_names_past_a_short_list_empty() {
    let mut g = ReverbGroups::default();
    g.set_reverb_presets(&list(&["b", "b", "c"]));
    g.set_reverb_presets(&list(&["a"]));
    assert_eq!(names(&g), ("a", "", ""));
    assert!(g.set_reverb("", -1.0));
    assert_eq!(names(&g), ("", "a", ""));
    let mut e = ReverbGroups::default();
    e.set_reverb_presets(&[]);
    assert_eq!(names(&e), ("", "", ""));
}

// Names past the third are ignored: "d" is neither on a group nor configured (group 1's old "d" is not swapped
// back; the configured names refill instead).
#[test]
fn set_reverb_presets_ignores_names_past_the_third() {
    let mut g = ReverbGroups::default();
    g.set_reverb_presets(&list(&["a", "b", "c", "d"]));
    assert_eq!(names(&g), ("a", "b", "c"));
    assert_eq!(g.find_reverb_channel_group_index("d"), None);
    g.set_reverb_channel_group_preset(1, "d", 0.0);
    g.set_reverb_channel_group_preset(2, "x", 0.0);
    assert!(g.set_reverb("x", 0.0));
    assert_eq!(names(&g), ("x", "a", "b"));
}

// A later call replaces every slot: the old configured "a" is gone, so SetReverb refills from the new names.
#[test]
fn set_reverb_presets_replaces_every_slot() {
    let mut g = abc();
    g.set_reverb_presets(&list(&["d"]));
    assert_eq!(names(&g), ("d", "", ""));
    g.set_reverb_channel_group_preset(1, "a", 0.0);
    g.set_reverb_channel_group_preset(2, "x", 0.0);
    assert!(g.set_reverb("x", 0.0));
    assert_eq!(names(&g), ("x", "d", ""));
}

/// `CContentRenderer_FMOD::SetReverb` 0x005C35F0 over the groups holding a, b and c configured, a row each (the
/// presets set on groups first, the calls, the names after, the groups fading):
/// 1. Group 1 takes the name with the caller's time, and true comes back.
/// 2. Neither group 2 nor 3 holds the name: they keep their presets.
/// 3. Group 2 is looked at before group 3: with both holding the name, only group 2 takes the old one.
/// 4. The old name read before group 1 is set, and configured: the group that held the name takes it, faded to
///    (-1). The names `SetReverbPresets` configured are the ones swapped: group 1's old "a" is configured, so the
///    group holding the new name takes it.
/// 5. The old name not configured: groups 2 and 3 take, in order, the configured names other than the name, with
///    the caller's time.
/// 6. The refill stops once group 3 is set: with no configured name equal to the name, the third is never used.
/// 7. The names compare exactly: "B" is not "b", so group 2 holding "b" is not touched.
#[test]
fn set_reverb_swaps_or_refills_groups_two_and_three() {
    type Row<'a> = (
        &'a [(usize, &'a str)],
        &'a [(&'a str, f32)],
        (&'a str, &'a str, &'a str),
        &'a [usize],
    );
    let rows: [Row; 8] = [
        (&[], &[("z", -1.0)], ("z", "b", "c"), &[1]),
        (&[], &[("z", 0.0)], ("z", "b", "c"), &[]),
        (&[(2, "x"), (3, "x")], &[("x", 0.0)], ("x", "a", "x"), &[]),
        (&[], &[("c", 0.0)], ("c", "b", "a"), &[3]),
        (&[], &[("b", -1.0)], ("b", "a", "c"), &[]),
        (&[], &[("z", 0.0), ("b", -1.0)], ("b", "a", "c"), &[2, 3]),
        (&[(1, "y"), (2, "x")], &[("x", 0.0)], ("x", "a", "b"), &[]),
        (&[], &[("B", 0.0)], ("B", "b", "c"), &[]),
    ];
    for (i, (presets, calls, after, fades)) in rows.into_iter().enumerate() {
        let mut g = abc();
        for &(group, preset) in presets {
            g.set_reverb_channel_group_preset(group, preset, 0.0);
        }
        for &(name, time) in calls {
            assert!(g.set_reverb(name, time), "row {i}");
        }
        assert_eq!(names(&g), after, "row {i}");
        let f = fading(&g);
        assert!(fades.iter().all(|group| f.contains(group)), "row {i}: {f:?}");
    }
    let mut g = abc();
    g.set_reverb_channel_group_preset(1, "y", 0.0);
    g.set_reverb_channel_group_preset(2, "x", 0.0);
    assert!(g.set_reverb("x", 0.0));
    assert_eq!(g.find_reverb_channel_group_index("c"), None);
}

// SoundManager::SetReverbPreset 0x005B7790 hands the name and time to the renderer's SetReverb (slot +0x38, call at
// 0x005B77C3): an area's cut (time 0) sends group 1's preset at once, a trigger's enter or leave (-1) fades to it.
#[test]
fn sound_manager_set_reverb_preset_gives_group_one_the_name_with_the_callers_time() {
    let mut g = abc();
    g.set_reverb("hall", 0.0);
    assert_eq!(g.name(1), "hall");
    assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now));
    g.set_reverb("cave", -1.0);
    assert_eq!(g.name(1), "cave");
    assert_eq!(g.last_set(1).apply, Some(ReverbApply::Fade));
    assert_eq!(g.fade_progress(1), Some(0.0));
    g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(g.fade_progress(1), Some(0.5));
}

// The name kept as the manager's current preset (+0x74, 0x005B782F) is the name group 1 holds after the call, a
// swap or a refill of groups 2 and 3 included. It returns the renderer's bool (0x005B77C5, 0x005B7836): true, group
// 1 being always set, whatever the name.
#[test]
fn sound_manager_set_reverb_preset_keeps_the_name_group_one_holds_and_answers_true() {
    let mut g = abc();
    for name in ["hall", "c", "z", "b", "", "a"] {
        assert!(g.set_reverb(name, -1.0));
        assert_eq!(g.name(1), name);
    }
}

// SetReverbChannelGroupPreset 0x005C30A0: only groups 1 to 3 are taken (0 < index < size, 0x005C30C2/0x005C30C6);
// group 0 and those past the last are refused and nothing changes.
#[test]
fn set_reverb_channel_group_preset_refuses_group_nought_and_groups_past_the_last() {
    let mut g = abc();
    g.set_reverb_channel_group_preset(2, "y", -1.0);
    g.update_fade(REVERB_BLEND_S / 2.0);
    let before = g.clone();
    for group in [0, REVERB_GROUPS, REVERB_GROUPS + 1, usize::MAX] {
        assert_eq!(g.set_reverb_channel_group_preset(group, "z", -1.0), None, "{group}");
        assert_eq!(g.set_reverb_channel_group_preset(group, "z", 0.0), None, "{group}");
    }
    assert_eq!(g, before);
    assert_eq!(g.name(0), "");
    assert_eq!(g.find_reverb_channel_group_index("z"), None);
    assert_eq!(g.fade_progress(0), None);
    assert_eq!(g.last_set(0), ReverbSet::default());
    for group in 1..REVERB_GROUPS {
        assert!(g.set_reverb_channel_group_preset(group, "z", 0.0).is_some(), "{group}");
    }
}

// CContentRenderer_FMOD::Init 0x005C54B0 makes four groups by index: `0_master` at 0 (0x005C58E7), `1_masterDSP`
// at 1 (0x005C5933) and the two `%d_slaveDSP` at 2 and 3 (0x005C5995). The master is no reverb: presets go to
// groups 1 to 3, each its own, and there is no fifth.
#[test]
fn init_makes_four_reverb_groups_of_which_the_last_three_take_presets() {
    assert_eq!(crate::reverb_groups::REVERB_GROUPS, 4);
    let mut g = crate::reverb_groups::ReverbGroups::default();
    for group in 0..crate::reverb_groups::REVERB_GROUPS {
        assert_eq!(g.name(group), "", "a new group holds no preset: {group}");
        assert_eq!(g.fade_progress(group), None, "{group}");
    }
    assert_eq!(g.set_reverb_channel_group_preset(0, "master", 0.0), None, "0_master");
    for (group, preset) in [(1, "one"), (2, "two"), (3, "three")] {
        assert!(
            g.set_reverb_channel_group_preset(group, preset, 0.0).is_some(),
            "{group}"
        );
    }
    assert_eq!(
        g.set_reverb_channel_group_preset(4, "five", 0.0),
        None,
        "no fifth group"
    );
    assert_eq!(g.name(0), "");
    assert_eq!((g.name(1), g.name(2), g.name(3)), ("one", "two", "three"));
    assert_eq!(g.name(4), "");
    assert_eq!(g.find_reverb_channel_group_index("two"), Some(2));
}

// An accepted group takes the name given (0x005C26DD), whatever it held, and no other group does.
#[test]
fn set_reverb_channel_group_preset_gives_the_group_the_name() {
    let mut g = ReverbGroups::default();
    for i in 1..REVERB_GROUPS {
        assert!(g.set_reverb_channel_group_preset(i, &format!("p{i}"), 0.0).is_some());
    }
    assert_eq!(names(&g), ("p1", "p2", "p3"));
    g.set_reverb_channel_group_preset(2, "Hall", -1.0);
    assert_eq!(names(&g), ("p1", "Hall", "p3"));
    g.set_reverb_channel_group_preset(2, "", 0.5);
    assert_eq!(names(&g), ("p1", "", "p3"));
}

// A time not at least 0 (below 0 or NaN: FCOM at 0x005C30F5, C0 tested at 0x005C30F9) becomes the gate 0.33
// (0x00AFF1C8), so it fades; a time of 0 or more is the gate: 0 is sent at once (-0 too, it is not below 0 and
// compares equal to it), any time above 0 fades.
#[test]
fn set_reverb_channel_group_preset_takes_a_time_below_nought_or_nan_as_a_fade() {
    let mut g = ReverbGroups::default();
    for time in [
        -1.0,
        -0.001,
        f32::NEG_INFINITY,
        f32::NAN,
        0.001,
        0.5,
        5.0,
        f32::INFINITY,
    ] {
        assert_eq!(
            g.set_reverb_channel_group_preset(1, "x", time),
            Some(ReverbApply::Fade),
            "{time}"
        );
        assert_eq!(g.last_set(1).apply, Some(ReverbApply::Fade), "{time}");
    }
    for time in [0.0, -0.0] {
        assert_eq!(
            g.set_reverb_channel_group_preset(1, "x", time),
            Some(ReverbApply::Now),
            "{time}"
        );
        assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now), "{time}");
    }
}

// The fade runs REVERB_BLEND_S whatever the time passed (UpdateFade divides by the group's +0x19C at 0x005C09C9,
// never by the time): half of it is halfway, for a long time, a short one, the default and an immediate set alike.
#[test]
fn set_reverb_channel_group_preset_fades_over_the_blend_time_whatever_the_time() {
    for time in [5.0, 0.01, -1.0, 0.0] {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(3, "x", time);
        assert_eq!(g.update_fade(REVERB_BLEND_S / 2.0), vec![(3, 0.5)], "{time}");
        assert_eq!(g.update_fade(REVERB_BLEND_S / 2.0), vec![(3, 1.0)], "{time}");
        assert!(g.update_fade(REVERB_BLEND_S).is_empty(), "{time}");
        assert_eq!(g.fade_progress(3), None, "{time}");
    }
}

// ReverbChannelGroup_SetPreset 0x005C23E0 assigns the name to the group (0x005C26DD) whatever it resolves to and
// however it applies: empty, unknown, at once or fading, the group holds the name it was given.
#[test]
fn reverb_channel_group_set_preset_gives_the_group_the_name_however_it_applies() {
    let mut g = ReverbGroups::default();
    for (name, time) in [("hall", 0.0), ("nowhere", -1.0), ("force_generic", 2.0), ("", 0.0)] {
        assert!(g.set_reverb_channel_group_preset(2, name, time).is_some(), "{name}");
        assert_eq!(g.name(2), name);
    }
    assert_eq!((g.name(1), g.name(3)), ("", ""));
}

// ReverbChannelGroup_UpdateFade 0x005C09A0 runs only for a group whose +0x198 is above 0 (0x005C09B0): one never
// set, or whose fade has ended, is not sent and its fade stays ended, however long the frame.
#[test]
fn update_fade_leaves_a_group_with_no_fade_alone() {
    let mut g = ReverbGroups::default();
    assert!(g.update_fade(0.1).is_empty());
    assert!(g.update_fade(10.0).is_empty());
    g.set_reverb_channel_group_preset(1, "x", -1.0);
    assert_eq!(g.update_fade(REVERB_BLEND_S), vec![(1, 1.0)]);
    for dt in [0.0, 0.1, 10.0] {
        assert!(g.update_fade(dt).is_empty(), "{dt}");
        assert_eq!(g.fade_progress(1), None, "{dt}");
    }
    assert_eq!((g.fade_progress(2), g.fade_progress(3)), (None, None));
}

// Each frame takes dt over the group's +0x19C (REVERB_BLEND_S) off the fade (0x005C09C9..0x005C09DD): the frames
// add up, uneven or not, a frame of no time takes nothing, and the fade is over when they come to REVERB_BLEND_S.
#[test]
fn update_fade_takes_dt_over_the_blend_time_off_the_fade() {
    let mut g = ReverbGroups::default();
    g.set_reverb_channel_group_preset(2, "x", -1.0);
    assert_eq!(g.update_fade(0.0), vec![(2, 0.0)]);
    assert_eq!(g.update_fade(REVERB_BLEND_S / 2.0), vec![(2, 0.5)]);
    assert_eq!(g.update_fade(REVERB_BLEND_S / 8.0), vec![(2, 0.625)]);
    assert_eq!(g.update_fade(0.0), vec![(2, 0.625)]);
    assert_eq!(g.update_fade(REVERB_BLEND_S / 8.0), vec![(2, 0.75)]);
    assert_eq!(g.fade_progress(2), Some(0.75));
    assert_eq!(g.update_fade(REVERB_BLEND_S / 4.0), vec![(2, 1.0)]);
    assert_eq!(g.fade_progress(2), None);
}

// Every accepted set starts the group's fade anew (+0x198 = 1 at 0x005C26FA, before the gate is tested): the
// progress is 0 just after it, at once or fading, and a set during a fade starts it over.
#[test]
fn set_reverb_channel_group_preset_starts_the_fade_anew_at_every_set() {
    let mut g = ReverbGroups::default();
    assert_eq!(g.fade_progress(1), None);
    g.set_reverb_channel_group_preset(1, "x", 0.0);
    assert_eq!(g.fade_progress(1), Some(0.0));
    g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(g.fade_progress(1), Some(0.5));
    g.set_reverb_channel_group_preset(1, "y", -1.0);
    assert_eq!(g.fade_progress(1), Some(0.0));
    g.update_fade(REVERB_BLEND_S / 2.0);
    g.set_reverb_channel_group_preset(1, "z", 0.0);
    assert_eq!(g.fade_progress(1), Some(0.0));
    assert_eq!(g.fade_progress(2), None);
}

// Setting the name the group holds is a full set: nothing compares it with the old name, so it counts as a new set
// (the host takes the preset again) and the fade starts over.
#[test]
fn set_reverb_channel_group_preset_of_the_name_held_is_a_new_set() {
    let mut g = ReverbGroups::default();
    g.set_reverb_channel_group_preset(2, "cave", -1.0);
    let first = g.last_set(2);
    g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(
        g.set_reverb_channel_group_preset(2, "cave", -1.0),
        Some(ReverbApply::Fade)
    );
    let second = g.last_set(2);
    assert_ne!(second, first);
    assert_eq!(g.fade_progress(2), Some(0.0));
    g.set_reverb_channel_group_preset(2, "cave", 0.0);
    assert_ne!(g.last_set(2), second);
    assert_eq!(g.last_set(2).apply, Some(ReverbApply::Now));
    assert_eq!(g.name(2), "cave");
}

// SetReverb 0x005C35F0 over it: the listener's cut (0) and the swap's fade (-1) each reach their own group as
// given.
#[test]
fn set_reverb_channel_group_preset_under_set_reverb_cuts_group_one_and_fades_the_swap() {
    let mut g = abc();
    assert!(g.set_reverb("c", 0.0));
    assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now));
    assert_eq!(g.last_set(3).apply, Some(ReverbApply::Fade));
    assert_eq!((g.fade_progress(1), g.fade_progress(3)), (Some(0.0), Some(0.0)));
}

/// FindReverbChannelGroupIndex 0x005C18C0, a row each: a group holding the name is found at its index; the search
/// runs from group 0 up and stops at the first match, so the lowest index holding the name wins; std::operator== on
/// the whole string, so another case, a prefix or a longer name does not match; no group holding the name, nothing
/// is found; group 0 is searched too: it never takes a preset, so the empty name every group starts with finds
/// index 0.
#[test]
fn find_reverb_channel_group_index_finds_the_lowest_group_holding_the_whole_name() {
    let mut g = ReverbGroups::default();
    assert_eq!(g.find_reverb_channel_group_index(""), Some(0));
    for (group, name) in [(1, "cave"), (2, "hall"), (3, "hall")] {
        g.set_reverb_channel_group_preset(group, name, 0.0);
    }
    for (name, found) in [
        ("cave", Some(1)),
        ("hall", Some(2)),
        ("Hall", None),
        ("hal", None),
        ("halls", None),
        ("d", None),
        ("", Some(0)),
    ] {
        assert_eq!(g.find_reverb_channel_group_index(name), found, "{name}");
    }
    g.set_reverb_channel_group_preset(3, "forest", 0.0);
    assert_eq!(g.find_reverb_channel_group_index("forest"), Some(3));
}

// The name looked up is the preset the group was last given (+0x8, written by SetPreset): a new preset replaces
// the old name, whether sent at once or faded to.
#[test]
fn find_reverb_channel_group_index_follows_the_groups_last_preset() {
    let mut g = ReverbGroups::default();
    g.set_reverb_channel_group_preset(2, "old", 0.0);
    assert_eq!(g.find_reverb_channel_group_index("old"), Some(2));
    g.set_reverb_channel_group_preset(2, "new", -1.0);
    assert_eq!(g.find_reverb_channel_group_index("old"), None);
    assert_eq!(g.find_reverb_channel_group_index("new"), Some(2));
}
