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
//! what the device does: byte `i` becomes `ramp[i] >> 8`. On the enhanced path the frame holds display-referred linear
//! values: the ramp is applied to their sRGB encoding, without the truncation. The option is the player's, not part of the
//! vanilla look, so both paths have it.

use crate::render::frame::GameFrameEffects;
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
#[derive(Component, ExtractComponent, Clone, Copy, PartialEq, ShaderType, Default)]
#[extract_app(RenderApp)]
pub struct DisplayGamma {
    /// 1 / gamma.
    pub inverse_gamma: f32,
    /// 1 where the frame holds linear values (the enhanced path), 0 where it holds the game's gamma values.
    pub linear: u32,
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

/// The ramp on the game's camera, on either path, while the gamma is not 1.
fn give_cameras_the_ramp(
    option: Res<GammaOption>,
    cameras: Query<(Entity, Has<GameFrameEffects>, Option<&DisplayGamma>), With<PathCamera>>,
    mut commands: Commands,
) {
    for (camera, vanilla, have) in &cameras {
        let want = ((option.0 - 1.0).abs() > 1e-6 && option.0 > 0.0).then(|| DisplayGamma {
            inverse_gamma: 1.0 / option.0,
            linear: u32::from(!vanilla),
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
    fn the_default_slider_is_gamma_one() {
        assert_eq!(gamma_of_slider(0.5), 1.0);
    }

    #[test]
    fn the_slider_runs_from_a_half_to_three() {
        assert_eq!(gamma_of_slider(0.0), 0.5);
        assert_eq!(gamma_of_slider(1.0), 3.0);
        assert!(gamma_of_slider(0.25) < 1.0);
    }
}
