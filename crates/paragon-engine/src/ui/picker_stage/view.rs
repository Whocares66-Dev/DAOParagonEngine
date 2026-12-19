//! The picker camera and the figures that look toward it.

use super::{OFFSET, PickerClone, PickerStage};
use crate::ui::gui::SharedTree;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

/// The clones' look-at, toward the stage's camera: `GameModePartyPicker::CreateStageClone` (0x007662A0) enables each
/// clone's and puts the mode's look target in its slot 2 (core's `stage_clone_look_slots`), the object the mode's
/// update keeps at its rig's place (0x0076CC08), and each entry's update runs it (`PartyPickerEntry::Update`
/// 0x00765880, `UpdateLookAt`) on the mode's clock, the real one. The clone's eyes are its model's hooks as last drawn.
///
/// In the mode's update (`GameModePartyPicker::Update` 0x0076C720, the frame's `ModeUpdateSet`): after the world pass
/// and before the interface's update (`UpdateGUI`), so its draws of the world's streams (the look-at's own 0x00C35780
/// and the shared 0x00C31994, `LookAt::Update` 0x006CAD80) come where the exe's do. Its parts' pose is drawn on the
/// bones after the animation ([`pose_looks`]).
pub(super) fn look(
    time: Res<Time<Real>>,
    stage: Res<PickerStage>,
    tree: Res<SharedTree>,
    game: Res<crate::camera::GameCamera>,
    mut random: ResMut<paragon_core::random::Randoms>,
    clones: Query<(), With<PickerClone>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    children: Query<&Children>,
    hooks: Query<(&crate::creature::model_parts::CrustHook, &GlobalTransform)>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
    places: Query<&Transform, Without<crate::creature::lookat::LookAt>>,
    mut pose: Local<Option<paragon_core::animation::look_at::ModelPose>>,
) {
    if !stage.placed {
        return;
    }
    let target = {
        let t = tree.lock();
        // The entries' update and the look target's move are the update's run (0x0076CB70, 0x0076CC08; core's `runs`).
        if !t.picker_phase.runs() {
            return;
        }
        if t.picker.is_none() {
            return;
        }
        let [x, y, z, _] = game.rig.place;
        Vec3::new(x, y, z)
    };
    let Ok(root) = roots.single() else { return };
    let to_level = root.affine().inverse();
    let slots = paragon_core::gui::panels::party::stage_clone_look_slots(Some(target.core()));
    let dt = time.delta_secs();
    let random: &mut paragon_core::random::Randoms = &mut random;
    for (of, mut look) in &mut figures {
        if !clones.contains(of.0) {
            continue;
        }
        let Ok(at) = places.get(of.0).copied() else { continue };
        let pose = pose.get_or_insert_with(|| paragon_core::animation::look_at::ModelPose {
            hooks: Vec::new(),
            turn: at.rotation.core(),
        });
        pose.turn = at.rotation.core();
        pose.hooks.clear();
        pose.hooks.extend(
            children
                .iter_descendants(of.0)
                .filter_map(|part| hooks.get(part).ok())
                .map(|(hook, global)| {
                    let (_, turn, _) = (to_level * global.affine()).to_scale_rotation_translation();
                    let place = to_level.transform_point3(global.translation());
                    (i32::from(hook.0), place.core(), turn.core())
                }),
        );
        look.update_by_owner(&at, Some(pose), slots, dt, random);
    }
}

/// The clones' look-at parts drawn on their bones over the pose the animation wrote, in the frames [`look`] updated
/// them.
pub(super) fn pose_looks(
    clones: Query<(), With<PickerClone>>,
    mut figures: Query<(&crate::creature::figure::FigureOf, &mut crate::creature::lookat::LookAt)>,
    mut bones: Query<&mut Transform, Without<crate::creature::lookat::LookAt>>,
) {
    for (of, mut look) in &mut figures {
        if clones.contains(of.0) {
            look.write_by_owner(&mut bones);
        }
    }
}

/// The camera over the stage while the picker is up, on the game's one rig (the mode's +0x58 is the game-mode
/// controller's; the scene's camera gives back what it found at the leave, camera/rig.rs): placed on the stage at once,
/// once per opening, the movie's pans made on it (core's `StagePan`), and the rig updated by the open picker's update
/// alone (`GameModePartyPicker::Update` 0x0076C720 replaces `GameMode::Update` and calls `UpdateCamera` in its running
/// phase, at 0x0076CBF7; explore.rs leaves the mode's rig to it).
pub(super) fn camera(
    time: Res<Time<Real>>,
    mut stage: ResMut<PickerStage>,
    tree: Res<SharedTree>,
    window: Query<&Window, With<PrimaryWindow>>,
    driver: Res<crate::camera::CameraDriver>,
    mut game: ResMut<crate::camera::GameCamera>,
) {
    if *driver != crate::camera::CameraDriver::Picker {
        if let Some((place, orientation, fov)) = stage.saved_camera.take() {
            game.rig.clear_behaviours();
            game.rig.place = place;
            game.rig.orientation = orientation;
            game.rig.fov = fov;
            game.wrote_pose();
        }
        return;
    }
    let Some((p, f)) = stage.hero.filter(|_| stage.made) else {
        return;
    };
    let mut t = tree.lock();
    let runs = t.picker_phase.runs();
    let Some(picker) = t.picker.as_mut() else {
        return;
    };
    let rig = &mut game.rig;
    if !stage.placed {
        stage.placed = true;
        stage.saved_camera.get_or_insert((rig.place, rig.orientation, rig.fov));
        // `SetStageCamera` (0x007672C0, core's `set_stage_camera`) on the hero's clone where the stage stands: the
        // view's aspect is the window's. Its `ClearBehaviours` drops a pan asked for before the stage stood.
        picker.pans.clear();
        let aspect = window.single().ok().map(|w| w.width() / w.height().max(1.0));
        paragon_core::gui::panels::party::set_stage_camera(rig, ((p + OFFSET).core(), f.core()), aspect);
    }
    // The movie's PanCameraLeft and PanCameraRight (core's `handle_message_pan_camera_left_message` 0x00765990 and its
    // right twin 0x007659E0), in the order they came.
    for pan in picker.pans.drain(..) {
        pan.apply(rig);
    }
    // `CameraRig::Update`: a pan under way, run by the open picker's update alone (slot +0x58 at 0x0076CBF7). The
    // stage's clear left no collision and no orbit, so the rig's blends are its whole update.
    if runs {
        rig.update_blends(time.delta_secs());
    }
    game.wrote_pose();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::{CameraDriver, GameCamera};
    use paragon_core::gui::panels::party::PickerView;
    use paragon_core::math::Quat as CoreQuat;

    #[test]
    fn camera_saves_and_restores_rig_pose_and_fov_on_leave() {
        let mut app = App::new();
        app.init_resource::<Time<Real>>();
        let tree = SharedTree::default();
        tree.lock().picker = Some(PickerView::default());
        app.insert_resource(tree);
        app.insert_resource(PickerStage {
            made: true,
            hero: Some((Vec3::new(1.0, 2.0, 3.0), Vec3::Y)),
            ..Default::default()
        });
        let saved_place = [10.0, 20.0, 5.0, 1.0];
        let saved_orientation = CoreQuat::from_xyzw(0.0, 0.0, 0.5, 0.866_025_4);
        let saved_fov = 60.0;
        let mut game = GameCamera::default();
        game.rig.place = saved_place;
        game.rig.orientation = saved_orientation;
        game.rig.fov = saved_fov;
        app.insert_resource(game);
        app.insert_resource(CameraDriver::Picker);
        app.add_systems(Update, camera);

        app.update();
        let after_enter = app.world().resource::<GameCamera>();
        assert_ne!(after_enter.rig.place, saved_place);
        assert_eq!(after_enter.rig.fov, 30.0);
        assert!(app.world().resource::<PickerStage>().saved_camera.is_some());

        // Leaving Party Picker restores the exact saved rig pose and FOV.
        *app.world_mut().resource_mut::<CameraDriver>() = CameraDriver::Explore;
        app.update();
        let after_leave = app.world().resource::<GameCamera>();
        assert_eq!(after_leave.rig.place, saved_place);
        assert_eq!(after_leave.rig.orientation, saved_orientation);
        assert_eq!(after_leave.rig.fov, saved_fov);
        assert!(app.world().resource::<PickerStage>().saved_camera.is_none());
    }
}
