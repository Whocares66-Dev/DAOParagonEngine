mod figure_tests {
    use super::super::rig::sample;
    use super::super::*;
    use crate::creature::figure::fixture::{change_shape, dangling, draw};
    use crate::scripting::rules;

    #[test]
    fn the_client_pass_hears_and_drains_look_at_writes() {
        use paragon_core::animation::look_at::Mode;
        use paragon_core::world::objects::scene::Scene;
        use paragon_core::world::state::object::ObjectType;

        let mut app = App::new();
        let mut script = paragon_core::world::World::default();
        let shown = script.add(ObjectType::Creature, "shown", "", script.module(), Default::default());
        let hidden = script.add(ObjectType::Creature, "hidden", "", script.module(), Default::default());
        script.model_state_mut(hidden).unwrap().scene = Scene::gone();
        for id in [shown, hidden] {
            script.look_at(id).unwrap().disable();
        }
        rules::rules_into(app.world_mut(), script);
        app.init_resource::<Time>().add_plugins(LookAtPlugin);

        let figures = [shown, hidden].map(|id| {
            let world = app.world_mut();
            let owner = crate::scripting::objects::spawn_drawing(world, id, Transform::IDENTITY);
            draw(world, owner, false).figure
        });
        app.world_mut().run_schedule(crate::scripting::world_pass::ClientPass);

        let [shown_look, hidden_look] = figures.map(|figure| app.world().get::<LookAt>(figure).unwrap().look.mode());
        assert_ne!(shown_look, Mode::Automatic);
        // Disable (0x006C9E60) changes the state immediately. The hidden creature has
        // no turn step to finish returning to neutral, but still hears the next Enable.
        assert_eq!(hidden_look, Mode::Returning);
        rules::rules_mut(app.world_mut()).look_at(hidden).unwrap().enable();
        app.world_mut().run_schedule(crate::scripting::world_pass::ClientPass);
        assert_eq!(
            app.world().get::<LookAt>(figures[1]).unwrap().look.mode(),
            Mode::Automatic
        );
        for id in [shown, hidden] {
            assert!(rules::rules(app.world()).look_at_written(id).is_none());
        }
    }

    /// The look-at turns the bones of the figure it is a component of, through shape changes: the new figure's turns
    /// its own, and no list on the creature is left holding the old.
    #[test]
    fn a_look_at_runs_through_shape_changes() {
        let mut app = App::new();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app.init_resource::<Time>().add_systems(Update, look_at);
        let creature = app.world_mut().spawn(Transform::IDENTITY).id();
        let mut drawn = draw(app.world_mut(), creature, false);
        for frame in 0..8 {
            if frame == 3 || frame == 5 {
                drawn = change_shape(app.world_mut(), creature, frame == 5);
            }
            app.world_mut()
                .resource_mut::<Time>()
                .advance_by(std::time::Duration::from_millis(16));
            app.update();
            let head = app.world().get::<Transform>(drawn.bones[0]).unwrap().rotation;
            assert!(head != Quat::IDENTITY, "frame {frame}: the head is turned by the clip");
        }
        assert!(dangling(app.world_mut()).is_empty());
    }

    #[test]
    fn sample_holds_ends_and_interpolates_interior_keys() {
        assert_eq!(sample(&[], 0.5), Quat::IDENTITY);
        let a = Quat::IDENTITY;
        let b = Quat::from_rotation_z(0.4);
        let c = Quat::from_rotation_z(1.0);
        let keys = [(0.5, a), (1.5, b), (2.5, c)];
        assert_eq!(sample(&keys, 0.0), a);
        assert_eq!(sample(&keys, 0.5), a);
        assert_eq!(sample(&keys, 3.0), c);
        assert!(sample(&keys, 1.0).abs_diff_eq(a.slerp(b, 0.5), 1e-5));
        assert!(sample(&keys, 2.0).abs_diff_eq(b.slerp(c, 0.5), 1e-5));
    }

    #[test]
    fn sample_vec3_holds_ends_and_interpolates_interior_keys() {
        use super::super::rig::sample_vec3;
        assert_eq!(sample_vec3(&[], 0.5), Vec3::ZERO);
        let a = Vec3::new(0.0, 0.0, 0.0);
        let b = Vec3::new(0.2, 0.4, 0.0);
        let c = Vec3::new(0.6, 0.0, 0.2);
        let keys = [(0.5, a), (1.5, b), (2.5, c)];
        assert_eq!(sample_vec3(&keys, 0.0), a);
        assert_eq!(sample_vec3(&keys, 3.0), c);
        assert!(sample_vec3(&keys, 1.0).abs_diff_eq(Vec3::new(0.1, 0.2, 0.0), 1e-5));
        assert!(sample_vec3(&keys, 2.0).abs_diff_eq(Vec3::new(0.4, 0.2, 0.1), 1e-5));
    }

    /// Multiple look-at parts keying the same bone compose cleanly in one pass (`delta_body * delta_head * base`)
    /// without clobbering, and additive translation channels (e.g. High Dragon neck translations) apply and peel
    /// cleanly across repeated frames without drifting.
    #[test]
    fn shared_bone_composes_across_parts_and_applies_additive_translation_without_drift() {
        let mut app = App::new();
        app.add_systems(Update, look_at);
        let base_rot = Quat::from_rotation_x(0.15);
        let base_pos = Vec3::new(1.0, 2.0, 3.0);
        let bone = app
            .world_mut()
            .spawn((
                Name::new("neck04"),
                Transform::from_translation(base_pos).with_rotation(base_rot),
            ))
            .id();
        let head_rot = Quat::from_rotation_z(0.2);
        let body_rot = Quat::from_rotation_z(0.3);
        let head_trans = Vec3::new(0.05, -0.02, 0.01);
        let body_trans = Vec3::new(0.02, 0.04, 0.03);
        let rot_track = |q: Quat| {
            let keys: Box<[(f32, Quat)]> = vec![(0.0, q), (1.0, q)].into_boxed_slice();
            [vec![(0, keys.clone())], vec![(0, keys.clone())], vec![(0, keys)]]
        };
        let trans_track = |v: Vec3| {
            let keys: Box<[(f32, Vec3)]> = vec![(0.0, v), (1.0, v)].into_boxed_slice();
            [vec![(0, keys.clone())], vec![(0, keys.clone())], vec![(0, keys)]]
        };
        let look = LookAt::with_test_channels(
            vec![bone],
            (Default::default(), Default::default()),
            (rot_track(head_rot), trans_track(head_trans)),
            (rot_track(body_rot), trans_track(body_trans)),
        );
        app.world_mut().spawn(look);

        let expected_rot = body_rot * head_rot * base_rot;
        let expected_pos = base_pos + head_trans + body_trans;
        // Run several consecutive frames without resetting the bone transform to verify peel-off never drifts or
        // clobbers one part's delta with the other's.
        for frame in 0..4 {
            app.update();
            let t = app.world().get::<Transform>(bone).unwrap();
            assert!(
                t.rotation.abs_diff_eq(expected_rot, 1e-4) || t.rotation.abs_diff_eq(-expected_rot, 1e-4),
                "frame {frame}: rotation {:?} != expected {:?}",
                t.rotation,
                expected_rot
            );
            assert!(
                t.translation.abs_diff_eq(expected_pos, 1e-5),
                "frame {frame}: translation {:?} != expected {:?}",
                t.translation,
                expected_pos
            );
        }
    }
}

mod core_quat_tests {
    use crate::vector::{ToCore, ToGlam};
    use bevy::prelude::*;
    use paragon_core::math::Quat as Core;

    fn lcg(seed: &mut u32) -> f32 {
        *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (*seed >> 8) as f32 / (1u32 << 24) as f32 * 2.0 - 1.0
    }

    fn unit(seed: &mut u32) -> Quat {
        Quat::from_xyzw(lcg(seed), lcg(seed), lcg(seed), lcg(seed) + 0.01).normalize()
    }

    fn core(q: Quat) -> Core {
        q.core()
    }

    fn near(a: Core, b: Quat) -> bool {
        // The same rotation either sign.
        let d = a.x * b.x + a.y * b.y + a.z * b.z + a.w * b.w;
        (d.abs() - 1.0).abs() < 1e-5
    }

    /// The core's quaternion (paragon_core::math::Quat), which the look-at's and the tilt's rules run on, is the exe's
    /// (`Quaternion::Multiply` 0x004CB640, `RotateVector` 0x004CB6D0, `Slerp` 0x004CBC10), and turns as glam's does
    /// within a tolerance: the product, a vector turned and slerp. The exe's slerp differs by design in the last digits
    /// (its own fast sine and arctangent, and a straight-line case it does not normalise), so it is held to the same
    /// rotation, not the same bits. Its yaw and pitch (`Quaternion::Yaw` 0x004EE310, `Pitch` 0x004EE370, degrees) are
    /// glam's ZXY angles.
    #[test]
    fn the_cores_quaternion_turns_as_glams() {
        let mut seed = 12345;
        for _ in 0..500 {
            let (a, b) = (unit(&mut seed), unit(&mut seed));
            assert!(near(core(a) * core(b), a * b));
            let v = Vec3::new(lcg(&mut seed), lcg(&mut seed), lcg(&mut seed));
            let turned = core(a).rotate(v.core());
            assert!(turned.glam().distance(a * v) < 1e-5);
            let s = lcg(&mut seed).abs();
            let slerped = core(a).slerp(core(b), s);
            assert!(near(slerped, a.slerp(b, s)), "slerp");
            let (yaw, pitch, _) = a.to_euler(EulerRot::ZXY);
            let radians = paragon_core::math::angle::degrees_to_radians;
            let (cy, cp) = (radians(core(a).yaw()), radians(core(a).pitch()));
            assert!((cy - yaw).abs() < 1e-4 && (cp - pitch).abs() < 1e-4, "yaw and pitch");
            let (y, p) = (lcg(&mut seed) * 1.5, lcg(&mut seed) * 1.5);
            assert!(near(
                Core::from_yaw_pitch(y, p),
                Quat::from_euler(EulerRot::ZXY, y, p, 0.0)
            ));
        }
    }
}
