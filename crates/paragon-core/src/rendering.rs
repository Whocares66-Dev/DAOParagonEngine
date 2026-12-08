//! What the renderer is told: emitters, lights, shadows, the frame's effects, materials, scene objects.
//!
//! Pure rendering rules live in `paragon-rendering`; this module re-exports them and provides the thin `World` /
//! `Data` / `Options` / `animation` adapters that bridge into `paragon-core`.

pub mod lod_band;
pub mod model_lod_level;

pub use paragon_rendering::{
    atmosphere, display_gamma, frame_effects, frame_target, geodesic, light_camera, lights, material_instance,
    model_node, remote_material, scene_camera, scene_object, shadow_maps, shadow_partition, splat_object_vertex_pool,
    texture_manager, tree_lod, vignette, weapon_trail,
};

pub mod emitter {
    pub use paragon_rendering::emitter::*;

    /// `CCVisualEffect::GetRowPriority` (0x007E9CA0): vfx_base's Priority of the row with this ID, read by the table's
    /// int getter by row ID and column hash.
    pub fn get_row_priority(data: &dyn crate::world::game::Data, row: u32) -> i32 {
        data.m2da_int_hashed(VISUAL_EFFECTS, PRIORITY_HASH as i32, row as i32)
            .unwrap_or(0)
    }
}

pub mod visual_effect {
    pub mod clip;
    pub use paragon_rendering::visual_effect::{ending, phases, placement};
}

impl paragon_rendering::shadow_maps::ShadowOptions for crate::gui::panels::options::Options {
    fn option_number(&self, key: &str) -> f32 {
        self.number(key)
    }
}

impl crate::world::World {
    /// The frame effects ([`frame_effects::FrameEffects`]), a resource of the rules' world: every effect alive, each
    /// area's list and the current one.
    pub fn frame_effects(&self) -> &frame_effects::FrameEffects {
        self.ecs().resource::<frame_effects::FrameEffects>()
    }

    /// [`Self::frame_effects`], to change it.
    pub fn frame_effects_mut(&mut self) -> &mut frame_effects::FrameEffects {
        self.ecs_mut()
            .resource_mut::<frame_effects::FrameEffects>()
            .into_inner()
    }
}

#[cfg(test)]
mod core_rendering_tests {
    use super::emitter::{PRIORITY_HASH, VISUAL_EFFECTS, get_row_priority};
    use super::frame_effects::FrameEffects;
    use super::frame_effects::effect_file::{EffectFiles, FloatResource, Program};
    use super::frame_target::SharedTargets;
    use super::shadow_maps::{CREATED_REACHES, ShadowMaps};
    use crate::gui::panels::options::Options;
    use std::sync::Arc;

    #[test]
    fn get_row_priority_0x007e9ca0_reads_vfx_bases_priority_by_row_id() {
        const T: i32 = VISUAL_EFFECTS;
        const P: u32 = PRIORITY_HASH;

        assert_eq!((VISUAL_EFFECTS, PRIORITY_HASH), (8, 0x76E5_BBCB));
        let cases: &[(&[(i32, u32, i32, i32)], u32, i32)] = &[
            (&[(T, P, 5, 30), (T, P, 6, -4), (T, P, 7, 0)], 5, 30),
            (&[(T, P, 5, 30), (T, P, 6, -4), (T, P, 7, 0)], 6, -4),
            (&[(T, P, 5, 30), (T, P, 6, -4), (T, P, 7, 0)], 7, 0),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 100, 11),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 200, 22),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 0, 0),
            (&[(T, P, 100, 11), (T, P, 200, 22)], 1, 0),
            (&[(T, P, 5, 30)], 9, 0),
            (&[(T, P, 5, 30)], u32::MAX, 0),
            (&[(T, 0x1234, 5, 30)], 5, 0),
            (&[(9, P, 5, 30)], 5, 0),
            (&[], 5, 0),
        ];
        for &(cells, row, want) in cases {
            let table = cells.iter().fold(
                crate::test_support::TableRows::default(),
                |t, &(table, column, row, value)| t.int_hashed(table, column as i32, row, value),
            );
            assert_eq!(get_row_priority(&table, row), want, "{cells:?}, row {row}");
        }
    }

    #[test]
    fn start_renderer_0x00529c70_makes_the_maps_from_the_options_low_end_mode_leaves() {
        let make = |shadows: &str, detail: &str| {
            Options::from_texts(
                Some(&format!(
                    "[VideoOptions]\nEnableShadows={shadows}\nGraphicsDetailLevel={detail}\n"
                )),
                None,
            )
        };
        let mut low = make("1", "3");
        low.set_low_end_hardware_mode(true);
        let maps = ShadowMaps::at_start(&low);
        assert_eq!(maps.detail(), 0);
        assert!(!maps.enabled());
        assert_eq!(maps.reaches(), CREATED_REACHES);
        for level in ["1", "2", "3"] {
            let mut capable = make("1", level);
            capable.set_low_end_hardware_mode(false);
            let maps = ShadowMaps::at_start(&capable);
            assert_eq!(maps.detail().to_string(), level);
            assert!(maps.enabled());
            assert_eq!(maps.reaches(), CREATED_REACHES, "level {level}: Create's reaches");
        }
    }

    #[test]
    fn the_fit_is_made_only_for_a_visual_effect_not_held() {
        let visual = crate::game::effects::EffectData {
            kind: crate::game::effects::TYPE_VISUAL_EFFECT,
            ..crate::game::effects::EffectData::default()
        };
        assert!(!visual.keeps_its_duration());
        let mut held = visual;
        held.engine.set(crate::game::effects::HELD_MARK, 1);
        assert!(held.keeps_its_duration());
        let other = crate::game::effects::EffectData {
            kind: crate::game::effects::TYPE_VISUAL_EFFECT + 1,
            ..crate::game::effects::EffectData::default()
        };
        assert!(other.keeps_its_duration());
    }

    #[test]
    fn a_save_keeps_nothing() {
        struct Files;
        impl EffectFiles for Files {
            fn load_effect_file(&mut self, name: &str, _: &mut SharedTargets) -> Option<Arc<Program>> {
                Some(Arc::new(Program {
                    id: name.to_owned(),
                    available: true,
                    floats: vec![FloatResource {
                        name: "Glow".to_owned(),
                        value: 1.0,
                    }],
                    ..Program::default()
                }))
            }
        }
        let mut files = Files;
        let mut world = crate::world::World::default();
        let mut effects = FrameEffects::default();
        effects.load_named_by_material("da_distortion", &mut files);
        effects.create_screen_fade(&mut files);
        effects.make_dialogue_dof(&[("BlurAmount".to_owned(), 2.0)], &mut files);
        *world.frame_effects_mut() = effects;
        let high = vec![("Glow".to_owned(), 3.0)];
        world
            .frame_effects_mut()
            .load_area("area", [("da_bloom", high.as_slice())], None, &mut files);
        world.frame_effects_mut().select_for_focus("area");
        world.frame_effects_mut().set_scene_active("area");
        world.frame_effects_mut().set_effect_resource("da_bloom", "Glow", 8.0);
        world.unload_module(crate::world::World::default());
        let e = world.frame_effects_mut();
        assert!(!e.has_area("area") && e.current_area().is_none());
        assert!(
            e.blur().is_some() && e.dialogue_dof().is_some(),
            "the application's effects stay"
        );
        e.load_area("area", [("da_bloom", high.as_slice())], None, &mut files);
        e.select_for_focus("area");
        e.set_scene_active("area");
        assert_eq!(e.area_effect("area", "da_bloom").unwrap().float("Glow"), Some(3.0));
    }

    #[test]
    fn the_pillarbox() {
        use crate::app::pillarbox::Pillarbox;
        let mut p = Pillarbox::default();
        p.step(true, (2560, 1080));
        let camera = p.camera.as_ref().expect("boxed");
        assert_eq!((camera.x, camera.width, camera.height), (320, 1920, 1080));
        assert_eq!(p.interface((2560, 1080)), (320, (1920, 1080)));
        p.step(false, (2560, 1080));
        assert!(p.camera.is_none());
        assert_eq!(p.interface((2560, 1080)), (0, (2560, 1080)));
        p.step(true, (1920, 1080));
        assert!(p.camera.is_none(), "16:9 is never boxed");
    }
}
