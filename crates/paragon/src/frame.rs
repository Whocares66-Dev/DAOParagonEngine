//! The order of one frame's effects in `Update`, as the exe's frame loop has it (`EclipseGame::Update` 0x00412EB0, read in
//! the audits order-animation-frame.md, order-camera-frame.md and order-render-frame.md), as public system sets that the
//! rest of the app orders against, and the animation clock's own step.
//!
//! The frame, vanilla (F1 to F5) and the sets that stand for it:
//! 1. F1 `DispatchInput` (0x00412EB0): the input's messages are handled before the world. [`InputDispatchSet`] is where a
//!    system that turns input into orders for the world goes (nothing sits in it yet: the click has to follow the HUD's pick,
//!    which follows the interface's update, F5; see [`ModeUpdateSet`]).
//! 2. F3 `CClientExoApp::FrameUpdate` (0x005D7560) -> `GameModeController::Update` (0x00641F90), the world pass:
//!    - V3b each creature's clip events first: `CCObject::DispatchAnimationEvents` (0x0069A600), the first thing of
//!      `RefreshIsInParty` (0x006BD4D0), before its own movement and every creature's AI of the frame, throttled or not. The
//!      readers of the clips' events are in [`ClipEventSet`], before [`WorldPassSet`].
//!    - V3c the movement controller, root motion (`ApplyRootMotion` 0x006A3150, in `UpdateMovement` 0x006BB890), body tilt
//!      (0x006A7AE0) and the commands: [`WorldPassSet`].
//! 3. After the world pass, the mode's update (`GameModeExplore::Update` 0x00712F90: the cursor's pick, `UpdatePlayerSteering`,
//!    whose orders are first stepped next frame) and `GameMode::Update` (0x00694640: `UpdateCamera`, the rig and its shake, then
//!    `LodManager::Update` 0x00619060): [`ModeUpdateSet`].
//! 4. FrameUpdate's tail: the fade's scale given to the world timer and to the animation manager (`SetTimeScale`, slot 0x18),
//!    F4 `FrameStep` (0x004025C0) stepping the animation clock with it the same frame, F5 `UpdateGUI` before the scenes' tick:
//!    the interface's update is after the mode's (`gui::drive` is `.after(ModeUpdateSet)`).
//!
//! The animation clock: `AnimationManager::Update` (0x0080E280) steps by `min(now - last, 0.1) x scale`, the scale being what
//! `FrameUpdate` has just set from the fade, so a change of the scale is seen by the clips in the frame it is made; the world
//! timer's `Update` (0x00A358F0) caps its frame at the same 0.1 s but multiplies by the speed stored a frame before. Bevy's
//! `Time` is the world's (`Time<Virtual>`, capped at 100 ms in main.rs, and `set_relative_speed` taking effect at the next
//! frame's `First`, as the timer's speed does); [`AnimationStep`] is the animation's, which `animation_time_in` gives the clip
//! systems as their `Time`.
//!
//! Not pipelined away: the exe's render is pipelined with the simulation as Bevy's is, so `PipelinedRenderingPlugin` stays on.
//! `TickScene` (0x0052A090) waits for the render thread (`WaitForRenderThread` 0x00527840, `RenderCommandProcessorTask::
//! DrainAndReset`) only once a frame, after the scene's animation, face and object updates, before the emitters (the
//! `frameFirst` branch, 0x0052A116), and the frame's draw commands go to a command ring that `ThreadedGraphicsDriver` fills
//! (0x00A228C0 `Present`, 0x00A233A0 `PresentSurface`: a wait only when the ring is full). So frame N's render runs while frame
//! N+1's input, world pass and camera are computed: the picture shown is one frame behind the input read, in the exe as here.

use bevy::prelude::*;

/// The input's messages turned into orders (F1, `DispatchInput` 0x00412EB0), before the world pass.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct InputDispatchSet;

/// The readers of a clip's events (the `OnAnimationEvent` handlers of `CCObject::DispatchAnimationEvents` 0x0069A600, V3b):
/// the movement controller's events 25 and 26, a node hidden or shown (0x27 and 0x28), a visual effect played once (0x26) and
/// the game speed (0x21). They run before [`WorldPassSet`], the events of the last frame's animation tick being delivered
/// before any creature's controller or AI of this frame, and the game speed before the time scale is taken (`game_time_scale`).
/// The events are written in `PostUpdate` (Bevy's `advance_animations`), so each is read one frame on, as the exe's are
/// (produced by the animation tick F5a, delivered at F3 of the next frame).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ClipEventSet;

/// The creatures' per-frame update: the commands and the AI, the movement controller, the root motion and the body tilt
/// (`GameModeController::Update` 0x00641F90, V3 to V8).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct WorldPassSet;

/// The mode's update after the world pass (`GameModeExplore::Update` 0x00712F90 and `GameMode::Update` 0x00694640): the
/// camera's controller and its shake, the player's steering, and `LodManager::Update` (0x00619060) after the camera.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct ModeUpdateSet;

/// The animation clock's step this frame, seconds (`AnimationManager::Update` 0x0080E280): set by the time scale's system
/// ([`step_time_scale`]), read by the clip systems through `Time` between [`animation_time_in`] and [`animation_time_out`].
#[derive(Resource, Default, Debug, Clone, Copy)]
pub struct AnimationStep(pub f32);

/// The world's `Time` while the clip systems have the animation's.
#[derive(Resource, Default)]
struct WorldTime(Option<Time>);

pub struct FrameOrderPlugin;

impl Plugin for FrameOrderPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<AnimationStep>()
            .init_resource::<WorldTime>()
            .configure_sets(
                Update,
                (InputDispatchSet, ClipEventSet, WorldPassSet, ModeUpdateSet).chain(),
            )
            .add_systems(
                PostUpdate,
                (
                    animation_time_in.before(crate::creature::clipset::advance),
                    animation_time_out
                        .after(crate::creature::clipset::expire)
                        .after(animation_time_in),
                ),
            );
    }
}

/// The game's time scale for the frame (`CClientExoApp::FrameUpdate` 0x005D7560, after the mode's update): the fade advances by
/// the frame's real seconds, none while the game is paused; a value of 0 or more is the world timer's speed (+0x54, which its
/// next `Advance` takes: Bevy's relative speed, applied at the next `First`), and the animation manager's scale, which
/// `FrameStep` steps the clips with in this same frame: the returned [`AnimationStep`].
pub fn step_time_scale(scale: &mut paragon_core::time_scale::TimeScale, time: &mut Time<Virtual>, real: f32) -> f32 {
    let paused = time.is_paused();
    scale.advance(if paused { 0.0 } else { real });
    let current = scale.current();
    if current >= 0.0 && time.relative_speed() != current {
        time.set_relative_speed(current);
    }
    paragon_core::time_scale::animation_step(real, current, paused)
}

/// The clip systems' `Time` is the animation clock's for the frame: the step `FrameStep` gives `AnimationManager::Update`
/// (0x0080E280). The world's is kept to be put back by [`animation_time_out`].
fn animation_time_in(step: Res<AnimationStep>, mut time: ResMut<Time>, mut kept: ResMut<WorldTime>) {
    let mut clip = *time;
    clip.advance_by(std::time::Duration::from_secs_f32(step.0.max(0.0)));
    kept.0 = Some(std::mem::replace(&mut *time, clip));
}

/// The world's `Time` put back after the clips are stepped.
fn animation_time_out(mut time: ResMut<Time>, mut kept: ResMut<WorldTime>) {
    if let Some(world) = kept.0.take() {
        *time = world;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::time_scale::TimeScale;

    #[derive(Resource, Default)]
    struct Log(Vec<&'static str>);

    fn log(what: &'static str) -> impl Fn(ResMut<Log>) {
        move |mut l| l.0.push(what)
    }

    /// The order of a frame's effects (0x00412EB0, 0x005D7560, 0x0069A600, 0x00712F90, 0x00694640): input, the clip events,
    /// the world pass, the mode's update; whatever order the systems were added in.
    #[test]
    fn the_frames_sets_run_in_the_exes_order() {
        let mut app = App::new();
        app.init_resource::<Log>()
            .insert_resource(Time::<()>::default())
            .add_plugins(FrameOrderPlugin);
        app.add_systems(Update, log("mode").in_set(ModeUpdateSet))
            .add_systems(Update, log("world").in_set(WorldPassSet))
            .add_systems(Update, log("events").in_set(ClipEventSet))
            .add_systems(Update, log("input").in_set(InputDispatchSet));
        app.update();
        assert_eq!(app.world().resource::<Log>().0, ["input", "events", "world", "mode"]);
    }

    /// `FrameUpdate` (0x005D7560) gives the animation manager the scale of the frame, which `FrameStep` (0x004025C0) steps by
    /// the same frame (0x0080E280), where the world timer takes the speed at its next `Advance` (0x00A358F0).
    #[test]
    fn a_scale_set_this_frame_steps_the_animation_this_frame_and_the_world_the_next() {
        let mut scale = TimeScale::default();
        scale.acquire(7);
        scale.animation_event("0.5", 7);
        let mut time = Time::<Virtual>::default();
        assert_eq!(time.relative_speed(), 1.0);
        let step = step_time_scale(&mut scale, &mut time, 0.016);
        // The fade has begun to move (0x005CC4D0), so the scale is below 1 already: the clips take it now.
        assert!(scale.current() < 1.0);
        assert!((step - 0.016 * scale.current()).abs() < 1e-7, "{step}");
        // The world's own speed is set for its next frame's advance: Bevy takes it at the next `First`.
        assert_eq!(time.relative_speed(), scale.current());
        // Paused: no step for the animation (0x0080E280, +0x74).
        time.pause();
        assert_eq!(step_time_scale(&mut scale, &mut time, 0.016), 0.0);
    }

    /// `FrameUpdate` (0x005D77B3) advances the fade by the frame's seconds, once: a ramp of 1 s from 1 to 0.5 is half way
    /// along the sine ease (0x005CC4D0) after 0.5 s, at 0.75, and at its end after another.
    #[test]
    fn the_fade_advances_by_the_frames_seconds() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut time = Time::<Virtual>::default();
        step_time_scale(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
        step_time_scale(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 0.5).abs() < 1e-6, "{}", scale.current());
    }

    /// `FrameUpdate` (0x005D778E to 0x005D77A1): where the world timer's step of the frame is 0, the paused game, the fade is
    /// advanced by 0 and a ramp under way stays where it is; it goes on when the game does.
    #[test]
    fn a_paused_game_holds_the_fade() {
        let mut scale = TimeScale::default();
        scale.set_time_scale(0.5, 1.0, None);
        let mut time = Time::<Virtual>::default();
        time.pause();
        step_time_scale(&mut scale, &mut time, 0.5);
        step_time_scale(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 1.0).abs() < 1e-6, "{}", scale.current());
        time.unpause();
        step_time_scale(&mut scale, &mut time, 0.5);
        assert!((scale.current() - 0.75).abs() < 1e-6, "{}", scale.current());
    }

    /// `FrameUpdate` (0x005D77C8 to 0x005D77D9): a fade value of 0 or more is stored as the world timer's speed (+0x54), 0
    /// itself included (`TEST AH, 0x1`: only a value under 0 jumps the store).
    #[test]
    fn a_scale_of_zero_or_more_is_the_worlds_speed() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        step_time_scale(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), 0.25);
        scale.set_time_scale(0.0, 0.0, None);
        step_time_scale(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), 0.0);
    }

    /// `FrameUpdate` (0x005D77D1): a fade value under 0 jumps over the store, so the world timer keeps the speed it had.
    #[test]
    fn a_scale_under_zero_leaves_the_worlds_speed() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        step_time_scale(&mut scale, &mut time, 0.016);
        scale.set_time_scale(-0.5, 0.0, None);
        step_time_scale(&mut scale, &mut time, 0.016);
        assert_eq!(time.relative_speed(), 0.25);
    }

    /// `FrameUpdate` (0x005D77E0 to 0x005D77F6) hands the animation manager the fade's value after the sign test's two ways
    /// have joined: the clips' step of the frame is scaled by it whether it went to the world timer or not.
    #[test]
    fn the_animation_takes_the_scale_whatever_its_sign() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        scale.set_time_scale(0.25, 0.0, None);
        assert!((step_time_scale(&mut scale, &mut time, 0.016) - 0.016 * 0.25).abs() < 1e-7);
        scale.set_time_scale(-0.5, 0.0, None);
        assert!((step_time_scale(&mut scale, &mut time, 0.016) - 0.016 * -0.5).abs() < 1e-7);
    }

    /// The animation's cap is 0.1 s (0xAE7D70) and the world's is too (0xAE7BD8): a long frame steps both by 0.1 s.
    #[test]
    fn a_long_frame_steps_the_animation_by_the_cap() {
        let mut scale = TimeScale::default();
        let mut time = Time::<Virtual>::default();
        assert!((step_time_scale(&mut scale, &mut time, 0.5) - 0.1).abs() < 1e-7);
    }

    /// The clip systems read the animation's step and the world's `Time` is whole again after them.
    #[test]
    fn the_clip_systems_read_the_animation_step_and_the_world_time_comes_back() {
        #[derive(Resource, Default)]
        struct Seen(Vec<f32>);
        let mut app = App::new();
        app.init_resource::<Seen>()
            .insert_resource(Time::<()>::default())
            .add_plugins(FrameOrderPlugin)
            .add_systems(
                PostUpdate,
                (
                    (|time: Res<Time>, mut s: ResMut<Seen>| s.0.push(time.delta_secs()))
                        .after(animation_time_in)
                        .before(animation_time_out),
                    (|time: Res<Time>, mut s: ResMut<Seen>| s.0.push(time.delta_secs())).after(animation_time_out),
                ),
            )
            .add_systems(
                PostUpdate,
                (|mut t: ResMut<Time>| t.advance_by(std::time::Duration::from_millis(20))).before(animation_time_in),
            );
        app.world_mut().resource_mut::<AnimationStep>().0 = 0.005;
        app.update();
        let seen = &app.world().resource::<Seen>().0;
        assert!((seen[0] - 0.005).abs() < 1e-6, "{seen:?}");
        assert!((seen[1] - 0.02).abs() < 1e-6, "{seen:?}");
    }

    /// The real systems, added by their own plugins, build into one schedule with the frame's order and no cycle among the
    /// edges this file's sets add to the older ones (a cycle panics when the schedule first runs).
    #[test]
    fn the_real_update_schedule_builds_with_the_frames_sets() {
        let mut app = App::new();
        app.add_plugins((
            FrameOrderPlugin,
            crate::scripting::ScriptPlugin,
            crate::movement::walk::WalkPlugin,
            crate::creature::tilt::TiltPlugin,
            crate::creature::root_motion::RootMotionPlugin,
            crate::creature::node_events::NodeEventsPlugin,
            crate::camera::GameCameraPlugin,
            // The aim and effect systems run in the full schedule, which must have no ordering cycle.
            crate::input::aim::AimPlugin,
            crate::render::vfx::VfxPlugin,
        ));
        app.world_mut().schedule_scope(Update, |world, schedule| {
            if let Err(e) = schedule.initialize(world) {
                let names: Vec<String> = schedule
                    .graph()
                    .systems
                    .iter()
                    .map(|(k, s, _)| format!("{k:?} {}", s.name()))
                    .collect();
                panic!(
                    "the Update schedule has a cycle: {e:?}
{}",
                    names.join(
                        "
"
                    )
                );
            }
        });
    }
}
