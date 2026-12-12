//! The scene's lights in the frame: the draw's side of core's light manager (`paragon_core::rendering::lights`), which
//! holds the rules; here are the Bevy systems that hand it what it asks of the host and bind what it gives.
//!
//! Each frame, in order (as `TickScene` 0x0052A090 and `Renderer::DrawVisible` 0x0045BDB0 run it):
//! 1. [`prepare_lights`]: the manager is told the controlled creature's place and the focus room's dynamic shadow, and
//!    prepares the frame (the frame stamp, the shadows' way, the sun); the lights' waves step;
//! 2. [`light_figures`]: each Object of a figure a camera sees (the body, a held weapon: [`FigureObject`]) is chosen
//!    for once, as one body (an Object with a mesh of class `character` has one light state, 0x00568590), from its
//!    world bounding sphere, its figure's room and light subset; its point lights, sun and probe go into its meshes' materials;
//! 3. [`light_level_meshes`]: collects all active `LevelDynamic` point lights (spells and weapon effects authored for
//!    the level domain) into the shared [`DynamicLights`](crate::render::material::static_mesh::DynamicLights)
//!    buffer evaluated per-pixel across static meshes, terrain, and trees;
//! 4. [`flicker_statics`]: each flickering lamp updates its shared entry in the scene light buffer.

use crate::render::frame_space::{WORKING_GAMMA, srgb_to_linear_rgb};
use crate::vector::ToCore;
use crate::world::level::lights::{FigureLightRole, LevelLights};
use bevy::prelude::*;
use paragon_core::rendering::lights::LightId;

mod figures;
mod level;
#[cfg(test)]
mod tests;

pub use figures::{FigureObject, HeldRoom, HeldSubset};
pub(crate) use level::StageLampFlicker;
pub(super) use level::flicker_statics;

use figures::{fill_figures, light_figures};
#[cfg(test)]
pub(crate) use level::light_level_meshes;
#[cfg(not(test))]
use level::light_level_meshes;

/// Sun and probe state for a moving mesh or the Object that shares lighting across its meshes.
#[derive(Component, Clone, Copy, Default)]
pub struct FigureLit {
    layout_stamp: u32,
    sun_share: f32,
    probe: Option<LightId>,
    probe_fade: Option<f32>,
}

/// Authored RGB decoded into linear light, preserving signed values for lights and VFX uniforms.
pub(crate) fn uniform_rgb(rgb: Vec3) -> Vec3 {
    let linear = srgb_to_linear_rgb(rgb.abs());
    Vec3::new(
        linear.x.copysign(rgb.x),
        linear.y.copysign(rgb.y),
        linear.z.copysign(rgb.z),
    )
}

/// Convert RGB while preserving alpha or any unrelated scalar packed into w.
pub(crate) fn uniform_rgba(rgba: Vec4) -> Vec4 {
    uniform_rgb(rgba.truncate()).extend(rgba.w)
}

/// Safety knee and asymptotic ceiling for vanilla top-3 `FigureStatic` base authored lights.
/// Keeps 96%+ of shipped figure lights and 100% of portrait/cutscene rigs (`<= 1.5`) bit-for-bit
/// identity while taming un-playtested baked-lightmapper bonfires (up to 19.8 in `ost000c`).
pub(crate) const FIGURE_BASE_KNEE: f32 = 1.5;
pub(crate) const FIGURE_BASE_CEILING: f32 = 2.2;

/// Soft-compression knee and ceiling for rank 4+ `FigureStatic` and `FigureDynamic` extra lights
/// accumulated in linear HDR.
pub(crate) const FIGURE_EXTRA_KNEE: f32 = 0.8;
pub(crate) const FIGURE_EXTRA_CEILING: f32 = 1.2;

/// Hue- and sign-preserving C¹ shoulder compression in authored RGB space.
///
/// Exact identity when `max(|r|, |g|, |b|) <= knee`. Above `knee`, smoothly compresses peak
/// magnitude toward `ceiling` via `knee + span * excess / (excess + span)`, preserving exact
/// channel ratios (hue) and signed darkening lights.
pub(crate) fn soft_compress_authored(rgb: Vec3, knee: f32, ceiling: f32) -> Vec3 {
    let clean = rgb.map(|c| if c.is_finite() { c } else { 0.0 });
    let peak = clean.abs().max_element();
    let span = ceiling - knee;
    if peak <= knee || span <= 0.0 {
        return clean;
    }
    let excess = peak - knee;
    let eff_peak = knee + span * (excess / (excess + span));
    clean * (eff_peak / peak)
}

/// Converts an authored RGB light colour to working linear HDR while preserving exact authored
/// `R:G:B` chromaticity (`c * peak^(WORKING_GAMMA - 1)`).
///
/// For `peak == 1.0`, `chroma_preserving_linear(c) == c`, so warm orange firelight added linearly
/// to cool blue moonlight stays warm golden-orange without component-wise `^2.2` pink shift.
pub(crate) fn chroma_preserving_linear(rgb: Vec3) -> Vec3 {
    let clean = rgb.map(|c| if c.is_finite() { c } else { 0.0 });
    let peak = clean.abs().max_element();
    if peak <= 0.0 {
        Vec3::ZERO
    } else {
        clean * peak.powf(WORKING_GAMMA - 1.0)
    }
}

/// Encodes a figure-domain point light into `(linear_rgb, mode)` where `w = 0.0` marks a vanilla
/// top-3 `FigureStatic` base authored light and `w = 1.0` marks a linear-accumulated extra or
/// dynamic light.
pub(crate) fn figure_light_colour(rgb: Vec3, factor: f32, role: FigureLightRole) -> Vec4 {
    let scaled = rgb * factor;
    match role {
        FigureLightRole::BaseAuthored => {
            let compressed = soft_compress_authored(scaled, FIGURE_BASE_KNEE, FIGURE_BASE_CEILING);
            uniform_rgb(compressed).extend(0.0)
        }
        FigureLightRole::LinearExtra => {
            let compressed = soft_compress_authored(scaled, FIGURE_EXTRA_KNEE, FIGURE_EXTRA_CEILING);
            chroma_preserving_linear(compressed).extend(1.0)
        }
    }
}

/// Decodes a light register after applying DAO's authored scalars (`flicker * intensity * weight`
/// or `sun_share`) in authored space (`LightState::Fill` 0x0046B504), preserving sign and alpha.
fn light_colour(rgba: Vec4, factor: f32) -> Vec4 {
    uniform_rgb(rgba.truncate() * factor).extend(rgba.w)
}

pub struct SceneLightsPlugin;

/// Ordering set for scene light selection and GPU light buffer updates in `PostUpdate`.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct LightApplySet;

impl Plugin for SceneLightsPlugin {
    fn build(&self, app: &mut App) {
        // After the cameras' culling and before the lights' (which marks visible what only a shadow sees): the meshes a
        // camera draws this frame, as the engine's visible list.
        app.add_systems(
            PostUpdate,
            prepare_lights
                .after(TransformSystems::Propagate)
                .before(bevy::light::SimulationLightSystems::UpdateDirectionalLightCascades),
        )
        .add_systems(
            PostUpdate,
            (
                light_figures.pipe(fill_figures).pipe(light_level_meshes),
                flicker_statics,
            )
                .chain()
                .in_set(LightApplySet)
                .after(prepare_lights)
                .after(bevy::camera::visibility::VisibilitySystems::CheckVisibility)
                .before(bevy::light::SimulationLightSystems::CheckLightVisibility),
        );
    }
}

/// `PrepareFrame` (0x00462360) and the controllers' update: the controlled creature's place is the scene's player
/// position (`CCCreature::OnPositionChanged` 0x006B5EF0 -> `SetPlayerPosition` 0x005387B0); the focus room is the room
/// of the controlled creature (`CCObject::UpdateControlledRoom` 0x00697930), or of the cutscene's camera while one
/// plays (`GameModeCutscene::Update` 0x00692C60); then the frame is prepared and every light's wave steps.
pub(crate) fn prepare_lights(
    lights: Option<ResMut<LevelLights>>,
    party: Option<Res<paragon_core::game::party::PartyData>>,
    cutscenes: Option<Res<crate::conversation::cutscene::Cutscenes>>,
    creatures: Query<&Transform>,
    objects: crate::scripting::ObjectDrawings,
    time: Res<Time>,
) {
    let Some(mut lights) = lights else { return };
    let lights = &mut *lights;
    let controlled = party
        .as_deref()
        .map(paragon_core::game::party::selection::controlled)
        .and_then(|id| creatures.get(objects.entity(id)?).ok())
        .map(|t| t.translation);
    let ground = crate::movement::ground::walk_scene();
    let camera = cutscenes
        .as_ref()
        .and_then(|c| c.playing.as_ref())
        .and_then(|p| p.camera)
        .map(|(eye, _, _)| eye.core());
    let focus = controlled.and_then(|at| {
        let place = paragon_core::rendering::shadow_partition::focus_place(at.core(), camera);
        let room = ground.as_ref()?.room_at(place.to_array());
        lights.shadow_rooms.get(&room).copied()
    });
    let manager = &mut lights.scene.manager;
    if let Some(at) = controlled {
        manager.set_player_position(at.core());
    }
    manager.prepare_frame(focus);
    manager.advance_flicker(time.delta_secs());
}
