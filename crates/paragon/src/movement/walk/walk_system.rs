//! The walk: each walker moved along its route a frame, the controller's move, the move's blend weights.

use crate::creature::clipset::ClipSet;
use crate::creature::root_motion::RootMotion;
use crate::movement::transition::{ClipMotions, stop_clip_travel_left, stop_trigger_guard};
use crate::movement::walk::Grid;
use crate::movement::walk::grid_overlay::Route;
use crate::movement::walk::start_stop::{
    clear_transition, distance_to_end, enter_start, enter_stop, hands_back_to_pause, move_nodes, next_animation_clip,
    played_seconds, stop_row_of, transition_clip,
};
use crate::vector::ToCore;
use crate::vector::ToGlam;
use crate::world::level::{ClipTree, Install, Walker};
use bevy::prelude::*;
use paragon_core::ai::movement::transition::{
    EndsIn, Held, Kind, NoMotion, TurnClip, end_transition, enter_turn_in_place, restarts_start, turn_row,
};
use paragon_core::ai::movement::{
    FollowPathInput, Motion, MoveFlags, MoveShare, compute_move_flags, controller_ms, follow_path, move_rate,
    step_length, step_position,
};

/// The walkers a clip event reaches, with the creature each is.
pub(super) type EventWalkers<'w, 's> =
    Query<'w, 's, (&'static mut Walker, Option<&'static crate::scripting::ScriptObject>)>;

/// The walker of the creature raising a clip event, where the event reaches its anim controller
/// (`MovementController::OnAnimEvent` 0x00A631F0, [`paragon_core::ai::movement::on_anim_event`]): a creature not drawn drops it.
pub(super) fn reached_walker<'a>(
    walkers: &'a mut EventWalkers,
    world: &crate::scripting::ScriptWorld,
    entity: Entity,
) -> Option<Mut<'a, Walker>> {
    let (walker, object) = walkers.get_mut(entity).ok()?;
    object
        .is_some_and(|o| paragon_core::ai::movement::on_anim_event(&world.0, o.0))
        .then_some(walker)
}

/// A creature along its path as the engine's movement controller takes one (`MovementController::Update` 0x00A644E0,
/// from `CCCreature::UpdateMovement` 0x006BB890; DAOLib dev/ANIMATION.md, "Movement animation" and "Transition clips"):
/// - its state ([`Motion`]): moving while it has a path, stopping (3) as its path ends, turning (4) when it stands with a
///   facing to turn to, else idle;
/// - its speed eases toward its walking or running speed (apr_base's Game_WalkSpeed, Game_RunSpeed) at 8 m/s², jumps to
///   it when the way turns against the way it was going, and while a start clip plays (`UpdateSpeed` 0x00A635D0); it is
///   0 at once when it stops;
/// - its facing turns by the fast turn (`TurnTowardMovement` 0x00A63B20, core's `frame_turn`) in every state but idle and in
///   a move only while it has a way: toward its way, toward the way it was going while it stops, toward the facing asked
///   while it stands turning; the anim controller reads the facing the frame began with; a model looks along its +y at a
///   facing of 0;
/// - a run set off from a standstill out of combat plays its start clip (`EnterStart` 0x00A6AE30), begun again for the
///   run's when the target speed turns to a run's in the clip's first quarter second (`UpdateMotion` 0x00A6BD80); a run's
///   path ending plays the stop clip its clips last named (`FollowPath` 0x00A64350, `EnterStop` 0x00A6AD50), forgotten
///   when the move turns between forward and backward (`UpdateMotion`'s head); a standing turn over 30 degrees out of
///   combat plays the turn clip (`EnterTurnInPlace` 0x00A6AFF0): each carried by its root motion
///   (creature/root_motion.rs), which alone places and turns the creature while it holds (0x006BB9CA..0x006BBB55: the
///   controller's place is dropped, and its turn too unless the clip has no turn of its own); a new move cuts a stop or a
///   turn at once (`UpdateMotion` 0x00A6BD80). A walk has none: it sets off with its cycle and stops dead, the pause fading
///   in;
/// - its walk cycle plays at its speed over the speed the cycle covers at its own rate (Game_WalkSpeed over
///   Anim_WalkSpeed, 1 for the humanoids), and stops with it;
/// - its place is its capsule controller's (0x006B6880, 0x006B2220: `Ground::controller_step`, core's movement/controller.rs):
///   the step taken toward its way, stopped or turned by walls, placeables and other creatures, its z the floor the
///   capsule stands on; the grid's height only where the level has no collision; a creature standing with no move or
///   turn is not moved, its z kept (#177);
/// - no creature moves while the world is held (a cutscene): the mover is the creature update's
///   (0x006BB9CA), which the held world does not run (`World::update_held`); a cut's actors move by its tracks.
pub(super) fn walk(
    mut commands: Commands,
    time: Res<Time>,
    grid: Option<Res<Grid>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut walkers: Query<
        (
            Entity,
            &mut Transform,
            &mut Walker,
            Option<&mut AnimationPlayer>,
            Option<&mut ClipSet>,
            Option<&crate::scripting::performer::Performer>,
            Option<&crate::scripting::ScriptObject>,
            Option<&mut RootMotion>,
            Option<&ClipTree>,
            Option<&crate::creature::update_gate::UpdateGate>,
            Has<crate::movement::follow::Controlled>,
        ),
        Without<crate::conversation::cutscene::Acting>,
    >,
    mut script: ResMut<crate::scripting::ScriptWorld>,
    install: Option<Res<Install>>,
    mut motions: ResMut<ClipMotions>,
    mut camera: Option<ResMut<crate::camera::GameCamera>>,
) {
    let Some(grid) = grid else { return };
    if script.0.world_held() {
        return;
    }
    let data = install
        .as_deref()
        .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
    let frame_dt = time.delta_secs();
    // Where each drawn creature stands this frame, kept as each walker moves: the obstacles of the walkers after it.
    let mut positions: std::collections::HashMap<u32, paragon_core::math::Vec3> = walkers
        .iter()
        .filter_map(|(_, at, _, _, _, _, object, _, _, _, _)| object.map(|o| (o.0, at.translation.core())))
        .collect();
    for (
        entity,
        mut at,
        mut walker,
        mut player,
        mut transitions,
        performer,
        object,
        mut root,
        tree,
        gate,
        controlled_here,
    ) in &mut walkers
    {
        // `CCCreature::ThrottleUpdate` (0x006A5200): a throttled frame skips the movement controller (slot 0x110 of slot
        // 0x160), a passing one is given all the time since the last (creature/update_gate.rs).
        let Some(gated_dt) = crate::creature::update_gate::UpdateGate::dt(gate, frame_dt) else {
            continue;
        };
        // The controller's time is whole milliseconds, the fraction lost (`CCCreature::UpdateMovement` 0x006BB890, 0x006BB8B0:
        // `ftol(dt x 1000)`): its speed, its turn and its lean take this and no other.
        let ms = controller_ms(gated_dt);
        // The byte +0x74 (`CCCreature::SetVisible`) `SetDesiredFacing` 0x00A638B0 reads with the root-motion clip held.
        let drawn = object.is_some_and(|o| paragon_core::world::objects::scene::controller_drawn(&script.0, o.0));
        // A driven controller steps along its desired direction (`MovementController::Update` 0x00A644E0: `StepPosition` where
        // +0xF4 is set, `FollowPath` where not); the drive has no path.
        let drive = walker.driving().glam();
        let mut moving = walker.next < walker.path.len() || drive.is_some();
        let here = at.translation.truncate();
        // The path's points over the ground, for the follower (`AdvanceAlongPath` 0x00A63F40).
        let points: Vec<paragon_core::math::Vec2> = if drive.is_some() {
            Vec::new()
        } else {
            walker.path.iter().map(|p| p.xy()).collect()
        };
        // #34: its run (speed and cycle) where its move runs and it has one, else its walk.
        let run = walker.running && walker.run.is_some();
        // With a move target in combat (`GetSpeed` 0x00A63120: the combat flag +0xF9 and hasMoveTarget +0xF8) the speed is
        // apr_base's Game_CbtStrFSpeed, else the combat or the exploring one.
        let in_combat = performer.is_some_and(|p| p.in_combat());
        let strafe = if in_combat && walker.move_target.is_some() {
            walker.strafe
        } else {
            None
        };
        let table_speed = walker.table_speed(in_combat);
        // The speed wanted (`GetSpeed` 0x00A63120): the table's plus the follow's catch-up (the offset +0xDC, for a follower
        // out of the camera's view, `PartyFollow::SetCatchUp`), times the movement rate effects' multiplier (+0xD4).
        let pace = object.map_or(table_speed, |o| {
            paragon_core::ai::movement::get_speed(&script.0, o.0, table_speed)
        });
        let mut clip_of = |row: i32| transition_clip(&mut motions, install.as_deref(), performer, tree, row);
        // A clip played this frame: its root motion starts from where the creature is now, and the controller's step is
        // dropped (the anim update runs inside the controller's, before the creature update places it: 0x006BBA30).
        let mut began = false;
        // The clip a held transition played, when it ended this frame: the main clip a creature may be left on.
        let mut ended_clip = None;

        // The clip held ended: run out, or cut by a stop of its own (the anim controller's Done, `EndTransition`).
        if let Some(held) = walker.held
            && root.is_none()
        {
            walker.held = None;
            ended_clip = Some(held.node);
            debug!(
                "transition {:?} row {} ended at {:.3?}, facing {:.1}",
                held.kind,
                held.row,
                at.translation,
                walker.facing()
            );
            // The mode the transition ends into (`EndTransition` 0x00A6BF70): a start's the loops, a stop's or a turn's the pause.
            match end_transition(held.kind) {
                // Its run takes up where a clip's MvmtSetOffset said (`StartLeafClips` 0x00A69AD0).
                EndsIn::Motion if walker.motion == Motion::Moving => {
                    if let (Some(p), Some(player), Some(transitions)) =
                        (performer, player.as_deref_mut(), transitions.as_deref_mut())
                        && let Some((cycle, rate)) = p.cycle(walker.running)
                    {
                        let phase = walker.leaf_phase.restart(false, 0.0, 0.0).unwrap_or(0.0);
                        transitions
                            .play_movement(player, cycle, crate::scripting::performer::MOVE_BLEND)
                            .repeat()
                            .set_speed(rate)
                            .set_seek_time(phase);
                    }
                }
                // A path that ended under the start stops now (mode 2 with state 3: mode 8).
                EndsIn::Motion => {
                    if walker.motion == Motion::Stopping {
                        let remaining = distance_to_end(&walker, at.translation);
                        let stop = clip_of(stop_row_of(&walker)).map(|s| (s, remaining));
                        began = enter_stop(
                            &mut commands,
                            entity,
                            &mut walker,
                            &at,
                            stop,
                            performer,
                            player.as_deref_mut(),
                            transitions.as_deref_mut(),
                        );
                    }
                }
                // Back to the pause, unless something else has taken the creature's clip meanwhile.
                EndsIn::Idle => {
                    if walker.motion == Motion::Stopping {
                        walker.end_stop(drawn, false);
                    }
                    if let (Some(p), Some(player), Some(transitions)) =
                        (performer, player.as_deref_mut(), transitions.as_deref_mut())
                        && transitions.main() == Some(held.node)
                    {
                        // `EnterIdle` (0x00A6ABF0): the pause over the movement tree (+0x13C 0, 0x00A6AC81).
                        if let Some(pause) =
                            transitions.enter_idle(player, p.pause, crate::scripting::performer::MOVE_BLEND)
                        {
                            pause.repeat();
                        }
                    }
                }
            }
        }

        // A stop asked from outside ([`Walker::stop`]): the stop clip the last Update named plays now, its distance the -1 of
        // Update's head and so its scale 1 (the controller's remaining distance is not read to reach the anim: INFERRED, #169).
        if std::mem::take(&mut walker.stop_pending) && walker.motion == Motion::Stopping && walker.held.is_none() {
            let stop = clip_of(stop_row_of(&walker)).map(|s| (s, -1.0));
            began |= enter_stop(
                &mut commands,
                entity,
                &mut walker,
                &at,
                stop,
                performer,
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
        }

        // A new move cuts a stop or a turn at once: its clip and its root motion (`UpdateMotion` from mode 8 or 0x10 to
        // the start, `PlayTransition`'s reset of the clip held, 0x00A6A2B0).
        if moving && matches!(walker.motion, Motion::Stopping | Motion::Turning) {
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            walker.set_state(Motion::Idle);
        }

        // The anim controller in mode 4, a start clip held from an earlier frame, as `UpdateMotion` (0x00A6BD80) finds it this
        // frame: only from that mode is the start begun again below (a start set off this frame took the mode-1 branch).
        let start_held = walker.motion == Motion::Moving && walker.held.is_some_and(|h| h.kind == Kind::Start);

        // Setting off: the controller's state 1 (the move update's `SetMoving`, 0x007A93D0), the stop clip named forgotten.
        // Its start clip is the anim controller's, entered after the speed's step below.
        let setting_off = moving && walker.motion == Motion::Idle;
        if setting_off {
            walker.set_off();
        }

        // A standing turn (state 4, `SetDesiredFacing` 0x00A638B0, `paragon_core::ai::movement::set_desired_facing`: the angle
        // over 0.999999 degrees, the controller idle and not drawn with a root-motion clip held): out of combat, over 30
        // degrees, its turn clip at a rate that makes it last angle / 120 s, its turn made the angle. The facing asked is
        // held until the controller is idle and free to take it (the walker asks again each frame where the exe's callers
        // ask on their own steps); once faced it is dropped.
        if !moving && walker.motion == Motion::Idle {
            let held_clip = root.as_deref().is_some_and(RootMotion::is_root_motion_clip_held);
            // `EnterTurnInPlace` (0x00A6AFF0): the angle and side of the desired facing the ask wrote.
            if let Some(turn) = walker.ask_turn(drawn, held_clip) {
                let degrees = turn.degrees;
                if let Some(row) = turn_row(degrees, turn.left)
                    && let (Some((node, gad, _)), Some(player), Some(transitions)) =
                        (clip_of(row), player.as_deref_mut(), transitions.as_deref_mut())
                {
                    // The rate and yaw scale core's `enter_turn_in_place` gives of the clip's gob track; the combat byte
                    // (+0x6C) the combat tree's, as the anim controller's input below takes it.
                    let TurnClip { rate, yaw_scale } = enter_turn_in_place(
                        &crate::creature::root_motion::GadClip(gad.clone()),
                        degrees,
                        in_combat && walker.strafe.is_some(),
                    );
                    debug!("turn row {row}: {degrees:.1} degrees, rate {rate:.3}, yaw x{yaw_scale:.3}");
                    commands.entity(entity).insert(
                        RootMotion::start(gad, at.translation, walker.orientation, 1.0, yaw_scale, rate).of_row(row),
                    );
                    let next = next_animation_clip(transitions, performer);
                    transitions
                        .play_transition(player, node, crate::scripting::performer::MOVE_BLEND, next)
                        .set_speed(rate);
                    walker.held = Some(Held {
                        kind: Kind::Turn,
                        row,
                        node,
                    });
                    began = true;
                }
            }
        }

        // The speed: toward the walking (or running) speed while there is a way to go; at once while a start clip plays;
        // 0 at once when it stops or stands. A mover in state 1 whose path was dropped by a retarget (`StopMovement(false)`,
        // 0x006A9430, flag 3 of the move update 0x007A9130) has no way to go for the updates its new search takes: the
        // controller's Update (0x00A644E0) calls FollowPath, which calls UpdateSpeed (0x00A635D0), only with a path
        // point, so the speed it had is kept and the new path goes on from it, not from a standstill.
        // `FollowPath` (0x00A64350) asks its anim controller (+0x74: a creature with an animation player) for the stop's guard
        // (`StopTriggerGuard` 0x00A6ACF0) and the stop clip's travel left (`StopClipTravelLeft` 0x00A636B0) before it calls
        // `UpdateSpeed`, so with the speed the last frame left.
        let following = moving && walker.motion == Motion::Moving && drive.is_none();
        let (guard, travel_left) = match (following, install.as_deref(), player.as_deref()) {
            (true, Some(install), Some(anim)) => (
                Some(stop_trigger_guard(&install.0, tree, in_combat, &walker)),
                stop_clip_travel_left(&install.0, tree, in_combat, &walker, Some(anim)),
            ),
            _ => (None, 0.0),
        };
        // `UpdateSpeed` (0x00A635D0), before this frame's step sets the move direction and the desired facing: the dot of last
        // frame's two, which the drive and the follower give one vector, is 1, so a reversal (W then S) changes no speed. A
        // start held from an earlier frame gives the pace at once; the frame that sets off climbs.
        walker.step_speed(moving, pace, ms, drawn);
        // The target speed given to the anim controller (`PushAnimInput` 0x00A63520 -> `SetInput` 0x00A6B180), last frame's
        // kept beside it.
        let previous_target = walker.push_anim_target();
        // A start clip held from an earlier frame (the anim controller in mode 4) as the path's stop is tested below.
        let starting = walker.held.is_some_and(|h| h.kind == Kind::Start);
        // The distance to the path's end as the step begins (`FollowPath`'s `DistanceToEnd`, the anim input's +0x130).
        let remaining_at_step = distance_to_end(&walker, at.translation);
        // A run out of combat climbs slower: `MovementController::SlopeFactor` 0x00A63450 (from `FollowPath` 0x00A64350, or
        // `StepPosition` 0x00A63D50) is the ground's slope under its facing, its step and the speed the animation is given times
        // it (core's `MovementController::slope_factor`: reset to 1 at each call and cut only in state 2 out of combat); a frame
        // the controller does not step in leaves the last (`PushAnimInput` 0x00A63520 multiplies the speed by it whatever the
        // state).
        let slope_kept = walker.slope;
        // `StepLength` (0x00A63100) of the speed `UpdateSpeed` has just set, and `SlopeFactor`'s answer for it: the step.
        let length = step_length(walker.speed, ms);
        let step = if moving && walker.motion == Motion::Moving {
            let normal = ground
                .as_deref()
                .and_then(|g| g.ground_height(at.translation.to_array()))
                .map_or(Vec3::Z, |hit| Vec3::from_array(hit.normal));
            // `FollowPath`'s heading is the creature's facing; `StepPosition`'s the desired direction it steps along.
            let heading = drive.unwrap_or_else(|| walker.orientation.xy().glam());
            walker.slope_factor(length, normal.core(), heading.extend(0.0).core(), in_combat)
        } else {
            length
        };
        let slope = walker.slope.unwrap_or(1.0);
        // The combat tree's (the anim controller's combat byte +0x6C): its run is not the exploring tree's.
        let combat =
            performer.is_some_and(|p| p.exploring.as_ref().and_then(|s| s.run).map(|(node, _)| node) != walker.run);

        // The step along the way, toward its next waypoint: the movement controller's target for the frame, which the
        // creature's controller then moves it toward (0x006B6880); the stop's band tested first (`FollowPath`), against
        // the straight distance left before the step.
        let mut stopped = false;
        let (next, reaches) = if moving && walker.motion == Motion::Moving {
            match drive {
                // `StepPosition` (0x00A63D50, core's `step_position`): the position moves by `StepLength` (0x00A63100: speed x
                // the frame's ms x 0.001) times `SlopeFactor` (0x00A63450, `slope_factor`, called with the desired direction,
                // +0x80, as its heading) along the desired direction; no waypoint is reached, and what the step meets (a wall,
                // a creature) is the capsule controller's below. With a move target the desired facing is `SetDesiredFacing`'s
                // (0x00A638B0) of the direction to it from the position stepped to (`DirectionToTarget` 0x00A63770).
                Some(direction) => {
                    let z = at.translation.z;
                    let move_target = walker.move_target;
                    let stepped = step_position(here.core(), direction.core(), step, |position| {
                        move_target.map(|target| {
                            let from = position.extend(z);
                            let f = paragon_core::scripting::commands::Functions::new(
                                &mut script.bypass_change_detection().0,
                            );
                            paragon_core::ai::strafe::direction_to_target(
                                from,
                                paragon_core::ai::strafe::aim_point(&f, target, from),
                            )
                        })
                    });
                    if let Some(facing) = stepped.desired_facing {
                        walker.desired_facing = facing.extend(0.0);
                    }
                    (stepped.position.glam(), false)
                }
                // `FollowPath` (0x00A64350, core's `follow_path`): the stop's band first; then, while there is a distance left,
                // `AdvanceAlongPath` (0x00A63F40) steps along the path by `StepLength` times the slope factor and gives the
                // direction, blended into the last one; its normalised copy is the move direction (+0x80), and the desired
                // facing is `SetDesiredFacing`'s (0x00A638B0) of the direction to the move target where the controller has one
                // (`DirectionToTarget` 0x00A63770), else of the direction. A path new to the follower (its first call, which
                // only a frame that steps makes) takes its aim whole.
                None => {
                    let first = walker.path.first().copied();
                    let fresh = walker.followed != first;
                    let from = at.translation.core();
                    let target_direction = walker.move_target.map(|target| {
                        let f =
                            paragon_core::scripting::commands::Functions::new(&mut script.bypass_change_detection().0);
                        paragon_core::ai::strafe::direction_to_target(
                            from,
                            paragon_core::ai::strafe::aim_point(&f, target, from),
                        )
                    });
                    let follow = follow_path(FollowPathInput {
                        remaining: distance_to_end(&walker, at.translation),
                        guard,
                        travel_left,
                        here: here.core(),
                        path: &points,
                        next: walker.next,
                        // The path's stop radius (`MovementPath` +0x90): no writer is known, the exe's object is not cleared
                        // (core's `aim_along_path`).
                        stop_radius: 0.0,
                        step: length,
                        slope,
                        previous: walker.move_dir,
                        fresh: fresh || walker.move_dir == paragon_core::math::Vec2::ZERO,
                        target_direction,
                    });
                    stopped = follow.stop;
                    match follow.step {
                        Some(followed) => {
                            walker.followed = first;
                            walker.move_dir = followed.move_dir;
                            walker.desired_facing = followed.desired_facing.extend(0.0);
                            // `SlopeFactor` (0x00A63450) leaves 1 on the frame the band stopped the controller.
                            walker.slope = Some(followed.slope);
                            (followed.position.glam(), followed.passed)
                        }
                        // `SlopeFactor` is not called: the factor of the last frame that stepped stays.
                        None => {
                            walker.slope = slope_kept;
                            (here, false)
                        }
                    }
                }
            }
        } else {
            (here, false)
        };
        if moving && walker.motion == Motion::Moving && drive.is_none() {
            let remaining = distance_to_end(&walker, at.translation);
            let stop = clip_of(stop_row_of(&walker));
            // `SetState(3)`: by the stop's band (0x00A643E6) or by `AdvanceAlongPath`'s done (0x00A644B4), whether or not a
            // waypoint was passed.
            if stopped {
                // State 3: the path done, speed 0, the heading kept for the fast turn. A start clip under way is let end
                // first while it is locked (its event 23, `MvmtLock`, until its 24 keeps mode 4 from the stop, `UpdateNoMotion`
                // 0x00A6BCC0); one not locked is cut for the stop below. A path that ends in the frame it sets off plays no
                // stop: the anim controller is still in its idle (mode 1), where `UpdateNoMotion` enters none, and no start,
                // the state 3 giving no move flags (`Update` 0x00A6BF00).
                walker.stop_at_end();
                if !starting && !setting_off {
                    began |= enter_stop(
                        &mut commands,
                        entity,
                        &mut walker,
                        &at,
                        stop.map(|s| (s, remaining)),
                        performer,
                        player.as_deref_mut(),
                        transitions.as_deref_mut(),
                    );
                }
                // With a clip its root motion carries the creature the rest of the way; without one the controller's
                // own step puts it at the path's end (`AdvanceAlongPath` 0x00A63F40).
                if began || starting {
                    walker.finish_path();
                }
                moving = walker.next < walker.path.len();
            }
        }

        // The frame's turn, at the end of `FollowPath` (0x00A644C4) or `StepPosition` (0x00A63DF4), or for a stop or a standing
        // turn at the update's head (core's `frame_turn`): toward the way, toward the way it was going while it stops, toward
        // the facing asked while it turns. It goes to the frame, which the creature takes after the update; the anim
        // controller's update below reads the facing the update began with.
        let aim = walker.move_target.filter(|_| strafe.is_some()).map(|target| {
            let f = paragon_core::scripting::commands::Functions::new(&mut script.bypass_change_detection().0);
            // The frame's position, which the step has written its target to before the turn is called with the frame
            // (`StepPosition` 0x00A63DD1 then 0x00A63DF4, `FollowPath` 0x00A64476 then 0x00A644C4); a frame with no step has
            // the creature's.
            let from = next.extend(at.translation.z).core();
            paragon_core::ai::strafe::direction_to_target(from, paragon_core::ai::strafe::aim_point(&f, target, from))
        });
        // `TurnTowardMovement` (0x00A63B20) with a move target faces `DirectionToTarget` (0x00A63770: the target's strike point
        // from the frame's position), whichever way it steps; else the desired facing (+0x8C), which `FollowPath` set from the
        // blended heading, the drive from its facing and the standing ask from the facing asked.
        let turned = walker.frame_turn(aim, ms);

        // The anim controller's `UpdateMotion` (0x00A6BD80), run by its `Update` (0x00A6BF00) after the step with a motion bit
        // in the flags: in state 1 or 2, the speed above 0 (`ComputeMoveFlags` 0x00A6A0B0). Each start reads the move
        // direction the step has just left (core's `start_clip`).
        if walker.motion == Motion::Moving {
            // From mode 1 (`SetMode(4)`, `EnterStart` 0x00A6AE30): a run out of combat plays its start by the angle to its
            // way; else (a walk, a fight) its cycle.
            if setting_off {
                began |= enter_start(
                    &mut commands,
                    entity,
                    &mut walker,
                    &at,
                    remaining_at_step,
                    pace,
                    &mut clip_of,
                    performer,
                    player.as_deref_mut(),
                    transitions.as_deref_mut(),
                );
            }
            // A start under way begun again for a run (0x00A6BDB1..0x00A6BDF5): the start clip played less than a quarter
            // second and the target speed a run's this frame but not the last, as a walk set off and turned to a run at once.
            // With the start held in state 1 or 2 the speed is the target at once (`UpdateSpeed` 0x00A635D0 in mode 4), a
            // run's above 0, so the flags carry the forward or backward bit (a strafe, +0x6F, holds no start: `EnterStart`
            // ends it at once). `SetMode(4, 0)` from mode 4: `PlayTransition` (0x00A6A300) clears the clip held
            // (`ClearTransition` 0x00A6A2B0), `OnEnterStartMode` (0x00A6B710) forgets the stop clip named and the loops' phase,
            // and `EnterStart` takes the run's start by this frame's way.
            if start_held
                && let Some(held) = walker.held.filter(|h| h.kind == Kind::Start)
                && restarts_start(
                    paragon_core::animation::animation_time_ms(played_seconds(player.as_deref(), held.node)),
                    previous_target,
                    walker.anim_target_speed,
                    walker.run_speed,
                )
            {
                debug!("start row {} begun again for a run at {:.3?}", held.row, at.translation);
                clear_transition(
                    &mut commands,
                    entity,
                    &mut walker,
                    &mut root,
                    player.as_deref(),
                    transitions.as_deref_mut(),
                );
                walker.enter_start_mode();
                began |= enter_start(
                    &mut commands,
                    entity,
                    &mut walker,
                    &at,
                    remaining_at_step,
                    pace,
                    &mut clip_of,
                    performer,
                    player.as_deref_mut(),
                    transitions.as_deref_mut(),
                );
            }
        }

        // The anim controller's `UpdateNoMotion` (0x00A6BCC0, core's `MovementController::update_no_motion`) where its `Update`
        // (0x00A6BF00) finds no motion bit: in states 0 and 3, which give no move flags (`anim_move_flags`), with an anim
        // controller (an animation player, as `update_anim_controller` asks). Its standing turn is the ask above, its fade
        // `set_move_weights` below and its stop from the loops the stop entered above; the transitions it ends are here.
        let no_motion = (player.is_some() && matches!(walker.motion, Motion::Idle | Motion::Stopping))
            .then(|| walker.update_no_motion(in_combat && walker.strafe.is_some(), &MoveFlags::NONE));
        let cut = walker.held;
        // A start clip (mode 4) the controller no longer moves under falls to a stop unless the clip has locked it (`+0x6E`
        // set by event 23 until event 24): the start is cut where the creature is and the stop clip played (`SetMode(8)` ->
        // `EnterStop` 0x00A6AD50, from mode 4). A tap of a key shorter than the clip's first moments is a stop, not a whole
        // start.
        if no_motion == Some(NoMotion::Stop) && cut.is_some_and(|h| h.kind == Kind::Start) && root.is_some() {
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            let remaining = distance_to_end(&walker, at.translation);
            let stop = clip_of(stop_row_of(&walker)).map(|s| (s, remaining));
            began |= enter_stop(
                &mut commands,
                entity,
                &mut walker,
                &at,
                stop,
                performer,
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            );
            walker.finish_path();
            moving = false;
        }
        // A stop or turn clip (mode 8 or 0x10) held while the controller has gone to state 0 (a walk dropped, a turn's command
        // ended, a creature not drawn that ended its stop or turn at once) is let go for the pause (`SetMode(1)`:
        // `OnEnterIdleMode` 0x00A6B6C0, `ClearTransition` 0x00A6A2B0 then `EnterIdle` 0x00A6ABF0, whose pause plays only over
        // the movement's own clip).
        if no_motion == Some(NoMotion::Idle)
            && let Some(held) = cut.filter(|h| matches!(h.kind, Kind::Stop | Kind::Turn))
        {
            clear_transition(
                &mut commands,
                entity,
                &mut walker,
                &mut root,
                player.as_deref(),
                transitions.as_deref_mut(),
            );
            if let (Some(p), Some(player), Some(transitions)) =
                (performer, player.as_deref_mut(), transitions.as_deref_mut())
                && transitions.main() == Some(held.node)
                && let Some(pause) = transitions.enter_idle(player, p.pause, crate::scripting::performer::MOVE_BLEND)
            {
                pause.repeat();
            }
        }

        // A standing turn ends once the frame's turn has faced it, its clip done or the creature not drawn
        // (`MovementController::Update`, 0x00A645B3..0x00A645FD). A clip begun this frame holds its root motion from the next.
        let root_clip_held = began || root.as_deref().is_some_and(RootMotion::is_root_motion_clip_held);
        let frame_facing = turned.unwrap_or(walker.orientation);
        walker.end_turn_when_faced(drawn, root_clip_held, frame_facing);
        // A stop ends once the anim controller has left its stop (mode 8, state 3 to 0), at once for a creature not drawn
        // (`MovementController::Update` 0x00A64575..0x00A645A1). Its `SetDesiredFacing` (0x00A645A1) makes its own test of the
        // root-motion clip held (0x00A6397A..0x00A63987): another clip's (a swing's) holds the turn off.
        let transition_held = walker.held.is_some() || began;
        if walker.stop_over(drawn, transition_held) {
            walker.end_stop(drawn, root_clip_held);
            // The controller's mode 1 (`EndTransition` 0x00A6BF70, `0xA6BCC0`: a stop with no clip is a crossfade to the idle,
            // the Motion tree to 0 and the base idle back to 1) is the controller's own, whoever moved the creature: a
            // follower's follow has no command whose arrival would play the pause.
            if let (Some(pause), Some(player), Some(clips)) = (
                performer.map(|p| p.pause).or(walker.pause),
                player.as_deref_mut(),
                transitions.as_deref_mut(),
            ) && hands_back_to_pause(clips.main(), pause, &move_nodes(&walker, ended_clip))
            {
                // `EnterIdle` (0x00A6ABF0): the pause over the movement tree (+0x13C 0, 0x00A6AC81).
                if let Some(pause) = clips.enter_idle(player, pause, crate::scripting::performer::MOVE_BLEND) {
                    pause.repeat();
                }
            }
        }

        // Entering idle or stop resets the run's lean controller (0x00A6ABF0, 0x00A6AD50 call 0x00A6E200).
        if matches!(walker.motion, Motion::Idle | Motion::Stopping) {
            walker.lean.reset();
        }

        // The capsule is moved only while the movement controller has a state (#177): the creature
        // update calls the controller 0x00A644E0 (at 0x006BB9CA) and moves the capsule (0x006B6880, at
        // 0x006BBA39) only when it answers true, and it answers false in state 0 (its +0xF0), a
        // creature with no move or turn. A creature standing so keeps its z as placed or loaded.
        let controlled = walker.controlled(moving);
        // `CCCreature::UpdateMovement` (0x006BB890) tells the camera rig of the controlled creature's walk: the controller
        // answering false (state 0 with its anim controller still active) clears the trail, answering true with path points
        // and not driven (+0xB24) starts its half second's countdown (camera trail, `paragon_core::camera::Trail`).
        if controlled_here && let Some(camera) = camera.as_deref_mut() {
            if controlled {
                if !walker.path.is_empty() && !walker.driven {
                    camera.rig.trail.arm();
                }
            } else if walker.held.is_some() {
                camera.rig.trail.clear();
            }
        }
        // What the snap's search reads (`MovementController::IsMoving` 0x00A630E0, World::moving): kept without waking what
        // watches the world. A way given and not yet stepped counts, as it does for `controlled`: the exe's state is set
        // as the way is given.
        if let Some(object) = object {
            let world = &mut script.bypass_change_detection().0;
            if moving || walker.is_moving(world.movement_enabled(object.0), drawn) {
                world.moving.insert(object.0);
            } else {
                world.moving.remove(&object.0);
                world.move_direction.remove(&object.0);
            }
        }
        let cycle = if run { walker.run } else { walker.walk };

        // The move flags (`ComputeMoveFlags` 0x00A6A0B0) of the anim controller's input (`PushAnimInput` 0x00A63520, each frame
        // after the controller's step, whatever clip plays): the turn bits are on while the desired facing is not the facing;
        // the strafe's bits and weight come with a move target in combat (+0x6F). The input's height is kept for the next
        // frame's (`SetInput` 0x00A6B180). The input pushed and the anim controller's `Update` (0x00A6BF00) run by core's
        // `update_anim_controller` (`UpdateAnimController` 0x00A63CE0): a creature with no animation player has no anim
        // controller, and nothing is pushed or updated. The anim controller's combat byte (+0x6C) is the combat tree's: in
        // combat with the strafe clips.
        let combat_tree = in_combat && walker.strafe.is_some();
        let input = walker.update_anim_controller(player.is_some(), at.translation.z, combat_tree);
        let flags = input.as_ref().map(compute_move_flags);

        // The walk and run cycles (animmove, the engine's movement tree): both play at one rate
        // from the speed, and weigh in by it: the run as speed over Game_RunSpeed once the speed is
        // past the walk speed, the walk as the rest, so a creature accelerating passes through the
        // two. The pause stops while they play; a start clip holds them back until it ends. The cycles weighed by the tree's
        // weights are recorded afresh each frame the controller runs.
        walker.move_shares.clear();
        if let (Some(mut player), Some((input, flags))) = (
            player.filter(|_| !walker.held.is_some_and(|h| h.kind == Kind::Start)),
            input.zip(flags),
        ) {
            // The speed the anim controller's readers take is the input's (+0x134, as `PushAnimInput` 0x00A63520 gave it
            // after the controller's step: the speed and the slope factor as the step left them).
            let anim_speed = input.speed;
            // The combat movement tree's strafe leaves weigh by the angle between the move direction and the facing while a
            // move target holds (`ComputeMoveFlags` 0x00A6A0B0, `UpdateStrafeWeights` 0x00A6B9B0, `UpdatePlayRate` 0x00A6B5D0:
            // the rate is the speed over Anim_CbtStrFSpeed); the run and walk cycles are let go.
            let strafing = strafe.is_some() && walker.speed > 0.01;
            let walking = walker.speed > 0.01 && cycle.is_some() && strafe.is_none();
            let rate = move_rate(
                anim_speed,
                (walker.walk_speed, walker.clip_speed),
                (walker.run_speed, walker.run_clip_speed),
            );
            // A cycle the set is fading out (the main clip a transition clip took over from, `ClipSet::play`) is left to fade over
            // the blend, not stopped with the speed: the controller fades `Motion` out at its blend while the `Transition` clip
            // fades in (0x00A6B6C0, DAOLib dev/ANIMATION.md "Movement animation"), so a stop clip's first frames are drawn over
            // the stride, not over a bare pose.
            let fading =
                |node: AnimationNodeIndex, clips: Option<&ClipSet>| clips.is_some_and(|c| c.is_releasing(node));
            // The weights follow the speed, not the run flag (`UpdateMotionWeights` 0x00A6B7A0: Run = `ComputeRunBlend` of the
            // speed, Walk the rest): a run that drops to a walk (state 2 to 1) slows at 8 m/s^2 and its run cycle fades out over
            // the slowdown, the walk's fading in, not a pop. In combat the tree's one run leaf takes all (blend 1) whatever the
            // flag, which the old rule kept.
            // `UpdateMotionWeights` (0x00A6B7A0, `paragon_core::ai::movement::motion::update_motion_weights`): `paramRun` the run blend of
            // the speed and the flags (0 while backward); for a forward move out of combat `walkf` and `runf` 1 - |lean| and the
            // lean's sides, each set by name beside `paramRun` (Paragon's shares weigh the lean's by the run's weight).
            // `ComputeRunLean` (0x00A6A9A0, core's `compute_run_lean`) answers with the lean controller only out of combat, with
            // both lean clips, at the run speed (`IsRunSpeed` 0x00A69C70 of the animation's speed, the slope's cut included) and
            // with no strafe bit, else 0; the lean is also reset on entering idle and stop (EnterIdle 0x00A6ABF0, 0x00A6AD50).
            let lean_clips = walker.run_lean.is_some();
            let (walk_speed, run_speed) = (walker.walk_speed, walker.run_speed);
            let heading = walker.orientation.xy();
            let lean = &mut walker.lean;
            let set = paragon_core::ai::movement::motion::update_motion_weights(
                &flags,
                combat,
                anim_speed,
                walk_speed,
                run_speed,
                || {
                    paragon_core::ai::movement::motion::compute_run_lean(
                        lean,
                        lean_clips,
                        combat,
                        &flags,
                        (anim_speed, run_speed),
                        ms,
                        heading,
                    )
                },
            );
            if set.reset_lean {
                walker.lean.reset();
            }
            // In combat the tree's one run leaf takes all (blend 1) whatever the flag; a creature with a walk alone walks.
            let blended =
                walker.walk.is_some() && walker.run.is_some() && walker.walk != walker.run && (run || !combat);
            let run_target = if flags.backward || blended || run { set.run } else { 1.0 };
            // The controller's `SetNodeWeight`s at 4 a second (blend 4.0, 0x00ADEF1C; core's `MoveTweens`), each a tween the
            // tree steps every frame (`step_move_weights`): a lean collapsing or a run dropping to a walk fades over the quarter
            // second, its clip playing on while it has weight. A weight not set this frame (a move not forward sets no `runf`;
            // one in combat no lean) goes on to the target it last had. A creature not walking sets none (a stop, mode 8); idle
            // with the tree faded zeroes them (`DeactivateWhenFaded` 0x00A69DF0), and the next walk begins at its targets.
            walker.set_move_weights(walking, run_target, set.run_forward, set.run_lean);
            // The weights as the tree has them now, before this frame's step: a clip is played while its weight or the one
            // it was just given is above 0.
            let now = walker
                .weights
                .as_ref()
                .map(paragon_core::ai::movement::MoveTweens::weights)
                .unwrap_or_default();
            let (left_target, right_target) = set.run_lean.unwrap_or((0.0, 0.0));
            // The cycles' shares (they total 1 while leaning) are the tree's weights after its step, which
            // `step_move_weights` gives the clip set from what is recorded here. The clip set weighs the others relative to
            // the main clip's, which the fades leave what they leave (ClipSet::set_shares; the exe's own weights are
            // absolute; review of #368, finding 2). The strafe's leaves are not the tree's tweens and go in as they are.
            let mut shares: Vec<(AnimationNodeIndex, f32)> = Vec::new();
            let mut phase: Option<f32> = None;
            // The loops still playing when the creature no longer walks: the group `StopLeafClips` (0x00A69AA0) stops. A loop
            // out of weight while the creature walks on is only stopped: the exe plays it on at no weight and calls no
            // `StopClipGroup`, so its sounds are kept.
            let mut leaves: Vec<AnimationNodeIndex> = Vec::new();
            if let Some((left_node, right_node)) = walker.run_lean {
                for (node, weight, share) in [
                    (left_node, now.left.max(left_target), MoveShare::LeanLeft),
                    (right_node, now.right.max(right_target), MoveShare::LeanRight),
                ] {
                    if walking && weight > 0.0 {
                        if !player.is_playing_animation(node) {
                            player.play(node).repeat();
                        }
                        if let Some(active) = player.animation_mut(node) {
                            active.set_speed(rate);
                            walker.move_shares.push((node, share));
                        }
                    } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                        if walking {
                            player.stop(node);
                        } else if !leaves.contains(&node) {
                            leaves.push(node);
                        }
                    }
                }
            }
            let run_weight = now.run.max(run_target);
            for (node, share) in [(walker.walk, MoveShare::Walk { blended }), (walker.run, MoveShare::Run)] {
                let Some(node) = node else { continue };
                let wanted = walking
                    && (Some(node) == cycle || (blended && (Some(node) != walker.run || run || run_weight > 0.0)));
                if wanted {
                    if !player.is_playing_animation(node) {
                        // The loops restart together, at the phase a clip's event 26 left (`StartLeafClips` 0x00A69AD0).
                        let at =
                            *phase.get_or_insert_with(|| walker.leaf_phase.restart(false, 0.0, 0.0).unwrap_or(0.0));
                        player.play(node).repeat().set_seek_time(at);
                    }
                    if let Some(active) = player.animation_mut(node) {
                        active.set_speed(rate);
                        walker.move_shares.push((node, share));
                    }
                } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                    if walking {
                        player.stop(node);
                    } else if !leaves.contains(&node) {
                        leaves.push(node);
                    }
                }
            }
            // The movement over, its loops stop together as `StopLeafClips` (0x00A69AA0) stops the tree's leaves, the sounds
            // their events kept let go (`StopClipGroup` 0x00A60740).
            if !leaves.is_empty() {
                match transitions.as_deref_mut() {
                    Some(clips) => clips.stop_clip_group(&mut player, &leaves),
                    None => {
                        for &node in &leaves {
                            player.stop(node);
                        }
                    }
                }
            }
            if let Some(set) = walker.strafe {
                // `UpdateStrafeWeights` (0x00A6B9B0) reads the flags' strafe bits and weight (`ComputeMoveFlags` 0x00A6A0B0: the
                // angle between the move direction, +0xF0, and the facing).
                let weights = paragon_core::ai::strafe::weights(flags.strafe());
                // `UpdatePlayRate` (0x00A6B5D0) with the strafe byte set: `ComputePlayRate` (0x00A6AA70) of the input's speed
                // over Anim_CbtStrFSpeed (+0x28, 0x00A6AA7F), its two speeds the one combat speed (+0x38) and so no span.
                let strafe_pair = (set.speed, set.clip_speed);
                let strafe_rate = move_rate(anim_speed, strafe_pair, strafe_pair);
                if strafing && let Some(clips) = transitions.as_deref_mut() {
                    // The first leaf is the main clip: the others weigh against it (`ClipSet`'s shares).
                    if clips.main() != Some(set.nodes[0]) {
                        clips
                            .play_movement(&mut player, set.nodes[0], crate::scripting::performer::MOVE_BLEND)
                            .repeat();
                    }
                }
                for (i, (&node, weight)) in set.nodes.iter().zip(weights).enumerate() {
                    if strafing && (weight > 0.0 || i == 0) {
                        if !player.is_playing_animation(node) {
                            player.play(node).repeat();
                        }
                        if let Some(active) = player.animation_mut(node) {
                            active.set_speed(strafe_rate);
                            shares.push((node, weight));
                        }
                    } else if player.is_playing_animation(node) && !fading(node, transitions.as_deref()) {
                        // Out of the strafe: the controller fades the tree's leaves out at its blend as the movement
                        // tree's are (0x00A6B6C0; `ClipSet::let_go`, as a stop clip's play lets the stride go), the main
                        // clip back to the cycle that moves it, the others let go beside it.
                        if let Some(clips) = transitions.as_deref_mut() {
                            if i == 0
                                && clips.main() == Some(node)
                                && let Some(cycle) = cycle
                            {
                                clips
                                    .play_movement(&mut player, cycle, crate::scripting::performer::MOVE_BLEND)
                                    .repeat()
                                    .set_speed(rate);
                            } else {
                                clips.let_go(&player, node, crate::scripting::performer::MOVE_BLEND);
                            }
                        } else {
                            player.stop(node);
                        }
                    }
                }
            }
            // The pause stops while walking. A creature that carries out commands (the hero) has
            // its pause back from them, not from here: its cast, its swing, its stance are not to be
            // stood over by the pause.
            if let Some(pause) = walker.pause {
                if walking || strafing {
                    player.stop(pause);
                } else if performer.is_none() && !player.is_playing_animation(pause) {
                    player.play(pause).repeat();
                }
            }
            if let Some(clips) = transitions.as_deref_mut() {
                clips.set_shares(&shares);
            }
        }

        // The creature takes the frame's facing after the update (`CCCreature::UpdateMovement` 0x006BB890). While a clip holds
        // it, the turn is handed to its root motion (used where the clip has no turn of its own).
        let held_now = root.is_some() || began;
        if let Some(turned) = turned {
            match root.as_deref_mut().filter(|r| r.is_root_motion_clip_held()) {
                // With a root-motion clip held (0x006BBA22) the controller's turn goes to the root motion where the clip has
                // no turn of its own (`HasGobYaw` 0x006BBA83, `AddRotation` 0x006BBB2A), the turn as an angle, the shorter way.
                Some(root) => root.turn_by(paragon_core::math::angle::wrap_degrees(
                    turned.to_angle() - walker.facing(),
                    -paragon_core::math::angle::HALF_TURN,
                    paragon_core::math::angle::HALF_TURN,
                )),
                // None held (none, or a lunge's): the frame's facing is the creature's orientation (`SetOrientation`
                // 0x00694CE0, called at 0x006BBA45).
                None if !began => {
                    walker.orientation = turned;
                    at.rotation = crate::vector::yaw_rotation(walker.orientation);
                }
                None => {}
            }
        } else if !moving
            && matches!(walker.motion, Motion::Idle | Motion::Moving)
            && !held_now
            && object.is_some_and(|o| !script.0.is_frozen(o.0))
        {
            // A facing set at once while it stands, or while its walk is done and the state not yet (an attacker's turn to its
            // target, attack.rs), is drawn too.
            let facing = crate::vector::yaw_rotation(walker.orientation);
            if at.rotation.angle_between(facing) > 1e-3 {
                at.rotation = facing;
            }
        }

        // Passed where [`follow`] says, whatever the controller made of the step (a clip's root motion too).
        // `AdvanceWaypoint` (0x00A63E10) moves the index on and at the last waypoint refuses (0x00A63E4A); the refusal is the
        // path's end (`AdvanceAlongPath` answers `done` at the last waypoint), which this walker marks by its index
        // past the path.
        if reaches {
            walker.pass_waypoint();
        }
        // A clip holds the creature: its root motion places it, not the controller.
        if !controlled || held_now {
            continue;
        }
        let feet = match (&ground, object) {
            // Its controller (0x006B1ED0's capsule, by its appearance and whether it is in the active party): walls,
            // placeables and the other creatures stop it or turn it along them, and its place is the capsule's.
            (Some(g), Some(o)) => controller_move(
                g,
                script.bypass_change_detection(),
                data.as_ref().map(|d| d as &dyn paragon_core::world::game::Data),
                o.0,
                &positions,
                at.translation,
                next,
                &mut walker,
                gated_dt,
            ),
            // A walker outside the script world (a level shown alone) takes the ray.
            (Some(g), None) => next.extend(g.walk_height([here.x, here.y, at.translation.z], [next.x, next.y])),
            (None, _) => {
                let (row, column) = grid.0.cell_of(next.core());
                next.extend(grid.0.height(row, column))
            }
        };
        // The controller's move direction (+0x80, creature+0xAB0), which the snap's NearestFree search negates: the step just
        // taken, kept when the creature did not move.
        let stepped = (feet - at.translation).truncate();
        at.translation = feet;
        if let Some(o) = object {
            positions.insert(o.0, feet.core());
            if stepped.length_squared() > 1e-10 {
                script
                    .bypass_change_detection()
                    .0
                    .move_direction
                    .insert(o.0, stepped.core());
            }
        }
    }
}

/// A creature's step to `next` by its controller (0x006B6880, from the creature update 0x006BBA30; the move of
/// PATHFINDING.md, "How a walking creature gets its z"): walls, placeables and the other creatures stop it or turn it
/// along them, and its place is the capsule's, its z the floor the capsule stands on. The walk's step is this, and so is a
/// root motion's for a victim (creature/root_motion.rs, `ApplyRootMotion` 0x006A3150's vtable 0x11c).
pub(crate) fn controller_move(
    ground: &crate::movement::ground::Ground,
    script: &mut crate::scripting::ScriptWorld,
    data: Option<&dyn paragon_core::world::game::Data>,
    object: u32,
    positions: &std::collections::HashMap<u32, paragon_core::math::Vec3>,
    at: Vec3,
    next: Vec2,
    walker: &mut Walker,
    dt: f32,
) -> Vec3 {
    let mut f = paragon_core::scripting::commands::Functions::new(&mut script.0);
    f.data = data;
    let capsule = f.controller_of(object);
    let others = paragon_core::ai::movement::obstacles(&f, object, positions, next.core());
    // A step that found no ground left the capsule apart from the creature: it starts from there.
    let start = walker
        .capsule
        .take()
        .filter(|(was, _)| was.glam() == at)
        .map_or(at, |(_, c)| c.glam());
    let mut slide = walker.slide;
    let stepped = ground.controller_step(start.to_array(), [next.x, next.y], capsule, &others, &mut slide, dt);
    walker.slide = slide;
    // `CCCreature::SyncPositionFromController` (0x006B2220) reads nothing back while the creature's manual placement is set
    // (+0x420, the JNZ at 0x006B2240): `UpdateController` (0x006B6880) has moved the capsule all the same (it tests only
    // +0x770), so the creature stays where it is and its capsule where it went.
    let manual = f.world.get(object).is_some_and(|o| {
        o.state
            .get(paragon_core::ai::movement::MANUAL_PLACEMENT)
            .is_some_and(|v| *v != 0)
    });
    if manual {
        walker.capsule = Some((at.core(), stepped.feet));
        return at;
    }
    if stepped.grounded {
        stepped.feet.glam()
    } else {
        // 0x006B2220's airborne branch (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y and
        // keeps its z, and the snap (0x006B1790 with 0) puts the capsule on the ground there, or at the
        // nearest safe place where it overlaps something, which the creature then takes too.
        let kept = Vec3::new(stepped.feet.x, stepped.feet.y, at.z);
        let snapped = f.snap_placement(object, kept.core()).glam();
        let creature = if snapped.truncate().distance(kept.truncate()) > 1e-3 {
            snapped
        } else {
            kept
        };
        walker.capsule = Some((creature.core(), snapped.core()));
        creature
    }
}

/// A route found at the start (PARAGON_ROUTE) is the creature's to walk, where there is one.
pub(super) fn route_to_walker(route: Res<Route>, mut walkers: Query<&mut Walker, With<crate::world::level::Player>>) {
    if route.path.len() < 2 {
        return;
    }
    if let Ok(mut walker) = walkers.single_mut() {
        walker.path = route.path.clone().core();
        walker.next = 1;
    }
}

/// `ModelAnimationTree::UpdateWeights` (0x00814340) of the movement tree: every frame, whether or not the controller ran (a
/// throttled frame, `CCCreature::ThrottleUpdate` 0x006A5200; a stop; a held world), the tree's weight tweens step by the
/// creature's frame delta, and the cycles the controller last chose are weighed by what the weights come to. It runs with the
/// animation's update, after the frame's time scale is taken (`EclipseGame::FrameStep` 0x004025C0 runs
/// `AnimationManager::Update` 0x0080E280 after `FrameUpdate`), before the clip set weighs its clips.
///
/// The delta is `Object::GetFrameDelta` (0x005502D0, core's `scene_object::frame_delta`): a world creature's object never
/// has the real clock's flag 0x2000, which only the paperdoll's and character creation's figures are given
/// (`GUIPaperdoll::RefreshPaperCreature` 0x007B8600, `GUIPaperdoll::CommandCreateCreature::Execute` 0x007C0BF0,
/// `ScriptBackend::ForScript_PreloadCharGen` 0x007C0480), and no function changes its speed from its constructor's 1.0, so
/// its delta is the animation clock's game step ([`crate::frame::AnimationStep`]): none while the game is paused, and slowed
/// with the time scale in the frame the scale is set.
pub fn step_move_weights(
    step: Res<crate::frame::AnimationStep>,
    mut walkers: Query<(&mut Walker, Option<&mut ClipSet>), Without<crate::conversation::cutscene::Acting>>,
) {
    let dt = step.0.max(0.0);
    for (mut walker, set) in &mut walkers {
        let Some(tweens) = walker.weights.as_mut() else {
            continue;
        };
        let weights = tweens.update(dt);
        if let Some(mut set) = set {
            set.add_shares(
                walker
                    .move_shares
                    .iter()
                    .map(|&(node, share)| (node, share.of(weights))),
            );
        }
    }
}

#[cfg(test)]
mod physics_tests {
    use super::*;
    use crate::vector::ToCore;
    use crate::vector::ToGlam;

    /// Fixture: how far a test's step goes along x.
    const STEP: f32 = 0.3;
    /// Fixture: a test's frame.
    const FRAME: f32 = 1.0 / 30.0;
    /// Fixture: how high a falling creature starts.
    const START_Z: f32 = 5.0;
    /// Fixture: the ground's z the host answers.
    const GROUND_Z: f32 = 2.0;

    /// A scene with a floor whose top is z 0, 40 m square about the origin (a tree's box, which the walk's mask meets),
    /// or none.
    fn floor(with: bool) -> crate::movement::ground::Ground {
        let g = crate::movement::ground::Ground::empty();
        if with {
            let added = g.add_trees(&[daolib_sys::TreeActor {
                objects: std::sync::Arc::new(vec![daolib_sys::TreeObject {
                    kind: 2,
                    position: [0.0, 0.0, -0.5],
                    dimensions: [20.0, 20.0, 0.5],
                    angles: [0.0; 3],
                }]),
                at: [0.0; 3],
                yaw: 0.0,
                scale: 1.0,
            }]);
            assert_eq!(added, 1);
        }
        g
    }

    /// A world with one creature in an area, at `at`.
    fn one_creature(at: [f32; 3]) -> (crate::scripting::ScriptWorld, u32) {
        let mut w = paragon_core::world::World::default();
        let area = w.add(
            paragon_core::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO.core(),
        );
        let id = w.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            area,
            paragon_core::math::Vec3::from_array(at),
        );
        (crate::scripting::ScriptWorld(w), id)
    }

    /// A host whose ground is at [`GROUND_Z`] everywhere, and nothing overlaps.
    struct Ground2;
    impl paragon_core::world::game::Data for Ground2 {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, _: paragon_core::math::Vec3) -> Option<f32> {
            Some(GROUND_Z)
        }
    }

    /// `CCCreature::SyncPositionFromController` (0x006B2220): with its manual placement set (+0x420, 0x006B2240) the creature
    /// is not placed from its controller and stays exactly where it was, while `UpdateController` (0x006B6880, which tests only
    /// +0x770) has moved the capsule; the next step goes on from the capsule.
    #[test]
    fn sync_position_from_controller_leaves_a_manually_placed_creature() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        script
            .0
            .get_mut(id)
            .unwrap()
            .state
            .insert(paragon_core::ai::movement::MANUAL_PLACEMENT, 1);
        let mut walker = Walker::default();
        let positions = std::collections::HashMap::new();
        let mut step = |to: f32, walker: &mut Walker| {
            controller_move(
                &ground,
                &mut script,
                None,
                id,
                &positions,
                at,
                Vec2::new(to, 0.0),
                walker,
                FRAME,
            )
        };
        assert_eq!(step(STEP, &mut walker), at, "the creature does not move");
        let (was, capsule) = walker
            .capsule
            .map(|(w, c)| (w.glam(), c.glam()))
            .expect("the capsule apart from the creature");
        assert_eq!(was, at);
        assert!((capsule.x - STEP).abs() < 0.01, "the capsule moved: {capsule:?}");
        assert_eq!(step(2.0 * STEP, &mut walker), at);
        let (_, capsule) = walker.capsule.map(|(w, c)| (w.glam(), c.glam())).expect("still apart");
        assert!(
            (capsule.x - 2.0 * STEP).abs() < 0.01,
            "on from where it was: {capsule:?}"
        );
    }

    /// 0x006B2220 where the capsule touched ground below (slot 0x38, IsCollidingDown: byte +0xC, flag bit 4 of `Move`
    /// 0x00838240): the creature takes the capsule's place, its feet the centre less +0x784, standing on the floor; nothing
    /// is kept apart.
    #[test]
    fn sync_position_from_controller_places_a_grounded_creature_at_its_capsule() {
        let ground = floor(true);
        let at = Vec3::ZERO;
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = controller_move(
            &ground,
            &mut script,
            None,
            id,
            &std::collections::HashMap::new(),
            at,
            Vec2::new(STEP, 0.0),
            &mut walker,
            FRAME,
        );
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert!(
            placed.z > -0.01 && placed.z < paragon_core::ai::movement::controller::SKIN + 0.01,
            "on the floor: {placed:?}"
        );
        assert!(walker.capsule.is_none());
    }

    /// 0x006B2220 where the capsule touched nothing below (0x006B22B3..0x006B22DF): the creature takes the capsule's x and y
    /// with its own z (+0x128), not the capsule's, which fell; then `SnapToGround(0)` (0x006B1790) puts the capsule on the
    /// ground's z (its slot 0x1C) and the creature too only where its capsule overlaps something there, which nothing does.
    #[test]
    fn sync_position_from_controller_keeps_a_falling_creatures_z_and_snaps_its_capsule() {
        let ground = floor(false);
        let at = Vec3::new(0.0, 0.0, START_Z);
        let (mut script, id) = one_creature(at.to_array());
        let mut walker = Walker::default();
        let placed = controller_move(
            &ground,
            &mut script,
            Some(&Ground2),
            id,
            &std::collections::HashMap::new(),
            at,
            Vec2::new(STEP, 0.0),
            &mut walker,
            FRAME,
        );
        assert!((placed.x - STEP).abs() < 0.01 && placed.y.abs() < 0.01, "{placed:?}");
        assert_eq!(placed.z, START_Z, "its own z, not the capsule's");
        let (was, capsule) = walker
            .capsule
            .map(|(w, c)| (w.glam(), c.glam()))
            .expect("the capsule snapped apart");
        assert_eq!(was, placed);
        assert_eq!(
            capsule,
            Vec3::new(placed.x, placed.y, GROUND_Z),
            "the capsule on the ground"
        );
    }
}

#[cfg(test)]
mod tree_weight_tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::ai::movement::{MoveTweens, MoveWeights, WEIGHT_RATE};

    /// Fixture: a frame of the animation clock, 50 Hz.
    const FRAME: f32 = 0.02;
    /// Fixture: the walk cycle's node.
    const WALK: usize = 2;
    /// Fixture: the run cycle's node.
    const RUN: usize = 3;

    /// A walker whose run is fading in from a walk: the controller set `paramRun` to 1 once and has not run since (a
    /// throttled frame), its walk and run cycles weighed by the tree.
    fn fading_to_a_run() -> Walker {
        let mut tweens = MoveTweens::at(MoveWeights {
            run: 0.0,
            straight: 1.0,
            left: 0.0,
            right: 0.0,
        });
        tweens.set(1.0, None, None);
        Walker {
            controller: paragon_core::ai::movement::movement_controller::MovementController {
                weights: Some(tweens),
                move_shares: vec![
                    (AnimationNodeIndex::new(WALK), MoveShare::Walk { blended: true }),
                    (AnimationNodeIndex::new(RUN), MoveShare::Run),
                ],
                ..Default::default()
            },
            ..Default::default()
        }
    }

    /// One frame of the tree's step at the animation clock's `step`: the run's weight after it, and the shares the clip set
    /// was given.
    fn one_frame(step: f32) -> (f32, Vec<(AnimationNodeIndex, f32)>) {
        let mut world = World::new();
        world.insert_resource(crate::frame::AnimationStep(step));
        let walker = world.spawn((fading_to_a_run(), ClipSet::default())).id();
        world.run_system_once(step_move_weights).unwrap();
        let run = world.get::<Walker>(walker).unwrap().weights.unwrap().weights().run;
        let shares = world.get::<ClipSet>(walker).unwrap().shares().to_vec();
        (run, shares)
    }

    /// `UpdateWeights` (0x00814340) steps the tree's tweens every frame by the creature's frame delta, the animation clock's
    /// game step, whether or not the controller ran: the run fades in at 4 a second on a frame with no controller, and the
    /// cycles are weighed by the stepped weights.
    #[test]
    fn the_tree_steps_its_weights_by_the_animation_clock_without_the_controller() {
        let (run, shares) = one_frame(FRAME);
        assert!((run - WEIGHT_RATE * FRAME).abs() < 1e-6, "{run}");
        assert_eq!(
            shares,
            vec![
                (AnimationNodeIndex::new(WALK), 1.0 - run),
                (AnimationNodeIndex::new(RUN), run),
            ]
        );
    }

    /// The game clock's step is 0 while the game is paused (`AnimationManager::Update` 0x0080E280 leaves +0x88 at 0): the
    /// fade stands, and the cycles keep the weights they had.
    #[test]
    fn a_paused_game_holds_the_tree_weights() {
        let (run, shares) = one_frame(0.0);
        assert_eq!(run, 0.0);
        assert_eq!(
            shares,
            vec![
                (AnimationNodeIndex::new(WALK), 1.0),
                (AnimationNodeIndex::new(RUN), 0.0),
            ]
        );
    }

    /// The time scale slows the animation clock's step in the frame it is set (0x0080E280: `min(now - last, 0.1) x scale`),
    /// and the fade with it: at a quarter's scale the run fades in a quarter as far.
    #[test]
    fn the_time_scale_slows_the_tree_weights() {
        /// Fixture: a deathblow's slow motion, a quarter of the speed.
        const QUARTER: f32 = 0.25;
        let (full, _) = one_frame(FRAME);
        let (slowed, _) = one_frame(FRAME * QUARTER);
        assert!((slowed - full * QUARTER).abs() < 1e-6, "{slowed} against {full}");
    }
}
