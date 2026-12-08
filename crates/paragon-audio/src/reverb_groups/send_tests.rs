use crate::ducking::parse_duck_order;
use crate::mixer::pause_names;
use crate::reverb_regions::REVERB_BLEND_S;

use super::groups_tests::{abc, names};
use super::*;

// 0x005B9BD7 and 0x005B9D20: each name is tried for a duck, a pause and a music order in turn, so one name may hold
// all.
#[test]
fn one_name_is_read_for_a_duck_a_pause_and_a_music_order_alike() {
    let name = "#duck:music,1,2,3,-6#pause:x#music:y";
    assert!(parse_duck_order(name).is_some());
    assert_eq!(pause_names([name].into_iter()).len(), 1);
    assert!(crate::event::music_order([name].into_iter()).is_some());
}

// `Play` 0x005BE6A0's dry flag: the parent group `gui`, `music` or `master`, or the music's own voice.
#[test]
fn gui_music_and_master_groups_and_the_musics_voice_are_dry() {
    assert!(!reverb_dry("bhm100/amb/wind", false));
    assert!(reverb_dry("glo_gui/gui/click", false));
    assert!(reverb_dry("x/music/theme", false));
    assert!(reverb_dry("x/master/y", false));
    assert!(reverb_dry("a/b/c", true));
}

/// ReverbChannelGroup_BlendInt 0x005BFC00: start + (target - start) * progress, a row each:
/// - from the start at 0 to the target at 1, either way round;
/// - the blend is cut toward zero (_ftol2_sse), never rounded to the nearest;
/// - the target is taken as the integer it is (0x005BFC12): from 0 toward 2^24 + 1 by just under 2^-24 the blend is
///   1 - 2^-48, which the float rounds to 1; a target rounded to 2^24 first would give 1 - 2^-24, cut to 0;
/// - the blend is worked at double precision and rounded to a float once (0x005BFC24): 1 + 25165824 * (2/3 as a
///   float) is 16777217.5, which rounds to 16777218; rounding the product first (16777216) would give a tie, kept
///   at 16777216;
/// - the start is rounded to a float before the blend (0x005BFC04): 2^24 + 1 enters as 2^24, even at progress 0.
#[test]
fn blend_int_runs_from_the_start_at_nought_to_the_target_at_one() {
    let just_under = ((1u32 << 24) - 1) as f64 / (1u64 << 48) as f64;
    for (start, target, progress, want) in [
        (100, 200, 0.0, 100),
        (100, 200, 1.0, 200),
        (100, 200, 0.25, 125),
        (200, 100, 0.25, 175),
        (-10000, 0, 0.5, -5000),
        (0, 11, 0.5, 5),
        (0, -11, 0.5, -5),
        (0, 10, 0.99, 9),
        (0, -10, 0.99, -9),
        (0, (1 << 24) + 1, just_under, 1),
        (1, 1 + 3 * (1 << 23), f64::from(2.0f32 / 3.0), 16_777_218),
        ((1 << 24) + 1, (1 << 24) + 1, 0.0, 1 << 24),
    ] {
        assert_eq!(blend_int(start, target, progress), want, "{start} {target} {progress}");
    }
}

// The progress is 1 less the group's fade still to run (+0x198), as update_fade hands it on: half the fade run is
// halfway, the whole fade is the target.
#[test]
fn blend_int_takes_the_progress_of_the_groups_fade() {
    let mut g = ReverbGroups::default();
    assert_eq!(g.set_reverb_channel_group_preset(1, "x", -1.0), Some(ReverbApply::Fade));
    let half = g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(half, vec![(1, 0.5)]);
    assert_eq!(blend_int(0, 11, half[0].1), 5);
    let done = g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(done, vec![(1, 1.0)]);
    assert_eq!(blend_int(-10000, -2000, done[0].1), -2000);
}

// On success every live event's send is applied again (0x005B77F0..0x005B7825, ApplyReverbInstance 0x005B69D0): one
// with no preset of its own follows group 1, now holding the new name, and one whose preset a group holds stays
// there.
#[test]
fn sound_manager_set_reverb_preset_resends_every_event_by_the_new_groups() {
    let mut g = abc();
    g.set_reverb("hall", 0.0);
    assert_eq!(reverb_send("x/amb/wind", "", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("x/amb/drip", "hall", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("x/amb/drip", "b", false, &g), ReverbSend::Instance(1));
    g.set_reverb("cave", -1.0);
    assert_eq!(reverb_send("x/amb/wind", "", false, &g), ReverbSend::Instance(0));
    // "hall" is held by no group now: the event falls back to group 1.
    assert_eq!(reverb_send("x/amb/drip", "hall", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(2));
    // A dry event stays dry.
    assert_eq!(reverb_send("x/music/theme", "", true, &g), ReverbSend::Dry);
}

// The swap SetReverb makes moves the events of the swapped names: group 1 takes "c" from group 3, which takes the
// configured old "a", so an event of "c" moves to instance 0 and one of "a" to instance 2.
#[test]
fn sound_manager_set_reverb_preset_moves_events_with_the_swapped_names() {
    let mut g = abc();
    assert_eq!(reverb_send("x/amb/drip", "a", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(2));
    assert!(g.set_reverb("c", 0.0));
    assert_eq!(names(&g), ("c", "b", "a"));
    assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("x/amb/drip", "a", false, &g), ReverbSend::Instance(2));
    assert_eq!(reverb_send("x/amb/drip", "b", false, &g), ReverbSend::Instance(1));
}

// ReverbChannelGroup_CreateGroupAndDSP 0x005BFB40 stores the group's index (+0x1A0, 0x005BFB53) whatever order the
// groups are made or set in: a preset on group g sends to FMOD reverb instance g - 1.
#[test]
fn create_group_and_dsp_keeps_each_groups_index_as_its_reverb_instance() {
    let mut g = ReverbGroups::default();
    for (group, preset) in [(3, "c"), (1, "a"), (2, "b")] {
        assert!(
            g.set_reverb_channel_group_preset(group, preset, 0.0).is_some(),
            "{group}"
        );
    }
    assert_eq!(reverb_send("amb/x", "a", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("amb/x", "b", false, &g), ReverbSend::Instance(1));
    assert_eq!(reverb_send("amb/x", "c", false, &g), ReverbSend::Instance(2));
    assert_eq!(g.find_reverb_channel_group_index("c"), Some(3));
}

// 0x005BFB40 with no parent and no DSP (0x005BFB59/0x005BFB5D) takes FMOD's master channel group itself
// (getMasterChannelGroup, 0x005BFB6B): group 0, `0_master`, is no reverb. It takes no preset, and an event whose
// preset nothing else holds goes to group 1's instance, never to the master.
#[test]
fn create_group_and_dsp_makes_group_nought_the_master_and_no_reverb() {
    let mut g = ReverbGroups::default();
    g.set_reverb_presets(&["a".to_owned(), "b".to_owned(), "c".to_owned()]);
    assert_eq!(g.set_reverb_channel_group_preset(0, "master", 0.0), None);
    assert_eq!(g.set_reverb_channel_group_preset(0, "master", -1.0), None);
    assert_eq!(g.name(0), "");
    assert_eq!(g.fade_progress(0), None);
    assert_eq!(g.last_set(0), ReverbSet::default());
    assert_eq!(g.find_reverb_channel_group_index("master"), None);
    assert_eq!(reverb_send("amb/x", "master", false, &g), ReverbSend::Instance(0));
    assert!(g.update_fade(0.01).iter().all(|&(group, _)| group != 0));
}

// 0x005BFB40 makes its reverb DSP only when the last argument is set (0x005BFBA0), and CreateReverbChannelGroup
// 0x005C4140 always passes 0 (0x005C41DA): no group carries a DSP of the game's, and the only reverb an event
// reaches is one of FMOD's global instances, one for each of groups 1 to 3.
#[test]
fn create_group_and_dsp_gives_no_group_a_dsp_so_every_send_is_one_of_fmods_instances() {
    let mut g = ReverbGroups::default();
    g.set_reverb_presets(&["a".to_owned(), "b".to_owned(), "c".to_owned()]);
    let instances = (REVERB_GROUPS - 1) as u8;
    for preset in ["", "a", "b", "c", "none"] {
        match reverb_send("amb/x", preset, false, &g) {
            ReverbSend::Instance(i) => assert!(i < instances, "{preset}: {i}"),
            other => panic!("{preset}: {other:?}"),
        }
    }
    let mut reached: Vec<_> = ["a", "b", "c"]
        .iter()
        .map(|p| reverb_send("amb/x", p, false, &g))
        .collect();
    reached.dedup();
    assert_eq!(reached.len(), REVERB_GROUPS - 1);
}

/// ReverbChannelGroup_BlendFloat 0x005BFC40, a row each: with the fade just started (+0x198 at 1, progress 0) the
/// field is the start; with the fade done (+0x198 at 0, progress 1) the target exactly; in between, start +
/// (target - start) * progress, linear in the progress; no clamp and no abs: a target below the start and negative
/// values blend the same way.
#[test]
fn blend_runs_linearly_from_the_start_to_the_target_exactly() {
    for (start, target, progress, want) in [
        (2.5, 7.0, 0.0, 2.5),
        (0.1, 1000.0, 0.0, 0.1),
        (2.5, 7.0, 1.0, 7.0),
        (0.1, 0.3, 1.0, 0.3),
        (1000.0, 0.001, 1.0, 0.001),
        (2.0, 6.0, 0.5, 4.0),
        (2.0, 6.0, 0.25, 3.0),
        (2.0, 6.0, 0.75, 5.0),
        (6.0, 2.0, 0.25, 5.0),
        (-4.0, 4.0, 0.5, 0.0),
        (-1.0, -5.0, 0.75, -4.0),
    ] {
        assert_eq!(blend(start, target, progress), want, "{start} {target} {progress}");
    }
}

// The progress is 1 less the group's fade still to run (+0x198), as update_fade hands it on: half the fade run is
// halfway, the whole fade is the target.
#[test]
fn blend_takes_the_progress_of_the_groups_fade() {
    let mut g = ReverbGroups::default();
    assert_eq!(g.set_reverb_channel_group_preset(2, "x", -1.0), Some(ReverbApply::Fade));
    let half = g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(half, vec![(2, 0.5)]);
    assert_eq!(blend(1.0, 3.0, half[0].1), 2.0);
    let done = g.update_fade(REVERB_BLEND_S / 2.0);
    assert_eq!(done, vec![(2, 1.0)]);
    assert_eq!(blend(1.0, 0.3, done[0].1), 0.3);
}

/// `ApplyReverbInstance` 0x005C1B40 and `SetEventReverbInstance` 0x005BE6A0 over the a, b, c groups, a row each:
/// - audio_cat events keep their sends, gui/music/master events are dry, every other event is wet into one reverb:
///   its own preset's group, else the listener's.
/// - A negative instance mutes the event on every instance (0x005BE6C3, flags 0xF7, Room -10000) and skips the send
///   (JL at 0x005BE6EA). The dry byte's -1 (0x005C1B86) does it even for an event whose own preset a group holds.
/// - An instance of 0 to 2 is sent to alone (Room 0 with flag 0x10 << instance, 0x005BE6F8..0x005BE706): the group
///   holding the event's preset, less one (0x005C1B7A).
/// - No preset of the event's own (+0x84 is 0, 0x005C1B5F): group 1 (0x005C1B5A), instance 0, whatever group 1
///   holds.
/// - A preset no group holds: the search answers false (JZ at 0x005C1B74) and the group stays 1, instance 0. The
///   name is compared exactly, so another case is not found.
#[test]
fn an_event_sends_to_exactly_one_reverb_unless_authored_or_dry() {
    let g = abc();
    for (path, preset, dry, send) in [
        ("audio_cat/x", "", false, ReverbSend::Authored),
        ("amb/x", "", true, ReverbSend::Dry),
        ("amb/x", "b", true, ReverbSend::Dry),
        ("amb/x", "a", false, ReverbSend::Instance(0)),
        ("amb/x", "b", false, ReverbSend::Instance(1)),
        ("amb/x", "c", false, ReverbSend::Instance(2)),
        ("amb/x", "", false, ReverbSend::Instance(0)),
        ("amb/x", "nowhere", false, ReverbSend::Instance(0)),
        ("amb/x", "C", false, ReverbSend::Instance(0)),
    ] {
        assert_eq!(reverb_send(path, preset, dry, &g), send, "{path} {preset:?} {dry}");
    }
    let none = ReverbGroups::default();
    assert_eq!(reverb_send("amb/x", "", false, &none), ReverbSend::Instance(0));
}

/// The music themes pass -1 (0x005C303C, 0x005C4F76, 0x005C4FC0), and so does an event of a `gui`, `music` or
/// `master` group through the dry byte (+0xCC): dry, whatever their preset.
#[test]
fn set_event_reverb_instance_music_and_dry_groups_are_dry() {
    let g = abc();
    assert_eq!(
        reverb_send("x/theme/y", "c", reverb_dry("x/theme/y", true), &g),
        ReverbSend::Dry
    );
    for path in ["glo_gui/gui/click", "x/music/theme", "x/master/y"] {
        assert_eq!(
            reverb_send(path, "c", reverb_dry(path, false), &g),
            ReverbSend::Dry,
            "{path}"
        );
    }
    assert_eq!(
        reverb_send("x/amb/y", "c", reverb_dry("x/amb/y", false), &g),
        ReverbSend::Instance(2)
    );
}

/// `ApplyReverbInstance` 0x005C1B40: a path with `audio_cat` returns before `SetEventReverbInstance` (0x005C1B9A),
/// so the authored sends are kept even where the dry byte (+0xCC) is set or a group holds the event's preset.
#[test]
fn apply_reverb_instance_keeps_an_audio_cat_events_sends_over_dry_and_preset() {
    let g = abc();
    for (preset, dry) in [("", false), ("", true), ("b", false), ("b", true), ("nowhere", false)] {
        assert_eq!(
            reverb_send("audio_categories/ducking/OnDeath", preset, dry, &g),
            ReverbSend::Authored,
            "{preset} {dry}"
        );
    }
}

/// The test is `ECString::Find(L"audio_cat", 0)` (0x005C1B89): a case-sensitive search anywhere in the path.
#[test]
fn apply_reverb_instance_finds_audio_cat_anywhere_and_in_its_own_case_only() {
    let g = abc();
    assert_eq!(reverb_send("x/audio_cat/y", "", false, &g), ReverbSend::Authored);
    assert_eq!(reverb_send("my_audio_cats/y", "", false, &g), ReverbSend::Authored);
    assert_eq!(reverb_send("AUDIO_CAT/x", "", false, &g), ReverbSend::Instance(0));
    assert_eq!(reverb_send("audio/cat/x", "", false, &g), ReverbSend::Instance(0));
}

/// `FindReverbChannelGroupIndex` (0x005C18C0) takes the first group holding the name: a preset on groups 2 and 3
/// sends to instance 1 only.
#[test]
fn set_event_reverb_instance_takes_the_first_group_holding_the_preset() {
    let mut g = ReverbGroups::default();
    g.set_reverb_channel_group_preset(2, "same", 0.0);
    g.set_reverb_channel_group_preset(3, "same", 0.0);
    assert_eq!(reverb_send("amb/x", "same", false, &g), ReverbSend::Instance(1));
}
