use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::render_path::AreaLook;
use bevy::prelude::*;
use paragon_assets::LevelLayout;
use paragon_core::rendering::lights::sun::{LayoutSun, STRAIGHT_DOWN, SceneLayout, sun_of};
use std::borrow::Cow;
/// The scene's layout as the light manager reads it: a terrain level's sun (direction, `EnvAreaSunlightColor` on the
/// level, `EnvAreaSunlightColorChar` on figures, a copy of the first where the file lacks it, and whether a figure's
/// share follows its subset), or a room level.
pub(in crate::world::level) fn scene_layout(layout: &LevelLayout) -> SceneLayout {
    if !layout.chunked {
        return SceneLayout::Rooms;
    }
    SceneLayout::Terrain(LayoutSun {
        direction: paragon_core::math::Vec3::from_array(layout.sun_direction),
        level_colour: layout.sun_colour,
        figure_colour: paragon_core::world::rooms::area_layout_load_sunlight_color_char(
            layout.sun_colour,
            layout.sun_colour_char,
        ),
        occludable: layout.sun_occluded_char == Some(true),
    })
}

/// What a level's layout says of its look: its sun (a terrain level's), its fog (the
/// atmosphere's AtmoFogColor, AtmoFogIntensity and AtmoFogCap, where the intensity is not 0) and its
/// sky and water.
pub(in crate::world::level) fn area_look(layout: &LevelLayout) -> AreaLook {
    area_look_live(layout, &[])
}

/// [`area_look`] with a script's sets written over the layout's atmosphere (`SetAtmosphere` 0x00664A10,
/// `SetAtmosphereRGB` 0x00664D60: core's `rendering::atmosphere::live_value`), as the area's live block is what its
/// sky, clouds and fog are drawn from. The sun on the level's meshes and on figures is the light manager's, from the
/// layout's sunlight fields, which no script id writes; the water's own fog intensity and cap are floats the fog's do
/// not reach after the load.
pub(crate) fn area_look_live(layout: &LevelLayout, sets: &[(i32, [f32; 3])]) -> AreaLook {
    // `IAreaLayout::ReadAtmosphere` (0x005D00B0) starts from `AtmosphereSky::SetDefaults(0)` (0x0055C910):
    // missing `AtmoSunColor` falls back to `EnvAreaSunlightColor` when its luminance exceeds 0.1 else (1, 1, 1),
    // and missing `AtmoFogColor` defaults to (1, 1, 1).
    const DEFAULT_FOG_COLOUR: [f32; 3] = [1.0, 1.0, 1.0];
    let fallback_sun_colour = {
        let [r, g, b, _] = layout.sun_colour;
        if r.abs() * 0.299 + g.abs() * 0.587 + b.abs() * 0.114 > 0.1 {
            [r, g, b]
        } else {
            [1.0, 1.0, 1.0]
        }
    };
    let live = |name: &str| {
        let authored = layout.atmosphere(name).or_else(|| match name {
            "AtmoSunColor" => Some(fallback_sun_colour.as_slice()),
            "AtmoFogColor" => Some(DEFAULT_FOG_COLOUR.as_slice()),
            _ => None,
        });
        if sets.is_empty() {
            authored.map(Cow::Borrowed)
        } else {
            paragon_core::rendering::atmosphere::live_value(name, authored, sets).map(Cow::Owned)
        }
    };
    // The sun as the light manager gives it (`GetSun` 0x004625D0): a terrain level's direction as stored, its colour on
    // level meshes and on figures, black or not. A room level's is black on both, whatever its .arl stores, so it is
    // none here; its way, the shadows', is render/lights.rs's.
    let (sun, sun_char) = match scene_layout(layout) {
        terrain @ SceneLayout::Terrain(_) => {
            let got = sun_of(&terrain, STRAIGHT_DOWN);
            let direction = Vec3::from_array(got.direction.to_array());
            let rgb = |c: [f32; 4]| srgb_to_linear_rgb(Vec4::from_array(c).truncate());
            (
                Some((direction, rgb(got.level_colour))),
                Some((direction, rgb(got.figure_colour))),
            )
        }
        _ => (None, None),
    };
    // AreaLook is shared by initial draws and live atmosphere updates. Store its fog RGB in linear light.
    let fog = match (
        live("AtmoFogColor").as_deref(),
        live("AtmoFogIntensity").as_deref(),
        live("AtmoFogCap"),
    ) {
        (Some([r, g, b, ..]), Some([intensity, ..]), cap) if *intensity > 0.0 => Some((
            srgb_to_linear_rgb(Vec3::new(*r, *g, *b)),
            *intensity,
            cap.as_deref().and_then(|c| c.first().copied()).unwrap_or(1.0),
        )),
        _ => None,
    };
    // mml_vWaterFogParams (lib-agent-2, 0x005D03A0): AtmoFogWaterIntensity squared and one less
    // AtmoFogWaterCap, each the plain fog's where the file lacks it.
    let first = |name: &str| layout.atmosphere(name).and_then(|v| v.first().copied());
    let water_intensity = first("AtmoFogWaterIntensity")
        .or_else(|| first("AtmoFogIntensity"))
        .unwrap_or(0.0);
    let water_cap = first("AtmoFogWaterCap").or_else(|| first("AtmoFogCap")).unwrap_or(1.0);
    let water_fog = Vec4::new(water_intensity * water_intensity, 1.0 - water_cap, 0.0, 0.0);
    // `AtmosphereSky::SetDefaults` (0x0055C910) initializes `fogTacticalMultiplier` to 0.2f.
    let fog_tactical_multiplier = Some(
        live("AtmoFogTacticalMultiplier")
            .as_deref()
            .and_then(|v| v.first().copied())
            .filter(|m| m.is_finite() && *m >= 0.0)
            .unwrap_or(0.2),
    );
    let (water_sky, clouds) = crate::render::sky::atmosphere_uniforms(
        &|name| live(name).map(Cow::into_owned),
        Vec3::from_array(layout.sun_direction),
        !layout.sky_dome.is_empty(),
    );
    let sky = (!layout.sky_dome.is_empty()).then_some(water_sky);
    AreaLook {
        sun,
        sun_char,
        fog,
        fog_tactical_multiplier,
        sky,
        clouds,
        water_sky,
        water_fog,
    }
}

#[cfg(test)]
mod live_atmosphere_tests {
    use super::area_look_live;
    use crate::render::material::scene_fog::SceneFogRow;
    use crate::world::level::surface_materials::sun_uniforms;
    use bevy::prelude::*;
    use paragon_assets::LevelLayout;

    #[test]
    fn outdoor_effects_require_sky_and_environmental_light() {
        for (area, chunked, dome, level, figure, occluded, expected) in [
            ("orz100d", true, "", 0., 0.71, false, false),
            ("orz200d", true, "", 0., 0.34, false, false),
            ("orz300d", true, "", 0., 0.6375, false, false),
            ("shl200d", true, "sb_day", 0., 0.145, false, false),
            ("lak201d", false, "sb_day", 0.68, 0.5, false, false),
            ("brc100d", true, "sb_day", 0.462, 0.66, true, true),
            ("brc101d", true, "sb_newlayout", 0.462, 0.66, false, true),
            ("den502d", true, "sb_day", 0.69, 0.86, true, true),
            ("brc999d", true, "sb_night", 0.2475, 0.33, true, true),
        ] {
            let layout = LevelLayout {
                chunked,
                sky_dome: dome.to_owned(),
                sun_direction: Vec3::NEG_Z.to_array(),
                sun_colour: [level, 0., 0., 1.],
                sun_colour_char: Some([figure, 0., 0., 1.]),
                sun_occluded_char: Some(occluded),
                ..default()
            };
            let look = area_look_live(&layout, &[]);
            assert_eq!(look.outdoor_sun().is_some(), expected, "{area}");
            assert_eq!(
                look.terrain_shadow_direction().is_some(),
                expected || (chunked && dome.is_empty() && figure > 0.),
                "{area}"
            );
            assert_eq!(look.sun_char.is_some_and(|(_, rgb)| rgb.x > 0.), chunked, "{area}");
        }
        assert!(super::AreaLook::default().outdoor_sun().is_none());
        for sun in [
            (Vec3::ZERO, Vec3::ONE),
            (Vec3::NAN, Vec3::ONE),
            (Vec3::Z, Vec3::INFINITY),
            (Vec3::Z, Vec3::splat(1e-4)),
        ] {
            assert!(
                super::AreaLook {
                    sky: Some(default()),
                    sun: Some(sun),
                    ..default()
                }
                .outdoor_sun()
                .is_none()
            );
        }
    }

    #[test]
    fn circle_tower_fog_decodes_only_rgb_in_hdr() {
        let layout = LevelLayout {
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.35, 0.25, 0.28]),
                ("AtmoFogIntensity".to_owned(), vec![0.5]),
                ("AtmoFogCap".to_owned(), vec![0.75]),
            ],
            ..Default::default()
        };
        let SceneFogRow {
            colour: hdr,
            params: hdr_fog,
            ..
        } = SceneFogRow::of(area_look_live(&layout, &[]).fog);
        let expected_fog = crate::render::frame_space::srgb_to_linear_rgb(Vec3::new(0.35, 0.25, 0.28));
        assert!(hdr.truncate().abs_diff_eq(expected_fog, 1e-6));
        assert_eq!(hdr.w, 0.25);
        assert_eq!(hdr_fog, Vec4::new(0.25, 1.0, 0.0, 0.0));
    }

    #[test]
    fn level_and_figure_sun_uniforms_decode_their_own_colour() {
        let layout = LevelLayout {
            chunked: true,
            sun_direction: [0.0, 0.0, -1.0],
            sun_colour: [0.5, 0.25, 2.0, 1.0],
            sun_colour_char: Some([0.25, 0.5, 1.0, 1.0]),
            ..Default::default()
        };
        let hdr = area_look_live(&layout, &[]);
        let (_, colour) = sun_uniforms(hdr.sun).unwrap();
        let expected_sun = crate::render::frame_space::srgb_to_linear_rgb(Vec3::new(0.5, 0.25, 2.0)).extend(1.0);
        assert!(colour.abs_diff_eq(expected_sun, 1e-5), "{colour:?}");
        let (_, figure) = sun_uniforms(hdr.sun_char).unwrap();
        let expected_fig = crate::render::frame_space::srgb_to_linear_rgb(Vec3::new(0.25, 0.5, 1.0)).extend(1.0);
        assert!(figure.abs_diff_eq(expected_fig, 1e-6));
    }

    /// The layout's fog intensity and the one a script sets.
    const LAYOUT_INTENSITY: f32 = 0.25;
    const SCRIPT_INTENSITY: f32 = 0.5;
    /// SetAtmosphere's id of the fog's intensity (block +0x0C, 0x00664A10's case 24).
    const FOG_INTENSITY_ID: i32 = 24;

    /// While a script has set the area's fog intensity, the area's fog shall be drawn at the script's intensity with
    /// the layout's colour and cap, and the water's own fog, a float of its own the load filled, shall keep the
    /// layout's. [SETATMOSPHERE 0x00664A10 case 24 writes the live block's +0x0C; the area's load 0x005D00B0 copies the
    /// fog's intensity to the water's (+0x1C) only then, where the layout lacks AtmoFogWaterIntensity]
    #[test]
    fn a_scripts_fog_intensity_is_the_areas_fog_and_not_the_waters() {
        let layout = LevelLayout {
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.1, 0.2, 0.3]),
                ("AtmoFogIntensity".to_owned(), vec![LAYOUT_INTENSITY]),
                ("AtmoFogCap".to_owned(), vec![0.75]),
            ],
            ..Default::default()
        };
        let plain = area_look_live(&layout, &[]);
        let set = area_look_live(&layout, &[(FOG_INTENSITY_ID, [SCRIPT_INTENSITY, 0.0, 0.0])]);
        let (colour, intensity, cap) = set.fog.expect("a fog");
        assert_eq!((intensity, cap), (SCRIPT_INTENSITY, 0.75));
        assert_eq!(Some(colour), plain.fog.map(|f| f.0));
        assert_eq!(plain.fog.map(|f| f.1), Some(LAYOUT_INTENSITY));
        assert_eq!(set.water_fog, plain.water_fog);
    }

    #[test]
    fn tactical_multiplier_scales_area_fog_intensity_in_tactical_view() {
        let layout = LevelLayout {
            atmosphere: vec![
                ("AtmoFogColor".to_owned(), vec![0.48, 0.44, 0.22]),
                ("AtmoFogIntensity".to_owned(), vec![0.02]),
                ("AtmoFogCap".to_owned(), vec![0.15]),
                ("AtmoFogTacticalMultiplier".to_owned(), vec![0.78]),
            ],
            ..Default::default()
        };
        let look = area_look_live(&layout, &[]);
        let none = crate::render::render_path::FogOverride::default();
        // `fog_blend` is `SceneCutoff` (`camera->GetFloat13C()`): 1.0 in normal/close view, 0.0 in tactical view.
        let (_, close_i, close_cap) = look.fog_for_blend(&none, 1.0).unwrap();
        let (_, tac_i, tac_cap) = look.fog_for_blend(&none, 0.0).unwrap();
        assert!((close_i - 0.02).abs() < 1e-6);
        assert!((tac_i - 0.02 * 0.78).abs() < 1e-6);
        assert_eq!(close_cap, tac_cap);

        // Omitted `AtmoFogTacticalMultiplier` defaults to 0.2 (`AtmosphereSky::SetDefaults` 0x0055C910).
        let default_layout = LevelLayout {
            atmosphere: vec![("AtmoFogIntensity".to_owned(), vec![0.05])],
            ..Default::default()
        };
        let default_look = area_look_live(&default_layout, &[]);
        let (fog_colour, tac_default, _) = default_look.fog_for_blend(&none, 0.0).unwrap();
        assert!(
            fog_colour.abs_diff_eq(Vec3::ONE, 1e-6),
            "omitted AtmoFogColor defaults to white"
        );
        assert!((tac_default - 0.05 * 0.2).abs() < 1e-6);
    }

    #[test]
    fn missing_atmo_sun_color_uses_luminance_gated_sunlight_fallback() {
        let bright = LevelLayout {
            sun_colour: [0.8, 0.4, 0.2, 1.0],
            atmosphere: vec![("AtmoSunIntensity".to_owned(), vec![1.0])],
            ..Default::default()
        };
        let look = area_look_live(&bright, &[]);
        let sun = Vec3::new(
            look.water_sky.params[1].w,
            look.water_sky.params[2].w,
            look.water_sky.params[3].w,
        );
        assert!(sun.abs_diff_eq(Vec3::new(0.8, 0.4, 0.2), 1e-6));

        let dim = LevelLayout {
            sun_colour: [0.05, 0.05, 0.05, 1.0],
            atmosphere: vec![("AtmoSunIntensity".to_owned(), vec![1.0])],
            ..Default::default()
        };
        let dim_look = area_look_live(&dim, &[]);
        let dim_sun = Vec3::new(
            dim_look.water_sky.params[1].w,
            dim_look.water_sky.params[2].w,
            dim_look.water_sky.params[3].w,
        );
        assert!(dim_sun.abs_diff_eq(Vec3::ONE, 1e-6));
    }
}
