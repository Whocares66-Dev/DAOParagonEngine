//! A creature's clip set: what the exe's animation set (AnimBase) holds, in Bevy's terms, in place of Bevy's
//! `AnimationTransitions` (review of #368, finding 3; #385).
//!
//! It owns which clip is the main one, the rows (the animation table's, AnimBase +0x13C the current, +0x144 the previous,
//! +0x140 the next, the clip's TransitionTo), every node's weight tween (the exe's `WeightTween`, kept in the node's entry
//! between plays: [`WeightTween`]), the shares of the clips played together under the main one, and the one Done rule.
//!
//! Done: `CCObject::OnAnimEventAnimationDone` 0x00696C50, for a clip that is not looping and still current, plays the next
//! (its TransitionTo, +0x140) at speed 1 and blend 3.0 (a third of a second, [`DONE_BLEND`]), unless the row's State is 1 or 2
//! (the override rows: flinch, the equip overlays), which go to `FadeOutFinishedAnimation` (0x006AA8F0, 0x00694E90: weight 0
//! at -1.0, the clip stopped, nothing played; for the unequip row 109 out of combat with weapons sheathed it also takes the
//! combat trees off), and unless a deactivation is pending (+0x41D). In Bevy that is "the main clip is not repeating and
//! `is_finished()`", clip time, so it follows the play rate; [`advance`] applies it to what a caller asked of
//! [`ClipSet::then`]. A clip's play clears what was asked for the clip before it. A death row is State 1: the dead loop is
//! not Done's but the ExecuteEffect sub-action's (`(3, 1.0, -2.0, loop)` at 0x007AB368), so a death's hand to the loop at
//! 1/3 s is inferred (#169).
//!
//! The play codes of the exe's blend argument (3.0 a third of a second, 2 instant, -2.0 a fifth of the clip's length) reach
//! [`ClipSet::play`] as the duration they come to: the callers say which.

use std::time::Duration;

use bevy::animation::{ActiveAnimation, AnimationPlayer, RepeatAnimation, graph::AnimationNodeIndex};
use bevy::app::{AnimationSystems, PostUpdate};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// The blend the animation set's Done plays the next clip at: the blend code 3.0, a third of a second
/// (`OnAnimEventAnimationDone` 0x00696C50).
pub const DONE_BLEND: Duration = Duration::from_nanos(333_333_333);

/// anim_base's row 1, the pause.
pub const PAUSE_ROW: i32 = 1;

/// What a clip hands to when it is done: a node, its row where known, whether it loops.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Next {
    pub node: AnimationNodeIndex,
    pub row: Option<i32>,
    pub repeat: bool,
}

impl Next {
    /// A looping clip (the pause, a loop a one-shot enters).
    pub fn looping(node: AnimationNodeIndex, row: Option<i32>) -> Self {
        Self {
            node,
            row,
            repeat: true,
        }
    }

    /// A one-shot clip.
    pub fn once(node: AnimationNodeIndex, row: Option<i32>) -> Self {
        Self {
            node,
            row,
            repeat: false,
        }
    }
}

/// A node's weight and where it is going: the exe's `WeightTween` (0x008150F0 starts a node's entry at weight 0, kept in the
/// entry; `SetLinear` 0x00815130 starts from the weight it has and goes to the target at `blend` a second, a straight line
/// whose time is the distance over the rate; `SetImmediate` 0x00815100; `Update` 0x008151F0). The node's play does not
/// reset it (`ModelAnimationTree::PlayNode` 0x00813D70 touches the clip's time only), so a node played again starts at the
/// weight it was left at.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WeightTween {
    weight: f32,
    target: f32,
    /// Units a second; zero when the weight is where it is going.
    rate: f32,
}

impl WeightTween {
    /// The weight a node has at its entry's making.
    pub const START: f32 = 0.0;

    pub fn at(weight: f32) -> Self {
        Self {
            weight,
            target: weight,
            rate: 0.0,
        }
    }

    /// `SetImmediate`.
    pub fn set_immediate(&mut self, value: f32) {
        *self = Self::at(value);
    }

    /// `SetLinear`: a target already reached is `SetImmediate`; a zero length (blend code -1.0 in the callers, which choose
    /// `SetImmediate` over it: `ModelAnimationTree::SetWeight` 0x00813740) is immediate too.
    pub fn set_linear(&mut self, target: f32, blend: Duration) {
        if self.weight == target || blend.is_zero() {
            self.set_immediate(target);
            return;
        }
        self.target = target;
        self.rate = 1.0 / blend.as_secs_f32();
    }

    /// `Update`: the weight a frame on.
    pub fn update(&mut self, dt: f32) -> f32 {
        if self.rate > 0.0 {
            let step = self.rate * dt;
            if (self.target - self.weight).abs() <= step {
                self.set_immediate(self.target);
            } else {
                self.weight += step.copysign(self.target - self.weight);
            }
        }
        self.weight
    }

    #[cfg(test)]
    pub fn weight(&self) -> f32 {
        self.weight
    }

    /// Whether it is gone to nothing: at 0 and staying there.
    pub fn is_out(&self) -> bool {
        self.weight <= 0.0 && self.target <= 0.0
    }
}

/// The least weight a clip is given in Bevy's blend, which weighs by a ratio: a first clip fading in from the 0 of its entry
/// is the whole of the blend, as the exe's is (a lone node's weight divides out of its own total).
const MIN_WEIGHT: f32 = 1e-5;

/// A creature's clip set; on the entity of its [`AnimationPlayer`].
#[derive(Component, Default, Clone, Debug)]
pub struct ClipSet {
    main: Option<AnimationNodeIndex>,
    /// The weight tween of each node played through the set, kept for good (the exe keeps it in the node's entry).
    tweens: HashMap<AnimationNodeIndex, WeightTween>,
    /// The clips being let go, stopped when their weight is out.
    releasing: Vec<AnimationNodeIndex>,
    /// The clips whose weight was set to 0 by a play since the sounds attached to them were last released (`take_released`).
    released: Vec<AnimationNodeIndex>,
    /// The current row (AnimBase +0x13C) and the previous (+0x144).
    row: Option<i32>,
    previous: Option<i32>,
    /// The next clip (+0x140, the TransitionTo), taken when the main clip is done.
    next: Vec<Next>,
    /// The shares of the clips played together under the main one (a walk and a run, the run's lean), by node: each is
    /// weighed relative to the main clip's share. Set every frame by the movement.
    shares: Vec<(AnimationNodeIndex, f32)>,
    /// The override clips (the flinch, the equip overlays) and their weights this frame, each a share of the whole.
    overrides: Vec<(AnimationNodeIndex, f32)>,
}

impl ClipSet {
    pub fn new() -> Self {
        Self::default()
    }

    /// Plays `node` as the main clip, fading out the one before it over `blend` (zero: at once). It does not loop
    /// unless the caller asks; what was asked of [`ClipSet::then`] for the clip before is let go.
    pub fn play<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        // A looping clip asked for again is not restarted nor blended again (AnimBase's switch 0x00A5F9C0, returning at
        // 0x00A5FA21; the ids it compares are the same clip's here: DAOLib dev/ANIMATION.md). A one-shot always restarts.
        let looping_again = self.main == Some(node)
            && player
                .animation(node)
                .is_some_and(|a| !a.is_paused() && a.repeat_mode() == RepeatAnimation::Forever);
        if looping_again {
            self.next.clear();
            return player.animation_mut(node).expect("checked above");
        }
        // The clip before it is let go and this one taken up, both over the blend, from the weights they have
        // (0x00A5F9C0: `SetWeightById(previous, 0, blend)`, the node's own `SetLinear(1, blend)`).
        if let Some(old) = self.main.replace(node)
            && old != node
            && let Some(active) = player.animation(old)
            && !active.is_paused()
        {
            let weight = active.weight();
            self.tweens
                .entry(old)
                .or_insert_with(|| WeightTween::at(weight))
                .set_linear(0.0, blend);
            self.releasing.push(old);
            // `AnimBase::SetWeight` 0x00A605E0 with weight 0 lets go the sounds a clip's events kept (0x00A603C0).
            self.released.push(old);
        }
        self.releasing.retain(|&n| n != node);
        self.tweens
            .entry(node)
            .or_insert_with(|| WeightTween::at(WeightTween::START))
            .set_linear(1.0, blend);
        self.next.clear();
        // A node played again keeps no repeat mode nor speed of its last play.
        let active = player.start(node);
        active.set_repeat(RepeatAnimation::Never).set_speed(1.0);
        active
    }

    /// [`play`](Self::play) a clip of the animation table's `row`: the current row becomes that, the previous the one it was.
    pub fn play_row<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.set_row(row);
        self.play(player, node, blend)
    }

    /// The current row becomes `row` (AnimBase +0x13C), the previous (+0x144) the one it was, as 0x00A5FCC0 stores them
    /// whether or not the clip is played again.
    pub fn set_row(&mut self, row: i32) {
        self.previous = self.row;
        self.row = Some(row);
    }

    /// The current row, if one was played through [`play_row`](Self::play_row). The look-at still reads
    /// `Performer::current_row`'s inference (#169) until every play names its row.
    #[allow(dead_code)]
    pub fn row(&self) -> Option<i32> {
        self.row
    }

    /// The previous row.
    #[allow(dead_code)]
    pub fn previous_row(&self) -> Option<i32> {
        self.previous
    }

    /// The clips let go since the last call, whose attached sounds are to be released (`AnimBase::ReleaseClipAttachments`
    /// 0x00A603C0: each kept event stopped, with the 400 ms fade of `StopEvent` 0x005BE650).
    pub fn take_released(&mut self) -> Vec<AnimationNodeIndex> {
        std::mem::take(&mut self.released)
    }

    /// The main clip.
    pub fn main(&self) -> Option<AnimationNodeIndex> {
        self.main
    }

    /// What the main clip hands to when it is done (its TransitionTo, 0x00696C50); replaces what was asked before.
    pub fn then(&mut self, next: Next) {
        self.next.clear();
        self.next.push(next);
    }

    /// What follows what [`then`](Self::then) asked: a one-shot's TransitionTo is itself a one-shot with its own (an enter
    /// clip on to its loop).
    pub fn and_then(&mut self, next: Next) {
        self.next.push(next);
    }

    /// Whether the main clip is to hand on when it is done.
    pub fn handing_on(&self) -> bool {
        !self.next.is_empty()
    }

    /// Whether the main clip is done: not looping, and played to its end, or gone from the player (the Done rule's test).
    pub fn done(&self, player: &AnimationPlayer) -> bool {
        self.main
            .is_some_and(|m| player.animation(m).is_none_or(|a| a.is_finished()))
    }

    /// Asks the main clip to hand on through the TransitionTo of `from` to the first loop, as Done does clip by clip
    /// (0x00696C50): a row whose TransitionTo is 0 goes to the pause (row 1); `loops` is the rows' loop test and `node_of`
    /// finds the clip of a row (none ends the chain there). Whether the chain ends in a loop.
    pub fn follow(
        &mut self,
        from: i32,
        pause: AnimationNodeIndex,
        transition: impl Fn(i32) -> i32,
        loops: impl Fn(i32) -> bool,
        mut node_of: impl FnMut(i32) -> Option<AnimationNodeIndex>,
    ) -> bool {
        self.next.clear();
        let mut row = from;
        for _ in 0..4 {
            let next = match transition(row) {
                n if n > 0 => n,
                _ => PAUSE_ROW,
            };
            let node = if next == PAUSE_ROW { Some(pause) } else { node_of(next) };
            let Some(node) = node else { return false };
            let repeat = next == PAUSE_ROW || loops(next);
            self.next.push(Next {
                node,
                row: Some(next),
                repeat,
            });
            if repeat {
                return true;
            }
            row = next;
        }
        false
    }

    /// Lets a clip played beside the main one go over `blend`, as a play lets the clip before it go: its weight fades from what it
    /// has to 0 and it is stopped when out (`expire`). Not the main clip (a play replaces that).
    pub fn let_go(&mut self, player: &AnimationPlayer, node: AnimationNodeIndex, blend: Duration) {
        if self.main == Some(node) || self.releasing.contains(&node) {
            return;
        }
        let Some(active) = player.animation(node).filter(|a| !a.is_paused()) else {
            return;
        };
        let weight = active.weight();
        self.tweens
            .entry(node)
            .or_insert_with(|| WeightTween::at(weight))
            .set_linear(0.0, blend);
        self.releasing.push(node);
        self.released.push(node);
    }

    /// Whether a clip is being let go: faded out by a play after it, its weight on its way to 0 (it is stopped when out).
    pub fn is_releasing(&self, node: AnimationNodeIndex) -> bool {
        self.releasing.contains(&node)
    }

    /// An override clip's weight for this frame (set every frame). The exe blends an override over the base clips as a lerp
    /// by its weight, and gives a weight of 1 or more the override alone (the sampler 0x00549E30; the reading is DAOLib's,
    /// ANIMATION.md "layer2"). Hung flat beside the base clips in Bevy's ratio blend, its share is `w / (w + total)`, so it is
    /// given `w / (1 - w)` of the total the base clips have.
    pub fn set_override(&mut self, node: AnimationNodeIndex, weight: f32) {
        self.overrides.push((node, weight));
    }

    /// The shares of the clips played together under the main one, for this frame ([`ClipSet`]'s `shares`).
    pub fn set_shares(&mut self, shares: &[(AnimationNodeIndex, f32)]) {
        self.shares.clear();
        self.shares.extend_from_slice(shares);
    }
}

/// The weights of a set's clips from their tweens, advanced a frame (`WeightTween::Update`). Bevy's blend weighs by a ratio,
/// as the exe's does, so the weights need not total anything.
fn advance_weights(set: &mut ClipSet, player: &mut AnimationPlayer, dt: f32) {
    let main = set.main;
    let mut main_weight = 1.0;
    for (&node, tween) in set.tweens.iter_mut() {
        let weight = tween.update(dt);
        if Some(node) == main {
            main_weight = weight;
        }
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(weight.max(MIN_WEIGHT));
        }
    }
    let Some(main) = main else {
        apply_overrides(set, player);
        return;
    };
    // The clips played with the main one are weighed against its share, to total what it has.
    // With the main clip not among them, their shares are their weights.
    let main_share = set.shares.iter().find(|(n, _)| *n == main).map(|&(_, s)| s);
    for &(node, share) in set.shares.iter().filter(|(n, _)| *n != main) {
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(match main_share {
                Some(ms) => ((share / ms.max(1e-4)).min(1e4) * main_weight).max(MIN_WEIGHT),
                None => share,
            });
        }
    }
    apply_overrides(set, player);
}

/// The override clips' weights against what the base clips total (their tweens' nodes and shares).
fn apply_overrides(set: &mut ClipSet, player: &mut AnimationPlayer) {
    if set.overrides.is_empty() {
        return;
    }
    let total: f32 = set
        .tweens
        .keys()
        .copied()
        .chain(set.shares.iter().map(|&(n, _)| n))
        .collect::<std::collections::HashSet<_>>()
        .into_iter()
        .filter(|n| !set.overrides.iter().any(|&(o, _)| o == *n))
        .filter_map(|n| player.animation(n).map(ActiveAnimation::weight))
        .sum();
    for &(node, weight) in &set.overrides {
        let w = weight.clamp(0.0, 0.9999);
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(w / (1.0 - w) * total.max(MIN_WEIGHT));
        }
    }
}

/// Fades advanced and the Done rule applied, before the players advance their clips.
pub fn advance(mut sets: Query<(&mut ClipSet, &mut AnimationPlayer)>, time: Res<Time>) {
    for (mut set, mut player) in &mut sets {
        // The Done rule (0x00696C50): the main clip finished, its next played at 3.0.
        if !set.next.is_empty() && set.done(&player) {
            let mut queue = std::mem::take(&mut set.next);
            let next = queue.remove(0);
            if let Some(row) = next.row {
                set.set_row(row);
            }
            let active = set.play(&mut player, next.node, DONE_BLEND);
            if next.repeat {
                active.repeat();
            }
            set.next = queue;
        }
        advance_weights(&mut set, &mut player, time.delta_secs());
        // The shares and the overrides are asked for every frame.
        set.shares.clear();
        set.overrides.clear();
    }
}

/// The clips whose weight has gone to nothing are stopped (they leave the player); their tweens stay, at 0.
pub fn expire(mut sets: Query<(&mut ClipSet, &mut AnimationPlayer)>) {
    for (mut set, mut player) in &mut sets {
        let set = &mut *set;
        let tweens = &set.tweens;
        set.releasing.retain(|&node| {
            let out = tweens.get(&node).is_none_or(WeightTween::is_out);
            if out {
                player.stop(node);
            }
            !out
        });
    }
}

pub struct ClipSetPlugin;

impl Plugin for ClipSetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            PostUpdate,
            (
                advance
                    .before(bevy::animation::advance_animations)
                    .in_set(AnimationSystems),
                expire.after(bevy::animation::animate_targets).in_set(AnimationSystems),
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nodes() -> (AnimationNodeIndex, AnimationNodeIndex) {
        (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2))
    }

    /// A clip played over another fades the first out as the second comes in, the weights totalling 1, and the first
    /// is let go when it has no weight.
    #[test]
    fn a_play_fades_the_clip_before_it() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        advance_weights(&mut set, &mut player, 0.0);
        set.play(&mut player, b, Duration::from_secs(1)).repeat();
        advance_weights(&mut set, &mut player, 0.25);
        let (wa, wb) = (
            player.animation(a).unwrap().weight(),
            player.animation(b).unwrap().weight(),
        );
        assert!((wa - 0.75).abs() < 1e-5 && (wb - 0.25).abs() < 1e-5, "{wa} {wb}");
        advance_weights(&mut set, &mut player, 1.0);
        assert!(player.animation(a).unwrap().weight() <= MIN_WEIGHT);
        assert_eq!(set.releasing, [a]);
    }

    /// The rows follow the plays: the previous is the one before the current, also when it is asked again (0x00A5FCC0).
    /// A clip a play fades out is "releasing" until its weight is out: the movement leaves it to fade (a stop clip over the stride)
    /// instead of stopping it with the speed, which snapped the pose to the stop clip's first frame.
    #[test]
    fn a_clip_a_play_fades_is_releasing_until_out() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        assert!(!set.is_releasing(a));
        set.play(&mut player, b, Duration::from_secs(1)).repeat();
        assert!(set.is_releasing(a) && !set.is_releasing(b));
    }

    /// A clip played beside the main one and let go fades out over the blend and is stopped when out, as a play lets the clip
    /// before it go; the main clip is not let go.
    #[test]
    fn a_side_clip_let_go_fades_before_it_stops() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        player.start(b).repeat();
        set.let_go(&player, a, Duration::from_secs(1));
        assert!(!set.is_releasing(a), "the main clip is a play's to replace");
        set.let_go(&player, b, Duration::from_secs(1));
        assert!(set.is_releasing(b));
        advance_weights(&mut set, &mut player, 0.25);
        let w = player.animation(b).unwrap().weight();
        assert!((w - 0.75).abs() < 1e-5, "{w}");
    }

    #[test]
    fn the_rows_follow_the_plays() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play_row(&mut player, 1, a, Duration::ZERO);
        set.play_row(&mut player, 103, b, Duration::ZERO);
        set.play_row(&mut player, 103, b, Duration::ZERO);
        assert_eq!((set.row(), set.previous_row()), (Some(103), Some(103)));
    }

    /// The clips played with the main one are weighed against its share.
    #[test]
    fn shares_are_relative_to_the_main_clip() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        player.start(b).repeat();
        set.set_shares(&[(a, 0.5), (b, 0.25)]);
        advance_weights(&mut set, &mut player, 0.0);
        assert!((player.animation(b).unwrap().weight() - 0.5).abs() < 1e-5);
    }

    /// Done: a one-shot that is finished hands to what was asked, and what follows it queues behind; a looping clip is
    /// never done.
    #[test]
    fn done_hands_a_finished_one_shot_on() {
        let (a, b) = nodes();
        let c = AnimationNodeIndex::new(3);
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO);
        set.then(Next::once(b, Some(5)));
        set.and_then(Next::looping(c, Some(1)));
        assert!(!set.done(&player));
        player.animation_mut(a).unwrap().set_repeat(RepeatAnimation::Count(0));
        assert!(set.done(&player));
        let mut queue = std::mem::take(&mut set.next);
        let next = queue.remove(0);
        set.play(&mut player, next.node, DONE_BLEND);
        set.next = queue;
        assert_eq!((set.main(), set.handing_on()), (Some(b), true));
        set.play(&mut player, c, Duration::ZERO).repeat();
        set.then(Next::once(a, None));
        player.animation_mut(c).unwrap().set_seek_time(9.0);
        assert!(!set.done(&player));
    }

    /// A looping clip asked for again is not restarted; a one-shot is.
    #[test]
    fn a_loop_asked_again_is_a_no_op() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        player.animation_mut(a).unwrap().set_seek_time(0.5);
        let at = player.animation(a).unwrap().seek_time();
        set.play(&mut player, a, Duration::ZERO);
        assert_eq!(player.animation(a).unwrap().seek_time(), at);
        assert!(set.releasing.is_empty());
        set.play(&mut player, b, Duration::ZERO);
        player.animation_mut(b).unwrap().set_seek_time(0.5);
        set.play(&mut player, b, Duration::ZERO);
        assert_eq!(player.animation(b).unwrap().seek_time(), 0.0);
    }

    /// The chain follows TransitionTo to the first loop: 650 to its loop 652; a row with none goes to the pause; a row with
    /// no clip ends it.
    #[test]
    fn follow_walks_transition_to_the_first_loop() {
        let (pause, a) = nodes();
        let b = AnimationNodeIndex::new(3);
        let mut set = ClipSet::new();
        let transition = |r: i32| match r {
            650 => 651,
            651 => 652,
            _ => 0,
        };
        let loops = |r: i32| r == 652;
        let node_of = |r: i32| match r {
            651 => Some(a),
            652 => Some(b),
            _ => None,
        };
        assert!(set.follow(650, pause, transition, loops, node_of));
        let rows: Vec<_> = set.next.iter().map(|n| (n.row, n.repeat)).collect();
        assert_eq!(rows, [(Some(651), false), (Some(652), true)]);
        assert!(set.follow(7, pause, transition, loops, node_of));
        assert_eq!(set.next, [Next::looping(pause, Some(1))]);
        assert!(!set.follow(650, pause, transition, loops, |_| None));
    }

    /// The blend's curve (0x00A5F9C0 with `WeightTween::SetLinear` 0x00815130): the old clip's weight goes 1 to 0 and the new
    /// node's, which starts at the 0 its entry has (`WeightTween::WeightTween` 0x008150f0; `PlayNode` leaves the weight), goes
    /// 0 to 1, both linear over 1 / blend, so at blend 2.5 (0.4 s) they cross at 0.2 s and the new one has all of it at 0.4 s.
    #[test]
    fn a_blend_is_linear_both_ways_over_its_time() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        advance_weights(&mut set, &mut player, 0.0);
        set.play(&mut player, b, Duration::from_millis(400)).repeat();
        let mut seen = Vec::new();
        for _ in 0..4 {
            advance_weights(&mut set, &mut player, 0.1);
            seen.push((
                player.animation(a).unwrap().weight(),
                player.animation(b).unwrap().weight(),
            ));
        }
        for (i, (old, new)) in seen.iter().enumerate() {
            let t = 0.25 * (i + 1) as f32;
            assert!(
                (old - (1.0 - t)).abs() < 1e-4 && (new - t).abs() < 1e-4,
                "{i}: {old} {new}"
            );
        }
        assert_eq!(seen[3].1, 1.0);
    }

    /// A node keeps its weight between plays (`WeightTween` 0x008150F0, 0x00815130): one let go half way and played again
    /// starts at the half, not at what the others leave; one never played starts at 0.
    #[test]
    fn a_node_played_again_starts_at_the_weight_it_was_left_at() {
        let (a, b) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        advance_weights(&mut set, &mut player, 0.0);
        set.play(&mut player, b, Duration::from_secs(1)).repeat();
        advance_weights(&mut set, &mut player, 0.5);
        // a is at 0.5 and b at 0.5; a is asked for again over a third of a second.
        set.play(&mut player, a, DONE_BLEND).repeat();
        assert!((set.tweens[&a].weight() - 0.5).abs() < 1e-5);
        advance_weights(&mut set, &mut player, 1.0 / 6.0);
        assert!((set.tweens[&a].weight() - 1.0).abs() < 1e-5, "{:?}", set.tweens[&a]);
        // b, let go, went the same way down from its half.
        assert!(set.tweens[&b].is_out());
    }

    /// `SetLinear`: the time is the distance over the rate, so a node at 0.5 reaches 0 in half the blend; a target already
    /// reached is immediate.
    #[test]
    fn a_tween_goes_at_its_rate_from_where_it_is() {
        let mut t = WeightTween::at(0.5);
        t.set_linear(0.0, Duration::from_secs(1));
        assert!((t.update(0.25) - 0.25).abs() < 1e-6);
        assert_eq!(t.update(0.25), 0.0);
        assert!(t.is_out());
        let mut u = WeightTween::at(1.0);
        u.set_linear(1.0, Duration::from_secs(1));
        assert_eq!(u.update(0.1), 1.0);
        let mut v = WeightTween::default();
        v.set_linear(1.0, Duration::ZERO);
        assert_eq!(v.weight(), 1.0);
    }

    /// An override clip takes its weight as a share of the whole whatever the base clips total: at 0.5 against a base of 1 it
    /// has the weight of the base; at 1 it has all of it.
    #[test]
    fn an_override_is_its_weight_of_the_whole() {
        let (a, o) = nodes();
        let (mut set, mut player) = (ClipSet::new(), AnimationPlayer::default());
        set.play(&mut player, a, Duration::ZERO).repeat();
        player.start(o).repeat();
        for (base, weight, share) in [(1.0, 0.5, 0.5), (1.0, 0.0, 0.0), (0.4, 0.25, 0.25)] {
            set.tweens.get_mut(&a).unwrap().set_immediate(base);
            set.set_override(o, weight);
            advance_weights(&mut set, &mut player, 0.0);
            let (wa, wo) = (
                player.animation(a).unwrap().weight(),
                player.animation(o).unwrap().weight(),
            );
            assert!((wo / (wa + wo) - share).abs() < 1e-3, "{base} {weight}: {wa} {wo}");
            set.overrides.clear();
        }
        set.set_override(o, 1.0);
        advance_weights(&mut set, &mut player, 0.0);
        assert!(player.animation(o).unwrap().weight() > 1000.0 * player.animation(a).unwrap().weight());
    }
}
