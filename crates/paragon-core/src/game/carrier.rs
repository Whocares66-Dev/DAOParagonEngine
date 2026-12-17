//! What the carrier of a command asks of its host, whichever command it is: an attack's
//! ([`crate::game::swing::carry_out`]) and a use's ([`crate::game::cast::use_ability`]) drive the same body through the
//! same sub-actions (the turn to face, the draw, a clip's play), so the questions they
//! share are asked once, here. Each carrier's own questions are its own trait's, which extends this one.
//!
//! The host is the creature's body as the sub-action handler drives it (its animation object and its movement
//! controller) and the scene about it (the level's rays, the walk grid, the clips' files); the app answers with Bevy's
//! players and the install.

use crate::game::Game;
use crate::game::combat::attack::turn_toward::TURN_NO_WAY_SQUARED;
use crate::game::combat::attack::turn_toward::TurnRun;
use crate::math::Vec3;
use crate::world::World;
use crate::world::state::object::place::Place;

/// How the handler asks a clip to be blended in: the usual blend, or a TransitionTo's (the app's `BLEND` and
/// `TRANSITION_BLEND`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Blend {
    Usual,
    Transition,
}

/// What every carrier asks of its host.
pub trait CarrierHost {
    /// The creatures' clock, seconds, and the frame's milliseconds.
    fn now(&self) -> f32;
    fn ms(&self) -> f32;
    /// A line for the script trace.
    fn say(&mut self, line: String);

    /// Where the creature stands.
    fn here(&self) -> Vec3;
    /// The creature's orientation vector as the engine holds it (the object's +0x130): the aim's cone is measured from
    /// it (0x007A2410) and the turn takes its bearing by `Vector3::ToAngle`, in degrees.
    fn orientation(&self) -> Vec3;
    /// The length of an animation row's clip, where the creature has one loaded.
    fn clip(&self, row: i32) -> Option<f32>;
    /// The events of a cast or shot clip's row: its ability impact (7), its projectile's load (9) and launch (10),
    /// seconds in.
    fn cast_events(&self, row: i32) -> [Option<f32>; 3];
    /// The row's clip played, looping where `repeat`; nothing where the creature has no clip for it.
    fn play(&mut self, row: i32, repeat: bool, blend: Blend);
    /// Part of `CSSubActionHandler::SetWeaponState` (0x007A4F90), the host's: the handler with its overlay set, weapons
    /// not as asked drawn or sheathed over the legs' clip (row 108 or 109 by `PlayOverlayAnimation`, or with no such
    /// clip the combat trees changed at once); as asked, only the combat trees follow, under its guards.
    fn overlay_stance(&mut self, world: &mut World, object: u32, drawn: bool);
    /// Part of `CSSubActionHandler::SetWeaponState` (0x007A4F90), the host's: the handler with its overlay clear,
    /// weapons not as asked get the standing draw or sheathe put in front (sub-action 48,
    /// `CSSubActionHandler::DrawOrSheathe` 0x007A26E0), whose clip's length is answered; none where they are as asked,
    /// where the other half's overlay is already under way (the sub-action's own skip) or where the creature has no
    /// clip for it.
    fn full_stance(&mut self, world: &mut World, object: u32, drawn: bool) -> Option<f32>;
    /// What is left of the stop clip's travel (`StopClipTravelLeft` 0x00A636B0), for the approach's goal tests.
    fn stop_left(&self, world: &World, object: u32) -> f32;
    /// The movement controller given the way to face and stepped once (`SetDesiredFacing` 0x00A638B0 at 0x007A5336, the
    /// move target at 0x007A5345 and, for a creature not drawn, the step at 0x007A53D6), `drawn` and `ms` the
    /// creature's.
    fn turn_toward(&mut self, way: Vec3, drawn: bool, ms: f32);
    /// The turn's goal let go (`ClearMoveTarget` at 0x007A53FC and `RequestStop` at 0x007A5403).
    fn turn_done(&mut self);

    /// Whether the level's ray sees along `ray` with `target` ignored (`Combat::LineOfSight` 0x0067C750); clear where
    /// the level has no collision, not seen with no ray.
    fn shot_sight(&self, ray: Option<crate::game::combat::attack::line_of_sight::SightRay>, target: u32) -> bool;
    /// The same to a point, nothing ignored (`Combat::LineOfSightToPoint` 0x0067C700).
    fn point_sight(&self, ray: crate::game::combat::attack::line_of_sight::SightRay) -> bool;
}

/// One run of a carrier's turn to face along `way` (sub-action 39 to an object, 40 to a point:
/// `CSSubActionHandler::TurnToward` 0x007A51F0, whose answer is
/// [`turn_toward_run`](crate::game::combat::attack::turn_toward::turn_toward_run)'s), `turning` the sub-action's flag
/// 0, set once a run has found the angle over a degree. A way of no length is done before anything else (0x007A522A).
/// The angle is measured from the host's orientation vector by `Vector3::ToAngle` (0x007A5288). Within a degree on the
/// first run it is done with nothing asked of the controller (0x007A52D3); over a degree with the effects' bit 2 it
/// fails (0x007A5301). Else the controller is given the way to the target where it now is and stepped (0x007A5336 to
/// 0x007A53D6), on a later run within a degree too, which then lets the goal go (0x007A53FC, 0x007A5403) and is done:
/// nothing writes the goal's own direction, so the facing stays where the last step put it.
///
/// The exe's creature has one orientation, which the step writes (`CCObject::SetOrientation`, the call at 0x007A53E2);
/// here the world's object is given the host's after the run, so what is asked of the scripts next reads the body's.
pub fn turn_to_face<H: CarrierHost + ?Sized>(
    f: &mut Game<'_>,
    host: &mut H,
    object: u32,
    way: Vec3,
    turning: &mut bool,
) -> TurnRun {
    if way.length_squared() < TURN_NO_WAY_SQUARED {
        return TurnRun::Done;
    }
    let mut orientation = host.orientation();
    let run = crate::game::combat::attack::turn_toward::turn_toward_run(
        f.world,
        f.tables,
        object,
        way,
        orientation.to_angle(),
    );
    if run == TurnRun::Disabled {
        return run;
    }
    let wait = run == TurnRun::Turning;
    if wait || *turning {
        *turning = true;
        let (drawn, ms) = (
            crate::world::objects::scene::controller_drawn(f.world, object),
            f.world.update_ms(object, host.ms()),
        );
        host.turn_toward(way, drawn, ms);
        if !wait {
            host.turn_done();
        }
        orientation = host.orientation();
    }
    if let Some(entity) = f.world.entity_of(object)
        && f.world
            .ecs()
            .get::<Place>(entity)
            .is_some_and(|o| o.orientation.to_array().map(f32::to_bits) != orientation.to_array().map(f32::to_bits))
        && let Some(mut o) = f.world.ecs_mut().get_mut::<Place>(entity)
    {
        o.orientation = orientation;
    }
    run
}

/// A host with no scene that records what a carrier asked of it, for the carriers' tests.
#[cfg(any(test, feature = "test-support"))]
pub(crate) mod recorded {
    use super::*;
    use std::collections::HashMap;

    #[derive(Default)]
    pub(crate) struct Recorded {
        pub now: f32,
        pub here: Vec3,
        /// The way it faces; +y where none is given.
        pub orientation: Option<Vec3>,
        /// The rows it has clips for, and their lengths.
        pub clips: HashMap<i32, f32>,
        /// The length of the standing draw's clip, where it has one.
        pub stance: Option<f32>,
        /// The level's rays see nothing.
        pub blind: bool,
        pub lines: Vec<String>,
        pub asked: Vec<&'static str>,
        pub played: Vec<i32>,
        /// The rows played, with their speeds.
        pub speeds: Vec<(i32, f32)>,
        /// The use's body handed back ([`crate::game::cast::use_ability::UseHost::hand_back`]).
        pub handed_back: Option<Option<(f32, i32)>>,
        /// What `AnimationStepLength` answers for the creature's rows, milliseconds.
        pub step_ms: i32,
        /// The marks of its clips, by row: seconds into the clip, the event's number in the clip's file, its text.
        #[cfg_attr(not(test), allow(dead_code, reason = "read by the carriers' own tests alone"))]
        pub marks: HashMap<i32, Vec<(f32, u32, &'static str)>>,
        /// The row it last played (core's [`crate::animation::play::Played`]), when it began and at what speed: the
        /// playhead whose marks a stage raises.
        pub playing: Option<(i32, f32, f32)>,
        /// How many of the world's plays it has heard ([`Self::hear_plays`]).
        pub heard: usize,
        pub placed: Vec<(i32, f32, crate::game::sync::Placement)>,
        pub launched: Vec<(Vec3, Vec3)>,
        /// The last ray handed to [`CarrierHost::point_sight`].
        pub last_point_ray: std::cell::Cell<Option<crate::game::combat::attack::line_of_sight::SightRay>>,
    }

    impl Recorded {
        /// The plays core made of `object`'s rows since the last hearing, recorded as the body was asked them
        /// (`play_at`), the last one's playhead begun now.
        pub(crate) fn hear_plays(&mut self, world: &World, object: u32) {
            let told: Vec<_> = world.told_iter::<crate::animation::play::Played>().copied().collect();
            for p in told.iter().skip(self.heard).filter(|p| p.object == object) {
                self.asked.push("play_at");
                self.played.push(p.row);
                self.speeds.push((p.row, p.speed));
                self.playing = Some((p.row, self.now, p.speed));
            }
            self.heard = told.len();
        }
    }

    impl crate::game::swing::carry_out::AttackHost for Recorded {
        fn built_dual_wield(&self) -> bool {
            false
        }
        fn step_seconds(&self, _world: &World, _object: u32, row: i32) -> f32 {
            self.clips.get(&row).copied().unwrap_or(0.0)
        }
        fn placed(&mut self, _object: u32, row: i32, seconds: f32, placement: crate::game::sync::Placement) {
            self.placed.push((row, seconds, placement));
        }
        fn arrow_launched(&mut self, _shooter: u32, _target: u32, _row: i32, from: Vec3, to: Vec3, _seconds: f32) {
            self.launched.push((from, to));
        }
    }

    impl crate::game::cast::use_ability::UseHost for Recorded {
        fn plays_clips(&self) -> bool {
            false
        }
        fn then_once(&mut self, _row: i32) {
            self.asked.push("then_once");
        }
        fn stand(&mut self) {
            self.asked.push("stand");
        }
        fn drop_walk(&mut self) {
            self.asked.push("drop_walk");
        }
        fn hand_back(&mut self, until: Option<(f32, i32)>) {
            self.asked.push("hand_back");
            self.handed_back = Some(until);
        }
        fn own_cast_timing(&self, _world: &World, _object: u32, _row: i32) -> Option<crate::game::cast::use_ability::OwnCast> {
            None
        }
        fn cast_command_seconds(&self, _world: &World, _object: u32, _row: i32) -> f32 {
            crate::game::cast::cast_command_seconds(self.step_ms)
        }
        fn animation_length(&self, _world: &World, _object: u32, row: i32) -> f32 {
            self.clip(row).unwrap_or(0.0)
        }
    }

    impl CarrierHost for Recorded {
        fn now(&self) -> f32 {
            self.now
        }
        fn ms(&self) -> f32 {
            16.0
        }
        fn say(&mut self, line: String) {
            self.lines.push(line);
        }
        fn here(&self) -> Vec3 {
            self.here
        }
        fn orientation(&self) -> Vec3 {
            self.orientation.unwrap_or(Vec3::Y)
        }
        fn clip(&self, row: i32) -> Option<f32> {
            self.clips.get(&row).copied()
        }
        fn cast_events(&self, _row: i32) -> [Option<f32>; 3] {
            [None; 3]
        }
        fn play(&mut self, row: i32, _repeat: bool, _blend: Blend) {
            self.asked.push("play");
            self.played.push(row);
            self.playing = Some((row, self.now, 1.0));
        }
        fn overlay_stance(&mut self, world: &mut World, object: u32, _drawn: bool) {
            // The plays made before it are heard first, so the order asked is the order made.
            self.hear_plays(world, object);
            self.asked.push("overlay_stance");
        }
        fn full_stance(&mut self, _world: &mut World, _object: u32, _drawn: bool) -> Option<f32> {
            self.stance
        }
        fn stop_left(&self, _world: &World, _object: u32) -> f32 {
            0.0
        }
        fn turn_toward(&mut self, way: Vec3, _drawn: bool, _ms: f32) {
            self.asked.push("turn_toward");
            // The controller's step, taken whole: the body faces the way asked.
            self.orientation = Some(Vec3::new(way.x, way.y, 0.0).normalized());
        }
        fn turn_done(&mut self) {
            self.asked.push("turn_done");
        }
        fn shot_sight(&self, _ray: Option<crate::game::combat::attack::line_of_sight::SightRay>, _target: u32) -> bool {
            !self.blind
        }
        fn point_sight(&self, ray: crate::game::combat::attack::line_of_sight::SightRay) -> bool {
            self.last_point_ray.set(Some(ray));
            !self.blind
        }
    }
}

#[cfg(test)]
mod tests {
    use super::recorded::Recorded;
    use super::*;
    use crate::world::state::object::ObjectType;

    /// A world of one creature in an area, its movement disabled (`GetEffectsFlags` bit 2, tested at 0x007A52FA) or
    /// not.
    fn at_rest(disabled: bool) -> (World, u32) {
        let mut world = World::default();
        let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
        let c = world.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
        if disabled {
            world.effects_mut(c).unwrap().push(crate::game::effects::EffectData {
                flags: crate::game::combat::attack::turn_toward::FLAG_TURN_DISABLED,
                ..crate::game::effects::EffectData::default()
            });
        }
        (world, c)
    }

    /// 0x007A51F0: a way of no length (its three components' squares under 1e-6, 0x007A522A) is done with nothing asked
    /// of the controller, on a later run too; a way straight up has length, and is turned to as (1, 0, 0) is
    /// (`Vector3::Normalized` 0x00451A30 of its level part, 0x007A524D).
    #[test]
    fn turn_toward_0x007a51f0_measures_the_ways_length_in_three_dimensions() {
        let (mut world, c) = at_rest(false);
        let mut host = Recorded::default();
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut turning = true;
        let none = Vec3::new(0.0005, 0.0005, 0.0005);
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, none, &mut turning),
            TurnRun::Done
        );
        assert!(host.asked.is_empty());
        let mut turning = false;
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::Z, &mut turning),
            TurnRun::Turning
        );
        assert!(turning);
        assert_eq!(host.asked, ["turn_toward"]);
    }

    /// 0x007A51F0: within a degree on the first run nothing is asked of the controller (0x007A52D3); over a degree it
    /// is given the way and stepped each run (0x007A5336), and the run that finds the angle within a degree steps it
    /// once more and then lets the goal go (0x007A53FC). The world's object faces as the body does after each run.
    #[test]
    fn turn_toward_0x007a51f0_steps_the_controller_until_a_run_finds_it_within_a_degree() {
        let (mut world, c) = at_rest(false);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut host = Recorded::default();
        let mut turning = false;
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::Y, &mut turning),
            TurnRun::Done
        );
        assert!(!turning && host.asked.is_empty());

        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::X, &mut turning),
            TurnRun::Turning
        );
        assert!(turning);
        assert_eq!(host.asked, ["turn_toward"]);
        assert_eq!(f.game.world.place(c).unwrap().orientation, Vec3::X);
        // The recorded body turned the whole way in its step: the next run is within a degree.
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::X, &mut turning),
            TurnRun::Done
        );
        assert_eq!(host.asked, ["turn_toward", "turn_toward", "turn_done"]);
    }

    /// 0x007A5230..0x007A529C: the angle is the level part of the way's bearing (`Normalized` of (x, y, 0)) less the
    /// orientation's, wrapped: a way with a z along the facing is done; a way straight up is (1, 0, 0)'s bearing.
    #[test]
    fn turn_toward_0x007a51f0_measures_the_angle_on_the_ground() {
        let (mut world, c) = at_rest(false);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut host = Recorded::default();
        let mut turning = false;
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::new(0.0, 1.0, 5.0), &mut turning),
            TurnRun::Done
        );
        host.orientation = Some(Vec3::X);
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::Z, &mut turning),
            TurnRun::Done
        );
        assert!(!turning && host.asked.is_empty());
        // Across the half turn the difference wraps (`Angle::Wrap` 0x004EDD70): 179.7 and -179.7 are 0.6 degrees apart.
        host.orientation = Some(Vec3::from_angle(179.7));
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::from_angle(-179.7), &mut turning),
            TurnRun::Done
        );
    }

    /// 0x007A52C6..0x007A52DF: on the first run an angle of
    /// [`crate::game::combat::attack::turn_toward::TURN_TOWARD_DONE`] or less is done with nothing asked; one over it
    /// sets flag 0 and turns.
    #[test]
    fn turn_toward_0x007a51f0_first_run_is_done_within_a_degree_and_turns_over_it() {
        let (mut world, c) = at_rest(false);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut host = Recorded::default();
        let mut turning = false;
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::from_angle(0.9), &mut turning),
            TurnRun::Done
        );
        assert!(!turning && host.asked.is_empty());
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::from_angle(1.1), &mut turning),
            TurnRun::Turning
        );
        assert!(turning);
    }

    /// 0x007A52F5..0x007A5303: over a degree, movement disabled answers -8 on the first run and on a later one, with
    /// nothing asked of the controller.
    #[test]
    fn turn_toward_0x007a51f0_fails_disabled_over_a_degree_on_every_run() {
        let (mut world, c) = at_rest(true);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut host = Recorded::default();
        for mut turning in [false, true] {
            assert_eq!(
                turn_to_face(&mut f.game, &mut host, c, Vec3::X, &mut turning),
                TurnRun::Disabled
            );
        }
        assert!(host.asked.is_empty());
        assert_eq!(crate::game::combat::attack::turn_toward::TURN_DISABLED, -8);
    }

    /// TurnToward (0x007A51F0) skips the disable check for a negligible angle.
    /// A turn already in progress takes its last controller step before stopping.
    #[test]
    fn turn_toward_steps_an_existing_turn_and_releases_it_within_a_degree() {
        use TurnRun::{Done, Turning};
        let step = &["turn_toward"][..];
        let finish = &["turn_toward", "turn_done"][..];
        for (disabled, started, way, result, calls) in [
            (false, true, -Vec3::Y, Turning, step),
            (false, true, Vec3::from_angle(0.5), Done, finish),
            (true, true, Vec3::Y, Done, finish),
            (true, false, Vec3::Y, Done, &[]),
            (true, false, Vec3::ZERO, Done, &[]),
        ] {
            let (mut world, c) = at_rest(disabled);
            let mut f = crate::scripting::delivery::functions(&mut world);
            let mut host = Recorded::default();
            let mut turning = started;
            assert_eq!(
                turn_to_face(&mut f.game, &mut host, c, way, &mut turning),
                result,
                "{way:?}"
            );
            assert_eq!(host.asked, calls, "{way:?}");
            if !started {
                assert!(!turning);
            }
            if result == Turning {
                assert_eq!(f.game.world.place(c).unwrap().orientation, -Vec3::Y);
            }
        }
    }

    /// 0x007A52EE..0x007A52F5 (`FCOMPP; TEST AH, 0x5; JP 0x007a5311`): an angle that is not a number compares
    /// unordered, so the jump past the effects' test is taken and a creature whose movement is disabled does not fail.
    /// The first run's `JZ` at 0x007A52D3 is not taken either, so flag 0 is set (0x007A52DF), the controller is
    /// stepped, and the `JNZ` at 0x007A53F8 answers 0.
    #[test]
    fn turn_toward_0x007a51f0_an_angle_not_a_number_turns_on_without_asking_the_effects() {
        let (mut world, c) = at_rest(true);
        let mut f = crate::scripting::delivery::functions(&mut world);
        let mut host = Recorded {
            orientation: Some(Vec3::new(f32::NAN, f32::NAN, 0.0)),
            ..Recorded::default()
        };
        let mut turning = false;
        assert_eq!(
            turn_to_face(&mut f.game, &mut host, c, Vec3::X, &mut turning),
            TurnRun::Turning
        );
        assert!(turning);
        assert_eq!(host.asked, ["turn_toward"]);
    }
}
