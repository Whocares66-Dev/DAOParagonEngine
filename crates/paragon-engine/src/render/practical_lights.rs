//! Active practical point lights extracted from [`LevelLights`] for screen-space contact shadows
//! (`gtao.rs`) and dynamic practical point-light shadow casting (`shadow.rs`).

use crate::render::frame_space::{luminance, srgb_to_linear_rgb};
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
    /// Stop shadow rays at the near edge of this emitter (metres).
    /// Negative for fixed patches that already sample an extended source spatially.
    pub(crate) source_radius: f32,
    /// Linear HDR RGB radiance (clamped non-negative).
    pub(crate) color: Vec3,
}

/// Authored beam apertures in level space, owned by the level root.
#[derive(Component, Default)]
pub(crate) struct WindowSources(pub Vec<(Vec3, Vec3, f32)>);

#[derive(Resource, Default)]
pub(crate) struct ExtractedPracticalLights {
    pub(crate) lights: Vec<PracticalLight>,
    pub(crate) ray_lights: Vec<PracticalLight>,
    pub(crate) windows: Vec<(Vec3, Vec3, f32)>,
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
        source_radius: 0.02,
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

/// The raster contact-shadow list deliberately drops steady lamps and large fills.
/// For ray queries keep all visible point emitters, including character effects.
/// Static figure-only fills are authored for skin, not physical room emitters.
fn collect_ray_lights(
    manager: &paragon_core::rendering::lights::manager::LightManager,
    root: &GlobalTransform,
    out: &mut Vec<PracticalLight>,
) {
    let mut dynamic = 0;
    let mut figures = 0;
    for kind in [ListKind::LevelStatic, ListKind::LevelDynamic, ListKind::FigureDynamic] {
        if matches!(kind, ListKind::LevelDynamic) {
            dynamic = out.len();
        }
        if matches!(kind, ListKind::FigureDynamic) {
            figures = out.len();
        }
        for &id in manager.list(kind) {
            let Some(node) = manager.light(id).filter(|node| node.shown) else {
                continue;
            };
            let Some(point) = node.point() else { continue };
            let Some(color) = practical_light_color(
                Vec4::from_array(node.colour()).truncate(),
                point.flicker * point.intensity,
            ) else {
                continue;
            };
            let position = root.transform_point(node.place.glam());
            if !position.is_finite() || !color.is_finite() || !point.radius.is_finite() || point.radius <= 0.0 {
                continue;
            }
            // Adjacent outdoor chunks can reference the same static lamp.
            if matches!(kind, ListKind::LevelStatic)
                && out.iter().any(|l| {
                    l.position.abs_diff_eq(position, 0.001)
                        && l.color.abs_diff_eq(color, 0.001)
                        && l.reach == point.radius
                })
            {
                continue;
            }
            if matches!(kind, ListKind::FigureDynamic)
                && out[dynamic..figures].iter().any(|l| {
                    l.position.distance_squared(position) < DUAL_DOMAIN_DEDUP_DIST_SQ
                        && l.color.abs_diff_eq(color, 0.001)
                })
            {
                continue;
            }
            out.push(PracticalLight {
                position,
                color,
                reach: point.radius,
                source_radius: if manager.is_flickering(id) {
                    (0.02 * point.radius).clamp(0.02, 0.12)
                } else {
                    0.02
                },
            });
        }
    }
}

/// Depth-first light BVH. Each node occupies two vec4s. Internal nodes store
/// bounds and a negative skip offset, leaves store a sphere and its colour.
pub(super) fn pack_lights(lights: &mut [PracticalLight], rows: &mut Vec<[f32; 4]>) {
    if lights.is_empty() {
        return;
    }
    if let [l] = lights {
        rows.push(l.position.extend(l.reach).to_array());
        rows.push(l.color.extend(l.source_radius).to_array());
        return;
    }
    let mut lo = Vec3::splat(f32::INFINITY);
    let mut hi = Vec3::splat(f32::NEG_INFINITY);
    for l in lights.iter() {
        lo = lo.min(l.position - Vec3::splat(l.reach));
        hi = hi.max(l.position + Vec3::splat(l.reach));
    }
    let extent = hi - lo;
    let axis = if extent.x >= extent.y && extent.x >= extent.z {
        0
    } else if extent.y >= extent.z {
        1
    } else {
        2
    };
    let mid = lights.len() / 2;
    lights.select_nth_unstable_by(mid, |a, b| a.position[axis].total_cmp(&b.position[axis]));
    let skip = 2 * lights.len() - 1;
    rows.push(lo.extend(-(skip as f32)).to_array());
    rows.push(hi.extend(0.).to_array());
    let (left, right) = lights.split_at_mut(mid);
    pack_lights(left, rows);
    pack_lights(right, rows);
}

// Room VFX can describe the flame without shipping a runtime light at
// the fixture. Treat these as approximate emitters, never as unshadowed
// fill. Keep real lamps when available and merge coincident LOD copies.
fn flame_source(fx: &super::vfx::RoomEffect, at: Vec3) -> Option<PracticalLight> {
    let (height, radius, power) = match fx.model.as_str() {
        // Drips originate above the molten stream. Keep their proxy just
        // below the lip. Smoke, ash and transient sparks are not lights.
        "fxe_lava_drip_large" => (-0.65, 6.0, 1.55),
        "fxe_lava_burble" | "fxe_lava_spray" => (0.28, 3.5, 0.95),
        "fxe_fire_small_p" => (0.16, 4.5, 1.65),
        "fxe_fire_cnd_p" => (0.04, 1.6, 0.65),
        // Use the burning effect rather than its prop: unlit torches and
        // empty braziers share geometry with their lit counterparts.
        "fxe_fire_trch_ost_p" => (0.22, 4.8, 1.75),
        "fxe_fire_wall_p" => (0.30, 5.0, 1.85),
        "fxe_fire_kc_p" => (0.20, 4.0, 1.45),
        "fxe_fire_med_p" | "fxe_fire_medium_p" | "fxe_fire_m_ns_p" => (0.45, 6.8, 2.25),
        "fxe_fire_lrg_p" | "fxe_fire_large_p" | "fxe_fire_l_ns_p" => (0.72, 8.5, 2.85),
        _ => return None,
    };
    let tint = fx
        .params
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case("fire"))
        .map_or(Vec4::ONE, |(_, v)| Vec4::from_array(*v));
    if !at.is_finite() || !fx.scale.is_finite() || fx.scale <= 0. || !tint.is_finite() {
        return None;
    }
    let scale = fx.scale.clamp(0.25, 2.5);
    let position = at + Vec3::Y * (height * scale);
    let spectrum = if fx.model.starts_with("fxe_lava_") {
        Vec3::new(1., 0.18, 0.025)
    } else {
        Vec3::new(1., 0.32, 0.075)
    };
    let color = spectrum * tint.truncate().clamp(Vec3::ZERO, Vec3::splat(4.)) * (power * tint.w.clamp(0., 1.));
    (color.max_element() > 0.).then_some(PracticalLight {
        position,
        color,
        reach: radius * scale,
        source_radius: (0.02 * radius * scale).clamp(0.02, 0.12),
    })
}

fn add_flame(lights: &mut Vec<PracticalLight>, fx: &super::vfx::RoomEffect, at: Vec3) {
    if let Some(flame) = flame_source(fx, at)
        && !lights
            .iter()
            .any(|l| l.position.distance_squared(flame.position) < 0.64 || l.position.distance_squared(at) < 0.64)
    {
        lights.push(flame);
    }
}

// Use the same simulation as the flame sprites. A particle contributes
// most in mid-life, tapering continuously at birth and death. The animation
// clock keeps off-camera flames alive when sprite simulation is culled.
fn flame_gain(at: Vec3, seconds: f32, energy: f32) -> f32 {
    let phase = at.dot(Vec3::new(1.73, 2.17, 0.89));
    let flutter = 0.09 * (seconds * 13.7 + phase).sin()
        + 0.055 * (seconds * 23.1 - phase).sin()
        + 0.035 * (seconds * 37.3 + 2.1 * phase).sin();
    0.94 + flutter + 0.14 * energy / (energy + 3.0)
}

fn extract_practical_lights(
    enhancements: Extract<Option<Res<crate::render::enhancements::GraphicsEnhancements>>>,
    lights: Extract<Option<Res<LevelLights>>>,
    roots: Extract<
        Query<
            (
                &GlobalTransform,
                Option<&WindowSources>,
                Option<&super::mask_lights::MaskLights>,
            ),
            With<LevelRoot>,
        >,
    >,
    effects: Extract<Query<(Entity, &super::vfx::RoomEffect, &GlobalTransform, &InheritedVisibility)>>,
    visuals: Extract<Query<&super::vfx::playing::VisualEffect>>,
    animation: Extract<Option<Res<Time<crate::frame::Animation>>>>,
    mut out: ResMut<ExtractedPracticalLights>,
) {
    out.lights.clear();
    out.ray_lights.clear();
    out.windows.clear();
    if enhancements
        .as_deref()
        .is_some_and(|e| e.effective_ao() == crate::render::enhancements::AoMode::Off)
    {
        return;
    }
    let (Some(lights), Ok((root, windows, masks))) = (lights.as_ref(), roots.single()) else {
        return;
    };
    collect_practical_lights(&lights.scene.manager, root, &mut out.lights);
    if enhancements.as_deref().is_some_and(|e| e.ray_ao) {
        if let Some(windows) = windows {
            for &(at, dir, scale) in &windows.0 {
                out.windows
                    .push((root.transform_point(at), root.rotation() * dir, scale));
            }
        }
        collect_ray_lights(&lights.scene.manager, root, &mut out.ray_lights);
        let seconds = animation.as_ref().map_or(0., |t| t.elapsed_secs());
        let mut energy = std::collections::HashMap::<Entity, f32>::new();
        for effect in &visuals {
            if effects.get(effect.owner).is_err() {
                continue;
            }
            for emitter in &effect.emitters {
                for particle in emitter.sim.particles() {
                    let age = (particle.age * particle.inv_life).clamp(0., 1.);
                    if age.is_finite() && age > 0. && age < 1. {
                        *energy.entry(effect.owner).or_default() += 4. * age * (1. - age);
                    }
                }
            }
        }
        let authored_count = out.ray_lights.len();
        for (owner, fx, transform, visible) in &effects {
            if visible.get() {
                let at = transform.translation();
                let start = out.ray_lights.len();
                // A matched authored lamp already owns the colour and
                // animation. Fit its emitting radius to the visible flame
                // and move warm fuel-bed lights partway up the flame.
                if enhancements
                    .as_deref()
                    .is_some_and(|e| e.path_tracing && !e.disable_baked_lighting && e.gi_samples() > 0)
                {
                    if let Some(flame) = flame_source(fx, at)
                        && let Some(lamp) = out.ray_lights[..authored_count]
                            .iter_mut()
                            .filter(|l| {
                                l.color.x > l.color.z * 1.25
                                    && (l.position.distance_squared(at) < 0.64
                                        || l.position.distance_squared(flame.position) < 0.64)
                            })
                            .min_by(|a, b| {
                                a.position
                                    .distance_squared(flame.position)
                                    .total_cmp(&b.position.distance_squared(flame.position))
                            })
                    {
                        lamp.source_radius = lamp.source_radius.max(flame.source_radius);
                        if lamp.position.distance_squared(at) < 0.09 {
                            lamp.position = lamp.position.lerp(flame.position, 0.65);
                        }
                        continue;
                    }
                }
                add_flame(&mut out.ray_lights, fx, at);
                // Authored lamps already receive the light manager's flicker.
                if let Some(lamp) = out.ray_lights.get_mut(start)
                    && !fx.model.starts_with("fxe_lava_")
                {
                    lamp.color *= flame_gain(at, seconds, energy.get(&owner).copied().unwrap_or_default());
                }
            }
        }
        if let Some(masks) = masks {
            for source in &masks.0 {
                let mut light = *source;
                light.position = root.transform_point(light.position);
                // Preserve authored and animated sources, including coincident LOD copies.
                if out
                    .ray_lights
                    .iter()
                    .any(|l| l.position.distance_squared(light.position) < 0.81)
                {
                    continue;
                }
                // Where an authored sunbeam already supplies the window's key
                // light only add a small coloured spill from the glass.
                if out
                    .windows
                    .iter()
                    .any(|(p, _, _)| p.distance_squared(light.position) < 9.)
                {
                    light.color *= 0.22;
                }
                // Encode the single-sample flag only on the RT upload path.
                light.source_radius = -light.source_radius.abs();
                out.ray_lights.push(light);
            }
        }
    }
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
    fn molten_streams_emit_once_and_smoke_does_not() {
        let mut lights = Vec::new();
        for name in [
            "fxe_lava_ash",
            "fxe_lava_spark",
            "fxe_lava_smoke",
            "fxe_lava_drip_large",
            "fxe_lava_drip_large",
        ] {
            let fx = super::super::vfx::RoomEffect {
                model: name.into(),
                scale: 1.,
                params: Default::default(),
                cut_away: false,
            };
            add_flame(&mut lights, &fx, Vec3::ZERO);
        }
        assert_eq!(lights.len(), 1);
        assert!(lights[0].position.y < 0. && lights[0].color.x > lights[0].color.y);
    }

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
    fn room_fire_variants_respect_fixtures_and_tint() {
        for model in [
            "fxe_fire_trch_ost_p",
            "fxe_fire_wall_p",
            "fxe_fire_kc_p",
            "fxe_fire_med_p",
            "fxe_fire_medium_p",
            "fxe_fire_m_ns_p",
            "fxe_fire_lrg_p",
            "fxe_fire_large_p",
            "fxe_fire_l_ns_p",
        ] {
            let mut fx = super::super::vfx::RoomEffect {
                model: model.into(),
                scale: 2.,
                params: vec![("Fire".into(), [0., 1., 1., 1.])],
                cut_away: false,
            };
            let mut lights = Vec::new();
            add_flame(&mut lights, &fx, Vec3::ZERO);
            add_flame(&mut lights, &fx, Vec3::ZERO);
            assert_eq!(lights.len(), 1);
            assert!(lights[0].position.y > 0. && lights[0].color.x == 0. && lights[0].color.y > 0.);
            lights[0].position = Vec3::ZERO;
            add_flame(&mut lights, &fx, Vec3::ZERO);
            fx.model = "prp_torch_01_0".into();
            add_flame(&mut lights, &fx, Vec3::X * 5.);
            assert_eq!(lights.len(), 1);
        }
    }

    #[test]
    fn room_flames_fill_missing_emitters_once() {
        let fx = super::super::vfx::RoomEffect {
            model: "fxe_fire_small_p".into(),
            scale: 1.,
            params: vec![],
            cut_away: false,
        };
        let mut lamps = vec![PracticalLight {
            position: Vec3::ZERO,
            color: Vec3::ONE,
            reach: 5.,
            source_radius: 0.02,
        }];
        add_flame(&mut lamps, &fx, Vec3::ZERO);
        add_flame(&mut lamps, &fx, Vec3::X * 4.);
        add_flame(&mut lamps, &fx, Vec3::X * 4.);
        assert_eq!(lamps.len(), 2);
        assert_eq!(lamps[0].color, Vec3::ONE);
        assert!(lamps[1].color.x > lamps[1].color.z);
        let mut rows = Vec::new();
        pack_lights(&mut lamps, &mut rows);
        assert!((rows[5][3] - 0.09).abs() < 1e-5);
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
        render
            .resource_mut::<bevy::render::MainWorld>()
            .resource_mut::<GraphicsEnhancements>()
            .ray_ao = true;
        render.run_system_once(extract_practical_lights).unwrap();
        assert_eq!(render.resource::<ExtractedPracticalLights>().ray_lights.len(), 1);

        // Without GraphicsEnhancements resource -> falls back to extracting.
        render
            .resource_mut::<bevy::render::MainWorld>()
            .remove_resource::<GraphicsEnhancements>();
        render.run_system_once(extract_practical_lights).unwrap();
        assert_eq!(render.resource::<ExtractedPracticalLights>().lights.len(), 1);
    }
}
