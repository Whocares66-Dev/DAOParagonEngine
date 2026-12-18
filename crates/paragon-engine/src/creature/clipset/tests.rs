use bevy::animation::{ActiveAnimation, AnimationPlayer, RepeatAnimation};
use paragon_core::animation::clip_set::Sampling;
use paragon_core::animation::playing::PlayingRows;

use super::weights::advance_weights;
use super::*;
use crate::creature::anim::ClipKinds;
use crate::scripting::rules;
use paragon_core::math::Vec3 as CoreVec3;

/// Fixture: the row of the tests' first clip.
const ROW_A: i32 = 103;
/// Fixture: the row of the tests' second clip.
const ROW_B: i32 = 104;
/// Fixture: the row of the tests' third clip.
const ROW_C: i32 = 105;
/// Fixture: a blend of 0.4 s, the blend code 2.5.
const BLEND_TWO_AND_A_HALF: Duration = Duration::from_millis(400);

fn nodes() -> (AnimationNodeIndex, AnimationNodeIndex) {
    (AnimationNodeIndex::new(1), AnimationNodeIndex::new(2))
}

/// A creature's body as the tests play it: its clip set, and the rows its plays record (the set's on the drawing,
/// the rows on the object), each play given the rows as a system gives them.
#[derive(Default)]
struct Body {
    set: ClipSet,
    rows: PlayingRows,
}

/// A body that has played nothing, and its player.
fn body() -> (Body, AnimationPlayer) {
    (Body::default(), AnimationPlayer::default())
}

impl Body {
    fn with_table(table: std::sync::Arc<dyn Data + Send + Sync>) -> Self {
        Self {
            set: ClipSet::with_table(table),
            rows: PlayingRows::default(),
        }
    }

    fn play<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.set.play(&mut self.rows, player, row, node, blend)
    }

    fn load_saved<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        row: i32,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.set.load_saved(&mut self.rows, player, row, node, blend)
    }

    fn play_movement<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
    ) -> &'p mut ActiveAnimation {
        self.set.play_movement(&mut self.rows, player, node, blend)
    }

    fn enter_idle<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        pause: AnimationNodeIndex,
        blend: Duration,
    ) -> Option<&'p mut ActiveAnimation> {
        self.set.enter_idle(&mut self.rows, player, pause, blend)
    }

    fn play_transition<'p>(
        &mut self,
        player: &'p mut AnimationPlayer,
        node: AnimationNodeIndex,
        blend: Duration,
        next: Option<AnimationNodeIndex>,
    ) -> &'p mut ActiveAnimation {
        self.set.play_transition(&mut self.rows, player, node, blend, next)
    }

    /// The clip set's weights stepped `dt` on, no clip flagged.
    fn advance(&mut self, player: &mut AnimationPlayer, dt: f32) {
        advance_weights(&mut self.set, player, &ClipKinds::default(), dt);
    }

    fn row(&self) -> i32 {
        self.rows.current()
    }

    fn previous_row(&self) -> i32 {
        self.rows.previous()
    }

    fn next_animation(&self) -> i32 {
        self.rows.next()
    }

    fn plays(&self) -> u32 {
        self.rows.plays()
    }
}

impl std::ops::Deref for Body {
    type Target = ClipSet;

    fn deref(&self) -> &ClipSet {
        &self.set
    }
}

impl std::ops::DerefMut for Body {
    fn deref_mut(&mut self) -> &mut ClipSet {
        &mut self.set
    }
}

/// A creature restored from a save is shown in the row it was saved looping (`CCObject::LoadFromStruct` 0x00698ED0,
/// #566): its clip takes the place of the pause the creature was drawn in, and the row is both its playing and its
/// next one, the next set before the play (0x00698FDC) where a plain play leaves the pause.
#[test]
fn load_from_struct_0x00698ed0_shows_the_row_saved_looping_in_place_of_the_pause() {
    let (pause, sitting) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, PAUSE_ROW, pause, Duration::ZERO).repeat();
    set.load_saved(&mut player, ROW_B, sitting, BLEND_TWO_AND_A_HALF)
        .repeat();
    assert_eq!(set.main(), Some(sitting));
    assert_eq!((set.row(), set.next_animation()), (ROW_B, ROW_B));
    assert!(set.releasing.contains(&pause));
}

/// `AnimBase::AnimBase` (0x00A60B50) stores 0 in +0x13C and +0x144 (0x00A60C66, 0x00A60C76): a base that has played
/// nothing answers 0, the movement tree, not "none".
#[test]
fn get_playing_animation_0x006956b0_is_0_before_any_play() {
    let set = Body::default();
    assert_eq!(set.row(), MOVEMENT_ANIMATION);
    assert_eq!(set.previous_row(), MOVEMENT_ANIMATION);
}

/// The movement controller's clips are recorded as 0 (`SetCurrentAnimation` from 0x00A6A90E and 0x00A6A417), so a
/// creature walking answers 0.
#[test]
fn get_playing_animation_0x006956b0_is_0_over_the_movement_clips() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO);
    set.play_movement(&mut player, b, Duration::ZERO);
    assert_eq!(set.row(), MOVEMENT_ANIMATION);
    assert_eq!(set.previous_row(), ROW_A);
}

/// `MovementAnimController::EnterIdle` (0x00A6ABF0) over the movement tree (+0x13C 0, 0x00A6AC25) plays the pause
/// (row 1, `SetCurrentAnimation` at 0x00A6AC81): the current animation becomes the pause and the previous the
/// movement tree. A base that has played nothing is over the movement tree too (`AnimBase::AnimBase` 0x00A60C66).
#[test]
fn enter_idle_0x00a6abf0_plays_the_pause_over_the_movement_tree() {
    let (pause, b) = nodes();
    let (mut set, mut player) = body();
    assert!(set.enter_idle(&mut player, pause, Duration::ZERO).is_some());
    assert_eq!((set.row(), set.previous_row()), (PAUSE_ROW, MOVEMENT_ANIMATION));
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    set.play_movement(&mut player, b, Duration::ZERO);
    assert!(set.enter_idle(&mut player, pause, Duration::ZERO).is_some());
    assert_eq!(
        (set.row(), set.previous_row(), set.main()),
        (PAUSE_ROW, MOVEMENT_ANIMATION, Some(pause))
    );
}

/// Fixture: the tree's blend of the transition tests, a whole second.
const TREE_BLEND: Duration = Duration::from_secs(1);

/// `PlayTransition` 0x00A6A300 plays its clip from its start up to weight 1 over the tree's blend (slot 0x58 at
/// 0x00A6A388, the blend +0x50) and hands it the tree (`Transition` to 1 at 0x00A6A7B8): the clip is the one shown.
#[test]
fn play_transition_0x00a6a300_plays_its_clip_to_weight_one_over_the_trees_blend() {
    let (pause, clip) = nodes();
    let (mut set, mut player) = body();
    set.enter_idle(&mut player, pause, Duration::ZERO);
    set.play_transition(&mut player, clip, TREE_BLEND, None);
    assert_eq!(set.main(), Some(clip));
    assert!(player.is_playing_animation(clip));
    assert_eq!(set.tweens[&clip].weight(), WeightTween::START);
    set.advance(&mut player, 0.5);
    assert!((set.tweens[&clip].weight() - 0.5).abs() < 1e-5);
    set.advance(&mut player, 0.5);
    assert_eq!(set.tweens[&clip].weight(), 1.0);
}

/// 0x00A6A3AE: with the next animation (the pause, its own next after `EnterIdle`) at weight 1, over 0.999999, row
/// 0 is made current at 0x00A6A417 and again at 0x00A6A744: two plays, and row 0 the previous animation too. The
/// pause is set to 0 over the tree's blend (0x00A6A6CE, after the first call's 2.5): at half after half of it.
#[test]
fn play_transition_0x00a6a300_records_row_0_twice_over_a_pause_wholly_in() {
    let (pause, clip) = nodes();
    let (mut set, mut player) = body();
    set.enter_idle(&mut player, pause, Duration::ZERO);
    let plays = set.plays();
    set.play_transition(&mut player, clip, TREE_BLEND, None);
    assert_eq!(
        (set.row(), set.previous_row()),
        (MOVEMENT_ANIMATION, MOVEMENT_ANIMATION)
    );
    assert_eq!(set.plays(), plays + 2);
    assert!(set.is_releasing(pause));
    set.advance(&mut player, 0.5);
    assert!((set.tweens[&pause].weight() - 0.5).abs() < 1e-5);
}

/// 0x00A6A3B9: with the pause still coming in (weight 0.5) row 0 is made current once (0x00A6A744), the pause the
/// previous animation; that call's `PlayCurrentAnimation` sets it to 0 at 2.5 a second (0x00A5FBA9, the float at
/// 0x00B03B08), after the tail's set: from 0.5 it is at 0.25 a tenth of a second on, not the 0.4 of the tree's
/// blend.
#[test]
fn play_transition_0x00a6a300_fades_a_pause_not_wholly_in_at_the_left_animations_rate() {
    let (pause, clip) = nodes();
    let (mut set, mut player) = body();
    set.enter_idle(&mut player, pause, TREE_BLEND);
    set.advance(&mut player, 0.5);
    let plays = set.plays();
    set.play_transition(&mut player, clip, TREE_BLEND, None);
    assert_eq!((set.row(), set.previous_row()), (MOVEMENT_ANIMATION, PAUSE_ROW));
    assert_eq!(set.plays(), plays + 1);
    set.advance(&mut player, 0.1);
    assert!(
        (set.tweens[&pause].weight() - 0.25).abs() < 1e-4,
        "{:?}",
        set.tweens[&pause]
    );
}

/// 0x00A6A6CE: the next animation is set to 0 over the tree's blend, whichever animation is current. A one-shot
/// played over the pause leaves the pause the next animation, going out over the one-shot's second: at 0.75 the
/// tree's blend of half a second takes it (2 a second: 0.65 after 0.05 s), and the one-shot left, at 0.25, goes at
/// 2.5 a second (0.125).
#[test]
fn play_transition_0x00a6a300_sets_the_next_animation_to_0_over_the_trees_blend() {
    let (pause, one_shot) = nodes();
    let clip = AnimationNodeIndex::new(3);
    let (mut set, mut player) = body();
    set.enter_idle(&mut player, pause, Duration::ZERO);
    set.play(&mut player, ROW_B, one_shot, TREE_BLEND);
    set.advance(&mut player, 0.25);
    assert_eq!(set.next_animation(), PAUSE_ROW);
    set.play_transition(&mut player, clip, Duration::from_millis(500), Some(pause));
    assert_eq!((set.row(), set.previous_row()), (MOVEMENT_ANIMATION, ROW_B));
    set.advance(&mut player, 0.05);
    assert!(
        (set.tweens[&pause].weight() - 0.65).abs() < 1e-4,
        "{:?}",
        set.tweens[&pause]
    );
    assert!(
        (set.tweens[&one_shot].weight() - 0.125).abs() < 1e-4,
        "{:?}",
        set.tweens[&one_shot]
    );
}

/// With row 0 current (a cycle of the movement tree) no animation is left (`SetWeightById` does nothing for row 0,
/// 0x00A5C84F) and the next animation, row 0 on a base that has only moved, has no weight (`GetWeightById`
/// 0x00A5F810): one `SetCurrentAnimation` (0x00A6A744), and the cycle goes out with `Motion` over the tree's blend
/// (0x00A6A795).
#[test]
fn play_transition_0x00a6a300_over_a_movement_clip_fades_it_over_the_trees_blend() {
    let (cycle, clip) = nodes();
    let (mut set, mut player) = body();
    set.play_movement(&mut player, cycle, Duration::ZERO).repeat();
    let plays = set.plays();
    set.play_transition(&mut player, clip, TREE_BLEND, None);
    assert_eq!(
        (set.row(), set.previous_row()),
        (MOVEMENT_ANIMATION, MOVEMENT_ANIMATION)
    );
    assert_eq!(set.plays(), plays + 1);
    set.advance(&mut player, 0.5);
    assert!((set.tweens[&cycle].weight() - 0.5).abs() < 1e-5);
}

/// The animation table of the pause test: the pause row hands to [`ROW_C`], so the play's own `SetCurrentAnimation`
/// would make that the next animation.
struct PauseHandsOn;

impl Data for PauseHandsOn {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        match (table, column, row) {
            (paragon_core::tables::TABLE_ANIMATIONS, "TransitionTo", PAUSE_ROW) => Some(ROW_C),
            _ => None,
        }
    }
}

/// 0x00A6ACA8: after the pause's play `EnterIdle` stores 1 in the next animation (+0x140), whatever the table's
/// TransitionTo made of it, and with no table as well.
#[test]
fn enter_idle_0x00a6abf0_makes_the_pause_the_next_animation() {
    let (pause, _) = nodes();
    let mut player = AnimationPlayer::default();
    let mut set = Body::with_table(std::sync::Arc::new(PauseHandsOn));
    set.enter_idle(&mut player, pause, Duration::ZERO);
    assert_eq!(set.next_animation(), PAUSE_ROW);
    let mut bare = Body::default();
    bare.enter_idle(&mut player, pause, Duration::ZERO);
    assert_eq!(bare.next_animation(), PAUSE_ROW);
}

/// 0x00A6AC2C: over any animation but the movement tree (a scripted one, a cast) no pause is played, and the
/// current, previous and next animations stay as they were.
#[test]
fn enter_idle_0x00a6abf0_leaves_another_animation_playing() {
    let (pause, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, b, Duration::ZERO);
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    let before = (
        set.row(),
        set.previous_row(),
        set.next_animation(),
        set.main(),
        set.plays(),
    );
    assert!(set.enter_idle(&mut player, pause, Duration::ZERO).is_none());
    assert_eq!(
        (
            set.row(),
            set.previous_row(),
            set.next_animation(),
            set.main(),
            set.plays()
        ),
        before
    );
}

/// 0x00A6ACD5: the movement tree's clip fades to 0 over the controller's blend +0x50 as the pause takes over (it is
/// let go, stopped once out), and the pause is taken up.
#[test]
fn enter_idle_0x00a6abf0_fades_the_movement_tree_out() {
    let (pause, cycle) = nodes();
    let (mut set, mut player) = body();
    set.play_movement(&mut player, cycle, crate::scripting::performer::MOVE_BLEND);
    set.enter_idle(&mut player, pause, crate::scripting::performer::MOVE_BLEND);
    assert!(set.is_releasing(cycle));
    assert!(!set.is_releasing(pause));
    assert_eq!(set.main(), Some(pause));
}

/// `AnimBase::SetCurrentAnimation` (0x00A5FCC0, the store at 0x00A5FD05): the row asked for becomes the current
/// one, and a movement clip's play is recorded as the movement tree's row 0.
#[test]
fn set_current_animation_0x00a5fcc0_makes_the_row_asked_the_current_one() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_B, a, Duration::ZERO);
    assert_eq!(set.row(), ROW_B);
    set.play_movement(&mut player, b, Duration::ZERO);
    assert_eq!(set.row(), MOVEMENT_ANIMATION);
    set.play(&mut player, ROW_C, a, Duration::ZERO);
    assert_eq!(set.row(), ROW_C);
}

/// 0x00A5FCC0 (0x00A5FCED): the previous row becomes the one that was current before the call. A loop asked for
/// again, which `PlayCurrentAnimation` then does not replay, still has its row recorded as both current and
/// previous.
#[test]
fn set_current_animation_0x00a5fcc0_keeps_the_row_before_as_previous_even_when_asked_again() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    assert_eq!((set.row(), set.previous_row()), (ROW_A, ROW_B));
    let plays = set.plays();
    set.play(&mut player, ROW_A, a, Duration::ZERO);
    assert_eq!((set.row(), set.previous_row()), (ROW_A, ROW_A));
    assert_eq!(
        set.plays(),
        plays + 1,
        "the row is set again though the loop is not replayed"
    );
}

/// 0x00A5FCC0 ends in `PlayCurrentAnimation` (0x00A5FD8D): the row's clip becomes the main one, and the clip before
/// it is faded out over the blend.
#[test]
fn set_current_animation_0x00a5fcc0_plays_the_row_after_recording_it() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.play(&mut player, ROW_B, b, Duration::from_secs(1));
    assert_eq!((set.main(), set.row()), (Some(b), ROW_B));
    assert!(player.animation(b).is_some_and(|x| !x.is_paused()));
    assert!(set.is_releasing(a));
}

/// A clip played over another fades the first out as the second comes in, the weights totalling 1, and the first
/// is let go when it has no weight.
#[test]
fn a_play_fades_the_clip_before_it() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.advance(&mut player, 0.0);
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    set.advance(&mut player, 0.25);
    let (wa, wb) = (
        player.animation(a).unwrap().weight(),
        player.animation(b).unwrap().weight(),
    );
    assert!((wa - 0.75).abs() < 1e-5 && (wb - 0.25).abs() < 1e-5, "{wa} {wb}");
    set.advance(&mut player, 1.0);
    assert!(player.animation(a).unwrap().weight() <= crate::creature::anim::sampling::MIN_WEIGHT);
    assert_eq!(set.releasing, [a]);
}

/// The rows follow the plays: the previous is the one before the current, also when it is asked again (0x00A5FCC0).
/// A clip a play fades out is "releasing" until its weight is out: the movement leaves it to fade (a stop clip over
/// the stride) instead of stopping it with the speed, which snapped the pose to the stop clip's first frame.
#[test]
fn a_clip_a_play_fades_is_releasing_until_out() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    assert!(!set.is_releasing(a));
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    assert!(set.is_releasing(a) && !set.is_releasing(b));
}

/// A clip played once that a play fades out plays on at no weight to its end, and leaves the player then; a loop
/// faded out leaves it at once. [`Entry::FireEvents` 0x00811D10 sweeps an entry whatever its weight, so the clip's
/// Done is raised at its end, 0x00815990]
#[test]
fn a_one_shot_faded_out_plays_on_to_its_end() {
    use bevy::ecs::system::RunSystemOnce;
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO);
    set.play(&mut player, ROW_B, b, Duration::ZERO).repeat();
    let mut world = World::new();
    let entity = world.spawn((set.set, player)).id();
    let expire_now = |world: &mut World| world.run_system_once(super::expire).unwrap();
    expire_now(&mut world);
    assert!(
        world.get::<AnimationPlayer>(entity).unwrap().animation(a).is_some(),
        "stopped before its end"
    );
    assert!(world.get::<ClipSet>(entity).unwrap().is_releasing(a));
    world
        .get_mut::<AnimationPlayer>(entity)
        .unwrap()
        .animation_mut(a)
        .unwrap()
        .set_repeat(RepeatAnimation::Forever);
    expire_now(&mut world);
    assert!(
        world.get::<AnimationPlayer>(entity).unwrap().animation(a).is_none(),
        "a loop plays on"
    );
}

/// A player playing the nodes 1, 2 and 3, with nothing released yet.
fn three_playing() -> (ClipSet, AnimationPlayer, [AnimationNodeIndex; 3]) {
    let nodes = [1, 2, 3].map(AnimationNodeIndex::new);
    let mut player = AnimationPlayer::default();
    for node in nodes {
        player.start(node).repeat();
    }
    (ClipSet::new(), player, nodes)
}

/// StopClipGroup (0x00A60740) stops the group, then releases its attachments in group order.
#[test]
fn stop_clip_group_releases_exactly_the_stopped_clips_in_order() {
    for indices in [&[][..], &[0, 1], &[2, 0, 1]] {
        let (mut set, mut player, nodes) = three_playing();
        let group: Vec<_> = indices.iter().map(|&i| nodes[i]).collect();
        set.stop_clip_group(&mut player, &group);
        let mut seen = Vec::new();
        set.with_released(|released| {
            assert!(released.iter().all(|&node| !player.is_playing_animation(node)));
            seen.extend_from_slice(released);
        });
        assert_eq!(seen, group);
        assert!(set.take_released().is_empty(), "each released once");
        for node in nodes {
            assert_eq!(player.is_playing_animation(node), !group.contains(&node));
        }
    }
}

/// `StopClipGroup` on a single loop (as walk.rs stops a movement loop) adds to what a play already let go
/// (`SetWeight` 0x00A605E0): both are released, the play's first.
#[test]
fn stop_clip_group_0x00a60740_adds_to_the_clips_a_play_let_go() {
    let (a, b) = nodes();
    let c = AnimationNodeIndex::new(3);
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    player.start(c).repeat();
    set.stop_clip_group(&mut player, &[c]);
    assert_eq!(set.take_released(), [a, c]);
}

/// `AnimBase::SetWeight` (0x00A605E0, the jump at 0x00A60665): a clip let go while it has weight lets go its
/// sounds; one already out of weight (the weight read back is 0) does not.
#[test]
fn set_weight_releases_the_sounds_only_of_a_clip_with_weight() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    assert_eq!(set.take_released(), [a]);
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.take_released();
    set.tweens.get_mut(&a).unwrap().set_immediate(0.0);
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    assert!(set.take_released().is_empty(), "no weight, no release");
}

/// `AnimBase::SetWeight` (0x00A605E0, the jump at 0x00A60665): a clip set to 0 at once (no blend: `SetImmediate`)
/// reads back 0 and keeps its sounds; one faded over a blend, its weight still on, lets them go.
#[test]
fn set_weight_0x00a605e0_releases_only_a_blended_fade() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.play(&mut player, ROW_B, b, Duration::ZERO).repeat();
    assert!(
        set.take_released().is_empty(),
        "set to 0 at once: the weight read back is 0"
    );
    set.play(&mut player, ROW_A, a, Duration::from_secs(1)).repeat();
    assert_eq!(set.take_released(), [b]);
}

/// A clip played beside the main one and let go fades out over the blend and is stopped when out, as a play lets
/// the clip before it go; the main clip is not let go.
#[test]
fn a_side_clip_let_go_fades_before_it_stops() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    player.start(b).repeat();
    set.let_go(&player, a, Duration::from_secs(1));
    assert!(!set.is_releasing(a), "the main clip is a play's to replace");
    set.let_go(&player, b, Duration::from_secs(1));
    assert!(set.is_releasing(b));
    set.advance(&mut player, 0.25);
    let w = player.animation(b).unwrap().weight();
    assert!((w - 0.75).abs() < 1e-5, "{w}");
}

/// At 90 degrees walkf is still playing as the main leaf. Its footfalls and foley
/// (mh_m.cmov_wf.evt, 14 and 17) must be silent and the side leaf must follow the tree fade.
#[test]
fn sideways_strafe_keeps_the_forward_playhead_but_silences_its_marks() {
    use crate::creature::anim::sampling::marks_raised;
    use paragon_core::ai::strafe::{strafe, weights};
    let (forward, left) = nodes();
    let (mut set, mut player) = body();
    set.play_movement(&mut player, forward, Duration::from_secs(1)).repeat();
    player.start(left).repeat();
    let [f, l, ..] = weights(strafe(90.0, -1.0));
    set.set_strafe_shares(&[(forward, f), (left, l)], false);
    for elapsed in [0.25, 0.5] {
        set.advance(&mut player, 0.25);
        assert!(!marks_raised(player.animation(forward).unwrap().weight()));
        assert!((player.animation(left).unwrap().weight() - elapsed).abs() < 1e-5);
    }
    let cast = AnimationNodeIndex::new(3);
    set.play(&mut player, ROW_A, cast, Duration::from_secs(1));
    set.advance(&mut player, 0.1);
    assert!(!marks_raised(player.animation(forward).unwrap().weight()));
}

/// A change to backward movement sets the forward parent to zero but leaves the
/// forward leaf untouched (UpdateStrafeWeights 0x00A6B9B0).
#[test]
fn backward_strafe_keeps_the_forward_leafs_own_mark_gate() {
    use crate::creature::anim::sampling::marks_raised;
    let (forward, back) = nodes();
    let (mut set, mut player) = body();
    set.play_movement(&mut player, forward, Duration::ZERO).repeat();
    player.start(back).repeat();
    for previous in [0.0, 0.5] {
        set.set_strafe_shares(&[(forward, previous)], false);
        set.set_strafe_shares(&[(forward, 0.0), (back, 1.0)], true);
        set.advance(&mut player, 0.0);
        assert_eq!(
            marks_raised(player.animation(forward).unwrap().weight()),
            previous > 0.0
        );
        assert_eq!(player.animation(back).unwrap().weight(), 1.0);
    }
}

#[test]
fn walk_run_and_lean_marks_use_leaf_tweens_before_parent_weights() {
    use crate::creature::anim::sampling::marks_raised;
    use paragon_core::ai::movement::{MoveShare, MoveWeights};
    let (walk, run) = nodes();
    let lean = AnimationNodeIndex::new(3);
    let (mut set, mut player) = body();
    set.play_movement(&mut player, walk, Duration::ZERO).repeat();
    player.start(run).repeat();
    player.start(lean).repeat();
    let shares = [
        (walk, MoveShare::Walk { blended: true }),
        (run, MoveShare::Run),
        (lean, MoveShare::LeanLeft),
    ];
    for straight in [1.0, 0.0] {
        set.set_cycle_shares(
            &shares,
            MoveWeights {
                run: 1.0,
                straight,
                left: 1.0 - straight,
                right: 0.0,
            },
        );
        set.advance(&mut player, 0.0);
        assert_eq!(marks_raised(player.animation(walk).unwrap().weight()), straight > 0.0);
        assert_eq!(marks_raised(player.animation(run).unwrap().weight()), straight > 0.0);
        assert_eq!(marks_raised(player.animation(lean).unwrap().weight()), straight == 0.0);
        assert!(player.animation(walk).unwrap().weight() < 0.001);
    }
}

/// The animation table of the hand-on and loop tests: [`ROW_C`] loops, [`ROW_A`] hands to [`ROW_B`], which hands to
/// the pause.
struct HandsOn;

impl Data for HandsOn {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        match (table, column, row) {
            (paragon_core::tables::TABLE_ANIMATIONS, "Type", ROW_C) => Some(paragon_core::animation::ANIM_TYPE_LOOPS),
            (paragon_core::tables::TABLE_ANIMATIONS, "TransitionTo", ROW_A) => Some(ROW_B),
            (paragon_core::tables::TABLE_ANIMATIONS, "TransitionTo", ROW_B) => Some(PAUSE_ROW),
            _ => None,
        }
    }
}

/// A body whose plays read [`HandsOn`], and its player.
fn handing_on() -> (Body, AnimationPlayer) {
    (
        Body::with_table(std::sync::Arc::new(HandsOn)),
        AnimationPlayer::default(),
    )
}

/// Done: a one-shot that is finished hands to what was asked, and what follows it queues behind; a looping clip is
/// never done.
#[test]
fn done_hands_a_finished_one_shot_on() {
    let (a, b) = nodes();
    let c = AnimationNodeIndex::new(3);
    let (mut set, mut player) = handing_on();
    set.play(&mut player, ROW_A, a, Duration::ZERO);
    set.then(Next::once(b, ROW_B));
    set.and_then(Next::looping(c, 1));
    assert!(!set.done(&player));
    player.animation_mut(a).unwrap().set_repeat(RepeatAnimation::Count(0));
    assert!(set.done(&player));
    set.set.play_next(&mut set.rows, &mut player, None);
    assert_eq!(set.main(), Some(b));
    assert_eq!(set.row(), ROW_B);
    assert_eq!(set.next, [Next::looping(c, PAUSE_ROW)]);
    player.animation_mut(b).unwrap().set_repeat(RepeatAnimation::Count(0));
    let mut random = paragon_core::random::Randoms::default();
    let mut expected = random;
    let speed = 1.0 + ((expected.crt_rand() % 90) as f32 / 100.0 - 0.45);
    set.set.play_next(&mut set.rows, &mut player, Some(&mut random));
    assert_eq!(random, expected);
    assert_eq!(player.animation(c).unwrap().speed(), speed);
    assert_eq!(set.main(), Some(c));
    assert_eq!(set.row(), PAUSE_ROW);
    assert!(set.next.is_empty());
    set.then(Next::once(a, ROW_A));
    player.animation_mut(c).unwrap().set_seek_time(9.0);
    assert!(!set.done(&player));
}

/// A looping clip asked for again is not restarted; a one-shot is.
#[test]
fn a_loop_asked_again_is_a_no_op() {
    let (a, b) = nodes();
    let (mut set, mut player) = handing_on();
    set.play(&mut player, ROW_C, a, Duration::ZERO).repeat();
    player.animation_mut(a).unwrap().set_seek_time(0.5);
    let at = player.animation(a).unwrap().seek_time();
    set.play(&mut player, ROW_C, a, Duration::ZERO);
    assert_eq!(player.animation(a).unwrap().seek_time(), at);
    assert!(set.releasing.is_empty());
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    player.animation_mut(b).unwrap().set_seek_time(0.5);
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    assert_eq!(player.animation(b).unwrap().seek_time(), 0.0);
}

/// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0, the return at 0x00A5FA21): a looping animation asked for again in
/// its tree is not played again. Its time and weight tween stay as they were, and the clip it replaced is not faded
/// or released a second time.
#[test]
fn play_current_animation_0x00a5f9c0_a_loop_asked_again_returns_at_once() {
    let (a, b) = nodes();
    let (mut set, mut player) = handing_on();
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    set.play(&mut player, ROW_C, a, Duration::from_secs(1)).repeat();
    set.advance(&mut player, 0.25);
    player.animation_mut(a).unwrap().set_seek_time(0.5);
    set.take_released();
    let tween = set.tweens[&a];
    set.play(&mut player, ROW_C, a, BLEND_TWO_AND_A_HALF);
    assert_eq!(player.animation(a).unwrap().seek_time(), 0.5);
    assert_eq!(player.animation(a).unwrap().repeat_mode(), RepeatAnimation::Forever);
    assert_eq!(set.tweens[&a], tween, "the tween is not set again");
    assert!(set.take_released().is_empty());
    assert_eq!(set.releasing, [b]);
    assert_eq!(set.main(), Some(a));
}

/// 0x00A5F9C0: a one-shot asked for again is played from its start, and since neither the animation nor its tree
/// changed (0x00A5FAEE-0x00A5FAFA), nothing is faded: not the clip itself, not anything else.
#[test]
fn play_current_animation_0x00a5f9c0_a_one_shot_asked_again_restarts_unfaded() {
    let (_, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_B, b, Duration::ZERO);
    player.animation_mut(b).unwrap().set_seek_time(0.5);
    set.play(&mut player, ROW_B, b, Duration::from_secs(1));
    assert_eq!(player.animation(b).unwrap().seek_time(), 0.0);
    assert!(set.releasing.is_empty());
    assert!(set.take_released().is_empty());
    assert_eq!(set.tweens[&b].weight(), 1.0, "the clip keeps its weight of 1");
}

/// 0x00A5F9C0 plays the current clip at weight 1.0 (0x00A5FA4C, 0x00A5FAD3) over the blend (+0x14C): a clip never
/// played starts from its tween's start and is at 1 when the blend is over, linearly.
#[test]
fn play_current_animation_0x00a5f9c0_plays_its_clip_to_weight_one_over_the_blend() {
    let (a, _) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::from_secs(1));
    assert_eq!(set.tweens[&a].weight(), WeightTween::START);
    set.advance(&mut player, 0.5);
    assert!((set.tweens[&a].weight() - 0.5).abs() < 1e-5);
    set.advance(&mut player, 0.5);
    assert_eq!(set.tweens[&a].weight(), 1.0);
}

/// 0x00A5F9C0 with no blend curve (`SetWeightById(previous, 0.0, blend)` at 0x00A5FBA9): when the animation
/// changes, the previous clip goes to 0 over the blend from the weight it has. A clip at 0.5 is out in half the
/// blend.
#[test]
fn play_current_animation_0x00a5f9c0_fades_the_previous_clip_from_its_weight() {
    let (a, b) = nodes();
    let c = AnimationNodeIndex::new(3);
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    set.advance(&mut player, 0.5);
    set.play(&mut player, ROW_C, c, Duration::from_secs(1)).repeat();
    assert!(set.is_releasing(b));
    assert!((set.tweens[&b].weight() - 0.5).abs() < 1e-5);
    set.advance(&mut player, 0.25);
    assert!((set.tweens[&b].weight() - 0.25).abs() < 1e-5);
    set.advance(&mut player, 0.25);
    assert!(set.tweens[&b].is_out());
}

/// 0x00A5F9C0 fades the previous clip only while its tree is still among the set's (`StringList::Contains` at
/// 0x00A5FB84, the jump at 0x00A5FB8B): a previous clip no longer on the player is not faded or released.
#[test]
fn play_current_animation_0x00a5f9c0_fades_no_previous_clip_that_is_gone() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    player.stop(a);
    set.play(&mut player, ROW_B, b, Duration::from_secs(1));
    assert!(!set.is_releasing(a));
    assert!(set.take_released().is_empty());
    assert_eq!(set.main(), Some(b));
}

/// The chain follows TransitionTo to the first loop: ROW_A to its loop ROW_C; a row with none goes to the pause; a
/// row with no clip ends it.
#[test]
fn follow_walks_transition_to_the_first_loop() {
    let (pause, a) = nodes();
    let b = AnimationNodeIndex::new(3);
    let mut set = ClipSet::new();
    let transition = |r: i32| match r {
        ROW_A => ROW_B,
        ROW_B => ROW_C,
        _ => 0,
    };
    let loops = |r: i32| r == ROW_C;
    let node_of = |r: i32| match r {
        ROW_B => Some(a),
        ROW_C => Some(b),
        _ => None,
    };
    assert!(set.follow(ROW_A, pause, transition, loops, node_of));
    let rows: Vec<_> = set.next.iter().map(|n| (n.row, n.repeat)).collect();
    assert_eq!(rows, [(ROW_B, false), (ROW_C, true)]);
    assert!(set.follow(7, pause, transition, loops, node_of));
    assert_eq!(set.next, [Next::looping(pause, 1)]);
    assert!(!set.follow(ROW_A, pause, transition, loops, |_| None));
}

/// The blend's curve (0x00A5F9C0 with `WeightTween::SetLinear` 0x00815130): the old clip's weight goes 1 to 0 and
/// the new node's, which starts at the 0 its entry has (`WeightTween::WeightTween` 0x008150f0; `PlayNode` leaves
/// the weight), goes 0 to 1, both linear over 1 / blend, so at blend 2.5 (0.4 s) they cross at 0.2 s and the new
/// one has all of it at 0.4 s.
#[test]
fn a_blend_is_linear_both_ways_over_its_time() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.advance(&mut player, 0.0);
    set.play(&mut player, ROW_B, b, BLEND_TWO_AND_A_HALF).repeat();
    let mut seen = Vec::new();
    for _ in 0..4 {
        set.advance(&mut player, 0.1);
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

/// A node keeps its weight between plays (`WeightTween` 0x008150F0, 0x00815130): one let go half way and played
/// again starts at the half, not at what the others leave; one never played starts at 0.
#[test]
fn a_node_played_again_starts_at_the_weight_it_was_left_at() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.advance(&mut player, 0.0);
    set.play(&mut player, ROW_B, b, Duration::from_secs(1)).repeat();
    set.advance(&mut player, 0.5);
    // a is at 0.5 and b at 0.5; a is asked for again over a third of a second.
    set.play(&mut player, ROW_A, a, DONE_BLEND).repeat();
    assert!((set.tweens[&a].weight() - 0.5).abs() < 1e-5);
    set.advance(&mut player, 1.0 / 6.0);
    assert!((set.tweens[&a].weight() - 1.0).abs() < 1e-5, "{:?}", set.tweens[&a]);
    // b, let go, went the same way down from its half.
    assert!(set.tweens[&b].is_out());
}

/// `SetLinear`: the time is the distance over the rate, so a node at 0.5 reaches 0 in half the blend; a target
/// already reached is immediate.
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

/// The share an override clip played at `played` has of the pose: Bevy's blend of the normal layer (at
/// [`crate::creature::anim::sampling::NORMAL_LAYER_WEIGHT`]) and then the clip (`creature::anim::Layers`).
fn override_share(played: f32) -> f32 {
    played / (crate::creature::anim::sampling::NORMAL_LAYER_WEIGHT + played)
}

/// An overlay clip flagged override (#473) has its weight as its share of the pose whatever the normal clips weigh
/// (the sampler 0x00545020: `slerp(Qn, Qo, Wo)`, the normal tree a ratio of its own): at 0.5 half, at 0 none, and
/// at 1 all of it. An overlay clip with neither flag is played at its weight, a ratio of the normal tree's
/// (0x008149D0).
#[test]
fn an_override_overlay_is_its_weight_of_the_whole() {
    let (a, o) = nodes();
    let normal = AnimationNodeIndex::new(3);
    let mut kinds = ClipKinds::default();
    kinds.insert(o, Sampling::Override);
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    player.start(o).repeat();
    player.start(normal).repeat();
    for (base, weight) in [(1.0, 0.5), (1.0, 0.0), (0.4, 0.25)] {
        set.tweens.get_mut(&a).unwrap().set_immediate(base);
        advance_weights(&mut set, &mut player, &kinds, 0.0);
        apply_override(&mut player, &kinds, o, weight);
        apply_override(&mut player, &kinds, normal, weight);
        let wo = player.animation(o).unwrap().weight();
        assert!((override_share(wo) - weight).abs() < 1e-3, "{base} {weight}: {wo}");
        assert_eq!(player.animation(normal).unwrap().weight(), weight);
    }
    advance_weights(&mut set, &mut player, &kinds, 0.0);
    apply_override(&mut player, &kinds, o, 1.0);
    assert!(override_share(player.animation(o).unwrap().weight()) > 0.999);
}

#[test]
fn weapon_blend_start_fades_the_live_tween_and_keeps_marks_until_done() {
    use paragon_core::animation::clip_end::BLEND_START_WEIGHT;
    use paragon_core::game::performing::WEAPON_BLEND;

    let (main, overlay) = nodes();
    let mut kinds = ClipKinds::default();
    kinds.insert(overlay, Sampling::Override);
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, main, Duration::ZERO).repeat();
    set.play_beside(&mut player, overlay, Duration::from_secs_f32(1.0 / WEAPON_BLEND));
    advance_weights(&mut set, &mut player, &kinds, 0.2);
    assert!((set.tweens[&overlay].weight() - 0.6).abs() < 1e-6);

    set.fade_overlay(overlay);
    advance_weights(&mut set, &mut player, &kinds, 0.1);
    assert!((override_share(player.animation(overlay).unwrap().weight()) - 0.3).abs() < 1e-6);
    for _ in 0..2 {
        advance_weights(&mut set, &mut player, &kinds, 0.2);
        assert_eq!(set.tweens[&overlay], WeightTween::at(BLEND_START_WEIGHT));
        assert!(crate::creature::anim::sampling::marks_raised(
            player.animation(overlay).unwrap().weight()
        ));
        assert!(!set.is_releasing(overlay));
        assert!(set.take_released().is_empty());
    }

    set.finish_overlay(&mut player, overlay);
    assert_eq!(set.tweens[&overlay], WeightTween::at(0.0));
    assert!(player.animation(overlay).is_none());
    assert_eq!(set.take_released(), [overlay]);
    assert_eq!((set.main(), set.row()), (Some(main), ROW_A));
    assert_eq!(player.animation(main).unwrap().weight(), 1.0);
}

#[test]
fn finishing_an_overlay_during_a_fade_clears_it_before_replay() {
    let (_, node) = nodes();
    let (mut set, mut player) = body();
    set.play_beside(&mut player, node, Duration::ZERO);
    set.advance(&mut player, 0.0);
    set.fade_overlay(node);
    set.advance(&mut player, 0.1);
    set.finish_overlay(&mut player, node);
    assert_eq!(set.tweens[&node], WeightTween::at(0.0));
    assert_eq!(set.take_released(), [node]);

    set.play_beside(&mut player, node, BLEND_TWO_AND_A_HALF);
    set.advance(&mut player, 0.1);
    assert_eq!(set.tweens[&node].weight(), 0.25);
    assert!(set.take_released().is_empty());
}

/// A main clip flagged override (a row whose clip is an overlay's, played through the set) is played at its tween's
/// weight as its share of the pose, not as a ratio: risen to 1 it is the pose alone where it keys, as the exe's
/// override pass gives it (0x00545020), and no `MIN_WEIGHT` floor keeps a clip at 0 in the override list
/// (0x008149D0 adds only entries of weight above 0).
#[test]
fn a_main_clip_flagged_override_is_its_tweens_share() {
    let (a, o) = nodes();
    let mut kinds = ClipKinds::default();
    kinds.insert(o, Sampling::Override);
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.play(&mut player, ROW_B, o, Duration::from_secs(1));
    advance_weights(&mut set, &mut player, &kinds, 0.0);
    assert_eq!(player.animation(o).unwrap().weight(), 0.0, "an override at 0 is out");
    advance_weights(&mut set, &mut player, &kinds, 0.25);
    let wo = player.animation(o).unwrap().weight();
    assert!((override_share(wo) - 0.25).abs() < 1e-3, "{wo}");
    advance_weights(&mut set, &mut player, &kinds, 1.0);
    assert!(override_share(player.animation(o).unwrap().weight()) > 0.999);
}

/// Fixture: the row of the clip the stop tests' root motion holds, and its `AnimName`.
const HELD_ROW: i32 = 59;
const HELD_NAME: &str = "turnr90";

/// The Animations table's name of [`HELD_ROW`] alone.
struct HeldName;

impl Data for HeldName {
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == paragon_core::tables::TABLE_ANIMATIONS && column == "AnimName" && row == HELD_ROW)
            .then(|| HELD_NAME.to_owned())
    }
}

/// A creature holding a stop clip's root motion of [`HELD_ROW`], playing `node`; none without the install.
fn holding(world: &mut World, node: AnimationNodeIndex) -> Option<Entity> {
    let install = crate::test_support::install()?;
    let gad = crate::creature::root_motion::gad(&install, "mh_m.mov_wf_p_lfoot.ani").expect("a stop's gad");
    let motion = paragon_core::ai::movement::root_motion::Record::start(
        crate::creature::root_motion::record_clip(gad),
        CoreVec3::ZERO,
        CoreVec3::Y,
        1.0,
        1.0,
        1.0,
    )
    .of_row(HELD_ROW);
    let mut script = paragon_core::world::World::default();
    let module = script.module();
    let object = script.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "c",
        "c",
        module,
        CoreVec3::ZERO,
    );
    script.creature_mut(object).unwrap().root_motion = motion;
    rules::rules_into(world, script);
    let mut player = AnimationPlayer::default();
    player.start(node);
    Some(crate::scripting::objects::spawn_drawing(
        world,
        object,
        (ClipSet::with_table(std::sync::Arc::new(HeldName)), player),
    ))
}

/// Whether the creature's record holds a clip.
fn clip_held(world: &World, creature: Entity) -> bool {
    let object = crate::scripting::objects::drawn_id(world, creature).unwrap();
    rules::rules(world)
        .creature(object)
        .unwrap()
        .root_motion
        .is_root_motion_clip_held()
}

fn assert_stop_holding(node: AnimationNodeIndex, clip: &str, expect_held: bool) {
    let mut world = World::new();
    let Some(creature) = holding(&mut world, node) else {
        return;
    };
    stop_animation(&mut world.entity_mut(creature), clip, node);
    assert_eq!(clip_held(&world, creature), expect_held);
    assert!(
        !world
            .entity(creature)
            .get::<AnimationPlayer>()
            .unwrap()
            .is_playing_animation(node)
    );
    assert_eq!(world.get_mut::<ClipSet>(creature).unwrap().take_released(), [node]);
}

/// StopAnimation (0x00A606B0) only resets root motion held by the stopped clip.
#[test]
fn stop_animation_resets_only_matching_root_motion() {
    let (held, other) = nodes();
    for (node, name, remains) in [(held, HELD_NAME, false), (other, "pause", true)] {
        assert_stop_holding(node, name, remains);
    }
}

/// `AnimBase::StopAnimation` (0x00A606B0) on a creature with no root motion at all (the `JZ` at 0x00A606C3 to
/// 0x00A606E8): the clip is still stopped on its tree (0x00A60723) and its kept sounds let go
/// (`ReleaseClipAttachments` 0x00A603C0, 0x00A6072A); the stop of one clip leaves the other playing.
#[test]
fn stop_animation_0x00a606b0_stops_and_releases_the_clip_with_no_root_motion() {
    let (node, other) = nodes();
    let mut world = World::new();
    let mut player = AnimationPlayer::default();
    player.start(node);
    player.start(other);
    let creature = world
        .spawn((ClipSet::with_table(std::sync::Arc::new(HeldName)), player))
        .id();
    stop_animation(&mut world.entity_mut(creature), HELD_NAME, node);
    let player = world.get::<AnimationPlayer>(creature).unwrap();
    assert!(!player.is_playing_animation(node));
    assert!(player.is_playing_animation(other));
    assert_eq!(world.get_mut::<ClipSet>(creature).unwrap().take_released(), [node]);
}

/// Fixture: the frame's step, and the length of a one-shot that ends a few steps in.
const STEP: Duration = Duration::from_millis(100);
const ONE_SHOT_LENGTH: f32 = 0.25;

/// The frames at which a one-shot's end was seen: Bevy's player finished it, the world held its Done after the
/// frame's animation, and the world's pass (in `Update`) first heard it.
#[derive(Resource, Default)]
struct DoneFrames {
    now: u32,
    ended: Option<u32>,
    applied: Option<u32>,
    heard: Option<u32>,
}

/// While the world's pass runs in `Update` and the clips in `PostUpdate`, a one-shot's Done shall be applied to the
/// world in the `PostUpdate` of the frame after the one in which Bevy's player finished its clip (the set reads
/// `is_finished` before the players advance), and the world's pass shall first hear it in the frame after that.
/// Today's route, pinned for the decision on Done's: core's `clip_end` has the exe raise Done with the clip's marks
/// (#532), a frame earlier.
#[test]
fn a_one_shots_done_reaches_the_world_after_the_next_frames_world_pass() {
    use bevy::animation::AnimationPlugin;
    use bevy::time::TimeUpdateStrategy;
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, ClipSetPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(STEP))
        .init_resource::<DoneFrames>();
    // A creature whose deactivation waits on its clip's end (`OnAnimEventAnimationDone` 0x00696C50 carries it out).
    let mut script = paragon_core::world::World::default();
    let module = script.module();
    let object = script.add(
        paragon_core::world::state::object::ObjectType::Creature,
        "c",
        "c",
        module,
        CoreVec3::ZERO,
    );
    script.activity_mut(object).unwrap().deactivating = true;
    rules::rules_into(app.world_mut(), script);
    let mut clip = AnimationClip::default();
    clip.set_duration(ONE_SHOT_LENGTH);
    let clip = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    let (graph, node) = AnimationGraph::from_clip(clip);
    let graph = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, node, Duration::ZERO);
    let creature = crate::scripting::objects::spawn_drawing(
        app.world_mut(),
        object,
        (set.set, set.rows, player, AnimationGraphHandle(graph)),
    );
    let done = move |world: &paragon_core::world::World| world.activity(object).is_some_and(|o| !o.deactivating);
    app.add_systems(First, |mut frames: ResMut<DoneFrames>| frames.now += 1)
        .add_systems(Update, move |world: &mut World| {
            let heard = done(rules::rules(world));
            let mut frames = world.resource_mut::<DoneFrames>();
            if frames.heard.is_none() && heard {
                frames.heard = Some(frames.now);
            }
        })
        .add_systems(Last, move |world: &mut World| {
            let finished = world
                .get::<AnimationPlayer>(creature)
                .is_some_and(|p| p.animation(node).is_some_and(ActiveAnimation::is_finished));
            let applied = done(rules::rules(world));
            let mut frames = world.resource_mut::<DoneFrames>();
            if frames.ended.is_none() && finished {
                frames.ended = Some(frames.now);
            }
            if frames.applied.is_none() && applied {
                frames.applied = Some(frames.now);
            }
        });
    for _ in 0..8 {
        app.update();
    }
    let frames = app.world().resource::<DoneFrames>();
    let ended = frames.ended.expect("the one-shot ended");
    assert_eq!(frames.applied, Some(ended + 1), "applied in the next frame's animation");
    assert_eq!(
        frames.heard,
        Some(ended + 2),
        "heard by the world's pass a frame after that"
    );
}

#[test]
fn settled_clip_set_does_not_dirty_components() {
    #[derive(Resource, Default)]
    struct Dirty {
        sets: usize,
        players: usize,
        rows: usize,
    }
    let mut app = App::new();
    let mut time = Time::<()>::default();
    time.advance_by(Duration::from_millis(16));
    app.insert_resource(time);
    app.init_resource::<Dirty>();
    app.add_systems(
        Update,
        (
            advance,
            expire,
            |sets: Query<(), Changed<ClipSet>>,
             players: Query<(), Changed<AnimationPlayer>>,
             rows: Query<(), Changed<PlayingRows>>,
             mut dirty: ResMut<Dirty>| {
                dirty.sets = sets.iter().count();
                dirty.players = players.iter().count();
                dirty.rows = rows.iter().count();
            },
        )
            .chain(),
    );
    let (a, _) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    app.world_mut().spawn((set.set, set.rows, player));
    // First frame settles initial weights and advances the observer's change tick past spawn.
    app.update();
    app.update();
    let dirty = app.world().resource::<Dirty>();
    assert_eq!((dirty.sets, dirty.players, dirty.rows), (0, 0, 0));
}

/// Regression: Bevy's `AssetEventSystems` runs after `AnimationSystems`, so without priming new
/// `AnimationGraphHandle`s before `AnimationSystems`, newly spawned or redrawn creatures render in bind T-pose
/// for one frame. Verify the bone transform is animated on the very first `app.update()`.
#[test]
fn newly_spawned_animation_graph_poses_targets_on_first_frame() {
    use bevy::animation::{AnimatedBy, AnimationPlugin, AnimationTargetId, animated_field};
    use bevy::time::TimeUpdateStrategy;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default(), AnimationPlugin, ClipSetPlugin))
        .insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_millis(16)));

    let target = AnimationTargetId::from_name(&Name::new("ArmBone"));
    let posed = Vec3::new(1.5, -2.0, 3.25);
    let mut clip = AnimationClip::default();
    clip.add_curve_to_target(
        target,
        AnimatableCurve::new(
            animated_field!(Transform::translation),
            ConstantCurve::new(Interval::EVERYWHERE, posed),
        ),
    );
    clip.set_duration(1.0);
    let clip_handle = app.world_mut().resource_mut::<Assets<AnimationClip>>().add(clip);
    let (graph, node) = AnimationGraph::from_clip(clip_handle);
    let graph_handle = app.world_mut().resource_mut::<Assets<AnimationGraph>>().add(graph);

    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, node, Duration::ZERO).repeat();
    let creature = app
        .world_mut()
        .spawn((set.set, set.rows, player, AnimationGraphHandle(graph_handle)))
        .id();
    let bone = app
        .world_mut()
        .spawn((target, AnimatedBy(creature), Transform::default()))
        .id();

    app.update();

    assert_eq!(
        app.world().get::<Transform>(bone).unwrap().translation,
        posed,
        "newly spawned animation graph must pose bones on frame 0 (no 1-frame T-pose)"
    );
}

/// Regression: a paused main clip (e.g. from `Statue` `player.pause_all()` or `TYPE_PARALYZE`) is still active in
/// Bevy's `AnimationPlayer` and resumes on `resume_all()`. Replacing it with a new clip must mark it releasing and
/// fade/expire it out rather than orphaning it permanently at weight 1.0.
#[test]
fn replacing_a_paused_main_clip_releases_and_expires_it() {
    let (a, b) = nodes();
    let (mut set, mut player) = body();
    set.play(&mut player, ROW_A, a, Duration::ZERO).repeat();
    set.advance(&mut player, 0.0);
    player.pause_all();

    let blend = Duration::from_millis(400);
    set.play(&mut player, ROW_B, b, blend).repeat();
    assert!(
        set.is_releasing(a),
        "paused main clip must be marked releasing when replaced"
    );

    // Resuming all animations (e.g. SetCreatureIsStatue(FALSE) or paralysis end) must not leave the old clip stuck.
    player.resume_all();

    let mut app = App::new();
    app.init_resource::<Time>()
        .add_systems(Update, (advance, expire).chain());
    let entity = app.world_mut().spawn((set.set, set.rows, player)).id();
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(Duration::from_millis(500));
    app.update();

    let player = app.world().get::<AnimationPlayer>(entity).unwrap();
    assert!(
        !player.is_playing_animation(a),
        "old paused clip must be expired and removed after blend completes"
    );
    assert!(player.is_playing_animation(b), "replacement clip must remain active");
}

/// Done's Play(1, 1, 3, 0) (0x00696C50) still resumes look-at and draws once (0x0069B3D0),
/// rebases root motion (0x006958F0) and stops both rates because the row is 1 (0x006AA7E0).
#[test]
fn clip_sites_done_to_pause_runs_the_creature_play() {
    use paragon_core::world::state::object::ObjectType;
    let mut app = App::new();
    app.init_resource::<Time>().add_systems(Update, advance);
    let mut script = paragon_core::world::World::default();
    let owner = script.add(ObjectType::Creature, "a", "", script.module(), CoreVec3::ZERO);
    let partner = script.add(ObjectType::Creature, "b", "", script.module(), CoreVec3::Y);
    for (a, b) in [(owner, partner), (partner, owner)] {
        let align = script.sync_align_mut(a).unwrap();
        align.partner = Some(b);
        let record = align.record_mut();
        record.creature = Some(b);
        record.a = Some(3);
        record.b = Some(0);
        record.rate = 1.0;
    }
    script
        .creature_mut(owner)
        .unwrap()
        .root_motion
        .play(None, CoreVec3::Y, CoreVec3::Y, 1.0);
    let mut expected = *script.random();
    expected.crt_rand();
    rules::rules_into(app.world_mut(), script);
    let (gesture, pause) = nodes();
    let (mut body, mut player) = body();
    body.play(&mut player, ROW_A, gesture, Duration::ZERO);
    assert_eq!(body.next_animation(), PAUSE_ROW);
    body.then(Next::looping(pause, PAUSE_ROW));
    body.set.end_at_blend_start(gesture, &body.rows);
    crate::scripting::objects::spawn_drawing(app.world_mut(), owner, (body.set, body.rows, player));
    app.update();
    let w = rules::rules(app.world());
    assert_eq!(w.playing(owner), Some(PAUSE_ROW));
    let origin = w.creature(owner).unwrap().root_motion.origin();
    let resumes = w
        .look_at_written(owner)
        .map_or(0, paragon_core::animation::looking::LookAtWrites::resumes);
    assert_eq!(
        (
            origin,
            w.sync_rate_runs(owner),
            w.sync_rate_runs(partner),
            resumes,
            w.random() == &expected
        ),
        (CoreVec3::ZERO, false, false, 1, true)
    );
}

/// Done 0x00696C50 reads GetNextAnimation at the event, after any intervening SetNextAnimation.
#[test]
fn clip_sites_done_reads_the_latest_next_row() {
    let (mut body, mut player) = body();
    let (gesture, stale) = nodes();
    body.play(&mut player, ROW_A, gesture, Duration::ZERO);
    body.rows.set_next(ROW_B);
    body.then(Next::looping(stale, ROW_B));
    body.rows.set_next(PAUSE_ROW);
    body.set.end_at_blend_start(gesture, &body.rows);
    body.set.play_next(&mut body.rows, &mut player, None);
    assert_eq!(body.row(), PAUSE_ROW);
}

/// 0x00A5F9C0 tests the row ID even when two loop rows resolve to the same file.
/// PlayNode 0x00813D70 sets both clocks to the supplied start time on the second play.
#[test]
fn clip_sites_two_rows_sharing_a_loop_restart_it() {
    let (mut body, mut player) = body();
    let (shared, _) = nodes();
    body.play(&mut player, ROW_A, shared, Duration::ZERO)
        .repeat()
        .set_seek_time(0.5);
    body.play(&mut player, ROW_B, shared, Duration::ZERO).repeat();
    assert_eq!(player.animation(shared).unwrap().seek_time(), 0.0);
}
