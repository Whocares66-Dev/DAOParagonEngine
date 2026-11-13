//! The Gamma option: the game's display gamma ramp (`GraphicsDriver::ApplyBrightnessContrastGamma`, 0x0053AB10, DAOLib
//! notes' render-79). `EclipseGame::Update` (0x00412F1B) calls it with brightness 0, contrast 0 and `CClientOptions::
//! GetGamma` (0x005DDB00) whenever the option changed (the byte +0xCE); it builds one 256-entry table for the three
//! channels, entry i = trunc(65535 * pow(i / 255, 1 / gamma)) (brightness 0 and tan(pi / 4) = 1 leave the rest as it is),
//! and hands it to the device (`SetGammaRamp`, 0x00869C30), which acts on the whole presented picture: the interface and
//! the movies too, after every frame effect, as the last thing before present.
//!
//! The option's slider value x (VideoOptions.Gamma, 0 to 1, 0.5 by default) is the gamma `GetGamma` gives: x + 0.5 where x
//! is under 0.5 (0x00AE7104), else (x - 0.5) * 4 + 1 (0x00AF0C88, 0x00AE70F8, 0x00ADE218). At the default that is 1, a ramp
//! that is the identity, and the camera has no [`DisplayGamma`] then, so no pass is made: the picture is the same as
//! without this.
//!
//! Here (frame_space.rs has the whole order of the frame): after Bevy's UI pass (the Bink movies and the stand-ins are its
//! nodes), after the interface's movies (gui.rs, which orders itself between them) and before the blit to the window, a
//! fullscreen pass over the camera's frame. On the vanilla path the frame is the 8-bit gamma-space one, and the shader does
//! what the device does: byte `i` becomes `ramp[i] >> 8`. The option is the player's, not part of the vanilla look.

use crate::render::render_path::PathCamera;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::upscaling::upscaling;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;
use bevy::ui_render::ui_pass;

/// The gamma `GetGamma` gives for the option now; 1 is the identity.
#[derive(Resource, Clone, Copy, PartialEq)]
pub struct GammaOption(pub f32);

impl Default for GammaOption {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The ramp on a camera, present only while the gamma is not 1.
#[derive(Component, ExtractComponent, Clone, Copy, PartialEq, ShaderType, Default, Debug)]
#[extract_app(RenderApp)]
pub struct DisplayGamma {
    /// 1 / gamma.
    pub inverse_gamma: f32,
}

impl FullscreenMaterial for DisplayGamma {
    fn fragment_shader() -> ShaderRef {
        "embedded://paragon/render/shaders/dao_display_gamma.wesl".into()
    }

    fn schedule_configs(
        system: bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem>,
    ) -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem> {
        // Not in PostProcess: ui_pass runs after that set.
        system.after(ui_pass).before(upscaling)
    }
}

/// `CClientOptions::GetGamma` (0x005DDB00): the option's slider value as the gamma.
#[cfg_attr(not(feature = "gui"), allow(dead_code))]
pub fn gamma_of_slider(x: f32) -> f32 {
    if x < 0.5 { x + 0.5 } else { (x - 0.5) * 4.0 + 1.0 }
}

pub struct DisplayGammaPlugin;

impl Plugin for DisplayGammaPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/dao_display_gamma.wesl");
        app.init_resource::<GammaOption>()
            .add_plugins(FullscreenMaterialPlugin::<DisplayGamma>::default())
            .add_systems(Update, give_cameras_the_ramp);
    }
}

/// The ramp on the game's camera, while the gamma is not 1: what `D3DGraphicsDriver::SetGammaRamp` (0x00869C30) hands
/// the device, which keeps it on the whole presented picture until it is set again; with no camera (no device) nothing.
pub fn give_cameras_the_ramp(
    option: Res<GammaOption>,
    cameras: Query<(Entity, Option<&DisplayGamma>), With<PathCamera>>,
    mut commands: Commands,
) {
    for (camera, have) in &cameras {
        let want = ((option.0 - 1.0).abs() > 1e-6 && option.0 > 0.0).then(|| DisplayGamma {
            inverse_gamma: 1.0 / option.0,
        });
        match (want, have.copied()) {
            (Some(want), have) if have != Some(want) => {
                commands.entity(camera).insert(want);
            }
            (None, Some(_)) => {
                commands.entity(camera).remove::<DisplayGamma>();
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_runs_from_a_half_to_three_through_gamma_one_at_its_default() {
        assert_eq!(gamma_of_slider(0.5), 1.0);
        assert_eq!(gamma_of_slider(0.0), 0.5);
        assert_eq!(gamma_of_slider(1.0), 3.0);
        assert!(gamma_of_slider(0.25) < 1.0);
    }

    /// The ramp on the game's camera after a frame, as 1 / gamma; none where the picture is left as it is.
    fn ramp_after_a_frame(app: &mut App, camera: Entity) -> Option<f32> {
        app.update();
        app.world().get::<DisplayGamma>(camera).map(|g| g.inverse_gamma)
    }

    /// `EclipseGame::Update` (0x00412EE5 to 0x00412F1B): a changed gamma option is applied in the frame, with brightness 0
    /// and contrast 0 the ramp being the power 1 / `GetGamma` (0x005DDB00) alone, and each later change is applied in its
    /// turn; the gamma 1 of the default slider is the identity ramp, the picture as it is.
    #[test]
    fn a_changed_gamma_option_is_applied_in_the_frame_and_gamma_one_leaves_the_picture() {
        let mut app = App::new();
        app.init_resource::<GammaOption>()
            .add_systems(Update, give_cameras_the_ramp);
        let camera = app.world_mut().spawn(PathCamera).id();
        // The default: gamma 1, no ramp.
        assert_eq!(ramp_after_a_frame(&mut app, camera), None);
        // The slider at its top is gamma 3.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(1.0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(1.0 / 3.0));
        // Unchanged, the ramp stands.
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(1.0 / 3.0));
        // The slider at its bottom is gamma 0.5.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(0.0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(2.0));
        // Back at the default the picture is as it is.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(0.5);
        assert_eq!(ramp_after_a_frame(&mut app, camera), None);
    }

    use bevy::ecs::system::RunSystemOnce;

    fn world_with(gamma: f32) -> World {
        let mut world = World::new();
        world.insert_resource(GammaOption(gamma));
        world
    }

    fn run(world: &mut World) {
        world.run_system_once(give_cameras_the_ramp).unwrap();
    }

    fn ramps(world: &mut World) -> Vec<DisplayGamma> {
        world.query::<&DisplayGamma>().iter(world).copied().collect()
    }

    #[test]
    fn with_no_device_nothing_is_set() {
        // SetGammaRamp: device at +0x100 null skips the call.
        let mut world = world_with(2.0);
        let other = world.spawn_empty().id();
        run(&mut world);
        assert!(ramps(&mut world).is_empty());
        assert!(world.get::<DisplayGamma>(other).is_none());
    }

    #[test]
    fn the_ramp_is_handed_to_the_device_as_given() {
        let mut world = world_with(2.0);
        let camera = world.spawn(PathCamera).id();
        run(&mut world);
        assert_eq!(
            world.get::<DisplayGamma>(camera).copied(),
            Some(DisplayGamma { inverse_gamma: 0.5 })
        );
    }

    #[test]
    fn the_three_channels_go_through_the_one_ramp_uncalibrated() {
        // The caller passes one table for red, green and blue; the device shows ramp[i] >> 8 (flags 0, no calibration).
        let shader = include_str!("shaders/dao_display_gamma.wesl");
        assert!(shader.contains("pow(byte / 255.0, vec3<f32>(gamma.inverse_gamma)) * 65535.0"));
        assert!(shader.contains("floor(ramp / 256.0) / 255.0"));
    }

    #[test]
    fn gamma_one_is_the_identity_so_no_pass_is_made() {
        // 65535 * i / 255 = 257 * i, and 257 * i >> 8 = i.
        for i in 0u32..=255 {
            assert_eq!((65535 * i / 255) >> 8, i);
        }
        let mut world = world_with(1.0);
        world.spawn(PathCamera);
        run(&mut world);
        assert!(ramps(&mut world).is_empty());
    }

    #[test]
    fn the_ramp_stays_until_it_is_set_again() {
        let mut world = world_with(2.0);
        let camera = world.spawn(PathCamera).id();
        run(&mut world);
        run(&mut world);
        assert_eq!(
            world.get::<DisplayGamma>(camera).copied(),
            Some(DisplayGamma { inverse_gamma: 0.5 })
        );
        world.insert_resource(GammaOption(0.5));
        run(&mut world);
        assert_eq!(
            world.get::<DisplayGamma>(camera).copied(),
            Some(DisplayGamma { inverse_gamma: 2.0 })
        );
        world.insert_resource(GammaOption(1.0));
        run(&mut world);
        assert!(world.get::<DisplayGamma>(camera).is_none());
    }
}
