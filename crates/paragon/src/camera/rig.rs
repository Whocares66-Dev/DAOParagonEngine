//! Who drives the game's camera, resolved once a frame, and the one place the camera's transform and field of view are
//! written.
//!
//! The camera of the area (`PathCamera`) is shown from one of six rigs ([`CameraRig`]); the rig is resolved by
//! [`resolve_rig`] from the screens and the scene, in the order below, and each rig's system writes a pose
//! ([`CameraPose`]) only when it is the active rig. [`apply_pose`] then gives the pose to the camera's `Transform` and
//! `Projection`, before the transforms are propagated. Nothing else writes the camera while a rig other than
//! [`CameraRig::Free`] holds it: the free camera is Bevy's `FreeCamera`, the level viewer's, and the one-off placings of
//! the remote control and of an area entered (world/transition.rs) are for it alone.
//!
//! The order of the rigs, the first that holds:
//! 1. `Creation`: character creation's screen is open (ui/stage.rs).
//! 2. `Picker`: the party picker is up (ui/picker_stage.rs).
//! 3. `Cut`: a cutscene plays with a camera of its own (conversation/cutscene.rs).
//! 4. `Line`: a conversation's line with no cut is shot from the speaker's eyes (conversation/line_camera.rs).
//! 5. `Explore`: the game's explore camera is on (explore.rs), which always works out its pose, so a rig whose shot is not
//!    ready (a picker before its figures are made, a line whose speaker is not drawn) shows it.
//! 6. `Free`.
//!
//! A cut's camera and the picker's are given back when they end, as the game gives back the camera and the field of view
//! it found (`GameModeCutscene::Leave` 0x00692450, DAOLib dev/CAMERA.md): the pose they found is kept as they take it and
//! put back when the rig that follows is the free camera (the explore camera's own pose is worked out again each frame).

use super::GameCamera;
use bevy::prelude::*;

/// The rig that holds the camera this frame.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CameraRig {
    /// Bevy's `FreeCamera`, the level viewer's.
    #[default]
    Free,
    /// The game's explore camera, about the controlled creature (explore.rs).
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

impl CameraRig {
    /// A rig that takes the camera from the explore one and gives it back, which the pose found is kept for.
    fn borrows(self) -> bool {
        matches!(self, Self::Cut | Self::Picker)
    }
}

/// A camera's place and field of view (vertical, radians), in Bevy's space.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub at: Transform,
    pub fov: f32,
}

/// The pose of the frame: the explore camera's, always worked out, and the active rig's over it.
#[derive(Resource, Default)]
pub struct CameraPose {
    explore: Option<Pose>,
    over: Option<Pose>,
}

impl CameraPose {
    /// The explore camera's pose (explore.rs `place`).
    pub fn set_explore(&mut self, at: Transform, fov: f32) {
        self.explore = Some(Pose { at, fov });
    }

    /// The pose of the rig that holds the camera, which the explore camera's is under. Written only by the active rig's
    /// system (`CameraRig` is the test).
    pub fn set(&mut self, at: Transform, fov: f32) {
        self.over = Some(Pose { at, fov });
    }

    /// The pose put back at a conversation's end (`GameModeDialog::Leave` 0x006910D0: `CameraRig::SetPosition`, `SetOrientation`
    /// and `SetFOV` with the values `BeginConversation` 0x006913E0 saved). The explore controller then runs after it in the
    /// same frame and places the rig again, so the put-back shows only where nothing else gave the frame a pose: when the mode
    /// that follows is not explore (a screen, a movie, a cutscene with no camera of its own).
    fn restore(&mut self, at: Transform, fov: f32) {
        if self.explore.is_none() && self.over.is_none() {
            self.over = Some(Pose { at, fov });
        }
    }

    /// What the camera shows this frame.
    fn shown(&self) -> Option<Pose> {
        self.over.or(self.explore)
    }
}

/// The camera's pose kept for a conversation: saved as the dialogue mode begins (`GameModeDialog::BeginConversation` 0x006913E0
/// copies the rig's position +0x70, orientation +0x90 and field of view +0xA0 to the mode's +0x180, +0x190 and +0x1A0, at the
/// conversation's first line, `BeginOnce` 0x007EED30) and handed back when the conversation is gone (`Leave` 0x006910D0,
/// inside its +0x2BE test, which `BeginConversation` sets).
#[derive(Default)]
pub struct KeptPose(Option<Pose>);

impl KeptPose {
    /// One frame: `begun` is the conversation's dialogue mode begun, `playing` the conversation still there, `camera` what the
    /// camera shows now (the last frame's, before this frame's rigs are applied). The answer is the pose to put back.
    pub fn step(&mut self, begun: bool, playing: bool, camera: Option<Pose>) -> Option<Pose> {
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

/// Keeps the camera's pose for a conversation and puts it back as the conversation ends ([`KeptPose`]).
pub(super) fn keep_conversation_pose(
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    mut pose: ResMut<CameraPose>,
    cameras: Query<(&Transform, &Projection), With<crate::render::render_path::PathCamera>>,
    mut kept: Local<KeptPose>,
) {
    let camera = cameras.iter().next().and_then(|(at, projection)| match projection {
        Projection::Perspective(p) => Some(Pose { at: *at, fov: p.fov }),
        _ => None,
    });
    if let Some(back) = kept.step(dialogue.begun(), dialogue.is_playing(), camera) {
        pose.restore(back.at, back.fov);
    }
}

/// The rig for this frame, from the game's camera and the screens (see the module for the order).
pub(super) fn resolve_rig(
    game: Res<GameCamera>,
    dialogue: Res<crate::conversation::dialogue::Dialogue>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    world: Res<crate::scripting::ScriptWorld>,
    #[cfg(feature = "gui")] tree: Option<Res<crate::ui::gui::SharedTree>>,
    mut rig: ResMut<CameraRig>,
) {
    #[cfg(feature = "gui")]
    let (creation, picker) = tree.map_or((false, false), |tree| {
        let tree = tree.0.lock().unwrap();
        (tree.front_end == 1, tree.picker.is_some())
    });
    #[cfg(not(feature = "gui"))]
    let (creation, picker) = (false, false);
    let cut = cutscenes.playing.as_ref().is_some_and(|p| p.camera.is_some());
    let line = cutscenes.playing.is_none() && dialogue.speaker(&world).is_some();
    let wanted = if creation {
        CameraRig::Creation
    } else if picker {
        CameraRig::Picker
    } else if cut {
        CameraRig::Cut
    } else if line {
        CameraRig::Line
    } else if game.is_on() {
        CameraRig::Explore
    } else {
        CameraRig::Free
    };
    if *rig != wanted {
        *rig = wanted;
    }
}

/// Gives the frame's pose to the camera, and clears it. A rig that took the camera from the free one gives it back as the
/// free one returns.
pub(super) fn apply_pose(
    rig: Res<CameraRig>,
    shake: Res<crate::camera::CameraShake>,
    mut pose: ResMut<CameraPose>,
    mut cameras: Query<(&mut Transform, &mut Projection), With<crate::render::render_path::PathCamera>>,
    mut before: Local<(CameraRig, Option<Pose>)>,
) {
    let shown = std::mem::take(&mut *pose).shown();
    let (was, saved) = &mut *before;
    if *was != *rig {
        if rig.borrows() && !was.borrows() {
            *saved = cameras.iter().next().and_then(|(at, projection)| match projection {
                Projection::Perspective(p) => Some(Pose { at: *at, fov: p.fov }),
                _ => None,
            });
        } else if !rig.borrows() {
            let found = saved.take();
            if *rig == CameraRig::Free {
                for (mut at, mut projection) in &mut cameras {
                    if let Some(found) = found {
                        *at = found.at;
                        if let Projection::Perspective(p) = projection.as_mut() {
                            p.fov = found.fov;
                        }
                    }
                }
            }
        }
        *was = *rig;
    }
    if *rig == CameraRig::Free {
        return;
    }
    let Some(shown) = shown else { return };
    // The shake turns the view as `FrameUpdate` (0x005D7560) composes it after the mode's update, whichever rig holds the camera:
    // orientation x FromYawPitchRoll(k x x, k x y, 0), a yaw about the camera's own up and a pitch about its right (Bevy's local Y
    // and X, the game's local Z and X of the rig's frame, a proper rotation).
    // The turn is the exe's degrees; Bevy's rotation takes radians, by `FromYawPitchRoll`'s own factor (0x004EE200).
    let (yaw, pitch) = shake.view_turn();
    let radians = paragon_core::math::angle::degrees_to_radians;
    let turned = Quat::from_rotation_y(radians(yaw)) * Quat::from_rotation_x(radians(pitch));
    for (mut at, mut projection) in &mut cameras {
        *at = shown.at;
        at.rotation *= turned;
        if let Projection::Perspective(p) = projection.as_mut()
            && (p.fov - shown.fov).abs() > 1e-6
        {
            p.fov = shown.fov;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<CameraRig>()
            .init_resource::<CameraPose>()
            .init_resource::<crate::camera::CameraShake>()
            .add_systems(Update, apply_pose);
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            Transform::from_xyz(1.0, 2.0, 3.0),
            Projection::Perspective(PerspectiveProjection { fov: 1.0, ..default() }),
        ));
        app
    }

    fn camera(app: &mut App) -> (Vec3, f32) {
        let mut q = app
            .world_mut()
            .query_filtered::<(&Transform, &Projection), With<crate::render::render_path::PathCamera>>();
        let (at, projection) = q.single(app.world()).unwrap();
        let Projection::Perspective(p) = projection else {
            panic!()
        };
        (at.translation, p.fov)
    }

    #[test]
    fn the_free_camera_is_left_alone_and_a_borrowed_pose_is_given_back() {
        let mut app = app();
        let there = Transform::from_xyz(9.0, 9.0, 9.0);
        // Free: a pose is dropped.
        app.world_mut().resource_mut::<CameraPose>().set(there, 0.5);
        app.update();
        assert_eq!(camera(&mut app), (Vec3::new(1.0, 2.0, 3.0), 1.0));
        // A cut takes it, and the free camera has it back as the cut ends.
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Cut;
        app.world_mut().resource_mut::<CameraPose>().set(there, 0.5);
        app.update();
        assert_eq!(camera(&mut app), (Vec3::new(9.0, 9.0, 9.0), 0.5));
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Free;
        app.update();
        assert_eq!(camera(&mut app), (Vec3::new(1.0, 2.0, 3.0), 1.0));
    }

    fn pose(x: f32) -> Pose {
        Pose {
            at: Transform::from_xyz(x, 0.0, 0.0),
            fov: 1.0,
        }
    }

    /// The camera saved as the mode begins comes back once, as the conversation is gone (Leave 0x006910D0 with +0x2BE set by
    /// BeginConversation 0x006913E0), not while it plays and not for one that never began (a bark).
    #[test]
    fn a_conversations_camera_is_put_back_when_it_ends() {
        let mut kept = KeptPose::default();
        assert_eq!(
            kept.step(false, true, Some(pose(1.0))),
            None,
            "no line shown yet: nothing saved"
        );
        assert_eq!(kept.step(true, true, Some(pose(1.0))), None, "saved at the first line");
        assert_eq!(
            kept.step(true, true, Some(pose(7.0))),
            None,
            "the line's camera is not kept over it"
        );
        assert_eq!(kept.step(true, false, Some(pose(8.0))), Some(pose(1.0)));
        assert_eq!(kept.step(true, false, Some(pose(8.0))), None, "once");
        let mut bark = KeptPose::default();
        assert_eq!(bark.step(false, true, Some(pose(1.0))), None);
        assert_eq!(bark.step(false, false, Some(pose(2.0))), None);
    }

    /// Where the explore controller places the rig after the leave, its pose shows; where it does not, the put-back does.
    #[test]
    fn the_put_back_shows_only_where_nothing_else_places_the_camera() {
        let mut p = CameraPose::default();
        p.restore(pose(1.0).at, 1.0);
        assert_eq!(p.shown(), Some(pose(1.0)));
        let mut p = CameraPose::default();
        p.set_explore(pose(2.0).at, 1.0);
        p.restore(pose(1.0).at, 1.0);
        assert_eq!(p.shown(), Some(pose(2.0)));
        let mut p = CameraPose::default();
        p.set(pose(3.0).at, 1.0);
        p.restore(pose(1.0).at, 1.0);
        assert_eq!(p.shown(), Some(pose(3.0)));
    }

    #[test]
    fn a_rig_without_its_shot_shows_the_explore_camera() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Picker;
        app.world_mut()
            .resource_mut::<CameraPose>()
            .set_explore(Transform::from_xyz(4.0, 4.0, 4.0), 0.8);
        app.update();
        assert_eq!(camera(&mut app), (Vec3::new(4.0, 4.0, 4.0), 0.8));
        // The pose is the frame's: with none worked out, the camera stays.
        app.update();
        assert_eq!(camera(&mut app), (Vec3::new(4.0, 4.0, 4.0), 0.8));
    }
}

#[cfg(test)]
mod shake_tests {
    use super::*;
    use crate::vector::ToCore;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<CameraRig>()
            .init_resource::<CameraPose>()
            .init_resource::<crate::camera::CameraShake>()
            .add_systems(Update, apply_pose);
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            Transform::default(),
            Projection::Perspective(PerspectiveProjection::default()),
        ));
        app
    }

    /// `FrameUpdate` (0x005D7560) turns the rig's orientation by the shake's offset, 50 degrees a unit (0x00B00610), about the
    /// camera's up for x and its right for y: a running shake moves the view, a finished one leaves it.
    #[test]
    fn a_shake_turns_the_view_by_its_offset_about_the_cameras_own_axes() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Explore;
        let base = Transform::from_xyz(4.0, 4.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y);
        let mut shake = paragon_core::camera::CameraShake::default();
        // Frequency 0: sin(0) = 0 for x, cos(0) = 1 for y, amplitude 0.1: the first update's offset is (0, 0.1).
        assert!(shake.start([0.0, 0.0], [0.5, 0.1], 1.0));
        shake.update(0.01);
        assert_eq!(shake.offset(), Vec3::new(0.0, 0.1, 0.0).core());
        **app.world_mut().resource_mut::<crate::camera::CameraShake>() = shake;
        app.world_mut().resource_mut::<CameraPose>().set_explore(base, 1.0);
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&Transform, With<crate::render::render_path::PathCamera>>();
        let shown = *q.single(app.world()).unwrap();
        let turned = shown.rotation * base.rotation.inverse();
        // Pitch only: the angle between the two views is 0.1 x 50 = 5 degrees, about the camera's own right.
        assert!(
            (shown.rotation.angle_between(base.rotation) - 5f32.to_radians()).abs() < 1e-4,
            "{turned:?}"
        );
        let (axis, _) = (base.rotation.inverse() * shown.rotation).to_axis_angle();
        assert!((axis - Vec3::X).length() < 1e-4, "{axis:?}");
        // Looking up for a positive pitch: the forward moves toward the camera's up.
        assert!(shown.forward().dot(*base.up()) > base.forward().dot(*base.up()));
        // No shake, no turn.
        **app.world_mut().resource_mut::<crate::camera::CameraShake>() = Default::default();
        app.world_mut().resource_mut::<CameraPose>().set_explore(base, 1.0);
        app.update();
        let shown = *q.single(app.world()).unwrap();
        assert_eq!(shown.rotation, base.rotation);
    }

    /// `FrameUpdate` (0x005D7642 to 0x005D7669): the offset's x is the yaw, 50 degrees a unit (0x00B00610), about the camera's
    /// own up, the place untouched.
    #[test]
    fn a_shakes_x_offset_yaws_the_view_about_the_cameras_up() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Explore;
        let base = Transform::from_xyz(4.0, 4.0, 4.0).looking_at(Vec3::ZERO, Vec3::Y);
        let mut shake = paragon_core::camera::CameraShake::default();
        // No y amplitude; the x offset is sin(frequency x progress) x amplitude x (1 - progress), nonzero from the second step.
        assert!(shake.start([1.0, 0.0], [0.2, 0.0], 1.0));
        shake.update(0.1);
        shake.update(0.1);
        let paragon_core::math::Vec3 { x, y, .. } = shake.offset();
        assert!(x > 0.0 && y == 0.0, "{x} {y}");
        **app.world_mut().resource_mut::<crate::camera::CameraShake>() = shake;
        app.world_mut().resource_mut::<CameraPose>().set_explore(base, 1.0);
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&Transform, With<crate::render::render_path::PathCamera>>();
        let shown = *q.single(app.world()).unwrap();
        assert_eq!(shown.translation, base.translation);
        let (axis, angle) = (base.rotation.inverse() * shown.rotation).to_axis_angle();
        assert!(
            (angle - (x * paragon_core::camera::SHAKE_DEGREES).to_radians()).abs() < 1e-4,
            "{angle}"
        );
        assert!((axis - Vec3::Y).length() < 1e-3, "{axis:?}");
    }

    /// `FrameUpdate` (0x005D76ED, 0x005D76EF to 0x005D770E): the scene camera gets the rig's place and its field of view, the
    /// rig's degrees (+0xA0) as radians: the close view's 60 degrees is 60 x 0.01745328 on the camera.
    #[test]
    fn the_camera_takes_the_rigs_place_and_its_field_of_view_in_radians() {
        let mut app = app();
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Explore;
        let at = Transform::from_xyz(7.0, 8.0, 9.0);
        let fov = paragon_core::camera::FOV_CLOSE.to_radians();
        app.world_mut().resource_mut::<CameraPose>().set_explore(at, fov);
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<(&Transform, &Projection), With<crate::render::render_path::PathCamera>>();
        let (shown, projection) = q.single(app.world()).unwrap();
        assert_eq!(shown.translation, at.translation);
        let Projection::Perspective(p) = projection else {
            panic!()
        };
        assert!((p.fov - 60.0 * 0.01745328).abs() < 1e-5, "{}", p.fov);
    }

    /// `FrameUpdate` reads the rig (0x005D75C1 on) after `GameModeController::Update` (0x005D75BA) in the same call: what the
    /// mode's update leaves on the rig is on the camera that frame, not the next.
    #[test]
    fn the_camera_shows_what_the_modes_update_left_the_same_frame() {
        let mut app = App::new();
        app.init_resource::<CameraRig>()
            .init_resource::<CameraPose>()
            .init_resource::<crate::camera::CameraShake>()
            .configure_sets(PostUpdate, crate::camera::CameraSystems::Apply)
            .add_systems(PostUpdate, apply_pose.in_set(crate::camera::CameraSystems::Apply))
            .add_systems(
                Update,
                (|mut pose: ResMut<CameraPose>| pose.set_explore(Transform::from_xyz(5.0, 6.0, 7.0), 1.0))
                    .in_set(crate::frame::ModeUpdateSet),
            );
        *app.world_mut().resource_mut::<CameraRig>() = CameraRig::Explore;
        app.world_mut().spawn((
            crate::render::render_path::PathCamera,
            Transform::default(),
            Projection::Perspective(PerspectiveProjection::default()),
        ));
        app.update();
        let mut q = app
            .world_mut()
            .query_filtered::<&Transform, With<crate::render::render_path::PathCamera>>();
        assert_eq!(q.single(app.world()).unwrap().translation, Vec3::new(5.0, 6.0, 7.0));
    }
}
