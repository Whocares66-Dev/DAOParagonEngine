//! The renderer's reverb channel groups (`CContentRenderer_FMOD`): presets, swaps, and fades.

use crate::reverb_regions::REVERB_BLEND_S;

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

fn start_group_fade(
    remaining: &mut [f32; REVERB_GROUPS],
    sets: &mut [ReverbSet; REVERB_GROUPS],
    group: usize,
    time: f32,
) -> ReverbApply {
    let gate = if time >= 0.0 { time } else { REVERB_BLEND_S };
    remaining[group] = 1.0;
    let apply = if gate == 0.0 {
        ReverbApply::Now
    } else {
        ReverbApply::Fade
    };
    let set = &mut sets[group];
    set.count = set.count.wrapping_add(1);
    set.apply = Some(apply);
    apply
}

fn apply_group_preset(
    names: &mut [String; REVERB_GROUPS],
    remaining: &mut [f32; REVERB_GROUPS],
    sets: &mut [ReverbSet; REVERB_GROUPS],
    group: usize,
    name: &str,
    time: f32,
) -> Option<ReverbApply> {
    if group == 0 || group >= REVERB_GROUPS {
        return None;
    }
    name.clone_into(&mut names[group]);
    Some(start_group_fade(remaining, sets, group, time))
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
    /// takes the name; a `time` not at least 0 (below 0, or NaN: the FCOM at 0x005C30F5) becomes [`REVERB_BLEND_S`];
    /// the gate is that time, and 0 sends the preset at once while any other fades to it from the properties the group
    /// has. Either way the group's fade starts (1.0 remaining, stored at 0x005C26FA before the gate is tested and
    /// cleared by neither branch), and it always runs [`REVERB_BLEND_S`]: the gate only chooses between the two. Group
    /// 0 and groups beyond are refused (0x005C30C2, 0x005C30C6). The host resolves the name to FMOD's properties
    /// (`force_generic` its own, else the event system's preset, else "off") and keeps the start and target, taking a
    /// new target at each set ([`Self::last_set`]).
    ///
    /// Left out: the null vector, null group and checked-index guards (0x005C30A6, 0x005C30E1, 0x005C30DA), the groups
    /// here being fixed arrays; the unused third argument and the 0.0 handed on (0x005C310D), read by neither function;
    /// the callee's no-event-system return (0x005C2437) and FMOD's result as the bool (0x005C2751), Paragon having no
    /// FMOD to be missing or to fail; and the callee's instance test (0x005C26EA), true of groups 1 to 3.
    pub fn set_reverb_channel_group_preset(&mut self, group: usize, name: &str, time: f32) -> Option<ReverbApply> {
        apply_group_preset(&mut self.names, &mut self.remaining, &mut self.sets, group, name, time)
    }

    /// `SetReverbPresets` (0x005C37F0): the three configured names (+0x48, 0x1C apart up to 0x54), each set on its
    /// group, 1 to 3, at once. The list is of any length: a name past its end is empty (the wstring built at 0x005C3834
    /// and assigned only below the size, 0x005C384A), and names beyond the third are ignored.
    pub fn set_reverb_presets(&mut self, names: &[String]) {
        for (i, configured) in self.configured.iter_mut().enumerate() {
            match names.get(i) {
                Some(name) => configured.clone_from(name),
                None => configured.clear(),
            }
        }
        for (i, name) in self.configured.iter().enumerate() {
            apply_group_preset(&mut self.names, &mut self.remaining, &mut self.sets, i + 1, name, 0.0);
        }
    }

    /// `CContentRenderer_FMOD::SetReverb` (0x005C35F0), the listener's preset: group 1 takes `name` (`time` as given).
    /// If group 2 or 3 held `name`, that group takes group 1's old name instead, with a fade whatever the caller passed
    /// (-1), when the old name is one of the configured three; otherwise (the old name is not configured) groups 2 and
    /// 3 take the configured names other than `name`, in order, with the caller's `time`. If no other group held
    /// `name`, nothing more. Returns whether group 1 was set.
    pub fn set_reverb(&mut self, name: &str, time: f32) -> bool {
        let Some(k) = (2..REVERB_GROUPS).find(|&g| self.names[g] == name) else {
            return apply_group_preset(&mut self.names, &mut self.remaining, &mut self.sets, 1, name, time).is_some();
        };
        if self.configured.iter().any(|c| c == &self.names[1]) {
            self.names.swap(1, k);
            start_group_fade(&mut self.remaining, &mut self.sets, 1, time);
            start_group_fade(&mut self.remaining, &mut self.sets, k, -1.0);
        } else {
            apply_group_preset(&mut self.names, &mut self.remaining, &mut self.sets, 1, name, time);
            let mut next = 2;
            for c in &self.configured {
                if c != name {
                    apply_group_preset(&mut self.names, &mut self.remaining, &mut self.sets, next, c, time);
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
    /// from; see [`super::blend`].
    pub fn update_fade(&mut self, dt: f32) -> Vec<(usize, f64)> {
        let mut sent = Vec::new();
        for (g, slot) in self.remaining.iter_mut().enumerate().skip(1) {
            // 0x005C09B0: the ordered positive gate skips NaN as well as <=0.
            if slot.is_nan() || *slot <= 0.0 {
                continue;
            }
            let remaining = (f64::from(*slot) - f64::from(dt) / f64::from(REVERB_BLEND_S)) as f32;
            // 0x005C0A10: only an ordered positive remainder blends; anything else, NaN included, ends the fade.
            *slot = if remaining > 0.0 { remaining } else { 0.0 };
            sent.push((g, 1.0 - f64::from(*slot)));
        }
        sent
    }
}
