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
/// The top of the range `ApplySteering` wraps the camera's yaw and the heading into: `Angle::Wrap(x, 0, [0x00AF2670])`
/// (0x007636A0: 0x00763712 pushes the float, 0x00763724 the zero).
pub const STEERING_WRAP_MAX: f32 = 360.0;
/// The bottom of that range, the `FLDZ` at 0x00763722.
pub const STEERING_WRAP_MIN: f32 = 0.0;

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

/// `UpdateDirection`'s read (0x00763CD0): the keys' direction `wanted` as the steering takes it, a unit vector where its
/// length is above [`UNIT_LENGTH`] (`Vector3::Normalized` 0x00451A30), else as it is, with that length. Any key direction
/// puts the camera rig's trail back to the rigid yaw (rig +0 = 0, +4 = -1.0, 0x00763D89..0x00763D92).
/// Left out: with no key direction the exe takes the analog axes instead (`ReadAnalogAxes` 0x00763C10, inputs 0 and 1 through
/// `Input::FloatValue` 0x008925B0, at 0x00763D2D), and one that is not zero, with `s_skipRamp` (0x00C371B9) clear, starts the
/// trail's 0.5 s countdown where there is none and the trail is off (0x00763D64..0x00763D82). Paragon's inputs carry no
/// float value for a numbered input, so the axes have no source here; core's `steering_input` and `analog_axes` hold the
/// rule for when one exists.
pub fn read_direction(wanted: Vec2, trail: &mut paragon_core::camera::Trail) -> (Vec2, f32) {
    if wanted != Vec2::ZERO {
        trail.clear();
    }
    let length = wanted.length();
    let unit = if length > UNIT_LENGTH { wanted / length } else { wanted };
    (unit, length)
}

/// The length above which the steering's direction is made a unit vector (0x00B1CEEC, compared at 0x00763DCE).
pub const UNIT_LENGTH: f32 = 1e-6;

/// Whether the player turns the camera this frame (0x00763CD0, 0x00763E71..0x00763F0B): the act button (input 14) down
/// without free look (25) and the mouse's x (input 11's `IntValue`) not 0, or `MoveCameraLeft` (26) or `MoveCameraRight`
/// (27) down.
pub fn turning_camera(act: bool, free_look: bool, mouse_x: i32, camera_left: bool, camera_right: bool) -> bool {
    (act && !free_look && mouse_x != 0) || camera_left || camera_right
}

/// The latch of the player's camera turning (0x00763CD0, +0x3E), this frame: whether the creature is turned to the camera's
/// way now. With `GameModeExplore::s_steeringReset` (0x00C371B8) set, the latch cleared and no turn (0x00763E64). Set while
/// `turning`; once not, cleared, and with the facing `past` 90 degrees either the turn (when the creature is not `moving`)
/// or the latch set again, to ask next frame (the mover's state +0xB20 not 0).
/// Left out, as nothing reaches them: the exe's second test of the creature's slot 0x1D0 (dead, 0x00763FE0), which
/// `PlayerSteering::Update` (0x00764150) has already made before it calls this, as `drive_leader` has; and its return for no
/// controlled creature or no camera (0x00763F48, 0x00763F50), both of which `drive_leader` holds while it runs.
pub fn camera_latch(latch: &mut bool, reset: bool, turning: bool, past: bool, moving: bool) -> bool {
    if reset {
        *latch = false;
        return false;
    }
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

/// What `PlayerSteering` keeps from frame to frame (`PlayerSteering` +0x10 to +0x38) and its "changed" flag (+0x25), which
/// decides whether `ApplySteering` (0x007636A0) asks `SteerDrive` again (0x00763CD0, 0x007636A0): the changed flag is set by
/// a kept direction that differs from this frame's, a backward flag (never set), a length (+0x20, before the direction was
/// made a unit) that differs, a camera yaw (+0x30, taken in `ApplySteering` unless free look holds it), a heading (+0x34) or a
/// facing (+0x38) that differs; `Update` (0x00764150) clears it after each frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SteeringKept {
    /// The direction kept (+0x10), a unit vector or zero.
    pub direction: Vec2,
    /// Its length before it was made a unit (+0x20).
    pub length: f32,
    /// The camera's yaw as the steering last took it (+0x30), degrees from 0 to 360.
    pub yaw: f32,
    pub heading: f32,
    pub facing: f32,
    pub changed: bool,
}

impl SteeringKept {
    /// `UpdateDirection`'s tail (0x00763CD0): the frame's direction and length kept, the flag set by a difference from the last.
    pub fn keep_direction(&mut self, direction: Vec2, length: f32) {
        self.changed |= direction != self.direction;
        self.changed |= self.length != length;
        self.direction = direction;
        self.length = length;
    }

    /// `ApplySteering` (0x007636A0), for a direction that is not zero: the camera's yaw in degrees (`GetYawDegrees` wrapped to 0
    /// to 360; `None` while free look holds the last), the heading the direction and the yaw make, the facing (the heading: the
    /// backward flag that would turn it 180 degrees is never set), and the drive asked for where anything changed or the
    /// creature is not driven (+0xB24). `run` is the length above 0.95 (0x00B1CEF0).
    pub fn apply_steering(&mut self, camera_yaw: Option<f32>, driven: bool) -> Option<paragon_core::drive::Steer> {
        if let Some(yaw) = camera_yaw {
            // 0x007636A0: `Angle::Wrap(GetYawDegrees, 0, [0x00AF2670])` (360.0).
            let yaw = paragon_core::wrap_degrees(yaw, STEERING_WRAP_MIN, STEERING_WRAP_MAX);
            if self.yaw != yaw {
                self.yaw = yaw;
                self.changed = true;
            }
        }
        // The heading is wrapped into 0 to 360, not -180 to 180: `Angle::Wrap(ToAngle(+0x10) + yaw, 0, [0x00AF2670])`, the CALL at
        // 0x0076373B (0x004EDD70); the facing is the same value.
        let heading = paragon_core::wrap_degrees(
            to_angle(self.direction) + self.yaw,
            STEERING_WRAP_MIN,
            STEERING_WRAP_MAX,
        );
        if self.heading != heading {
            self.heading = heading;
            self.changed = true;
        }
        if self.facing != heading {
            self.facing = heading;
            self.changed = true;
        }
        (self.changed || !driven).then(|| paragon_core::drive::Steer {
            heading,
            facing: heading,
            yaw: self.yaw,
            run: runs(self.length),
        })
    }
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
    walker.stop_movement(true);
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
    (mouse, inputs, buttons): (
        Res<ButtonInput<MouseButton>>,
        Res<crate::input::Inputs>,
        Res<crate::input::controls::MouseButtons>,
    ),
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time>,
    clock: Res<Time<Virtual>>,
    mut game: ResMut<crate::camera::GameCamera>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    // The controlled creature's clips, for the draw or sheathe over the legs a drive's first run asks.
    mut stances: Query<
        (&mut crate::scripting::performer::Performer, &mut AnimationPlayer),
        With<crate::movement::follow::Controlled>,
    >,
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
    // What the steering keeps (+0x10 to +0x38, +0x25), and whether the camera was being turned (+0x3E).
    mut kept: Local<SteeringKept>,
    mut turning_camera: Local<bool>,
    // Whether the game was paused when the steering last ran (`GameModeExplore::OnPausedChanged`, 0x0070B96F).
    mut was_paused: Local<bool>,
    // `GameModeExplore::s_steeringReset` (0x00C371B8): set by `FlagSteeringReset` (0x0070AB00, from `RetargetCamera` 0x0070BDF0,
    // from `Explore::Enter` 0x0070E820), which nothing clears: from the first time explore is entered (combat's enter calls
    // it too) `UpdateDirection` leaves the camera-turn latch alone and never turns a standing leader to the camera's way.
    mut steering_reset: Local<bool>,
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
    // `GameModeExplore::Update` runs `UpdatePlayerSteering` only where `CClientExoApp` byte +0x100 is 0 (the test at 0x0071314E,
    // the jump at 0x00713155): that byte is `SetWorldClocksStopped`'s (0x005D5540), set by a script cutscene's enter and by a pause.
    if world.0.world_held() {
        return;
    }
    // The explore mode updates no steering in a pause; the game going on again, `StopIfNoInput` (0x00763C90).
    let paused = clock.is_paused();
    if paused {
        *was_paused = true;
        return;
    }
    if std::mem::take(&mut *was_paused) {
        stop_if_no_input(&mut walker, kept.direction);
    }
    // `PlayerSteering::Update` (0x00764150) does nothing for a creature whose virtual 0x1D0 answers (a dead one: the same
    // test `UpdateMovement` 0x006BB890 makes), neither the keys nor the camera's latch.
    if let Some(object) = object
        && world.0.creature_dead(object.0)
    {
        return;
    }
    if world.0.interface.game_mode.is_explore_or_combat() {
        *steering_reset = true;
    }
    let free_look = inputs.is_down(NumberedInput::FreeLookMode);
    // The act button is the camera's CameraControlMode (input 14), which the explore and combat modes' groups allow alone.
    let look = world.0.interface.game_mode.is_explore_or_combat() && mouse.pressed(buttons.act);
    let down = |input| inputs.is_down(input);
    let driving = [
        down(NumberedInput::MoveCharacterForward) || down(NumberedInput::LookAndRunForward),
        down(NumberedInput::MoveCharacterBackward),
        down(NumberedInput::MoveCharacterRight) || (look && down(NumberedInput::MoveCameraRight)),
        down(NumberedInput::MoveCharacterLeft) || (look && down(NumberedInput::MoveCameraLeft)),
    ];
    // `ReadInput` (0x00763A00) reads nothing for a creature whose effects' flags have bit 0 (`Effect_DisableMovement`) or bit 7
    // (`Effect_DisableInput`) set (`GetEffectsFlags` 0x00A64740), whatever keys are down.
    let disabled = object.is_some_and(|o| {
        let data = install
            .as_deref()
            .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
        paragon_core::effects_flags(&world.0, data.as_ref().map(|d| d as &dyn paragon_core::Data), o.0) & 0x81 != 0
    });
    let wanted = if disabled {
        Vec2::ZERO
    } else {
        scale(driving, world.0.party_state.run)
    };
    let (unit, length) = read_direction(wanted, &mut game.trail);
    let direction = ease(kept.direction, unit, time.delta_secs());
    kept.keep_direction(direction, length);
    // The camera's way and the player's turning of it (0x00763CD0): when that ends with the leader standing, past 90 degrees
    // from the camera's way, the leader turns to it. With `s_steeringReset` set (the first explore enter, for good) the latch
    // is cleared and the function returns before all of that.
    let camera = to_angle(crate::camera::flat_forward(game.yaw()));
    let turning = self::turning_camera(
        look,
        free_look,
        motion.delta.x.round() as i32,
        down(NumberedInput::MoveCameraLeft),
        down(NumberedInput::MoveCameraRight),
    );
    // The latch asks the creature's mover state (+0xB20, 0x00763CD0 at its `*(this_00 + 0xb20) == 0` test), nothing else.
    let moving = mover_of(&walker) != paragon_core::drive::Mover::Idle;
    let past = turns_to_camera(camera, walker.facing.to_degrees());
    let turn = camera_latch(&mut turning_camera, *steering_reset, turning, past, moving);
    if turn {
        match object {
            Some(object) => {
                let data = install
                    .as_ref()
                    .map(|i| crate::scripting::install_data::InstallData::new(&i.0, None));
                let mut f = paragon_core::Functions::new(&mut world.0);
                f.data = data.as_ref().map(|d| d as &dyn paragon_core::Data);
                turn_to_angle(&mut f, object.0, camera);
            }
            None => walker.turning = Some(camera.to_radians()),
        }
    }
    if direction == Vec2::ZERO {
        if ends_drive(direction, walker.driven) {
            stop_drive(&mut walker);
        }
    } else {
        // `ApplySteering` (0x007636A0): the heading is the steering's direction turned by the camera's yaw (taken unless free look
        // holds the last), the facing the heading (S is a way 180 degrees from the camera's, never a backward walk), and the
        // drive is asked for again when anything the steering keeps changed (the direction, its length, the yaw, the heading) or
        // the creature is not driven (+0xB24); else the drive goes on as it was given. The gait is a length above 0.95 (the run
        // flag), so a toggle of run and walk with a key held asks again too.
        let yaw = (!free_look).then(|| to_angle(crate::camera::flat_forward(game.yaw())));
        if let Some(steer) = kept.apply_steering(yaw, walker.driven) {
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
                        direction: paragon_core::drive::from_angle(steer.heading),
                        facing: paragon_core::drive::from_angle(steer.heading),
                        run: steer.run,
                    },
                ),
            }
        }
    }
    kept.changed = false;
    let Some(object) = object else { return };
    // `CSSubActionHandler::Drive` (0x007A8C20), each frame the creature's current command is a drive.
    let data = install
        .as_deref()
        .map(|install| crate::scripting::install_data::InstallData::new(&install.0, None));
    // `IsInCombat` (0x006A2580) as the move update asks it of the creatures in the way, CALL 0x007A959B in 0x007A9130.
    let in_combat = |w: &paragon_core::World, o: u32| paragon_core::approach::is_in_combat(w, o); // CALL 0x007A959B
    let now = crate::scripting::creature_clock(&world);
    let mut f = paragon_core::Functions::new(&mut world.0);
    if let Some(data) = data.as_ref() {
        f.data = Some(data);
    }
    let Some(step) = paragon_core::drive::drive(&mut f, object.0, mover_of(&walker)) else {
        return;
    };
    // `Drive`'s first run (0x007A8DC2): `SetWeaponState` (0x007A4F90) with the command's mode and its overlay set: a creature out
    // of combat whose template does not have its weapons drawn sheathes them over the legs as the walk begins; one in combat
    // or whose template draws takes them out. `CheckModalAbilities` follows (core's `step`).
    if let Some(mode) = step.weapon_mode
        && let Ok((mut performer, mut player)) = stances.single_mut()
    {
        crate::scripting::performer::set_weapon_state(f.world, &mut performer, &mut player, object.0, mode, now);
    }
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

/// `CCCreature::TurnToAngle` (0x006ADE40): the creature turned to the engine angle `angle` (degrees), the way given as
/// `Vector3::FromAngle` (-sin a, cos a, 0; the `FSINCOS` at 0x006ADE71), which is [`paragon_core::command_turn`] of the
/// script facing. A turn it already has takes the new way instead of a second one being queued: where the command at the
/// head of its list (+0x2DC) is not a turn (0x29, 0x006ADEA3), the first queued turn (the list +0x2CC, 0x006ADF35) has its
/// vector 0 set (`SetVector(0)`, 0x006ADEFF). Where the head is a turn, the exe looks among its sub-actions for a 0x28
/// (0x006ADED4); a turn runs a 0x2A (`TurnStart` 0x00742200), so none is found and nothing is turned. Else
/// `QueueTurnCommand` (0x006A22D0): a turn queued (override -1, commands.gda's row 41, `QueueCommand` 0x0073CD10) only where
/// the creature has no command (`GetCurrentCommandType` 0x0073C600 is 0).
pub fn turn_to_angle(f: &mut paragon_core::Functions, o: u32, angle: f32) {
    let command = paragon_core::command_turn(paragon_core::mirror_facing(angle));
    let way = command.vectors[0];
    let Some(object) = f.world.get_mut(o) else {
        return;
    };
    let head_turns = object
        .current
        .as_ref()
        .or(object.commands.front())
        .is_some_and(|c| c.kind == paragon_core::TURN);
    if !head_turns && let Some(queued) = object.commands.iter_mut().find(|c| c.kind == paragon_core::TURN) {
        match queued.vectors.first_mut() {
            Some(v) => *v = way,
            None => queued.vectors.push(way),
        }
        return;
    }
    if paragon_core::current_command_type(f.world, o) == 0 {
        paragon_core::queue_new_command(f, o, command, -1, false);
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
    // `Drive` gives the controller its direction (`SetDesiredDirection` 0x007A23C0, +0x7C) and its facing
    // (`SetDesiredFacing` 0x00A638B0, +0x8C).
    walker.move_dir = direction;
    walker.desired_facing = Vec2::from(apply.facing);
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

    /// 0x00763FD7..0x00764008: past 90 degrees with the mover not idle (+0xB20) the latch is set again, and the creature is
    /// turned once it stands.
    #[test]
    fn the_camera_latch_waits_for_the_creature_to_stand() {
        let mut latch = true;
        assert!(!camera_latch(&mut latch, false, false, true, true));
        assert!(latch);
        assert!(camera_latch(&mut latch, false, false, true, false));
        assert!(!latch);
    }

    /// 0x00763E5B..0x00763E6E: `s_steeringReset` set clears the latch and turns nothing, whatever else holds.
    #[test]
    fn the_steering_reset_clears_the_latch_and_turns_nothing() {
        let mut latch = true;
        assert!(!camera_latch(&mut latch, true, false, true, false));
        assert!(!latch);
        let mut latch = false;
        assert!(!camera_latch(&mut latch, true, true, true, false));
        assert!(!latch, "turning does not set it either");
    }

    /// 0x00763F0D..0x00764008: while the camera is turned the latch is set and nothing is turned.
    #[test]
    fn turning_the_camera_sets_the_latch() {
        let mut latch = false;
        assert!(!camera_latch(&mut latch, false, true, true, false));
        assert!(latch);
        assert!(!camera_latch(&mut latch, false, true, true, false));
        assert!(latch);
    }

    /// 0x00763F24, 0x00763F2D, 0x00763FCA..0x00763FD5: not turning with the latch clear does nothing; with it set the latch
    /// is cleared, and within 90 degrees, or with a NaN angle, nothing is turned and it stays cleared.
    #[test]
    fn the_latch_ending_within_ninety_degrees_turns_nothing() {
        let mut latch = false;
        assert!(!camera_latch(&mut latch, false, false, true, false));
        assert!(!latch, "no latch, no turn");
        assert!(!turns_to_camera(0.0, IDLE_TURN), "90 degrees itself is within");
        assert!(turns_to_camera(0.0, IDLE_TURN + 1.0));
        assert!(
            !turns_to_camera(170.0, -170.0),
            "the difference is wrapped: 20 degrees apart"
        );
        assert!(!turns_to_camera(0.0, f32::NAN));
        assert!(!turns_to_camera(f32::NAN, 0.0));
        let mut latch = true;
        assert!(!camera_latch(&mut latch, false, false, false, false));
        assert!(!latch);
        let mut latch = true;
        assert!(!camera_latch(&mut latch, false, false, false, true));
        assert!(!latch, "a moving creature within 90 degrees does not set it again");
    }

    /// 0x00763E71..0x00763F0B: the act button without free look and a mouse x not 0, or input 26 or 27.
    #[test]
    fn the_camera_is_turned_by_the_act_button_and_mouse_or_its_keys() {
        assert!(turning_camera(true, false, 1, false, false));
        assert!(turning_camera(true, false, -3, false, false));
        assert!(!turning_camera(true, false, 0, false, false), "no mouse x");
        assert!(!turning_camera(true, true, 1, false, false), "free look");
        assert!(!turning_camera(false, false, 1, false, false), "no act button");
        assert!(turning_camera(false, true, 0, true, false));
        assert!(turning_camera(false, true, 0, false, true));
        assert!(!turning_camera(false, false, 0, false, false));
    }

    /// 0x00763D89..0x00763D92: a key direction clears the trail (following off, countdown -1), on or counting down.
    #[test]
    fn a_key_direction_clears_the_trail() {
        let mut trail = paragon_core::camera::Trail {
            following: true,
            wait: 0.25,
        };
        read_direction(Vec2::new(0.0, 0.5), &mut trail);
        assert!(!trail.following);
        assert_eq!(trail.wait, -1.0);
        let mut trail = paragon_core::camera::Trail {
            following: false,
            wait: 0.25,
        };
        read_direction(Vec2::new(-1.0, 0.0), &mut trail);
        assert_eq!(trail.wait, -1.0);
    }

    /// 0x00763D97: no key direction leaves the trail as it was.
    #[test]
    fn no_key_direction_leaves_the_trail() {
        let on = paragon_core::camera::Trail {
            following: true,
            wait: 0.25,
        };
        let mut trail = on;
        read_direction(Vec2::ZERO, &mut trail);
        assert_eq!(trail, on);
    }

    /// 0x00763D99..0x00763DCA: the length is that of the direction as read, not of the unit made from it.
    #[test]
    fn the_length_is_the_directions_as_read() {
        let mut trail = paragon_core::camera::Trail::default();
        assert_eq!(read_direction(Vec2::new(0.0, 0.5), &mut trail).1, 0.5);
        assert_eq!(read_direction(Vec2::new(-1.0, 0.0), &mut trail).1, 1.0);
        let (_, length) = read_direction(Vec2::new(1.0, 1.0), &mut trail);
        assert!((length - 2.0f32.sqrt()).abs() < 1e-6);
        assert_eq!(read_direction(Vec2::ZERO, &mut trail).1, 0.0);
    }

    /// 0x00763DCE..0x00763DF4: a direction longer than 1e-6 is made a unit vector.
    #[test]
    fn the_direction_is_made_a_unit_above_the_threshold() {
        let mut trail = paragon_core::camera::Trail::default();
        let (unit, _) = read_direction(Vec2::new(0.5, 0.5), &mut trail);
        assert!((unit.length() - 1.0).abs() < 1e-6);
        assert!((unit.x - unit.y).abs() < 1e-6);
        assert_eq!(read_direction(Vec2::new(0.0, 0.5), &mut trail).0, Vec2::Y);
        let (unit, _) = read_direction(Vec2::new(0.0, UNIT_LENGTH * 2.0), &mut trail);
        assert!((unit - Vec2::Y).length() < 1e-6, "just above the threshold");
    }

    /// The jump at 0x00763DDD: a direction no longer than 1e-6 is kept as read, not made zero.
    #[test]
    fn a_direction_under_the_threshold_is_kept_as_read() {
        let mut trail = paragon_core::camera::Trail::default();
        let tiny = Vec2::new(0.0, UNIT_LENGTH / 2.0);
        let (unit, length) = read_direction(tiny, &mut trail);
        assert_eq!(unit, tiny);
        assert!((length - UNIT_LENGTH / 2.0).abs() < 1e-9);
        assert_eq!(read_direction(Vec2::ZERO, &mut trail), (Vec2::ZERO, 0.0));
    }

    /// 0x00763E15..0x00763E31: a direction one float step from the kept one counts as changed (exact compare).
    #[test]
    fn a_direction_differing_by_one_float_step_is_a_change() {
        let mut kept = SteeringKept::default();
        kept.keep_direction(Vec2::Y, 1.0);
        kept.changed = false;
        kept.keep_direction(Vec2::Y, 1.0);
        assert!(!kept.changed);
        kept.keep_direction(Vec2::new(0.0, f32::from_bits(1.0f32.to_bits() - 1)), 1.0);
        assert!(kept.changed);
    }

    /// 0x00763E2A..0x00763E4E: a length that differs, a NaN included, is a change.
    #[test]
    fn a_length_that_differs_or_is_nan_is_a_change() {
        let mut kept = SteeringKept::default();
        kept.keep_direction(Vec2::Y, 1.0);
        kept.changed = false;
        kept.keep_direction(Vec2::Y, 0.5);
        assert!(kept.changed);
        kept.changed = false;
        kept.keep_direction(Vec2::Y, f32::NAN);
        assert!(kept.changed);
        kept.changed = false;
        kept.keep_direction(Vec2::Y, f32::NAN);
        assert!(kept.changed, "NaN against NaN differs too");
    }

    /// 0x00763E31, 0x00763E4E: the flag is only OR-ed: a frame like the last leaves it set.
    #[test]
    fn the_changed_flag_is_never_cleared_here() {
        let mut kept = SteeringKept::default();
        kept.keep_direction(Vec2::Y, 1.0);
        assert!(kept.changed);
        kept.keep_direction(Vec2::Y, 1.0);
        assert!(kept.changed);
    }

    /// 0x00763E51..0x00763E54: the direction and length are kept as given each frame.
    #[test]
    fn the_direction_and_length_are_kept() {
        let mut kept = SteeringKept::default();
        kept.keep_direction(Vec2::X, 0.5);
        assert_eq!((kept.direction, kept.length), (Vec2::X, 0.5));
        kept.keep_direction(Vec2::ZERO, 0.0);
        assert_eq!((kept.direction, kept.length), (Vec2::ZERO, 0.0));
    }

    /// 0x00763E07: the unit direction is eased from the kept one, at the turn rate, before it is kept.
    #[test]
    fn the_direction_is_eased_from_the_kept_one_before_it_is_kept() {
        let mut kept = SteeringKept::default();
        kept.keep_direction(Vec2::Y, 1.0);
        let mut trail = paragon_core::camera::Trail::default();
        let (unit, length) = read_direction(Vec2::new(1.0, 0.0), &mut trail);
        let dt = 0.05;
        let eased = ease(kept.direction, unit, dt);
        kept.keep_direction(eased, length);
        assert!((to_angle(kept.direction) + TURN_RATE * dt).abs() < 1e-3);
        assert_eq!(kept.length, 1.0);
    }

    fn turn_world() -> (paragon_core::World, u32) {
        let mut w = paragon_core::World::default();
        let area = w.add(paragon_core::ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
        let c = w.add(paragon_core::ObjectType::Creature, "c", "c", area, [0.0; 3]);
        (w, c)
    }

    fn camera_way(angle: f32) -> [f32; 3] {
        let a = angle.to_radians();
        [-a.sin(), a.cos(), 0.0]
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// 0x006A22D0 from 0x006ADF5F: a creature with no command is given a turn (0x29) to the angle's way (-sin a, cos a, 0).
    #[test]
    fn turn_to_angle_queues_a_turn_where_there_is_no_command() {
        let (mut w, c) = turn_world();
        let mut f = paragon_core::Functions::new(&mut w);
        turn_to_angle(&mut f, c, 30.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, paragon_core::TURN);
        assert!(
            near(o.commands[0].vectors[0], camera_way(30.0)),
            "{:?}",
            o.commands[0].vectors
        );
    }

    /// 0x006ADF31..0x006ADEFF: behind a head that is not a turn, a queued turn takes the new way, and nothing is queued.
    #[test]
    fn turn_to_angle_re_aims_a_queued_turn() {
        let (mut w, c) = turn_world();
        let o = w.get_mut(c).unwrap();
        o.commands.push_back(paragon_core::CommandData {
            kind: paragon_core::WAIT,
            ..Default::default()
        });
        o.commands.push_back(paragon_core::command_turn(0.0));
        let mut f = paragon_core::Functions::new(&mut w);
        turn_to_angle(&mut f, c, -45.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 2);
        assert_eq!(o.commands[1].kind, paragon_core::TURN);
        assert!(near(o.commands[1].vectors[0], camera_way(-45.0)));
    }

    /// 0x006ADEA3..0x006ADF56 then 0x006A2307: a turn at the head is not re-aimed (its sub-action is 0x2A, not 0x28), and
    /// with a command at the head no turn is queued.
    #[test]
    fn turn_to_angle_leaves_a_turn_at_the_head_and_a_busy_creature() {
        let (mut w, c) = turn_world();
        let first = paragon_core::command_turn(0.0);
        w.get_mut(c).unwrap().commands.push_back(first.clone());
        let mut f = paragon_core::Functions::new(&mut w);
        turn_to_angle(&mut f, c, 90.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].vectors, first.vectors);

        let (mut w, c) = turn_world();
        w.get_mut(c).unwrap().commands.push_back(paragon_core::CommandData {
            kind: paragon_core::WAIT,
            ..Default::default()
        });
        let mut f = paragon_core::Functions::new(&mut w);
        turn_to_angle(&mut f, c, 90.0);
        let o = w.get(c).unwrap();
        assert_eq!(o.commands.len(), 1);
        assert_eq!(o.commands[0].kind, paragon_core::WAIT);
    }

    /// `ApplySteering` asks the drive again on any change of what the steering keeps, a length alone included (the run and walk
    /// toggle with a key held), and only then while the creature is driven.
    #[test]
    fn the_drive_is_asked_again_when_only_the_length_changes() {
        let mut kept = SteeringKept::default();
        // First frame: W held, running, the camera at yaw 10.
        kept.keep_direction(Vec2::Y, 1.0);
        let first = kept.apply_steering(Some(10.0), false).expect("not driven: asked");
        assert!(first.run);
        kept.changed = false;
        // The same frame again, driven: not asked.
        kept.keep_direction(Vec2::Y, 1.0);
        assert!(kept.apply_steering(Some(10.0), true).is_none());
        kept.changed = false;
        // The run toggled to a walk (length 0.5): the heading and yaw are the same, the gait is not.
        kept.keep_direction(Vec2::Y, 0.5);
        let walk = kept
            .apply_steering(Some(10.0), true)
            .expect("a length change asks again");
        assert!(!walk.run);
        kept.changed = false;
        // The camera turned: the yaw changes the heading.
        kept.keep_direction(Vec2::Y, 0.5);
        assert!(kept.apply_steering(Some(20.0), true).is_some());
        kept.changed = false;
        // Free look holds the yaw: the camera turning asks nothing.
        kept.keep_direction(Vec2::Y, 0.5);
        assert!(kept.apply_steering(None, true).is_none());
        kept.changed = false;
        // Released and pressed again between two asks, still driven (it stops): the direction differs from the zero kept.
        kept.keep_direction(Vec2::ZERO, 0.0);
        kept.changed = false;
        kept.keep_direction(Vec2::Y, 0.5);
        assert!(kept.apply_steering(Some(20.0), true).is_some());
    }

    /// Fixture: the heading of a straight-ahead direction under a camera yaw of -90, wrapped into 0 to 360.
    const WRAPPED_HEADING: f32 = 270.0;
    /// Fixture: how close a float heading must come.
    const HEADING_TOLERANCE: f32 = 1e-3;

    /// `ApplySteering` (0x007636A0, the CALL at 0x0076373B): the camera's yaw and the heading are both kept from 0 to 360 degrees.
    #[test]
    fn apply_steering_wraps_the_yaw_and_the_heading_into_0_360() {
        let mut kept = SteeringKept::default();
        kept.keep_direction(Vec2::Y, 1.0);
        let steer = kept.apply_steering(Some(-90.0), false).unwrap();
        assert_eq!(kept.yaw, 270.0);
        assert!(
            (steer.heading - WRAPPED_HEADING).abs() < HEADING_TOLERANCE,
            "{}",
            steer.heading
        );
        assert_eq!(steer.facing, steer.heading);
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
