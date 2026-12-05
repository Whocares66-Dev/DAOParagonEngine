//! The movement's animation controller: what a moving creature's body plays that no command chose.
//!
//! A creature at rest plays the pause. Set moving, it plays a start clip turned toward its way, then the walk and run
//! loops, weighed by its speed and by its lean into a turn; brought to a stop, the stop clip its loop last named; asked to
//! face away where it stands, a turn clip. Which of these it is doing is its mode, held here and changed in one place
//! ([`MovementAnimController::set_mode`]); the clip a start, stop or turn plays is held inside the mode, so a mode and its
//! clip cannot disagree.
//!
//! What it holds: the mode and its clip, the combat byte (the combat movement tree in use), the stop clip a loop last named,
//! the start's lock, the phase the loops next restart at, the move flags and target speed of its last input, the height
//! of the place it was last given, the movement tree's weights, its active byte and the run's lean.
//!
//! What happens, in order, over a frame (the movement controller's update runs it, frame_update.rs):
//! 1. the combat byte is set from the creature's trees; turning it on cuts a start to the loops and a stop or a turn to
//!    the pause ([`MovementAnimController::set_combat`]);
//! 2. the clip events of the frame before reach it: event 25 names the stop clip, 23 and 24 lock and unlock a start,
//!    26 sets the loops' phase;
//! 3. the movement controller's update moves the mode as the creature sets off, stops, turns or rests, each change through
//!    [`MovementAnimController::set_mode`];
//! 4. the input is pushed: last frame's target speed and height kept, this frame's flags computed and kept
//!    ([`MovementAnimController::update_flags`]);
//! 5. in the loops, the tree's weights are set toward the speed's at 4 a second ([`MovementAnimController::set_move_weights`]);
//!    in the pause, once nothing is held, the tree has faded and the controller goes inactive.
//!
//! In the exe: `MovementAnimController` (0x180 bytes, made by `MovementController::CreateAnimController` 0x00A639F0 and held
//! at the movement controller's +0x70): `SetMode` 0x00A6BC40, `Update` 0x00A6BF00, `SetCombat` 0x00A6BE40, `HardStop`
//! 0x00A6BE10, `OnAnimEvent` 0x00A6BFA0, `SetInput` 0x00A6B180, `UpdateMotionWeights` 0x00A6B7A0, `DeactivateWhenFaded`
//! 0x00A69DF0, `OnEnterStartMode` 0x00A6B710. The mode's enter routines (`OnEnterIdleMode` 0x00A6B6C0,
//! `OnEnterMotionMode` 0x00A6A830, `OnEnterStopMode` 0x00A6B760, `OnEnterTurnMode` 0x00A6B780) play clips, so they are
//! steps of the movement controller's update with the creature's animation in hand, each beside the `set_mode` it follows.
//!
//! Its fields are the movement module's to read and write (the movement controller's update and its tests); the mode is
//! written only by [`MovementAnimController::set_mode`], and the app reaches the rest through the methods below.

use super::motion::Lean;
use super::transition::{AnimMode, Held, Kind, LoopWeights, takes_set_transition};
use super::{LeafPhase, MoveFlags, MoveShare, MoveTweens, MoveWeights};

/// `runf`'s weight where the controller has set none: all of it, the tree's rest (the lean group's straight leaf).
pub(super) const ALL_OF_RUNF: f32 = 1.0;
/// A lean side's weight where the controller has set none.
pub(super) const NO_LEAN: f32 = 0.0;

/// The controller's mode (+0x54): the pause, the loops, or a start, stop or turn with the clip it plays (+0x5C).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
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
            Mode::Idle => AnimMode::Idle,
            Mode::Motion => AnimMode::Motion,
            Mode::Transition(held) => AnimMode::Transition(held.kind),
        }
    }
}

/// A creature's movement animation controller. `N` is the node of the host's animation graph a transition clip plays on.
#[derive(Clone, Debug)]
pub struct MovementAnimController<N = ()> {
    /// The mode and its clip (+0x54, +0x5C); written by [`Self::set_mode`] alone.
    mode: Mode<N>,
    /// The combat byte (+0x6C, `SetCombat` 0x00A6BE40): the combat movement tree in use, where the creature has one.
    pub(super) combat: bool,
    /// The stop clip's row a clip's event 25 last named (+0x60), 0 for none.
    pub(super) stop_row: i32,
    /// The start clip is locked (+0x6E: its event 23 `MvmtLock` until its 24 `MvmtUnlock`): the movement stopping does
    /// not cut it.
    pub(super) start_locked: bool,
    /// Where the next restart of the walk and run loops takes them up (+0x64, set by a clip's event 26, `MvmtSetOffset`).
    pub(super) leaf_phase: LeafPhase,
    /// The move flags kept from the last update (+0x44, `Update` 0x00A6BF00 at 0x00A6BF59; the constructor's are 0,
    /// 0x00A69F28), which the next `UpdateMotion` compares (0x00A6BD88).
    pub(super) kept_flags: MoveFlags,
    /// The target speed the input holds (+0x138, `SetInput` 0x00A6B180 from the input's +0x58), as of the last input pushed;
    /// the constructor's is 0 (0x00A6A042).
    pub(super) target_speed: f32,
    /// The height of the position the input holds (`SetInput` moves it to the kept input, +0x88, as the next one comes),
    /// which `ComputeMoveFlags` (0x00A6A0B0) compares the next frame's with for bit 0x40. The constructor sets it 0
    /// (0x00A69FE0), so the first input is compared with a height of 0.
    pub(super) z: f32,
    /// The movement tree's weights as the animation has them ([`MoveTweens`]: each moves toward its target at 4 a second,
    /// stepped by the tree every frame). A stop (mode 8) sets none, so they go on to their last targets through it; they
    /// are zeroed once the tree has faded in the pause (`DeactivateWhenFaded` 0x00A69DF0 -> `ZeroTreeWeights` 0x00A69CF0;
    /// also `HardStop`, `SetCombat` and the constructor). Paragon's host blends by ratio, so the exe's rise from 0 shows as
    /// the mode's own fade-in: a walk begins at its targets.
    pub(super) weights: Option<MoveTweens>,
    /// The loops the move plays and which of the tree's weights each one's share is made of ([`MoveShare`]), as the last
    /// frame left them: the host weighs them by the weights each frame, after the tree has stepped them.
    pub(super) move_shares: Vec<(N, MoveShare)>,
    /// The active byte (+0x70): set by `SetState` (0x00A69C90, at 0x00A69CAA) for any state but 0, cleared once the
    /// movement tree has faded (`DeactivateWhenFaded` 0x00A69DF0, at 0x00A69E1F); the constructor's is 0 (0x00A69F5B).
    /// It keeps a creature gone idle moving (`MovementController::IsMoving` 0x00A630E0) until its tree has faded. The tree
    /// has faded on the first frame in the pause with no clip held ([`Self::set_move_weights`]), not once the tree's own
    /// weight has blended under 1e-6 (0x00A69E04): the host keeps no weight for the tree itself.
    pub(super) active: bool,
    /// The run's lean into a turn (`LeanController`, made by `LoadAppearance` 0x00A6B2B0).
    pub(super) lean: Lean,
}

impl<N> Default for MovementAnimController<N> {
    /// The constructor (0x00A69EC0): the pause, out of combat, nothing named, locked or weighed, inactive.
    fn default() -> Self {
        Self {
            mode: Mode::Idle,
            combat: false,
            stop_row: 0,
            start_locked: false,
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

    /// `SetMode` (0x00A6BC40): the mode stored; the one left is answered, for the enter routine that follows.
    pub fn set_mode(&mut self, to: Mode<N>) -> Mode<N> {
        std::mem::replace(&mut self.mode, to)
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
    /// start goes to the loops, a stop or a turn to the pause, and the clip is answered for the host to fade; in the pause
    /// or the loops, nothing.
    pub fn let_go(&mut self) -> Option<Held<N>> {
        let Mode::Transition(held) = std::mem::take(&mut self.mode) else {
            return None;
        };
        if held.kind == Kind::Start {
            self.mode = Mode::Motion;
        }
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

    /// `SetCombat` (0x00A6BE40): nothing where the byte is already `combat`. Else, out of the pause, the tree's weights are
    /// zeroed (`ZeroTreeWeights` 0x00A69CF0; the next weights begin at their targets) and the byte stored. Turned on, a start
    /// under way goes to the loops and a stop or a turn to the pause (`SetMode(2)` and `SetMode(1)`, each letting the clip
    /// go): answers the clip so cut, for the movement controller to run the mode's enter. The loops' stop and the trees'
    /// swap (`StopLeafClips` 0x00A69AA0, `SwapTreesIfOutOfOrder`) are the host's, which plays the combat tree's loops from
    /// then on. The exe returns too where the appearance names no movement or no combat tree; a creature with no combat
    /// tree is never given the byte by its caller (the strafe leaves stand for that tree).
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

    /// `OnEnterStartMode` (0x00A6B710)'s head, whatever mode it is entered from: the loops' phase (+0x64, 0x00A6B719) and the
    /// stop clip named (+0x60, 0x00A6B71F) forgotten, before `EnterStart` (0x00A6AE30) plays the start.
    pub fn enter_start_mode(&mut self) {
        self.stop_row = 0;
        self.leaf_phase.clear();
    }

    /// The phase the loops restart at (`StartLeafClips` 0x00A69AD0 with its argument 0, as every caller passes), taken: the
    /// restart uses it once.
    pub fn restart_loops_phase(&mut self) -> f32 {
        self.leaf_phase.restart(false, 0.0, 0.0).unwrap_or(0.0)
    }

    /// `OnAnimEvent` (0x00A6BFA0) case 0x1A, a clip's event 26 (`MvmtSetOffset`): the phase the loops next restart at, from
    /// its text, whichever clip raises it.
    pub fn on_set_offset(&mut self, text: &str) {
        self.leaf_phase.set_from_text(text);
    }

    /// `OnAnimEvent` (0x00A6BFA0) case 0x19, a clip's event 25 (`MvmtSetTransition`): `named`, the row its text names (0 for
    /// none), becomes the stop clip to play next (+0x60, the store at 0x00A6C262) where [`takes_set_transition`] lets the
    /// clip raising it (`raising`, its Animations row) name it, by the mode (the loops, 2) and the tree's weights.
    pub fn on_set_transition(&mut self, raising: i32, named: i32) {
        let in_loops = matches!(self.mode, Mode::Motion);
        if takes_set_transition(raising, in_loops, self.loop_weights()) {
            self.stop_row = named;
        }
    }

    /// `OnAnimEvent` (0x00A6BFA0) cases 0x17 and 0x18, a clip's event 23 (`MvmtLock`) or 24 (`MvmtUnlock`): the start's lock
    /// (+0x6E) set (0x00A6C073) or cleared (0x00A6C0B0), only where the clip raising it is the clip under way: the event's
    /// clip name (+0x18) equal to the `AnimName` of the row held (`GetAnimName` 0x005CB720 of +0x5C). `raised_by` answers
    /// whether the raising clip is a row's own. These cases load no mode (+0x54): a stop or a turn raising one sets the
    /// byte as a start does. With no clip held none is its own.
    pub fn on_mvmt_lock(&mut self, locked: bool, raised_by: impl FnOnce(i32) -> bool) {
        if self.held().is_some_and(|held| raised_by(held.row)) {
            self.start_locked = locked;
        }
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

    /// The movement tree's weights `OnAnimEvent` (0x00A6BFA0) compares for event 25 (`AnimBase::GetWeight` 0x00A5EFA0):
    /// none with the weights zeroed. `paramRun` is the tween's; `paramWalk` the rest of it (`UpdateMotionWeights` 0x00A6B7A0
    /// sets it 1 - `paramRun` at the same rate). `paramWalkForward` and `paramWalkBackward` are the tweens' too
    /// ([`MoveTweens::set_backward`]): they cross over the quarter second after the move flags' backward bit flips.
    pub fn loop_weights(&self) -> LoopWeights {
        let Some(tweens) = self.weights else {
            return LoopWeights::default();
        };
        let run = tweens.weights().run;
        let (forward, backward) = tweens.walk_direction();
        LoopWeights {
            run,
            walk: 1.0 - run,
            forward,
            backward,
        }
    }

    /// The `SetNodeWeight`s of a frame on the movement tree's weights (`UpdateMotionWeights` 0x00A6B7A0 at
    /// [`super::WEIGHT_RATE`], [`MoveTweens::set`]): while `walking`, `paramRun` toward `run`, `runf` toward `straight` where
    /// the move is forward, the lean pair toward `lean` where it is set, each going on to the target it last had where it is
    /// not set this frame. A tree with no weights (a walk begun) stands at its targets at once, all of `runf` and no lean
    /// where they are not given ([`Self::weights`]). Not walking, none is set (a stop, mode 8), and in the pause the tree has
    /// faded: its weights are zeroed and the controller made inactive (`DeactivateWhenFaded` 0x00A69DF0 -> `ZeroTreeWeights`
    /// 0x00A69CF0, at 0x00A69E1F).
    pub fn set_move_weights(&mut self, walking: bool, run: f32, straight: Option<f32>, lean: Option<(f32, f32)>) {
        if !walking {
            if matches!(self.mode, Mode::Idle) {
                self.weights = None;
                self.active = false;
            }
            return;
        }
        // The backward bit of the flags this update acts on (+0x40, kept by `Self::update_flags` before the loops are
        // weighed).
        let backward = self.kept_flags.backward;
        match self.weights.as_mut() {
            Some(w) => {
                w.set(run, straight, lean);
                w.set_backward(backward);
            }
            None => {
                let (left, right) = lean.unwrap_or((NO_LEAN, NO_LEAN));
                self.weights = Some(MoveTweens::at_facing(
                    MoveWeights {
                        run,
                        straight: straight.unwrap_or(ALL_OF_RUNF),
                        left,
                        right,
                    },
                    backward,
                ));
            }
        }
    }

    /// The movement tree's weights now, none while zeroed.
    pub fn weights(&self) -> Option<MoveWeights> {
        self.weights.as_ref().map(MoveTweens::weights)
    }

    /// The tree's weights a frame on by `dt` (`UpdateWeights` 0x00814340), none while zeroed.
    pub fn step_weights(&mut self, dt: f32) -> Option<MoveWeights> {
        self.weights.as_mut().map(|w| w.update(dt))
    }

    /// A loop the move plays this frame and the weights its share is made of.
    pub fn add_share(&mut self, node: N, share: MoveShare) {
        self.move_shares.push((node, share));
    }

    /// The loops the last frame played, each with the weights its share is made of.
    pub fn shares(&self) -> &[(N, MoveShare)] {
        &self.move_shares
    }

    /// `HardStop` (0x00A6BE10): the pause (`SetMode(1, 0)`: its `OnEnterIdleMode` 0x00A6B6C0 resets the lean through
    /// `EnterIdle` 0x00A6ABF0 and lets the clip go, `ClearTransition` 0x00A6A2B0; a pause already entered has reset it) and
    /// the tree's weights zeroed (`ZeroTreeWeights` 0x00A69CF0); the loops' stop (`StopLeafClips` 0x00A69AA0) is the host's.
    /// The stop row named, the start's lock, the loops' phase and the active byte are kept.
    pub fn hard_stop(&mut self) {
        self.set_mode(Mode::Idle);
        self.lean.reset();
        self.weights = None;
    }
}
