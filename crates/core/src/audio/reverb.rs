//! The game's reverb as numbers (DAOLib dev/AUDIO.md, "Reverb"): the presets of `master_reverb.fev`, what a group of the
//! renderer holds, and the design a reverb effect is built from. No audio device is needed here.
//!
//! What the exe does, read (DAOrigins.exe, GOG):
//! - A preset is a name; `SoundEventInstance::SetReverbPresetName` (0x005B69A0) stores it on the event instance and hands
//!   it to the event's content (vtable slot +0x8C; the name is the content's +0x70), `SoundEventInstance::ApplyReverbInstance`
//!   (0x005B69D0) is that content's slot +0x88 (0x005C1B40, [`crate::audio::reverb_groups::reverb_send`]), and
//!   `SoundManager::SetReverbPresets` (0x005B6B80) the renderer's slot +0x3C (0x005C37F0,
//!   [`crate::audio::reverb_groups::ReverbGroups::set_presets`]); each is a forward to the renderer, none holds a rule of its own.
//! - A group's FMOD properties (the 31-dword `FMOD_REVERB_PROPERTIES`) come from the event system's preset of that name
//!   (vtable +0x64), else "off" (Room -10000), and go to FMOD's global reverb instance `group - 1` (vtable +0x5C): FMOD
//!   itself is the effect. There is no DSP of the game's: `ReverbChannelGroup_CreateGroupAndDSP` (0x005BFB40) makes a
//!   `createDSPByType(0x12)` only when its last argument is set, and the renderer's `CreateReverbChannelGroup` passes 0,
//!   so `ReverbChannelGroup_ApplyToDSP` (0x005BFC70) never runs.
//! - 0x005BFC70, were there a DSP, sets the fifteen parameters of FMOD's SFX reverb in the order of its switch, 0 to 14:
//!   DryLevel, Room, RoomHF, RoomRolloffFactor, DecayTime, DecayHFRatio, ReflectionsLevel, ReflectionsDelay, ReverbLevel,
//!   ReverbDelay, Diffusion, Density, HFReference, RoomLF, LFReference (the names are FMOD 4's `FMOD_DSP_SFXREVERB`
//!   enum, INFERRED from the count and the order the file keeps). The same fifteen are [`ReverbProps`]: the file's
//!   fourteen and the dry level, which no preset sets and which is 0.
//! - Routing is [`crate::audio::reverb_groups::reverb_send`]: an event is wet into exactly one instance at full send (Room 0 on the
//!   channel's send), the others muted, and the gui, music and master groups' events dry.
//!
//! What the exe does not say, and FMOD's closed code decides, is INFERRED here and in [`ReverbDesign`]: how the fifteen
//! values shape the sound. They follow the I3DL2 / EAX conventions FMOD's reverb is documented to take its names from.

use crate::audio::reverb_groups::ReverbApply;
use crate::audio::reverb_groups::ReverbGroups;
use crate::audio::reverb_groups::ReverbSet;
use std::collections::HashMap;

/// A reverb's parameters in the units of the file and of FMOD's SFX reverb: levels in millibels (1/100 dB), times in
/// seconds, diffusion and density in percent, references in Hz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbProps {
    /// 0 DryLevel (mB; not in the file, 0).
    pub dry: i32,
    /// 1 Room: the whole effect's level.
    pub room: i32,
    /// 2 RoomHF: the effect's level at high frequencies, relative to `room`.
    pub room_hf: i32,
    /// 3 RoomRolloffFactor: the effect's rolloff with distance (FMOD's, for its 3-D reverbs).
    pub room_rolloff: f32,
    /// 4 DecayTime (s).
    pub decay_time: f32,
    /// 5 DecayHFRatio: the decay time at high frequencies over `decay_time`.
    pub decay_hf_ratio: f32,
    /// 6 ReflectionsLevel (mB), relative to `room`.
    pub reflections: i32,
    /// 7 ReflectionsDelay (s).
    pub reflect_delay: f32,
    /// 8 ReverbLevel (mB), the late reverberation, relative to `room`.
    pub reverb: i32,
    /// 9 ReverbDelay (s), after the first reflection.
    pub reverb_delay: f32,
    /// 10 Diffusion (%).
    pub diffusion: f32,
    /// 11 Density (%).
    pub density: f32,
    /// 12 HFReference (Hz).
    pub hf_reference: f32,
    /// 13 RoomLF (mB).
    pub room_lf: i32,
    /// 14 LFReference (Hz).
    pub lf_reference: f32,
}

impl ReverbProps {
    /// The properties `ReverbChannelGroup_SetPreset` (0x005C23E0) starts from, kept for an empty or unknown name: Room
    /// and RoomHF -10000 (0xFFFFD8F0 at 0x005C2457), and the other fields as the exe's stack copy of them holds
    /// them, 0x005C2440 to 0x005C24F0: reflections -2602, reflection delay 0.007, reverb 200, reverb delay 0.011,
    /// HF reference 5000, LF reference 250, and diffusion and density 0 (the copy sets neither; the generic preset's
    /// 100 are written only by its own branch).
    pub const OFF: ReverbProps = ReverbProps {
        dry: 0,
        room: -10000,
        room_hf: -10000,
        room_rolloff: 0.0,
        decay_time: 1.0,
        decay_hf_ratio: 1.0,
        reflections: -2602,
        reflect_delay: 0.007,
        reverb: 200,
        reverb_delay: 0.011,
        diffusion: 0.0,
        density: 0.0,
        hf_reference: 5000.0,
        room_lf: 0,
        lf_reference: 250.0,
    };

    /// The preset of the name `force_generic`, which `ReverbChannelGroup_SetPreset` (0x005C23E0) builds itself instead of
    /// asking the event system (the name compared exactly, 0x005C24FD): Room -1000, RoomHF -100, decay 1.49 s at 0.83,
    /// reflections -2602 after 0.007 s, reverb 200 after 0.011 s, diffusion and density 100, references 5000 and 250 Hz.
    pub const GENERIC: ReverbProps = ReverbProps {
        dry: 0,
        room: -1000,
        room_hf: -100,
        room_rolloff: 0.0,
        decay_time: 1.49,
        decay_hf_ratio: 0.83,
        reflections: -2602,
        reflect_delay: 0.007,
        reverb: 200,
        reverb_delay: 0.011,
        diffusion: 100.0,
        density: 100.0,
        hf_reference: 5000.0,
        room_lf: 0,
        lf_reference: 250.0,
    };

    /// Whether the wet output is silent: Room at its floor (`UpdateFade` 0x005C09EF bypasses a DSP at `Room <= -10000`;
    /// FMOD's own instance is silent there too, DAOLib dev/AUDIO.md).
    pub fn is_off(&self) -> bool {
        self.room <= -10000
    }

    /// The preset part-way from `start` to `target` (`ReverbChannelGroup_UpdateFade` 0x005C09A0): every numeric field
    /// `start + (target - start) * progress`, the integers truncated ([`crate::audio::reverb_groups::blend_int`]).
    pub fn blend(start: &Self, target: &Self, progress: f64) -> Self {
        use crate::audio::reverb_groups::blend;
        use crate::audio::reverb_groups::blend_int;
        let p = progress.clamp(0.0, 1.0);
        Self {
            dry: blend_int(start.dry, target.dry, p),
            room: blend_int(start.room, target.room, p),
            room_hf: blend_int(start.room_hf, target.room_hf, p),
            room_rolloff: blend(start.room_rolloff, target.room_rolloff, p),
            decay_time: blend(start.decay_time, target.decay_time, p),
            decay_hf_ratio: blend(start.decay_hf_ratio, target.decay_hf_ratio, p),
            reflections: blend_int(start.reflections, target.reflections, p),
            reflect_delay: blend(start.reflect_delay, target.reflect_delay, p),
            reverb: blend_int(start.reverb, target.reverb, p),
            reverb_delay: blend(start.reverb_delay, target.reverb_delay, p),
            diffusion: blend(start.diffusion, target.diffusion, p),
            density: blend(start.density, target.density, p),
            hf_reference: blend(start.hf_reference, target.hf_reference, p),
            room_lf: blend_int(start.room_lf, target.room_lf, p),
            lf_reference: blend(start.lf_reference, target.lf_reference, p),
        }
    }
}

impl Default for ReverbProps {
    fn default() -> Self {
        Self::OFF
    }
}

/// Millibels to a linear amplitude: `10^(mB / 2000)`.
pub fn millibels_to_gain(mb: i32) -> f32 {
    10f32.powf(mb as f32 / 2000.0)
}

/// What a reverb effect is built from: the I3DL2 mapping of [`ReverbProps`] onto a pre-delayed feedback delay network with
/// early taps (INFERRED throughout: FMOD's reverb is closed, the exe only hands it the values).
///
/// - Levels (I3DL2): the early reflections are `room + reflections` mB and the late reverberation `room + reverb` mB,
///   both relative to the room level; the wet signal's high frequencies are `room_hf` mB down from it, above
///   `hf_reference`.
/// - Decay: a delay line of `d` seconds in the network loses 60 dB in `decay_time`, so its loop gain is
///   `10^(-3 d / decay_time)`; at high frequencies `decay_time * decay_hf_ratio` takes its place.
/// - Delays: the first reflection at `reflect_delay`, the late reverberation `reverb_delay` after it.
/// - Diffusion sets the strength of the allpass stages before the network (0 to 0.7 as 0 to 100 %); density scales the
///   network's delay lengths (100 % the shortest, 0 % one and a half times as long).
/// - `room_rolloff` (a 3-D distance rolloff of FMOD's own reverbs, which the game's mix does not use) and the low-frequency
///   pair (`room_lf`, `lf_reference`) are not modelled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReverbDesign {
    /// Whether anything sounds.
    pub active: bool,
    /// The early reflections' linear gain, and when the first arrives (s).
    pub early_gain: f32,
    pub early_delay: f32,
    /// The late reverberation's linear gain, and its delay from the start of the effect (s).
    pub late_gain: f32,
    pub late_delay: f32,
    /// The wet input's high-frequency gain (linear) above `hf_reference` (Hz).
    pub hf_gain: f32,
    pub hf_reference: f32,
    /// The decay time (s) at low and at high frequencies.
    pub decay: f32,
    pub decay_hf: f32,
    /// The input allpass coefficient, 0 to 0.7.
    pub diffusion: f32,
    /// The factor on the network's delay lengths, 1 to 1.5.
    pub length_scale: f32,
}

/// The least decay time the design takes (s), so a zero or negative one in a file never divides.
pub const MIN_DECAY: f32 = 0.05;

impl ReverbDesign {
    pub fn of(p: &ReverbProps) -> Self {
        let decay = p.decay_time.max(MIN_DECAY);
        let ratio = if p.decay_hf_ratio > 0.0 { p.decay_hf_ratio } else { 1.0 };
        let density = p.density.clamp(0.0, 100.0) / 100.0;
        Self {
            active: !p.is_off(),
            early_gain: millibels_to_gain(p.room + p.reflections),
            early_delay: p.reflect_delay.max(0.0),
            late_gain: millibels_to_gain(p.room + p.reverb),
            late_delay: p.reflect_delay.max(0.0) + p.reverb_delay.max(0.0),
            hf_gain: millibels_to_gain(p.room_hf.min(0)),
            hf_reference: p.hf_reference.clamp(20.0, 20000.0),
            decay,
            decay_hf: (decay * ratio).max(MIN_DECAY),
            diffusion: p.diffusion.clamp(0.0, 100.0) / 100.0 * 0.7,
            length_scale: 1.0 + (1.0 - density) * 0.5,
        }
    }

    /// The loop gain of a delay line of `seconds`, at low and at high frequencies: `10^(-3 d / T60)`.
    pub fn loop_gains(&self, seconds: f32) -> (f32, f32) {
        (
            10f32.powf(-3.0 * seconds / self.decay),
            10f32.powf(-3.0 * seconds / self.decay_hf),
        )
    }
}

/// FMOD's reverb instances the game uses (groups 1 to 3).
pub const INSTANCES: usize = 3;

/// The presets of `master_reverb.fev` by name, as FMOD's properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReverbPresets {
    by_name: HashMap<String, ReverbProps>,
}

impl ReverbPresets {
    /// The presets by their lower-case names.
    pub fn new(presets: impl IntoIterator<Item = (String, ReverbProps)>) -> Self {
        Self {
            by_name: presets.into_iter().collect(),
        }
    }

    /// What `ReverbChannelGroup_SetPreset` (0x005C23E0) sends for a name: nothing asked for an empty one (0x005C2540), so
    /// the properties stay the starting "off"; `force_generic`, compared exactly (0x005C24FD), is the generic preset's own;
    /// any other name goes to the event system's `getReverbPreset` (vtable +0x64, whose result is not tested), which
    /// leaves "off" in place for a name it does not know. Names compare without case (INFERRED: FMOD's own lookup, `EventSystem::getReverbPreset` (vtable slot 0x64 called at 0x005C26B2, the name from FMOD's header order and DAOLib AUDIO.md), is closed code).
    pub fn resolve(&self, name: &str) -> ReverbProps {
        if name.is_empty() {
            return ReverbProps::OFF;
        }
        if name == FORCE_GENERIC {
            return ReverbProps::GENERIC;
        }
        self.by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(ReverbProps::OFF)
    }
}

/// The preset name `ReverbChannelGroup_SetPreset` (0x005C23E0) builds itself (the wide string it compares with at 0x005C24FD).
pub const FORCE_GENERIC: &str = "force_generic";

/// What each group holds now, with the fade between presets (`ReverbChannelGroup_UpdateFade` 0x005C09A0): the host's side
/// of core's [`ReverbGroups`], which keeps the names and the fade's clock.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GroupProps {
    sets: [ReverbSet; 4],
    start: [ReverbProps; 4],
    target: [ReverbProps; 4],
    current: [ReverbProps; 4],
}

impl GroupProps {
    /// One frame, after `groups` has been set and its fade updated. Each set of a group's preset
    /// (`ReverbChannelGroup_SetPreset` 0x005C23E0), even of the name it holds, takes the new target (0x005C2715): one
    /// sent at once makes start and target that preset (0x005C2729), so its fade blends the preset with itself; one that
    /// fades starts from the properties the group has (0x005C275C), so a change during a fade is continuous. The
    /// properties are the blend at the fade's progress (`ReverbChannelGroup_UpdateFade` 0x005C09A0), the target when
    /// none runs. Returns the properties of groups 1 to 3.
    pub fn step(&mut self, groups: &ReverbGroups, presets: &ReverbPresets) -> [ReverbProps; INSTANCES] {
        for g in 1..4 {
            let set = groups.last_set(g);
            if set != self.sets[g] {
                self.sets[g] = set;
                self.target[g] = presets.resolve(groups.name(g));
                self.start[g] = if set.apply == Some(ReverbApply::Now) {
                    self.target[g]
                } else {
                    self.current[g]
                };
            }
            self.current[g] = match groups.fade_progress(g) {
                Some(progress) => ReverbProps::blend(&self.start[g], &self.target[g], progress),
                None => self.target[g],
            };
        }
        [self.current[1], self.current[2], self.current[3]]
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;
    use crate::audio::reverb_regions::REVERB_BLEND_S;

    // ReverbChannelGroup_SetPreset 0x005C23E0: an empty name asks for nothing (off stays), `force_generic` (exact) is built
    // in, an unknown name leaves off, a known one is the event system's.
    #[test]
    fn reverb_channel_group_set_preset_resolves_empty_generic_unknown_and_known_names() {
        let mut presets = ReverbPresets::default();
        let hall = ReverbProps {
            room: -500,
            ..ReverbProps::OFF
        };
        presets.by_name.insert("hall".into(), hall);
        assert_eq!(presets.resolve(""), ReverbProps::OFF);
        assert_eq!(presets.resolve("force_generic"), ReverbProps::GENERIC);
        assert_eq!(presets.resolve("Hall"), hall);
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
        let props = |room| ReverbProps {
            room,
            decay_time: 2.0,
            ..ReverbProps::OFF
        };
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
        let hall = ReverbProps {
            room: -1000,
            decay_time: 4.0,
            ..ReverbProps::OFF
        };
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

    // ReverbChannelGroup_UpdateFade 0x005C09A0 mid-fade (0x005C0A16..0x005C0CC6): each field is start + (target - start)
    // * (1 - remaining). A quarter of the fade run is a quarter of the way, and the integers are cut toward zero.
    #[test]
    fn update_fade_blends_each_field_at_one_less_the_fade_still_to_run() {
        let mut presets = ReverbPresets::default();
        let a = ReverbProps {
            room: 0,
            reverb: -5,
            decay_time: 1.0,
            ..ReverbProps::OFF
        };
        let b = ReverbProps {
            room: -10,
            reverb: 5,
            decay_time: 3.0,
            ..ReverbProps::OFF
        };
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
        let a = ReverbProps {
            reflect_delay: 1.0e30,
            ..ReverbProps::OFF
        };
        let b = ReverbProps {
            reflect_delay: 1.0e-30,
            ..ReverbProps::OFF
        };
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

    // Every frame of a fade, the last included, the group's current properties go to FMOD instance group - 1 (+0x11C set
    // to +0x1A0 - 1, vtable +0x5C, 0x005C0D2A..0x005C0D42); the other instances keep theirs.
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
        let own = ReverbProps {
            room: -300,
            ..ReverbProps::OFF
        };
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

    // Any gate but 0 (a time, the default -1 the caller turns into REVERB_BLEND_S, or NaN, which the FCOMP at 0x005C2709
    // finds unordered) starts from the group's current properties (0x005C275C): nothing changes until the fade steps.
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
        let hall = ReverbProps {
            room: -1000,
            decay_time: 3.0,
            ..ReverbProps::OFF
        };
        let cave = ReverbProps {
            room: -2000,
            decay_time: 5.0,
            ..ReverbProps::OFF
        };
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
}

/// The buses' sample rate.
pub const RATE: f32 = 44100.0;

pub const LINES: usize = 8;

/// The network's delay lengths in milliseconds (mutually prime sample counts, 30 to 73 ms), before density's scale.
pub const LINE_MS: [f32; LINES] = [29.7, 37.1, 41.1, 43.7, 53.3, 59.9, 67.1, 73.3];

pub const LINE_CAP: usize = 8192;

pub const INPUT_CAP: usize = 1 << 15;

/// The early reflections' taps: milliseconds after the first, and level.
pub const TAPS: [(f32, f32); 6] = [
    (0.0, 1.0),
    (3.1, 0.8),
    (7.3, 0.65),
    (11.9, 0.5),
    (17.3, 0.4),
    (23.9, 0.3),
];

pub const ALLPASS: [usize; 2] = [142, 107];

/// The samples between recomputations of the line coefficients while the length scale glides: our reverb's own design (FMOD's
/// reverb DSP is closed, so the exe holds no value to cite).
pub const REFRESH_EVERY: usize = 256;

/// The effect: the early taps and the late network, fed by the wet input.
pub struct Fdn {
    pub design: ReverbDesign,
    // smoothed
    early_gain: f32,
    late_gain: f32,
    scale: f32,
    // input chain
    input: Vec<f32>,
    pos: usize,
    shelf: f32,
    // allpass stages (input diffusion)
    allpass: [(Vec<f32>, usize); 2],
    // the network
    lines: Vec<Vec<f32>>,
    damp: [f32; LINES],
    loop_gain: [f32; LINES],
    damp_k: [f32; LINES],
    lens: [f32; LINES],
}

impl Default for Fdn {
    fn default() -> Self {
        Self::new()
    }
}

impl Fdn {
    pub fn new() -> Self {
        let mut f = Self {
            design: ReverbDesign::of(&ReverbProps::OFF),
            early_gain: 0.0,
            late_gain: 0.0,
            scale: 1.0,
            input: vec![0.0; INPUT_CAP],
            pos: 0,
            shelf: 0.0,
            allpass: [(vec![0.0; ALLPASS[0]], 0), (vec![0.0; ALLPASS[1]], 0)],
            lines: vec![vec![0.0; LINE_CAP]; LINES],
            damp: [0.0; LINES],
            loop_gain: [0.0; LINES],
            damp_k: [0.0; LINES],
            lens: [0.0; LINES],
        };
        f.set_design(ReverbDesign::of(&ReverbProps::OFF));
        f
    }

    /// Takes a new design. The coefficients follow the design (the delay lengths glide, so a change in density never
    /// clicks); an effect that turns off forgets its tail, as FMOD's does at Room -10000.
    pub fn set_design(&mut self, design: ReverbDesign) {
        if self.design.active && !design.active {
            self.clear();
        }
        self.design = design;
        self.coefficients();
    }

    fn clear(&mut self) {
        self.input.fill(0.0);
        for l in &mut self.lines {
            l.fill(0.0);
        }
        for (a, _) in &mut self.allpass {
            a.fill(0.0);
        }
        self.damp = [0.0; LINES];
        self.shelf = 0.0;
        self.early_gain = 0.0;
        self.late_gain = 0.0;
    }

    /// The per-line loop gains from the decay time and the one-pole low-pass that gives the high-frequency decay: a line
    /// of gain `g` at low and `h` at high frequencies is `g (1 - k) / (1 - k z^-1)` with `k = (g - h) / (g + h)`.
    fn coefficients(&mut self) {
        for (i, ms) in LINE_MS.iter().enumerate() {
            // Milliseconds to seconds, then to samples.
            self.lens[i] = ms * 0.001 * RATE * self.scale;
            let (g, h) = self.design.loop_gains(self.lens[i] / RATE);
            self.loop_gain[i] = g;
            self.damp_k[i] = (g - h) / (g + h);
        }
    }

    /// One frame in, one out.
    pub fn tick(&mut self, input: [f32; 2]) -> [f32; 2] {
        if !self.design.active {
            return [0.0; 2];
        }
        let d = self.design;
        // Gains and the length scale glide to the design's.
        self.early_gain += (d.early_gain - self.early_gain) * 0.002;
        self.late_gain += (d.late_gain - self.late_gain) * 0.002;
        if (self.scale - d.length_scale).abs() > 1e-6 {
            self.scale += (d.length_scale - self.scale).clamp(-1e-5, 1e-5);
            if self.pos.is_multiple_of(REFRESH_EVERY) {
                self.coefficients();
            }
        }
        // The wet input: mono, its high frequencies down by RoomHF above the reference (a shelf).
        let mono = 0.5 * (input[0] + input[1]);
        let a = 1.0 - (-2.0 * std::f32::consts::PI * d.hf_reference / RATE).exp();
        self.shelf += a * (mono - self.shelf);
        let wet = self.shelf + (mono - self.shelf) * d.hf_gain;
        self.input[self.pos % INPUT_CAP] = wet;
        let at = |delay_s: f32, pos: usize, buf: &[f32]| -> f32 {
            let n = ((delay_s * RATE) as usize).min(INPUT_CAP - 1);
            buf[(pos + INPUT_CAP - n) % INPUT_CAP]
        };
        // Early reflections: taps after the first reflection's delay, alternately to each side.
        let mut early = [0.0f32; 2];
        let norm = TAPS.iter().map(|t| t.1 * t.1).sum::<f32>().sqrt();
        for (k, (ms, g)) in TAPS.iter().enumerate() {
            early[k % 2] += g / norm * at(d.early_delay + ms * 0.001, self.pos, &self.input);
        }
        // The late input: the wet after the late delay, through the diffusion allpasses.
        let mut x = at(d.late_delay, self.pos, &self.input);
        for (buf, i) in &mut self.allpass {
            let delayed = buf[*i];
            let y = delayed - d.diffusion * x;
            buf[*i] = x + d.diffusion * y;
            *i = (*i + 1) % buf.len();
            x = y;
        }
        // The network.
        let mut y = [0.0f32; LINES];
        for (i, line) in self.lines.iter().enumerate() {
            let read = self.pos as f32 - self.lens[i];
            let n = read.floor();
            let frac = read - n;
            let n = n as isize;
            let s0 = line[n.rem_euclid(LINE_CAP as isize) as usize];
            let s1 = line[(n + 1).rem_euclid(LINE_CAP as isize) as usize];
            let v = s0 + (s1 - s0) * frac;
            let k = self.damp_k[i];
            self.damp[i] = self.loop_gain[i] * (1.0 - k) * v + k * self.damp[i];
            y[i] = self.damp[i];
        }
        let sum: f32 = y.iter().sum();
        let spread = 2.0 / LINES as f32 * sum;
        let feed = x * 0.35;
        for (i, line) in self.lines.iter_mut().enumerate() {
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            line[self.pos % LINE_CAP] = y[i] - spread + feed * sign;
        }
        let mut late = [0.0f32; 2];
        for (i, v) in y.iter().enumerate() {
            let sign = if (i / 2) % 2 == 0 { 1.0 } else { -1.0 };
            late[i % 2] += sign * v * 0.5;
        }
        self.pos = self.pos.wrapping_add(1);
        [
            early[0] * self.early_gain + late[0] * self.late_gain,
            early[1] * self.early_gain + late[1] * self.late_gain,
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hall() -> ReverbProps {
        ReverbProps {
            room: -1000,
            room_hf: -450,
            decay_time: 3.9,
            decay_hf_ratio: 0.7,
            reflections: -2300,
            reflect_delay: 0.02,
            reverb: -1400,
            reverb_delay: 0.03,
            diffusion: 100.0,
            density: 100.0,
            hf_reference: 5000.0,
            ..ReverbProps::OFF
        }
    }

    #[test]
    fn the_off_preset_is_silent_and_a_room_is_not() {
        assert!(ReverbProps::OFF.is_off() && !ReverbDesign::of(&ReverbProps::OFF).active);
        assert!(ReverbDesign::of(&hall()).active);
    }

    #[test]
    fn early_and_late_levels_are_relative_to_the_room_in_millibels() {
        let d = ReverbDesign::of(&hall());
        // -1000 - 2300 mB is -33 dB; -1000 - 1400 mB is -24 dB.
        assert!(
            (d.early_gain - 10f32.powf(-33.0 / 20.0)).abs() < 1e-6,
            "{}",
            d.early_gain
        );
        assert!((d.late_gain - 10f32.powf(-24.0 / 20.0)).abs() < 1e-6);
        assert!((d.late_delay - 0.05).abs() < 1e-6 && (d.early_delay - 0.02).abs() < 1e-6);
    }

    #[test]
    fn a_line_loses_sixty_decibels_in_the_decay_time_and_high_frequencies_decay_by_the_ratio() {
        let d = ReverbDesign::of(&hall());
        let (lo, hi) = d.loop_gains(3.9);
        assert!((lo - 1e-3).abs() < 1e-6, "{lo}");
        // A ratio under 1 makes the high band decay sooner: a smaller loop gain.
        assert!(hi < lo);
        assert_eq!(d.loop_gains(0.0).0, 1.0);
    }

    #[test]
    fn density_lengthens_the_network_and_diffusion_strengthens_the_allpass() {
        let mut p = hall();
        p.density = 0.0;
        p.diffusion = 0.0;
        let d = ReverbDesign::of(&p);
        assert_eq!((d.length_scale, d.diffusion), (1.5, 0.0));
        assert_eq!(ReverbDesign::of(&hall()).length_scale, 1.0);
        assert!((ReverbDesign::of(&hall()).diffusion - 0.7).abs() < 1e-6);
    }

    #[test]
    fn a_fade_blends_every_field_and_truncates_the_integers() {
        let b = ReverbProps::blend(&ReverbProps::OFF, &hall(), 0.5);
        assert_eq!(b.room, -5500);
        assert!((b.decay_time - 2.45).abs() < 1e-5);
        assert_eq!(ReverbProps::blend(&ReverbProps::OFF, &hall(), 1.0), hall());
        assert_eq!(ReverbProps::blend(&ReverbProps::OFF, &hall(), 0.0), ReverbProps::OFF);
    }

    #[test]
    fn a_degenerate_decay_never_divides_by_zero() {
        let mut p = hall();
        p.decay_time = 0.0;
        p.decay_hf_ratio = 0.0;
        let d = ReverbDesign::of(&p);
        assert!(d.decay >= MIN_DECAY && d.decay_hf >= MIN_DECAY);
    }

    fn room(decay: f32) -> ReverbDesign {
        ReverbDesign::of(&ReverbProps {
            room: -500,
            room_hf: -200,
            decay_time: decay,
            decay_hf_ratio: 0.8,
            reflections: -1000,
            reflect_delay: 0.01,
            reverb: -500,
            reverb_delay: 0.02,
            diffusion: 100.0,
            density: 100.0,
            hf_reference: 5000.0,
            ..ReverbProps::OFF
        })
    }

    fn impulse_energy(decay: f32, from: f32, to: f32) -> f32 {
        let mut f = Fdn::new();
        f.set_design(room(decay));
        let mut e = 0.0;
        for i in 0..(RATE * (to + 0.1)) as usize {
            let o = f.tick(if i == 0 { [1.0, 1.0] } else { [0.0; 2] });
            if i as f32 >= from * RATE && (i as f32) < to * RATE {
                e += o[0] * o[0] + o[1] * o[1];
            }
        }
        e
    }

    #[test]
    fn an_off_preset_gives_silence_and_a_room_rings_after_the_impulse() {
        let mut f = Fdn::new();
        assert!((0..2000).all(|i| f.tick(if i == 0 { [1.0; 2] } else { [0.0; 2] }) == [0.0; 2]));
        assert!(impulse_energy(2.0, 0.05, 0.5) > 1e-6);
    }

    #[test]
    fn the_tail_decays_by_about_sixty_decibels_in_the_decay_time() {
        // Energy over 0.1 s windows, 1 s apart, for a decay of 1 s: some 60 dB (a diffuse network, so a wide band).
        let a = impulse_energy(1.0, 0.15, 0.25);
        let b = impulse_energy(1.0, 1.15, 1.25);
        let db = 10.0 * (a / b.max(1e-30)).log10();
        assert!((40.0..85.0).contains(&db), "{db}");
        // A longer decay holds its tail.
        let long = impulse_energy(4.0, 1.15, 1.25);
        assert!(long > b * 10.0);
    }
}
