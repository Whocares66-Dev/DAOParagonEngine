use crate::world::level::loader::Loader;
use crate::world::level::material_object::MaterialObject;
use bevy::prelude::*;

/// Returns `true` when a `Sky.mat` material object renders a daytime solar celestial body
/// (`sky.psh` with a `*sun*` `CelestialBody` texture such as `DefaultSun.dds`), rejecting night
/// moons (omitted `CelestialBody` / `DefaultMoon.dds`) and Fade tears (`fadesky.psh` / `fx_sb_tear.dds`).
pub(crate) fn sky_material_has_sun(pixel_shader: &str, celestial_body: Option<&str>) -> bool {
    pixel_shader == "sky.psh" && celestial_body.is_some_and(|name| name.to_ascii_lowercase().contains("sun"))
}

impl Loader<'_> {
    /// A distortion surface (DADistortionMask.mat's Default semantic: DistortionGeom.vsh with DistortionGeom.psh,
    /// `shaders/dao_distortion.wesl` with `geometry` set): the surface draws the frame behind it offset by its normal
    /// map. Its parameters over DistortionParams' defaults (magnitude 5, invert 1, fade 50, fade multiplier 0).
    pub(in crate::world::level) fn distortion_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::distortion::DaoDistortion> {
        if let Some(found) = self.cache.distortions.get(key) {
            return found.clone();
        }
        let number = |name: &str, default: f32| {
            object
                .parameters
                .get(name)
                .and_then(|v| v.trim().trim_end_matches(['f', 'F']).parse::<f32>().ok())
                .unwrap_or(default)
        };
        let normal = object
            .texture("mml_tdistortion")
            .and_then(|name| self.object_image(object, "mml_tdistortion", name))
            .unwrap_or_else(|| self.defaults.gray50.clone());
        let modifiers = object
            .texture("mml_tdistortionmodifiers")
            .and_then(|name| self.object_image(object, "mml_tdistortionmodifiers", name))
            .unwrap_or_else(|| self.defaults.white.clone());
        let handle = self
            .distortions
            .add(crate::render::material::distortion::DaoDistortion {
                params: crate::render::material::distortion::DaoDistortionParams {
                    params: Vec4::new(
                        number("mml_fdistortion_magnitude", 5.0),
                        number("mml_fdistortion_invert", 1.0),
                        number("mml_fdistortion_fade_distance", 50.0).max(1e-3),
                        number("mml_fdistortion_fade_multiplier", 0.0),
                    ),
                    contact_sheet: Vec4::ZERO,
                },
                distortion: normal,
                modifiers,
                kind: crate::render::material::distortion::DistortionKind::Geometry,
            });
        self.cache.distortions.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A sky dome's sky (Sky.psh, `shaders/dao_sky.wesl`): the area's sky constants and the
    /// object's celestial disc.
    pub(super) fn sky_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::sky::DaoSky> {
        if sky_material_has_sun(&object.pixel_shader, object.texture("celestialbody")) {
            self.look.sky_has_sun = true;
        }
        if let Some(found) = self.cache.skies.get(key) {
            return found.clone();
        }
        // Sky.sta: smpCelestialBody is TEXADD_BORDER, border colour 0 (transparent black), so nothing of the disc lies
        // past its picture (main.rs asks the device for wgpu's border addressing).
        let disc = object
            .texture("celestialbody")
            .and_then(|name| self.object_image(object, "celestialbody", name))
            // Sky.mat's CelestialBody default is DefaultMoon (defaultmoon.dds, textures.erf).
            .or_else(|| self.object_image(object, "celestialbody", "defaultmoon"))
            .unwrap_or_else(|| self.defaults.black.clone());
        let mut params = self.look.sky.unwrap_or_default();
        params.disc_toward.w = f32::from(object.pixel_shader == "fadesky.psh");
        if let Some(sky) = self.look.sky.as_mut() {
            sky.disc_toward.w = params.disc_toward.w;
        }
        // Both Sky.mat and Clouds.mat live in `SkyDome` at the camera's origin; step the sky 1m earlier so the opaque
        // sky pass always draws beneath the alpha-blended clouds (and before every other transparent object).
        let order = object.orders.base - 1.0;
        let handle = self.skies.add(crate::render::material::sky::DaoSky {
            params,
            disc,
            order,
            state: object.draw,
        });
        self.cache.skies.insert(key.to_owned(), handle.clone());
        handle
    }

    /// A sky dome's clouds (Clouds.psh, `shaders/dao_clouds.wesl`): the area's clouds and sky, the
    /// object's three textures and opacity.
    pub(super) fn clouds_material(
        &mut self,
        key: &str,
        object: &MaterialObject,
    ) -> Handle<crate::render::material::sky::DaoClouds> {
        if let Some(found) = self.cache.clouds.get(key) {
            return found.clone();
        }
        let texture = |slot: &str, this: &mut Self| {
            object
                .texture(slot)
                .and_then(|name| this.object_image(object, slot, name))
                .unwrap_or_else(|| this.defaults.black.clone())
        };
        let texture_a = texture("skytexturea", self);
        let texture_b = texture("skytextureb", self);
        let perlin = texture("perlinnoise", self);
        let opacity = object
            .parameters
            .get("mml_fopacitymultiplier")
            .and_then(|v| v.split_whitespace().next()?.parse().ok())
            .unwrap_or(1.0);
        let mut params = self.look.clouds.unwrap_or_default();
        params.opacity.x = opacity;
        params.opacity.y = f32::from(object.pixel_shader == "fadeclouds.psh");
        if let Some(clouds) = self.look.clouds.as_mut() {
            clouds.opacity.x = params.opacity.x;
            clouds.opacity.y = params.opacity.y;
        }
        let order = object.orders.base;
        let state = object.draw;
        let handle = self.clouds.add(crate::render::material::sky::DaoClouds {
            params,
            texture_a,
            texture_b,
            perlin,
            order,
            state,
        });
        self.cache.clouds.insert(key.to_owned(), handle.clone());
        handle
    }
}
