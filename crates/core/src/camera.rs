//! Camera controller, rig, shake, look latch, and near-fade rules.
//!
//! Pure camera rules live in `paragon-camera`; this module re-exports them and provides the thin `World` /
//! `EffectData` adapters that bridge into `paragon-core`.

pub mod near_fade;

pub use paragon_camera::*;

/// `CCObject::ApplyCameraShake` (0x00695FE0): read floats 0..3 from an [`EffectData`](crate::game::effects::EffectData)'s
/// script arrays and start a camera shake lasting `effect.duration_ms / 1000.0` seconds.
pub fn apply_camera_shake(shake: &mut CameraShake, effect: &crate::game::effects::EffectData) -> bool {
    shake.apply_camera_shake_params(effect.duration_ms, effect.script.floats())
}

#[cfg(test)]
mod core_camera_tests {
    use super::*;
    use crate::math::{Quat, Vec3};
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    fn shake_effect(ms: i32, floats: &[f32]) -> crate::game::effects::EffectData {
        use crate::game::data_arrays::{DataArrays, Lists};
        crate::game::effects::EffectData {
            duration_ms: ms,
            script: DataArrays::from(Lists {
                floats: floats.to_vec(),
                ..Lists::default()
            }),
            ..Default::default()
        }
    }

    fn allowed_in_explore_and_combat_alone(message: &str) -> bool {
        use crate::input::modes::{InputModes, Slot};
        use crate::input::tables::Group;
        let allowed = |group: Group| {
            let mut modes = InputModes::default();
            modes.activate(Slot::GameMode, group);
            modes.allows_text(message)
        };
        [Group::GameModeExplore, Group::GameModeCombat].into_iter().all(allowed)
            && ![Group::GameModeDialog, Group::GameModeGUI, Group::GameModeCutscene]
                .into_iter()
                .any(allowed)
    }

    #[test]
    fn handle_message_camera_zoom_in_message_0x0070bd70_is_explore_and_combats_alone() {
        assert!(allowed_in_explore_and_combat_alone("CameraZoomInMessage"));
    }

    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_is_explore_and_combats_alone() {
        assert!(allowed_in_explore_and_combat_alone("CameraZoomOutMessage"));
    }

    #[test]
    fn handle_message_camera_zoom_out_message_0x0070bd90_numbered_input_is_0x17() {
        assert_eq!(crate::input::tables::NumberedInput::ControlCameraZoomIn as u8, 0x17);
    }

    #[test]
    fn apply_camera_shake_0x00695fe0_reads_the_effects_own_floats() {
        let mut e = shake_effect(1000, &[1.0, 2.0, 3.0, 4.0]);
        e.engine.set_floats(vec![9.0, 9.0, 9.0, 9.0]);
        let mut applied = CameraShake::default();
        let mut expected = CameraShake::default();
        assert!(apply_camera_shake(&mut applied, &e));
        assert!(expected.start([1.0, 2.0], [3.0, 4.0], 1.0));
        assert_eq!(applied, expected);
    }

    #[test]
    fn is_hostile_target_in_centre_0x00770a10_only_hostile_creatures_count() {
        let mut world = World::default();
        let mut add = |kind, group: i32| {
            let o = world.add(kind, "o", "o", world.module(), Vec3::ZERO);
            world.standing_mut(o).unwrap().allegiance.group = group;
            o
        };
        let leader = add(ObjectType::Creature, 0);
        let foe = add(ObjectType::Creature, 1);
        let friend = add(ObjectType::Creature, 0);
        let crate_ = add(ObjectType::Placeable, 1);
        assert!(crate::game::combat::hostile_to(&world, leader, foe));
        assert!(!crate::game::combat::hostile_to(&world, leader, friend));
        assert!(!crate::game::combat::hostile_to(&world, leader, crate_));
    }

    #[test]
    fn camera_rig_update_look_at_0x006c3010_aims_at_an_object_of_the_world() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Creature,
            "target",
            "target",
            world.module(),
            Vec3::new(-10.0, 0.0, 0.0),
        );
        let mut rig = CameraRig::default();
        rig.start_look_at(id, [0.0; 4], None);
        let find = |oid: u32| {
            world
                .place(oid)
                .map(|p| [p.position.x, p.position.y, p.position.z, 0.0])
        };
        rig.update_around(
            0.01,
            &Around {
                scene: None,
                find: &find,
            },
        );
        let want = Quat::from_yaw_pitch_roll(90.0, 0.0, 0.0);
        let dot = rig.orientation.x * want.x
            + rig.orientation.y * want.y
            + rig.orientation.z * want.z
            + rig.orientation.w * want.w;
        assert!(dot.abs() > 0.9999, "{:?} vs {want:?}", rig.orientation);
    }
}
