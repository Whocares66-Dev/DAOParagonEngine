//! The scene's lights in the frame: the draw's side of core's light manager (`paragon_core::rendering::lights`), which
//! holds the rules; here are the Bevy systems that hand it what it asks of the host and bind what it gives.
//!
//! Each frame, in order (as `TickScene` 0x0052A090 and `Renderer::DrawVisible` 0x0045BDB0 run it):
//! 1. [`prepare_lights`]: the manager is told the controlled creature's place and the focus room's dynamic shadow, and
//!    prepares the frame (the frame stamp, the shadows' way, the sun); the lights' waves step;
//! 2. [`light_figures`]: each Object of a figure a camera sees (the body, a held weapon: [`FigureObject`]) is chosen
//!    for once, as one body (an Object with a mesh of class `character` has one light state, 0x00568590), from its
//!    world bounding sphere, its figure's room and light subset; its point lights, sun and probe go into its meshes' materials;
//! 3. [`light_level_meshes`]: while the level has dynamic lights (an effect's), each level mesh a camera sees has its
//!    dynamic group chosen, and its dynamic register bound on a copy of its material while a light is held;
//! 4. [`flicker_statics`]: each flickering lamp updates its shared entry in the scene light buffer.

use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
use crate::vector::ToCore;
use crate::world::level::lights::LevelLights;
use bevy::prelude::*;
use paragon_core::rendering::lights::LightId;
use paragon_core::rendering::lights::state::LightState;

mod figures;
mod level;
#[cfg(test)]
mod tests;

pub use figures::{FigureObject, HeldRoom, HeldSubset};
#[cfg(feature = "gui")]
pub(crate) use level::StageLampFlicker;
pub(super) use level::flicker_statics;

use figures::{fill_figures, light_figures};
use level::light_level_meshes;

/// The sun and probe state on the Object, shared by all its character materials.
#[derive(Component, Default)]
pub struct FigureLit {
    layout_stamp: u32,
    sun_share: f32,
    probe: Option<LightId>,
    probe_fade: Option<f32>,
}

/// A level mesh's light state, kept while effects' lights may reach it.
#[derive(Component, Default)]
pub struct LevelLit(LightState);

/// A mesh drawn with an effect's light: its own copy of its material while lit, and the shared one it had, put back
/// when no effect's light reaches it.
#[derive(Component)]
pub struct EffectLit<M: Material> {
    shared: Handle<M>,
    own: Handle<M>,
}

pub(crate) fn uniform_rgb_in_mode(rgb: Vec3, vanilla_gamma: bool) -> Vec3 {
    if vanilla_gamma {
        rgb
    } else {
        // Light and VFX uniforms can use signed values.
        let linear = srgb_to_linear_rgb(rgb.abs());
        Vec3::new(
            linear.x.copysign(rgb.x),
            linear.y.copysign(rgb.y),
            linear.z.copysign(rgb.z),
        )
    }
}

/// Authored RGB in the frame's working space.
pub(crate) fn uniform_rgb(rgb: Vec3) -> Vec3 {
    uniform_rgb_in_mode(rgb, vanilla_gamma_enabled())
}

/// Convert RGB while preserving alpha or any unrelated scalar packed into w.
pub(crate) fn uniform_rgba(rgba: Vec4) -> Vec4 {
    uniform_rgb(rgba.truncate()).extend(rgba.w)
}

fn light_colour(rgba: Vec4, factor: f32, vanilla_gamma: bool) -> Vec4 {
    (uniform_rgb_in_mode(rgba.truncate(), vanilla_gamma) * factor).extend(rgba.w)
}

pub struct SceneLightsPlugin;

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
            (light_figures.pipe(fill_figures), light_level_meshes, flicker_statics)
                .chain()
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
