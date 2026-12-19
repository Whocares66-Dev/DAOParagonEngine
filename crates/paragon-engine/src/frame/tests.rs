use super::*;
use paragon_core::app::time_scale::{AnimationPause, TimeScale};
use std::time::Duration;

#[test]
fn the_order_check_includes_standalone_world_resources() {
    use paragon_core::world::resources::VisibleOrder;

    let mut app = App::new();
    app.init_resource::<VisibleOrder>()
        .add_systems(Update, (|_: ResMut<VisibleOrder>| {}, |_: Res<VisibleOrder>| {}));
    assert_eq!(unordered_world_writers(app.world_mut(), Update).len(), 1);
}

/// The frame's tail on a frame clock whose step before and after its update is the one `real`, the world timer's step
/// `time`'s: the fade ([`advance_time_scale`]), then the animation manager's update ([`step_animation_clock`]); answers
/// its game step.
fn step_time_scale(scale: &mut TimeScale, animations: AnimationPause, time: &mut Time<Virtual>, real: f32) -> f32 {
    let speed = advance_time_scale(scale, time, real, 1.0);
    step_animation_clock(&mut Time::default(), real, speed, animations.paused())
}

/// [`step_time_scale`] with the animation manager unpaused.
fn step(scale: &mut TimeScale, time: &mut Time<Virtual>, real: f32) -> f32 {
    step_time_scale(scale, AnimationPause::default(), time, real)
}

/// A whole frame of `real`: the world timer's advance at its head (none while `time` is paused), then [`step`].
fn whole_frame(scale: &mut TimeScale, time: &mut Time<Virtual>, real: f32) -> f32 {
    let advance = if time.is_paused() {
        Duration::ZERO
    } else {
        Duration::from_secs_f32(real)
    };
    time.advance_by(advance);
    step(scale, time, real)
}

/// `FrameUpdate` (0x005D7560) skips only the world timer's `Advance` while paused (0x005D757E) and gives the mode's
/// update the frame clock's step (0x005D759B): with the world's clock paused, the mode's clock still runs, so the
/// explore mode's pick goes on under a paused training step (#519).
#[test]
fn the_modes_clock_runs_while_the_world_is_paused() {
    #[derive(Resource, Default)]
    struct Seen(f32, f32);
    let mut app = super::order_tests::app();
    app.init_resource::<Seen>().insert_resource(world_clock()).add_systems(
        Update,
        (|mode: Res<Time<Frame>>, world: Res<Time<Virtual>>, mut seen: ResMut<Seen>| {
            seen.0 += mode.delta_secs();
            seen.1 += world.delta_secs();
        })
        .in_set(ModeUpdateSet),
    );
    let start = std::time::Instant::now();
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    for frame in 1..=3u32 {
        let at = start + Duration::from_millis(u64::from(frame) * 50);
        app.world_mut().resource_mut::<Time<Frame>>().context_mut().next = Some(at);
        app.update();
    }
    let seen = app.world().resource::<Seen>();
    assert!(seen.0 > 0.0, "the mode's clock stood still under the pause");
    assert_eq!(seen.1, 0.0, "the world's clock moved under the pause");
}

/// When the game is paused by any path, the world's clock shall step nothing from the next frame's head until the
/// game is unpaused.
/// [`SetWorldClocksStopped` 0x005D5540; FrameUpdate's `Advance` skipped while stopped, 0x005D757E; slot 18
/// 0x005C5E80]
#[test]
fn the_worlds_clock_follows_the_games_pause_at_the_frames_head() {
    use crate::scripting::rules::{rules_into, rules_mut};
    let mut app = App::new();
    rules_into(app.world_mut(), paragon_core::world::World::default());
    app.add_plugins(bevy::time::TimePlugin)
        .add_systems(First, follow_pause.before(bevy::time::TimeSystems));
    let stands = |app: &App| {
        let clock = app.world().resource::<Time<Virtual>>();
        (clock.is_paused(), clock.delta().is_zero())
    };
    app.update();
    assert!(!stands(&app).0, "running");
    rules_mut(app.world_mut()).set_paused(true, false);
    app.update();
    assert_eq!(stands(&app), (true, true), "paused: the frame steps nothing");
    rules_mut(app.world_mut()).set_paused(false, false);
    app.update();
    assert!(!stands(&app).0, "unpaused");
}

/// What a frame's dispatch asks of the game's pause, and the world's step each later part of the frame was answered.
#[derive(Resource, Default)]
struct PauseFrames {
    ask: Option<bool>,
    seen: Vec<(&'static str, Duration, Duration, bool)>,
}

/// The game's frame with Bevy's clocks stepping 50 ms a frame, the world's clock following the pause at the frame's
/// head, a system of the input's dispatch that makes the pause asked, and one of the world pass and one of the
/// interface's update that record the world's step (`Time<Virtual>`'s, the generic `Time`'s) and whether the clock
/// is paused.
fn pause_frames() -> App {
    use crate::scripting::rules::{rules_into, rules_mut};
    fn record(part: &'static str) -> impl Fn(Res<Time<Virtual>>, Res<Time>, ResMut<PauseFrames>) {
        move |world, time, mut frames| {
            frames.seen.push((part, world.delta(), time.delta(), world.is_paused()));
        }
    }
    let mut app = App::new();
    rules_into(app.world_mut(), paragon_core::world::World::default());
    app.add_plugins((bevy::time::TimePlugin, FrameOrderPlugin))
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )))
        .init_resource::<PauseFrames>()
        .add_systems(First, follow_pause.before(bevy::time::TimeSystems))
        .add_systems(
            Update,
            (
                (|world: &mut World| {
                    let ask = world.resource_mut::<PauseFrames>().ask.take();
                    if let Some(paused) = ask {
                        assert!(rules_mut(world).set_paused(paused, true));
                    }
                })
                .in_set(InputDispatchSet),
                record("world").in_set(WorldPassSet),
                record("interface").in_set(InterfaceUpdateSet),
            ),
        );
    app
}

/// One frame with the pause `ask`ed at its dispatch; answers what the world pass and the interface were answered.
fn pause_frame(app: &mut App, ask: Option<bool>) -> Vec<(&'static str, Duration, Duration, bool)> {
    app.world_mut().resource_mut::<PauseFrames>().ask = ask;
    app.update();
    std::mem::take(&mut app.world_mut().resource_mut::<PauseFrames>().seen)
}

/// When the input's dispatch pauses the game in a frame whose world step Bevy has already made, the world's clock
/// shall answer a step of 0 to everything after the dispatch in that same frame, and in every frame the pause lasts.
/// [DispatchInput in EclipseGame::Update 0x00412EB0 -> CClientExoApp::SetPaused 0x005D6740 -> SetWorldClocksStopped
/// 0x005D5540 -> WorldTimer::Freeze 0x00A35DE0 -> SetFrozen 0x00A359E0 `deltaSeconds = 0`; FrameUpdate 0x005D7560
/// skips Advance at 0x005D757E]
#[test]
fn a_pause_from_the_frames_dispatch_leaves_that_frame_no_world_step() {
    let frame = Duration::from_millis(50);
    let mut app = pause_frames();
    // The first frame gives the clocks their start.
    pause_frame(&mut app, None);
    assert_eq!(
        pause_frame(&mut app, None),
        [("world", frame, frame, false), ("interface", frame, frame, false)],
        "running"
    );
    let stood = [
        ("world", Duration::ZERO, Duration::ZERO, true),
        ("interface", Duration::ZERO, Duration::ZERO, true),
    ];
    assert_eq!(pause_frame(&mut app, Some(true)), stood, "the frame of the pause");
    assert_eq!(pause_frame(&mut app, None), stood, "paused");
}

/// When the input's dispatch unpauses the game, the world's clock shall be running again in that same frame with a
/// step of 0, and shall step the whole frame from the next. [SetWorldClocksStopped 0x005D5540 -> WorldTimer::Unfreeze
/// 0x00A35E20 -> SetFrozen 0x00A359E0: the baseline moved to now, no step given; FrameUpdate 0x005D7560's Advance
/// 0x00A35A10 then measures from it]
#[test]
fn an_unpause_from_the_frames_dispatch_restarts_the_clock_with_no_step_that_frame() {
    let frame = Duration::from_millis(50);
    let mut app = pause_frames();
    pause_frame(&mut app, None);
    pause_frame(&mut app, Some(true));
    assert_eq!(
        pause_frame(&mut app, Some(false)),
        [
            ("world", Duration::ZERO, Duration::ZERO, false),
            ("interface", Duration::ZERO, Duration::ZERO, false)
        ],
        "the frame of the unpause"
    );
    assert_eq!(
        pause_frame(&mut app, None),
        [("world", frame, frame, false), ("interface", frame, frame, false)],
        "the frame after"
    );
}

/// When the game is paused after a part of the frame has taken the world's step (a mode's enter in the world pass, a
/// screen in the interface's update), the parts before the pause shall keep the step they were answered and the
/// parts after it shall be answered 0. [GameModeController::SwitchMode 0x00641D30's enters call SetPaused 0x005D6740
/// inside FrameUpdate 0x005D7560, after its Advance; SetFrozen 0x00A359E0 zeroes the step from there on]
#[test]
fn a_pause_made_later_in_the_frame_zeroes_the_step_from_there_on() {
    use crate::scripting::rules::rules_mut;
    let frame = Duration::from_millis(50);
    let mut app = pause_frames();
    app.add_systems(
        Update,
        (|world: &mut World| {
            // The first frame that has a world step: the one after the clocks' start.
            if !world.resource::<Time<Virtual>>().delta().is_zero() {
                assert!(rules_mut(world).set_paused(true, false));
            }
        })
        .after(WorldPassSet)
        .before(ModeUpdateSet),
    );
    pause_frame(&mut app, None);
    assert_eq!(
        pause_frame(&mut app, None),
        [
            ("world", frame, frame, false),
            ("interface", Duration::ZERO, Duration::ZERO, true)
        ]
    );
}

/// While the clips have the generic `Time` for the animation's step, a pause shall stand the world's clock and leave
/// the clips' `Time` as it is: the world's is put back after them, already at 0.
#[test]
fn a_pause_while_the_clips_hold_the_time_leaves_them_the_animation_step() {
    use crate::scripting::rules::{rules_into, rules_mut};
    let step = Duration::from_millis(20);
    let mut app = App::new();
    rules_into(app.world_mut(), paragon_core::world::World::default());
    app.add_plugins(FrameOrderPlugin);
    let world = app.world_mut();
    world
        .resource_mut::<Time<Virtual>>()
        .advance_by(Duration::from_millis(50));
    world.resource_mut::<Time>().advance_by(step);
    assert!(rules_mut(world).set_paused(true, false));
    assert_eq!(world.resource::<Time>().delta(), step);
    assert!(world.resource::<Time<Virtual>>().delta().is_zero());
    assert!(world.resource::<Time<Virtual>>().is_paused());
}

/// While a frame's update runs, the frame clock shall answer the step its last update left, and after `FrameStep`
/// has updated it, the time since that update; its first update shall step by the time since the clock was made,
/// before which it has no step to give. [CClientExoApp::FrameUpdate 0x005D7560: the read at 0x005D759B;
/// EclipseGame::Update 0x00412EB0: FrameUpdate at 0x00412FAD, FrameStep at 0x00412FD4; ITimer::ITimer 0x004CB130;
/// ITimer::Update 0x004CB160]
#[test]
fn the_frame_clock_answers_its_last_step_until_frame_step_updates_it() {
    /// The clock's step as a reader finds it: none while it has made none.
    fn delta_secs(clock: &Time<Frame>) -> Option<f32> {
        (!clock.delta().is_zero()).then(|| clock.delta_secs())
    }
    /// `FrameStep`'s update at `now`, answering the step it leaves.
    fn step_at(clock: &mut Time<Frame>, now: std::time::Instant) -> Option<f32> {
        step_frame_clock(clock, now);
        delta_secs(clock)
    }
    let start = std::time::Instant::now();
    let mut clock = Time::new_with(Frame::made_at(start));
    assert_eq!(delta_secs(&clock), None);
    // The first frame's FrameStep steps by the time since the clock was made.
    assert_eq!(step_at(&mut clock, start + Duration::from_millis(20)), Some(0.02));
    // The second frame's update reads that step until its FrameStep makes the next.
    assert_eq!(delta_secs(&clock), Some(0.02));
    assert_eq!(step_at(&mut clock, start + Duration::from_millis(40)), Some(0.02));
    // The third frame stalls for half a second: its update still reads the 20 ms, and the stall is the next
    // frame's.
    assert_eq!(delta_secs(&clock), Some(0.02));
    assert_eq!(step_at(&mut clock, start + Duration::from_millis(540)), Some(0.5));
    assert_eq!(delta_secs(&clock), Some(0.5));
}

/// While a frame's update runs, the mode's update shall read the step the frame clock's last update made, and what
/// runs after `FrameStep` (the clips, in `PostUpdate`) the step its update made in this frame; a stall is the
/// mode's a frame late. [CClientExoApp::FrameUpdate 0x005D7560: the read at 0x005D759B; EclipseGame::Update
/// 0x00412EB0: FrameUpdate at 0x00412FAD, FrameStep 0x004025C0 at 0x00412FD4; ITimer::Update 0x004CB160]
#[test]
fn the_modes_update_reads_the_last_frames_step_and_the_clips_this_frames() {
    #[derive(Resource, Default)]
    struct Seen(Vec<(&'static str, f32)>);
    let start = std::time::Instant::now();
    let mut app = super::order_tests::app();
    // The frame clock made at the first frame's instant, so that frame's step is nothing.
    app.init_resource::<Seen>()
        .insert_resource(Time::new_with(Frame::made_at(start)))
        .add_systems(
            Update,
            (|clock: Res<Time<Frame>>, mut seen: ResMut<Seen>| seen.0.push(("mode", clock.delta_secs())))
                .in_set(ModeUpdateSet),
        )
        .add_systems(PostUpdate, |clock: Res<Time<Frame>>, mut seen: ResMut<Seen>| {
            seen.0.push(("clips", clock.delta_secs()));
        });
    for ms in [0, 20, 520] {
        app.world_mut().resource_mut::<Time<Frame>>().context_mut().next = Some(start + Duration::from_millis(ms));
        app.update();
    }
    assert_eq!(
        app.world().resource::<Seen>().0,
        [
            ("mode", 0.0),
            ("clips", 0.0),
            ("mode", 0.0),
            ("clips", 0.02),
            ("mode", 0.02),
            ("clips", 0.5)
        ]
    );
}

/// `FrameUpdate` (0x005D7560) gives the animation manager the scale of the frame, which `FrameStep` (0x004025C0)
/// steps by the same frame (0x0080E280), where the world timer takes the speed at its next `Advance` (0x00A358F0).
#[test]
fn a_scale_set_this_frame_steps_the_animation_this_frame_and_the_world_the_next() {
    let mut scale = TimeScale::default();
    scale.acquire(7);
    scale.animation_event("0.5", 7);
    let mut time = Time::<Virtual>::default();
    assert_eq!(time.relative_speed(), 1.0);
    let stepped = whole_frame(&mut scale, &mut time, 0.016);
    // The fade has begun to move (0x005CC4D0), so the scale is below 1 already: the clips take it now.
    assert!(scale.current() < 1.0);
    assert!((stepped - 0.016 * scale.current()).abs() < 1e-7, "{stepped}");
    // The world's own speed is set for its next frame's advance: Bevy takes it at the next `First`.
    assert_eq!(time.relative_speed(), scale.current());
    // Paused: no step for the animation (0x0080E280, +0x74).
    time.pause();
    let mut stopped = AnimationPause::default();
    stopped.clocks_stopped(true);
    assert_eq!(step_time_scale(&mut scale, stopped, &mut time, 0.016), 0.0);
}

/// Character creation's enter (0x00719540) pauses the game and then unpauses the animation manager (0x0071966D):
/// the clips step while the world clock stands, until the clocks next change (`SetWorldClocksStopped` 0x005D5540
/// hands only a change on), and the fade, which is the world timer's, stays.
#[test]
fn creations_unpause_steps_the_clips_under_a_paused_clock() {
    let mut scale = TimeScale::default();
    scale.set_time_scale(0.5, 1.0, None);
    let mut animations = AnimationPause::default();
    let mut time = Time::<Virtual>::default();
    time.pause();
    animations.clocks_stopped(true);
    animations.set_paused(false);
    assert!((step_time_scale(&mut scale, animations, &mut time, 0.016) - 0.016).abs() < 1e-7);
    assert!((scale.current() - 1.0).abs() < 1e-6, "the paused world holds the fade");
    // Without creation's unpause the same pause stops them.
    let mut animations = AnimationPause::default();
    animations.clocks_stopped(true);
    assert_eq!(step_time_scale(&mut scale, animations, &mut time, 0.016), 0.0);
}

/// `FrameUpdate` (0x005D77B3) advances the fade by the frame's seconds, once: a ramp of 1 s from 1 to 0.5 is half
/// way along the sine ease (0x005CC4D0) after 0.5 s, at 0.75, and at its end after another.
#[test]
fn the_fade_advances_by_the_frames_seconds() {
    let mut scale = TimeScale::default();
    scale.set_time_scale(0.5, 1.0, None);
    let mut time = Time::<Virtual>::default();
    whole_frame(&mut scale, &mut time, 0.5);
    assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
    whole_frame(&mut scale, &mut time, 0.5);
    assert!((scale.current() - 0.5).abs() < 1e-6, "{}", scale.current());
}

/// `FrameUpdate` (0x005D778E to 0x005D77A1): where the world timer's step of the frame is 0, the paused game, the
/// fade is advanced by 0 and a ramp under way stays where it is; it goes on when the game does.
#[test]
fn a_paused_game_holds_the_fade() {
    let mut scale = TimeScale::default();
    scale.set_time_scale(0.5, 1.0, None);
    let mut time = Time::<Virtual>::default();
    time.pause();
    whole_frame(&mut scale, &mut time, 0.5);
    whole_frame(&mut scale, &mut time, 0.5);
    assert!((scale.current() - 1.0).abs() < 1e-6, "{}", scale.current());
    time.unpause();
    whole_frame(&mut scale, &mut time, 0.5);
    assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
}

/// FrameUpdate (0x005D7560, 0x005D77C8..0x005D77F6) skips negative world speeds but always scales animation.
#[test]
fn frame_scale_controls_world_and_animation_clocks() {
    let mut scale = TimeScale::default();
    let mut time = Time::<Virtual>::default();
    for (factor, speed, animation) in [(0.25, 0.25, 0.004), (-0.5, 0.25, -0.008), (0.0, 0.0, 0.0)] {
        scale.set_time_scale(factor, 0.0, None);
        let dt = step(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), speed, "scale {factor}");
        assert!((dt - animation).abs() < 1e-7, "scale {factor}: {dt}");
    }
}

/// The world's clock as the app starts it and the machine's, which has been read once.
fn clocks() -> (Time<Virtual>, Time<Real>) {
    let mut real = Time::<Real>::default();
    real.update_with_duration(Duration::ZERO);
    (world_clock(), real)
}

/// A frame `micros` after the last: the machine's clock read and the world's stepped, as Bevy's `First` does.
/// Answers the world's step.
fn frame(world: &mut Time<Virtual>, real: &mut Time<Real>, micros: u64) -> Duration {
    real.update_with_duration(Duration::from_micros(micros));
    bevy::time::update_virtual_time(&mut Time::default(), world, real);
    world.delta()
}

/// 0x00A358F6: a frozen timer answers 0 and its total stands, paused (the virtual clock) or held (the world's
/// `now`).
#[test]
fn a_frozen_world_timer_steps_nothing_and_its_total_stands() {
    let (mut clock, mut real) = clocks();
    frame(&mut clock, &mut real, 16_000);
    clock.pause();
    assert_eq!(frame(&mut clock, &mut real, 16_000), Duration::ZERO);
    assert_eq!(frame(&mut clock, &mut real, 700_000), Duration::ZERO);
    assert_eq!(clock.elapsed(), Duration::from_micros(16_000));

    // Held (a cutscene): the clock goes on and the world's time does not.
    let (mut clock, mut real) = clocks();
    let mut world = paragon_core::world::World::default();
    frame(&mut clock, &mut real, 16_000);
    world.tick(clock.elapsed_secs_f64());
    let stood = world.clock().now;
    world.set_held(true);
    frame(&mut clock, &mut real, 16_000);
    world.tick(clock.elapsed_secs_f64());
    assert_eq!(world.clock().now, stood);
}

/// 0x00A35931, 0x00A3595A: the frame is the clock's time since the last update's reading, each update's reading
/// being where the next is measured from.
#[test]
fn the_world_timer_steps_the_time_since_its_last_reading() {
    let (mut clock, mut real) = clocks();
    assert_eq!(frame(&mut clock, &mut real, 16_000), Duration::from_micros(16_000));
    assert_eq!(frame(&mut clock, &mut real, 33_333), Duration::from_micros(33_333));
    assert_eq!(frame(&mut clock, &mut real, 1), Duration::from_micros(1));
    assert_eq!(frame(&mut clock, &mut real, 0), Duration::ZERO);
}

/// 0x00A3593E to 0x00A35950: a frame of 0.1 s (0x00AE7BD8) or more steps as 0.1 s; one below it is kept whole.
#[test]
fn a_long_frame_steps_the_world_by_the_cap() {
    let (mut clock, mut real) = clocks();
    assert_eq!(frame(&mut clock, &mut real, 500_000), world_frame_max());
    assert_eq!(frame(&mut clock, &mut real, 60_000_000), world_frame_max());
    assert_eq!(frame(&mut clock, &mut real, 100_000), world_frame_max());
    assert_eq!(frame(&mut clock, &mut real, 99_999), Duration::from_micros(99_999));
}

/// 0x00A3595D to 0x00A35963: the step is the capped frame times the speed (+0x54), the cap taken before the
/// product: a 150 ms frame at half speed steps 50 ms, not 75, and an 80 ms frame at double speed steps 160 ms, not
/// 100.
#[test]
fn the_world_steps_the_capped_frame_times_the_speed() {
    let (mut clock, mut real) = clocks();
    set_world_speed(&mut clock, 0.5);
    assert_eq!(frame(&mut clock, &mut real, 20_000), Duration::from_millis(10));
    assert_eq!(frame(&mut clock, &mut real, 150_000), world_frame_max() / 2);
    assert_eq!(frame(&mut clock, &mut real, 2_000_000), world_frame_max() / 2);
    set_world_speed(&mut clock, 2.0);
    assert_eq!(frame(&mut clock, &mut real, 80_000), Duration::from_millis(160));
    assert_eq!(frame(&mut clock, &mut real, 150_000), world_frame_max() * 2);
    // Speed 0 steps nothing, and the speed after it caps as its own.
    set_world_speed(&mut clock, 0.0);
    assert_eq!(frame(&mut clock, &mut real, 150_000), Duration::ZERO);
    set_world_speed(&mut clock, 1.0);
    assert_eq!(frame(&mut clock, &mut real, 150_000), world_frame_max());
}

/// 0x00A3595D: the speed is the one stored before the update (`FrameUpdate` 0x005D7560 stores it after the frame's
/// `Advance`), so a speed set in a frame leaves that frame's step and scales the next, a long one from the cap.
#[test]
fn a_speed_set_in_a_frame_scales_the_world_from_the_next() {
    let (mut clock, mut real) = clocks();
    let mut scale = TimeScale::default();
    scale.acquire(7);
    scale.animation_event("0.5", 7);
    assert_eq!(frame(&mut clock, &mut real, 16_000), Duration::from_micros(16_000));
    step(&mut scale, &mut clock, 0.016);
    let speed = f64::from(scale.current());
    assert!(speed < 1.0);
    assert_eq!(
        clock.delta(),
        Duration::from_micros(16_000),
        "the frame stepped already"
    );
    assert_eq!(
        frame(&mut clock, &mut real, 16_000),
        Duration::from_micros(16_000).mul_f64(speed)
    );
    step(&mut scale, &mut clock, 0.0);
    assert_eq!(frame(&mut clock, &mut real, 400_000), world_frame_max().mul_f64(speed));
}

/// 0x00A35972: each step is added to the timer's total, which the world's time is read from (`World::tick`).
#[test]
fn the_worlds_steps_add_up_to_its_total() {
    let (mut clock, mut real) = clocks();
    let mut world = paragon_core::world::World::default();
    let mut total = Duration::ZERO;
    for micros in [16_000, 250_000, 8_000] {
        total += frame(&mut clock, &mut real, micros);
        assert_eq!(clock.elapsed(), total);
        world.tick(clock.elapsed_secs_f64());
        assert_eq!(world.clock().now, total.as_secs_f64());
    }
    assert_eq!(
        total,
        Duration::from_micros(16_000) + world_frame_max() + Duration::from_micros(8_000)
    );
}

/// Vanilla's `ApplicationTime` (`g_graphics+0x40`, slot 25 `0x0052AE80`) never wraps; Bevy's default 3600 s
/// wrap period on `Time<Virtual>` must not reset `elapsed_secs_wrapped()` (`globals.time`) after an hour.
#[test]
fn world_clock_does_not_wrap_elapsed_secs_after_one_hour() {
    let mut clock = world_clock();
    clock.advance_by(Duration::from_secs(4000));
    assert_eq!(clock.elapsed_secs_wrapped(), 4000.0);
    assert_eq!(clock.as_generic().elapsed_secs_wrapped(), 4000.0);
}

/// The animation's cap is 0.1 s (0xAE7D70) and the world's is too (0xAE7BD8): a long frame steps both by 0.1 s.
#[test]
fn a_long_frame_steps_the_animation_by_the_cap() {
    let mut scale = TimeScale::default();
    let mut time = Time::<Virtual>::default();
    assert!((step(&mut scale, &mut time, 0.5) - 0.1).abs() < 1e-7);
}

#[test]
fn stepping_paused_clips_leaves_an_unchanged_generic_clock_clean() {
    let mut app = App::new();
    app.init_resource::<Time>()
        .init_resource::<Time<Virtual>>()
        .init_resource::<Time<Animation>>()
        .add_systems(Update, (animation_time_in, animation_time_out).chain());
    let world = app.world_mut();
    world.clear_trackers();
    world.run_schedule(Update);
    assert!(!world.get_resource_ref::<Time>().unwrap().is_changed());

    world.resource_mut::<Time>().advance_by(Duration::from_millis(25));
    world.clear_trackers();
    world.run_schedule(Update);
    let time = world.get_resource_ref::<Time>().unwrap();
    assert!(time.is_changed());
    assert_eq!(time.delta(), Duration::ZERO);
    assert_eq!(time.elapsed(), Duration::ZERO);
}

/// The clip systems read the animation's step and the world's `Time` is whole again after them.
#[test]
fn the_clip_systems_read_the_animation_step_and_the_world_time_comes_back() {
    #[derive(Resource, Default)]
    struct Seen(Vec<f32>);
    let mut app = super::order_tests::app();
    app.init_resource::<Seen>()
        .add_systems(
            PostUpdate,
            (
                // The clip's Done callback queues a command to count complete loops in this animation step.
                (|mut commands: Commands| {
                    commands.queue(|world: &mut World| {
                        assert_eq!(
                            world.resource::<Time>().delta(),
                            world.resource::<Time<Animation>>().delta(),
                            "the deferred clip callback saw the world step"
                        );
                    });
                })
                .in_set(bevy::app::AnimationSystems)
                .after(animation_time_in),
                (|time: Res<Time>, mut s: ResMut<Seen>| s.0.push(time.delta_secs()))
                    .after(animation_time_in)
                    .before(animation_time_out),
                (|time: Res<Time>, mut s: ResMut<Seen>| s.0.push(time.delta_secs())).after(animation_time_out),
            ),
        )
        .add_systems(
            PostUpdate,
            (|mut world: ResMut<Time<Virtual>>, mut t: ResMut<Time>| {
                world.advance_by(std::time::Duration::from_millis(20));
                *t = world.as_generic();
            })
            .before(animation_time_in),
        );
    app.world_mut()
        .resource_mut::<Time<Animation>>()
        .advance_by(std::time::Duration::from_secs_f32(0.005));
    app.update();
    let seen = &app.world().resource::<Seen>().0;
    assert!((seen[0] - 0.005).abs() < 1e-6, "{seen:?}");
    assert!((seen[1] - 0.02).abs() < 1e-6, "{seen:?}");
}

/// The real systems, added by their own plugins, build into one schedule with the frame's order and no cycle among
/// the edges this file's sets add to the older ones (a cycle panics when the schedule first runs).
#[test]
fn the_real_update_schedule_builds_with_the_frames_sets() {
    let mut app = App::new();
    app.add_plugins((
        FrameOrderPlugin,
        crate::scripting::ScriptPlugin,
        crate::movement::walk::WalkPlugin,
        crate::creature::tilt::TiltPlugin,
        crate::creature::root_motion::RootMotionPlugin,
        crate::creature::clip_events::ClipEventsPlugin,
        crate::camera::GameCameraPlugin,
        // The aim and effect systems run in the full schedule, which must have no ordering cycle.
        crate::input::InputPlugin,
        crate::render::vfx::VfxPlugin,
    ));
    let check = |schedule: &mut Schedule, world: &mut World| {
        if let Err(e) = schedule.initialize(world) {
            let names: Vec<String> = schedule
                .graph()
                .systems
                .iter()
                .map(|(k, s, _)| format!("{k:?} {}", s.name()))
                .collect();
            panic!(
                "the {:?} schedule has a cycle: {e:?}\n{}",
                schedule.label(),
                names.join("\n")
            );
        }
    };
    app.world_mut()
        .schedule_scope(Update, |world, schedule| check(schedule, world));
    // The world frame's host parts run as their own schedules.
    app.world_mut()
        .schedule_scope(crate::scripting::world_pass::ClientPass, |world, schedule| {
            check(schedule, world);
        });
    // (The switch's host part has systems only where the conversations' and the party's plugins are added.)
    let _ = app
        .world_mut()
        .try_schedule_scope(crate::scripting::world_pass::FrameSwitched, |world, schedule| {
            check(schedule, world);
        });
}

#[test]
fn mod_stages_bracket_world_pass_between_input_and_mode_update() {
    #[derive(Resource, Default)]
    struct Log(Vec<&'static str>);

    let mut app = App::new();
    app.init_resource::<Log>().add_plugins(FrameOrderPlugin).add_systems(
        Update,
        (
            (|mut log: ResMut<Log>| log.0.push("input")).in_set(InputDispatchSet),
            (|mut log: ResMut<Log>| log.0.push("pre_mod")).in_set(ModStage::PreWorldTick),
            (|mut log: ResMut<Log>| log.0.push("world_pass")).in_set(WorldPassSet),
            (|mut log: ResMut<Log>| log.0.push("post_mod")).in_set(ModStage::PostWorldTick),
            (|mut log: ResMut<Log>| log.0.push("mode")).in_set(ModeUpdateSet),
        ),
    );
    app.world_mut().run_schedule(Update);
    assert!(app.world().contains_resource::<paragon_plugin::ModRegistry>());
    assert_eq!(
        app.world().resource::<Log>().0,
        vec!["input", "pre_mod", "world_pass", "post_mod", "mode"]
    );
}

/// GUIPartyPicker::OnShow (0x0072B5B0) lifts pause. FrameUpdate (0x005D7560) advances the timer
/// before GameModeController::Update (0x00641F90) skips the world pass.
#[test]
fn ecs_proof_party_picker_advances_world_timer_without_running_ai() {
    use crate::scripting::rules::{rules, rules_into, rules_mut};
    use paragon_core::gui::GameMode;

    let mut app = App::new();
    rules_into(app.world_mut(), paragon_core::world::World::default());
    let world = rules_mut(app.world_mut());
    world.set_game_mode(GameMode::PartyPicker, false);
    world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    assert!(!world.game_mode_controller().runs_world());
    paragon_core::gui::panels::party::kept_pause_lifted(world);
    assert!(!world.paused());
    app.add_plugins(bevy::time::TimePlugin)
        .insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(Duration::from_millis(
            50,
        )))
        .add_systems(First, follow_pause.before(bevy::time::TimeSystems))
        .add_systems(Update, |world: &mut World| {
            let elapsed = world.resource::<Time>().elapsed_secs_f64();
            rules_mut(world).advance_clock(elapsed);
        });
    app.update();
    let before = rules(app.world()).clock().world_ms();
    app.update();
    assert_eq!(rules(app.world()).clock().world_ms() - before, 50);
}
