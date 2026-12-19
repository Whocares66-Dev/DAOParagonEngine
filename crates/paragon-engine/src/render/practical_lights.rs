//! Active practical point lights extracted from [`LevelLights`] for screen-space contact shadows
//! (`gtao.rs`) and dynamic practical point-light shadow casting (`shadow.rs`).

use crate::render::frame_space::srgb_to_linear_rgb;
use crate::vector::ToGlam;
use crate::world::level::LevelRoot;
use crate::world::level::lights::LevelLights;
use bevy::prelude::*;
use bevy::render::{Extract, ExtractSchedule, RenderApp};
use paragon_core::rendering::lights::manager::ListKind;

/// Minimum linear RGB luminance for a practical light to participate in contact shadows.
const MIN_LIGHT_LUMA: f32 = 0.08;
/// Minimum physical light reach (metres).
pub(crate) const MIN_LIGHT_REACH: f32 = 0.4;
/// Maximum physical light reach (metres); excludes huge room-wide ambient fill lights.
pub(crate) const MAX_LIGHT_REACH: f32 = 28.0;
/// Squared world distance threshold (5 cm) below which a `FigureDynamic` light is treated as
/// the dual-domain twin of an already-collected `LevelDynamic` VFX light.
const DUAL_DOMAIN_DEDUP_DIST_SQ: f32 = 0.05 * 0.05;

/// A candidate world-space practical point light extracted from [`LevelLights`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PracticalLight {
    /// Position in Bevy world space (metres).
    pub(crate) position: Vec3,
    /// Authored reach radius (metres).
    pub(crate) reach: f32,
    /// Linear HDR RGB radiance (clamped non-negative).
    pub(crate) color: Vec3,
}

#[derive(Resource, Default)]
pub(crate) struct ExtractedPracticalLights {
    pub(crate) lights: Vec<PracticalLight>,
}

pub(crate) fn luminance(rgb: Vec3) -> f32 {
    rgb.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// Decodes a practical light's chromaticity into linear HDR and soft-compresses its total
/// authored intensity (`peak * gain`) so high-intensity DAO lights stay bounded.
pub(crate) fn practical_light_color(base: Vec3, gain: f32) -> Option<Vec3> {
    if gain <= 0.0 {
        return None;
    }
    let clamped = base.max(Vec3::ZERO);
    let peak = clamped.max_element();
    if peak <= 0.0 {
        return None;
    }
    let chromaticity = clamped / peak;
    let total_gain = peak * gain;
    let compressed_gain = total_gain / (1.0 + total_gain * 0.65);
    Some(srgb_to_linear_rgb(chromaticity) * compressed_gain)
}

fn extract_node_light(
    node: &paragon_core::rendering::lights::node::SceneLight,
    root: &GlobalTransform,
) -> Option<PracticalLight> {
    if !node.shown {
        return None;
    }
    let point = node.point()?;
    if !(MIN_LIGHT_REACH..=MAX_LIGHT_REACH).contains(&point.radius) {
        return None;
    }
    let base = Vec4::from_array(node.colour()).truncate();
    let gain = point.flicker * point.intensity;
    let color = practical_light_color(base, gain)?;
    if luminance(color) < MIN_LIGHT_LUMA {
        return None;
    }
    Some(PracticalLight {
        position: root.transform_point(node.place.glam()),
        reach: point.radius,
        color,
    })
}

/// Collects active practical lights: flickering static flame lamps (`LevelStatic`) and dynamic VFX
/// lights (`LevelDynamic`, plus deduplicated standalone `FigureDynamic`). Excludes steady baked
/// room fills, probes, and ambient lights.
pub(crate) fn collect_practical_lights(
    manager: &paragon_core::rendering::lights::manager::LightManager,
    root: &GlobalTransform,
    out: &mut Vec<PracticalLight>,
) {
    for &id in manager.list(ListKind::LevelStatic) {
        if manager.is_flickering(id)
            && let Some(light) = manager.light(id).and_then(|node| extract_node_light(node, root))
        {
            out.push(light);
        }
    }
    let level_dyn_start = out.len();
    for &id in manager.list(ListKind::LevelDynamic) {
        if let Some(light) = manager.light(id).and_then(|node| extract_node_light(node, root)) {
            out.push(light);
        }
    }
    let level_dyn_end = out.len();
    for &id in manager.list(ListKind::FigureDynamic) {
        let Some(light) = manager.light(id).and_then(|node| extract_node_light(node, root)) else {
            continue;
        };
        if out[level_dyn_start..level_dyn_end]
            .iter()
            .any(|existing| existing.position.distance_squared(light.position) < DUAL_DOMAIN_DEDUP_DIST_SQ)
        {
            continue;
        }
        out.push(light);
    }
}

fn extract_practical_lights(
    enhancements: Extract<Option<Res<crate::render::enhancements::GraphicsEnhancements>>>,
    lights: Extract<Option<Res<LevelLights>>>,
    roots: Extract<Query<&GlobalTransform, With<LevelRoot>>>,
    mut out: ResMut<ExtractedPracticalLights>,
) {
    out.lights.clear();
    if enhancements
        .as_deref()
        .is_some_and(|e| e.ao == crate::render::enhancements::AoMode::Off)
    {
        return;
    }
    let (Some(lights), Ok(root)) = (lights.as_ref(), roots.single()) else {
        return;
    };
    collect_practical_lights(&lights.scene.manager, root, &mut out.lights);
}

/// Registers render-world extraction of active practical lights for GTAO contact shadows.
pub(crate) fn register(app: &mut App) {
    let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
        return;
    };
    render_app
        .init_resource::<ExtractedPracticalLights>()
        .add_systems(ExtractSchedule, extract_practical_lights);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practical_light_color_compresses_baked_intensity_and_preserves_chromaticity() {
        assert_eq!(practical_light_color(Vec3::new(-1.0, -0.5, 0.0), 1.0), None);
        assert_eq!(practical_light_color(Vec3::new(2.0, 1.0, 0.5), 0.0), None);
        assert_eq!(practical_light_color(Vec3::new(2.0, 1.0, 0.5), -0.5), None);

        let sword = practical_light_color(Vec3::new(1.6, 0.6, 0.2), 1.0).unwrap();
        let campfire = practical_light_color(Vec3::new(2.4, 0.9, 0.3), 1.0).unwrap();
        let bright_fire = practical_light_color(Vec3::new(3.2, 1.2, 0.4), 1.0).unwrap();
        let extreme = practical_light_color(Vec3::new(19.8, 7.425, 2.475), 1.0).unwrap();

        let expected_chroma = srgb_to_linear_rgb(Vec3::new(1.0, 0.375, 0.125));
        for c in [sword, campfire, bright_fire, extreme] {
            assert!((c.y / c.x - expected_chroma.y).abs() < 1e-5);
            assert!((c.z / c.x - expected_chroma.z).abs() < 1e-5);
            assert!(luminance(c) >= MIN_LIGHT_LUMA);
        }
        assert!(sword.x < campfire.x && campfire.x < bright_fire.x && bright_fire.x < extreme.x);
        assert!(extreme.x < 1.0 / 0.65);
    }

    #[test]
    fn collect_practical_lights_deduplicates_dual_domain_vfx_and_keeps_figure_only_vfx() {
        use paragon_core::rendering::lights::manager::{Flicker, LightManager, NewLight};
        use paragon_core::rendering::lights::node::{Domain, LightKind, PointLight, SceneLight};

        let point = |at: [f32; 3], domain: Domain, is_static: bool, variation: f32| NewLight {
            light: SceneLight::new(
                LightKind::Point(PointLight::new([2.4, 0.9, 0.3, 1.0], 8.0, is_static, 0)),
                paragon_core::math::Vec3::new(at[0], at[1], at[2]),
                domain,
                None,
            ),
            flicker: Flicker {
                variation,
                period: 0.1,
                period_delta: 0.0,
            },
        };

        let mut manager = LightManager::new(3);
        manager.add_model([
            point([0.0, 0.0, 0.0], Domain::Level, true, 0.25),
            point([1.0, 0.0, 0.0], Domain::Level, true, 0.0),
            point([0.0, 0.0, 0.0], Domain::Figures, true, 0.25),
            point([3.0, 0.0, 0.0], Domain::Level, false, 0.0),
            point([3.01, 0.0, 0.0], Domain::Figures, false, 0.0),
            point([6.0, 0.0, 0.0], Domain::Figures, false, 0.0),
        ]);

        let mut collected = Vec::new();
        collect_practical_lights(&manager, &GlobalTransform::IDENTITY, &mut collected);
        assert_eq!(collected.len(), 3);
        let xs: Vec<f32> = collected.iter().map(|l| l.position.x).collect();
        assert_eq!(xs, [0.0, 3.0, 6.0]);
    }

    #[test]
    fn extract_practical_lights_populates_when_ao_enabled_and_clears_when_off() {
        use crate::render::enhancements::{AoMode, GraphicsEnhancements};
        use bevy::ecs::system::RunSystemOnce;
        use paragon_core::rendering::lights::manager::{Flicker, NewLight};
        use paragon_core::rendering::lights::node::{Domain, LightKind, PointLight, SceneLight};

        let mut level_lights = LevelLights::of_lamps(Vec::new(), Vec::new(), 3);
        level_lights.scene.manager.add_model([NewLight {
            light: SceneLight::new(
                LightKind::Point(PointLight::new([2.4, 0.9, 0.3, 1.0], 8.0, false, 0)),
                paragon_core::math::Vec3::new(1.0, 2.0, 3.0),
                Domain::Level,
                None,
            ),
            flicker: Flicker {
                variation: 0.0,
                period: 0.1,
                period_delta: 0.0,
            },
        }]);

        let mut main = bevy::render::MainWorld::default();
        main.insert_resource(level_lights);
        main.insert_resource(GraphicsEnhancements {
            ao: AoMode::Medium,
            ..default()
        });
        main.spawn((LevelRoot, GlobalTransform::IDENTITY));

        let mut render = World::new();
        render.init_resource::<ExtractedPracticalLights>();
        render.insert_resource(main);

        // AO enabled -> extracts active practical lights.
        render.run_system_once(extract_practical_lights).unwrap();
        assert_eq!(render.resource::<ExtractedPracticalLights>().lights.len(), 1);

        // Switching AO off -> skips extraction and clears stale lights from previous frames.
        render
            .resource_mut::<bevy::render::MainWorld>()
            .resource_mut::<GraphicsEnhancements>()
            .ao = AoMode::Off;
        render.run_system_once(extract_practical_lights).unwrap();
        assert!(render.resource::<ExtractedPracticalLights>().lights.is_empty());

        // Without GraphicsEnhancements resource -> falls back to extracting.
        render
            .resource_mut::<bevy::render::MainWorld>()
            .remove_resource::<GraphicsEnhancements>();
        render.run_system_once(extract_practical_lights).unwrap();
        assert_eq!(render.resource::<ExtractedPracticalLights>().lights.len(), 1);
    }
}
