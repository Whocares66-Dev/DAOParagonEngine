//! Meshes whose vertices change every frame (an emitter's quads, its splats, a cloth's sheet, a weapon trail's ribbon),
//! written over the vertex buffer they already have.
//!
//! The game fills such vertices into a dynamic vertex buffer made once and locked each frame: the particle pools' one
//! buffer (`ParticleVertexPool`, its buffer at +0x24, unlocked through the driver's slot 0x15C by `Unlock` 0x00562500),
//! a weapon trail's dynamic stream (+0x1B4). Bevy has no such buffer: a `Mesh` changed through `Assets::get_mut` is
//! extracted again whole, its allocation freed and a new one made and filled (`allocate_and_free_meshes`), and every
//! draw of it queued anew. Done to every emitter, splat, cloth and trail every frame, that was the render thread's
//! largest cost (#400: about 6 ms of allocation, with the frame's bins and bind groups rebuilt).
//!
//! Here a mesh whose vertex count, attributes and indices stay keeps its allocation: the asset is written without
//! change detection, its vertices packed as Bevy lays them out, and the render world writes the bytes over the mesh's
//! slice of its slab once the frame's allocations are made. A write that changes the mesh's shape goes the asset's way,
//! and Bevy allocates it anew.

use bevy::asset::AssetId;
use bevy::mesh::{Indices, MeshVertexAttribute, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::mesh::allocator::{MeshAllocator, allocate_and_free_meshes};
use bevy::render::render_resource::COPY_BUFFER_ALIGNMENT;
use bevy::render::renderer::RenderQueue;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use std::mem::discriminant;

/// One mesh's vertices for the render world: Bevy's interleaved layout of the mesh's attributes, and one vertex's size.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct VertexWrite {
    pub(crate) mesh: AssetId<Mesh>,
    pub(crate) vertex_size: u64,
    pub(crate) bytes: Vec<u8>,
}

/// The vertices written in place this frame, in the order written: a later write of a mesh lands over an earlier one.
/// Extraction swaps main and render buffers after uploads so packed byte storage is reused across frames.
#[derive(Resource, Default, Debug)]
pub(crate) struct VertexWrites {
    slots: Vec<VertexWrite>,
    len: usize,
}

impl VertexWrites {
    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Pack `mesh`'s current vertex data into a pooled slot for in-place GPU upload.
    pub(crate) fn record_in_place(&mut self, id: AssetId<Mesh>, mesh: &Mesh) {
        if self.len == self.slots.len() {
            self.slots.push(VertexWrite {
                mesh: id,
                vertex_size: 0,
                bytes: Vec::new(),
            });
        }
        let write = &mut self.slots[self.len];
        write.mesh = id;
        write.vertex_size = mesh.get_vertex_size();
        write.bytes.clear();
        write.bytes.resize(mesh.get_vertex_buffer_size(), 0);
        mesh.write_packed_vertex_buffer_data(write.bytes.as_mut_slice().into());
        self.len += 1;
    }

    fn drop_pending(&mut self, id: AssetId<Mesh>) {
        let mut read = 0;
        let mut write = 0;
        while read < self.len {
            if self.slots[read].mesh != id {
                if write != read {
                    self.slots.swap(write, read);
                }
                write += 1;
            }
            read += 1;
        }
        self.len = write;
    }

    /// A mesh's vertex attributes set, and its indices where given. In place (the asset unchanged to Bevy, the bytes
    /// recorded for the render world) when the mesh already holds every attribute in the same format, each value list
    /// is its vertex count long, its vertex size keeps a buffer write's alignment, and the indices given are the ones
    /// it has; else through the asset's change, and Bevy allocates it anew. Returns whether it was written in place.
    #[cfg(test)]
    pub(crate) fn write(
        &mut self,
        meshes: &mut Assets<Mesh>,
        id: impl Into<AssetId<Mesh>>,
        mut attributes: Vec<(MeshVertexAttribute, VertexAttributeValues)>,
        indices: Option<Indices>,
    ) -> bool {
        self.write_reusing(meshes, id, &mut attributes, indices)
    }

    /// Swap the mesh's previous attribute buffers back into the caller's scratch storage.
    pub(crate) fn write_reusing(
        &mut self,
        meshes: &mut Assets<Mesh>,
        id: impl Into<AssetId<Mesh>>,
        attributes: &mut [(MeshVertexAttribute, VertexAttributeValues)],
        indices: Option<Indices>,
    ) -> bool {
        let id = id.into();
        let Some(mesh) = meshes.get(id) else { return false };
        if keeps_shape(mesh, attributes, indices.as_ref()) {
            let Some(mesh) = meshes.get_mut_untracked(id) else {
                return false;
            };
            swap_attributes(mesh, attributes);
            self.record_in_place(id, mesh);
            return true;
        }
        let Some(mut mesh) = meshes.get_mut(id) else {
            return false;
        };
        swap_attributes(&mut mesh, attributes);
        if let Some(indices) = indices {
            mesh.insert_indices(indices);
        }
        // The re-extraction fills the new allocation with what the asset holds at the frame's end; an earlier write of
        // this frame would land over it.
        self.drop_pending(id);
        false
    }
}

fn swap_attributes(mesh: &mut Mesh, attributes: &mut [(MeshVertexAttribute, VertexAttributeValues)]) {
    for (attribute, values) in attributes {
        if let Some(previous) = mesh.attribute_mut(attribute.id) {
            std::mem::swap(previous, values);
        } else {
            mesh.insert_attribute(
                *attribute,
                std::mem::replace(values, VertexAttributeValues::Float32(Vec::new())),
            );
        }
    }
}

/// Whether setting `attributes` and `indices` leaves the mesh's allocation as it is: the same vertex count, the same
/// attributes in the same formats (so the same layout), the same indices, and a vertex a whole number of the queue's
/// write alignment. A mesh with no vertices has no allocation to write over.
fn keeps_shape(
    mesh: &Mesh,
    attributes: &[(MeshVertexAttribute, VertexAttributeValues)],
    indices: Option<&Indices>,
) -> bool {
    let count = mesh.count_vertices();
    if count == 0 || !mesh.get_vertex_size().is_multiple_of(COPY_BUFFER_ALIGNMENT) {
        return false;
    }
    let same = |(attribute, values): &(MeshVertexAttribute, VertexAttributeValues)| {
        let held = mesh.attribute(attribute.id);
        values.len() == count && held.is_some_and(|h| discriminant(h) == discriminant(values))
    };
    attributes.iter().all(same) && indices.is_none_or(|given| mesh.indices() == Some(given))
}

/// The writes made, swapped with the render world so both sides reuse their packed byte buffers.
fn extract_writes(mut main: ResMut<MainWorld>, mut writes: ResMut<VertexWrites>) {
    if let Some(mut made) = main.get_resource_mut::<VertexWrites>() {
        std::mem::swap(&mut *made, &mut *writes);
        made.len = 0;
    }
}

/// The main world's writes let go at the frame's start where no render world took them.
fn clear_writes(mut writes: ResMut<VertexWrites>) {
    writes.len = 0;
}

/// Each write over its mesh's slice of its slab, after the frame's allocations (a mesh made or changed this frame is
/// filled by them first). A mesh not allocated, or whose slice is not the write's size, is left as it is.
fn write_vertices(writes: Res<VertexWrites>, allocator: Res<MeshAllocator>, queue: Res<RenderQueue>) {
    for write in &writes.slots[..writes.len] {
        let Some(slice) = allocator.mesh_vertex_slice(&write.mesh) else {
            continue;
        };
        let vertices = u64::from(slice.range.end - slice.range.start);
        if vertices * write.vertex_size != write.bytes.len() as u64 {
            continue;
        }
        let at = u64::from(slice.range.start) * write.vertex_size;
        queue.write_buffer(slice.buffer, at, &write.bytes);
    }
}

pub struct DynamicMeshPlugin;

impl Plugin for DynamicMeshPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<VertexWrites>().add_systems(First, clear_writes);
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<VertexWrites>()
            .add_systems(ExtractSchedule, extract_writes)
            .add_systems(
                Render,
                write_vertices
                    .in_set(RenderSystems::PrepareAssets)
                    .after(allocate_and_free_meshes),
            );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::asset::RenderAssetUsages;
    use bevy::mesh::PrimitiveTopology;

    #[derive(Resource, Default)]
    struct Modified(usize);

    fn count_modified(mut events: MessageReader<AssetEvent<Mesh>>, mut seen: ResMut<Modified>) {
        seen.0 += events
            .read()
            .filter(|e| matches!(e, AssetEvent::Modified { .. }))
            .count();
    }

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<Mesh>()
            .init_resource::<Modified>()
            .add_plugins(DynamicMeshPlugin)
            .add_systems(Last, count_modified);
        app
    }

    /// A quad of four corners at `x`.
    fn quad(x: f32) -> Mesh {
        Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[x, 0.0, 0.0]; 4])
            .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; 4])
            .with_inserted_indices(Indices::U32(vec![0, 1, 2, 2, 3, 0]))
    }

    /// The write, between two frames, and what came of it: whether it was in place, the mesh's modified events Bevy
    /// sent, the writes recorded, and the mesh.
    fn written(
        mesh: Mesh,
        attributes: Vec<(MeshVertexAttribute, VertexAttributeValues)>,
        indices: Option<Indices>,
    ) -> (bool, usize, Vec<VertexWrite>, Mesh) {
        let mut app = app();
        let handle = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
        app.update();
        app.world_mut().resource_mut::<Modified>().0 = 0;
        let world = app.world_mut();
        let mut writes = world.remove_resource::<VertexWrites>().unwrap();
        let in_place = {
            let mut meshes = world.resource_mut::<Assets<Mesh>>();
            writes.write(&mut meshes, &handle, attributes, indices)
        };
        let made = writes.slots[..writes.len].to_vec();
        world.insert_resource(writes);
        let mesh = world.resource::<Assets<Mesh>>().get(&handle).unwrap().clone();
        app.update();
        app.update();
        (in_place, app.world().resource::<Modified>().0, made, mesh)
    }

    /// The game's dynamic buffers are filled in place each frame (`ParticleVertexPool::Unlock` 0x00562500 unlocks the
    /// one buffer it was made with): new vertices of the same shape leave the mesh unchanged to Bevy, so it is not
    /// extracted, freed and allocated again, and the render world gets them packed as Bevy lays the mesh out.
    #[test]
    fn vertices_of_the_same_shape_are_written_in_place() {
        let moved = vec![[5.0f32, 0.0, 0.0]; 4];
        let (in_place, modified, writes, mesh) = written(
            quad(0.0),
            vec![(Mesh::ATTRIBUTE_POSITION, moved.clone().into())],
            Some(Indices::U32(vec![0, 1, 2, 2, 3, 0])),
        );
        assert!(in_place);
        assert_eq!(modified, 0);
        let Some(VertexAttributeValues::Float32x3(held)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            panic!("no positions")
        };
        assert_eq!(*held, moved);
        assert_eq!(writes.len(), 1);
        assert_eq!(writes[0].vertex_size, mesh.get_vertex_size());
        assert_eq!(writes[0].bytes, mesh.create_packed_vertex_buffer_data());
    }

    /// A write that changes the vertex count, the indices or the attributes held changes the mesh's allocation: it goes
    /// through the asset, and nothing is written over the old one.
    #[test]
    fn a_new_shape_goes_through_the_asset() {
        let more = vec![(Mesh::ATTRIBUTE_POSITION, vec![[5.0f32, 0.0, 0.0]; 8].into())];
        let (in_place, modified, writes, _) = written(quad(0.0), more, None);
        assert!(!in_place);
        assert_eq!(modified, 1);
        assert!(writes.is_empty());
        let same = vec![(Mesh::ATTRIBUTE_POSITION, vec![[5.0f32, 0.0, 0.0]; 4].into())];
        let turned = Indices::U32(vec![0, 2, 1, 0, 3, 2]);
        let (in_place, modified, writes, _) = written(quad(0.0), same, Some(turned));
        assert!(!in_place);
        assert_eq!(modified, 1);
        assert!(writes.is_empty());
        let normals = vec![(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; 4].into())];
        let (in_place, modified, _, _) = written(quad(0.0), normals, None);
        assert!(!in_place, "an attribute the mesh did not hold changes its layout");
        assert_eq!(modified, 1);
    }

    /// A mesh written in place and then given a new shape in the same frame is filled by its new allocation: the
    /// earlier bytes are not written over it.
    #[test]
    fn a_new_shape_drops_the_frames_earlier_write() {
        let mut meshes = Assets::<Mesh>::default();
        let handle = meshes.add(quad(0.0));
        let mut writes = VertexWrites::default();
        let same = vec![(Mesh::ATTRIBUTE_POSITION, vec![[1.0f32, 0.0, 0.0]; 4].into())];
        assert!(writes.write(&mut meshes, &handle, same, None));
        let more = vec![(Mesh::ATTRIBUTE_POSITION, vec![[1.0f32, 0.0, 0.0]; 8].into())];
        assert!(!writes.write(&mut meshes, &handle, more, None));
        assert!(writes.is_empty());
    }

    /// The main world's writes do not pile up where no render world takes them.
    #[test]
    fn the_writes_are_let_go_each_frame() {
        let same = vec![(Mesh::ATTRIBUTE_POSITION, vec![[5.0f32, 0.0, 0.0]; 4].into())];
        let (_, _, writes, _) = written(quad(0.0), same, None);
        assert_eq!(writes.len(), 1);
        let mut app = app();
        let len = writes.len();
        let mut res = app.world_mut().resource_mut::<VertexWrites>();
        res.slots = writes;
        res.len = len;
        app.update();
        assert!(app.world().resource::<VertexWrites>().is_empty());
    }

    /// Double-buffered extraction swaps main and render storage so packed vertex buffers are reused across frames.
    #[test]
    fn in_place_uploads_reuse_storage_across_extractions() {
        use bevy::ecs::system::RunSystemOnce;

        let mut main = MainWorld::default();
        main.init_resource::<VertexWrites>();
        let mut render = World::new();
        render.init_resource::<VertexWrites>();
        render.insert_resource(main);
        let id = AssetId::default();
        let mut mesh = quad(0.0);
        let mut first_buffer = None;

        for frame in 0..3 {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[frame as f32, 0.0, 0.0]; 4]);
            render
                .resource_mut::<MainWorld>()
                .resource_mut::<VertexWrites>()
                .record_in_place(id, &mesh);
            render.run_system_once(extract_writes).unwrap();

            let writes = render.resource::<VertexWrites>();
            assert_eq!(writes.len, 1);
            assert_eq!(writes.slots[0].bytes, mesh.create_packed_vertex_buffer_data());
            let buffer = writes.slots[0].bytes.as_ptr();
            match first_buffer {
                None => first_buffer = Some(buffer),
                Some(first) if frame == 2 => assert_eq!(buffer, first),
                _ => {}
            }
        }

        render.run_system_once(extract_writes).unwrap();
        assert!(render.resource::<VertexWrites>().is_empty());
    }
}
