//! A creature's clip set: what the exe's animation set (AnimBase) holds, in Bevy's terms, in place of Bevy's
//! `AnimationTransitions` (review of #368, finding 3; #385).
//!
//! It owns which clip is the main one, the rows (the animation table's, AnimBase +0x13C the current, +0x144 the previous,
//! +0x140 the next, the clip's TransitionTo), the fades of the clips let go (a weight tweened to 0 at a rate: the exe's
//! per-node weight target and rate), the shares of the clips played together under the main one, and the one Done rule.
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

/// A clip being let go: its weight, which goes to 0 at `rate` a second.
#[derive(Clone, Copy, Debug)]
struct Fade {
    weight: f32,
    rate: f32,
    node: AnimationNodeIndex,
}

/// A creature's clip set; on the entity of its [`AnimationPlayer`].
#[derive(Component, Default, Clone, Debug)]
pub struct ClipSet {
    main: Option<AnimationNodeIndex>,
    fades: Vec<Fade>,
    /// The current row (AnimBase +0x13C) and the previous (+0x144).
    row: Option<i32>,
    previous: Option<i32>,
    /// The next clip (+0x140, the TransitionTo), taken when the main clip is done.
    next: Vec<Next>,
    /// The shares of the clips played together under the main one (a walk and a run, the run's lean), by node: each is
    /// weighed relative to the main clip's share so that all total what the fades leave. Set every frame by the movement.
    shares: Vec<(AnimationNodeIndex, f32)>,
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
        if let Some(old) = self.main.replace(node)
            && let Some(active) = player.animation_mut(old)
            && !active.is_paused()
        {
            self.fades.push(Fade {
                weight: active.weight(),
                rate: 1.0 / blend.as_secs_f32().max(1e-6),
                node: old,
            });
        }
        // Fading away from this clip is cancelled: the end of the fade would stop the clip played.
        self.fades.retain(|f| f.node != node);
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

    /// The shares of the clips played together under the main one, for this frame ([`ClipSet`]'s `shares`).
    pub fn set_shares(&mut self, shares: &[(AnimationNodeIndex, f32)]) {
        self.shares.clear();
        self.shares.extend_from_slice(shares);
    }
}

/// The weights of a set's clips from its fades, as Bevy's greedy layers give them: the newest fade takes what it wants and
/// the rest is shared down to the main clip, which has what is left, so the weights total 1.
fn advance_weights(set: &mut ClipSet, player: &mut AnimationPlayer, dt: f32) {
    let mut remaining = 1.0;
    for fade in set.fades.iter_mut().rev() {
        fade.weight = (fade.weight - fade.rate * dt).max(0.0);
        let Some(active) = player.animation_mut(fade.node) else {
            continue;
        };
        active.set_weight(fade.weight * remaining);
        remaining -= active.weight();
    }
    let Some(main) = set.main else { return };
    if let Some(active) = player.animation_mut(main) {
        active.set_weight(remaining);
    }
    // The clips played with the main one are weighed against its share, to total what it has.
    // With the main clip not among them, their shares are their weights.
    let main_share = set.shares.iter().find(|(n, _)| *n == main).map(|&(_, s)| s);
    for &(node, share) in set.shares.iter().filter(|(n, _)| *n != main) {
        if let Some(active) = player.animation_mut(node) {
            active.set_weight(match main_share {
                Some(ms) => (share / ms.max(1e-4)).min(1e4) * remaining,
                None => share,
            });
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
        // The shares are asked for every frame.
        set.shares.clear();
    }
}

/// The fades that ended are stopped (their clips leave the player).
pub fn expire(mut sets: Query<(&mut ClipSet, &mut AnimationPlayer)>) {
    for (mut set, mut player) in &mut sets {
        set.fades.retain(|f| {
            let over = f.weight <= 0.0;
            if over {
                player.stop(f.node);
            }
            !over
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
    /// leaves the set when it has no weight.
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
        assert_eq!(player.animation(a).unwrap().weight(), 0.0);
        assert_eq!(set.fades.len(), 1);
    }

    /// The rows follow the plays: the previous is the one before the current, also when it is asked again (0x00A5FCC0).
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
        assert!(set.fades.is_empty());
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
}
