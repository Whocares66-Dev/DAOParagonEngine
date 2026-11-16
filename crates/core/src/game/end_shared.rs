//! The movement and animation half of `Commands::EndShared` (0x00746900) and the rules around it, as plain data (#392; the
//! specs endshared-movement.md and movement-batch.md of the movement batch, each fact checked twice in the exe).
//!
//! - **The controller's states** (`MovementController` +0xF0: 0 idle, 1 walk, 2 run, 3 stopping, 4 turning in place):
//!   [`request_stop`] (`RequestStop` 0x00A63AC0) and the tail of the controller's update ([`update_tail`], 0x00A644E0): in
//!   state 3 or 4 the speed is 0 at the next update, with no ramp, and `FollowPath` is not called; state 3 leaves when the
//!   animation controller's mode is out of start, stop and turn.
//! - **The root motion's hold** ([`RootHold`], `RootMotion` +0x3C..+0x6A of the animation object at +0x80): `Start`
//!   (0x00A65BD0) on every successful play of a clip other than the looping one already playing, held only for a clip with
//!   a gob track; `Reset` (0x00A65CF0) at its callers; EndShared clears the three ease flags and nothing else.
//! - **The loaded shot** ([`LoadedShots`], the creature's projectile queue at +0x158 and the look-at's byte +0x0E): set at
//!   the animation event "Projectile Load" (0x006B6F60), cleared at the launch (0x006AFA40) and at the command's end
//!   (`ReleaseLookAtAndProjectiles` 0x00745D70), which lets go the first half of what is queued.
//!
//! The host (the app crate) keeps the components; it asks these for the decision and writes the answer back.

/// `MovementController::RequestStop` (0x00A63AC0): a walk or a run (1, 2) goes to stopping (3), a standing turn (4) to idle (0),
/// anything else stays. It touches nothing but the state (the path is left; `SelectPrimaryPath` only reselects).
pub fn request_stop(state: i32) -> i32 {
    match state {
        1 | 2 => 3,
        4 => 0,
        s => s,
    }
}

/// What a command's end does to a creature's movement controller (`EndShared` 0x00746A0C-0x00746A4C): the stop is asked unless
/// the keys drive it (`+0xF4`, creature +0xB24), the move target (+0xD0, +0xF7, +0xC0..+0xC8, +0xF8) is dropped in the same
/// branch, and `SelectPrimaryPath` (0x00A632C0) runs always.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndMovement {
    /// `RequestStop` and the move target cleared (`!driven`).
    pub stop: bool,
    /// `mc.current_path = mc.primary_path`: the next walk is searched on the primary path object.
    pub select_primary_path: bool,
}

pub fn end_movement(driven: bool) -> EndMovement {
    EndMovement {
        stop: !driven,
        select_primary_path: true,
    }
}

/// A creature's command ends on its movement controller: a turn's own end first (`Commands::TurnEnd` 0x00746E10,
/// [`MovementController::turn_end`] where `turn_end`), then the shared end's stop unless the keys drive it ([`end_movement`]:
/// [`MovementController::stop_movement`] and the move target dropped). The turn's state 0 clears the drive where it changes the
/// state (`SetState` 0x00A63800 does nothing for a state already 0), so the shared end after it stops, and finding the
/// state 0 asks no stop clip.
///
/// [`MovementController::turn_end`]: crate::ai::movement::movement_controller::MovementController::turn_end
/// [`MovementController::stop_movement`]: crate::ai::movement::movement_controller::MovementController::stop_movement
pub fn end_controller<N>(
    controller: &mut crate::ai::movement::movement_controller::MovementController<N>,
    turn_end: bool,
) {
    if turn_end {
        controller.turn_end();
    }
    if end_movement(controller.driven).stop {
        controller.stop_movement(true);
        controller.move_target = None;
    }
}

/// What the controller's update (`MovementController::Update` 0x00A644E0) does about its state before the animation
/// controller runs: in state 3 or 4 it turns toward the stored facing and writes the current speed 0 at once (0x00A64565..67),
/// and neither `StepPosition` (driven) nor `FollowPath` runs; in states 1 and 2 it steps (the eased speed, [`crate::ai::movement::eased_speed`]).
pub fn steps_along_path(state: i32) -> bool {
    !matches!(state, 3 | 4)
}

/// The current speed the update leaves: 0 in state 3 or 4, else the speed it had.
pub fn speed_after_update(state: i32, speed: f32) -> f32 {
    if steps_along_path(state) { speed } else { 0.0 }
}

/// The animation controller's modes (`MovementAnimController` +0x54): bits 0x1C are start (4), stop (8) and turn (0x10).
pub const MODE_START_STOP_TURN: u32 = 0x1C;

/// The state after the update's tail (0x00A644E0): state 3 goes to 0 when there is no animation controller, or its motion-busy
/// gate (+0x74) is clear (addr-lib-agent's second read), or its mode is out of start, stop and turn (`SetState(0)`, the
/// desired facing set); else it stays in 3. State 4 is left by [`turn_done`].
pub fn update_tail(state: i32, anim_controller: bool, mode: u32) -> i32 {
    if state == 3 && (!anim_controller || mode & MODE_START_STOP_TURN == 0) {
        0
    } else {
        state
    }
}

/// State 4's tail: the turn is over when the creature's facing is within the angle of the stored one (`AngleBetween` >=
/// 0.999999 means the turn goes on) and no gob clip is held by the animation controller's base (+0xC0).
pub fn turn_done(angle_between: f32, holds_gob_clip: bool) -> bool {
    angle_between < 0.999_999 && !holds_gob_clip
}

/// The root motion's hold: the clip it places a creature by, the clock and the three ease flags of a placement. Time and
/// end time are milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RootHold {
    /// +0x40: the clip held; false when none or when the clip has no gob track.
    pub clip: bool,
    /// +0x3C.
    pub time_ms: i32,
    /// +0x64.
    pub end_ms: i32,
    /// +0x68: ease the position toward the target (set by `SetRootMotionTargetPosition`).
    pub ease_position: bool,
    /// +0x69: ease the yaw (set by `SetRootMotionTargetYaw`).
    pub ease_yaw: bool,
    /// +0x6A: run the update with no clip held (a melee swing's lunge, `DisableControllerCollision`).
    pub lunge: bool,
}

impl RootHold {
    /// `RootMotion::Start` (0x00A65BD0): the clock to 0 and the clip held if it has a gob track (replacing the one held, or
    /// clearing it); the target and the flags are not touched.
    pub fn start(&mut self, has_gob: bool) {
        self.time_ms = 0;
        self.clip = has_gob;
    }

    /// `RootMotion::Reset` (0x00A65CF0), which `CCCreature::ResetRootMotion` (0x006A2150) runs on the animation's root motion (its
    /// callers: 0x006B6F52, 0x006AABC1, 0x006BFC91): a no-op when no clip is held (so it does not clear the flags then); else the clock,
    /// the clip, the end time and the three flags cleared.
    pub fn reset(&mut self) {
        if self.clip {
            *self = Self::default();
        }
    }

    /// EndShared's `animation +0xE8..+0xEA = 0` (0x00746AE8 region): the flags only; the held clip, the target and the end
    /// time stay, so a clip's own root motion keeps playing.
    pub fn end_shared(&mut self) {
        self.ease_position = false;
        self.ease_yaw = false;
        self.lunge = false;
    }

    /// Whether `RootMotion::Update` produces an output: a clip held, or the lunge flag.
    pub fn runs(&self) -> bool {
        self.clip || self.lunge
    }

    /// What `CCCreature::Play` (0x006AA7E0) does to the hold: `AnimBase::PlayAnimationById` runs `Start` only if the play
    /// succeeded (a failed play leaves the old clip held), and `PlayCurrentAnimation` (0x00A5F9C0) returns before it when the
    /// clip is a loop already playing and unchanged.
    pub fn played(&mut self, succeeded: bool, same_loop_already_playing: bool, has_gob: bool) {
        if succeeded && !same_loop_already_playing {
            self.start(has_gob);
        }
    }
}

/// The loaded shot of a shooter: its queue of projectiles made at "Projectile Load" and not yet launched (the object's list at
/// +0x158) and the look-at's byte +0x0E.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedShots {
    /// Projectile ids, the oldest first.
    pub queue: Vec<u32>,
    /// The look-at's alternate part set (+0x0B..+0x0D: eyes, head, body) that `LookAt::Apply` uses while the shot is loaded: as
    /// `InitState` makes it (0x006C9F80) until the projectile load writes [`LOADED_LOOK_PARTS`] there.
    pub look_parts: [bool; 3],
    /// The look-at's loaded-shot set (parts: eyes 0, head 0, body 1) is the one `LookAt::Apply` uses (0x006CA990).
    pub look_loaded: bool,
}

/// The look-at's alternate parts the projectile load sets: bytes +0x0B, +0x0C and +0x0D := 0, 0, 1 (eyes and head off, body on), the
/// stores at 0x006B72DD of `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60).
pub const LOADED_LOOK_PARTS: [bool; 3] = [false, false, true];

/// The alternate set `InitState` (0x006C9F80) makes: eyes and head on, the body off.
const INITIAL_LOOK_PARTS: [bool; 3] = [true, true, false];

impl Default for LoadedShots {
    fn default() -> Self {
        Self {
            queue: Vec::new(),
            look_parts: INITIAL_LOOK_PARTS,
            look_loaded: false,
        }
    }
}

impl LoadedShots {
    /// `CCCreature::OnAnimEventProjectileLoad` (0x006B6F60) once a projectile was made: queued, and the look-at's loaded set
    /// on.
    pub fn on_anim_event_projectile_load(&mut self, projectile: u32) {
        self.queue.push(projectile);
        self.load_look_at();
    }

    /// The look-at's half of the load alone, for a projectile the host keeps apart from this queue (an ability's: the stores at
    /// 0x006B72DD come after either kind of projectile is made).
    pub fn load_look_at(&mut self) {
        // The look-at's loaded set from 0x006B72DD: +0x0B..+0x0D := 0, 0, 1 ([`LOADED_LOOK_PARTS`]), then +0x0E := 1 ([`LoadedShots::look_loaded`]).
        self.look_parts = LOADED_LOOK_PARTS;
        self.look_loaded = true;
    }

    /// `RaiseProjectileLaunched` (0x006AFA40): the byte cleared first, then `CCObject::RaiseProjectileLaunched` pops the
    /// oldest and answers it (the host marks it flying and spends the ammunition).
    pub fn launched(&mut self) -> Option<u32> {
        self.look_loaded = false;
        (!self.queue.is_empty()).then(|| self.queue.remove(0))
    }

    /// `Commands::ReleaseLookAtAndProjectiles` (0x00745D70): the byte cleared, and the queue's first half popped (the loop
    /// re-reads the shrinking size against a rising count, addr-lib-agent's second read: [`release_count`]); the ids are the
    /// projectiles `CProjectileManager::RemoveProjectile` (0x00679B90) destroys: no impact, no ammunition, no script event.
    pub fn release_look_at_and_projectiles(&mut self) -> Vec<u32> {
        self.look_loaded = false;
        let n = release_count(self.queue.len());
        self.queue.drain(..n).collect()
    }
}

/// How many of `size` queued ids the release pops: `if size != 0 { do { pop; i += 1 } while i < size }` with the size read
/// anew each pass, so ceil(size / 2).
pub fn release_count(size: usize) -> usize {
    let (mut i, mut left) = (0, size);
    if left != 0 {
        loop {
            left -= 1;
            i += 1;
            if i >= left {
                break;
            }
        }
    }
    i
}

/// What EndShared asks of the host for a creature whose command ended (drained from [`crate::world::World::command_ends`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEnd {
    pub object: u32,
    /// The command was an attack: its end handler (`Commands::AttackEnd` 0x00746B30) runs `CCCreature::ClearRootMotionFlags`
    /// (0x006A3CD0) on the creature before `EndShared`, so the root motion's end time is zeroed with its flags
    /// (`RootMotion::clear_root_motion_flags`); any other end clears the flags alone.
    pub clear_root_motion_flags: bool,
    /// The command was a turn: its end handler (`Commands::TurnEnd` 0x00746E10) zeroes the creature's desired facing and
    /// sets its controller's state 0 before `EndShared`
    /// ([`crate::ai::movement::movement_controller::MovementController::turn_end`]).
    pub turn_end: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RequestStop 0x00A63AC0: 1 and 2 to 3, 4 to 0, 0 and 3 alone.
    #[test]
    fn request_stop_maps_the_states_as_the_exe_does() {
        assert_eq!([0, 1, 2, 3, 4].map(request_stop), [0, 3, 3, 3, 0]);
    }

    /// EndShared 0x00746A0C: stop unless driven; the primary path always.
    #[test]
    fn a_command_end_stops_a_walker_unless_the_keys_drive_it() {
        assert_eq!(
            end_movement(false),
            EndMovement {
                stop: true,
                select_primary_path: true
            }
        );
        assert_eq!(
            end_movement(true),
            EndMovement {
                stop: false,
                select_primary_path: true
            }
        );
    }

    /// 0x00A644E0: in state 3 and 4 no step, the speed 0 at once (no 8 m/s ramp); 1 and 2 keep it.
    #[test]
    fn states_three_and_four_zero_the_speed_with_no_ramp_and_no_path_step() {
        for s in [3, 4] {
            assert!(!steps_along_path(s));
            assert_eq!(speed_after_update(s, 4.0), 0.0);
        }
        for s in [0, 1, 2] {
            assert_eq!(speed_after_update(s, 4.0), 4.0);
        }
        assert!(steps_along_path(2));
    }

    /// State 3 stays while the animation controller is in start, stop or turn mode, and ends at once with no clip (mode 1
    /// idle), with no controller, or when the mode has left them.
    #[test]
    fn state_three_ends_when_the_animation_mode_leaves_start_stop_turn() {
        assert_eq!(update_tail(3, true, 8), 3);
        assert_eq!(update_tail(3, true, 4), 3);
        assert_eq!(update_tail(3, true, 0x10), 3);
        assert_eq!(update_tail(3, true, 1), 0);
        assert_eq!(update_tail(3, true, 2), 0);
        assert_eq!(update_tail(3, false, 8), 0);
        assert_eq!(update_tail(2, true, 1), 2);
        assert!(turn_done(0.5, false));
        assert!(!turn_done(0.5, true));
        assert!(!turn_done(1.0, false));
    }

    /// `RootMotion::Start` (0x00A65BD0, +0x40 = 0 at 0x00A65BFB when `AnimClip::HasGobAnim` 0x00A38F20 says no): a clip
    /// without a gob track lets go the clip held and holds none, so the root motion runs no more.
    #[test]
    fn root_motion_start_0x00a65bd0_holds_no_clip_without_a_gob_track() {
        let mut h = RootHold {
            clip: true,
            time_ms: 400,
            ..Default::default()
        };
        h.start(false);
        assert!(!h.clip);
        assert_eq!(h.time_ms, 0);
        assert!(!h.runs());
    }

    /// RootMotion::Start/Reset (0x00A65BD0, 0x00A65CF0) and the play that calls Start (0x00A5E670, 0x00A5F9C0).
    #[test]
    fn root_motion_start_replaces_the_clip_and_reset_is_a_no_op_without_one() {
        let mut h = RootHold {
            ease_position: true,
            ease_yaw: true,
            lunge: true,
            end_ms: 300,
            ..Default::default()
        };
        // Reset with no clip held does not clear the flags.
        h.reset();
        assert!(h.ease_position && h.lunge && h.end_ms == 300);
        // A pose with a gob track holds it; the flags and target survive Start.
        h.played(true, false, true);
        assert!(h.clip && h.ease_yaw && h.end_ms == 300);
        // A pose without one clears the held clip (the replaced clip's root motion is over).
        h.time_ms = 500;
        h.played(true, false, false);
        assert!(!h.clip && h.time_ms == 0);
        // A failed play leaves the old clip held; the same loop already playing does not restart.
        h.played(true, false, true);
        h.time_ms = 700;
        h.played(false, false, false);
        assert!(h.clip && h.time_ms == 700);
        h.played(true, true, false);
        assert!(h.clip && h.time_ms == 700);
        // Reset with a clip clears all.
        h.reset();
        assert_eq!(h, RootHold::default());
    }

    /// `AnimBase::PlayCurrentAnimation` (0x00A5F9C0): `RootMotion::Start` (0x00A65BD0, the call at 0x00A5FAB7) runs only after
    /// a play that succeeds (the test at 0x00A5FA72). The early return for a looping animation already playing (0x00A5FA21)
    /// skips Start even when the play would succeed. Both keep the held clip, its clock and its end time.
    #[test]
    fn play_current_animation_0x00a5f9c0_starts_root_motion_only_on_a_successful_play() {
        let held = RootHold {
            clip: true,
            time_ms: 700,
            end_ms: 300,
            ..Default::default()
        };
        let mut h = held;
        h.played(false, false, false);
        assert_eq!(h, held, "a failed play keeps the old clip held");
        h.played(true, true, false);
        assert_eq!(h, held, "the loop already playing is not started again");
        h.played(true, false, false);
        assert_eq!(
            (h.clip, h.time_ms, h.end_ms),
            (false, 0, 300),
            "a successful play starts the hold over"
        );
    }

    /// `CCCreature::ResetRootMotion` (0x006A2150) of a creature with no animation, or an animation whose root motion holds
    /// nothing (the JZ at 0x006A215D, then 0x00A65CF5): nothing is reset and nothing is made.
    #[test]
    fn reset_root_motion_0x006a2150_of_nothing_held_leaves_it_empty() {
        let mut h = RootHold::default();
        h.reset();
        assert_eq!(h, RootHold::default());
    }

    /// `CCCreature::ResetRootMotion` (0x006A2150) -> `RootMotion::Reset` (0x00A65CF0) of a root motion holding a clip (+0x40):
    /// the clock (+0x3C), the clip, the end time (+0x64) and the three flags (+0x68, +0x69, +0x6A) all to 0.
    #[test]
    fn reset_root_motion_0x006a2150_clears_a_held_clip_with_its_clock_end_and_flags() {
        let mut h = RootHold {
            clip: true,
            time_ms: 250,
            end_ms: 400,
            ease_position: true,
            ease_yaw: true,
            lunge: true,
        };
        h.reset();
        assert_eq!(h, RootHold::default());
        assert!(!h.runs(), "nothing left to run");
    }

    /// `CCCreature::ResetRootMotion` (0x006A2150) -> `RootMotion::Reset` (0x00A65CF0) of a root motion holding no clip: the
    /// return at 0x00A65CF5 leaves the clock, the end time and every flag, so a lunge runs on.
    #[test]
    fn reset_root_motion_0x006a2150_without_a_clip_leaves_the_flags_and_times() {
        let held = RootHold {
            clip: false,
            time_ms: 250,
            end_ms: 400,
            ease_position: true,
            ease_yaw: false,
            lunge: true,
        };
        let mut h = held;
        h.reset();
        assert_eq!(h, held);
        assert!(h.runs(), "the lunge still runs");
    }

    /// EndShared clears the three flags and keeps the clip: the knockdown's fall goes on.
    #[test]
    fn end_shared_clears_the_ease_flags_and_keeps_the_clip() {
        let mut h = RootHold {
            clip: true,
            time_ms: 400,
            end_ms: 900,
            ease_position: true,
            ease_yaw: true,
            lunge: true,
        };
        h.end_shared();
        assert_eq!(
            h,
            RootHold {
                clip: true,
                time_ms: 400,
                end_ms: 900,
                ..Default::default()
            }
        );
        assert!(h.runs());
        // No clip: only the lunge flag runs the update.
        let mut l = RootHold {
            lunge: true,
            ..Default::default()
        };
        assert!(l.runs());
        l.end_shared();
        assert!(!l.runs());
    }

    /// 0x00745D70: the release pops the first half rounded up (1 of 1, 1 of 2, 2 of 3, 2 of 4, 3 of 5), 0 of 0.
    #[test]
    fn the_release_pops_the_first_half_of_the_queue() {
        assert_eq!([0, 1, 2, 3, 4, 5].map(release_count), [0, 1, 1, 2, 2, 3]);
    }

    /// A shot loaded sets the look-at's loaded set; the launch pops the oldest and clears it; a command that ends before the
    /// launch destroys what it queued.
    #[test]
    fn a_shot_loaded_and_not_launched_is_destroyed_at_the_commands_end() {
        let mut s = LoadedShots::default();
        s.on_anim_event_projectile_load(7);
        assert!(s.look_loaded);
        assert_eq!(s.launched(), Some(7));
        assert!(!s.look_loaded && s.queue.is_empty());
        s.on_anim_event_projectile_load(8);
        assert_eq!(s.release_look_at_and_projectiles(), [8]);
        assert!(!s.look_loaded && s.queue.is_empty());
        // Two queued: the oldest is destroyed, the other stays (the exe's quirk).
        s.on_anim_event_projectile_load(1);
        s.on_anim_event_projectile_load(2);
        assert_eq!(s.release_look_at_and_projectiles(), [1]);
        assert_eq!(s.queue, [2]);
        assert_eq!(LoadedShots::default().launched(), None);
    }

    /// `Commands::AttackEnd` (0x00746B30) calls `CCCreature::ClearRootMotionFlags` (0x006A3CD0, at 0x00746B7E) for a creature
    /// whatever the status (both ways past 0x00746B4C and 0x00746B58 reach it): an attack's end asks the end time zeroed with
    /// the flags, a success's and a failure's alike; another command's end (`EndShared` alone) does not.
    #[test]
    fn an_attacks_end_clears_the_root_motion_flags_whatever_its_status() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let attack = crate::game::commands::CommandData {
            kind: crate::game::commands::ATTACK,
            ..Default::default()
        };
        for status in [
            crate::game::commands::SUCCESSFUL,
            crate::game::combat::attack::FAILED,
            crate::game::commands::CLEARED,
        ] {
            world.command_ends.clear();
            world.command_ended(hero, &attack, status, false);
            assert_eq!(
                world.command_ends,
                [CommandEnd {
                    object: hero,
                    clear_root_motion_flags: true,
                    turn_end: false,
                }],
                "status {status}"
            );
        }
        let other = crate::game::commands::CommandData {
            kind: crate::game::commands::USE_ABILITY,
            ..Default::default()
        };
        world.command_ends.clear();
        world.command_ended(hero, &other, crate::game::commands::SUCCESSFUL, false);
        assert_eq!(
            world.command_ends,
            [CommandEnd {
                object: hero,
                clear_root_motion_flags: false,
                turn_end: false,
            }]
        );
    }

    /// `Commands::TurnEnd` (0x00746E10) reads no status before its calls (0x00746E1C..0x00746E52): a creature's turn asks the
    /// turn's own end of the host whether it succeeded, failed or was cleared, and the shared end (0x00746E5E) follows: the
    /// turn kept as the previous command.
    #[test]
    fn a_creatures_turn_end_asks_the_turns_own_end_whatever_the_status() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let turn = crate::game::commands::CommandData {
            kind: crate::game::commands::TURN,
            ..Default::default()
        };
        for status in [
            crate::game::commands::SUCCESSFUL,
            crate::game::combat::attack::FAILED,
            crate::game::commands::CLEARED,
        ] {
            world.command_ends.clear();
            world.command_ended(hero, &turn, status, false);
            assert_eq!(
                world.command_ends,
                [CommandEnd {
                    object: hero,
                    clear_root_motion_flags: false,
                    turn_end: true,
                }],
                "status {status}"
            );
            let previous = world.get(hero).unwrap().previous.as_ref().map(|p| p.kind);
            assert_eq!(previous, Some(crate::game::commands::TURN), "status {status}");
        }
    }

    /// `Commands::TurnEnd` (0x00746E10): an object that is no creature (the cast at slot +0x10 null, JZ at 0x00746E2C) has no
    /// controller to touch and goes straight to `EndShared` (0x00746E5E): nothing is asked of the host, the turn is still
    /// kept as its previous command.
    #[test]
    fn a_turns_end_on_an_object_that_is_no_creature_runs_the_shared_end_alone() {
        let mut world = crate::world::World::default();
        let area = world.add(
            crate::world::ObjectType::Area,
            "a",
            "a",
            world.module(),
            crate::math::Vec3::ZERO,
        );
        let door = world.add(
            crate::world::ObjectType::Placeable,
            "d",
            "d",
            area,
            crate::math::Vec3::ZERO,
        );
        let turn = crate::game::commands::CommandData {
            kind: crate::game::commands::TURN,
            ..Default::default()
        };
        world.command_ended(door, &turn, crate::game::commands::SUCCESSFUL, false);
        assert!(world.command_ends.is_empty());
        let previous = world.get(door).unwrap().previous.as_ref().map(|p| p.kind);
        assert_eq!(previous, Some(crate::game::commands::TURN));
    }

    /// `Commands::AttackEnd` (0x00746B30) always goes on to `EndShared` (0x00746900, at 0x00746B8B) with its command and
    /// object: the attack is kept as the previous command and the creature's part of the shared end is done (a lunge's
    /// flags off).
    #[test]
    fn an_attacks_end_runs_the_shared_end() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.get_mut(hero).unwrap().creature.lunging = true;
        let attack = crate::game::commands::CommandData {
            kind: crate::game::commands::ATTACK,
            ..Default::default()
        };
        world.command_ended(hero, &attack, crate::game::commands::CLEARED, false);
        let o = world.get(hero).unwrap();
        assert!(!o.creature.lunging);
        assert_eq!(o.previous.as_ref().map(|p| p.kind), Some(crate::game::commands::ATTACK));
    }

    /// `Commands::AttackEnd` (0x00746B30): an object that is no creature (the cast at slot +0x10 null, 0x00746B46 taken) has
    /// neither the pause nor `ClearRootMotionFlags`; nothing is asked of the host for its body.
    #[test]
    fn an_attacks_end_on_an_object_that_is_no_creature_clears_nothing() {
        let mut world = crate::world::World::default();
        let area = world.add(
            crate::world::ObjectType::Area,
            "a",
            "a",
            world.module(),
            crate::math::Vec3::ZERO,
        );
        let door = world.add(
            crate::world::ObjectType::Placeable,
            "d",
            "d",
            area,
            crate::math::Vec3::ZERO,
        );
        let attack = crate::game::commands::CommandData {
            kind: crate::game::commands::ATTACK,
            ..Default::default()
        };
        world.command_ended(door, &attack, crate::game::combat::attack::FAILED, false);
        assert!(world.command_ends.is_empty());
    }

    /// A command's end (any kind) asks the host to destroy the shooter's loaded projectile and clears the look-at's byte.
    #[test]
    fn a_creatures_command_end_reaches_the_host_with_its_unlaunched_projectiles() {
        /// Fixture: the loaded projectile's id.
        const SHOT: u32 = 42;
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world
            .get_mut(hero)
            .unwrap()
            .creature
            .loaded
            .on_anim_event_projectile_load(SHOT);
        world.end_shared_creature(hero, &crate::game::commands::CommandData::default());
        assert_eq!(
            world.command_ends,
            [CommandEnd {
                object: hero,
                clear_root_motion_flags: false,
                turn_end: false,
            }]
        );
        // `ReleaseLookAtAndProjectiles` (0x00745D70) hands the popped id to `RemoveProjectile` (0x00745DB0).
        assert_eq!(world.removed_projectiles, [(hero, SHOT)]);
        assert!(!world.get(hero).unwrap().creature.loaded.look_loaded);
    }

    /// 0x00745D7F: the look-at's byte +0x0E is cleared before the queue is read, so an empty queue still clears it; the
    /// guard at 0x00745D95 then pops nothing.
    #[test]
    fn the_release_clears_the_look_at_byte_with_nothing_queued() {
        let mut s = LoadedShots::default();
        s.load_look_at();
        assert!(s.look_loaded);
        assert!(s.release_look_at_and_projectiles().is_empty());
        assert!(!s.look_loaded);
        assert!(s.queue.is_empty());
    }

    /// 0x00745D97: each pass pops the front (`ListPopFront` 0x00698460), so the oldest ceil(n/2) go in their order and the
    /// newest floor(n/2) stay queued, in theirs.
    #[test]
    fn the_release_pops_the_oldest_and_keeps_the_newest_in_order() {
        let mut s = LoadedShots::default();
        for id in [1, 2, 3, 4, 5] {
            s.on_anim_event_projectile_load(id);
        }
        assert_eq!(s.release_look_at_and_projectiles(), [1, 2, 3]);
        assert_eq!(s.queue, [4, 5]);
        assert!(!s.look_loaded);
        let mut s = LoadedShots::default();
        for id in [1, 2, 3, 4] {
            s.on_anim_event_projectile_load(id);
        }
        assert_eq!(s.release_look_at_and_projectiles(), [1, 2]);
        assert_eq!(s.queue, [3, 4]);
    }

    /// 0x00745DAA: each popped id goes to the manager's `RemoveProjectile`, in pop order, with its shooter; the ones not
    /// popped are not handed over and stay on the creature's queue.
    #[test]
    fn a_commands_end_hands_each_popped_projectile_to_the_host_in_order() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        for id in [10, 11, 12] {
            world
                .get_mut(hero)
                .unwrap()
                .creature
                .loaded
                .on_anim_event_projectile_load(id);
        }
        world.end_shared_creature(hero, &crate::game::commands::CommandData::default());
        assert_eq!(world.removed_projectiles, [(hero, 10), (hero, 11)]);
        assert_eq!(world.get(hero).unwrap().creature.loaded.queue, [12]);
    }

    /// 0x00745D95: a command's end with nothing queued hands the host nothing.
    #[test]
    fn a_commands_end_with_nothing_queued_hands_the_host_nothing() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.end_shared_creature(hero, &crate::game::commands::CommandData::default());
        assert!(world.removed_projectiles.is_empty());
        assert!(!world.get(hero).unwrap().creature.loaded.look_loaded);
    }
}
