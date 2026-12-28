//! The Gamma option: the game's display gamma ramp (`GraphicsDriver::ApplyBrightnessContrastGamma`, 0x0053AB10, DAOLib
//! notes' render-79). `EclipseGame::Update` (0x00412F1B) calls it with brightness 0, contrast 0 and `CClientOptions::
//! GetGamma` (0x005DDB00) whenever the option changed (the byte +0xCE); it builds one 256-entry table for the three
//! channels (the rule is `paragon_core::rendering::display_gamma::apply_brightness_contrast_gamma`), and hands it to
//! the device (`SetGammaRamp`, 0x00869C30), which acts on the whole presented picture: the interface and the movies
//! too, after every frame effect, as the last thing before present.
//!
//! The option's slider value x (VideoOptions.Gamma, 0 to 1, 0.5 by default) is the gamma `GetGamma` gives: x + 0.5
//! where x is under 0.5 (0x00AE7104), else (x - 0.5) * 4 + 1 (0x00AF0C88, 0x00AE70F8, 0x00ADE218). At the default that
//! is 1 (`apply_ramp == 0`). This pass runs on every game camera right before the swapchain blit:
//! - In SDR, it smoothly interpolates the 16-bit gamma ramp (when non-default) and applies final-stage IGN TPDF
//!   (`±1/255`) dithering in IEC sRGB space after SMAA, CAS, and UI (replacing Bevy's early RPDF tonemapping dither).
//! - In HDR, it skips 8-bit SDR dithering, interpolates the ramp when non-default, and bounds any overshoot from
//!   sharpening before presenting the float frame.
//!
//! Here (frame_space.rs has the whole order of the frame): after Bevy's UI pass (the Bink movies and the stand-ins are
//! its nodes), after the interface's movies (gui.rs, which orders itself between them) and before the blit to the
//! window, a fullscreen pass over the camera's frame.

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

/// The final display pass, attached to every game camera for SDR TPDF dithering, optional gamma ramp, or HDR output.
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

/// Keeps [`DisplayGamma`] synced on every game camera (`PathCamera`): applies the `SetGammaRamp` (0x00869C30) curve
/// when gamma != 1, runs final-stage TPDF dithering in SDR, and bounds HDR headroom when HDR output is active.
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
    let want = DisplayGamma {
        peak: output.effective_peak(),
        reference_white: output.sdr_reference_white(),
        hdr: u32::from(output.is_active()),
        ..DisplayGamma::of_gamma(if ramp { option.0 } else { 1.0 })
    };
    for (camera, have) in &cameras {
        if have.copied() != Some(want) {
            commands.entity(camera).insert(want);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::app::screenshot::gamma_of_slider;

    /// The display pass on the game's camera after a frame.
    fn ramp_after_a_frame(app: &mut App, camera: Entity) -> Option<DisplayGamma> {
        app.update();
        app.world().get::<DisplayGamma>(camera).copied()
    }

    /// `EclipseGame::Update` (0x00412EE5 to 0x00412F1B): a changed gamma option is applied in the frame, with
    /// brightness 0 and contrast 0 the ramp being the power 1 / `GetGamma` (0x005DDB00) alone, and each later change is
    /// applied in its turn; at gamma 1, the pass stays active for SDR TPDF dithering with `apply_ramp == 0`.
    #[test]
    fn a_changed_gamma_option_is_applied_in_the_frame_and_gamma_one_disables_the_ramp() {
        let mut app = App::new();
        app.init_resource::<GammaOption>()
            .init_resource::<HdrOutputState>()
            .add_systems(Update, give_cameras_the_ramp);
        let camera = app.world_mut().spawn(PathCamera).id();
        // The default: gamma 1, pass attached for SDR dithering with ramp bypassed.
        let default_pass = DisplayGamma::of_gamma(1.0);
        assert_eq!(default_pass.apply_ramp, 0);
        assert_eq!(default_pass.hdr, 0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(default_pass));
        // The slider at its top is gamma 3.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(1.0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(3.0)));
        // Unchanged, the ramp stands.
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(3.0)));
        // The slider at its bottom is gamma 0.5.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(0.0);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(0.5)));
        // Back at the default the ramp turns off while SDR dithering remains active.
        app.world_mut().resource_mut::<GammaOption>().0 = gamma_of_slider(0.5);
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(default_pass));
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
        assert_eq!(ramp_after_a_frame(&mut app, camera), Some(DisplayGamma::of_gamma(1.0)));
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
    fn display_pass_interpolates_the_16bit_ramp_and_applies_sdr_tpdf_dithering() {
        use crate::render::shader_validation::{check_constants, link_shader};

        let shader = include_str!("shaders/dao_display_gamma.wesl");
        let m = link_shader("dao_display_gamma.wesl", shader, &[]);
        let calls = m.call_list("fragment");
        assert!(calls.contains(&"dither_sdr"));
        assert!(m.calls("dither_sdr", "remap_tpdf"));
        assert!(m.calls("dither_sdr", "interleaved_gradient_noise"));
        assert_eq!(m.call_count("fragment", "sample_ramp"), 3);
        let enc = calls.iter().position(|&c| c == "iec_linear_to_srgb").unwrap();
        let dither = calls.iter().position(|&c| c == "dither_sdr").unwrap();
        let last_dec = calls.iter().rposition(|&c| c == "iec_srgb_to_linear").unwrap();
        assert!(enc < dither && dither < last_dec);

        let body_of = |src: &str, name: &str| {
            crate::render::shader_fn_body(src, name)
                .split_once('{')
                .unwrap()
                .1
                .to_owned()
        };

        // Verify exact 16-bit ramp interpolation (no 8-bit truncation or staircase snapping).
        let entries = apply_brightness_contrast_gamma(2.0);
        let packed = DisplayGamma::of_gamma(2.0)
            .ramp
            .iter()
            .map(|v| format!("vec4u({}u,{}u,{}u,{}u)", v.x, v.y, v.z, v.w))
            .collect::<Vec<_>>()
            .join(",");
        let entry_expr = |arg: &str| {
            body_of(shader, "ramp_entry")
                .replace("gamma.ramp", "ramp")
                .replace("idx", &format!("idx_{arg}"))
                .replace("min(i, 255u)", &format!("min({arg}, 255u)"))
                .replace("return ", &format!("let val_{arg} = "))
        };
        let sample_body =
            body_of(shader, "sample_ramp").replace("return mix(ramp_entry(lo), ramp_entry(hi), fract(scaled));", "");
        for (srgb, want) in [
            (0.0_f32, 0.0_f32),
            (128.0 / 255.0, f32::from(entries[128]) / 65535.0),
            (
                128.5 / 255.0,
                0.5 * (f32::from(entries[128]) + f32::from(entries[129])) / 65535.0,
            ),
            (1.0, f32::from(entries[255]) / 65535.0),
            (1.5, f32::from(entries[255]) / 65535.0),
        ] {
            check_constants(&format!(
                "const ramp = array<vec4u, 64>({packed});
                 const srgb = {srgb:?};
                 {sample_body}
                 {}
                 {}
                 const result = mix(val_lo, val_hi, fract(scaled));
                 const_assert abs(result - {want:?}) < 1e-6;",
                entry_expr("lo"),
                entry_expr("hi"),
            ));
        }

        // Verify symmetric TPDF inverse CDF and exact black/white preservation.
        let remap_body = body_of(shader, "remap_tpdf").replace("return ", "let result = ");
        for (u, want) in [
            (0.0_f32, -1.0 / 255.0),
            (0.125, -0.5 / 255.0),
            (0.5, 0.0),
            (0.875, 0.5 / 255.0),
            (1.0, 1.0 / 255.0),
        ] {
            check_constants(&format!(
                "const u = {u:?}; {remap_body} const_assert abs(result - {want:?}) < 1e-6;"
            ));
        }
        let ign_expr = body_of(include_str!("shaders/dao_common.wesl"), "interleaved_gradient_noise")
            .replace("return ", "let u = ");
        let dither_body = body_of(shader, "dither_sdr")
            .replace(
                "let d = remap_tpdf(interleaved_gradient_noise(floor(pixel)));",
                &format!(
                    "let pixel = floor(in_pixel); {ign_expr} {}",
                    body_of(shader, "remap_tpdf").replace("return ", "let d = ")
                ),
            )
            .replace("return ", "let out = ");
        for (input, exact_expected) in [(0.0_f32, Some(0.0_f32)), (1.0_f32, Some(1.0_f32)), (0.5_f32, None)] {
            let check = match exact_expected {
                Some(v) => format!("const_assert all(out == vec3f({v:?}));"),
                None => "const_assert all(abs(out - srgb) <= vec3f(1.0 / 255.0 + 1e-6)) && all(out != srgb);".into(),
            };
            check_constants(&format!(
                "const srgb = vec3f({input:?}); const in_pixel = vec2f(17.5, 42.5); {dither_body} {check}"
            ));
        }
    }
}
