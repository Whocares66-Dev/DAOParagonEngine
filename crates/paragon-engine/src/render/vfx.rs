//! The game's visual effects (issue #28): an effect is a row of the visual effects table naming a
//! model whose nodes are its emitters, lights and crust hooks, and a tree whose clips are its
//! phases (core's effect reader, DAOLib #181, its `dev/EFFECTS.md`). Built to lib-agent-2's
//! reading of how the engine plays them, in that note's last section, read in the GOG exe; each
//! piece below names the part of the reading it follows.
//!
//! - **Which effects play**: the script world's visual effects (EFFECT_TYPE_VISUAL_EFFECT, kept
//!   on their holder while they last; an instant one handed over once), on the objects drawn. A
//!   creature's crust is creature_core's on spawn (apr_base's Crust_Effect), the Fade's wisps'
//!   3006 among them.
//! - **The phase machine** (`CCVisualEffect`): cast, impact, duration (looping), cessation, done,
//!   past any phase the tree lacks. A stop (the effect gone from its holder) leaves an impact-only
//!   tree to play out; any other fades its duration into its cessation, or ends at once where
//!   there is none; done, the effect is destroyed.
//! - **The clips** drive the nodes' transforms, the VFX meshes' colours and the emitters' and lights' live values by
//!   their exports, keys found linearly at the time quantised to a 16-bit share of the clip's length,
//!   as the weighted mean of the clips playing, a channel no clip keys back at its rest;
//!   their events (id 16) arm the burst emitters they name.
//! - **Attachment**: a crust row's hooks ("crst") follow the owner's hooks of the same id
//!   (`NodeAttachDependency`); anything else hangs at the owner's root.
//! - **The emitters** spawn, move, age and draw their particles as `ObjectNodeEmitterSprite`
//!   does: in world space (the level's, Z up), each frame one step, a quad a particle, built on
//!   the GPU for sprites and distortion and drawn with VFX.mat's family (material.rs's [`DaoVfx`]).
//!   Set `PARAGON_GPU_VFX=0` to build those quads on the CPU.
//!
//! Soft (_DBA depth-fade) particles (#225), ribbons, mesh particles, physics particles and their splats (the blood
//! pools, grease), the emitters' targets, the spawn volumes, the effects' lights, the presimulation and the distortion
//! family are in (below).
//!
//! The parts, a file each beside this one: `asset` (an effect read once, the library), `materials`, `start` (the
//! effects begun on their owners), `playing` (the phase machine and the clips), `emitter` (the emitters, with its own
//! folder), `lights`, `remote` (the remote material on a figure), `rings` and `projectile`.

pub(crate) mod asset;
pub(crate) mod emitter;
pub(crate) mod lights;
pub(crate) mod materials;
pub(crate) mod playing;
pub(crate) mod projectile;
pub(crate) mod remote;
pub(crate) mod rings;
pub(crate) mod start;

use crate::audio::effect_sounds::{EffectSounds, effect_sounds};
use crate::render::vfx::emitter::fill::QuadBudget;
use crate::render::vfx::emitter::{Lcg, silent_effects, simulate_emitters};
use crate::render::vfx::lights::light_effects;
use crate::render::vfx::playing::advance_effects;
use crate::render::vfx::projectile::land_projectiles;
use crate::render::vfx::remote::{remote_choices, remote_materials};
use crate::render::vfx::rings::{aim_ring, ring_creatures, ring_located, selection_rings};
use crate::render::vfx::start::{plan_effects, start_effects, start_paperdoll_effects, take_effect_orders};
use bevy::camera::visibility::VisibilitySystems;
use bevy::prelude::*;
use bevy::transform::TransformSystems;

pub use asset::EffectLibrary;
pub use emitter::PlaceTeleport;
pub(crate) use materials::VfxAssets;
pub(crate) use playing::{CutsceneClipSample, CutsceneVfxDrive, object_delta};
pub use projectile::Landed;
#[cfg_attr(not(feature = "gui"), allow(unused_imports))]
pub use start::PaperEffects;
pub use start::{CutsceneEffect, ModelEffect, PlacedEffect, RoomEffect};

pub struct VfxPlugin;

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        // A physics emitter's bodies move on the physics scene's substeps.
        if !app.is_plugin_added::<crate::movement::ground::PhysicsClockPlugin>() {
            app.add_plugins(crate::movement::ground::PhysicsClockPlugin);
        }
        if !app.is_plugin_added::<crate::render::material::effects::compute::VfxComputePlugin>() {
            app.add_plugins(crate::render::material::effects::compute::VfxComputePlugin);
        }
        app.init_resource::<EffectLibrary>()
            .init_resource::<Lcg>()
            .init_resource::<start::MoveMarkers>()
            .init_resource::<crate::scripting::rules::RulesReplaced>()
            .add_message::<PlaceTeleport>()
            .add_message::<paragon_core::game::effects::visuals::VisualOrder>()
            .add_observer(ring_located)
            .add_systems(
                Update,
                (
                    start::take_move_markers
                        .pipe(start::update_move_markers)
                        .pipe(start::keep_move_markers),
                    take_effect_orders.pipe(plan_effects).pipe(start_effects),
                    start_paperdoll_effects,
                    ring_creatures
                        .pipe(selection_rings)
                        .after(crate::scripting::world_pass::world_frame),
                    aim_ring.after(crate::input::aim::AimSystems),
                    land_projectiles,
                    advance_effects.after(crate::frame::FrameStepSet),
                    remote_choices.pipe(remote_materials),
                )
                    .chain()
                    // The effects the world pass put on or took off its objects are started and stopped in its frame
                    // (`VfxManager::Update` is the client pass's own, `ClientAIMaster::Update` 0x0064A2D0). Running
                    // after cutscenes and dialogue ensures newly bound cutscene effect models start and sample on
                    // frame 0 with their actors' figures/hooks already drawn.
                    .after(crate::frame::WorldPassSet)
                    .after(crate::conversation::cutscene::CutsceneStepSet)
                    .after(crate::conversation::dialogue::DialogueSystems)
                    .before(crate::frame::InterfaceUpdateSet),
            )
            .add_systems(PostUpdate, playing::follow_owners.before(TransformSystems::Propagate))
            .add_systems(
                PostUpdate,
                (silent_effects.pipe(simulate_emitters), effect_sounds)
                    .after(TransformSystems::Propagate)
                    .after(VisibilitySystems::VisibilityPropagate)
                    .after(VisibilitySystems::UpdateFrusta)
                    .after(crate::camera::CameraFadeSystems)
                    .before(bevy::asset::AssetEventSystems),
            )
            .add_systems(
                PostUpdate,
                light_effects
                    .after(TransformSystems::Propagate)
                    .after(VisibilitySystems::VisibilityPropagate)
                    .before(crate::render::lights::LightApplySet),
            )
            .init_resource::<EffectSounds>()
            .init_resource::<QuadBudget>()
            .init_resource::<crate::render::dynamic_mesh::VertexWrites>();
    }
}
