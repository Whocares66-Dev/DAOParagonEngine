//! Actor advancement in file order and the work done at category crossings.

use std::borrow::BorrowMut;

use crate::math::Vec3;

use super::super::{
    OFFSET_FADE,
    actions::ActionKind,
    actor::{
        AFTER_LAST, BEFORE_FIRST, camera_target_turn, crossings, get_stage_local_orientation, get_stage_local_position,
        live, skips_when_seeking,
    },
    actor_realign::{CrossingActor, is_realign_cont_at},
    euler, faded_offset,
    follower_ani_hack::follower_realign,
};
use super::placement::{get_position, mul_stage_turn, standing, standing_from, step_update_room};
use super::{ActorState, Ctx, PlayerState, StepPositions, cross_twenty, remove_animations_not_covering, update_action};

/// `CutscenePlayer::Step` (0x007DD4C0) over the prepared substep `times`:
/// 1. snapshots each actor's pre-step position (`+0xD0`, 0x007DD59D) and clears its applied-look flag (`+0x162`);
/// 2. for each time in `times`, advances every actor in `order` (`+0x1CC`, sorted at 0x007E3F45) and publishes its
///    updated position immediately so later actors in the same substep see it;
/// 3. runs the room pass (0x007DD770) in `order`, updating each drawn actor's room where it had none or moved.
pub fn step_substeps<S: BorrowMut<ActorState>>(
    ctx: &Ctx,
    order: &[usize],
    times: &[f32],
    play_all: bool,
    positions: &mut StepPositions,
    actors: &mut [S],
    player: &mut PlayerState,
) {
    // `Step` keeps where each actor stands before its times (+0xD0, 0x007DD59D), for the room pass at its end.
    positions.before.clear();
    positions.current.clear();
    for (a, actor) in actors.iter().enumerate() {
        let state = actor.borrow();
        positions.before.push(get_position(ctx, a, state));
        positions.current.push(state.position);
    }
    // `Step` clears each actor's applied-look flag before its times (0x007DD4C0, the store of +0x162 at the
    // head of the function).
    for actor in actors.iter_mut() {
        actor.borrow_mut().realign.step();
    }
    // Each time, the actors in the player's sorted list (`Step` 0x007DD4C0 over +0x1CC, sorted at 0x007E3F45):
    // the later one's camera, subtitle and fog stand.
    for &time in times {
        for &a in order {
            let state = actors[a].borrow_mut();
            advance(ctx, a, time, play_all, &positions.current, state, player);
            // Later actors see this actor's new position, including within the same substep.
            positions.current[a] = state.position;
        }
    }
    // The room pass (0x007DD770): each actor's room found again where it has none or the step moved it.
    for &a in order {
        let state = actors[a].borrow_mut();
        step_update_room(
            ctx,
            a,
            positions.before[a],
            ctx.drawn[a],
            |at| ctx.host.room_at(at),
            state,
        );
    }
}

/// `Actor::Advance` (0x007DA1E0) at one time: every action in the actor's list in the file's order, each entered from
/// the category of the one before it (`UpdateBetweenCategories` 0x007D8610, called at 0x007DA354 before the liveness
/// test, so a live action or not), the live ones ([`super::super::actor::live`], the tests at 0x007DA382..0x007DA3D5) updated
/// with their local time (`t - start`, 0x007DA468, slot 1), and one last crossing to 0x7FFFFFFF after the list
/// (0x007DA4DC). `play_all` is the step's flag: clear (a seek), it leaves out the actions that answer true to slot 0x18
/// (the flag's nonzero test at 0x007DA3DF, the slot's call at 0x007DA40F, [`super::super::actor::skips_when_seeking`]). Only
/// the actions that set an actor's place, turn, look, camera, visibility or weapons are updated here: sounds, voices
/// and their subtitles, movies and faces are begun by the host, and an animation's clips are the host's. `positions`
/// are every actor's place as the step has it (for a camera target).
///
/// Not ported, of `Advance`:
/// - the crust's attach and show (0x007DA263..0x007DA2FD: the parent's model slots 0xDC and 0xD4 with the crust's
///   model, the crust's id pushed on the parent's +0x4F8, the crust's model shown through slot 0x9C): Paragon makes a
///   crust no model of its own (`player::bind_own_model`), the host draws it by its effects;
/// - the animation weight sum's zeroing (+0x4E4, 0x007DA1EF): the host sums its live clips' weights from zero each
///   frame;
/// - the `dt` handed to each update (0x007DA481): no update here reads it, and the starts that do (a face, a movie)
///   take theirs from the step's times (`player::starts`), as does the host's emitter sweep (`collect_bursts`);
/// - the first-update byte's store through the array's default entry (0x007DA4B6): the index is below the list's length
///   there, as it was at 0x007DA31C.
pub fn advance(
    ctx: &Ctx,
    a: usize,
    time: f32,
    play_all: bool,
    positions: &[Option<Vec3>],
    state: &mut ActorState,
    player: &mut PlayerState,
) {
    let actor = &ctx.actors[a];
    // A link holds only for the step it is updated in (it detaches at its length, and Reset detaches it).
    state.link = None;
    // `Advance` clears the offset, the skipped test and the realign flags first (0x007DA24E, 0x007DA255, 0x007DA25C).
    state.realign.advance();
    let mut from = BEFORE_FIRST;
    for (n, x) in actor.actions.iter().enumerate() {
        let to = i32::from(x.category);
        update_between_categories(ctx, a, (from, to), time, positions, state, player);
        from = to;
        if live(x.start, x.stop, time) && (play_all || !skips_when_seeking(x.kind_type)) {
            update_action(ctx, a, n, time, state, player);
            // The update done, the action is no longer on its first (`Advance` stores 0 at +0x14, 0x007DA4AA).
            state.updated.insert(n);
        }
    }
    update_between_categories(ctx, a, (from, AFTER_LAST), time, positions, state, player);
}

/// `UpdateBetweenCategories` (0x007D8610) from one category to another: the crossing of 20 (the gads), then that of 50
/// (the camera target's re-aim and the conversation's offset).
pub fn update_between_categories(
    ctx: &Ctx,
    a: usize,
    (from, to): (i32, i32),
    t: f32,
    positions: &[Option<Vec3>],
    state: &mut ActorState,
    player: &mut PlayerState,
) {
    let (gads, offset) = crossings(from, to);
    if gads {
        // `UpdateFollowerAniHack` (0x007D6140, called at 0x007D863B) for an actor with a pose (+0x450, the file's, as
        // [`super::super::actor::follower_pose_end`] reads it): with a transition clip named and no length yet it takes the
        // clip's (0x007D6179-0x007D622C), a clip of no length or none in the tree emptying the name, so the loop takes
        // over at once (0x007D6241-0x007D6259); it drops the clips not covering the time (`RemoveAnimationsNotCovering`
        // CALL 0x007D6279) and leaves its look-at flags ([`super::super::follower_ani_hack::follower_realign`]). The clips it
        // plays are the host's ([`super::super::follower_ani_hack::follower_pose_step`]).
        if ctx.actors[a].pose.is_some() {
            if state.pose.length == 0.0
                && state.pose.transition
                && let Some(length) = ctx.transition_clip[a]
            {
                state.pose.length = length;
                if length == 0.0 {
                    state.pose.transition = false;
                }
            }
            remove_animations_not_covering(ctx, a, state, t);
            let loop_now = !(state.pose.entering && t < state.pose.start)
                && (state.pose.start + state.pose.length <= t || !state.pose.transition);
            if loop_now && state.pose.entering {
                // The loop's offset zeroed once an entering clip is named (0x007D6460).
                state.pose.offset = 0.0;
            }
            let reset = follower_realign(
                t,
                &state.pose,
                state.pose_loop_begun,
                ctx.has_look_at[a],
                &mut state.realign,
            );
            state.reset_to_neutral_due |= reset;
            state.pose_loop_begun |= loop_now;
        }
        cross_twenty(ctx, a, state);
        // `ResetClipGads` (CALL 0x007D8650): every clip record's applied travel reset, so only an undo in the step that
        // applied it takes anything back.
        state.applied.clear();
        // The look-at's part of the crossing (0x007D865E to 0x007D871F): for an actor with a look-at (a creature or a
        // figure), the neutral reset from a previous pose (0x007D866F to 0x007D86B7), then for a head tracking the
        // flags at the cut's start and by `RealignCont`, then `RealignOrientation`, whose placement is due.
        let actor = &ctx.actors[a];
        let (mut has_headtracking, mut realign_cont_at) = (false, false);
        for x in &actor.actions {
            if x.kind_type == ActionKind::Headtracking as u8 {
                has_headtracking = true;
                realign_cont_at |= is_realign_cont_at(x.realign_continue, x.start, x.stop, t);
            }
        }
        let crossed = state.realign.crossing(
            t,
            CrossingActor {
                has_look_at: ctx.has_look_at[a],
                has_headtracking,
                realign_cont_at,
                // +0x454 and +0x458 as the bind left them (`UpdatePoseTransition` 0x007CE490, `ApplyFollowerAniHack`
                // 0x007E33C0).
                pose: state.pose.pose,
                previous_pose: state.pose.previous,
            },
        );
        state.reset_to_neutral_due |= crossed.reset_to_neutral;
        state.realign_due |= crossed.realign;
    }
    if offset {
        cross_fifty(ctx, a, t, positions, state, player);
    }
}

/// The crossing of category 50 (`UpdateBetweenCategories` 0x007D8610 from 0x007D8740, once per step per actor).
///
/// An actor with a camera target (+0x80) is turned toward it first (0x007D8740..0x007D87F0): the unit vector to the
/// target's place in the stage's frame gives its yaw and pitch, its roll kept from its own stage-local turn, and that
/// is its turn (`SetStageLocalOrientation`, [`super::super::actor::camera_target_turn`]), before the offset below turns it
/// further (the offset's multiply is after the re-aim's store, 0x007D8811). Both places and the turn are the models'
/// ([`standing`]): an actor or a target no action has placed yet stands where it was bound or drawn. A target id no
/// actor has (`FindActorById` null, 0x007D8769) leaves the turn.
///
/// Then for the active camera actor of a line's cut (0x007D8816..0x007D8904): the conversation's offset (+0x80) becomes
/// the offset the cut began with (the player's +0x180, copied from the conversation by `MakeLineCutscene`, 0x007F0B19)
/// faded by `1 - t / 3` while `t <= 3` (the cut's time), and the actor is turned by it, `cur x FromYawPitchRoll(v)`
/// (0x007D88BE); past 3 s it is 0. A shake of kind 1 adds to it after this only where its category is 50 or more.
pub fn cross_fifty(
    ctx: &Ctx,
    a: usize,
    t: f32,
    positions: &[Option<Vec3>],
    state: &mut ActorState,
    player: &mut PlayerState,
) {
    let (stage_at, stage_turn) = ctx.stage;
    // The target found by its id (`FindActorById` 0x007D0470, kept at +0x84): where it stands as the step has it.
    let target = ctx.actors[a]
        .camera_target
        .and_then(|id| ctx.actors.iter().position(|x| x.id == id))
        .map(|i| standing_from(ctx, i, positions[i], None).0);
    if let Some(target) = target {
        // Both places through `GetStageLocalPosition` (CALLs 0x007D8774 and 0x007D8780), the roll from the actor's own
        // stage-local turn (CALL 0x007D87D3): the model's, as [`standing`] reads them.
        let (own, current) = standing(ctx, a, state);
        let local = |world: Vec3| get_stage_local_position(world, stage_at, stage_turn);
        let turn = camera_target_turn(
            local(own),
            local(target),
            get_stage_local_orientation(current, stage_turn),
        );
        state.orientation = Some(stage_turn * turn);
    }
    if !ctx.conversation || player.camera_id != Some(ctx.actors[a].id) {
        return;
    }
    player.offset = Vec3::ZERO;
    if t <= OFFSET_FADE {
        let v = faded_offset(ctx.incoming, t);
        // The stage-local turn (`GetStageLocalOrientation` CALL 0x007D88CE, the model's: [`standing`]) times the
        // offset's (`Multiply` CALL 0x007D88D9, the local turn first), set back by `SetStageLocalOrientation` (CALL
        // 0x007D88E4).
        mul_stage_turn(ctx, a, state, euler(v.x, v.y, v.z));
        player.offset += v;
    }
}
