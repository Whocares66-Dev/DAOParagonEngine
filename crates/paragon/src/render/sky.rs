//! A level's sky dome (issue #25): its model, drawn by Sky.mat's ported shader
//! (`shaders/dao_sky.wesl`, material.rs's DaoSky) and kept about the eye as Sky.vsh puts it, at
//! the camera's place, very large.

use crate::render::lights::uniform_rgb_in_mode;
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
        if matches!(name, "AtmoSunColor" | "AtmoFogColor" | "CloudColor")
            && let Some(rgb) = values.first_chunk_mut::<3>()
        {
            *rgb = uniform_rgb_in_mode(Vec3::from_array(*rgb), vanilla_gamma).to_array();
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
    for mut dome in &mut domes {
        dome.translation = Vec3::new(eye.x, -eye.z, eye.y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sky_sun_is_decoded_before_intensity_and_cloud_range_stays_scalar() {
        let value = |name: &str| match name {
            "AtmoSunColor" | "AtmoFogColor" | "CloudColor" => Some(vec![0.5, 0.25, 2.0]),
            "AtmoSunIntensity" | "CloudRangeMultiplier2" => Some(vec![0.5]),
            _ => None,
        };
        let (legacy, legacy_clouds) = atmosphere_uniforms(&value, Vec3::NEG_Z, true, true);
        let (hdr, hdr_clouds) = atmosphere_uniforms(&value, Vec3::NEG_Z, true, false);
        let sun = |sky: DaoSkyParams| Vec3::new(sky.params[1].w, sky.params[2].w, sky.params[3].w);
        assert_eq!(sun(legacy), Vec3::new(0.25, 0.125, 1.0));
        assert!(sun(hdr).abs_diff_eq(Vec3::new(0.10702057, 0.025438045, 2.476923), 1e-6));
        assert_eq!(hdr.fog_colour.w, legacy.fog_colour.w);
        assert_eq!(legacy_clouds.unwrap().cloud[1], Vec4::new(0.5, 0.25, 2.0, 0.5));
        assert!(hdr_clouds.unwrap().cloud[1].abs_diff_eq(hdr.fog_colour.truncate().extend(0.5), 1e-6));
    }
}
