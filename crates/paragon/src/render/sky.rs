//! A level's sky dome (issue #25): its model, drawn by Sky.mat's ported shader
//! (`shaders/dao_sky.wesl`, material.rs's DaoSky) and kept about the eye as Sky.vsh puts it, at
//! the camera's place, very large.

use crate::render::frame_space::srgb_to_linear_rgb;
use crate::render::material::sky::{DaoCloudsParams, DaoSkyParams, clouds_params, sky_params};
use bevy::prelude::*;

/// Decode authored colours before the atmosphere packs them with scattering terms or scales the sun by intensity.
pub(crate) fn atmosphere_uniforms(
    value: &dyn Fn(&str) -> Option<Vec<f32>>,
    sun: Vec3,
    has_dome: bool,
    vanilla_gamma: bool,
) -> (DaoSkyParams, Option<DaoCloudsParams>) {
    let values = |name: &str| {
        let mut values = value(name)?;
        if !vanilla_gamma
            && matches!(name, "AtmoSunColor" | "AtmoFogColor" | "CloudColor")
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

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, follow_eye.before(TransformSystems::Propagate));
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
    fn sky_sun_is_decoded_before_intensity_and_cloud_range_stays_scalar() {
        let authored = Vec3::new(0.5, 0.25, 2.0);
        let value = |name: &str| match name {
            "AtmoSunColor" | "AtmoFogColor" | "CloudColor" => Some(authored.to_array().to_vec()),
            "AtmoSunIntensity" | "CloudRangeMultiplier2" => Some(vec![0.5]),
            _ => None,
        };
        let (legacy, legacy_clouds) = atmosphere_uniforms(&value, Vec3::NEG_Z, true, true);
        let (hdr, hdr_clouds) = atmosphere_uniforms(&value, Vec3::NEG_Z, true, false);
        let sun = |sky: DaoSkyParams| Vec3::new(sky.params[1].w, sky.params[2].w, sky.params[3].w);
        let linear = srgb_to_linear_rgb(authored);
        assert_eq!(sun(legacy), authored * 0.5);
        assert_eq!(sun(hdr), linear * 0.5);
        assert_eq!(legacy.fog_colour, authored.extend(1.0));
        assert_eq!(hdr.fog_colour, linear.extend(1.0));
        assert_eq!(legacy_clouds.unwrap().cloud[1], authored.extend(0.5));
        assert_eq!(hdr_clouds.unwrap().cloud[1], linear.extend(0.5));
    }
}
