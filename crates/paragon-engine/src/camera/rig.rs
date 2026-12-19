//! Whose camera work moves the rig this frame, and the one place the scene camera's transform and field of view are
//! written: from the rig.
//!
//! The game has one rig, which the current game mode moves ([`GameCamera::rig`], `paragon_core::camera::CameraRig`).
//! Here the modes' camera work is five systems, and which of them writes the rig this frame is resolved once
//! ([`resolve_driver`], [`CameraDriver`]) from the screens and the scene, the first that holds:
//! 1. `Creation`: character creation's screen is open (ui/stage.rs).
//! 2. `Picker`: the party picker is up (ui/picker_stage.rs).
//! 3. `Cut`: a cutscene plays with a camera of its own (conversation/cutscene.rs).
//! 4. `Line`: a conversation's line with no cut is shot from the speaker's eyes (conversation/line_camera.rs).
//! 5. `Explore`: the game's camera is on (explore.rs: the explore controller, in the explore and combat modes).
//! 6. `Free`: Bevy's `FreeCamera`, the level viewer's, which the rig does not move.
//!
//! The driver stands for the game mode itself: the exe has one current mode and only its update touches the rig; these
//! screens and scenes are not each a game mode here yet. [`apply_pose`] then gives the rig's place, orientation and
//! field of view to the camera's `Transform` and `Projection`, in the mode's update and so before the interface's,
//! turned by the rig's shake (`CClientExoApp::FrameUpdate` 0x005D7560). Nothing else writes the camera while a driver
//! other than [`CameraDriver::Free`] holds it, and [`keep_free_pose`] keeps the free camera's pose for its return.
//!
//! A conversation saves the rig's pose as it begins and puts it back as it ends (`GameModeDialog::Enter` 0x0068FE40,
//! `Leave` 0x006910D0); the explore controller, back in its mode, then places the rig again. Cuts, dialogue shots and
//! the picker give the free camera back when they end (`GameModeCutscene::Leave` 0x00692450).

use super::GameCamera;
use crate::vector::ToGlam;
use bevy::prelude::*;

/// The mode whose camera work moves the rig this frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraDriver {
    /// Bevy's `FreeCamera`, the level viewer's.
    #[default]
    Free,
    /// The explore controller, about the controlled creature (explore.rs).
    Explore,
    /// A conversation's line with no cut (line_camera.rs).
    Line,
    /// A cutscene's camera (cutscene.rs).
    Cut,
    /// The party picker's stage (picker_stage.rs).
    Picker,
    /// Character creation's stage (stage.rs).
    Creation,
}

impl CameraDriver {
    /// A driver that takes the camera from the free one and gives it back, which the transform found is kept for.
    fn borrows(self) -> bool {
        matches!(self, Self::Cut | Self::Line | Self::Picker)
    }
}

/// The scene camera's place and field of view (vertical, radians), in Bevy's space: what a borrowing driver found.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: Transform,
    pub fov: f32,
}

/// The rig's place, orientation and field of view (degrees), as a conversation keeps them.
type RigPose = ([f32; 4], paragon_core::math::Quat, f32);

/// A pose kept for a conversation: saved as the dialogue mode begins (`GameModeDialog::BeginConversation` 0x006913E0
/// copies the rig's position +0x70, orientation +0x90 and field of view +0xA0 to the mode's +0x180, +0x190 and +0x1A0,
/// at the conversation's first line, `BeginOnce` 0x007EED30) and handed back when the conversation is gone (`Leave`
/// 0x006910D0, inside its +0x2BE test, which `BeginConversation` sets).
pub struct KeptPose<P>(Option<P>);

impl<P> Default for KeptPose<P> {
    fn default() -> Self {
        Self(None)
    }
}

impl<P> KeptPose<P> {
    /// One frame: `begun` is the conversation's dialogue mode begun, `playing` the conversation still there, `camera`
    /// the pose as it is now (the last frame's, before this frame's camera work). The answer is the pose to put back.
    pub fn step(&mut self, begun: bool, playing: bool, camera: Option<P>) -> Option<P> {
        if playing {
            if begun && self.0.is_none() {
                self.0 = camera;
            }
            None
        } else {
            self.0.take()
        }
    }
}

/// Keeps the rig's pose for a conversation and puts it back as the conversation ends ([`KeptPose`]). It runs before the
/// frame's camera work: the pose kept is the one the conversation found, and the pose put back shows only where nothing
/// places the rig after it (a mode that follows which is not explore: a screen, a movie, a cutscene with no camera).
pub(super) fn keep_conversation_pose(
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut game: ResMut<GameCamera>,
    mut kept: Local<KeptPose<RigPose>>,
) {
    let shown = game
        .is_on()
        .then_some((game.rig.place, game.rig.orientation, game.rig.fov));
    if let Some((place, orientation, fov)) = kept.step(dialogue.begun(), dialogue.is_playing(), shown) {
        game.rig.place = place;
        game.rig.orientation = orientation;
        game.rig.fov = fov;
        game.written = true;
    }
}

/// The driver for this frame, from the game's camera and the screens (see the module for the order).
pub(super) fn resolve_driver(
    game: Res<GameCamera>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    #[cfg(feature = "gui")] tree: Option<Res<crate::ui::gui::SharedTree>>,
    mut driver: ResMut<CameraDriver>,
) {
    #[cfg(feature = "gui")]
    let (creation, picker) = tree.map_or((false, false), |tree| {
        let tree = tree.lock();
        (tree.front_end == 1, tree.picker.is_some())
    });
    #[cfg(not(feature = "gui"))]
    let (creation, picker) = (false, false);
    let cut = cutscenes.playing.as_ref().is_some_and(|p| p.camera.is_some());
    let line = cutscenes.playing.is_none() && dialogue.speaker().is_some() && !dialogue.mode.plays_cut();
    let wanted = if creation {
        CameraDriver::Creation
    } else if picker {
        CameraDriver::Picker
    } else if cut {
        CameraDriver::Cut
    } else if line {
        CameraDriver::Line
    } else if game.is_on() {
        CameraDriver::Explore
    } else {
        CameraDriver::Free
    };
    if *driver != wanted {
        *driver = wanted;
    }
}

/// A driver that takes the scene's camera from the free one keeps the pose it found, and the free one has it back as
/// it returns. Once a frame, as the driver is resolved and before any pose of the frame is applied: the pose kept is
/// the free camera's own.
pub(super) fn keep_free_pose(
    driver: Res<CameraDriver>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<crate::render::render_path::PathCamera>>,
    mut before: Local<(CameraDriver, Option<Pose>)>,
) {
    let (was, saved) = &mut *before;
    if *was == *driver {
        return;
    }
    if driver.borrows() && !was.borrows() {
        *saved = cameras.iter().next().and_then(|(at, projection)| match projection {
            Projection::Perspective(p) => Some(Pose { at: *at, fov: p.fov }),
            _ => None,
        });
    } else if !driver.borrows()
        && let Some(found) = saved.take()
        && *driver == CameraDriver::Free
    {
        for (mut at, mut projection) in &mut cameras {
            *at = found.at;
            if let Projection::Perspective(p) = projection.as_mut() {
                p.fov = found.fov;
            }
        }
    }
    *was = *driver;
}

/// Gives the rig's pose to the scene's camera, where a mode wrote one since the last time it was given
/// (`CClientExoApp::FrameUpdate` 0x005D7560, after `GameModeController::Update`: `SetPositionOrientation` and
/// `SetFieldOfView` on the scene's camera, 0x005D76ED on). It keeps nothing between runs, so it runs wherever a mode's
/// camera work ends: after the rig's update in the mode's update, and again after the modes that place the rig once
/// the frame's clips are posed ([`crate::camera::CameraSystems`]).
///
/// The scene's camera is a root entity (`app::viewer::spawn_camera`), so its place in the world is its `Transform`:
/// the `GlobalTransform` is written with it, and what projects through the camera later in the frame (the floaties,
/// the map's cone) reads this frame's pose, as the exe's `UpdateGUI` (0x005D5460) reads the camera `FrameUpdate` has
/// just placed. Left to Bevy's own update, after the frame's `Update`: the camera's projection matrix, so a field of
/// view changed this frame projects for those readers from the next.
pub(super) fn apply_pose(
    driver: Res<CameraDriver>,
    mut game: ResMut<GameCamera>,
    mut cameras: Query<
        (&mut Transform, &mut GlobalTransform, &mut Projection),
        With<crate::render::render_path::PathCamera>,
    >,
) {
    let written = game.written;
    if written {
        game.written = false;
    }
    if *driver == CameraDriver::Free || !written {
        return;
    }
    let rig = &game.rig;
    let [x, y, z, _] = rig.place;
    // The view looks along its y axis with its z axis up (`Quaternion::GetYAxis` 0x004CBD30 is the camera's forward in
    // `TacticalStep` 0x00771060 and `ApplyPullInHit` 0x006C32C0): the rig's orientation turned by the shake as
    // `FrameUpdate` (0x005D7560) composes it after the mode's update, whichever mode holds the camera (core's
    // `view_orientation`).
    let view = rig.view_orientation();
    let shown = Transform::from_translation(crate::coords::to_bevy(Vec3::new(x, y, z))).looking_to(
        crate::coords::to_bevy(view.y_axis().glam()),
        crate::coords::to_bevy(view.z_axis().glam()),
    );
    // The field of view is the rig's degrees as radians (`FrameUpdate` 0x005D76EF: times 0.01745328).
    let fov = rig.fov.to_radians();
    for (mut at, mut global, mut projection) in &mut cameras {
        *at = shown;
        *global = GlobalTransform::from(shown);
        if let Projection::Perspective(p) = projection.as_mut()
            && (p.fov - fov).abs() > 1e-6
        {
            p.fov = fov;
        }
    }
}

/// Part of `GameModeCutscene::MarkFinished` (0x00691F40): the rig's pose set again at once, as core's mark told it
/// (`CameraRig::hold_pose`), before the rig's frame.
pub(super) fn hold_finished_cut(
    mut marked: MessageReader<paragon_core::game_modes::game_mode_controller::CutsceneMarkedFinished>,
    mut game: ResMut<GameCamera>,
) {
    if marked.read().count() > 0 {
        game.rig.hold_pose();
    }
}

#[cfg(test)]
pub(crate) fn register_driver(app: &mut App) {
    app.add_systems(PostUpdate, resolve_driver.before(crate::camera::CameraSystems::Write));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// The driver, the game's camera and a scene camera at (1, 2, 3) with a field of view of 1 radian, with the free
    /// camera's pose kept and `apply_pose`.
    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<CameraDriver>()
            .init_resource::<GameCamera>()
            .add_systems(Update, (keep_free_pose, apply_pose).chain());
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            Transform::from_xyz(1.0, 2.0, 3.0),
            Projection::Perspective(PerspectiveProjection { fov: 1.0, ..default() }),
        ));
        app
    }

    fn camera(app: &mut App) -> (Transform, f32) {
        let mut q = app
            .world_mut()
            .query_filtered::<(&Transform, &Projection), With<crate::render::render_path::PathCamera>>();
        let (at, projection) = q.single(app.world()).unwrap();
        let Projection::Perspective(p) = projection else {
            panic!()
        };
        (*at, p.fov)
    }

    /// Fixture: a mode places the rig at the game's `place`, looking at the game's origin, `fov` degrees.
    fn show(app: &mut App, place: Vec3, fov: f32) {
        app.world_mut()
            .resource_mut::<GameCamera>()
            .show_looking(place.core(), (-place).core(), fov);
    }

    #[test]
    fn the_free_camera_is_left_alone_and_a_borrowed_pose_is_given_back() {
        let mut app = app();
        let there = Vec3::new(9.0, 9.0, 9.0);
        // Free: the rig's pose is not the camera's.
        show(&mut app, there, 30.0);
        app.update();
        assert_eq!(camera(&mut app).0.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(camera(&mut app).1, 1.0);
        // A cut takes it, and the free camera has it back as the cut ends.
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Cut;
        show(&mut app, there, 30.0);
        app.update();
        assert_eq!(camera(&mut app).0.translation, crate::coords::to_bevy(there));
        assert!((camera(&mut app).1 - 30f32.to_radians()).abs() < 1e-6);
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Free;
        app.update();
        assert_eq!(camera(&mut app).0.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(camera(&mut app).1, 1.0);
    }

    #[test]
    fn line_driver_restores_free_camera() {
        for through_cut in [false, true] {
            check_line_driver(through_cut);
        }
    }

    fn check_line_driver(through_cut: bool) {
        let mut app = app();
        app.world_mut().resource_mut::<GameCamera>().set_on(false);
        let mut query = app.world_mut().query::<(&mut Transform, &mut Projection)>();
        let (mut at, mut lens) = query.single_mut(app.world_mut()).unwrap();
        at.rotation = Quat::from_rotation_y(0.4);
        let Projection::Perspective(p) = &mut *lens else {
            panic!()
        };
        p.fov = 60f32.to_radians();
        app.update();
        let original = camera(&mut app);
        if through_cut {
            app.insert_resource(CameraDriver::Cut);
            show(&mut app, Vec3::splat(7.0), 35.0);
            app.update();
        }
        app.insert_resource(CameraDriver::Line);
        show(&mut app, Vec3::splat(9.0), 22.5);
        app.update();
        assert_eq!(camera(&mut app).1, 22.5f32.to_radians());
        app.insert_resource(CameraDriver::Free);
        app.update();
        assert_eq!(camera(&mut app), original);
    }

    /// The pose saved as the mode begins comes back once, as the conversation is gone (Leave 0x006910D0 with +0x2BE set
    /// by BeginConversation 0x006913E0), not while it plays and not for one that never began (a bark).
    #[test]
    fn a_conversations_camera_is_put_back_when_it_ends() {
        let mut kept = KeptPose::default();
        assert_eq!(
            kept.step(false, true, Some(1)),
            None,
            "no line shown yet: nothing saved"
        );
        assert_eq!(kept.step(true, true, Some(1)), None, "saved at the first line");
        assert_eq!(
            kept.step(true, true, Some(7)),
            None,
            "the line's camera is not kept over it"
        );
        assert_eq!(kept.step(true, false, Some(8)), Some(1));
        assert_eq!(kept.step(true, false, Some(8)), None, "once");
        let mut bark = KeptPose::default();
        assert_eq!(bark.step(false, true, Some(1)), None);
        assert_eq!(bark.step(false, false, Some(2)), None);
    }

    /// The pose is the frame's: where no mode's camera work wrote the rig, the camera stays as it was.
    #[test]
    fn with_no_pose_written_the_camera_stays() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Picker;
        show(&mut app, Vec3::new(4.0, 4.0, 4.0), 45.0);
        app.update();
        let shown = camera(&mut app);
        assert_eq!(shown.0.translation, crate::coords::to_bevy(Vec3::new(4.0, 4.0, 4.0)));
        app.world_mut().resource_mut::<GameCamera>().rig.place = [0.0; 4];
        app.update();
        assert_eq!(camera(&mut app), shown);
    }

    /// The scene camera as the rig at (4, -4, 4) looking at the origin leaves it, the driver the explore controller,
    /// with the shake given.
    fn shaken(shake: paragon_core::camera::CameraShake) -> Transform {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Explore;
        show(&mut app, Vec3::new(4.0, -4.0, 4.0), 60.0);
        app.world_mut().resource_mut::<GameCamera>().rig.shake = shake;
        app.update();
        camera(&mut app).0
    }

    /// `FrameUpdate` (0x005D7560) turns the rig's orientation by the shake's offset, 50 degrees a unit (0x00B00610),
    /// about the camera's up for x and its right for y: a running shake moves the view, none leaves it.
    #[test]
    fn a_shake_turns_the_view_by_its_offset_about_the_cameras_own_axes() {
        let base = shaken(Default::default());
        // The rig looks from its place at the origin, with the world's up.
        assert!((*base.forward() - (-base.translation).normalize()).length() < 1e-5);
        assert!(base.up().y > 0.0 && base.right().y.abs() < 1e-5);
        let mut shake = paragon_core::camera::CameraShake::default();
        // Frequency 0: sin(0) = 0 for x, cos(0) = 1 for y, amplitude 0.1: the first update's offset is (0, 0.1).
        assert!(shake.start([0.0, 0.0], [0.5, 0.1], 1.0));
        shake.update(0.01);
        assert_eq!(shake.offset(), Vec3::new(0.0, 0.1, 0.0).core());
        let shown = shaken(shake);
        // Pitch only: the angle between the two views is 0.1 x 50 = 5 degrees, about the camera's own right.
        assert!((shown.rotation.angle_between(base.rotation) - 5f32.to_radians()).abs() < 1e-4);
        let (axis, _) = (base.rotation.inverse() * shown.rotation).to_axis_angle();
        assert!((axis - Vec3::X).length() < 1e-4, "{axis:?}");
        // Looking up for a positive pitch: the forward moves toward the camera's up.
        assert!(shown.forward().dot(*base.up()) > base.forward().dot(*base.up()));
    }

    /// `FrameUpdate` (0x005D7642 to 0x005D7669): the offset's x is the yaw, 50 degrees a unit (0x00B00610), about the
    /// camera's own up, the place untouched.
    #[test]
    fn a_shakes_x_offset_yaws_the_view_about_the_cameras_up() {
        let base = shaken(Default::default());
        let mut shake = paragon_core::camera::CameraShake::default();
        // No y amplitude; the x offset is sin(frequency x progress) x amplitude x (1 - progress), nonzero from the
        // second step.
        assert!(shake.start([1.0, 0.0], [0.2, 0.0], 1.0));
        shake.update(0.1);
        shake.update(0.1);
        let paragon_core::math::Vec3 { x, y, .. } = shake.offset();
        assert!(x > 0.0 && y == 0.0, "{x} {y}");
        let shown = shaken(shake);
        assert_eq!(shown.translation, base.translation);
        let (axis, angle) = (base.rotation.inverse() * shown.rotation).to_axis_angle();
        assert!(
            (angle - (x * paragon_core::camera::SHAKE_DEGREES).to_radians()).abs() < 1e-4,
            "{angle}"
        );
        assert!((axis - Vec3::Y).length() < 1e-3, "{axis:?}");
    }

    /// `FrameUpdate` (0x005D76ED, 0x005D76EF to 0x005D770E): the scene camera gets the rig's place and its field of
    /// view, the rig's degrees (+0xA0) as radians: the close view's 60 degrees is 60 x 0.01745328 on the camera.
    #[test]
    fn the_camera_takes_the_rigs_place_and_its_field_of_view_in_radians() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Explore;
        show(&mut app, Vec3::new(7.0, 8.0, 9.0), paragon_core::camera::FOV_CLOSE);
        app.update();
        let (shown, fov) = camera(&mut app);
        assert_eq!(shown.translation, crate::coords::to_bevy(Vec3::new(7.0, 8.0, 9.0)));
        assert!((fov - 60.0 * 0.01745328).abs() < 1e-5, "{fov}");
    }

    /// When the rig's pose is given to the scene's camera, the camera's place in the world shall be that pose at once,
    /// before the frame's transforms are propagated, so that what projects through the camera later in the same
    /// frame's update reads this frame's pose. [CClientExoApp::FrameUpdate 0x005D7560: SetPositionOrientation at
    /// 0x005D76ED, before UpdateGUI 0x005D5460 of the same frame]
    #[test]
    fn the_cameras_world_place_is_the_rigs_pose_before_the_transforms_are_propagated() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Explore;
        let place = Vec3::new(7.0, 8.0, 9.0);
        show(&mut app, place, 60.0);
        // No transform propagation is in this app: only `apply_pose` can have moved the camera's world place.
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<(&Transform, &GlobalTransform), With<crate::render::render_path::PathCamera>>();
        let (at, global) = q.single(app.world()).unwrap();
        assert_eq!(global.translation(), crate::coords::to_bevy(place));
        assert_eq!(*global, GlobalTransform::from(*at));
    }

    /// When a mode writes the rig after the mode's update has given the camera its pose (a mode that places the rig
    /// once the frame's clips are posed), the second giving shall put that pose on the camera in the same frame, and
    /// a giving with nothing written since the last shall leave the camera as it is.
    #[test]
    fn a_pose_written_after_the_first_giving_is_given_by_the_second_in_the_same_frame() {
        let mut app = App::new();
        app.init_resource::<CameraDriver>()
            .init_resource::<GameCamera>()
            .add_systems(Update, (keep_free_pose, apply_pose).chain())
            .add_systems(
                PostUpdate,
                (
                    |mut game: ResMut<GameCamera>, mut wrote: Local<bool>| {
                        if !std::mem::replace(&mut *wrote, true) {
                            game.show_looking(Vec3::new(5.0, 6.0, 7.0).core(), Vec3::NEG_Z.core(), 30.0);
                        }
                    },
                    apply_pose,
                )
                    .chain(),
            );
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Cut;
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            Transform::from_xyz(1.0, 2.0, 3.0),
            Projection::Perspective(PerspectiveProjection { fov: 1.0, ..default() }),
        ));
        show(&mut app, Vec3::new(4.0, 4.0, 4.0), 45.0);
        app.update();
        let late = crate::coords::to_bevy(Vec3::new(5.0, 6.0, 7.0));
        assert_eq!(camera(&mut app).0.translation, late);
        assert!((camera(&mut app).1 - 30f32.to_radians()).abs() < 1e-6);
        // Nothing written in the next frame: neither giving moves the camera.
        app.world_mut().resource_mut::<GameCamera>().rig.place = [0.0; 4];
        app.update();
        assert_eq!(camera(&mut app).0.translation, late);
        // The free camera has its own pose back once, however many times the pose is given.
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Free;
        app.update();
        assert_eq!(camera(&mut app).0.translation, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(camera(&mut app).1, 1.0);
    }

    /// `FrameUpdate` reads the rig (0x005D75C1 on) after `GameModeController::Update` (0x005D75BA) in the same call:
    /// what the mode's camera work leaves on the rig is on the camera that frame, not the next.
    #[test]
    fn the_camera_shows_what_the_modes_update_left_the_same_frame() {
        let mut app = App::new();
        app.init_resource::<CameraDriver>()
            .init_resource::<GameCamera>()
            .configure_sets(
                PostUpdate,
                (crate::camera::CameraSystems::Write, crate::camera::CameraSystems::Apply).chain(),
            )
            .add_systems(PostUpdate, apply_pose.in_set(crate::camera::CameraSystems::Apply))
            .add_systems(
                PostUpdate,
                (|mut game: ResMut<GameCamera>| {
                    game.show_looking(Vec3::new(5.0, 6.0, 7.0).core(), Vec3::NEG_Z.core(), 60.0);
                })
                .in_set(crate::camera::CameraSystems::Write),
            );
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Explore;
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            Transform::default(),
            Projection::Perspective(PerspectiveProjection::default()),
        ));
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&Transform, With<crate::render::render_path::PathCamera>>();
        assert_eq!(
            q.single(app.world()).unwrap().translation,
            crate::coords::to_bevy(Vec3::new(5.0, 6.0, 7.0))
        );
    }

    /// `GameModeCutscene::MarkFinished` (0x00691F40): a field-of-view blend the cut left running is dropped at the
    /// mark core tells (`SetFOV` 0x00691FD2 with 0 seconds), the field of view where it had come to.
    #[test]
    fn a_cut_marked_finished_holds_the_rigs_field_of_view() {
        use paragon_core::game_modes::game_mode_controller::CutsceneMarkedFinished;
        let mut app = App::new();
        app.init_resource::<GameCamera>()
            .add_message::<CutsceneMarkedFinished>()
            .add_systems(Update, hold_finished_cut);
        let rig = &mut app.world_mut().resource_mut::<GameCamera>().into_inner().rig;
        rig.set_fov(60.0, 0.0, 0);
        rig.set_fov(30.0, 1.0, 0);
        rig.update_blends(0.5);
        let midway = rig.fov;
        app.world_mut().write_message(CutsceneMarkedFinished);
        app.update();
        let rig = &mut app.world_mut().resource_mut::<GameCamera>().into_inner().rig;
        rig.update_blends(0.5);
        assert_eq!(rig.fov, midway);
    }
}
