//! The movement and animation half of `Commands::EndShared` (0x00746900) and the rules around it, as plain data (#392; the
//! specs endshared-movement.md and movement-batch.md of the movement batch, each fact checked twice in the exe).
//!
//! - **The controller's states** (`MovementController` +0xF0: 0 idle, 1 walk, 2 run, 3 stopping, 4 turning in place):
//!   [`request_stop`] (`RequestStop` 0x00A63AC0) and the tail of the controller's update ([`update_tail`], 0x00A644E0): in
//!   state 3 or 4 the speed is 0 at the next update, with no ramp, and `FollowPath` is not called; state 3 leaves when the
//!   animation controller's mode is out of start, stop and turn.
//! - **The loaded shot** ([`LoadedShots`], the creature's projectile queue at +0x158 and the look-at's byte +0x0E): set at
//!   the animation event "Projectile Load" (0x006B6F60), cleared at the launch (0x006AFA40) and at the command's end
//!   (`ReleaseLookAtAndProjectiles` 0x00745D70), which lets go the first half of what is queued.
//!
//! The host (the app crate) keeps the components; it asks these for the decision and writes the answer back.

use crate::world::World;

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

/// A creature's command ends on its movement controller: the type's own end first, a move that did not succeed dropping
/// its walk (`Commands::MoveToLocationEnd` 0x00746D60 and its kin, [`MovementController::drop_walk`] where `drop_walk`) or a
/// turn zeroing its facing (`Commands::TurnEnd` 0x00746E10, [`MovementController::turn_end`] where `turn_end`), then the
/// shared end's stop unless the keys drive it ([`end_movement`]: [`MovementController::stop_movement`] and the move target
/// dropped). The state 0 either leaves clears the drive where it changes the state (`SetState` 0x00A63800 does nothing for
/// a state already 0), so the shared end after it stops, and finding the state 0 asks no stop clip: a walk cleared
/// mid-way stands where it is, with no stop clip's slide.
///
/// [`MovementController::drop_walk`]: crate::ai::movement::movement_controller::MovementController::drop_walk
/// [`MovementController::turn_end`]: crate::ai::movement::movement_controller::MovementController::turn_end
/// [`MovementController::stop_movement`]: crate::ai::movement::movement_controller::MovementController::stop_movement
pub fn end_controller<N>(
    controller: &mut crate::ai::movement::movement_controller::MovementController<N>,
    drop_walk: bool,
    turn_end: bool,
) {
    if drop_walk {
        controller.drop_walk();
    }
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
/// and neither `StepPosition` (driven) nor `FollowPath` runs; in states 1 and 2 it steps (the eased speed, `UpdateSpeed` 0x00A635D0).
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

/// The loaded shot of a shooter: its queue of projectiles made at "Projectile Load" and not yet launched (the object's list at
/// +0x158) and the look-at's byte +0x0E.
///
/// A creature's and a placeable's alike (a placeable's container loads its shots too); a component of the object's
/// entity beside its [`Object`](crate::world::state::object::Object) (#532, the objects' plan, step B5). Every object
/// is made with an empty one ([`World::add_as`]), as every object held it while it was a field of `Object`. The rules
/// reach it by the object's id ([`World::loaded_shots`], [`World::loaded_shots_mut`]); a host through
/// `Query<&LoadedShots>` on the object's entity, which a drawing's `Draws` names. A write marks this component changed,
/// not the object.
#[derive(Clone, Debug, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct LoadedShots {
    /// Projectile ids, the oldest first.
    pub queue: Vec<u32>,
    /// The look-at's alternate part set (+0x0B..+0x0D: eyes, head, body) that `LookAt::Apply` uses while the shot is loaded: as
    /// `InitState` makes it (0x006C9F80) until the projectile load writes [`LOADED_LOOK_PARTS`] there.
    pub look_parts: [bool; 3],
    /// The look-at's loaded-shot set (parts: eyes 0, head 0, body 1) is the one `LookAt::Apply` uses (0x006CA990).
    pub look_loaded: bool,
}

impl World {
    /// The loaded shots of the object of id `id`, whatever its kind; none for an id naming no object.
    pub fn loaded_shots(&self, id: u32) -> Option<&LoadedShots> {
        let entity = self.entity_of(id)?;
        self.ecs().get::<LoadedShots>(entity)
    }

    /// [`World::loaded_shots`], to change them.
    pub fn loaded_shots_mut(&mut self, id: u32) -> Option<&mut LoadedShots> {
        let entity = self.entity_of(id)?;
        self.ecs_mut()
            .get_mut::<LoadedShots>(entity)
            .map(bevy_ecs::change_detection::Mut::into_inner)
    }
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

/// What EndShared asks of the host for a creature whose command ended (one of its [`CommandEnds`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CommandEnd {
    pub object: u32,
    /// The command was a turn: its end handler (`Commands::TurnEnd` 0x00746E10) zeroes the creature's desired facing and
    /// sets its controller's state 0 before `EndShared`
    /// ([`crate::ai::movement::movement_controller::MovementController::turn_end`]).
    pub turn_end: bool,
    /// The command was a move that did not succeed: its end handler (`Commands::MoveToLocationEnd` 0x00746D60,
    /// `MoveToPointsEnd` 0x00746DC0, `MoveToObjectEnd` 0x00746DD0) drops the creature's walk (`CCCreature::DropWalk`
    /// 0x006A2A20) before `EndShared`, whose stop then finds the state 0
    /// ([`crate::ai::movement::movement_controller::MovementController::drop_walk`]).
    pub drop_walk: bool,
    /// The command's kind and its result, which an attack's end (`Commands::AttackEnd` 0x00746B30: the pause for a ranged
    /// weapon's attacker whose status is not 1) and a use's (`Commands::UseAbilityEnd` 0x00746BA0) read on the body
    /// (`crate::game::carry_out::step`).
    pub kind: i32,
    pub status: i32,
}

/// The ends of a creature's commands that its walker has yet to be given, in the order they ended (each `Commands::EndShared`
/// 0x00746900's movement half, [`CommandEnd`]): the creature's step reads them (an attack's and a use's end on the body,
/// `crate::game::carry_out::step`) and its host gives them to the walker right after (`CommandHost::end_commands`); those
/// no step took, the host gives in the client pass, before the walk, and lets go the rest. A component of the creature's
/// entity while any waits ([`World::command_ends`]); the exe makes each call on the controller inside the end, which the
/// rules cannot reach here (the walker is the host's).
#[derive(Clone, Debug, Default, PartialEq, Eq, bevy_ecs::component::Component)]
pub struct CommandEnds(pub Vec<CommandEnd>);

impl World {
    /// The ends of the commands of the object of id `id` waiting for its walker, in the order they ended ([`CommandEnds`]);
    /// none where none waits, and for an id naming no object.
    pub fn command_ends(&self, id: u32) -> &[CommandEnd] {
        self.part::<CommandEnds>(id).map(|e| e.0.as_slice()).unwrap_or_default()
    }

    /// [`World::command_ends`] taken: the walker given them.
    pub fn take_command_ends(&mut self, id: u32) -> Vec<CommandEnd> {
        self.remove_part::<CommandEnds>(id).map(|e| e.0).unwrap_or_default()
    }

    /// A command's end kept for the walker of its object ([`CommandEnds`]); nothing for an id naming no object.
    pub(crate) fn push_command_end(&mut self, end: CommandEnd) {
        if let Some(ends) = self.made_part(end.object, CommandEnds::default) {
            ends.0.push(end);
        }
    }

    /// Every object's ends waiting for its walker, object by object in the order of their ids, each object's in the order
    /// they ended.
    #[cfg(test)]
    pub(crate) fn all_command_ends(&self) -> Vec<CommandEnd> {
        self.ids_holding::<CommandEnds>()
            .into_iter()
            .flat_map(|id| self.command_ends(id).to_vec())
            .collect()
    }

    /// [`World::all_command_ends`] taken.
    #[cfg(test)]
    pub(crate) fn take_all_command_ends(&mut self) -> Vec<CommandEnd> {
        let ends = self.all_command_ends();
        self.remove_from_all::<CommandEnds>();
        ends
    }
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
            world.take_all_command_ends();
            world.command_ended(&crate::game::NoTables, hero, &attack, status, false);
            assert_eq!(
                world.all_command_ends(),
                [CommandEnd {
                    object: hero,
                    turn_end: false,
                    drop_walk: false,
                    kind: crate::game::commands::ATTACK,
                    status,
                }],
                "status {status}"
            );
        }
        let other = crate::game::commands::CommandData {
            kind: crate::game::commands::USE_ABILITY,
            ..Default::default()
        };
        world.take_all_command_ends();
        world.command_ended(
            &crate::game::NoTables,
            hero,
            &other,
            crate::game::commands::SUCCESSFUL,
            false,
        );
        assert_eq!(
            world.all_command_ends(),
            [CommandEnd {
                object: hero,
                turn_end: false,
                drop_walk: false,
                kind: crate::game::commands::USE_ABILITY,
                status: crate::game::commands::SUCCESSFUL,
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
            world.take_all_command_ends();
            world.command_ended(&crate::game::NoTables, hero, &turn, status, false);
            assert_eq!(
                world.all_command_ends(),
                [CommandEnd {
                    object: hero,
                    turn_end: true,
                    drop_walk: false,
                    kind: crate::game::commands::TURN,
                    status,
                }],
                "status {status}"
            );
            let previous = world.orders(hero).unwrap().previous.as_ref().map(|p| p.kind);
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
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.module(),
            crate::math::Vec3::ZERO,
        );
        let door = world.add(
            crate::world::state::object::ObjectType::Placeable,
            "d",
            "d",
            area,
            crate::math::Vec3::ZERO,
        );
        let turn = crate::game::commands::CommandData {
            kind: crate::game::commands::TURN,
            ..Default::default()
        };
        world.command_ended(
            &crate::game::NoTables,
            door,
            &turn,
            crate::game::commands::SUCCESSFUL,
            false,
        );
        assert!(world.all_command_ends().is_empty());
        let previous = world.orders(door).unwrap().previous.as_ref().map(|p| p.kind);
        assert_eq!(previous, Some(crate::game::commands::TURN));
    }

    /// `Commands::AttackEnd` (0x00746B30) always goes on to `EndShared` (0x00746900, at 0x00746B8B) with its command and
    /// object: the attack is kept as the previous command and the creature's part of the shared end is done (a lunge's
    /// flags off).
    #[test]
    fn an_attacks_end_runs_the_shared_end() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.creature_data_mut(hero).root_motion.run_without_clip();
        let attack = crate::game::commands::CommandData {
            kind: crate::game::commands::ATTACK,
            ..Default::default()
        };
        world.command_ended(
            &crate::game::NoTables,
            hero,
            &attack,
            crate::game::commands::CLEARED,
            false,
        );
        assert!(!world.creature_data(hero).root_motion.is_lunging());
        assert_eq!(
            world.orders(hero).unwrap().previous.as_ref().map(|p| p.kind),
            Some(crate::game::commands::ATTACK)
        );
    }

    /// `Commands::AttackEnd` (0x00746B30): an object that is no creature (the cast at slot +0x10 null, 0x00746B46 taken) has
    /// neither the pause nor `ClearRootMotionFlags`; nothing is asked of the host for its body.
    #[test]
    fn an_attacks_end_on_an_object_that_is_no_creature_clears_nothing() {
        let mut world = crate::world::World::default();
        let area = world.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            world.module(),
            crate::math::Vec3::ZERO,
        );
        let door = world.add(
            crate::world::state::object::ObjectType::Placeable,
            "d",
            "d",
            area,
            crate::math::Vec3::ZERO,
        );
        let attack = crate::game::commands::CommandData {
            kind: crate::game::commands::ATTACK,
            ..Default::default()
        };
        world.command_ended(
            &crate::game::NoTables,
            door,
            &attack,
            crate::game::combat::attack::FAILED,
            false,
        );
        assert!(world.all_command_ends().is_empty());
    }

    /// A projectile made by its maker's load, as the world holds one.
    fn loaded_projectile(world: &mut crate::world::World) -> u32 {
        let area = world.place(world.hero()).unwrap().area;
        let id = world.add(
            crate::world::state::object::ObjectType::Projectile,
            "",
            "",
            area,
            crate::math::Vec3::ZERO,
        );
        let hero = world.hero();
        world.loaded_shots_mut(hero).unwrap().on_anim_event_projectile_load(id);
        id
    }

    /// A command's end (any kind) destroys the shooter's loaded projectile and clears the look-at's byte.
    #[test]
    fn a_creatures_command_end_destroys_its_unlaunched_projectiles() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let shot = loaded_projectile(&mut world);
        world.end_shared_creature(
            hero,
            &crate::game::commands::CommandData::default(),
            crate::game::commands::SUCCESSFUL,
        );
        assert_eq!(
            world.all_command_ends(),
            [CommandEnd {
                object: hero,
                turn_end: false,
                drop_walk: false,
                kind: 0,
                status: crate::game::commands::SUCCESSFUL,
            }]
        );
        // `ReleaseLookAtAndProjectiles` (0x00745D70) hands the popped id to `RemoveProjectile` (0x00745DB0), which destroys it.
        assert!(world.get(shot).is_none());
        assert!(!world.loaded_shots(hero).unwrap().look_loaded);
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

    /// 0x00745DAA: each popped id goes to the manager's `RemoveProjectile`, in pop order; the ones not popped stay on the
    /// creature's queue, and in the world.
    #[test]
    fn a_commands_end_destroys_each_popped_projectile() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        let shots: Vec<u32> = (0..3).map(|_| loaded_projectile(&mut world)).collect();
        world.end_shared_creature(
            hero,
            &crate::game::commands::CommandData::default(),
            crate::game::commands::SUCCESSFUL,
        );
        assert!(world.get(shots[0]).is_none() && world.get(shots[1]).is_none());
        assert!(world.get(shots[2]).is_some());
        assert_eq!(world.loaded_shots(hero).unwrap().queue, [shots[2]]);
    }

    /// 0x00745D95: a command's end with nothing queued destroys nothing and still clears the look-at's byte.
    #[test]
    fn a_commands_end_with_nothing_queued_clears_the_look_at_byte() {
        let mut world = crate::world::World::default();
        let hero = world.hero();
        world.end_shared_creature(
            hero,
            &crate::game::commands::CommandData::default(),
            crate::game::commands::SUCCESSFUL,
        );
        assert!(!world.loaded_shots(hero).unwrap().look_loaded);
    }

    /// Fixture: the id of the projectile an object loads.
    const SHOT: u32 = 40;

    /// When an object is made it shall have no shot loaded; one it loads shall be found by the object's id, on the
    /// object's own entity and in a world the object is moved into; once the object is destroyed its id shall find
    /// none.
    #[test]
    fn an_objects_loaded_shots_are_found_by_its_id_until_they_are_gone() {
        let mut made = World::default();
        let p = made.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "",
            crate::scripting::value::OBJECT_INVALID,
            crate::math::Vec3::ZERO,
        );
        assert!(
            made.loaded_shots(p).is_some_and(|x| x.queue.is_empty()),
            "made without it"
        );
        made.loaded_shots_mut(p).unwrap().on_anim_event_projectile_load(SHOT);
        let entity = made.entity_of(p).unwrap();
        assert!(
            made.ecs().get::<LoadedShots>(entity).is_some_and(|x| x.queue == [SHOT]),
            "on its entity"
        );
        let mut ecs = bevy_ecs::world::World::new();
        World::install(&mut ecs);
        let w = made.move_into(&mut ecs);
        assert!(
            w.loaded_shots(p).is_some_and(|x| x.queue == [SHOT]),
            "moved in with the object"
        );
        w.destroy(p);
        assert!(w.loaded_shots(p).is_none(), "gone with the object");
    }
}
