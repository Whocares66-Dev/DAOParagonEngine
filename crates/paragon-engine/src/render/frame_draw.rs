//! Draws the frame effects frame.rs plans (#358): the game's back buffer is the camera's main texture, drawn on with
//! the states' own blends; `BackBufferCopy` and the other named targets are real textures, shared by name and kept from
//! frame to frame as the game's are (0x00458E50). A copy is a texture copy (FBICopyBackbufferToTarget 0x0045D7B0,
//! StretchRect).
//!
//! [`SEMANTICS`] is what has a ported shader: a material's semantic, by the file's names, with its entry point in
//! shaders/dao_frame.wesl or dao_dof.wesl, the textures and floats it reads, and its .sta's blend. Each float goes into
//! the pass's uniform in the row's order. What is not here is not drawn, and frame.rs says so: FadeToSepia's SepiaFade
//! and MotionBlur (da_sepiafade, da_motionblur: no shader ported, nothing found running them).
//!
//! Each row is the technique of the player's usual detail: the first block whose test holds (SelectTechnique
//! 0x005073C0). Not ported: HBlurBloom's and VBlurBloom's five taps at detail 1, and at detail 0 (where a shader model
//! 3 test fails) the SM2 techniques of those, HSLMatrix, HSLMatrixFade, CreateDownsampledCoC and ComposeOnScreenDoF:
//! every detail draws the rows here (noted on #358).

use crate::render::frame::FramePlan;
use bevy::asset::embedded_asset;
use bevy::core_pipeline::schedule::{Core3d, Core3dSystems};
use bevy::core_pipeline::tonemapping::tonemapping;
use bevy::ecs::schedule::graph::DiGraph;
use bevy::ecs::schedule::{
    FlattenedDependencies, NodeId, ScheduleBuildError, ScheduleBuildPass, ScheduleConfigs, ScheduleGraph, SystemKey,
    SystemSetKey,
};
use bevy::ecs::system::BoxedSystem;
use bevy::platform::hash::FixedHasher;
use bevy::prelude::*;
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_resource::{Extent3d, TextureFormat, TextureView};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::view::ViewTarget;
use bevy::render::{ExtractSchedule, Render, RenderApp, RenderStartup, RenderSystems};
use indexmap::IndexSet;
use paragon_core::rendering::frame_effects::effect_file::TargetSize;
use std::collections::HashMap;
use std::sync::Arc;

mod pipelines;
mod plan;
pub(crate) use pipelines::FramePipelines;
use pipelines::{init_pipelines, prepare_pipelines};
use plan::extract_plan;

#[path = "frame/semantics.rs"]
mod semantics;
#[cfg(test)]
mod tests;
pub(crate) use semantics::SEMANTICS;
use semantics::SLOTS;

/// A semantic's texture: a parameter a filter assigns, or what its material holds itself.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Input {
    None,
    Parameter(&'static str),
    /// fadesaturatemask.dds, GaussianBlur.mat's RadialBlur.
    SaturateMask,
    /// fadeeffectmask.dds, its FadeDistortion.
    EffectMask,
    /// `ColorCurveTexture` (usage 0x32, 0x004560D0).
    Curve,
}

/// A value a semantic reads, a float or a vector.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Param {
    F(&'static str),
    V(&'static str),
}

impl Param {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::F(n) | Self::V(n) => n,
        }
    }
}

/// A pass's blend, its .sta's (DS_SRCBLEND, DS_DESTBLEND; alpha as colour unless separate).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Blend {
    /// PPQuadStateNoBlend and the like.
    None,
    /// BloomBlend.sta: SRCALPHA, ONE.
    Add,
    /// ComposeDoF.sta: SRCALPHA, INVSRCALPHA.
    Mix,
    /// PPQuadState.sta: SRCALPHA, INVSRCALPHA, its alpha ONE, INVSRCALPHA.
    Fade,
}

/// Which shader file, and so which bindings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Family {
    Frame,
    Dof,
}

pub(crate) struct Semantic {
    pub material: &'static str,
    pub name: &'static str,
    pub entry: &'static str,
    pub family: Family,
    pub inputs: [Input; 2],
    pub values: &'static [Param],
    pub blend: Blend,
    /// What the vertex shader works out of the values.
    pub vertex: Option<fn(&mut [f32; SLOTS])>,
}

#[path = "frame/uniforms.rs"]
mod uniforms;
use uniforms::PassValues;

/// da_fade's masks (their alphas): fadesaturatemask.dds, how much of the colour the radial blur keeps, and
/// fadeeffectmask.dds, where the ripple is not.
#[derive(Resource, ExtractResource, Clone, Default)]
#[extract_app(RenderApp)]
pub struct FadeMasks {
    saturate: Handle<Image>,
    effect: Handle<Image>,
}

fn load_masks(mut commands: Commands, install: Res<crate::world::level::Install>, mut images: ResMut<Assets<Image>>) {
    let mut load = |name: &str| {
        let file = format!("{name}.dds");
        crate::render::stored_texture(&file, install.0.read_shipped(&file), &mut images).unwrap_or_default()
    };
    commands.insert_resource(FadeMasks {
        saturate: load("fadesaturatemask"),
        effect: load("fadeeffectmask"),
    });
}

pub struct FrameDrawPlugin;

impl Plugin for FrameDrawPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "shaders/dao_frame.wesl");
        embedded_asset!(app, "shaders/dao_dof.wesl");
        embedded_asset!(app, "shaders/dao_frame_compute.wgsl");
        app.add_plugins(ExtractResourcePlugin::<FadeMasks>::default())
            .add_systems(Startup, load_masks);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<FramePlan>()
            .init_resource::<FrameTargets>()
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(ExtractSchedule, extract_plan)
            .add_systems(
                Render,
                (
                    prepare_pipelines.in_set(RenderSystems::Prepare),
                    prepare_frame.in_set(RenderSystems::PrepareResources),
                ),
            )
            .edit_schedule(Core3d, |schedule| {
                schedule.add_build_pass(OrderFrameEffectsAfterDof);
            })
            .add_systems(Core3d, frame_effect_systems());
    }
}

/// Orders `frame_effects` strictly after Bevy's `pub(crate)` `depth_of_field` system in `Core3d`.
///
/// Bevy 0.20 schedules `depth_of_field` `.after(bloom).before(tonemapping)` without exposing the
/// system symbol publicly. Without an explicit DAG edge, `Core3d`'s multithreaded executor can run
/// `depth_of_field` and `frame_effects` concurrently, racing on `ViewTarget`'s ping-pong buffer
/// and causing per-frame flickering between graded and un-graded frames.
#[derive(Debug)]
pub(super) struct OrderFrameEffectsAfterDof;

impl ScheduleBuildPass for OrderFrameEffectsAfterDof {
    type EdgeOptions = ();

    fn add_dependency(&mut self, _: NodeId, _: NodeId, _: Option<&Self::EdgeOptions>) {}

    fn collapse_set(
        &mut self,
        _: SystemSetKey,
        _: &IndexSet<SystemKey, FixedHasher>,
        _: &DiGraph<NodeId>,
    ) -> impl Iterator<Item = (NodeId, NodeId)> {
        std::iter::empty()
    }

    fn build(
        &mut self,
        _: &mut World,
        graph: &mut ScheduleGraph,
        mut dependency_flattened: FlattenedDependencies<'_>,
    ) -> Result<(), ScheduleBuildError> {
        let mut dof = None;
        let mut effects = None;
        for (key, system, _) in graph.systems.iter() {
            let name = system.name();
            if name.ends_with("::depth_of_field") {
                dof = Some(key);
            } else if name.ends_with("::frame_effects") {
                effects = Some(key);
            }
        }
        if let (Some(dof), Some(effects)) = (dof, effects) {
            dependency_flattened.add_edge(dof, effects);
        }
        Ok(())
    }
}

fn frame_effect_systems() -> ScheduleConfigs<BoxedSystem> {
    frame_effects
        .after(bevy::post_process::bloom::bloom)
        .before(tonemapping)
        .in_set(Core3dSystems::PostProcess)
}
#[path = "frame/targets.rs"]
mod targets;
pub(crate) struct FrameTarget {
    /// Whether the target stays registered after its effect stops.
    shared: bool,
    size: (u32, u32),
    format: TextureFormat,
    texture: bevy::render::render_resource::Texture,
    view: TextureView,
}

/// The named targets, kept from frame to frame: a frame with no copy reads the one before's, as the game's would.
#[derive(Resource, Default)]
pub(crate) struct FrameTargets(
    HashMap<Arc<str>, FrameTarget>,
    // Keep planned sizes separate from retained shared textures: an absent target resolves to zero, and the
    // first declaration supplies uniform dimensions even if a later declaration replaces its texture.
    HashMap<Arc<str>, (u32, u32)>,
);

#[derive(Default)]
struct PreparedTargets {
    output: Option<(Extent3d, TextureFormat)>,
    definitions: Vec<TargetSize>,
}

/// The targets this frame's effects name, and each draw's values.
fn prepare_frame(
    plan: Res<FramePlan>,
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut targets: ResMut<FrameTargets>,
    pipelines: Option<ResMut<FramePipelines>>,
    views: Query<&ViewTarget, With<crate::render::frame::GameFrameEffects>>,
    mut previous: Local<PreparedTargets>,
) {
    let (Some(mut pipelines), Some(view)) = (pipelines, views.iter().next()) else {
        return;
    };
    let size = view.main_texture().size();
    let output = (size, view.main_texture_format());
    if previous.output != Some(output) || previous.definitions != plan.targets || targets.is_added() {
        targets.prepare(&plan.targets, view, &device);
        previous.output = Some(output);
        previous.definitions.clone_from(&plan.targets);
    }
    pipelines.prepare_values(&plan, &targets, size, &device, &queue);
}

#[path = "frame/dispatch.rs"]
mod dispatch;
pub(crate) use dispatch::frame_effects;
