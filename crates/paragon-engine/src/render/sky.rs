//! A level's sky dome (issue #25): its model, drawn by Sky.mat's ported shader
//! (`shaders/dao_sky.wesl`, material.rs's DaoSky) and kept about the eye as Sky.vsh puts it, at
//! the camera's place, very large.

use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::material::sky::{DaoClouds, DaoCloudsParams, DaoSky, DaoSkyParams, clouds_params, sky_params};
use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;

/// `SplitBlend` (`1 - rig.zoom()`, `0` close to `1` tactical) at which room-level sky domes start
/// fading to black — the exact boundary (`CLOSE_VIEW_ZOOM = 0.5`) between close/over-the-shoulder
/// zoom and the tactical pullback.
const ROOM_SKY_FADE_START: f32 = 0.25;
/// `SplitBlend` at which a room-level sky dome is fully faded to black and hidden.
const ROOM_SKY_FADE_END: f32 = 0.38;

/// Room-level sky-dome fade-out (`0.0` fully visible, `1.0` faded to black and hidden).
///
/// Outdoor chunked terrain levels always return `0.0`. Room levels (`!chunked`, such as Castle
/// Cousland `hrt201d` and Redcliffe Castle `lak201d`) keep the full sky above the horizon across
/// the entire over-the-shoulder zoom range (`SplitBlend <= 0.25`) and cutscenes/dialog (`0.0`),
/// then smoothly fade to black as the camera pulls up into tactical elevation so the fogged
/// horizon cannot flash across culled/unentered rooms.
pub(crate) fn room_sky_fade_out(is_room_level: bool, split_blend: f32) -> f32 {
    if !is_room_level || !split_blend.is_finite() {
        return 0.0;
    }
    let t = ((split_blend - ROOM_SKY_FADE_START) / (ROOM_SKY_FADE_END - ROOM_SKY_FADE_START)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Builds sky and cloud uniforms for the linear HDR pipeline.
///
/// `AtmoFogColor` is decoded to working linear so it matches runtime `SetFogOverride` and `SCENE_FOG`,
/// while `AtmoSunColor` and `CloudColor` stay in authored DX9 gamma space so `dao_sky.wesl`,
/// `dao_clouds.wesl`, and `dao_water.wesl` evaluate their non-linear Rayleigh/Mie scattering and cloud
/// extinction formulas in the authored space before decoding once into working linear HDR.
pub(crate) fn atmosphere_uniforms(
    value: &dyn Fn(&str) -> Option<Vec<f32>>,
    sun: Vec3,
    has_dome: bool,
) -> (DaoSkyParams, Option<DaoCloudsParams>) {
    let values = |name: &str| {
        let mut values = value(name)?;
        if name == "AtmoFogColor"
            && let Some(rgb) = values.first_chunk_mut::<3>()
        {
            *rgb = srgb_to_linear_rgb(Vec3::from_array(*rgb)).to_array();
        }
        Some(values)
    };
    let sky = sky_params(&values, sun);
    let clouds = has_dome.then(|| clouds_params(&values, sky));
    (sky, clouds)
}

/// The sky dome's root, under the level's root (the game's axes).
#[derive(Component)]
pub struct SkyDome;

pub(crate) fn register(app: &mut App) {
    app.add_systems(
        PostUpdate,
        (
            follow_eye.before(TransformSystems::Propagate),
            sync_room_sky_dome
                .before(VisibilitySystems::VisibilityPropagate)
                .before(bevy::asset::AssetEventSystems),
        )
            .after(crate::camera::CameraSystems::Apply),
    );
}

/// Applies room-level below-horizon clipping (`fog.y`) and tactical-elevation fade/hide
/// (`params[4].y` + `Visibility::Hidden`) to `SkyDome` without touching lighting or dirtying
/// materials when unchanged.
fn sync_room_sky_dome(
    layout: Option<Res<crate::render::render_path::AreaLayout>>,
    split_blend: Option<Res<crate::camera::projection::SplitBlend>>,
    mut domes: Query<&mut Visibility, With<SkyDome>>,
    mut skies: Option<ResMut<Assets<DaoSky>>>,
    mut clouds: Option<ResMut<Assets<DaoClouds>>>,
) {
    let is_room = layout
        .as_ref()
        .and_then(|area| area.0.as_ref())
        .is_some_and(|level| !level.chunked);
    let horizon_clip = if is_room { 1.0 } else { 0.0 };
    let fade_out = room_sky_fade_out(is_room, split_blend.map_or(0.0, |b| b.0));
    let target_vis = if fade_out >= 1.0 {
        Visibility::Hidden
    } else {
        Visibility::Inherited
    };
    for mut vis in &mut domes {
        if *vis != target_vis {
            *vis = target_vis;
        }
    }
    let sync_params = |p: &mut DaoSkyParams| {
        p.fog.y = horizon_clip;
        p.params[4].y = fade_out;
    };
    let needs_sync =
        |p: &DaoSkyParams| (p.fog.y - horizon_clip).abs() > 1e-5 || (p.params[4].y - fade_out).abs() > 1e-5;
    if let Some(skies) = skies.as_deref_mut() {
        let dirty: Vec<AssetId<DaoSky>> = skies
            .iter()
            .filter_map(|(id, m)| needs_sync(&m.params).then_some(id))
            .collect();
        for id in dirty {
            if let Some(mut m) = skies.get_mut(id) {
                sync_params(&mut m.params);
            }
        }
    }
    if let Some(clouds) = clouds.as_deref_mut() {
        let dirty: Vec<AssetId<DaoClouds>> = clouds
            .iter()
            .filter_map(|(id, m)| needs_sync(&m.params.sky).then_some(id))
            .collect();
        for id in dirty {
            if let Some(mut m) = clouds.get_mut(id) {
                sync_params(&mut m.params.sky);
            }
        }
    }
}

/// The dome at the camera's place, in its parent's (the game's) axes: Bevy's (x, y, z) is the
/// game's (x, -z, y).
fn follow_eye(
    cameras: Query<&Transform, (With<crate::render::render_path::PathCamera>, Without<SkyDome>)>,
    mut domes: Query<&mut Transform, With<SkyDome>>,
) {
    let Some(eye) = cameras.iter().next().map(|c| c.translation) else {
        return;
    };
    let target = Vec3::new(eye.x, -eye.z, eye.y);
    for mut dome in &mut domes {
        if dome.translation != target {
            dome.translation = target;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follow_eye_only_dirties_sky_dome_when_camera_moves() {
        let mut app = App::new();
        app.add_systems(Update, follow_eye);
        let camera = app
            .world_mut()
            .spawn((
                crate::render::render_path::PathCamera,
                Transform::from_xyz(10.0, 20.0, 30.0),
            ))
            .id();
        let dome = app.world_mut().spawn((SkyDome, Transform::default())).id();

        app.update();
        assert_eq!(
            app.world().get::<Transform>(dome).unwrap().translation,
            Vec3::new(10.0, -30.0, 20.0)
        );
        let tick_after_move = app.world().entity(dome).get_ref::<Transform>().unwrap().last_changed();

        // Stationary camera must not dirty SkyDome's Transform.
        app.update();
        assert_eq!(
            app.world().entity(dome).get_ref::<Transform>().unwrap().last_changed(),
            tick_after_move
        );

        // Moving the camera updates SkyDome's translation again.
        app.world_mut().get_mut::<Transform>(camera).unwrap().translation = Vec3::new(1.0, 2.0, 3.0);
        app.update();
        assert_eq!(
            app.world().get::<Transform>(dome).unwrap().translation,
            Vec3::new(1.0, -3.0, 2.0)
        );
        assert_ne!(
            app.world().entity(dome).get_ref::<Transform>().unwrap().last_changed(),
            tick_after_move
        );
    }

    #[test]
    fn sky_sun_and_cloud_stay_authored_while_fog_is_decoded() {
        let authored = Vec3::new(0.6, 0.43, 0.4);
        let fog = Vec3::new(0.02, 0.02, 0.07);
        let value = |name: &str| match name {
            "AtmoSunColor" | "CloudColor" => Some(authored.to_array().to_vec()),
            "AtmoFogColor" => Some(fog.to_array().to_vec()),
            "AtmoSunIntensity" | "CloudRangeMultiplier2" => Some(vec![0.5]),
            _ => None,
        };
        let (hdr, hdr_clouds) = atmosphere_uniforms(&value, Vec3::NEG_Z, true);
        let sun = |sky: DaoSkyParams| Vec3::new(sky.params[1].w, sky.params[2].w, sky.params[3].w);
        assert_eq!(sun(hdr), authored * 0.5);
        assert_eq!(hdr.fog_colour, srgb_to_linear_rgb(fog).extend(1.0));
        assert_eq!(hdr_clouds.unwrap().cloud[1], authored.extend(0.5));
    }

    /// While a layout has neither AtmoData nor CloudData, `IAreaLayout::ReadAtmosphere` (0x005D00B0) reads none of
    /// their fields and the sky's and the clouds' constants shall be those of `AtmosphereSky::SetDefaults(0)`
    /// (0x0055C910). While it has both and they lack a float the load reads without testing for it, that float shall
    /// be 0, and a field the load tests for first shall keep its default.
    #[test]
    fn absent_sky_structs_keep_set_defaults_and_present_ones_read_missing_floats_as_zero() {
        use paragon_assets::LevelLayout;

        let uniforms = |layout: &LevelLayout| {
            let (sky, clouds) =
                atmosphere_uniforms(&|name| layout.atmosphere(name).map(<[f32]>::to_vec), Vec3::NEG_X, true);
            (sky, clouds.unwrap())
        };
        let (sky, clouds) = uniforms(&LevelLayout::default());
        assert_eq!(
            (sky.params[0].z, sky.params[0].w),
            (1.0, 1.0),
            "earth reflectance, distance multiplier"
        );
        assert_eq!(sky.params[1].w, 2.0, "AtmoSunIntensity defaults to 2.0");
        assert_eq!(sky.disc_right.w, 10.0, "MoonScale defaults to 10.0");
        assert!(sky.fog_colour.truncate().abs_diff_eq(Vec3::ONE, 1e-6));
        assert_eq!(clouds.cloud[0], Vec4::new(1.0, 0.2, -120.0, 2.0));
        assert_eq!(clouds.cloud[1], Vec4::new(1.0, 1.0, 1.0, 2.0));

        let (sky, clouds) = uniforms(&LevelLayout {
            has_atmo_data: true,
            has_cloud_data: true,
            ..LevelLayout::default()
        });
        assert_eq!((sky.params[0].z, sky.params[0].w), (0.0, 0.0), "both read as 0");
        assert_eq!(sky.params[1], Vec4::ZERO, "no scattering and a sun of intensity 0");
        assert_eq!(sky.disc_right.w, 10.0, "MoonScale is tested for, and keeps its default");
        assert!(sky.fog_colour.truncate().abs_diff_eq(Vec3::ONE, 1e-6));
        assert_eq!(clouds.cloud[0], Vec4::ZERO);
        assert_eq!(clouds.cloud[1], Vec4::ZERO);
    }

    #[test]
    fn moon_rotation_turns_the_disc_about_the_way_to_the_sun() {
        // dir = -sun = (1, 0, 0), side = Z x dir = (0, 1, 0), up = dir x side = (0, 0, 1).
        // At MoonRotation = +PI/2, `m * FromAxisAngle(dir, +PI/2)` gives row0 = -up = (0, 0, -1), row1 = +side = (0, 1, 0).
        let quarter_turn = |name: &str| (name == "MoonRotation").then(|| vec![std::f32::consts::FRAC_PI_2]);
        let (rot_sky, rot_clouds) = atmosphere_uniforms(&quarter_turn, Vec3::NEG_X, true);
        assert!(rot_sky.disc_right.truncate().abs_diff_eq(Vec3::NEG_Z, 1e-5));
        assert!(rot_sky.disc_up.truncate().abs_diff_eq(Vec3::Y, 1e-5));
        assert!(rot_clouds.unwrap().cloud[2].truncate().abs_diff_eq(Vec3::Y, 1e-5));
    }

    #[test]
    fn room_sky_fade_preserves_ots_and_outdoor_while_fading_tactical_rooms() {
        assert_eq!(room_sky_fade_out(false, 0.0), 0.0);
        assert_eq!(room_sky_fade_out(false, 0.5), 0.0);
        assert_eq!(room_sky_fade_out(false, 1.0), 0.0);

        assert_eq!(room_sky_fade_out(true, 0.0), 0.0);
        assert_eq!(room_sky_fade_out(true, ROOM_SKY_FADE_START), 0.0);
        let mid = room_sky_fade_out(true, 0.5 * (ROOM_SKY_FADE_START + ROOM_SKY_FADE_END));
        assert!((mid - 0.5).abs() < 1e-5, "midpoint smoothstep should be 0.5, got {mid}");
        assert_eq!(room_sky_fade_out(true, ROOM_SKY_FADE_END), 1.0);
        assert_eq!(room_sky_fade_out(true, 1.0), 1.0);
    }

    #[test]
    fn sync_room_sky_dome_clips_hides_in_tactical_and_stays_clean_when_unchanged() {
        use crate::camera::projection::SplitBlend;
        use crate::render::material::sky::DaoCloudsParams;
        use crate::render::render_path::AreaLayout;
        use paragon_assets::LevelLayout;

        let mut app = App::new();
        app.add_plugins(bevy::asset::AssetPlugin::default())
            .init_asset::<DaoSky>()
            .init_asset::<DaoClouds>()
            .insert_resource(AreaLayout(Some(LevelLayout {
                chunked: false,
                sky_dome: "sb_day".to_owned(),
                ..LevelLayout::default()
            })))
            .insert_resource(SplitBlend(0.0))
            .add_systems(Update, sync_room_sky_dome);

        let dome = app.world_mut().spawn((SkyDome, Visibility::Inherited)).id();
        let sky_handle = app.world_mut().resource_mut::<Assets<DaoSky>>().add(DaoSky {
            params: DaoSkyParams::default(),
            disc: Handle::default(),
            order: 0.0,
            state: crate::render::state::Draw::opaque(),
        });
        let cloud_handle = app.world_mut().resource_mut::<Assets<DaoClouds>>().add(DaoClouds {
            params: DaoCloudsParams::default(),
            texture_a: Handle::default(),
            texture_b: Handle::default(),
            perlin: Handle::default(),
            order: 0.0,
            state: crate::render::state::Draw::opaque(),
        });

        // Initial room-level close view: clips below horizon, stays visible.
        app.update();
        assert_eq!(*app.world().get::<Visibility>(dome).unwrap(), Visibility::Inherited);
        let sky = app.world().resource::<Assets<DaoSky>>().get(&sky_handle).unwrap();
        let cloud = app.world().resource::<Assets<DaoClouds>>().get(&cloud_handle).unwrap();
        assert_eq!(sky.params.fog.y, 1.0);
        assert_eq!(sky.params.params[4].y, 0.0);
        assert_eq!(cloud.params.sky.fog.y, 1.0);
        assert_eq!(cloud.params.sky.params[4].y, 0.0);

        // Steady frame must not dirty sky or cloud material assets.
        app.world_mut().resource_mut::<Messages<AssetEvent<DaoSky>>>().clear();
        app.world_mut()
            .resource_mut::<Messages<AssetEvent<DaoClouds>>>()
            .clear();
        app.update();
        assert_eq!(
            app.world()
                .resource::<Messages<AssetEvent<DaoSky>>>()
                .iter_current_update_messages()
                .filter(|e| matches!(e, AssetEvent::Modified { .. }))
                .count(),
            0
        );
        assert_eq!(
            app.world()
                .resource::<Messages<AssetEvent<DaoClouds>>>()
                .iter_current_update_messages()
                .filter(|e| matches!(e, AssetEvent::Modified { .. }))
                .count(),
            0
        );

        // Tactical elevation fades out and hides SkyDome.
        app.world_mut().resource_mut::<SplitBlend>().0 = 1.0;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(dome).unwrap(), Visibility::Hidden);
        assert_eq!(
            app.world()
                .resource::<Assets<DaoSky>>()
                .get(&sky_handle)
                .unwrap()
                .params
                .params[4]
                .y,
            1.0
        );

        // Returning to close view restores visibility cleanly.
        app.world_mut().resource_mut::<SplitBlend>().0 = 0.1;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(dome).unwrap(), Visibility::Inherited);
        assert_eq!(
            app.world()
                .resource::<Assets<DaoSky>>()
                .get(&sky_handle)
                .unwrap()
                .params
                .params[4]
                .y,
            0.0
        );

        // Switching to a chunked outdoor level disables horizon clipping and tactical hiding.
        app.world_mut().resource_mut::<AreaLayout>().0 = Some(LevelLayout {
            chunked: true,
            sky_dome: "sb_day".to_owned(),
            ..LevelLayout::default()
        });
        app.world_mut().resource_mut::<SplitBlend>().0 = 1.0;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(dome).unwrap(), Visibility::Inherited);
        let sky = app.world().resource::<Assets<DaoSky>>().get(&sky_handle).unwrap();
        assert_eq!(sky.params.fog.y, 0.0);
        assert_eq!(sky.params.params[4].y, 0.0);
    }
}
