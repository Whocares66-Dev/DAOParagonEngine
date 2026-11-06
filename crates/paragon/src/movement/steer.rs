//! The player's steering as the exe computes it (`PlayerSteering`, #337): `drive_leader`, which drives the leader by it, and its pure parts.
//!
//! Read in DAOrigins.exe (GOG), with the address library's names:
//! - `PlayerSteering::ReadInput` 0x00763A00: each pressed way (W, S, E or D with the act button, Q or A with it) counts 1.0
//!   when the party runs (party +0x4A8), else the walk constant 0.5 (0x00AE7104); the result is (right - left, forward - back).
//! - 0x00763CD0 normalizes it (keeping the length, +0x20), eases it (0x00763850) and keeps it (+0x10) for the next frame; the
//!   length above 0.95 is the move's run flag (0x007636A0: `length > 0.95 && !backward`; the backward flag +0x24 is only ever
//!   cleared).
//! - 0x00763850 turns the direction toward the new one by at most 360 degrees a second (0x00C0D5B0), unless the two are 100
//!   degrees or more apart (0x00C0D5B4), or either is zero, or they are the same: then the new one at once.
//! - 0x007636A0 turns the direction into a heading by the camera's yaw (0x006C21C0); S is a direction 180 degrees from the
//!   camera's way, so the creature runs toward the camera and never backward.
//! - 0x00763CD0 also latches the player's camera turning (the act button with the mouse moving, or A or D); when it ends and the
//!   creature stands, with no command and no move (the mover's state +0xB20 is 0, `GetCurrentCommandType` 0x0073C600 is 0), and
//!   faces more than 90 degrees (0x00B00618) from the camera's way, it is turned to that way by command 0x29 (0x006ADE40 →
//!   0x006A22D0).

use crate::input::NumberedInput;
use bevy::input::mouse::AccumulatedMouseMotion;
use bevy::prelude::*;

/// The walk's scale of a pressed way (0x00AE7104); a run's is 1.0.
pub const WALK_SCALE: f32 = 0.5;
/// How fast the direction turns toward the new one, degrees a second (0x00C0D5B0).
pub const TURN_RATE: f32 = 360.0;
/// From this angle between the old direction and the new one the new one is taken at once, degrees (0x00C0D5B4).
pub const SNAP_ANGLE: f32 = 100.0;
/// The creature standing turns to the camera's way when it faces farther than this from it, degrees (0x00B00618).
pub const IDLE_TURN: f32 = 90.0;
/// A length above this runs (0x007636A0's test of +0x20).
pub const RUN_LENGTH: f32 = 0.95;

/// An angle wrapped into -180 to 180 degrees (`Angle::Wrap` 0x004EDD70, core's `wrap_degrees`: -180 stays -180).
pub fn wrap(angle: f32) -> f32 {
    paragon_core::wrap_degrees(angle, -180.0, 180.0)
}

/// The engine's angle of a direction, degrees (`Vector::ToAngle` 0x004EE570): 0 along +y, counter-clockwise.
pub fn to_angle(v: Vec2) -> f32 {
    (-v.x).atan2(v.y).to_degrees()
}

/// The direction of an engine angle in degrees (`Vector::FromAngle`).
pub fn from_angle(degrees: f32) -> Vec2 {
    let a = degrees.to_radians();
    Vec2::new(-a.sin(), a.cos())
}

/// `PlayerSteering::ReadInput`: (right - left, forward - back) with each pressed way worth 1.0 when the party runs, else
/// [`WALK_SCALE`]. `ways` are forward, back, right, left.
pub fn scale(ways: [bool; 4], run: bool) -> Vec2 {
    let each = |on: bool| match (on, run) {
        (false, _) => 0.0,
        (true, true) => 1.0,
        (true, false) => WALK_SCALE,
    };
    let [forward, back, right, left] = ways;
    Vec2::new(each(right) - each(left), each(forward) - each(back))
}

/// 0x00763850: the direction `previous` (a unit vector, or zero) turned toward `new` (a unit vector, or zero) in `dt` seconds.
pub fn ease(previous: Vec2, new: Vec2, dt: f32) -> Vec2 {
    if new.length_squared() <= 0.0 || previous.length_squared() <= 0.0 {
        return new;
    }
    let dot = previous.dot(new);
    if dot <= SNAP_ANGLE.to_radians().cos() || dot >= 1.0 {
        return new;
    }
    let from = to_angle(previous);
    let turn = wrap(to_angle(new) - from);
    let most = TURN_RATE * dt;
    from_angle(from + turn.clamp(-most, most))
}

/// Whether a steering of this length (before it was normalized) runs.
pub fn runs(length: f32) -> bool {
    length > RUN_LENGTH
}

/// Whether a standing creature facing `facing` is turned to the camera's way `camera` (both engine degrees).
pub fn turns_to_camera(camera: f32, facing: f32) -> bool {
    wrap(camera - facing).abs() > IDLE_TURN
}

/// The latch of the player's camera turning (0x00763CD0, +0x3E), this frame: whether the creature is turned to the camera's
/// way now. Set while `turning`; once not, cleared, and with the facing `past` 90 degrees either the turn (when the creature
/// is not `moving`) or the latch set again, to ask next frame (the mover's state +0xB20 not 0). A command the creature holds
/// is asked by the caller and drops the turn, as 0x0073C600 does: the latch is cleared either way.
pub fn camera_latch(latch: &mut bool, turning: bool, past: bool, moving: bool) -> bool {
    if turning {
        *latch = true;
        return false;
    }
    if !std::mem::take(latch) || !past {
        return false;
    }
    if moving {
        *latch = true;
        return false;
    }
    true
}

/// W, S, Q and E (`RunCharacter*`, inputs 2 to 5) drive the leader relative to the camera, as the game's keys do (steer.rs:
/// `PlayerSteering` 0x00764150): a walk a step ahead each frame along the steering's direction, what it was doing cleared as
/// the keys go down. The steering's read (0x00763A00): forward with `RunCharacterForward` or `LookAndRunForward` (input
/// 6, both mouse buttons), and with the act button held (input 14) `MoveCameraLeft`/`Right` (A, D) strafing as Q and E;
/// each way counts 1.0 when the party runs, else 0.5, the direction is normalized and eased (360 degrees a second, a turn of
/// 100 degrees or more at once) and a length above 0.95 runs. When the player stops turning the camera (the act button with
/// the mouse moving, or A or D) and the leader stands with no command, facing more than 90 degrees from the camera's way, it
/// is turned to it by command 0x29 (0x00763CD0, 0x006ADE40).
/// While `FreeLookMode` (25) is down the heading stays on the camera's yaw as last taken (`ApplySteering` 0x007636A0, its
/// +0x30): the camera turns and the walk doesn't; no default binding gives it a key (`ResetKeys` 0x006EA9F0), but a player's
/// KeyBindings.ini can. The latch (0x00763CD0, +0x3E) is set while the act button is down without 25 and the mouse's x
/// (input 11) has moved this frame, or while A or D is down; once neither holds, it is cleared, and past 90 degrees the
/// creature turns if it stands with no command. While it is moving (+0xB20 not 0) the latch stays, to ask again.
/// The drive (`ApplySteering` 0x007636A0 to `CCCreature::SteerDrive` 0x006ADCF0, which queues or refreshes the drive command,
/// 0x21, `QueueDriveCommand` 0x006A21C0; its sub-action 16, `CSSubActionHandler::Drive` 0x007A8C20: each frame it gives the
/// controller the desired direction and facing and `SetMoving(run)`, and ends when the controller is idle again) is core's
/// `drive` module, called from here: the command queued or refreshed in place, the sub-action stepped each frame, the
/// controller given its direction ([`give`]) as `StepPosition` takes it. The keys let go is `StopMoving` ([`stop_drive`]).
/// The keys let go: `PlayerSteering::Update` (0x00764150), its steering gone to nothing while the creature is driven (+0xB24),
/// calls `StopMoving` (0x00763810), which asks the movement controller for state 3 (`SetState(3)` when it is neither 0 nor
/// 3): the controller's own stop, with the stop clip a run names and the pause to follow, the drive's sub-action (0x007A8C20)
/// ending when the controller is idle again. Here that is [`Walker::stop`], the one place that drops a walk and asks for the
/// stop, so the controller never keeps a state with no path. A way ahead that cannot be walked is met by the capsule
/// controller as any step is (`StepPosition`), the drive going on against it as the exe's does.
fn stop_drive(walker: &mut crate::world::level::Walker) {
    walker.stop(true);
}

/// `PlayerSteering::Update`'s stop (0x00764150, 0x00764190): the steering (its kept direction, +0x10 to +0x18) is nothing and
/// the creature is driven (+0xB24). A creature walking a path that a click gave it is not (`Walker::driven` is the drive's own,
/// set by `Drive` 0x007A8E77), so keys let go no longer stop it. The test is the state each frame, not the frame the keys
/// went up: a frame the steering did not run (a conversation's, a pause) is made up when it does.
/// INFERRED (#169): the test of `g_clientExoApp` +0x100 beside it (0x00764186, the stop only where it is 0) is not read: that
/// field is taken as 0.
pub fn ends_drive(direction: Vec2, driven: bool) -> bool {
    direction == Vec2::ZERO && driven
}

/// `PlayerSteering::StopIfNoInput` (0x00763C90, from `GameModeExplore::OnPausedChanged` 0x0070B950, call at 0x0070B96F when the game goes on): a
/// creature that is driven (+0xB24 is 1) with the steering's kept direction zero is stopped. The direction is the one the
/// last update kept, not the keys now: during a pause none ran.
pub fn stop_if_no_input(walker: &mut crate::world::level::Walker, kept: Vec2) {
    if ends_drive(kept, walker.driven) {
        stop_drive(walker);
    }
}

// `GameModeExplore::UpdatePlayerSteering` (0x0070BE60, from the mode's update at 0x00713161): `PlayerSteering::Update` for the controlled
// creature, nothing without one.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
pub(crate) fn drive_leader(
    mouse: Res<ButtonInput<MouseButton>>,
    inputs: Res<crate::input::Inputs>,
    buttons: Res<crate::input::controls::MouseButtons>,
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time>,
    clock: Res<Time<Virtual>>,
    game: Res<crate::camera::GameCamera>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    install: Option<Res<crate::world::level::Install>>,
    ground: Option<Res<crate::movement::ground::Ground>>,
    mut walkers: Query<
        (
            &Transform,
            &mut crate::world::level::Walker,
            Option<&crate::scripting::ScriptObject>,
        ),
        // #34: the controlled creature (follow.rs), not the hero alone.
        With<crate::movement::follow::Controlled>,
    >,
    // The steering's direction of the last frame (+0x10) and whether the camera was being turned (+0x3E).
    mut was: Local<Vec2>,
    mut turning_camera: Local<bool>,
    // The camera's yaw as the steering last took it (+0x30).
    mut steering_yaw: Local<f32>,
    // Whether the game was paused when the steering last ran (`GameModeExplore::OnPausedChanged`, 0x0070B96F), and the heading
    // and yaw the drive was last asked for (the steering's changed flag, +0x25).
    mut kept: Local<(bool, Option<(f32, f32)>)>,
) {
    if !game.is_on() {
        return;
    }
    let Ok((at, mut walker, object)) = walkers.single_mut() else {
        return;
    };
    // A conversation takes the creature from the keys: the explore mode's steering does not run, and a drive left going would
    // step on for ever (it has no path to end). INFERRED (#169): stopped as the keys let go (`StopMoving`); what the exe's
    // conversation start does to a driven mover (its command cancels the drive command, +0xB24 stays) is not read.
    if dialogue.is_playing() {
        if walker.driven {
            stop_drive(&mut walker);
        }
        return;
    }
    // The explore mode updates no steering in a pause; the game going on again, `StopIfNoInput` (0x00763C90).
    let paused = clock.is_paused();
    if paused {
        kept.0 = true;
        return;
    }
    if std::mem::take(&mut kept.0) {
        stop_if_no_input(&mut walker, *was);
    }
    let free_look = inputs.down(NumberedInput::FreeLookMode);
    if !free_look {
        *steering_yaw = game.yaw();
    }
    let (forward, right) = (
        crate::camera::flat_forward(*steering_yaw),
        crate::camera::flat_right(*steering_yaw),
    );
    // The act button is the camera's CameraControlMode (input 14), which the explore and combat modes' groups allow alone.
    let look = world.0.interface.game_mode.is_explore_or_combat() && mouse.pressed(buttons.act);
    let down = |input| inputs.down(input);
    let driving = [
        down(NumberedInput::MoveCharacterForward) || down(NumberedInput::LookAndRunForward),
        down(NumberedInput::MoveCharacterBackward),
        down(NumberedInput::MoveCharacterRight) || (look && down(NumberedInput::MoveCameraRight)),
        down(NumberedInput::MoveCharacterLeft) || (look && down(NumberedInput::MoveCameraLeft)),
    ];
    let wanted = scale(driving, world.0.party_state.run);
    let length = wanted.length();
    let unit = if length > 1e-6 { wanted / length } else { Vec2::ZERO };
    let direction = ease(*was, unit, time.delta_secs());
    *was = direction;
    let way = right * direction.x + forward * direction.y;
    // The camera's way and the player's turning of it (0x00763CD0): when that ends with the leader standing, past 90 degrees
    // from the camera's way, the leader turns to it.
    let camera = to_angle(crate::camera::flat_forward(game.yaw()));
    let turning = (look && !free_look && motion.delta.x.round() != 0.0)
        || down(NumberedInput::MoveCameraLeft)
        || down(NumberedInput::MoveCameraRight);
    let moving = way != Vec2::ZERO || walker.is_walking() || walker.speed >= 0.01 || walker.turning.is_some();
    let past = turns_to_camera(camera, walker.facing.to_degrees());
    let turn = camera_latch(&mut turning_camera, turning, past, moving);
    if turn {
        match object {
            Some(object) => {
                // 0x006A22D0 queues the turn only where the creature has no command (0x0073C600).
                let idle = world
                    .0
                    .get(object.0)
                    .is_some_and(|o| o.current.is_none() && o.commands.is_empty());
                if idle {
                    let command = paragon_core::CommandData {
                        kind: paragon_core::TURN,
                        floats: vec![paragon_core::mirror_facing(camera)],
                        ..paragon_core::CommandData::default()
                    };
                    paragon_core::queue_command_back(&mut world.0, object.0, command, -1);
                }
            }
            None => walker.turning = Some(camera.to_radians()),
        }
    }
    if let Some(object) = object
        && world.0.creature_dead(object.0)
    {
        return;
    }
    if way == Vec2::ZERO {
        if ends_drive(direction, walker.driven) {
            stop_drive(&mut walker);
        }
    } else {
        // `ApplySteering` (0x007636A0): the heading is the steering's direction turned by the camera's yaw, the facing the
        // heading (S is a way 180 degrees from the camera's, never a backward walk), and the drive is asked for again only when
        // the steering changed or the creature is not driven (+0xB24); else the drive goes on as it was given. The gait is a
        // length above 0.95 (the run flag), taken with the drive: it is not asked for again when only the length changes.
        let yaw = to_angle(crate::camera::flat_forward(*steering_yaw));
        let heading = wrap(to_angle(direction) + yaw);
        let steer = paragon_core::drive::Steer {
            heading,
            facing: heading,
            yaw,
            run: runs(length),
        };
        if !walker.driven || kept.1 != Some((heading, yaw)) {
            kept.1 = Some((heading, yaw));
            match object {
                Some(object) => {
                    // `SteerDrive` (0x006ADCF0) refreshes the drive under way or queues one: core's `drive`. A queued drive
                    // is begun at once when the creature has nothing under way, as the commands' step would.
                    paragon_core::drive::steer_drive(&mut world.0, object.0, walker.facing.to_degrees(), steer);
                    if world.0.get(object.0).is_some_and(|o| o.current.is_none()) {
                        world.0.start_next(object.0);
                    }
                }
                // No script object (a level shown alone): the controller is given the drive directly.
                None => give(
                    &mut walker,
                    &paragon_core::drive::Apply {
                        direction: paragon_core::drive::from_angle(heading),
                        facing: paragon_core::drive::from_angle(heading),
                        run: steer.run,
                    },
                ),
            }
        }
    }
    let Some(object) = object else { return };
    // `CSSubActionHandler::Drive` (0x007A8C20), each frame the creature's current command is a drive.
    let data = install
        .as_deref()
        .map(|install| crate::scripting::install_data::InstallData::new(&install.0, None));
    let in_combat = |w: &paragon_core::World, o: u32| crate::scripting::attack::fighting(w, o);
    let mut f = paragon_core::Functions::new(&mut world.0);
    if let Some(data) = data.as_ref() {
        f.data = Some(data);
    }
    let Some(step) = paragon_core::drive::step(&mut f, object.0, mover_of(&walker)) else {
        return;
    };
    if let Some(apply) = &step.apply {
        give(&mut walker, apply);
    }
    // `Drive` (0x007A8C20, 0x007A8F3A) asks 0x007A3810 about the creatures in the way of its direction each frame: a party
    // member there is pushed aside (a move to a safe spot beside the line), as for a move's walk (`in_way::judge`).
    paragon_core::in_way::drive(
        &mut f,
        object.0,
        at.translation.to_array(),
        [step.direction[0], step.direction[1], 0.0],
        &in_combat,
        &|w, a, b| ground.as_deref().is_none_or(|g| g.views(w, a, b)),
    );
    // `Drive` (0x007A8EF9), where it gave the direction, asks whether the creature takes its attack target as its move target:
    // the point a tenth of a metre ahead along its facing, the facing checked (`IsWithinCombatApproachRange` 0x006A8380); else
    // it clears it. Only a creature with the strafe clips takes one.
    if let Some(apply) = &step.apply {
        let ahead = at.translation + Vec2::from(apply.facing).extend(0.0) * paragon_core::strafe::DRIVE_AHEAD;
        walker.move_target = walker.strafe.and_then(|_| {
            paragon_core::strafe::within_approach_range(
                &f,
                object.0,
                ahead.to_array(),
                true,
                walker.move_target.is_some(),
            )
        });
    }
    if step.ended {
        walker.move_target = None;
    }
}

/// What the drive gives the movement controller (`SetDesiredDirection` 0x007A23C0, `SetMoving` 0x007A8E7E, +0xB24 set at
/// 0x007A8E77): its direction, the gait, and the creature driven. The path of a click or a script the keys cut is dropped
/// (`StopMovement`, 0x006A9430). The desired facing (`SetDesiredFacing` 0x00A638B0) is the walk's own turn toward its way
/// (walk.rs): INFERRED (#169), a standing creature's turn to the heading before it sets off is not the controller's.
fn give(walker: &mut crate::world::level::Walker, apply: &paragon_core::drive::Apply) {
    let direction = Vec2::from(apply.direction);
    walker.running = apply.run;
    if !walker.driven || walker.desired != Some(direction) {
        walker.path.clear();
        walker.next = 0;
    }
    walker.desired = Some(direction);
    walker.driven = true;
}

/// The controller's state as the drive reads it (the creature's +0xB20): a drive given and not yet stepped (the walk system
/// takes the controller to its first state next) counts as moving, as `SetMoving` makes it at once.
fn mover_of(walker: &crate::world::level::Walker) -> paragon_core::drive::Mover {
    use crate::movement::transition::Motion;
    use paragon_core::drive::Mover;
    match walker.motion {
        Motion::Idle if walker.is_walking() => Mover::Moving,
        Motion::Idle => Mover::Idle,
        Motion::Moving => Mover::Moving,
        Motion::Stopping => Mover::Stopping,
        Motion::Turning => Mover::Turning,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A drive let go, or blocked, leaves the controller stopping with no path (state 3), not `Moving` with nothing to follow.
    #[test]
    fn a_drive_let_go_stops_through_the_controller() {
        use crate::movement::transition::Motion;
        let mut walker = crate::world::level::Walker {
            motion: Motion::Moving,
            speed: 4.0,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            ..Default::default()
        };
        stop_drive(&mut walker);
        assert!(walker.path.is_empty());
        assert_eq!(walker.motion, Motion::Stopping);
        assert_eq!(walker.speed, 0.0);
        assert!(walker.stop_pending);
    }

    fn driven_walker() -> crate::world::level::Walker {
        use crate::movement::transition::Motion;
        crate::world::level::Walker {
            motion: Motion::Moving,
            speed: 4.0,
            path: vec![Vec3::ZERO, Vec3::X],
            next: 1,
            driven: true,
            ..Default::default()
        }
    }

    /// `PlayerSteering::Update` (0x00764150): the steering nothing ends a drive only while the creature is driven (+0xB24).
    #[test]
    fn keys_let_go_end_a_drive_only_while_driven() {
        assert!(ends_drive(Vec2::ZERO, true));
        assert!(!ends_drive(Vec2::ZERO, false));
        assert!(!ends_drive(Vec2::Y, true));
    }

    /// A walk a click gave the creature is not the keys': with the steering nothing it goes on (it was stopped on master, by
    /// the frame the keys went up).
    #[test]
    fn a_click_walk_is_not_stopped_by_no_input() {
        use crate::movement::transition::Motion;
        let mut walker = driven_walker();
        walker.driven = false;
        stop_if_no_input(&mut walker, Vec2::ZERO);
        assert_eq!(walker.motion, Motion::Moving);
        assert_eq!(walker.path.len(), 2);
        assert!(!walker.stop_pending);
    }

    /// `StopIfNoInput` (0x00763C90): driven and a kept direction of zero stops; a kept direction does not.
    #[test]
    fn the_game_going_on_stops_a_drive_the_keys_let_go_in_the_pause() {
        use crate::movement::transition::Motion;
        let mut walker = driven_walker();
        stop_if_no_input(&mut walker, Vec2::Y);
        assert_eq!(walker.motion, Motion::Moving);
        stop_if_no_input(&mut walker, Vec2::ZERO);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.path.is_empty());
        assert!(walker.stop_pending);
    }

    /// `SetState(0)` clears the drive (0x00A63854), the stop (state 3) does not: the flag outlives the stop clip.
    #[test]
    fn the_drive_ends_with_the_controllers_idle() {
        use crate::movement::transition::Motion;
        let mut walker = driven_walker();
        stop_drive(&mut walker);
        assert_eq!(walker.motion, Motion::Stopping);
        assert!(walker.driven, "still driven while it stops");
        walker.set_state(Motion::Idle);
        assert!(!walker.driven);
        // And a new state never sets it.
        walker.set_state(Motion::Moving);
        assert!(!walker.driven);
    }

    /// `PlayerSteering::Reset` (0x00763830): a driven creature stops, another is left as it is.
    #[test]
    fn reset_stops_only_a_driven_creature() {
        use crate::movement::transition::Motion;
        let mut walker = driven_walker();
        walker.reset_steering();
        assert_eq!(walker.motion, Motion::Stopping);
        let mut walking = driven_walker();
        walking.driven = false;
        walking.reset_steering();
        assert_eq!(walking.motion, Motion::Moving);
        assert_eq!(walking.path.len(), 2);
    }

    /// The drive has no path: it is its desired direction, dropped by the stop (state 3 steps nothing), and the controller with
    /// it only while driven.
    #[test]
    fn the_drive_is_a_direction_and_the_stop_drops_it() {
        let mut walker = crate::world::level::Walker {
            driven: true,
            desired: Some(Vec2::Y),
            ..Default::default()
        };
        assert_eq!(walker.driving(), Some(Vec2::Y));
        assert!(walker.is_walking());
        stop_drive(&mut walker);
        assert_eq!(walker.driving(), None);
        assert!(!walker.is_walking());
        // A direction left with no drive (the controller idle) steps nothing.
        walker.desired = Some(Vec2::Y);
        walker.driven = false;
        assert_eq!(walker.driving(), None);
    }

    #[test]
    fn the_camera_latch_waits_for_the_creature_to_stand() {
        let mut latch = false;
        assert!(!camera_latch(&mut latch, false, true, false), "no latch, no turn");
        assert!(!camera_latch(&mut latch, true, true, false));
        assert!(latch);
        // Stopped turning while it still moves: the latch stays, and it turns once it stands.
        assert!(!camera_latch(&mut latch, false, true, true));
        assert!(latch);
        assert!(camera_latch(&mut latch, false, true, false));
        assert!(!latch);
        // Within 90 degrees: the latch simply ends.
        camera_latch(&mut latch, true, false, false);
        assert!(!camera_latch(&mut latch, false, false, true));
        assert!(!latch);
    }

    #[test]
    fn a_walk_counts_half_and_a_run_one() {
        assert_eq!(scale([true, false, false, false], false), Vec2::new(0.0, 0.5));
        assert_eq!(scale([true, false, false, false], true), Vec2::new(0.0, 1.0));
        assert_eq!(scale([false, true, true, false], false), Vec2::new(0.5, -0.5));
        assert_eq!(scale([true, true, false, false], true), Vec2::ZERO);
        assert_eq!(scale([false, false, true, true], false), Vec2::ZERO);
    }

    #[test]
    fn the_length_decides_the_gait() {
        // Walking, even a diagonal (0.707) walks; running, one way (1.0) and a diagonal (1.41) run.
        assert!(!runs(scale([true, false, false, false], false).length()));
        assert!(!runs(scale([true, false, true, false], false).length()));
        assert!(runs(scale([true, false, false, false], true).length()));
        assert!(runs(scale([true, false, true, false], true).length()));
    }

    #[test]
    fn angles_are_the_engines() {
        assert!((to_angle(Vec2::Y)).abs() < 1e-4);
        assert!((to_angle(Vec2::NEG_X) - 90.0).abs() < 1e-4);
        assert!((to_angle(Vec2::X) + 90.0).abs() < 1e-4);
        assert!((from_angle(90.0) - Vec2::NEG_X).length() < 1e-5);
        assert!((wrap(270.0) + 90.0).abs() < 1e-4);
        // Angle::Wrap keeps the range's ends: -180 stays -180 (rem_euclid turned it into +180).
        assert_eq!(wrap(-180.0), -180.0);
        assert_eq!(wrap(180.0), 180.0);
    }

    #[test]
    fn a_turn_under_a_hundred_degrees_is_eased() {
        // 90 degrees to the right at 360 degrees a second: 18 degrees in 0.05 s.
        let eased = ease(Vec2::Y, Vec2::X, 0.05);
        assert!((to_angle(eased) + 18.0).abs() < 1e-3, "{}", to_angle(eased));
        // A small turn is reached in one step.
        let near = from_angle(-5.0);
        assert!((ease(Vec2::Y, near, 0.05) - near).length() < 1e-5);
        // Left too.
        let left = ease(Vec2::Y, Vec2::NEG_X, 0.05);
        assert!((to_angle(left) - 18.0).abs() < 1e-3);
    }

    #[test]
    fn a_turn_of_a_hundred_degrees_or_more_snaps() {
        let new = from_angle(100.0);
        assert!((ease(Vec2::Y, new, 0.01) - new).length() < 1e-5);
        let back = -Vec2::Y;
        assert_eq!(ease(Vec2::Y, back, 0.01), back);
        let under = from_angle(99.0);
        assert!((to_angle(ease(Vec2::Y, under, 0.01)) - 3.6).abs() < 1e-3);
    }

    #[test]
    fn nothing_before_or_after_is_taken_at_once() {
        assert_eq!(ease(Vec2::ZERO, Vec2::X, 0.01), Vec2::X);
        assert_eq!(ease(Vec2::X, Vec2::ZERO, 0.01), Vec2::ZERO);
        assert_eq!(ease(Vec2::X, Vec2::X, 0.01), Vec2::X);
    }

    #[test]
    fn the_idle_turn_is_past_ninety_degrees() {
        assert!(!turns_to_camera(0.0, 90.0));
        assert!(turns_to_camera(0.0, 91.0));
        assert!(!turns_to_camera(170.0, -170.0));
        assert!(turns_to_camera(-100.0, 100.0));
        assert!(turns_to_camera(0.0, -179.0));
    }
}
