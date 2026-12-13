//! Visual effect phase state machine (`AdvancePhase` 0x007EAC30, `StartHeldEffect` 0x0079D810,
//! `DestroyEffectIfFinished` 0x0079E3A0, `StopEffect` 0x0079E3E0).

use super::clips::{ClipLengths, TreeClips};
use super::phase::{Phase, PhaseSound};

/// How long an effect lasts once its phases run out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Lasting {
    /// A visual effect (`CCVisualEffect`): destroyed past its last phase.
    #[default]
    UntilDone,
    /// A model played while its owner lasts: a room's effect model (the room's loader adds a plain model to the scene,
    /// 0x0053A510, with no `CCVisualEffect` and no phases: DAOLib `EFFECTS.md`, "An effect a level places"), a
    /// projectile's model (prj_base's ModelName, whose launch plays its duration, 0x007E80E0), and the selection rings,
    /// the aim's mark and the paper doll's copies as Paragon places them. Past its last phase it keeps a duration, and
    /// it goes with its owner or by a stop.
    WhileOwnerLasts,
}

/// A change of phase the host is to play: the clip of the phase entered from its start, at no weight, fading in at
/// the blend rate (`PlayPhaseAnimation` 0x007E9950), the clips left behind stopped outright (`StopPhaseAnimation`
/// 0x007E99A0) but for the duration's when `fade_duration` (`FadeOutPhaseAnimation` 0x007E99D0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhaseChange {
    /// The phase entered.
    pub to: Phase,
    /// The duration's clip, left for the cessation, fades out instead of stopping.
    pub fade_duration: bool,
}

/// What a clip's end does to the effect (`DestroyEffectIfFinished` 0x0079E3A0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipEnd {
    /// The duration's clip loops: no end is raised, the phase stays.
    Loops,
    /// The next phase the tree has is entered.
    Entered(PhaseChange),
    /// Past the last phase: the effect is destroyed (`DestroyEffect` 0x0079DF10).
    Destroyed,
}

/// What a stop that is not immediate does (`StopEffect` 0x0079E3E0).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stop {
    /// Nothing changes: the effect plays out (an impact alone, or already in its cessation).
    PlaysOut,
    /// The cessation is entered.
    Entered(PhaseChange),
    /// The effect is destroyed at once (unstarted, done, or with no cessation).
    Destroyed,
}

/// An effect's phase and what decides its next: the clips its tree has, how long it lasts, and whether it was stopped.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectLife {
    phase: Phase,
    tree: TreeClips,
    lengths: ClipLengths,
    lasting: Lasting,
    stopped: bool,
}

impl EffectLife {
    /// An effect placed (`FinishPlacement` 0x0079D9F0): unless `held`, advanced from unstarted into the first phase its
    /// tree has (`AdvancePhase`, CALL 0x0079DA7B); held, unstarted until [`Self::start_held`].
    pub fn placed(tree: TreeClips, lengths: ClipLengths, held: bool) -> Self {
        let phase = if held {
            Phase::Unstarted
        } else {
            tree.first_from(Phase::Cast)
        };
        Self {
            phase,
            tree,
            lengths,
            lasting: Lasting::UntilDone,
            stopped: false,
        }
    }

    /// A model played while its owner lasts ([`Lasting::WhileOwnerLasts`]): in its duration where the tree has one,
    /// else the first phase it has.
    pub fn kept(tree: TreeClips, lengths: ClipLengths) -> Self {
        let mut life = Self::placed(tree, lengths, false);
        life.lasting = Lasting::WhileOwnerLasts;
        if tree.has(Phase::Duration) {
            life.phase = Phase::Duration;
        }
        life
    }

    /// The phase it is in.
    pub fn phase(&self) -> Phase {
        self.phase
    }

    /// Resumes a sustained effect directly in its `Duration` loop (skipping `Cast`/`Impact` onset)
    /// when re-attaching after a figure rebuild such as helmet hiding/restoring in dialogue.
    pub fn resume_duration(&mut self) {
        if self.tree.has(Phase::Duration) {
            self.phase = Phase::Duration;
        }
    }

    /// Whether it is a model played while its owner lasts ([`Lasting::WhileOwnerLasts`]).
    pub fn lasts_while_its_owner(&self) -> bool {
        self.lasting == Lasting::WhileOwnerLasts
    }

    /// Whether it was stopped and is playing its cessation out.
    pub fn is_stopping(&self) -> bool {
        self.stopped
    }

    /// The sound of the phase it is in, where that phase plays its clip (`SetPhase` 0x007EAB50 sounds only a phase
    /// whose clip the tree has, so a clipless duration is silent).
    pub fn sound(&self) -> Option<PhaseSound> {
        self.phase.sound().filter(|_| self.tree.has(self.phase))
    }

    /// `AdvancePhase` (0x007EAC30) asked from outside a clip's end: an unstarted effect enters the first phase its tree
    /// has, the cast among them; a started one the first later one it has; one in its cessation or done is done. The
    /// duration's clip, left for the cessation, fades out (0x007EACFD); the cast's and impact's stop outright.
    pub fn advance(&mut self) -> PhaseChange {
        let from = match self.phase {
            Phase::Unstarted => Phase::Cast,
            Phase::Cast => Phase::Impact,
            Phase::Impact => Phase::Duration,
            Phase::Duration => Phase::Cessation,
            Phase::Cessation | Phase::Done => Phase::Done,
        };
        let was_in_duration = self.phase == Phase::Duration;
        self.phase = self.tree.first_from(from);
        PhaseChange {
            to: self.phase,
            fade_duration: was_in_duration && self.phase == Phase::Cessation && self.tree.has(Phase::Duration),
        }
    }

    /// `VfxManager::StartHeldEffect` (0x0079D810): an unstarted effect is advanced into its first phase; a started one
    /// is left as it is (0x0079D827).
    pub fn start_held(&mut self) -> Option<PhaseChange> {
        (self.phase == Phase::Unstarted).then(|| self.advance())
    }

    /// The clip of the phase it is in has ended (`DestroyEffectIfFinished` 0x0079E3A0): a duration not stopped loops;
    /// any other phase advances, and past the last the effect is destroyed, unless it lasts while its owner does and
    /// was not stopped, when it keeps a duration.
    pub fn clip_ended(&mut self) -> ClipEnd {
        if self.phase == Phase::Duration && !self.stopped {
            return ClipEnd::Loops;
        }
        let change = self.advance();
        if change.to == Phase::Done && self.lasting == Lasting::WhileOwnerLasts && !self.stopped {
            self.phase = Phase::Duration;
            return ClipEnd::Entered(PhaseChange {
                to: Phase::Duration,
                fade_duration: false,
            });
        }
        if change.to == Phase::Done {
            ClipEnd::Destroyed
        } else {
            ClipEnd::Entered(change)
        }
    }

    /// `VfxManager::StopEffect` (0x0079E3E0) not immediate: an effect done or unstarted is destroyed (0x0079E3F2,
    /// 0x0079E3FE); an impact alone (`GetStopMode` 1, 0x0079E409) and an effect in its cessation (0x0079E40E) play out;
    /// any other stops its cast's and impact's clips, fades its duration's (0x0079E436) and enters its cessation
    /// (`SetPhase(4)` 0x0079E43F), or is destroyed where its tree has none (0x0079E446).
    pub fn stop(&mut self) -> Stop {
        if matches!(self.phase, Phase::Unstarted | Phase::Done) {
            self.phase = Phase::Done;
            return Stop::Destroyed;
        }
        if self.lengths.impact_only() || self.phase == Phase::Cessation {
            return Stop::PlaysOut;
        }
        self.stopped = true;
        let fade_duration = self.phase == Phase::Duration && self.tree.has(Phase::Duration);
        if self.tree.has(Phase::Cessation) {
            self.phase = Phase::Cessation;
            Stop::Entered(PhaseChange {
                to: Phase::Cessation,
                fade_duration,
            })
        } else {
            self.phase = Phase::Done;
            Stop::Destroyed
        }
    }
}

#[cfg(test)]
mod tests;
