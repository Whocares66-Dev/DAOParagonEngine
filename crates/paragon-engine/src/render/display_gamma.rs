//! The Gamma option: the game's display gamma ramp (`GraphicsDriver::ApplyBrightnessContrastGamma`, 0x0053AB10, DAOLib
//! notes' render-79). `EclipseGame::Update` (0x00412F1B) calls it with brightness 0, contrast 0 and `CClientOptions::
//! GetGamma` (0x005DDB00) whenever the option changed (the byte +0xCE); it builds one 256-entry table for the three
//! channels (the rule is `paragon_core::rendering::display_gamma::apply_brightness_contrast_gamma`), and hands it to
//! the device (`SetGammaRamp`, 0x00869C30), which acts on the whole presented picture: the interface and the movies
//! too, after every frame effect, as the last thing before present.
//!
//! The option's slider value x (VideoOptions.Gamma, 0 to 1, 0.5 by default) is the gamma `GetGamma` gives: x + 0.5
//! where x is under 0.5 (0x00AE7104), else (x - 0.5) * 4 + 1 (0x00AF0C88, 0x00AE70F8, 0x00ADE218). At the default that
//! is 1. SDR skips this pass at the default. HDR bypasses the byte lookup at the default
//! and bounds any overshoot from sharpening and dithering before presenting the float frame.
//!
//! Here (frame_space.rs has the whole order of the frame): after Bevy's UI pass (the Bink movies and the stand-ins are
//! its nodes), after the interface's movies (gui.rs, which orders itself between them) and before the blit to the
//! window, a fullscreen pass over the camera's frame. On the vanilla path the frame is the 8-bit gamma-space one, and
//! the shader does what the device does: byte `i` becomes `ramp[i] >> 8`. On the linear path the pass encodes RGB
//! before the ramp lookup and decodes the result for the final blit.

use crate::render::hdr_output::HdrOutputState;
use crate::render::render_path::PathCamera;
use bevy::core_pipeline::fullscreen_material::{FullscreenMaterial, FullscreenMaterialPlugin};
use bevy::core_pipeline::upscaling::upscaling;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::extract_component::ExtractComponent;
use bevy::render::render_resource::ShaderType;
use bevy::shader::ShaderRef;
use bevy::ui_render::ui_pass;
use paragon_core::rendering::display_gamma::{RAMP_LEN, apply_brightness_contrast_gamma};

const GAMMA_SHADER_PATH: &str = "embedded://paragon_engine/render/shaders/dao_display_gamma.wesl";

/// The gamma `GetGamma` gives for the option now; 1 is the identity.
#[derive(Resource, Clone, Copy, PartialEq)]
pub struct GammaOption(pub f32);

impl Default for GammaOption {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The final display pass, present for a non-default ramp or an HDR drawable.
#[derive(Component, ExtractComponent, Clone, Copy, PartialEq, ShaderType, Debug)]
#[extract_app(RenderApp)]
pub struct DisplayGamma {
    /// The ramp's entries four to a vector (a uniform array's elements are 16 bytes apart): entry i is `ramp[i / 4][i %
    /// 4]`.
    pub ramp: [UVec4; RAMP_LEN / 4],
    peak: f32,
    apply_ramp: u32,
    reference_white: f32,
    hdr: u32,
}

impl DisplayGamma {
    /// The ramp `apply_brightness_contrast_gamma` builds for the gamma, as the shader reads it.
    pub fn of_gamma(gamma: f32) -> Self {
        let entries = apply_brightness_contrast_gamma(gamma);
        Self {
            peak: 1.0,
            reference_white: 1.0,
            hdr: 0,
            apply_ramp: u32::from((gamma - 1.0).abs() > 1e-6),
            ramp: std::array::from_fn(|i| UVec4::from_array(std::array::from_fn(|j| u32::from(entries[i * 4 + j])))),
        }
    }
}

impl Default for DisplayGamma {
    fn default() -> Self {
        Self::of_gamma(1.0)
    }
}

impl FullscreenMaterial for DisplayGamma {
    fn fragment_shader() -> ShaderRef {
        GAMMA_SHADER_PATH.into()
    }

    fn schedule_configs(
        system: bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem>,
    ) -> bevy::ecs::schedule::ScheduleConfigs<bevy::ecs::system::BoxedSystem> {
        // Not in PostProcess: ui_pass runs after that set.
        system.after(ui_pass).before(upscaling)
    }
}

pub struct DisplayGammaPlugin;

impl Plugin for DisplayGammaPlugin {
    fn build(&self, app: &mut App) {
        bevy::asset::embedded_asset!(app, "shaders/dao_display_gamma.wesl");
        app.init_resource::<GammaOption>()
            .init_resource::<HdrOutputState>()
            .add_plugins(FullscreenMaterialPlugin::<DisplayGamma>::default())
            .add_systems(Update, give_cameras_the_ramp);
    }
}

/// The ramp on the game's camera, while the gamma is not 1: what `D3DGraphicsDriver::SetGammaRamp` (0x00869C30) hands
/// the device, which keeps it on the whole presented picture until it is set again; with no camera (no device) nothing.
pub fn give_cameras_the_ramp(
    option: Res<GammaOption>,
    output: Res<HdrOutputState>,
    cameras: Query<(Entity, Option<&DisplayGamma>), With<PathCamera>>,
    added_cameras: Query<(), Added<PathCamera>>,
    mut commands: Commands,
) {
    if !option.is_changed() && added_cameras.is_empty() && !output.is_changed() {
        return;
    }
    let ramp = (option.0 - 1.0).abs() > 1e-6 && option.0 > 0.0;
    let want = (ramp || output.is_active()).then(|| DisplayGamma {
        peak: output.effective_peak(),
        reference_white: output.sdr_reference_white(),
        hdr: u32::from(output.is_active()),
        ..DisplayGamma::of_gamma(if ramp { option.0 } else { 1.0 })
    });
    for (camera, have) in &cameras {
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
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::app::screenshot::gamma_of_slider;

    /// The ramp on the game's camera after a frame; none where the picture is left as it is.
    fn ramp_after_a_frame(app: &mut App, camera: Entity) -> Option<DisplayGamma> {
        app.update();
        app.world().get::<DisplayGamma>(camera).copied()
    }

    /// `EclipseGame::Update` (0x00412EE5 to 0x00412F1B): a changed gamma option is applied in the frame, with
    /// brightness 0 and contrast 0 the ramp being the power 1 / `GetGamma` (0x005DDB00) alone, and each later change is
    /// applied in its turn; the gamma 1 of the default slider is the identity ramp, the picture as it is.
    #[test]
    fn a_changed_gamma_option_is_applied_in_the_frame_and_gamma_one_leaves_the_picture() {
        let mut app = App::new();
        app.init_resource::<GammaOption>()
            .init_resource::<HdrOutputState>()
            .add_systems(Update, give_cameras_the_ramp);
        let camera = app.world_mut().spawn(PathCamera).id();
        // The default: gamma 1, no ramp.
        assert_eq!(ramp_after_a_frame(&mut app, camera), None);
        // The slider at its top is gamma 3.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(1.0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(3.0)));
        // Unchanged, the ramp stands.
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(3.0)));
        // The slider at its bottom is gamma 0.5.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(0.0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(0.5)));
        // Back at the default the picture is as it is.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(0.5);
        assert_eq!(ramp_after_a_frame(&mut app, camera), None);
    }

    #[test]
    fn hdr_at_default_gamma_skips_the_byte_ramp_and_tracks_headroom() {
        let mut app = App::new();
        app.init_resource::<GammaOption>()
            .insert_resource(crate::render::hdr_output::tests::hdr_state(3.0, 200.0))
            .add_systems(Update, give_cameras_the_ramp);
        let camera = app.world_mut().spawn(PathCamera).id();
        let pass = ramp_after_a_frame(&mut app, camera).unwrap();
        assert_eq!(
            (pass.peak, pass.apply_ramp, pass.reference_white, pass.hdr),
            (3.0, 0, 2.5, 1)
        );
        app.insert_resource(GammaOption(1.4));
        let pass = ramp_after_a_frame(&mut app, camera).unwrap();
        assert_eq!((pass.apply_ramp, pass.reference_white, pass.hdr), (1, 2.5, 1));
        app.insert_resource(GammaOption::default());
        app.insert_resource(HdrOutputState::default());
        assert_eq!(ramp_after_a_frame(&mut app, camera), None);
    }

    #[test]
    fn with_no_device_nothing_is_set() {
        // SetGammaRamp: device at +0x100 null skips the call.
        let mut world = World::new();
        world.insert_resource(GammaOption(2.0));
        world.init_resource::<HdrOutputState>();
        world.spawn_empty();
        world.run_system_once(give_cameras_the_ramp).unwrap();
        assert_eq!(world.query::<&DisplayGamma>().iter(&world).count(), 0);
    }

    /// The camera's table holds `apply_brightness_contrast_gamma`'s entry i at `ramp[i / 4][i % 4]`, where the shader
    /// reads it.
    #[test]
    fn the_table_holds_each_entry_where_the_shader_reads_it() {
        let entries = apply_brightness_contrast_gamma(2.0);
        let table = DisplayGamma::of_gamma(2.0);
        for (i, entry) in entries.iter().enumerate() {
            assert_eq!(table.ramp[i / 4][i % 4], u32::from(*entry), "entry {i}");
        }
    }

    #[test]
    fn the_linear_frame_routes_all_three_channels_through_the_uncalibrated_display_ramp() {
        use crate::render::shader_validation::{check_constants, link_shader};

        let shader = include_str!("shaders/dao_display_gamma.wesl");
        let m = link_shader("dao_display_gamma.wesl", shader, &[]);
        let calls = m.call_list("fragment");
        assert_eq!(m.call_count("fragment", "shown"), 3);
        let enc = calls.iter().position(|&c| c == "iec_linear_to_srgb").unwrap();
        let shown_pos = calls.iter().position(|&c| c == "shown").unwrap();
        let dec = calls.iter().position(|&c| c == "iec_srgb_to_linear").unwrap();
        assert!(enc < shown_pos && shown_pos < dec);

        // 0x0053AC2A..0x0053AC32: one table for R/G/B, reading `ramp[i >> 2][i & 3] >> 8`, clamped at 255.
        let packed = DisplayGamma::of_gamma(2.0)
            .ramp
            .iter()
            .map(|v| format!("vec4u({}u,{}u,{}u,{}u)", v.x, v.y, v.z, v.w))
            .collect::<Vec<_>>()
            .join(",");
        let shown = crate::render::shader_fn_body(shader, "shown")
            .split_once('{')
            .unwrap()
            .1
            .replace("gamma.ramp", "ramp")
            .replace("return ", "let result = ");
        for byte in [0u32, 64, 128, 255, 300] {
            let want = f32::from(apply_brightness_contrast_gamma(2.0)[byte.min(255) as usize] >> 8) / 255.0;
            check_constants(&format!(
                "const ramp = array<vec4u, 64>({packed}); const byte = {byte}u; {shown} const_assert abs(result - {want:?}) < 1e-6;"
            ));
        }
        let common = include_str!("shaders/dao_common.wesl");
        let enc_body = crate::render::shader_fn_body(common, "iec_linear_to_srgb")
            .split_once('{')
            .unwrap()
            .1
            .replace("return ", "let srgb = ");
        let byte_line = crate::render::shader_fn_body(shader, "fragment")
            .lines()
            .find(|l| l.trim_start().starts_with("let byte ="))
            .unwrap()
            .replace("iec_linear_to_srgb(colour.rgb)", "srgb");
        check_constants(&format!(
            "const c = vec3f(0.0, 0.21404114, 1.5); {enc_body} {byte_line} const_assert all(byte == vec3u(0u, 128u, 255u));"
        ));
    }
}
