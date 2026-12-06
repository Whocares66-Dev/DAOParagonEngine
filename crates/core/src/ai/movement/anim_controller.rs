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
//!
//! Below it, the values it reads and computes: the appearance's trees and speeds ([`load_appearance`]), its input and
//! move flags ([`MoveInput`], [`compute_move_flags`]), the tree's weight tweens ([`MoveTweens`]), the loops' phase
//! ([`LeafPhase`]) and whether a clip event reaches it ([`on_anim_event`]).

use super::Motion;
use super::motion::Lean;
use super::transition::{AnimMode, Held, Kind, LoopWeights, takes_set_transition};
use crate::animation::clip_set::WeightTween;
use crate::math::Vec3;
use crate::tables::apr_base;
use crate::world::World;
use crate::world::game::Data;
use std::cmp::Ordering;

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

/// What a female's tree is named past its stem where the install has it (the wide strings at 0x00B0F400, `_fem.anb`, and
/// 0x00B59AD4, `_fem`).
const FEMALE_TREE_SUFFIX: &str = "_fem";
/// A blend tree's extension, the four characters `LoadAppearance` cuts off each name (`resize(length - 4)`, 0x00A6B3D7 and
/// 0x00A6B3EC).
const TREE_EXTENSION: &str = ".anb";
/// The gender whose trees are the `_fem` ones (`CMP byte ptr [ESP + 0x60], 0x2` at 0x00A6B403).
const FEMALE: i32 = 2;

/// The value `LoadAppearance` gives each of the seven speeds before it reads them (`FLD1` at 0x00A6B4C6, copied to
/// +0x20..+0x38 by the `MOVSD.REP` at 0x00A6B4FB), which a cell the table lacks leaves: the game speeds' own (their
/// other reader, `GetSpeed` 0x00A63120, keeps [`GET_SPEED_PRESET`](super::GET_SPEED_PRESET)), as apr_base's
/// `game_walk_speed` says.
const LOADED_SPEED_PRESET: f32 = 1.0;

/// What `MovementAnimController::LoadAppearance` (0x00A6B2B0) keeps of an appearance's apr_base row: its two movement trees
/// and its seven speeds.
#[derive(Clone, Debug, PartialEq)]
pub struct AppearanceMovement {
    /// The exploring movement tree (+0x140): the `MovementTree` cell less its extension, with `_fem` for a female whose
    /// install has that tree. Empty where the row has none.
    pub movement_tree: String,
    /// The combat movement tree (+0x15C), the `CombatMoveTree` cell the same way: the one `SetCombat` (0x00A6BE40) swaps in
    /// and the strafe leaves are of.
    pub combat_move_tree: String,
    /// The speed the walk cycle covers at its own rate (+0x20, `Anim_WalkSpeed`; `ComputePlayRate` 0x00A6AA70 out of combat,
    /// 0x00A6AAA2).
    pub anim_walk_speed: f32,
    /// The speed the run cycle covers (+0x24, `Anim_RunSpeed`; 0x00A6AAA9).
    pub anim_run_speed: f32,
    /// The speed the strafe leaves cover (+0x28, `Anim_CbtStrFSpeed`; `ComputePlayRate` in combat with the strafe byte
    /// +0x6F set, 0x00A6AA7F).
    pub anim_strafe_speed: f32,
    /// The speed the combat move covers (+0x2C, `Anim_CbtSpeed`; in combat with the strafe byte clear, 0x00A6AA84).
    pub anim_combat_speed: f32,
    /// The walk speed (+0x30, `Game_WalkSpeed`).
    pub walk_speed: f32,
    /// The run speed (+0x34, `Game_RunSpeed`; [`is_run_speed`](super::is_run_speed)).
    pub run_speed: f32,
    /// The combat speed (+0x38, `Game_CbtSpeed`).
    pub combat_speed: f32,
}

impl AppearanceMovement {
    /// The combat movement tree's file (the name with the extension `LoadAppearance` cut off), none where the row has no
    /// such tree.
    pub fn combat_move_tree_file(&self) -> Option<String> {
        (!self.combat_move_tree.is_empty()).then(|| format!("{}{TREE_EXTENSION}", self.combat_move_tree))
    }
}

/// `MovementAnimController::LoadAppearance` (0x00A6B2B0): the movement trees and speeds of the apr_base row `appearance`
/// for a creature of `gender`, through apr_base's declarations.
/// - The trees: `MovementTree` into +0x140, then, only where that was found, `CombatMoveTree` into +0x15C (0x00A6B3A3 skips
///   the second read). Each name that is not empty loses its last four characters, the extension (0x00A6B3D7, 0x00A6B3EC),
///   whether or not both were found. Where both were found and the gender is 2, each takes `_fem` where the install has
///   `<name>_fem.anb` (`ECResMan::ResMan::HasResource` 0x004C5E40, `has_resource`), one tree apart from the other.
/// - The speeds: all seven start at 1 (`FLD1` at 0x00A6B4C6, copied to +0x20..+0x38 by the `MOVSD.REP` at 0x00A6B4FB) and
///   each is then read from its column (`CRules::GetFloat` 0x00A2CC80); a cell the table lacks leaves the 1. Nothing is
///   tested of the value read: a zero or a negative cell is kept.
///
/// Left to the caller, or not Paragon's:
/// - The head's test (0x00A6B2DE): the row already loaded does nothing. This reads the same row to the same answer, so a
///   caller that loads again loses nothing but the combat byte's clear (+0x6C, 0x00A6B502), which Paragon's figure starts
///   with (its exploring stance).
/// - The lean and incline controllers (+0x14, +0x18) deleted and, where the row is in the table (`CRules::FindRow`
///   0x00A2CD40), made anew (`LeanController` 0x00A6DE80, `InclineController` 0x00A6DD60): the walker's lean is the
///   controller's own field, reset where a figure is built again.
/// - The movement tree's own weight sent to 0 at 4 a second (slot +0x88 of the model's animation at +0x10, with the current
///   tree's name +0x178; `ActivateTree` 0x00A69CC0 is the same slot with weight 1): Paragon keeps no weight of the tree
///   itself, only its leaves' (`movement_controller::MovementController::weights`).
/// - A row loaded over another whose tree column is not found keeps the earlier row's name, cut by four characters again:
///   here a column not found is an empty name, the first load's.
pub fn load_appearance(
    tables: &dyn Data,
    appearance: i32,
    gender: i32,
    has_resource: &dyn Fn(&str) -> bool,
) -> AppearanceMovement {
    let movement = apr_base::movement_tree(tables, appearance);
    let combat = movement
        .as_ref()
        .and_then(|_| apr_base::combat_move_tree(tables, appearance));
    let both = combat.is_some();
    let named = |cell: Option<String>| {
        let cell = cell.unwrap_or_default();
        let kept = cell.chars().count().saturating_sub(TREE_EXTENSION.len());
        let mut name: String = cell.chars().take(kept).collect();
        if both && gender == FEMALE && has_resource(&format!("{name}{FEMALE_TREE_SUFFIX}{TREE_EXTENSION}")) {
            name.push_str(FEMALE_TREE_SUFFIX);
        }
        name
    };
    let game_speed = |speed: Option<f32>| speed.unwrap_or(LOADED_SPEED_PRESET);
    AppearanceMovement {
        movement_tree: named(movement),
        combat_move_tree: named(combat),
        anim_walk_speed: apr_base::anim_walk_speed(tables, appearance),
        anim_run_speed: apr_base::anim_run_speed(tables, appearance),
        anim_strafe_speed: apr_base::anim_cbt_str_f_speed(tables, appearance),
        anim_combat_speed: apr_base::anim_cbt_speed(tables, appearance),
        walk_speed: game_speed(apr_base::game_walk_speed(tables, appearance)),
        run_speed: game_speed(apr_base::game_run_speed(tables, appearance)),
        combat_speed: game_speed(apr_base::game_cbt_speed(tables, appearance)),
    }
}

/// How fast a movement tree node's weight goes to the one set, per second (`MovementAnimController` +0x50, 4.0 at 0x00ADEF1C once
/// any mode has been entered: the `blend` of every `SetNodeWeight(name, weight, blend, 0)` of `UpdateMotionWeights` 0x00A6B7A0 and
/// `SetRunLeanWeights` 0x00A69BD0). The tree's tween (`ModelAnimationTree` 0x00815130, DAOLib dev/ANIMATION.md, "The weight tween")
/// is linear from the value now to the target at `blend / |target - value|` a second, begun afresh by each call; and the movement
/// controller calls it each frame, so a weight moves toward its target by at most 4 a second.
pub const WEIGHT_RATE: f32 = 4.0;

/// The movement tree's four weights the controller sets (`UpdateMotionWeights`): the run's share of the walk and run cycles
/// (`paramRun`; `paramWalk` is the rest), and the lean group's `runf` (`straight`), `runleanl` and `runleanr`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveWeights {
    pub run: f32,
    pub straight: f32,
    pub left: f32,
    pub right: f32,
}

/// The movement tree's four weights as the tree holds them: each its entry's `WeightTween`, which the controller sets
/// (`SetNodeWeight(name, weight, `[`WEIGHT_RATE`]`, 0)` of `UpdateMotionWeights` 0x00A6B7A0 and `SetRunLeanWeights`
/// 0x00A69BD0: `ModelAnimationTree::SetWeight` 0x00813740, `SetLinear` 0x00815130) and the tree steps once a frame by its
/// owner's frame delta (`UpdateWeights` 0x00814340, [`crate::rendering::scene_object::frame_delta`]), whether or not the controller ran.
/// A weight the controller does not set in a frame (`runf` on a move not forward, the lean in combat) goes on to the target
/// it was last given.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveTweens {
    run: WeightTween,
    straight: WeightTween,
    left: WeightTween,
    right: WeightTween,
    /// `paramWalkForward` and `paramWalkBackward`, which the controller sets 1 and 0 by the move flags' backward bit
    /// ([`Self::set_backward`]).
    forward: WeightTween,
    backward: WeightTween,
}

impl MoveTweens {
    /// The weights standing at `w`, going nowhere (`SetImmediate` 0x00815100 of each).
    pub fn at(w: MoveWeights) -> Self {
        Self {
            run: WeightTween::at(w.run),
            straight: WeightTween::at(w.straight),
            left: WeightTween::at(w.left),
            right: WeightTween::at(w.right),
            forward: WeightTween::at(1.0),
            backward: WeightTween::at(0.0),
        }
    }

    /// [`Self::at`] for a move that is backward or not: the forward and backward walks' weights standing at their
    /// targets too.
    pub fn at_facing(w: MoveWeights, backward: bool) -> Self {
        let (forward_weight, backward_weight) = walk_direction_targets(backward);
        Self {
            forward: WeightTween::at(forward_weight),
            backward: WeightTween::at(backward_weight),
            ..Self::at(w)
        }
    }

    /// The controller's `SetWeight`s of `paramWalkBackward` and `paramWalkForward` at [`WEIGHT_RATE`], by the move flags'
    /// backward bit (`UpdateMotionWeights` 0x00A6B7A0: the flags read at 0x00A6B933, the bit tested at 0x00A6B948;
    /// `UpdateStrafeWeights` 0x00A6B9B0 by `IsBackward`): 1 and 0 for a backward move, 0 and 1 for any other, each a
    /// fade begun afresh from the weight it has, so the two cross over a quarter second after the bit flips.
    pub fn set_backward(&mut self, backward: bool) {
        let (forward_weight, backward_weight) = walk_direction_targets(backward);
        self.forward.set_weight(forward_weight, WEIGHT_RATE);
        self.backward.set_weight(backward_weight, WEIGHT_RATE);
    }

    /// `paramWalkForward` and `paramWalkBackward` as the tree has them now.
    pub fn walk_direction(&self) -> (f32, f32) {
        (self.forward.weight(), self.backward.weight())
    }

    /// The controller's `SetNodeWeight`s of a frame at [`WEIGHT_RATE`]: `paramRun` always, `runf` where the move is forward
    /// (`straight`) and the lean pair where the lean is set (`lean`); each fade begun afresh from the weight it has.
    pub fn set(&mut self, run: f32, straight: Option<f32>, lean: Option<(f32, f32)>) {
        self.run.set_weight(run, WEIGHT_RATE);
        if let Some(straight) = straight {
            self.straight.set_weight(straight, WEIGHT_RATE);
        }
        if let Some((left, right)) = lean {
            self.left.set_weight(left, WEIGHT_RATE);
            self.right.set_weight(right, WEIGHT_RATE);
        }
    }

    /// `UpdateWeights` (0x00814340): each tween a frame on by `dt`, the owner's frame delta (`WeightTween::Update` 0x008151F0
    /// at 0x008143A7).
    pub fn update(&mut self, dt: f32) -> MoveWeights {
        self.run.update(dt);
        self.straight.update(dt);
        self.left.update(dt);
        self.right.update(dt);
        self.forward.update(dt);
        self.backward.update(dt);
        self.weights()
    }

    /// The weights the tweens have now.
    pub fn weights(&self) -> MoveWeights {
        MoveWeights {
            run: self.run.weight(),
            straight: self.straight.weight(),
            left: self.left.weight(),
            right: self.right.weight(),
        }
    }
}

/// The targets of (`paramWalkForward`, `paramWalkBackward`) for a move that is backward or not ([`MoveTweens::set_backward`]).
fn walk_direction_targets(backward: bool) -> (f32, f32) {
    if backward { (0.0, 1.0) } else { (1.0, 0.0) }
}

/// Which of the movement tree's weights a cycle's share is made of, as the app weighs the cycles against one another (its
/// blend is by ratio; the exe's tree multiplies down its groups): the walk the rest of the run's (or all, where walk and run
/// are not blended), the run the run's, each times `runf`; a lean side its weight times the run's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveShare {
    Walk { blended: bool },
    Run,
    LeanLeft,
    LeanRight,
}

impl MoveShare {
    /// The share these weights give.
    pub fn of(self, w: MoveWeights) -> f32 {
        match self {
            MoveShare::Walk { blended } => (if blended { 1.0 - w.run } else { 1.0 }) * w.straight,
            MoveShare::Run => w.run * w.straight,
            MoveShare::LeanLeft => w.left * w.run,
            MoveShare::LeanRight => w.right * w.run,
        }
    }
}

/// What the anim controller's input holds when it reads its flags (`MovementAnimController::SetInput` 0x00A6B180, filled by
/// `MovementController::PushAnimInput` 0x00A63520): this frame's and the last frame's position heights (+0xE8 and +0x88, the
/// z of the input's position and of the input `SetInput` kept), the move direction (+0xF0, the controller's +0x80), the
/// desired facing (+0x100, +0x90), the creature's facing (+0x110, +0xA0), the speed (+0x134, the controller's speed times its
/// slope factor) and whether the combat strafe reads it (+0x6F: the anim controller's +0x6C with the controller's move
/// target, +0xF8).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    pub move_direction: Vec3,
    pub desired_facing: Vec3,
    pub facing: Vec3,
    pub speed: f32,
    pub z: f32,
    pub previous_z: f32,
    pub strafing: bool,
}

/// How far the input's height must move between two frames for bit 0x40 (the float at 0x00B59AB8, compared at 0x00A6A287).
const HEIGHT_CHANGE: f32 = 1e-6;

/// The anim controller's flags (`MovementAnimController::ComputeMoveFlags` 0x00A6A0B0, its +0x40 for `Update` 0x00A6BF00,
/// which moves on bits 1, 2, 0x10 and 0x20) and the strafe's weight it leaves at +0x4C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveFlags {
    /// Bit 1: moving forward. Without the strafe the move direction against the desired facing is above 0; with it the angle
    /// between the move direction and the facing is under 89 degrees.
    pub forward: bool,
    /// Bit 2: moving backward. Without the strafe that dot is not above 0 (`walkb` and `pausewalkb`, row 86, which Paragon
    /// has no tree node for); with it the angle is over 91 degrees.
    pub backward: bool,
    /// Bit 4: the desired facing is not the facing (their dot under 1.0) and lies counter-clockwise of it (the z of
    /// facing x desired above 0).
    pub turn_left: bool,
    /// Bit 8: the desired facing is not the facing and that z is not above 0.
    pub turn_right: bool,
    /// Bit 0x10: strafing between 1 and 179 degrees with the z of move direction x facing under 0.
    pub strafe_left: bool,
    /// Bit 0x20: the same with that z not under 0.
    pub strafe_right: bool,
    /// Bit 0x40: moving without the strafe, the input's height moved more than [`HEIGHT_CHANGE`] since the last input.
    pub height_changed: bool,
    /// +0x4C: the strafe's forward or backward leaf weight (`s`, [`crate::ai::strafe::strafe`]); 1 unless the strafe set it.
    pub strafe_weight: f32,
}

impl MoveFlags {
    /// No bit: `Update`'s flags in the controller's states 0 and 3 (0x00A6BF22), and the constructor's +0x40 and +0x44
    /// (0x00A69F22, 0x00A69F28). The strafe's weight is kept apart (+0x4C) and is not part of the flags; it is
    /// `ComputeMoveFlags`'s 1 here.
    pub const NONE: MoveFlags = MoveFlags {
        forward: false,
        backward: false,
        turn_left: false,
        turn_right: false,
        strafe_left: false,
        strafe_right: false,
        height_changed: false,
        strafe_weight: 1.0,
    };

    /// Either turn bit (4 or 8): the run's lean is asked only while one is set, and its controller reset while none is
    /// (0x00A6B7A0, 0x00A69BD0).
    pub fn turning(&self) -> bool {
        self.turn_left || self.turn_right
    }

    /// Any of bits 1, 2, 0x10 and 0x20 (`Update` 0x00A6BF00 tests the flags against 0x33 at 0x00A6BF29): with one the
    /// anim controller runs `UpdateMotion` (0x00A6BD80), with none `UpdateNoMotion` (0x00A6BCC0). The turn bits and the
    /// height bit alone are no motion.
    pub fn moves(&self) -> bool {
        self.forward || self.backward || self.strafe_left || self.strafe_right
    }

    /// The strafe's reading as `UpdateStrafeWeights` (0x00A6B9B0, [`crate::ai::strafe::weights`]) takes it.
    pub fn strafe(&self) -> crate::ai::strafe::Strafe {
        crate::ai::strafe::Strafe {
            forward: self.forward,
            backward: self.backward,
            s: self.strafe_weight,
            left: self.strafe_left,
            right: self.strafe_right,
        }
    }
}

/// `MovementAnimController::ComputeMoveFlags` (0x00A6A0B0):
/// - The turn bits whatever the speed: where the dot of the facing and the desired facing (y, x, then z) is under 1.0, bit 4
///   for a z of facing x desired above 0, else bit 8 (0x00A6A0BD..0x00A6A127). The strafe's weight is set to 1 (0x00A6A12E).
/// - Nothing more unless the speed is above 0 (0x00A6A131, so not for a NaN).
/// - Without the strafe: bit 1 where the move direction's dot with the desired facing is above 0, else bit 2; and bit 0x40
///   where the height moved (0x00A6A22A..0x00A6A294).
/// - With it: the angle between the move direction and the facing (`Vector3::AngleBetween` 0x004D4C90) and the z of their
///   cross product (`Vector3::Cross` 0x00451AF0) read by [`crate::ai::strafe::strafe`] (0x00A6A14C..0x00A6A21C).
pub fn compute_move_flags(input: &MoveInput) -> MoveFlags {
    let mut flags = MoveFlags {
        forward: false,
        backward: false,
        turn_left: false,
        turn_right: false,
        strafe_left: false,
        strafe_right: false,
        height_changed: false,
        strafe_weight: 1.0,
    };
    if input.facing.dot(input.desired_facing) < 1.0 {
        let Vec3 { x: _, y: _, z: turn_z } = input.facing.cross(input.desired_facing);
        if turn_z > 0.0 {
            flags.turn_left = true;
        } else {
            flags.turn_right = true;
        }
    }
    if input.speed.partial_cmp(&0.0) != Some(Ordering::Greater) {
        return flags;
    }
    if input.strafing {
        let angle = input.move_direction.angle_between(input.facing);
        let Vec3 { x: _, y: _, z: side_z } = input.move_direction.cross(input.facing);
        let st = crate::ai::strafe::strafe(angle, side_z);
        flags.forward = st.forward;
        flags.backward = st.backward;
        flags.strafe_weight = st.s;
        flags.strafe_left = st.left;
        flags.strafe_right = st.right;
    } else {
        if 0.0 < input.move_direction.dot(input.desired_facing) {
            flags.forward = true;
        } else {
            flags.backward = true;
        }
        flags.height_changed = (input.previous_z - input.z).abs() > HEIGHT_CHANGE;
    }
    flags
}

/// The flags `MovementAnimController::Update` (0x00A6BF00) acts on: none while the controller stands or stops (the anim
/// controller's +0x13C, the state `MovementController::SetState` 0x00A63800 tells it through
/// `MovementAnimController::SetState` 0x00A69C90, is 0 or 3: 0x00A6BF09..0x00A6BF22), else [`compute_move_flags`]'s. The
/// same flags are kept at +0x44 at the end of the update (0x00A6BF59) for the next frame's compare.
pub fn anim_move_flags(motion: Motion, input: &MoveInput) -> MoveFlags {
    match motion {
        Motion::Idle | Motion::Stopping => MoveFlags::NONE,
        Motion::Moving | Motion::Turning => compute_move_flags(input),
    }
}

/// `MovementController::OnAnimEvent` (0x00A631F0), reached from `CCCreature::ForwardAnimationEventToMovementController`
/// (0x006A05B0): whether a clip event of the creature reaches its anim controller (`MovementAnimController::OnAnimEvent`
/// 0x00A6BFA0, the JMP at 0x00A631FA). Only while the byte +0x74 is set (`CMP byte ptr [ECX+0x74]` / `JZ` at 0x00A631F2): the one
/// `CCCreature::SetVisible` (0x006AA890) stores at 0x006AA8E2 ([`crate::world::objects::scene::controller_drawn`]), as the walk's
/// `SetDesiredFacing` reads it. A creature not drawn, or gone, drops the event: a hidden one from the hide itself, its fade
/// still running. `XOR AL, AL` (0x00A631F0) only makes the zero the byte is compared with: the function returns nothing.
pub fn on_anim_event(world: &World, creature: u32) -> bool {
    crate::world::objects::scene::controller_drawn(world, creature)
}

/// Where the walk and run loops next restart: a clip's event 26 (`MvmtSetOffset`) leaves a frame's phase (`OnAnimEvent`
/// 0x00A6BFA0 case 0x1A: the text's integer over 30, in seconds, replacing any before it), and `StartLeafClips` (0x00A69AD0)
/// restarts the loops at it and forgets it. The run's start clips name where their cycle picks up. The value is in seconds
/// (the tree's `ForwardClipGroup40` 0x00A5F010 starts the loops that far into the clip; `StartLeafClips`' argument is 0 at every
/// site read, so the phase is all there is), and the mode-4 enter (0x00A6B710, [`LeafPhase::clear`]) zeroes it first. Only
/// three vanilla clips carry the event (mh_m.mov_p_l180_rf "34", mov_p_l90_rf "21", mov_p_r90_rf "4"); it does not shift the
/// clip that carries it, only the loops at the next mode-2 enter.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LeafPhase(f32);

impl LeafPhase {
    /// Event 26's text (`ForScript_StringToInt`: no number is 0).
    pub fn set_from_text(&mut self, text: &str) {
        let frames = crate::scripting::strings::wcstol(text);
        self.0 = (frames as f64 / 30.0) as f32;
    }

    /// The mode-4 enter (0x00A6B710) sets the phase to 0.0 before the start clip plays.
    pub fn clear(&mut self) {
        self.0 = 0.0;
    }

    /// `StartLeafClips`: with the loops armed (running) and the `Motion` weight at 0.01 or more they stay as they are (None);
    /// otherwise they restart `arg` plus the phase in, which is cleared.
    pub fn restart(&mut self, armed: bool, motion_weight: f32, arg: f32) -> Option<f32> {
        if armed && motion_weight >= 0.01 {
            return None;
        }
        Some(arg + std::mem::take(&mut self.0))
    }
}

#[cfg(test)]
mod appearance_tests {
    use super::*;
    use crate::ai::movement::is_run_speed;
    use crate::tables::column_hash;

    /// apr_base's `MovementTree` column, as `LoadAppearance` gives its hash to `CRules::GetString` (`PUSH` at 0x00A6B394).
    const MOVEMENT_TREE_COLUMN: u32 = 0xEB48_D02A;
    /// apr_base's `CombatMoveTree` column (`PUSH` at 0x00A6B3B0).
    const COMBAT_MOVE_TREE_COLUMN: u32 = 0x75F4_92EC;
    /// apr_base's `Anim_WalkSpeed` column, read into +0x20 (`PUSH` at 0x00A6B533).
    const ANIM_WALK_SPEED_COLUMN: u32 = 0xCD9C_C343;
    /// apr_base's `Anim_RunSpeed` column, read into +0x24 (`PUSH` at 0x00A6B554).
    const ANIM_RUN_SPEED_COLUMN: u32 = 0xBD6D_4446;
    /// apr_base's `Anim_CbtStrFSpeed` column, read into +0x28 (`PUSH` at 0x00A6B4F6).
    const ANIM_STRAFE_SPEED_COLUMN: u32 = 0x7FB8_C4E9;
    /// apr_base's `Anim_CbtSpeed` column, read into +0x2C (`PUSH` at 0x00A6B521).
    const ANIM_COMBAT_SPEED_COLUMN: u32 = 0x1072_7878;
    /// apr_base's `Game_WalkSpeed` column, read into +0x30 (`PUSH` at 0x00A6B56F; `GetSpeed` 0x00A63120 takes the same hash for
    /// a walk, 0x00A63158).
    const GAME_WALK_SPEED_COLUMN: u32 = 0x958F_23C8;
    /// apr_base's `Game_RunSpeed` column, read into +0x34 (`PUSH` at 0x00A6B584; `GetSpeed`'s for a run, 0x00A6315F).
    const GAME_RUN_SPEED_COLUMN: u32 = 0xA0DC_D78C;
    /// apr_base's `Game_CbtSpeed` column, read into +0x38 (`PUSH` at 0x00A6B5A5; `GetSpeed`'s in combat with no move target,
    /// 0x00A6314C).
    const GAME_COMBAT_SPEED_COLUMN: u32 = 0x0DC3_EBB2;

    /// The appearance row the `load_appearance` tests read.
    const ROW: i32 = 7;

    /// An apr_base whose row [`ROW`] has the cells given, found by their columns' hashes as the exe asks; every string
    /// lookup's hash is written down.
    #[derive(Default)]
    struct AppearanceRow {
        strings: Vec<(u32, &'static str)>,
        floats: Vec<(u32, f32)>,
        asked: std::cell::RefCell<Vec<u32>>,
    }

    impl crate::world::game::Data for AppearanceRow {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            self.m2da_float_hashed(table, column_hash(column) as i32, row)
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            self.m2da_string_hashed(table, column_hash(column) as i32, row)
        }
        fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
            (table == apr_base::ID && row == ROW)
                .then(|| self.floats.iter().find(|c| c.0 == column_hash as u32).map(|c| c.1))
                .flatten()
        }
        fn m2da_string_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<String> {
            self.asked.borrow_mut().push(column_hash as u32);
            (table == apr_base::ID && row == ROW)
                .then(|| {
                    self.strings
                        .iter()
                        .find(|c| c.0 == column_hash as u32)
                        .map(|c| c.1.to_owned())
                })
                .flatten()
        }
    }

    /// A row with both trees: `mh.anb` to move and `cmh.anb` to move in combat.
    fn two_trees() -> AppearanceRow {
        AppearanceRow {
            strings: vec![(MOVEMENT_TREE_COLUMN, "mh.anb"), (COMBAT_MOVE_TREE_COLUMN, "cmh.anb")],
            ..Default::default()
        }
    }

    /// 0x00A6B4C6..0x00A6B4FB: the seven speeds are 1 before any is read, and `GetFloat` leaves a cell not found alone.
    #[test]
    fn load_appearance_0x00a6b2b0_a_speed_whose_cell_is_missing_is_1() {
        let loaded = load_appearance(&AppearanceRow::default(), ROW, 1, &|_| false);
        assert_eq!(
            [
                loaded.anim_walk_speed,
                loaded.anim_run_speed,
                loaded.anim_strafe_speed,
                loaded.anim_combat_speed,
                loaded.walk_speed,
                loaded.run_speed,
                loaded.combat_speed,
            ],
            [1.0; 7]
        );
        // Another row's cells are not this row's.
        let other = AppearanceRow {
            floats: vec![(GAME_WALK_SPEED_COLUMN, 3.0)],
            ..Default::default()
        };
        assert_eq!(load_appearance(&other, ROW + 1, 1, &|_| false).walk_speed, 1.0);
    }

    /// 0x00A6B4F6..0x00A6B5AD: each field from its own column, +0x28 0x7FB8C4E9, +0x2C 0x10727878, +0x20 0xCD9CC343, +0x24
    /// 0xBD6D4446, +0x30 0x958F23C8, +0x34 0xA0DCD78C, +0x38 0x0DC3EBB2; the hashes are those of apr_base's column names.
    #[test]
    fn load_appearance_0x00a6b2b0_reads_each_speed_from_its_own_column() {
        let row = AppearanceRow {
            floats: vec![
                (0xCD9C_C343, 2.0),
                (0xBD6D_4446, 3.0),
                (0x7FB8_C4E9, 4.0),
                (0x1072_7878, 5.0),
                (0x958F_23C8, 6.0),
                (0xA0DC_D78C, 7.0),
                (0x0DC3_EBB2, 8.0),
            ],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 1, &|_| false);
        assert_eq!(loaded.anim_walk_speed, 2.0);
        assert_eq!(loaded.anim_run_speed, 3.0);
        assert_eq!(loaded.anim_strafe_speed, 4.0);
        assert_eq!(loaded.anim_combat_speed, 5.0);
        assert_eq!(loaded.walk_speed, 6.0);
        assert_eq!(loaded.run_speed, 7.0);
        assert_eq!(loaded.combat_speed, 8.0);
        for (name, hash) in [
            ("Anim_WalkSpeed", ANIM_WALK_SPEED_COLUMN),
            ("Anim_RunSpeed", ANIM_RUN_SPEED_COLUMN),
            ("Anim_CbtStrFSpeed", ANIM_STRAFE_SPEED_COLUMN),
            ("Anim_CbtSpeed", ANIM_COMBAT_SPEED_COLUMN),
            ("Game_WalkSpeed", GAME_WALK_SPEED_COLUMN),
            ("Game_RunSpeed", GAME_RUN_SPEED_COLUMN),
            ("Game_CbtSpeed", GAME_COMBAT_SPEED_COLUMN),
            ("MovementTree", MOVEMENT_TREE_COLUMN),
            ("CombatMoveTree", COMBAT_MOVE_TREE_COLUMN),
        ] {
            assert_eq!(column_hash(name), hash, "{name}");
        }
    }

    /// Nothing follows a `GetFloat` but the next one (0x00A6B513..0x00A6B5B2): a zero or a negative cell stays.
    #[test]
    fn load_appearance_0x00a6b2b0_keeps_a_zero_or_negative_speed_as_read() {
        let row = AppearanceRow {
            floats: vec![
                (GAME_RUN_SPEED_COLUMN, 0.0),
                (ANIM_RUN_SPEED_COLUMN, -2.0),
                (GAME_WALK_SPEED_COLUMN, 1.5),
            ],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 1, &|_| false);
        assert_eq!(loaded.run_speed, 0.0);
        assert_eq!(loaded.anim_run_speed, -2.0);
        assert_eq!(loaded.walk_speed, 1.5);
        // The run speed it keeps is the one `IsRunSpeed` (0x00A69C70) reads at +0x34: any speed forward is a run.
        assert!(is_run_speed(0.5, loaded.run_speed));
    }

    /// 0x00A6B3D7, 0x00A6B3EC: each name is cut to its length less four.
    #[test]
    fn load_appearance_0x00a6b2b0_names_the_trees_without_their_extension() {
        let loaded = load_appearance(&two_trees(), ROW, 1, &|_| true);
        assert_eq!(loaded.movement_tree, "mh");
        assert_eq!(loaded.combat_move_tree, "cmh");
    }

    /// 0x00A6B3A3: `MovementTree` not found jumps past the read of `CombatMoveTree`.
    #[test]
    fn load_appearance_0x00a6b2b0_reads_no_combat_tree_without_a_movement_tree() {
        let row = AppearanceRow {
            strings: vec![(COMBAT_MOVE_TREE_COLUMN, "cmh.anb")],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 2, &|_| true);
        assert_eq!(loaded.movement_tree, "");
        assert_eq!(loaded.combat_move_tree, "");
        assert_eq!(*row.asked.borrow(), [MOVEMENT_TREE_COLUMN]);
    }

    /// 0x00A6B42F and 0x00A6B47A: `HasResource` of each name with `_fem.anb`, and `_fem` appended to the one that has it.
    #[test]
    fn load_appearance_0x00a6b2b0_gives_a_female_each_fem_tree_the_install_has() {
        let both = load_appearance(&two_trees(), ROW, 2, &|_| true);
        assert_eq!(
            (both.movement_tree.as_str(), both.combat_move_tree.as_str()),
            ("mh_fem", "cmh_fem")
        );
        let only_combat = load_appearance(&two_trees(), ROW, 2, &|name| name == "cmh_fem.anb");
        assert_eq!(
            (
                only_combat.movement_tree.as_str(),
                only_combat.combat_move_tree.as_str()
            ),
            ("mh", "cmh_fem")
        );
        let only_movement = load_appearance(&two_trees(), ROW, 2, &|name| name == "mh_fem.anb");
        assert_eq!(
            (
                only_movement.movement_tree.as_str(),
                only_movement.combat_move_tree.as_str()
            ),
            ("mh_fem", "cmh")
        );
    }

    /// 0x00A6B403: a gender that is not 2 jumps past both `HasResource` calls.
    #[test]
    fn load_appearance_0x00a6b2b0_gives_no_fem_tree_to_another_gender() {
        for gender in [0, 1, 3] {
            let asked = std::cell::Cell::new(false);
            let loaded = load_appearance(&two_trees(), ROW, gender, &|_| {
                asked.set(true);
                true
            });
            assert_eq!(loaded.movement_tree, "mh", "gender {gender}");
            assert_eq!(loaded.combat_move_tree, "cmh", "gender {gender}");
            assert!(!asked.get(), "gender {gender}");
        }
    }

    /// 0x00A6B3CB, 0x00A6B3FB: with `CombatMoveTree` not found the female block is skipped, after the cut at 0x00A6B3D7.
    #[test]
    fn load_appearance_0x00a6b2b0_gives_no_fem_tree_where_only_the_movement_tree_is_found() {
        let row = AppearanceRow {
            strings: vec![(MOVEMENT_TREE_COLUMN, "mh.anb")],
            ..Default::default()
        };
        let loaded = load_appearance(&row, ROW, 2, &|_| true);
        assert_eq!(loaded.movement_tree, "mh");
        assert_eq!(loaded.combat_move_tree, "");
    }

    /// The tree the strafe leaves are looked up in is the name with its extension back; a row with no combat movement
    /// tree has none (`SetCombat` 0x00A6BE40 does nothing for an empty name, 0x00A6BE5E).
    #[test]
    fn load_appearance_0x00a6b2b0_combat_move_tree_file_is_the_name_with_its_extension() {
        let female = load_appearance(&two_trees(), ROW, 2, &|_| true);
        assert_eq!(female.combat_move_tree_file().as_deref(), Some("cmh_fem.anb"));
        let male = load_appearance(&two_trees(), ROW, 1, &|_| true);
        assert_eq!(male.combat_move_tree_file().as_deref(), Some("cmh.anb"));
        let none = load_appearance(&AppearanceRow::default(), ROW, 2, &|_| true);
        assert_eq!(none.combat_move_tree_file(), None);
    }
}

#[cfg(test)]
mod input_tests {
    use super::*;

    /// The tree's weights go to their targets at 4 a second, not at once (`SetNodeWeight` with blend 4.0: `SetLinear`
    /// 0x00815130 takes it as units a second), stepped by the frame's delta (`UpdateWeights` 0x00814340).
    #[test]
    fn the_movement_weights_go_at_four_a_second() {
        /// Fixture: a 60 Hz frame, a step of 1/15 of a unit.
        const FRAME: f32 = 1.0 / 60.0;
        let mut w = MoveTweens::at(MoveWeights {
            run: 1.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        });
        w.set(0.0, Some(0.5), Some((0.5, 0.0)));
        let now = w.update(FRAME);
        assert!((now.run - (1.0 - WEIGHT_RATE * FRAME)).abs() < 1e-6, "{}", now.run);
        assert!((now.straight - (1.0 - WEIGHT_RATE * FRAME)).abs() < 1e-6);
        assert!((now.left - WEIGHT_RATE * FRAME).abs() < 1e-6);
        assert_eq!(now.right, 0.0);
        // A quarter of a second takes a full unit; none passes its target.
        for _ in 0..15 {
            w.set(0.0, Some(0.5), Some((0.5, 0.0)));
            w.update(FRAME);
        }
        let now = w.weights();
        assert_eq!((now.run, now.straight, now.left), (0.0, 0.5, 0.5));
    }

    /// The tree steps its tweens every frame whether or not the controller set them (`UpdateWeights` 0x00814340 runs from the
    /// animation's update, the controller's `SetNodeWeight`s from the creature's): a weight set once goes on to its target on
    /// the frames after, and one the controller leaves unset (`runf` on a move not forward, the lean in combat) goes on to the
    /// target it last had, not held where it stood.
    #[test]
    fn the_movement_weights_go_on_between_the_controllers_sets() {
        /// Fixture: a tenth of a second, four tenths of a unit.
        const TENTH: f32 = 0.1;
        let mut w = MoveTweens::at(MoveWeights {
            run: 0.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        });
        w.set(1.0, Some(0.0), Some((1.0, 0.0)));
        w.update(TENTH);
        // The controller sets only the run from here (a move not forward, in combat).
        w.set(1.0, None, None);
        let now = w.update(TENTH);
        assert!(
            (now.straight - 0.2).abs() < 1e-6,
            "runf goes on toward its 0: {}",
            now.straight
        );
        assert!(
            (now.left - 0.8).abs() < 1e-6,
            "the lean goes on toward its 1: {}",
            now.left
        );
        // No set at all (a throttled frame, a stop): the tree's step alone ends the fades.
        let now = w.update(TENTH);
        assert_eq!((now.run, now.straight, now.left), (1.0, 0.0, 1.0));
        // A frame of no time (the game paused) moves nothing.
        w.set(0.0, Some(1.0), Some((0.0, 1.0)));
        assert_eq!(w.update(0.0), w.weights());
        assert_eq!(w.weights().run, 1.0);
    }

    /// A cycle's share is made of the tree's weights: the walk the rest of the run's times `runf` (all of `runf` where walk
    /// and run are not blended), the run the run's times `runf`, a lean side its weight times the run's.
    #[test]
    fn the_cycles_shares_are_made_of_the_tree_weights() {
        let w = MoveWeights {
            run: 0.75,
            straight: 0.5,
            left: 0.25,
            right: 0.5,
        };
        assert_eq!(MoveShare::Walk { blended: true }.of(w), 0.125);
        assert_eq!(MoveShare::Walk { blended: false }.of(w), 0.5);
        assert_eq!(MoveShare::Run.of(w), 0.375);
        assert_eq!(MoveShare::LeanLeft.of(w), 0.1875);
        assert_eq!(MoveShare::LeanRight.of(w), 0.375);
    }

    fn move_input(m: Vec3, d: Vec3, f: Vec3, speed: f32, strafing: bool) -> MoveInput {
        MoveInput {
            move_direction: m,
            desired_facing: d,
            facing: f,
            speed,
            strafing,
            ..MoveInput::default()
        }
    }

    const UP: Vec3 = Vec3::new(0.0, 1.0, 0.0);

    /// 0x00A6A0BD..0x00A6A127: a desired facing off the facing (their dot under 1.0) sets bit 4 for a z of facing x desired
    /// above 0, else bit 8; at the facing, or a NaN, neither; whatever the speed.
    #[test]
    fn the_turn_bits_read_the_side_of_the_desired_facing_whatever_the_speed() {
        for speed in [3.5, 0.0] {
            let left = compute_move_flags(&move_input(UP, Vec3::new(-1.0, 0.0, 0.0), UP, speed, false));
            assert!(left.turn_left && !left.turn_right && left.turning());
            let right = compute_move_flags(&move_input(UP, Vec3::new(1.0, 0.0, 0.0), UP, speed, false));
            assert!(right.turn_right && !right.turn_left);
        }
        // Straight behind: the z is 0, not above it: bit 8.
        let behind = compute_move_flags(&move_input(UP, Vec3::new(0.0, -1.0, 0.0), UP, 1.0, false));
        assert!(behind.turn_right && !behind.turn_left);
        let faced = compute_move_flags(&move_input(UP, UP, UP, 1.0, false));
        assert!(!faced.turning());
        let nan = compute_move_flags(&move_input(UP, Vec3::new(f32::NAN, 0.0, 0.0), UP, 1.0, false));
        assert!(!nan.turning());
    }

    /// `MovementAnimController::Update` 0x00A6BF00: no flags while the controller stands or stops (0x00A6BF22), even with a
    /// speed and a desired facing off the facing; `ComputeMoveFlags`'s while it moves or turns.
    #[test]
    fn update_0x00a6bf00_gives_no_flags_standing_or_stopping() {
        let input = move_input(UP, Vec3::new(-1.0, 0.0, 0.0), UP, 3.0, false);
        for motion in [Motion::Idle, Motion::Stopping] {
            assert_eq!(anim_move_flags(motion, &input), MoveFlags::NONE, "{motion:?}");
        }
        for motion in [Motion::Moving, Motion::Turning] {
            assert_eq!(
                anim_move_flags(motion, &input),
                compute_move_flags(&input),
                "{motion:?}"
            );
        }
    }

    /// 0x00A6BF29: bits 1, 2, 0x10 and 0x20 are motion (`UpdateMotion`); the turn bits and the height bit alone are not
    /// (`UpdateNoMotion`).
    #[test]
    fn update_0x00a6bf00_moves_on_the_way_and_strafe_bits_alone() {
        let none = MoveFlags::NONE;
        assert!(!none.moves());
        let mut motions = [none; 4];
        motions[0].forward = true;
        motions[1].backward = true;
        motions[2].strafe_left = true;
        motions[3].strafe_right = true;
        for motion in motions {
            assert!(motion.moves(), "{motion:?}");
        }
        let mut stills = [none; 3];
        stills[0].turn_left = true;
        stills[1].turn_right = true;
        stills[2].height_changed = true;
        for still in stills {
            assert!(!still.moves(), "{still:?}");
        }
    }

    /// 0x00A6A12E: the strafe's weight is 1 unless the strafe sets it, a call with no speed included.
    #[test]
    fn the_strafe_weight_is_one_unless_the_strafe_sets_it() {
        assert_eq!(
            compute_move_flags(&move_input(UP, UP, UP, 3.0, false)).strafe_weight,
            1.0
        );
        assert_eq!(
            compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 0.0, true)).strafe_weight,
            1.0
        );
        assert_eq!(
            compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 3.0, true)).strafe_weight,
            0.0
        );
    }

    /// 0x00A6A131: with no speed above 0 (none, under 0, NaN) only the turn bits are read.
    #[test]
    fn without_a_speed_only_the_turn_bits_are_set() {
        for speed in [0.0, -1.0, f32::NAN] {
            for strafing in [false, true] {
                let mut input = move_input(Vec3::new(1.0, 1.0, 0.0), Vec3::new(1.0, 0.0, 0.0), UP, speed, strafing);
                input.previous_z = 5.0;
                let f = compute_move_flags(&input);
                assert!(f.turn_right, "{speed} {strafing}");
                assert!(!f.forward && !f.backward && !f.strafe_left && !f.strafe_right && !f.height_changed);
                assert_eq!(f.strafe_weight, 1.0);
            }
        }
    }

    /// 0x00A6A22A..0x00A6A266: without the strafe, bit 1 where the move direction's dot with the desired facing is above 0,
    /// else bit 2 (a dot of 0 or a NaN too).
    #[test]
    fn without_the_strafe_forward_and_backward_are_the_way_against_the_desired_facing() {
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, false));
        assert!(ahead.forward && !ahead.backward);
        let across = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, false));
        assert!(across.backward && !across.forward, "a dot of 0 is backward");
        let back = compute_move_flags(&move_input(Vec3::new(0.0, -1.0, 0.0), UP, UP, 1.0, false));
        assert!(back.backward);
        let nan = compute_move_flags(&move_input(Vec3::new(f32::NAN, 0.0, 0.0), UP, UP, 1.0, false));
        assert!(nan.backward && !nan.forward);
    }

    /// 0x00A6A269..0x00A6A294: without the strafe, bit 0x40 where the height moved more than [`HEIGHT_CHANGE`] since the last
    /// input; exactly that much does not.
    #[test]
    fn a_height_moved_past_the_tolerance_sets_bit_0x40() {
        let at = |previous_z: f32| {
            let mut input = move_input(UP, UP, UP, 1.0, false);
            input.previous_z = previous_z;
            compute_move_flags(&input).height_changed
        };
        assert!(at(2e-6));
        assert!(at(-0.5));
        assert!(!at(HEIGHT_CHANGE));
        assert!(!at(0.0));
    }

    /// The weight the exe stores for a strafe `angle` on its ramps: the difference from the right angle over it, taken in
    /// double and rounded to a float once (0x00A6A19B..0x00A6A1D0).
    fn ramp(angle: f32) -> f32 {
        use crate::ai::strafe::STRAFE_RIGHT_ANGLE;
        ((STRAFE_RIGHT_ANGLE - f64::from(angle)).abs() / STRAFE_RIGHT_ANGLE) as f32
    }

    /// 0x00A6A163..0x00A6A19F: with the strafe an angle under 89 degrees between the move direction and the facing is bit 1
    /// alone of the two; the weight 1 under 1 degree, (90 - angle) / 90 from 1 degree (itself on the ramp).
    #[test]
    fn a_strafe_under_89_degrees_is_forward_with_the_forward_ramp() {
        use crate::ai::strafe::{STRAFE_FORWARD_UNDER, strafe};
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
        assert!(ahead.forward && !ahead.backward);
        assert_eq!(ahead.strafe_weight, 1.0);
        let slant = compute_move_flags(&move_input(Vec3::new(1.0, 1.0, 0.0), UP, UP, 1.0, true));
        let angle = Vec3::new(1.0, 1.0, 0.0).angle_between(UP);
        assert!(slant.forward && !slant.backward);
        assert_eq!(slant.strafe_weight, ramp(angle));
        assert!((slant.strafe_weight - 0.5).abs() < 1e-4);
        assert_eq!(strafe(0.5, 1.0).s, 1.0);
        assert_eq!(strafe(1.0, 1.0).s, ramp(1.0));
        assert_eq!(strafe(45.0, 1.0).s, 0.5);
        // One float past 1 degree: the difference is not rounded before the division.
        let past = f32::from_bits(1.0f32.to_bits() + 1);
        assert_eq!(strafe(past, 1.0).s, ramp(past));
        assert!(strafe(88.9, 1.0).forward && !strafe(STRAFE_FORWARD_UNDER, 1.0).forward);
    }

    /// 0x00A6A17F, 0x00A6A1A1..0x00A6A1AE, 0x00A6A1CE: from 89 to 91 degrees, or an angle that is not a number, neither bit 1
    /// nor bit 2, the weight 0.
    #[test]
    fn a_strafe_from_89_to_91_degrees_or_nan_is_neither_way_with_no_weight() {
        use crate::ai::strafe::{STRAFE_BACKWARD_OVER, STRAFE_FORWARD_UNDER, strafe};
        let side = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, true));
        assert!(!side.forward && !side.backward);
        assert_eq!(side.strafe_weight, 0.0);
        for angle in [STRAFE_FORWARD_UNDER, 90.0, STRAFE_BACKWARD_OVER, f32::NAN] {
            let st = strafe(angle, 1.0);
            assert!(!st.forward && !st.backward && st.s == 0.0, "{angle}");
        }
    }

    /// 0x00A6A1B0..0x00A6A1CC: over 91 degrees bit 2 alone of the two; the weight (angle - 90) / 90 up to 179 degrees
    /// (itself on the ramp), 1 above.
    #[test]
    fn a_strafe_over_91_degrees_is_backward_with_the_backward_ramp() {
        use crate::ai::strafe::{STRAFE_BACK_FULL, strafe};
        let back = compute_move_flags(&move_input(Vec3::new(0.0, -1.0, 0.0), UP, UP, 1.0, true));
        assert!(back.backward && !back.forward);
        assert_eq!(back.strafe_weight, 1.0);
        let slant = compute_move_flags(&move_input(Vec3::new(1.0, -1.0, 0.0), UP, UP, 1.0, true));
        let angle = Vec3::new(1.0, -1.0, 0.0).angle_between(UP);
        assert!(slant.backward && !slant.forward);
        assert_eq!(slant.strafe_weight, ramp(angle));
        assert!((slant.strafe_weight - 0.5).abs() < 1e-4);
        assert!(strafe(91.1, 1.0).backward && !strafe(91.1, 1.0).forward);
        assert_eq!(strafe(135.0, 1.0).s, 0.5);
        assert_eq!(strafe(STRAFE_BACK_FULL, 1.0).s, ramp(STRAFE_BACK_FULL));
        assert_eq!(strafe(179.5, 1.0).s, 1.0);
    }

    /// 0x00A6A1D3..0x00A6A21C: strictly between 1 and 179 degrees the side is bit 0x10 for a z of way x facing under 0, else
    /// bit 0x20 (a z of 0 or a NaN too); at the ends, past them, or for a NaN angle, none.
    #[test]
    fn the_strafe_side_is_the_cross_products_sign_inside_the_ends() {
        use crate::ai::strafe::{STRAFE_BACK_FULL, strafe};
        let right = compute_move_flags(&move_input(Vec3::new(1.0, 1.0, 0.0), UP, UP, 1.0, true));
        assert!(right.strafe_right && !right.strafe_left);
        let left = compute_move_flags(&move_input(Vec3::new(-1.0, 1.0, 0.0), UP, UP, 1.0, true));
        assert!(left.strafe_left && !left.strafe_right);
        let back_left = compute_move_flags(&move_input(Vec3::new(-1.0, -1.0, 0.0), UP, UP, 1.0, true));
        assert!(back_left.strafe_left && !back_left.strafe_right && back_left.backward);
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
        assert!(!ahead.strafe_left && !ahead.strafe_right);
        let side = |angle: f32, z: f32| {
            let st = strafe(angle, z);
            (st.left, st.right)
        };
        assert_eq!(side(90.0, -0.1), (true, false));
        assert_eq!(side(90.0, 0.0), (false, true));
        assert_eq!(side(90.0, f32::NAN), (false, true));
        assert_eq!(side(1.0, -1.0), (false, false));
        assert_eq!(side(STRAFE_BACK_FULL, 1.0), (false, false));
        assert_eq!(side(179.5, 1.0), (false, false));
        assert_eq!(side(f32::NAN, 1.0), (false, false));
    }

    /// 0x00A6A146: the strafe reads neither the desired facing for forward and backward nor the height.
    #[test]
    fn the_strafe_reads_neither_the_desired_facing_nor_the_height() {
        let mut input = move_input(UP, Vec3::new(0.0, -1.0, 0.0), UP, 1.0, true);
        input.previous_z = 3.0;
        let f = compute_move_flags(&input);
        assert!(f.forward && !f.backward && !f.height_changed);
    }

    /// `Vector3::AngleBetween` (0x004D4C90) takes both vectors over the ground: a move direction with a z strafes by its
    /// ground part alone, while the dots of the turn and of the unstrafed way take the z in (0x00A6A0DC, 0x00A6A244).
    #[test]
    fn the_strafe_angle_is_over_the_ground_and_the_dots_take_the_height_in() {
        let climbing = compute_move_flags(&move_input(Vec3::new(0.0, 1.0, 5.0), UP, UP, 1.0, true));
        assert!(climbing.forward && !climbing.strafe_left && !climbing.strafe_right);
        assert_eq!(climbing.strafe_weight, 1.0);
        // The z products decide the dots: a turn dot brought to 1 by them is no turn, a way dot brought under 0 is backward.
        let level = compute_move_flags(&move_input(
            UP,
            Vec3::new(0.0, 0.5, 1.0),
            Vec3::new(0.0, 0.0, 1.0),
            1.0,
            false,
        ));
        assert!(!level.turning());
        let sinking = compute_move_flags(&move_input(
            Vec3::new(0.0, 1.0, -2.0),
            Vec3::new(0.0, 1.0, 1.0),
            UP,
            1.0,
            false,
        ));
        assert!(sinking.backward && !sinking.forward);
    }

    /// `UpdateStrafeWeights` (0x00A6B9B0) takes the bits and the weight as they come: straight ahead all on `walkf`, a pure
    /// sidestep to the right all on `walkfr`, a backward slant to the left shared by `walkb` and `walkbl`.
    #[test]
    fn the_strafe_leaves_take_the_flags_and_the_weight() {
        use crate::ai::strafe::weights;
        let ahead = compute_move_flags(&move_input(UP, UP, UP, 1.0, true));
        assert_eq!(weights(ahead.strafe()), [1.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        let side = compute_move_flags(&move_input(Vec3::new(1.0, 0.0, 0.0), UP, UP, 1.0, true));
        assert_eq!(weights(side.strafe()), [0.0, 0.0, 1.0, 0.0, 0.0, 0.0]);
        let slant = compute_move_flags(&move_input(Vec3::new(-1.0, -1.0, 0.0), UP, UP, 1.0, true));
        let s = slant.strafe_weight;
        assert_eq!(weights(slant.strafe()), [0.0, 0.0, 0.0, s, 1.0 - s, 0.0]);
    }

    /// The loops take up where the last event 26 said, once; loops already running are left alone (0x00A69AD0).
    #[test]
    fn the_loops_restart_at_the_phase_a_clip_left_once() {
        let mut p = LeafPhase::default();
        p.set_from_text(" 15 ");
        assert_eq!(p.restart(true, 1.0, 0.0), None);
        assert_eq!(p.restart(true, 0.0, 0.0), Some(0.5));
        assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
    }

    /// The text is `wcstol` base 0 over 30 (seconds), and a new start zeroes what an earlier clip left.
    #[test]
    fn the_phase_is_frames_at_30_and_a_start_clears_it() {
        let mut p = LeafPhase::default();
        for (text, secs) in [
            ("34", 34.0 / 30.0),
            ("4", 4.0 / 30.0),
            ("0x1E", 1.0),
            ("012", 10.0 / 30.0),
            ("x", 0.0),
        ] {
            p.set_from_text(text);
            assert_eq!(p.restart(false, 0.0, 0.0), Some(secs as f32), "{text}");
        }
        p.set_from_text("21");
        p.clear();
        assert_eq!(p.restart(false, 0.0, 0.0), Some(0.0));
    }
}
