//! The world clock used by creature commands and the app's animation clocks.

use bevy::prelude::*;
use paragon_core::world::World;

/// The creatures' own clock, in seconds: the world's (`WorldClock::now`), which stands while the world is held (a
/// script's cutscene). A command's sub-actions advance by the creature's Update dt, its `ObjectTimer` (+0x2B8)
/// refreshed once per Update (0x006FA1D0 at 0x006BE58D): the world-clock milliseconds since that creature's last Update
/// (DAOLib dev/TURN_BASED.md, "How often a creature's command runs"). In a cut the world timer holds and no creature is
/// updated (0x005D5540(1); the AIMaster pass 0x0064B010 not run: dev/CUTSCENES.md, "What 0x005D5540 does and what a cut
/// holds"), so a command's waits, its clip ends, the approach's timeout and the stall counter stand, and go on after
/// the cut from where they stood. Every Performer timer is on this one clock; the animation players play on the
/// frame's.
pub(crate) fn creature_clock(world: &World) -> f32 {
    world.clock().now as f32
}

/// The game's time scale (`CClientExoApp::FrameUpdate` 0x005D7560): its fade advances by the frame clock's step as
/// `FrameUpdate` reads it (0x005D759B, before `FrameStep` updates the clock), none while the world timer's own step is
/// 0 (the test after `UpdateSound`), and a value of 0 or more is the game clock's speed (the world timer's +0x54; the
/// animation manager takes the value as its scale, [`step_animation`]). Only a deathblow's slow motion moves it from
/// 1.0 (core's `time_scale`). A mod's speed (Paragon's own) multiplies both clocks' scale, held to 0..8.
pub(super) fn game_time_scale(
    mut interface: ResMut<paragon_core::gui::Interface>,
    world_clock: Res<paragon_core::world::state::timer::WorldClock>,
    mod_speed: Option<Res<paragon_plugin::hooks::ModSpeedOverride>>,
    mut time: ResMut<Time<Virtual>>,
    mut animation: ResMut<Time<crate::frame::Animation>>,
    frame: Res<Time<crate::frame::Frame>>,
) {
    // FrameUpdate reads the world delta after the mode switch (0x005D778E). A cut
    // keeps Bevy time moving for its actors but freezes this fade, including the thaw frame.
    let dt = if frame.context().world_stopped_at_start || world_clock.world_clocks_stopped() {
        0.0
    } else {
        frame.delta_secs()
    };
    let multiplier = mod_speed.map_or(1.0, |s| s.multiplier());
    animation.context_mut().scale =
        crate::frame::advance_time_scale(&mut interface.time_scale, &mut time, dt, multiplier);
}

/// `FrameStep`'s update of the animation manager (0x004025C0 calls `AnimationManager::Update` 0x0080E280 once the frame
/// clock is updated): the frame clock's new step, scaled by the fade's value of the frame as the world timer is
/// (`SetTimeScale` 0x005D77F6, unbounded), none while the manager's byte is set (core's `WorldClock::animation_pause`).
pub(super) fn step_animation(
    world_clock: Res<paragon_core::world::state::timer::WorldClock>,
    frame: Res<Time<crate::frame::Frame>>,
    mut clock: ResMut<Time<crate::frame::Animation>>,
) {
    let scale = clock.context().scale;
    crate::frame::step_animation_clock(
        &mut clock,
        frame.delta_secs(),
        scale,
        world_clock.animation_pause.paused(),
    );
}

#[cfg(test)]
mod clock_tests {
    use super::creature_clock;

    /// FrameUpdate (0x005D7560) gives AnimationManager::Update (0x0080E280) the same positive
    /// scale as the world timer. OnAnimEventGameSpeed (0x00696D20) accepts any positive value.
    #[test]
    fn ecs_proof_game_speed_above_eight_reaches_both_clocks() {
        use bevy::prelude::*;
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        let scale = &mut world.interface_mut().time_scale;
        scale.acquire(7);
        scale.animation_event("10", 7);
        crate::scripting::rules::rules_into(app.world_mut(), world);
        let mut frame = Time::<crate::frame::Frame>::default();
        frame.advance_by(std::time::Duration::from_millis(100));
        let mut time = crate::frame::world_clock();
        time.advance_by(frame.delta());
        app.insert_resource(frame)
            .insert_resource(time)
            .init_resource::<Time<crate::frame::Animation>>()
            .add_systems(Update, (super::game_time_scale, super::step_animation).chain());
        app.update();
        let speed = app.world().resource::<Time<Virtual>>().relative_speed();
        let step = app.world().resource::<Time<crate::frame::Animation>>().delta_secs();
        assert_eq!((speed, step), (10.0, 1.0));

        // A neutral mod must not cap one clock and leave the other running faster.
        for (factor, expected) in [(1.0, 10.0), (2.0, 8.0), (0.5, 5.0)] {
            let mut speed = paragon_plugin::hooks::ModSpeedOverride::default();
            speed.set(Some(factor));
            app.insert_resource(speed);
            app.update();
            let world = app.world().resource::<Time<Virtual>>().relative_speed();
            let animation = app.world().resource::<Time<crate::frame::Animation>>().delta_secs();
            assert_eq!((world, animation), (expected, expected * 0.1), "factor {factor}");
        }
    }

    /// FrameUpdate (0x005D7560) advances the fade by zero when the world timer's delta is zero,
    /// including the first frame after SetWorldClocksStopped(false) (0x005D5540) resets the baseline.
    #[test]
    fn ecs_proof_unfreezing_does_not_advance_the_speed_fade_on_a_zero_step() {
        use bevy::prelude::*;
        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world.interface_mut().time_scale.set_time_scale(0.5, 0.1, None);
        world.set_paused(true, false);
        world.set_paused(false, false);
        crate::scripting::rules::rules_into(app.world_mut(), world);
        let mut frame = Time::<crate::frame::Frame>::default();
        frame.advance_by(std::time::Duration::from_millis(50));
        app.insert_resource(frame)
            .insert_resource(crate::frame::world_clock())
            .init_resource::<Time<crate::frame::Animation>>()
            .add_systems(Update, super::game_time_scale);
        app.update();
        assert_eq!(app.world().resource::<Time<Virtual>>().relative_speed(), 1.0);
    }

    /// Freeze zeros the world timer delta and Unfreeze resets its baseline. The cutscene
    /// unpauses animation alone. No ramp time is spent until the next WorldTimer::Advance.
    #[test]
    fn cutscene_holds_speed_fade_through_thaw_but_clips_keep_running() {
        use bevy::prelude::*;
        use paragon_core::world::state::timer::WorldClock;
        use std::time::Duration;

        let mut app = App::new();
        let mut world = paragon_core::world::World::default();
        world.interface_mut().time_scale.set_time_scale(0.5, 0.1, None);
        crate::scripting::rules::rules_into(app.world_mut(), world);
        let mut frame = Time::<crate::frame::Frame>::default();
        frame.advance_by(Duration::from_millis(50));
        let mut speed = paragon_plugin::hooks::ModSpeedOverride::default();
        speed.set(Some(2.0));
        app.insert_resource(frame)
            .insert_resource(speed)
            .insert_resource(crate::frame::world_clock())
            .init_resource::<Time<crate::frame::Animation>>()
            .add_systems(First, crate::frame::follow_pause)
            .add_systems(Update, (super::game_time_scale, super::step_animation).chain());

        // The switch changes the hold after the clock at the head of FrameUpdate.
        for (held, expected) in [(true, 2.0), (true, 2.0), (false, 2.0), (false, 1.5), (false, 1.0)] {
            let ecs = app.world_mut();
            ecs.run_schedule(First);
            ecs.resource_mut::<Time<Virtual>>()
                .advance_by(Duration::from_millis(50));
            ecs.resource_mut::<WorldClock>().set_held(held);
            ecs.run_schedule(Update);
            assert_eq!(ecs.resource::<Time<Virtual>>().relative_speed(), expected);
            let dt = ecs.resource::<Time<crate::frame::Animation>>().delta_secs();
            assert!((dt - 0.05 * expected).abs() < 1e-6);
        }
    }

    /// A creature's command timers run on the world's clock, which stands while a script's cutscene holds the world
    /// (the creature's Update dt is world time, DAOLib dev/TURN_BASED.md; a cut holds the world timer and every Update,
    /// dev/CUTSCENES.md): a wait due 2 s after it began, 1 s before a 5 s cut, is still 1 s off after it, not done at
    /// once.
    #[test]
    fn a_commands_wait_stands_through_a_cutscene() {
        let mut world = paragon_core::world::World::default();
        world.tick(10.0);
        let until = creature_clock(&world) + 2.0;
        world.tick(11.0);
        world.load_cutscene("cut".to_owned(), Vec::new());
        world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        world.tick(13.0);
        world.tick(16.0);
        assert_eq!(creature_clock(&world), 11.0, "the clock stands in the cut");
        world.mark_cutscene_finished();
        world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
        world.tick(16.5);
        assert!(
            creature_clock(&world) < until,
            "half a second after the cut, the wait goes on"
        );
        world.tick(17.0);
        assert!(creature_clock(&world) >= until, "and ends 1 s after it");
    }
}
