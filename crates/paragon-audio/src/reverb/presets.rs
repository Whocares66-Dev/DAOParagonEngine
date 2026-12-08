//! Reverb preset lookup ([`ReverbPresets`]) and per-group faded property state ([`GroupProps`]).

use std::collections::HashMap;

use crate::reverb_groups::{ReverbApply, ReverbGroups, ReverbSet};

use super::ReverbProps;

/// FMOD's reverb instances the game uses (groups 1 to 3).
pub const INSTANCES: usize = 3;

/// The preset name `ReverbChannelGroup_SetPreset` (0x005C23E0) builds itself (the wide string it compares with at
/// 0x005C24FD).
pub const FORCE_GENERIC: &str = "force_generic";

/// The presets of `master_reverb.fev` by name, as FMOD's properties.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ReverbPresets {
    pub(super) by_name: HashMap<String, ReverbProps>,
}

impl ReverbPresets {
    /// The presets by their lower-case names.
    pub fn new(presets: impl IntoIterator<Item = (String, ReverbProps)>) -> Self {
        Self {
            by_name: presets.into_iter().collect(),
        }
    }

    /// What `ReverbChannelGroup_SetPreset` (0x005C23E0) sends for a name: nothing asked for an empty one (0x005C2540),
    /// so the properties stay the starting "off"; `force_generic`, compared exactly (0x005C24FD), is the generic
    /// preset's own; any other name goes to the event system's `getReverbPreset` (vtable +0x64, whose result is not
    /// tested), which leaves "off" in place for a name it does not know. Names compare without case (INFERRED: FMOD's
    /// own lookup, `EventSystem::getReverbPreset` (vtable slot 0x64 called at 0x005C26B2, the name from FMOD's header
    /// order and DAOLib AUDIO.md), is closed code).
    pub fn resolve(&self, name: &str) -> ReverbProps {
        if name.is_empty() {
            return ReverbProps::OFF;
        }
        if name == FORCE_GENERIC {
            return ReverbProps::GENERIC;
        }
        if !name.bytes().any(|b| b.is_ascii_uppercase()) {
            return self.by_name.get(name).copied().unwrap_or(ReverbProps::OFF);
        }
        let mut stack = [0u8; 64];
        if let Some(buf) = stack.get_mut(..name.len()) {
            buf.copy_from_slice(name.as_bytes());
            buf.make_ascii_lowercase();
            if let Ok(lower) = std::str::from_utf8(buf) {
                return self.by_name.get(lower).copied().unwrap_or(ReverbProps::OFF);
            }
        }
        self.by_name
            .get(&name.to_ascii_lowercase())
            .copied()
            .unwrap_or(ReverbProps::OFF)
    }
}

/// What each group holds now, with the fade between presets (`ReverbChannelGroup_UpdateFade` 0x005C09A0): the host's
/// side of core's [`ReverbGroups`], which keeps the names and the fade's clock.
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
    /// sent at once makes start and target that preset (0x005C2729), so its fade blends the preset with itself; one
    /// that fades starts from the properties the group has (0x005C275C), so a change during a fade is continuous. The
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
