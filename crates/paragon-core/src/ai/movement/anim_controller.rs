//! The movement's animation controller: what a moving creature's body plays that no command chose.
//!
//! A creature at rest plays the pause. Set moving, it plays a start clip turned toward its way, then the walk and run
//! loops, weighed by its speed and by its lean into a turn; brought to a stop, the stop clip its loop last named; asked
//! to face away where it stands, a turn clip. Which of these it is doing is its mode, held here and changed in one
//! place ([`MovementAnimController::set_mode`]); the clip a start, stop or turn plays is held inside the mode, so a
//! mode and its clip cannot disagree.
//!
//! What it holds: the mode and its clip, the combat byte (the combat movement tree in use), the stop clip a loop last
//! named, the start's lock, the phase the loops next restart at, the move flags and target speed of its last input, the
//! height of the place it was last given, the movement tree's weights, its active byte and the run's lean.
//!
//! What happens, in order, over a frame (the movement controller's update runs it, frame_update.rs):
//! 1. the combat byte is set from the creature's trees; turning it on cuts a start to the loops and a stop or a turn to
//!    the pause ([`MovementAnimController::set_combat`]);
//! 2. the clip events of the frame before reach it ([`MovementAnimController::on_anim_event`]): the clip held's Done or
//!    BlendStart ends its transition, event 25 names the stop clip, 23 and 24 lock and unlock a start, 26 sets the
//!    loops' phase;
//! 3. the movement controller's update moves the mode as the creature sets off, stops, turns or rests, each change
//!    through [`MovementAnimController::set_mode`];
//! 4. the input is pushed: last frame's target speed and height kept, this frame's flags computed and kept
//!    ([`MovementAnimController::update_flags`]);
//! 5. in the loops, the tree's weights are set toward the speed's at 4 a second
//!    ([`MovementAnimController::set_move_weights`]); in the pause, once nothing is held, the tree has faded and the
//!    controller goes inactive.
//!
//! In the exe: `MovementAnimController` (0x180 bytes, made by `MovementController::CreateAnimController` 0x00A639F0 and
//! held at the movement controller's +0x70): `SetMode` 0x00A6BC40, `Update` 0x00A6BF00, `SetCombat` 0x00A6BE40,
//! `HardStop` 0x00A6BE10, `OnAnimEvent` 0x00A6BFA0, `SetInput` 0x00A6B180, `UpdateMotionWeights` 0x00A6B7A0,
//! `DeactivateWhenFaded` 0x00A69DF0, `OnEnterStartMode` 0x00A6B710. The mode's enter routines (`OnEnterIdleMode`
//! 0x00A6B6C0, `OnEnterMotionMode` 0x00A6A830, `OnEnterStopMode` 0x00A6B760, `OnEnterTurnMode` 0x00A6B780) play clips,
//! so they are steps of the movement controller's update with the creature's animation in hand, each beside the
//! `set_mode` it follows.
//!
//! Its fields are the movement module's to read and write (the movement controller's update and its tests); the mode is
//! written only by [`MovementAnimController::set_mode`], and the app reaches the rest through the methods below.
//!
//! Below it, the values it reads and computes: the appearance's trees and speeds ([`load_appearance`]), its input and
//! move flags ([`MoveInput`], [`compute_move_flags`]), the tree's weight tweens ([`MoveTweens`]), the loops' phase
//! ([`LeafPhase`]) and whether a clip event reaches it ([`on_anim_event`]).

mod appearance;
#[cfg(test)]
mod appearance_tests;
mod events;
mod input;
#[cfg(test)]
mod input_tests;
mod weights;

pub use appearance::{AppearanceMovement, load_appearance};
pub use events::{LeafPhase, on_anim_event};
pub use input::{MoveFlags, MoveInput, anim_move_flags, compute_move_flags};
pub use weights::{MoveShare, MoveTweens, MoveWeights, WEIGHT_RATE};

use super::motion::Lean;
use super::transition::{AnimMode, EndsIn, Held, Kind, end_transition};

/// `runf`'s weight where the controller has set none: all of it, the tree's rest (the lean group's straight leaf).
pub(super) const ALL_OF_RUNF: f32 = 1.0;
/// A lean side's weight where the controller has set none.
pub(super) const NO_LEAN: f32 = 0.0;

/// The controller's mode (+0x54): the pause, the loops, or a start, stop or turn with the clip it plays (+0x5C).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode<N = ()> {
    /// 1: the pause, and nothing of the movement playing.
    #[default]
    Idle,
    /// 2: the walk and run loops, the body's playing row 0.
    Motion,
    /// 4, 8 or 0x10: a start, stop or turn clip under way, carried by its root motion.
    Transition(Held<N>),
}

impl<N> Mode<N> {
    /// Which mode this is, without its clip.
    pub fn kind(&self) -> AnimMode {
        match self {
            Self::Idle => AnimMode::Idle,
            Self::Motion => AnimMode::Motion,
            Self::Transition(held) => AnimMode::Transition(held.kind),
        }
    }
}

/// A creature's movement animation controller. `N` is the node of the host's animation graph a transition clip plays
/// on.
#[derive(Clone, Debug)]
pub struct MovementAnimController<N = ()> {
    /// The mode and its clip (+0x54, +0x5C); written by [`Self::set_mode`] alone.
    mode: Mode<N>,
    /// The host half of an idle or motion enter. A hard stop can arrive outside the body's movement update.
    enter: Option<EndsIn>,
    /// The combat byte (+0x6C, `SetCombat` 0x00A6BE40): the combat movement tree in use, where the creature has one.
    pub(super) combat: bool,
    /// The stop clip's row a clip's event 25 last named (+0x60), 0 for none.
    pub(super) stop_row: i32,
    /// The start clip is locked (+0x6E: its event 23 `MvmtLock` until its 24 `MvmtUnlock` or its Done): the movement
    /// stopping does not cut it.
    pub(super) start_locked: bool,
    /// The clip held raised its Done or BlendStart ([`Self::on_anim_event`]): the transition is over, its
    /// `EndTransition` (0x00A6BF70) owed to the movement controller's next update, which plays the mode's enter with the
    /// creature's clips. Any change of the mode forgets it.
    pub(super) ended: bool,
    /// Where the next restart of the walk and run loops takes them up (+0x64, set by a clip's event 26,
    /// `MvmtSetOffset`).
    pub(super) leaf_phase: LeafPhase,
    /// The move flags kept from the last update (+0x44, `Update` 0x00A6BF00 at 0x00A6BF59; the constructor's are 0,
    /// 0x00A69F28), which the next `UpdateMotion` compares (0x00A6BD88).
    pub(super) kept_flags: MoveFlags,
    /// The target speed the input holds (+0x138, `SetInput` 0x00A6B180 from the input's +0x58), as of the last input
    /// pushed; the constructor's is 0 (0x00A6A042).
    pub(super) target_speed: f32,
    /// The height of the position the input holds (`SetInput` moves it to the kept input, +0x88, as the next one
    /// comes), which `ComputeMoveFlags` (0x00A6A0B0) compares the next frame's with for bit 0x40. The constructor sets
    /// it 0 (0x00A69FE0), so the first input is compared with a height of 0.
    pub(super) z: f32,
    /// The movement tree's weights as the animation has them ([`MoveTweens`]: each moves toward its target at 4 a
    /// second, stepped by the tree every frame). A stop (mode 8) sets none, so they go on to their last targets through
    /// it; they are zeroed once the tree has faded in the pause (`DeactivateWhenFaded` 0x00A69DF0 -> `ZeroTreeWeights`
    /// 0x00A69CF0; also `HardStop`, `SetCombat` and the constructor). Paragon's host blends by ratio, so the exe's rise
    /// from 0 shows as the mode's own fade-in: a walk begins at its targets.
    pub(super) weights: Option<MoveTweens>,
    /// The loops the move plays and which of the tree's weights each one's share is made of ([`MoveShare`]), as the
    /// last frame left them: the host weighs them by the weights each frame, after the tree has stepped them.
    pub(super) move_shares: Vec<(N, MoveShare)>,
    /// The active byte (+0x70): set by `SetState` (0x00A69C90, at 0x00A69CAA) for any state but 0, cleared once the
    /// movement tree has faded (`DeactivateWhenFaded` 0x00A69DF0, at 0x00A69E1F); the constructor's is 0 (0x00A69F5B).
    /// It keeps a creature gone idle moving (`MovementController::IsMoving` 0x00A630E0) until its tree has faded. The
    /// tree has faded on the first frame in the pause with no clip held ([`Self::set_move_weights`]), not once the
    /// tree's own weight has blended under 1e-6 (0x00A69E04): the host keeps no weight for the tree itself.
    pub(super) active: bool,
    /// The run's lean into a turn (`LeanController`, made by `LoadAppearance` 0x00A6B2B0).
    pub(super) lean: Lean,
}

impl<N> Default for MovementAnimController<N> {
    /// The constructor (0x00A69EC0): the pause, out of combat, nothing named, locked or weighed, inactive.
    fn default() -> Self {
        Self {
            mode: Mode::Idle,
            enter: None,
            combat: false,
            stop_row: 0,
            start_locked: false,
            ended: false,
            leaf_phase: LeafPhase::default(),
            kept_flags: MoveFlags::NONE,
            target_speed: 0.0,
            z: 0.0,
            weights: None,
            move_shares: Vec::new(),
            active: false,
            lean: Lean::default(),
        }
    }
}

impl<N> MovementAnimController<N> {
    /// The mode now.
    pub fn mode(&self) -> &Mode<N> {
        &self.mode
    }

    /// `SetMode` (0x00A6BC40): dispatch the new mode's enter. Start, stop and turn come with the clip the
    /// host just began. Idle and motion ask the host for a pause or loops once, even when the change happened
    /// outside its update. A replacement transition supersedes an enter that has not played.
    pub fn set_mode(&mut self, to: Mode<N>) -> Mode<N> {
        self.ended = false;
        let old = std::mem::replace(&mut self.mode, to);
        match self.mode {
            Mode::Idle if !matches!(old, Mode::Idle) => {
                // OnEnterIdleMode (0x00A6B6C0) calls EnterIdle only from modes 2, 4, 8 and 16.
                self.lean.reset();
                self.enter = Some(EndsIn::Idle);
            }
            Mode::Idle => {}
            Mode::Motion => self.enter = Some(EndsIn::Motion),
            Mode::Transition(_) => self.enter = None,
        }
        old
    }

    /// Take the one play requested by the mode change.
    pub fn take_enter(&mut self) -> Option<EndsIn> {
        self.enter.take()
    }

    /// The start, stop or turn clip under way (+0x5C), none in the pause or the loops.
    pub fn held(&self) -> Option<&Held<N>> {
        match &self.mode {
            Mode::Transition(held) => Some(held),
            Mode::Idle | Mode::Motion => None,
        }
    }

    /// Whether a clip of `kind` is under way.
    pub fn holds(&self, kind: Kind) -> bool {
        self.held().is_some_and(|h| h.kind == kind)
    }

    /// The clip under way let go (`ClearTransition` 0x00A6A2B0 with the mode it ends in, `EndTransition` 0x00A6BF70): a
    /// start goes to the loops, a stop or a turn to the pause, and the clip is answered for the host to fade; in the
    /// pause or the loops, nothing.
    pub fn let_go(&mut self) -> Option<Held<N>> {
        let to = match end_transition(self.held()?.kind) {
            EndsIn::Motion => Mode::Motion,
            EndsIn::Idle => Mode::Idle,
        };
        let Mode::Transition(held) = self.set_mode(to) else {
            unreachable!();
        };
        Some(held)
    }

    /// The stop clip's row the last event 25 named (+0x60), 0 for none.
    pub fn stop_row(&self) -> i32 {
        self.stop_row
    }

    /// The combat byte (+0x6C).
    pub fn combat(&self) -> bool {
        self.combat
    }

    /// The active byte (+0x70).
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// The run's lean, for the loops' weights (`ComputeRunLean` 0x00A6A9A0 asks it).
    pub fn lean_mut(&mut self) -> &mut Lean {
        &mut self.lean
    }

    /// `SetCombat` (0x00A6BE40): nothing where the byte is already `combat`. Else, out of the pause, the tree's weights
    /// are zeroed (`ZeroTreeWeights` 0x00A69CF0; the next weights begin at their targets) and the byte stored. Turned
    /// on, a start under way goes to the loops and a stop or a turn to the pause (`SetMode(2)` and `SetMode(1)`, each
    /// letting the clip go): answers the clip so cut, for the movement controller to run the mode's enter. The loops'
    /// stop and the trees' swap (`StopLeafClips` 0x00A69AA0, `SwapTreesIfOutOfOrder`) are the host's, which plays the
    /// combat tree's loops from then on. The exe returns too where the appearance names no movement or no combat tree;
    /// a creature with no combat tree is never given the byte by its caller (the strafe leaves stand for that tree).
    pub fn set_combat(&mut self, combat: bool) -> Option<Held<N>> {
        if self.combat == combat {
            return None;
        }
        if !matches!(self.mode, Mode::Idle) {
            self.weights = None;
        }
        self.combat = combat;
        if combat { self.let_go() } else { None }
    }

    /// The target speed of this frame's input taken (`SetInput` 0x00A6B180: the one held kept as last frame's, +0xD8 at
    /// 0x00A6B1DB, and this frame's written, +0x138 at 0x00A6B232). Answers last frame's.
    pub fn push_target_speed(&mut self, target: f32) -> f32 {
        std::mem::replace(&mut self.target_speed, target)
    }

    /// The target speed the input holds (+0x138).
    pub fn target_speed(&self) -> f32 {
        self.target_speed
    }

    /// `Update` (0x00A6BF00) with this frame's flags: with a motion bit it runs `UpdateMotion` (0x00A6BD80), whose head
    /// forgets the stop clip named (+0x60) where the backward bit has changed since the flags it kept
    /// ([`super::transition::forgets_stop_row`]); the flags are then kept (+0x44, 0x00A6BF59) whatever it ran.
    pub fn update_flags(&mut self, flags: MoveFlags) {
        if flags.moves() && super::transition::forgets_stop_row(&flags, &self.kept_flags) {
            self.stop_row = 0;
        }
        self.kept_flags = flags;
    }

    /// `HardStop` (0x00A6BE10): the pause (`SetMode(1, 0)`: its `OnEnterIdleMode` 0x00A6B6C0 resets the lean through
    /// `EnterIdle` 0x00A6ABF0 and lets the clip go, `ClearTransition` 0x00A6A2B0; a pause already entered has reset it)
    /// and the tree's weights zeroed (`ZeroTreeWeights` 0x00A69CF0); the loops' stop (`StopLeafClips` 0x00A69AA0) is
    /// the host's. The stop row named, the start's lock, the loops' phase and the active byte are kept.
    pub fn hard_stop(&mut self) {
        if !matches!(self.mode, Mode::Idle) {
            self.set_mode(Mode::Idle);
        }
        self.weights = None;
        self.move_shares.clear();
    }
}
