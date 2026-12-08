//! Clip availability (`TreeClips`) and clip lengths / duration fitting (`ClipLengths`,
//! `GetStopMode` 0x007E9AD0, `EffectsManager::FitDurationToVisual` 0x0079FA70).

use super::phase::{CLIP_PHASES, PLAYED, Phase};
use paragon_types::DURATION_TEMPORARY;

/// The lengths in seconds of a tree's four clips as its files give them, in [`PLAYED`] order, 0 for a phase the tree
/// lacks: what `CCObject::AnimationLength` (0x00694E50, through `AnimBase::GetNodeLengthById` 0x00A5F7A0) answers of
/// the effect's object for each phase's row.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ClipLengths([f32; CLIP_PHASES]);

impl ClipLengths {
    /// The lengths in [`PLAYED`] order.
    pub const fn new(seconds: [f32; CLIP_PHASES]) -> Self {
        Self(seconds)
    }

    /// The length of a phase's clip; 0 for a phase that plays none.
    pub fn of(&self, phase: Phase) -> f32 {
        phase.clip_slot().map_or(0.0, |at| self.0[at])
    }

    /// Sets the length of a phase's clip; a phase that plays none has nothing to set.
    pub fn set(&mut self, phase: Phase, seconds: f32) {
        if let Some(at) = phase.clip_slot() {
            self.0[at] = seconds;
        }
    }

    /// A clip's length as `GetStopMode` (0x007E9AD0) reads it: whole milliseconds (`GetLengthMs` 0x00A38ED0), so a clip
    /// under a millisecond is as none, and a negative length (the exe's `MISSING_NODE_MS` for a named row no tree has)
    /// is below none (the signed tests at 0x007E9ADD and 0x007E9AED).
    fn milliseconds(&self, phase: Phase) -> i32 {
        let row = phase.animation().unwrap_or_default();
        paragon_math::time::get_node_length_by_id(row, Some(self.of(phase)), true)
    }

    /// `GetStopMode` (0x007E9AD0) answering 1: an impact of a millisecond or more and no duration of one. Such an
    /// effect plays out when stopped.
    pub fn impact_only(&self) -> bool {
        self.milliseconds(Phase::Duration) <= 0 && self.milliseconds(Phase::Impact) > 0
    }

    /// What `EffectsManager::FitDurationToVisual` (0x0079FA70, from `AgeEffect` 0x007A0B10 once the visual has begun)
    /// makes of the duration of an effect whose duration is fitted (`EffectData::keeps_its_duration`, 0x0079F380,
    /// false): an instant one with more than an impact, or a lasting one with an impact only, becomes temporary for its
    /// impact and duration clips; a temporary one ends the cessation's length early, an impact-only one no later than
    /// its clips. A clip of negative length counts as none (0x0079FAFE, 0x0079FB20, 0x0079FB4B). None: unchanged. The
    /// answer is the duration type and the duration.
    ///
    /// All of it is in whole milliseconds, as the exe's ints are: the effect's duration (+0x24) and each clip's length
    /// as `CCObject::AnimationLength` (0x00694E50) answers it, cut to a millisecond clip by clip (`GetLengthMs`) before
    /// any is added or taken off, so two clips of 1.2345 s and 0.5678 s are 1801 ms together, not 1802.
    pub fn fitted_duration(&self, duration_type: i32, duration_ms: i32) -> Option<(i32, i32)> {
        let only = self.impact_only();
        match duration_type {
            DURATION_INSTANT if only => return None,
            DURATION_INSTANT | DURATION_TEMPORARY => {}
            _ if !only => return None,
            _ => {}
        }
        let length = |phase: Phase| self.milliseconds(phase).max(0);
        let clips = length(Phase::Impact) + length(Phase::Duration);
        if duration_type != DURATION_TEMPORARY {
            return Some((DURATION_TEMPORARY, clips));
        }
        let lasting = if only { duration_ms.min(clips) } else { duration_ms };
        Some((DURATION_TEMPORARY, (lasting - length(Phase::Cessation)).max(0)))
    }
}

/// An effect's duration type for one that ends at once (`DurationType` 1).
const DURATION_INSTANT: i32 = paragon_types::DURATION_INSTANT;

/// Which phases an effect's tree has a clip for (`AnimBase::HasAnimationById`, asked by `SetPhase` 0x007EAB50).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TreeClips([bool; CLIP_PHASES]);

impl TreeClips {
    /// Whether the tree has the cast's, impact's, duration's and cessation's clip, in [`PLAYED`] order.
    pub const fn new(has: [bool; CLIP_PHASES]) -> Self {
        Self(has)
    }

    /// Whether the tree has the phase's clip.
    pub fn has(&self, phase: Phase) -> bool {
        phase.clip_slot().is_some_and(|at| self.0[at])
    }

    /// The first phase from `from` on the tree has (`AdvancePhase` 0x007EAC30 passes over the ones it lacks), else
    /// done. A tree with no clip at all goes from unstarted to done at once in the exe and is then destroyed by
    /// nothing, as no clip ends: it lives clipless until stopped, its emitters at their blueprint's values. That is
    /// held here as a duration with no clip, which plays no sound and never ends.
    pub(super) fn first_from(self, from: Phase) -> Phase {
        if from >= Phase::Done {
            return Phase::Done;
        }
        if self.0.iter().all(|has| !has) {
            return Phase::Duration;
        }
        let start = from.clip_slot().unwrap_or(0);
        for i in start..CLIP_PHASES {
            if self.0[i] {
                return PLAYED[i];
            }
        }
        Phase::Done
    }
}

#[cfg(test)]
mod tests;
