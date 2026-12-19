//! Movement tree weight tweens and how their weights blend the loops.

use super::{ALL_OF_RUNF, Mode, MovementAnimController, NO_LEAN};
use crate::ai::movement::transition::LoopWeights;
use crate::animation::clip_set::WeightTween;

/// How fast a movement tree node's weight goes to the one set, per second (`MovementAnimController` +0x50, 4.0 at
/// 0x00ADEF1C once any mode has been entered: the `blend` of every `SetNodeWeight(name, weight, blend, 0)` of
/// `UpdateMotionWeights` 0x00A6B7A0 and `SetRunLeanWeights` 0x00A69BD0). The tree's tween (`ModelAnimationTree`
/// 0x00815130, DAOLib dev/ANIMATION.md, "The weight tween") is linear from the value now to the target at `blend /
/// |target - value|` a second, begun afresh by each call; and the movement controller calls it each frame, so a weight
/// moves toward its target by at most 4 a second.
pub const WEIGHT_RATE: f32 = 4.0;

/// The movement tree's four weights the controller sets (`UpdateMotionWeights`): the run's share of the walk and run
/// cycles (`paramRun`; `paramWalk` is the rest), and the lean group's `runf` (`straight`), `runleanl` and `runleanr`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveWeights {
    pub run: f32,
    pub straight: f32,
    pub left: f32,
    pub right: f32,
}

/// The movement tree's four weights as the tree holds them: each its entry's `WeightTween`, which the controller sets
/// (`SetNodeWeight(name, weight, `[`WEIGHT_RATE`]`, 0)` of `UpdateMotionWeights` 0x00A6B7A0 and `SetRunLeanWeights`
/// 0x00A69BD0: `ModelAnimationTree::SetWeight` 0x00813740, `SetLinear` 0x00815130) and the tree steps once a frame by
/// its owner's frame delta (`UpdateWeights` 0x00814340, [`crate::rendering::scene_object::frame_delta`]), whether or
/// not the controller ran. A weight the controller does not set in a frame (`runf` on a move not forward, the lean in
/// combat) goes on to the target it was last given.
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
    /// Exploring `walkb` leaf weight (`UpdateMotionWeights` 0x00A6B7A0 sets `walkb` to 1.0 when backing up).
    walk_backward_leaf: WeightTween,
    /// Combat strafe leaf weights (`UpdateStrafeWeights` 0x00A6B9B0: `[walkf, walkfl, walkfr, walkb, walkbl, walkbr]`),
    /// each tweened at [`WEIGHT_RATE`].
    strafe: [WeightTween; 6],
}

impl MoveTweens {
    /// The weights standing at `w`, going nowhere (`SetImmediate` 0x00815100 of each).
    pub fn at(w: MoveWeights) -> Self {
        Self::at_facing(w, false)
    }

    /// [`Self::at`] for a move that is backward or not: the forward and backward walks' weights standing at their
    /// targets too.
    pub fn at_facing(w: MoveWeights, backward: bool) -> Self {
        let (forward_weight, backward_weight) = walk_direction_targets(backward);
        Self {
            run: WeightTween::at(w.run),
            straight: WeightTween::at(w.straight),
            left: WeightTween::at(w.left),
            right: WeightTween::at(w.right),
            forward: WeightTween::at(forward_weight),
            backward: WeightTween::at(backward_weight),
            walk_backward_leaf: WeightTween::at(if backward { 1.0 } else { 0.0 }),
            strafe: [WeightTween::default(); 6],
        }
    }

    /// Initial strafe weights standing at `targets` (`UpdateStrafeWeights` 0x00A6B9B0 with `paramWalk = 1`,
    /// `paramRun = 0`).
    pub fn at_strafe(backward: bool, targets: [f32; 6]) -> Self {
        let (forward_weight, backward_weight) = walk_direction_targets(backward);
        Self {
            run: WeightTween::at(0.0),
            straight: WeightTween::at(targets[0]),
            left: WeightTween::at(0.0),
            right: WeightTween::at(0.0),
            forward: WeightTween::at(forward_weight),
            backward: WeightTween::at(backward_weight),
            walk_backward_leaf: WeightTween::at(targets[3]),
            strafe: targets.map(WeightTween::at),
        }
    }

    /// The controller's `SetWeight`s of `paramWalkBackward` and `paramWalkForward` at [`WEIGHT_RATE`], by the move
    /// flags' backward bit (`UpdateMotionWeights` 0x00A6B7A0: the flags read at 0x00A6B933, the bit tested at
    /// 0x00A6B948; `UpdateStrafeWeights` 0x00A6B9B0 by `IsBackward`): 1 and 0 for a backward move, 0 and 1 for any
    /// other, each a fade begun afresh from the weight it has, so the two cross over a quarter second after the bit
    /// flips.
    pub fn set_backward(&mut self, backward: bool) {
        let (forward_weight, backward_weight) = walk_direction_targets(backward);
        self.forward.set_weight(forward_weight, WEIGHT_RATE);
        self.backward.set_weight(backward_weight, WEIGHT_RATE);
    }

    /// `paramWalkForward` and `paramWalkBackward` as the tree has them now.
    pub fn walk_direction(&self) -> (f32, f32) {
        (self.forward.weight(), self.backward.weight())
    }

    /// Part of `MovementAnimController::UpdateMotionWeights` (0x00A6B7A0): sets the exploring `walkb` leaf weight at
    /// [`WEIGHT_RATE`].
    pub fn set_walk_backward_leaf(&mut self, weight: f32) {
        self.walk_backward_leaf.set_weight(weight, WEIGHT_RATE);
    }

    /// Current exploring `walkb` leaf weight.
    pub fn walk_backward_leaf(&self) -> f32 {
        self.walk_backward_leaf.weight()
    }

    /// `MovementAnimController::UpdateStrafeWeights` (0x00A6B9B0): tweens only the active direction's three strafe
    /// leaves (`0..3` forward, `3..6` backward), `paramWalk` to 1 (`paramRun` to 0), and
    /// `paramWalkForward`/`paramWalkBackward`, all at [`WEIGHT_RATE`]. Leaves of the opposite direction hold their
    /// existing weights under their fading parent group.
    pub fn set_strafe(&mut self, backward: bool, targets: [f32; 6]) {
        self.run.set_weight(0.0, WEIGHT_RATE);
        self.set_backward(backward);
        let range = if backward { 3..6 } else { 0..3 };
        for i in range {
            self.strafe[i].set_weight(targets[i], WEIGHT_RATE);
        }
    }

    /// Current tweened strafe leaf weights `[walkf, walkfl, walkfr, walkb, walkbl, walkbr]`.
    pub fn strafe_weights(&self) -> [f32; 6] {
        self.strafe.map(|t| t.weight())
    }

    /// The controller's `SetNodeWeight`s of a frame at [`WEIGHT_RATE`]: `paramRun` always, `runf` where the move is
    /// forward (`straight`) and the lean pair where the lean is set (`lean`); each fade begun afresh from the weight it
    /// has.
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

    /// `UpdateWeights` (0x00814340): each tween a frame on by `dt`, the owner's frame delta (`WeightTween::Update`
    /// 0x008151F0 at 0x008143A7).
    pub fn update(&mut self, dt: f32) -> MoveWeights {
        self.run.update(dt);
        self.straight.update(dt);
        self.left.update(dt);
        self.right.update(dt);
        self.forward.update(dt);
        self.backward.update(dt);
        self.walk_backward_leaf.update(dt);
        for leaf in &mut self.strafe {
            leaf.update(dt);
        }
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

/// The targets of (`paramWalkForward`, `paramWalkBackward`) for a move that is backward or not
/// ([`MoveTweens::set_backward`]).
fn walk_direction_targets(backward: bool) -> (f32, f32) {
    if backward { (0.0, 1.0) } else { (1.0, 0.0) }
}

/// Which of the movement tree's weights a cycle's share is made of, as the app weighs the cycles against one another
/// (its blend is by ratio; the exe's tree multiplies down its groups): the walk the rest of the run's (or all, where
/// walk and run are not blended), the run the run's, each times `runf`; a lean side its weight times the run's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoveShare {
    Walk { blended: bool },
    Run,
    LeanLeft,
    LeanRight,
}

impl MoveShare {
    /// Entry::FireEvents (0x00811D10) tests just this leaf's tween, before the walk/run parent.
    pub fn leaf_weight(self, w: MoveWeights) -> f32 {
        match self {
            Self::Walk { .. } | Self::Run => w.straight,
            Self::LeanLeft => w.left,
            Self::LeanRight => w.right,
        }
    }

    /// CollectActiveClips (0x008149D0) multiplies the leaf by its parents for the pose.
    pub fn of(self, w: MoveWeights) -> f32 {
        let parent = match self {
            Self::Walk { blended: true } => 1.0 - w.run,
            Self::Walk { blended: false } => 1.0,
            Self::Run | Self::LeanLeft | Self::LeanRight => w.run,
        };
        self.leaf_weight(w) * parent
    }
}

impl<N> MovementAnimController<N> {
    /// The movement tree's weights `OnAnimEvent` (0x00A6BFA0) compares for event 25 (`AnimBase::GetWeight` 0x00A5EFA0):
    /// none with the weights zeroed. `paramRun` is the tween's; `paramWalk` the rest of it (`UpdateMotionWeights`
    /// 0x00A6B7A0 sets it 1 - `paramRun` at the same rate). `paramWalkForward` and `paramWalkBackward` are the tweens'
    /// too ([`MoveTweens::set_backward`]): they cross over the quarter second after the move flags' backward bit flips.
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
    /// [`WEIGHT_RATE`], [`MoveTweens::set`]): while `walking`, `paramRun` toward `run`, `runf` toward `straight`
    /// where the move is forward, the lean pair toward `lean` where it is set, each going on to the target it last had
    /// where it is not set this frame. A tree with no weights (a walk begun) stands at its targets at once, all of
    /// `runf` and no lean where they are not given ([`Self::weights`]). Not walking, none is set (a stop, mode 8), and
    /// in the pause the tree has faded: its weights are zeroed and the controller made inactive (`DeactivateWhenFaded`
    /// 0x00A69DF0 -> `ZeroTreeWeights` 0x00A69CF0, at 0x00A69E1F).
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
        if let Some(w) = self.weights.as_mut() {
            w.set(run, straight, lean);
            w.set_backward(backward);
            if backward {
                w.set_walk_backward_leaf(1.0);
            }
        } else {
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

    /// Part of `MovementAnimController::UpdateStrafeWeights` (0x00A6B9B0): updates the active direction's strafe leaf
    /// tweens and parent walk-direction tweens at [`WEIGHT_RATE`].
    pub fn set_strafe_weights(&mut self, backward: bool, targets: [f32; 6]) {
        if let Some(w) = self.weights.as_mut() {
            w.set_strafe(backward, targets);
        } else {
            self.weights = Some(MoveTweens::at_strafe(backward, targets));
        }
    }

    /// Current tweened strafe leaf weights `[walkf, walkfl, walkfr, walkb, walkbl, walkbr]`.
    pub fn strafe_weights(&self) -> [f32; 6] {
        self.weights.as_ref().map_or([0.0; 6], MoveTweens::strafe_weights)
    }

    /// Current exploring `walkb` leaf weight.
    pub fn walk_backward_leaf(&self) -> f32 {
        self.weights.as_ref().map_or(0.0, MoveTweens::walk_backward_leaf)
    }

    /// Current `(paramWalkForward, paramWalkBackward)` group weights.
    pub fn walk_direction(&self) -> (f32, f32) {
        self.weights.as_ref().map_or((1.0, 0.0), MoveTweens::walk_direction)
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
}
