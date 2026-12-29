//! Whose body is at a pixel, for the effects figures wear.
//!
//! A blended effect fades where it meets the scene, so that a glow does not end in a straight line on the floor
//! (`shaders/dao_vfx.wesl`). An effect a figure wears must do so against the world and everybody else, yet hardly
//! against its own wearer: streaks run along a limb and flames along a blade, and a fade against those erases them. The
//! view's depth holds both alike. So a figure that wears an effect in view (a *wearer*, with the clothes, hair, weapon
//! and shield under it) is taken out of Bevy's depth prepass and drawn after it, over a copy of the depth there was
//! without it, and leaves its number at each pixel it is in front at. `shaders/dao_wearers.wesl` reads both: at a
//! pixel of its own wearer an effect fades over a short ramp against the wearer, and against the scene behind them as
//! everywhere else.
//!
//! The view's depth is the same as before once the wearers are drawn, so all that reads it after the prepass (the main
//! pass, reflections, upscaling) is untouched. Where nobody wears an effect there is neither pass nor target.
//!
//! The number is the draw's blend constant, set per batch set, so wearers need no material nor shader of their own and
//! their parts still batch. It is not a stencil value: that would hold the same eight bits a sample, but in every view
//! at all times and with another depth format for every pipeline that tests against it.
//!
//! What this does not separate: two wearers one behind the other. Where the nearer one is in front, the depth behind
//! them is the world's, not the other wearer's.

use crate::creature::figure::HasFigure;
use crate::render::draw_order::prepare_stage_phases;
use crate::render::material::effects::DaoVfxMesh;
use crate::render::render_path::PathCamera;
use crate::render::vfx::playing::VisualEffect;
use bevy::asset::embedded_asset;
use bevy::camera::visibility::VisibilitySystems;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::ecs::entity::EntityHashMap;
use bevy::mesh::MeshTag;
use bevy::pbr::{MeshPipeline, main_build_indirect_parameters, queue_prepass_material_meshes};
use bevy::prelude::*;
use bevy::render::camera::DirtySpecializationSystems;
use bevy::render::render_phase::{AddRenderCommand, BinnedRenderPhasePlugin, DrawFunctions};
use bevy::render::render_resource::RenderPipelineDescriptor;
use bevy::render::renderer::RenderDevice;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use std::sync::OnceLock;

mod pass;
mod phase;
mod prepare;
#[cfg(test)]
mod tests;

pub(super) use pass::SetWearers;
use phase::{DepthOnly, DrawDepth, DrawNumber, WearerParts, WearerPhase, WithMaterial};

/// The numbers' group in an effect's pipeline, after the view's two, the mesh's and the material's.
pub(super) const WEARERS_GROUP: usize = 4;
/// The shader def of an effect pipeline that has it.
const WEARERS: &str = "WEARERS";

/// The figures that wear an effect in view, by the number each keeps while it does, and their drawn parts.
#[derive(Resource, Default)]
pub struct Wearers {
    numbers: EntityHashMap<u8>,
    parts: EntityHashMap<u8>,
}

impl Wearers {
    /// `figure`'s number: the one it has, else the lowest free one. None past 255 wearers, whose effects then fade as
    /// those nobody wears.
    fn number(&mut self, figure: Entity) -> Option<u8> {
        if let Some(&number) = self.numbers.get(&figure) {
            return Some(number);
        }
        let mut taken = [false; 256];
        for &number in self.numbers.values() {
            taken[usize::from(number)] = true;
        }
        let free = (1..=u8::MAX).find(|&n| !taken[usize::from(n)])?;
        self.numbers.insert(figure, free);
        Some(free)
    }
}

/// The effects' depth fade (`dao_wearers.wesl`), held so that their shaders' imports resolve.
#[derive(Resource)]
struct WearersLibrary {
    _handle: Handle<Shader>,
}

fn load_library(mut commands: Commands, assets: Option<Res<AssetServer>>) {
    let Some(assets) = assets else { return };
    commands.insert_resource(WearersLibrary {
        _handle: assets.load("embedded://paragon_engine/render/shaders/dao_wearers.wesl"),
    });
}

pub struct WearersPlugin;

impl Plugin for WearersPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_wearers.wesl");
        embedded_asset!(app, "shaders/dao_wearer_number.wesl");
        app.init_resource::<Wearers>()
            .add_systems(Startup, load_library)
            .add_systems(PostUpdate, number_wearers.after(VisibilitySystems::CheckVisibility));
        if app.get_sub_app(RenderApp).is_none() {
            return;
        }
        app.add_plugins((
            BinnedRenderPhasePlugin::<WearerPhase<false>, MeshPipeline>::new(default()),
            BinnedRenderPhasePlugin::<WearerPhase<true>, MeshPipeline>::new(default()),
        ));
        let render_app = app.sub_app_mut(RenderApp);
        // The slot comes with the render camera, as the distortion mask's does.
        render_app
            .world_mut()
            .register_required_components::<PathCamera, prepare::ViewWearers>();
        render_app
            .init_resource::<DrawFunctions<WearerPhase<false>>>()
            .init_resource::<DrawFunctions<WearerPhase<true>>>()
            .init_resource::<WearerParts>()
            .init_resource::<prepare::NumberPipelines>()
            .add_render_command::<WearerPhase<false>, DrawDepth<WithMaterial>>()
            .add_render_command::<WearerPhase<false>, DrawDepth<DepthOnly>>()
            .add_render_command::<WearerPhase<true>, DrawNumber<WithMaterial>>()
            .add_render_command::<WearerPhase<true>, DrawNumber<DepthOnly>>()
            .add_systems(RenderStartup, prepare::init_resources)
            .add_systems(
                ExtractSchedule,
                phase::extract_wearers.in_set(DirtySpecializationSystems::CheckForChanges),
            )
            .add_systems(
                Render,
                (
                    phase::queue_wearers
                        .in_set(RenderSystems::QueueMeshes)
                        .after(queue_prepass_material_meshes),
                    prepare::prepare_wearers.in_set(RenderSystems::PrepareBindGroups),
                ),
            )
            .add_systems(
                Core3d,
                pass::draw_wearers
                    .after(Core3dSystems::Prepass)
                    .after(main_build_indirect_parameters)
                    .before(Core3dSystems::MainPass),
            );
    }

    fn finish(&self, app: &mut App) {
        if let Some(render_app) = app.get_sub_app(RenderApp)
            && let Some(device) = render_app.world().get_resource::<RenderDevice>()
        {
            GROUPS_SUFFICE.get_or_init(|| device.limits().max_bind_groups as usize > WEARERS_GROUP);
        }
    }
}

/// Whether the device has a fifth bind group. WebGPU guarantees four, desktop adapters have eight; one that has not
/// keeps the effects' fade against the whole depth.
static GROUPS_SUFFICE: OnceLock<bool> = OnceLock::new();

/// Gives an effect's pipeline the wearers' numbers and depth.
pub(super) fn bind(descriptor: &mut RenderPipelineDescriptor) {
    if !GROUPS_SUFFICE.get().is_some_and(|&suffice| suffice) || descriptor.layout.len() != WEARERS_GROUP {
        return;
    }
    let Some(fragment) = descriptor.fragment.as_mut() else {
        return;
    };
    fragment.shader_defs.push(WEARERS.into());
    descriptor.vertex.shader_defs.push(WEARERS.into());
    descriptor.layout.push(prepare::effect_layout());
}

/// Numbers the figures that wear an effect in view, and gives the effects' drawings their wearer's number.
///
/// An effect's wearer is the nearest figure at or above its owner: the creature itself, or the holder's for an effect
/// on a weapon. An effect on a placeable, at a place or in a room has none.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn number_wearers(
    mut commands: Commands,
    mut wearers: ResMut<Wearers>,
    effects: Query<&VisualEffect>,
    visible: Query<&ViewVisibility>,
    figures: Query<(), With<HasFigure>>,
    parents: Query<&ChildOf>,
    children: Query<&Children>,
    meshes: Query<Has<MeshMaterial3d<DaoVfxMesh>>, With<Mesh3d>>,
    tags: Query<&MeshTag>,
    mut worn: Local<Vec<(Entity, Option<Entity>)>>,
) {
    let in_view = |entity: Entity| visible.get(entity).is_ok_and(|v| v.get());
    worn.clear();
    for effect in &effects {
        let wearer = std::iter::once(effect.owner)
            .chain(parents.iter_ancestors(effect.owner))
            .find(|&entity| figures.contains(entity));
        let before = worn.len();
        for sim in &effect.emitters {
            worn.extend(
                std::iter::once(sim.mesh_entity)
                    .chain(sim.chunky.iter().map(|&(entity, _)| entity))
                    .filter(|&entity| in_view(entity))
                    .map(|entity| (entity, wearer)),
            );
        }
        let meshes_in_view = effect.vfx_meshes.iter().any(|node| in_view(node.entity));
        // An effect of meshes alone: they hang on the wearer, where the walk over the parts below finds them.
        if worn.len() == before && meshes_in_view {
            worn.push((Entity::PLACEHOLDER, wearer));
        }
    }
    let wearers = &mut *wearers;
    wearers.parts.clear();
    if worn.is_empty() && wearers.numbers.is_empty() {
        return;
    }
    wearers
        .numbers
        .retain(|&figure, _| worn.iter().any(|&(_, wearer)| wearer == Some(figure)));
    let mut tag = |entity: Entity, number: u8| {
        let old = tags.get(entity).map_or(0, |tag| tag.value);
        if old != u32::from(number) {
            commands
                .entity(entity)
                .try_insert(MeshTag::with_type::<Wearers>(u32::from(number)));
        }
    };
    for &(entity, wearer) in &worn {
        let number = wearer.and_then(|figure| wearers.number(figure)).unwrap_or(0);
        if entity != Entity::PLACEHOLDER {
            tag(entity, number);
        }
    }
    let Wearers { numbers, parts } = wearers;
    for (&figure, &number) in numbers.iter() {
        for entity in children.iter_descendants(figure) {
            match meshes.get(entity) {
                Ok(true) => tag(entity, number),
                Ok(false) => {
                    parts.insert(entity, number);
                }
                Err(_) => {}
            }
        }
    }
}
