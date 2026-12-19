//! The emitters of the effects, the app's side: the rules are core's (`paragon_core::rendering::emitter`: an emitter as
//! it runs, [`paragon_core::rendering::emitter::sim::EmitterSim`]); here are what it is drawn with (an emitter's meshes
//! and entities), the shared generator and budget as resources, and the system that runs every emitter each frame
//! ([`simulate_emitters`]). The system gathers each emitter's frame from Bevy's transforms, the camera and the world,
//! asks core to update it and to fill it, and draws what core gives back.

mod blueprint;
pub(crate) mod fill;
pub(crate) mod mesh_particles;
mod scene;
mod simulation;
pub(crate) mod splats;

use crate::render::dynamic_mesh::VertexWrites;
use crate::render::material::effects::{DaoVfxMesh, compute::GpuVfx};
use bevy::camera::primitives::Aabb;
use bevy::ecs::entity::EntityHashSet;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use paragon_core::rendering::emitter::sim::Frame;

pub(crate) use blueprint::resolve_target;
pub(crate) use scene::{node_frame, pose};
pub(crate) use simulation::{silent_effects, simulate_emitters};

/// MSVC's `rand` as every emitter shares it (core's `Lcg`), as a resource.
#[derive(Resource, Default)]
pub(crate) struct Lcg(pub(crate) paragon_core::rendering::emitter::sim::Lcg);

// VertexWrites swaps the previous mesh buffers back into scratch, or leaves an empty
// Float32 placeholder on first insertion. Keep the allocation when the format matches.
macro_rules! clear_attribute {
    ($name:ident, $variant:ident, $width:literal) => {
        fn $name(values: &mut VertexAttributeValues) -> &mut Vec<[f32; $width]> {
            if !matches!(values, VertexAttributeValues::$variant(_)) {
                *values = VertexAttributeValues::$variant(Vec::new());
            }
            let VertexAttributeValues::$variant(buffer) = values else {
                unreachable!()
            };
            buffer.clear();
            buffer
        }
    };
}

clear_attribute!(clear_vec2, Float32x2, 2);
clear_attribute!(clear_vec3, Float32x3, 3);
clear_attribute!(clear_vec4, Float32x4, 4);

/// An emitter as it runs and is drawn: core's emitter, and the entities and meshes its particles, mesh particles and
/// splats are drawn with.
pub(crate) struct EmitterSim {
    pub(crate) sim: paragon_core::rendering::emitter::sim::EmitterSim,
    /// A mesh emitter's particles as drawn, one entity each with a material of its own for its colour.
    pub(crate) chunky: Vec<(Entity, Handle<DaoVfxMesh>)>,
    /// The entity drawing its splats.
    pub(crate) splat_mesh: Option<(Entity, Handle<Mesh>)>,
    /// The entity drawing its quads, under the level's root.
    pub(crate) mesh_entity: Entity,
    pub(crate) mesh: Handle<Mesh>,
    pub(crate) scratch: fill::QuadScratch,
    pub(crate) splat_scratch: splats::SplatScratch,
    /// Per-frame `(Frame, lod_reach)` computed by the parallel simulation pass and consumed by the draw pass.
    /// Per-frame simulation payload prepared in Phase 1 and consumed serially in Phase 2
    /// (`frame`, LOD reach, and the emitter node's level-space origin for stable transparent sorting).
    pub(crate) pending_frame: Option<(Frame, f32, Vec3)>,
}

impl std::ops::Deref for EmitterSim {
    type Target = paragon_core::rendering::emitter::sim::EmitterSim;
    fn deref(&self) -> &Self::Target {
        &self.sim
    }
}

impl std::ops::DerefMut for EmitterSim {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.sim
    }
}

#[cfg(test)]
impl EmitterSim {
    /// The emitter of model node `item` with nothing born from it yet and nothing to draw it with, as the tests begin.
    pub(crate) fn bare(item: usize, emitter: &paragon_assets::Emitter) -> Self {
        use paragon_core::rendering::emitter::instancing::Target;
        Self {
            sim: paragon_core::rendering::emitter::sim::EmitterSim::new(item, 0, emitter, false, Target::Untargeted),
            chunky: Vec::new(),
            splat_mesh: None,
            mesh_entity: Entity::PLACEHOLDER,
            mesh: Handle::default(),
            scratch: Default::default(),
            splat_scratch: Default::default(),
            pending_frame: None,
        }
    }
}

/// An object placed with its emitters' motion frames reset (`SetPlaceTeleport`, Object slot 6, 0x00547940: the place,
/// then `UpdateMotionFrames(1)` on every emitter, so an emitter's previous frame is the new one and no particle is born
/// along the move; plain `SetPlace` leaves them). Vanilla invokes `SetPlaceTeleport` from
/// `AnimBase::SetPosition(const Vector4f&)` (0x00A5CDF0), `ISceneInstance::PlaceModelObject` (0x0053A510), and
/// `VfxManager::SyncEffectToOwner` (0x0079D580), whereas script `SetPosition` uses `SetPlace` (0x00A5CD50).
#[derive(Message, Clone, Copy, Debug)]
pub struct PlaceTeleport(pub Entity);

#[derive(Default)]
struct EmitterScratch {
    teleported: EntityHashSet,
}

/// What an emitter's drawing writes, and what moves it.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct EmitterDraw<'w, 's> {
    budget: ResMut<'w, fill::QuadBudget>,
    gpu: Option<ResMut<'w, GpuVfx>>,
    scratch: Local<'s, EmitterScratch>,
    mesh_materials: ResMut<'w, Assets<DaoVfxMesh>>,
    meshes: ResMut<'w, Assets<Mesh>>,
    /// The quads and splats written over their meshes' buffers (#400).
    writes: ResMut<'w, VertexWrites>,
    /// The drawn geometry and its independent sort origin (#380).
    bounds: Query<'w, 's, (&'static mut Aabb, &'static mut crate::render::draw_order::SortOrigin)>,
    teleports: MessageReader<'w, 's, PlaceTeleport>,
    /// The graphics detail the emitters' distances follow (`SetGraphicsDetailLevel` 0x00458EB0).
    quality: Option<Res<'w, crate::render::shadow::Quality>>,
}

/// An entity's visibility set where it changes, so Bevy does not see a change each frame.
pub(super) fn show(visibility: &mut Query<&mut Visibility>, entity: Entity, shown: bool) {
    if let Ok(mut v) = visibility.get_mut(entity) {
        v.set_if_neq(if shown {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        });
    }
}
