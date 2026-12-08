//! Visual effect phase identifiers, animation row mapping, and phase sound rules (`SetPhase` 0x007EAB50,
//! `PlayPhaseSound` 0x007EA220).

/// An effect's phase (+0x444). A script or a save never sees it: it decides which clip the effect's model plays, which
/// sound is heard, and when the effect goes. The exe's numbers are 0 for [`Phase::Unstarted`] to 5 for [`Phase::Done`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    /// Placed and not started (0): no clip plays and no sound is heard.
    #[default]
    Unstarted,
    /// 1: the cast's clip.
    Cast,
    /// 2: the impact's clip and sound.
    Impact,
    /// 3: the duration's clip, looping, and its sound following the effect.
    Duration,
    /// 4: the cessation's clip and sound; its end destroys the effect.
    Cessation,
    /// 5: past the last phase.
    Done,
}

/// The four phases that play a clip, in the order an effect goes through them.
pub const PLAYED: [Phase; CLIP_PHASES] = [Phase::Cast, Phase::Impact, Phase::Duration, Phase::Cessation];

/// How many phases play a clip.
pub const CLIP_PHASES: usize = 4;

impl Phase {
    /// The phase's place among the four that play a clip, where it is one: the index of its clip in a tree's
    /// [`PLAYED`] order.
    pub fn clip_slot(self) -> Option<usize> {
        match self {
            Self::Cast => Some(0),
            Self::Impact => Some(1),
            Self::Duration => Some(2),
            Self::Cessation => Some(3),
            Self::Unstarted | Self::Done => None,
        }
    }

    /// The animation row of the phase's clip (the table at 0x00B23D94).
    pub fn animation(self) -> Option<i32> {
        match self {
            Self::Cast => Some(VFXCAST),
            Self::Impact => Some(VFXIMPACT),
            Self::Duration => Some(VFXDURATION),
            Self::Cessation => Some(VFXCESSATION),
            Self::Unstarted | Self::Done => None,
        }
    }

    /// The row's sound a phase plays as it is entered (`CCVisualEffect::PlayPhaseSound` 0x007EA220): none for the cast.
    pub fn sound(self) -> Option<PhaseSound> {
        match self {
            Self::Impact => Some(PhaseSound::Impact),
            Self::Duration => Some(PhaseSound::Duration),
            Self::Cessation => Some(PhaseSound::Cessation),
            Self::Cast | Self::Unstarted | Self::Done => None,
        }
    }
}

/// The cast's animation row, vfxcast.
const VFXCAST: i32 = 0x1F4;
/// The duration's animation row, vfxduration.
const VFXDURATION: i32 = 0x1F5;
/// The impact's animation row, vfximpact.
const VFXIMPACT: i32 = 0x1F6;
/// The cessation's animation row, vfxcessation.
const VFXCESSATION: i32 = 0x1F7;

/// Which of the row's three sounds a phase plays (`PlayPhaseSound` 0x007EA220). Each is played at the effect's place
/// with the row's volume and pitch; none in the loading mode (0x007EA26F).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PhaseSound {
    /// `SoundImpact`, played once (0x007EA36C).
    Impact,
    /// `SoundDuration`: the effect's own instance (+0x458), following the effect each update (`AIUpdate` 0x007E9B80)
    /// and stopped at the next phase change and when the effect goes (0x007EA220, `ResetVisualState` 0x007E9910).
    Duration,
    /// `SoundCessation`, played once (0x007EA4D1).
    Cessation,
}

impl PhaseSound {
    /// Whether the sound is the effect's own instance that follows it and is stopped with the phase.
    pub fn follows_the_effect(self) -> bool {
        self == Self::Duration
    }
}

/// Whether `CCVisualEffect::PlayPhaseSound` (0x007EA220) goes on as `to` is set (`SetPhase` 0x007EAB50 calls it before
/// it stores the phase): it returns first for the phase the effect is in already (`from`), then in the loading mode
/// (mode 9, 0x007EA26F), both before the duration's instance is stopped, so an effect whose phase changes during a load
/// keeps its duration sounding. Going on, the duration's instance is stopped and the new phase's sound played.
pub fn plays_phase_sound(from: Option<Phase>, to: Phase, loading: bool) -> bool {
    from != Some(to) && !loading
}

#[cfg(test)]
mod tests {
    use super::*;

    // PlayPhaseSound 0x007EA220: the phase it is in already, and the loading mode (0x007EA26F), return before the
    // duration's stop; any other change stops it and sounds the new phase.
    #[test]
    fn play_phase_sound_0x007ea220_returns_in_the_loading_mode_before_the_durations_stop() {
        assert!(!plays_phase_sound(Some(Phase::Duration), Phase::Duration, false));
        assert!(!plays_phase_sound(Some(Phase::Duration), Phase::Cessation, true));
        assert!(plays_phase_sound(Some(Phase::Duration), Phase::Cessation, false));
        assert!(plays_phase_sound(None, Phase::Impact, false));
    }
}
