//! `CContentRenderer_FMOD`'s reverb groups: the presets, their fades and an event's send.

use crate::audio::reverb_regions::REVERB_BLEND_S;

// --- The renderer's reverb groups (CContentRenderer_FMOD) ------------------------------------------------------------

/// The groups the renderer makes (`Init` 0x005C54B0): `0_master`, `1_masterDSP`, `0_slaveDSP`, `1_slaveDSP`. Group 0
/// is FMOD's master channel group and never a reverb; groups 1 to 3 drive FMOD reverb instances 0 to 2.
pub const REVERB_GROUPS: usize = 4;

/// How a group's preset reaches FMOD.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbApply {
    /// Sent at once (the fade gate was 0): start, target and current all take the preset (0x005C2729), and the fade
    /// that still runs blends the preset with itself.
    Now,
    /// Faded to over [`REVERB_BLEND_S`] by [`ReverbGroups::update_fade`], from the properties the group had
    /// (0x005C275C).
    Fade,
}

/// A group's sets so far (`ReverbChannelGroup_SetPreset` 0x005C23E0): how many, and how the last one applied. Every
/// set takes a new target and restarts the fade, even of the name the group already holds (nothing compares the names).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReverbSet {
    pub count: u32,
    pub apply: Option<ReverbApply>,
}

/// The three presets the renderer holds (names at +0x48), the names of the groups, and each group's fade.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReverbGroups {
    names: [String; REVERB_GROUPS],
    configured: [String; 3],
    /// Each group's +0x198: 1 as a fade starts, 0 when none runs.
    remaining: [f32; REVERB_GROUPS],
    /// Each group's sets, for the host that keeps the properties.
    sets: [ReverbSet; REVERB_GROUPS],
}

impl ReverbGroups {
    /// The preset a group holds.
    pub fn name(&self, group: usize) -> &str {
        self.names.get(group).map_or("", String::as_str)
    }

    /// The group's sets so far: the host takes a new target whenever it changes.
    pub fn last_set(&self, group: usize) -> ReverbSet {
        self.sets.get(group).copied().unwrap_or_default()
    }

    /// How far the group's fade has come, 1 less its +0x198 (0 just set, 1 done), while one runs; `None` when none
    /// does, the group then holding its target (`ReverbChannelGroup_UpdateFade` copies it at the fade's end,
    /// 0x005C0CE7).
    pub fn fade_progress(&self, group: usize) -> Option<f64> {
        let remaining = *self.remaining.get(group)?;
        (remaining > 0.0).then_some(1.0 - f64::from(remaining))
    }

    /// `FindReverbChannelGroupIndex` (0x005C18C0): the first group whose name equals `name` exactly, from group 0.
    pub fn find_reverb_channel_group_index(&self, name: &str) -> Option<usize> {
        self.names.iter().position(|n| n == name)
    }

    /// `SetReverbChannelGroupPreset` (0x005C30A0) over `ReverbChannelGroup_SetPreset` (0x005C23E0): a group 1 to 3
    /// takes the name; a `time` not at least 0 (below 0, or NaN: the FCOM at 0x005C30F5) becomes [`REVERB_BLEND_S`]; the
    /// gate is that time, and 0 sends the preset at once while any other fades to it from the properties the group has.
    /// Either way the group's fade starts (1.0 remaining, stored at 0x005C26FA before the gate is tested and cleared by
    /// neither branch), and it always runs [`REVERB_BLEND_S`]: the gate only chooses between the two. Group 0 and groups
    /// beyond are refused (0x005C30C2, 0x005C30C6). The host resolves the name to FMOD's properties (`force_generic` its
    /// own, else the event system's preset, else "off") and keeps the start and target, taking a new target at each set
    /// ([`Self::last_set`]).
    ///
    /// Left out: the null vector, null group and checked-index guards (0x005C30A6, 0x005C30E1, 0x005C30DA), the groups
    /// here being fixed arrays; the unused third argument and the 0.0 handed on (0x005C310D), read by neither function;
    /// the callee's no-event-system return (0x005C2437) and FMOD's result as the bool (0x005C2751), Paragon having no
    /// FMOD to be missing or to fail; and the callee's instance test (0x005C26EA), true of groups 1 to 3.
    pub fn set_reverb_channel_group_preset(&mut self, group: usize, name: &str, time: f32) -> Option<ReverbApply> {
        if group == 0 || group >= REVERB_GROUPS {
            return None;
        }
        let gate = if time >= 0.0 { time } else { REVERB_BLEND_S };
        self.names[group] = name.to_owned();
        self.remaining[group] = 1.0;
        let apply = if gate == 0.0 {
            ReverbApply::Now
        } else {
            ReverbApply::Fade
        };
        let set = &mut self.sets[group];
        set.count = set.count.wrapping_add(1);
        set.apply = Some(apply);
        Some(apply)
    }

    /// `SetReverbPresets` (0x005C37F0): the three configured names (+0x48, 0x1C apart up to 0x54), each set on its group,
    /// 1 to 3, at once. The list is of any length: a name past its end is empty (the wstring built at 0x005C3834 and
    /// assigned only below the size, 0x005C384A), and names beyond the third are ignored.
    pub fn set_reverb_presets(&mut self, names: &[String]) {
        for (i, configured) in self.configured.iter_mut().enumerate() {
            *configured = names.get(i).cloned().unwrap_or_default();
        }
        for i in 0..self.configured.len() {
            let name = self.configured[i].clone();
            self.set_reverb_channel_group_preset(i + 1, &name, 0.0);
        }
    }

    /// `CContentRenderer_FMOD::SetReverb` (0x005C35F0), the listener's preset: group 1 takes `name` (`time` as given).
    /// If group 2 or 3 held `name`, that group takes group 1's old name instead, with a fade whatever the caller
    /// passed (-1), when the old name is one of the configured three; otherwise (the old name is not configured) groups 2
    /// and 3 take the configured names other than `name`, in order, with the caller's `time`. If no other group held
    /// `name`, nothing more. Returns whether group 1 was set.
    pub fn set_reverb(&mut self, name: &str, time: f32) -> bool {
        let old = self.names[1].clone();
        if self.set_reverb_channel_group_preset(1, name, time).is_none() {
            return false;
        }
        let Some(k) = (2..REVERB_GROUPS).find(|&g| self.names[g] == name) else {
            return true;
        };
        if self.configured.contains(&old) {
            self.set_reverb_channel_group_preset(k, &old, -1.0);
        } else {
            let mut next = 2;
            for c in self.configured.clone() {
                if c != name {
                    self.set_reverb_channel_group_preset(next, &c, time);
                    next += 1;
                    if next > 3 {
                        break;
                    }
                }
            }
        }
        true
    }

    /// `ReverbChannelGroup_UpdateFade` (0x005C09A0) for every group, each frame. Only a group whose +0x198 is above 0
    /// runs (0x005C09B0). It loses `dt / 0.33` (the group's +0x19C), worked at the x87's double precision and rounded
    /// to a float once as it is stored (0x005C09DD). Then either it is still above 0 and the fields are blended at
    /// `1 - remaining` (0x005C0A10), or the fade is over: +0x198 becomes 0 and the group takes its target whole
    /// (0x005C0CE7). Either way the group goes to FMOD this frame (0x005C0D42). Returns those groups and how far each
    /// has come: 0 at the start, 1 when done. The progress stays unrounded, as on the x87 stack the blends read it
    /// from; see [`blend`].
    pub fn update_fade(&mut self, dt: f32) -> Vec<(usize, f64)> {
        let mut sent = Vec::new();
        for g in 1..REVERB_GROUPS {
            if self.remaining[g] <= 0.0 {
                continue;
            }
            let remaining = (f64::from(self.remaining[g]) - f64::from(dt) / f64::from(REVERB_BLEND_S)) as f32;
            self.remaining[g] = if remaining <= 0.0 { 0.0 } else { remaining };
            sent.push((g, 1.0 - f64::from(self.remaining[g])));
        }
        sent
    }
}

/// One numeric field of a preset mid-fade (`ReverbChannelGroup_BlendFloat` 0x005BFC40): `start + (target - start) *
/// progress`, worked on the x87 stack at double precision and rounded to a float once as it is stored (0x005BFC60).
/// The progress is `1 - remaining`, computed on the stack and never rounded to a float (0x005BFC4C).
/// The integer fields are [`blend_int`] (`BlendInt` 0x005BFC00).
pub fn blend(start: f32, target: f32, progress: f64) -> f32 {
    let start = f64::from(start);
    (start + (f64::from(target) - start) * progress) as f32
}

/// `ReverbChannelGroup_BlendInt` (0x005BFC00): `start + (target - start) * progress`, truncated toward zero (`_ftol2_sse`
/// 0x008E34F0). Only `start` is rounded to a float first (0x005BFC04); `target` is loaded as it is (0x005BFC12), the sum
/// is worked at the x87's double precision and rounded to a float once (0x005BFC24) before it is truncated. The
/// progress is `1 - remaining` as it stands on the stack (0x005BFC10).
pub fn blend_int(start: i32, target: i32, progress: f64) -> i32 {
    let start = f64::from(start as f32);
    let blended = (start + (f64::from(target) - start) * progress) as f32;
    blended as i32
}

/// Which reverb an event sends to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReverbSend {
    /// A path with `audio_cat`: the event's authored sends are kept.
    Authored,
    /// Muted on every instance (a `gui`, `music` or `master` group's event, +0xCC).
    Dry,
    /// Wet into exactly this FMOD reverb instance (0 to 2).
    Instance(u8),
}

/// The dry flag (+0xCC) [`reverb_send`] takes: set when the event's parent group is named `gui`, `music` or `master` (`Play`,
/// compared as whole strings), and for a voice of the music (whose events are made with their reverb wet at -60 dB, DAOLib
/// dev/AUDIO.md, "Music": the same silence).
pub fn reverb_dry(path: &str, music: bool) -> bool {
    let parent = path.rsplit('/').nth(1).unwrap_or("");
    music || matches!(parent, "gui" | "music" | "master")
}

/// `ApplyReverbInstance` (0x005C1B40) and `SetEventReverbInstance` (0x005BE6A0). The instance is the index of the group
/// holding the event's own preset (+0x70) when it has one and a group holds it, else group 1, less one; a result outside
/// 0 to 3, or `dry`, leaves the event muted on all of them.
pub fn reverb_send(path: &str, event_preset: &str, dry: bool, groups: &ReverbGroups) -> ReverbSend {
    if path.contains("audio_cat") {
        return ReverbSend::Authored;
    }
    if dry {
        return ReverbSend::Dry;
    }
    let group = if event_preset.is_empty() {
        Some(1)
    } else {
        groups.find_reverb_channel_group_index(event_preset).or(Some(1))
    };
    match group {
        Some(g) if (1..=3).contains(&g) => ReverbSend::Instance((g - 1) as u8),
        _ => ReverbSend::Dry,
    }
}

#[cfg(test)]
mod mixer_tests {
    use super::*;
    use crate::audio::ducking::parse_duck_order;
    use crate::audio::mixer::pause_names;

    // 0x005B9BD7 and 0x005B9D20: each name is tried for a duck, a pause and a music order in turn, so one name may hold all.
    #[test]
    fn one_name_is_read_for_a_duck_a_pause_and_a_music_order_alike() {
        let name = "#duck:music,1,2,3,-6#pause:x#music:y";
        assert!(parse_duck_order(name).is_some());
        assert_eq!(pause_names([name].into_iter()).len(), 1);
        assert!(crate::audio::event::music_order([name].into_iter()).is_some());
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
}

#[cfg(test)]
mod tests {
    use super::*;

    // SetReverb 0x005C35F0: the listener's preset is group 1's; a preset already on another group swaps that group to
    // group 1's old one, fading, so no two groups hold one preset.
    #[test]
    fn the_listeners_preset_never_sits_on_two_groups() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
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

    // ReverbChannelGroup_BlendInt 0x005BFC00: start + (target - start) * progress, from the start at 0 to the target at 1,
    // either way round.
    #[test]
    fn blend_int_runs_from_the_start_at_nought_to_the_target_at_one() {
        assert_eq!(blend_int(100, 200, 0.0), 100);
        assert_eq!(blend_int(100, 200, 1.0), 200);
        assert_eq!(blend_int(100, 200, 0.25), 125);
        assert_eq!(blend_int(200, 100, 0.25), 175);
        assert_eq!(blend_int(-10000, 0, 0.5), -5000);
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

    // The blend is cut toward zero (_ftol2_sse), never rounded to the nearest.
    #[test]
    fn blend_int_cuts_toward_zero() {
        assert_eq!(blend_int(0, 11, 0.5), 5);
        assert_eq!(blend_int(0, -11, 0.5), -5);
        assert_eq!(blend_int(0, 10, 0.99), 9);
        assert_eq!(blend_int(0, -10, 0.99), -9);
    }

    // The target is taken as the integer it is (0x005BFC12): from 0 toward 2^24 + 1 by just under 2^-24 the blend is
    // 1 - 2^-48, which the float rounds to 1; a target rounded to 2^24 first would give 1 - 2^-24, cut to 0.
    #[test]
    fn blend_int_takes_the_target_exactly() {
        let progress = ((1u32 << 24) - 1) as f64 / (1u64 << 48) as f64;
        assert_eq!(blend_int(0, (1 << 24) + 1, progress), 1);
    }

    // The blend is worked at double precision and rounded to a float once (0x005BFC24): 1 + 25165824 * (2/3 as a float)
    // is 16777217.5, which rounds to 16777218; rounding the product first (16777216) would give a tie, kept at 16777216.
    #[test]
    fn blend_int_rounds_the_blend_to_a_float_once() {
        assert_eq!(blend_int(1, 1 + 3 * (1 << 23), f64::from(2.0f32 / 3.0)), 16_777_218);
    }

    fn names(g: &ReverbGroups) -> (&str, &str, &str) {
        (g.name(1), g.name(2), g.name(3))
    }

    // The groups whose last set fades (a set sent at once runs its fade's clock too, so the clock does not tell).
    fn fading(g: &mut ReverbGroups) -> Vec<usize> {
        (1..REVERB_GROUPS)
            .filter(|&i| g.last_set(i).apply == Some(ReverbApply::Fade))
            .collect()
    }

    fn list(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| n.to_string()).collect()
    }

    // CContentRenderer_FMOD::SetReverbPresets 0x005C37F0: name i goes on group i + 1.
    #[test]
    fn set_reverb_presets_puts_each_name_on_its_group() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert_eq!(names(&g), ("a", "b", "c"));
        assert_eq!(g.name(0), "");
    }

    // Each group is set with a time of 0: the presets are sent at once, a fade already running included.
    #[test]
    fn set_reverb_presets_sends_the_presets_at_once() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "x", -1.0);
        g.set_reverb_channel_group_preset(2, "y", -1.0);
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        for group in 1..REVERB_GROUPS {
            assert_eq!(g.last_set(group).apply, Some(ReverbApply::Now), "{group}");
        }
    }

    // The names become the configured three that SetReverb swaps and refills from: group 1's old "a" is configured, so
    // the group holding the new name takes it.
    #[test]
    fn set_reverb_presets_configures_the_names_set_reverb_reads() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert!(g.set_reverb("b", -1.0));
        assert_eq!(names(&g), ("b", "a", "c"));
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
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        g.set_reverb_presets(&list(&["d"]));
        assert_eq!(names(&g), ("d", "", ""));
        g.set_reverb_channel_group_preset(1, "a", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "d", ""));
    }

    // CContentRenderer_FMOD::SetReverb 0x005C35F0: group 1 takes the name with the caller's time, and true comes back.
    #[test]
    fn set_reverb_gives_group_one_the_name_with_the_callers_time() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("z", -1.0));
        assert_eq!(g.name(1), "z");
        assert!(fading(&mut g).contains(&1));
    }

    // Neither group 2 nor 3 holds the name: they keep their presets.
    #[test]
    fn set_reverb_leaves_groups_two_and_three_when_neither_holds_the_name() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("z", 0.0));
        assert_eq!(names(&g), ("z", "b", "c"));
    }

    // Group 2 is looked at before group 3: with both holding the name, only group 2 takes the old one.
    #[test]
    fn set_reverb_deals_with_group_two_before_group_three() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        g.set_reverb_channel_group_preset(3, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "a", "x"));
    }

    // The old name read before group 1 is set, and configured: the group that held the name takes it, faded to (-1).
    #[test]
    fn set_reverb_swaps_a_configured_old_name_onto_the_group_holding_the_name_with_a_fade() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("c", 0.0));
        assert_eq!(names(&g), ("c", "b", "a"));
        assert!(fading(&mut g).contains(&3));
    }

    // The old name not configured: groups 2 and 3 take, in order, the configured names other than the name, with the
    // caller's time.
    #[test]
    fn set_reverb_refills_from_the_configured_names_when_the_old_one_is_not_configured() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("z", 0.0));
        assert!(g.set_reverb("b", -1.0));
        assert_eq!(names(&g), ("b", "a", "c"));
        let f = fading(&mut g);
        assert!(f.contains(&2) && f.contains(&3), "{f:?}");
    }

    // The refill stops once group 3 is set: with no configured name equal to the name, the third is never used.
    #[test]
    fn set_reverb_refills_no_further_than_group_three() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        g.set_reverb_channel_group_preset(1, "y", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        assert!(g.set_reverb("x", 0.0));
        assert_eq!(names(&g), ("x", "a", "b"));
        assert_eq!(g.find_reverb_channel_group_index("c"), None);
    }

    // The names compare exactly: "B" is not "b", so group 2 holding "b" is not touched.
    #[test]
    fn set_reverb_compares_names_exactly() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert!(g.set_reverb("B", 0.0));
        assert_eq!(names(&g), ("B", "b", "c"));
    }

    // SoundManager::SetReverbPreset 0x005B7790 hands the name and time to the renderer's SetReverb (slot +0x38, call at
    // 0x005B77C3): an area's cut (time 0) sends group 1's preset at once, a trigger's enter or leave (-1) fades to it.
    #[test]
    fn sound_manager_set_reverb_preset_gives_group_one_the_name_with_the_callers_time() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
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

    // It returns the renderer's bool (0x005B77C5, 0x005B7836): true, group 1 being always set, whatever the name.
    #[test]
    fn sound_manager_set_reverb_preset_returns_true_when_group_one_is_set() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert!(g.set_reverb("hall", 0.0));
        assert!(g.set_reverb("", -1.0));
        assert!(g.set_reverb("b", -1.0));
    }

    // On success every live event's send is applied again (0x005B77F0..0x005B7825, ApplyReverbInstance 0x005B69D0): one
    // with no preset of its own follows group 1, now holding the new name, and one whose preset a group holds stays there.
    #[test]
    fn sound_manager_set_reverb_preset_resends_every_event_by_the_new_groups() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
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
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert_eq!(reverb_send("x/amb/drip", "a", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(2));
        assert!(g.set_reverb("c", 0.0));
        assert_eq!(names(&g), ("c", "b", "a"));
        assert_eq!(reverb_send("x/amb/drip", "c", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("x/amb/drip", "a", false, &g), ReverbSend::Instance(2));
        assert_eq!(reverb_send("x/amb/drip", "b", false, &g), ReverbSend::Instance(1));
    }

    // The name kept as the manager's current preset (+0x74, 0x005B782F) is the name group 1 holds after the call, a swap
    // or a refill of groups 2 and 3 included.
    #[test]
    fn sound_manager_set_reverb_preset_keeps_the_name_group_one_holds() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        for name in ["c", "z", "b", "", "a"] {
            assert!(g.set_reverb(name, -1.0));
            assert_eq!(g.name(1), name);
        }
    }

    // SetReverbChannelGroupPreset 0x005C30A0: only groups 1 to 3 are taken (0 < index < size, 0x005C30C2/0x005C30C6);
    // group 0 and those past the last are refused and nothing changes.
    #[test]
    fn set_reverb_channel_group_preset_refuses_group_nought_and_groups_past_the_last() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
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
        assert_eq!(crate::audio::reverb_groups::REVERB_GROUPS, 4);
        let mut g = crate::audio::reverb_groups::ReverbGroups::default();
        for group in 0..crate::audio::reverb_groups::REVERB_GROUPS {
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
    // 0x005C4140 always passes 0 (0x005C41DA): no group carries a DSP of the game's, and the only reverb an event reaches
    // is one of FMOD's global instances, one for each of groups 1 to 3.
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

    // SetReverb 0x005C35F0 over it: the listener's cut (0) and the swap's fade (-1) each reach their own group as given.
    #[test]
    fn set_reverb_channel_group_preset_under_set_reverb_cuts_group_one_and_fades_the_swap() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&list(&["a", "b", "c"]));
        assert!(g.set_reverb("c", 0.0));
        assert_eq!(g.last_set(1).apply, Some(ReverbApply::Now));
        assert_eq!(g.last_set(3).apply, Some(ReverbApply::Fade));
        assert_eq!((g.fade_progress(1), g.fade_progress(3)), (Some(0.0), Some(0.0)));
    }

    // FindReverbChannelGroupIndex 0x005C18C0: a group holding the name is found at its index.
    #[test]
    fn find_reverb_channel_group_index_finds_the_group_holding_the_name() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "cave", 0.0);
        g.set_reverb_channel_group_preset(2, "hall", 0.0);
        g.set_reverb_channel_group_preset(3, "forest", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("cave"), Some(1));
        assert_eq!(g.find_reverb_channel_group_index("hall"), Some(2));
        assert_eq!(g.find_reverb_channel_group_index("forest"), Some(3));
    }

    // The search runs from group 0 up and stops at the first match: the lowest index holding the name wins.
    #[test]
    fn find_reverb_channel_group_index_takes_the_lowest_group() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "a", 0.0);
        g.set_reverb_channel_group_preset(2, "hall", 0.0);
        g.set_reverb_channel_group_preset(3, "hall", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("hall"), Some(2));
    }

    // std::operator== on the whole string: another case, a prefix or a longer name does not match.
    #[test]
    fn find_reverb_channel_group_index_matches_the_whole_name_exactly() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "hall", 0.0);
        g.set_reverb_channel_group_preset(2, "x", 0.0);
        g.set_reverb_channel_group_preset(3, "y", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("Hall"), None);
        assert_eq!(g.find_reverb_channel_group_index("hal"), None);
        assert_eq!(g.find_reverb_channel_group_index("halls"), None);
        assert_eq!(g.find_reverb_channel_group_index("hall"), Some(1));
    }

    // No group holding the name: nothing is found.
    #[test]
    fn find_reverb_channel_group_index_finds_nothing_without_a_match() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(1, "a", 0.0);
        g.set_reverb_channel_group_preset(2, "b", 0.0);
        g.set_reverb_channel_group_preset(3, "c", 0.0);
        assert_eq!(g.find_reverb_channel_group_index("d"), None);
    }

    // Group 0 is searched too: it never takes a preset, so the empty name every group starts with finds index 0.
    #[test]
    fn find_reverb_channel_group_index_searches_group_nought() {
        let mut g = ReverbGroups::default();
        assert_eq!(g.find_reverb_channel_group_index(""), Some(0));
        for i in 1..REVERB_GROUPS {
            g.set_reverb_channel_group_preset(i, "set", 0.0);
        }
        assert_eq!(g.find_reverb_channel_group_index(""), Some(0));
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

    // ReverbChannelGroup_BlendFloat 0x005BFC40: with the fade just started (+0x198 at 1, progress 0) the field is the start.
    #[test]
    fn blend_is_the_start_as_the_fade_starts() {
        assert_eq!(blend(2.5, 7.0, 0.0), 2.5);
        assert_eq!(blend(0.1, 1000.0, 0.0), 0.1);
    }

    // With the fade done (+0x198 at 0, progress 1) the field is the target exactly.
    #[test]
    fn blend_is_the_target_exactly_when_the_fade_is_done() {
        assert_eq!(blend(2.5, 7.0, 1.0), 7.0);
        assert_eq!(blend(0.1, 0.3, 1.0), 0.3);
        assert_eq!(blend(1000.0, 0.001, 1.0), 0.001);
    }

    // In between, start + (target - start) * progress: linear in the progress.
    #[test]
    fn blend_runs_linearly_from_the_start_to_the_target() {
        assert_eq!(blend(2.0, 6.0, 0.5), 4.0);
        assert_eq!(blend(2.0, 6.0, 0.25), 3.0);
        assert_eq!(blend(2.0, 6.0, 0.75), 5.0);
    }

    // No clamp and no abs: a target below the start and negative values blend the same way.
    #[test]
    fn blend_runs_down_and_through_negative_values() {
        assert_eq!(blend(6.0, 2.0, 0.25), 5.0);
        assert_eq!(blend(-4.0, 4.0, 0.5), 0.0);
        assert_eq!(blend(-1.0, -5.0, 0.75), -4.0);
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

    // 0x005C1B40: audio_cat events keep their sends, gui/music/master events are dry, every other event is wet into one
    // reverb: its own preset's group, else the listener's.
    #[test]
    fn an_event_sends_to_exactly_one_reverb_unless_authored_or_dry() {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        assert_eq!(reverb_send("audio_cat/x", "", false, &g), ReverbSend::Authored);
        assert_eq!(reverb_send("amb/x", "", true, &g), ReverbSend::Dry);
        assert_eq!(reverb_send("amb/x", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "c", false, &g), ReverbSend::Instance(2));
    }

    fn three_presets() -> ReverbGroups {
        let mut g = ReverbGroups::default();
        g.set_reverb_presets(&["a".into(), "b".into(), "c".into()]);
        g
    }

    /// `SetEventReverbInstance` 0x005BE6A0: a negative instance mutes the event on every instance (0x005BE6C3, flags 0xF7,
    /// Room -10000) and skips the send (JL at 0x005BE6EA). The dry byte's -1 (0x005C1B86) does it even for an event whose
    /// own preset a group holds.
    #[test]
    fn set_event_reverb_instance_negative_mutes_every_instance() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "", true, &g), ReverbSend::Dry);
        assert_eq!(reverb_send("amb/x", "b", true, &g), ReverbSend::Dry);
    }

    /// An instance of 0 to 2 is sent to alone (Room 0 with flag 0x10 << instance, 0x005BE6F8..0x005BE706): the group
    /// holding the event's preset, less one (0x005C1B7A).
    #[test]
    fn set_event_reverb_instance_sends_to_the_one_instance_of_the_presets_group() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "a", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "b", false, &g), ReverbSend::Instance(1));
        assert_eq!(reverb_send("amb/x", "c", false, &g), ReverbSend::Instance(2));
    }

    /// No preset of the event's own (+0x84 is 0, 0x005C1B5F): group 1 (0x005C1B5A), instance 0, whatever group 1 holds.
    #[test]
    fn set_event_reverb_instance_without_a_preset_sends_to_instance_nought() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(
            reverb_send("amb/x", "", false, &ReverbGroups::default()),
            ReverbSend::Instance(0)
        );
    }

    /// A preset no group holds: the search answers false (JZ at 0x005C1B74) and the group stays 1, instance 0. The name is
    /// compared exactly, so another case is not found.
    #[test]
    fn set_event_reverb_instance_with_a_preset_no_group_holds_sends_to_instance_nought() {
        let g = three_presets();
        assert_eq!(reverb_send("amb/x", "nowhere", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("amb/x", "C", false, &g), ReverbSend::Instance(0));
    }

    /// The music themes pass -1 (0x005C303C, 0x005C4F76, 0x005C4FC0), and so does an event of a `gui`, `music` or `master`
    /// group through the dry byte (+0xCC): dry, whatever their preset.
    #[test]
    fn set_event_reverb_instance_music_and_dry_groups_are_dry() {
        let g = three_presets();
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

    /// `ApplyReverbInstance` 0x005C1B40: a path with `audio_cat` returns before `SetEventReverbInstance` (0x005C1B9A), so
    /// the authored sends are kept even where the dry byte (+0xCC) is set or a group holds the event's preset.
    #[test]
    fn apply_reverb_instance_keeps_an_audio_cat_events_sends_over_dry_and_preset() {
        let g = three_presets();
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
        let g = three_presets();
        assert_eq!(reverb_send("x/audio_cat/y", "", false, &g), ReverbSend::Authored);
        assert_eq!(reverb_send("my_audio_cats/y", "", false, &g), ReverbSend::Authored);
        assert_eq!(reverb_send("AUDIO_CAT/x", "", false, &g), ReverbSend::Instance(0));
        assert_eq!(reverb_send("audio/cat/x", "", false, &g), ReverbSend::Instance(0));
    }

    /// `FindReverbChannelGroupIndex` (0x005C18C0) takes the first group holding the name: a preset on groups 2 and 3 sends to
    /// instance 1 only.
    #[test]
    fn set_event_reverb_instance_takes_the_first_group_holding_the_preset() {
        let mut g = ReverbGroups::default();
        g.set_reverb_channel_group_preset(2, "same", 0.0);
        g.set_reverb_channel_group_preset(3, "same", 0.0);
        assert_eq!(reverb_send("amb/x", "same", false, &g), ReverbSend::Instance(1));
    }
}
