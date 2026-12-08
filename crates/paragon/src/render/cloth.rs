//! Cloth (issue #363; DAOLib dev/SCENE.md section 8, the exe read as `ObjectNodeCloth` 0x00563950 and `ClothWind`
//! 0x00586850): the banners, flags and tent cloth of a level, a model's `nclt` nodes.
//!
//! - **The game**: PhysX 2.x cloth (a cooked mesh, `PhysicsCloth::CreateNxCloth` 0x008308B0) under the node, drawn from
//!   the simulated vertices every frame with an identity world matrix (the vertices are PhysX's, in world space; only
//!   the texture coordinates come from the rest mesh, 0x005651F0). Collision is always off (0x00830C30), the file's
//!   flags set gravity, bending and damping, the attachments (0x008304F0) hold the cloth: to the physics shapes of the
//!   object (types 1 and 2) or by a vertex of its own (type 3). The wind is the level's: each cloth takes the `.wnd`'s
//!   cloth block once, at its first update (the sample interval is 10000 s, 0x00AFB900), and runs [`GustTrain`]
//!   (`ClothWind::Update`) from then on, handing the cloth `direction * strength` as its external acceleration, one
//!   vector for the whole cloth, which replaces the file's (0x005865B0, 0x00563CA3-0x00563CF2; core's
//!   `physics::cloth::external_acceleration`).
//! - **The run gate** (0x00563A3A-0x00563B93): the cloth steps only while its simulation is on (a cut's TogglePhysics
//!   turns it off and on), its centre is within 100 m of the camera (`d^2 <= 10000.0`, 0x00BF87B0), its object is
//!   shown and its bounding sphere is in the camera's frustum, as the scene's frustum culler last found it
//!   (0x00A24930; core's `cloth_runs`); otherwise it is made static and keeps its last pose, its wind not advanced, and
//!   steps again when the test passes. The camera's `Frustum` stands for the culler's: Bevy's `ViewVisibility` would
//!   not do, a shadow-casting light's view setting it too, where the game's shadow culler leaves the gate alone.
//! - **Here**: a position-based sheet (stretch along every edge, bending across every shared edge, held where the
//!   file's attachments say: core's `physics::cloth::held`)
//!   stands for PhysX's solver, which Paragon does not step (its scene only answers queries). The mesh is rewritten
//!   from it each frame in the node's own frame, which is the game's world frame turned back by the node's matrix:
//!   the same picture as an identity matrix, with the node's place in the scene graph kept. The vertices are written
//!   over the mesh's own buffer (`render::dynamic_mesh`), as the game fills its cloth's stream each frame.
//!
//! Left: which vertices an attachment to shapes holds (types 1 and 2: PhysX takes the vertices that lie inside the
//! object's shapes, 0x00830581-0x008306A3). The shapes are the model's `.phy`'s (`paragon_assets::physics_shapes`), each in
//! its node's frame, and neither the model's name nor its nodes' places are handed to this module, so the top row of
//! the sheet in the game's z stands for them ([`top_row`]; the banners' one shape is the pole's capsule over their top
//! edge, DAOLib dev/SCENE.md section 8). A type-3 vertex is held where it rests, the file's local position on the
//! shape not being passed by the shim.
//!
//! Inferred (#169): the solver (stiffness per iteration, damping per step).
//!
//! The wind (`GustTrain`, its generator and its channels) and the run gate's test are core's
//! (`paragon_core::physics::cloth_wind`).

mod compute;

use crate::render::dynamic_mesh::VertexWrites;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use bevy::asset::RenderAssetUsages;
use bevy::camera::primitives::Frustum;
use bevy::mesh::{Indices, MeshVertexAttribute, PrimitiveTopology, VertexAttributeValues};
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use paragon_assets::Cloth;
use paragon_core::physics::cloth::{Attachment, external_acceleration, held};
use paragon_core::physics::cloth_wind::{
    ClothWindBlock, GustTrain, bounding_sphere_centre, bounding_sphere_radius, cloth_runs, is_near,
};
use paragon_core::physics::physics_scene::MAX_TIMESTEP;

/// The physics scene's gravity along z, which a cloth with the gravity flag falls by: -9.8 (`g_physicsGravityZ`, the
/// float at 0x00B27634, given to the scene's description by `CreateScene` 0x00837410), not standard gravity's 9.81.
const SCENE_GRAVITY_Z: f32 = -9.8;

/// How near the top of the sheet a vertex must be to stand for one inside the object's shapes, in metres.
const HELD_BAND: f32 = 0.02;

/// The generator of the cloth winds' draws (core's `ClothRandom`), as the app's resource.
#[derive(Resource, Debug, Clone, Default)]
pub struct ClothRandom(pub paragon_core::physics::cloth_wind::ClothRandom);

/// What a cloth's file gives its solver, `NxClothDesc`'s parts that act with collision off.
#[derive(Debug, Clone, Copy)]
pub struct Solver {
    pub stretch: f32,
    pub bend: f32,
    pub damping: f32,
    pub iterations: u32,
    pub gravity: bool,
    pub bending: bool,
    pub damped: bool,
    pub external: Vec3,
}

impl Solver {
    pub fn of(cloth: &Cloth) -> Self {
        Self {
            stretch: cloth.stretching_stiffness.clamp(0.0, 1.0),
            bend: cloth.bending_stiffness.clamp(0.0, 1.0),
            damping: cloth.damping.clamp(0.0, 1.0),
            // Left: a file with no MMHClothSolverIterations. The exe's reader stores what it reads over the
            // constructor's 5 (0x0058E4B5), with 0 for an absent field (`ReadClothBlueprint`, the default handed to
            // `ReadDword`), and PhysX 2.8 refuses a description of fewer than 1 iteration (`NxClothDesc::isValid`),
            // so such a cloth is never made there. Every cloth read so far has the field (the banner's is 5); 5
            // stands for a file without it until a census of the install's `.mmh` says whether one exists.
            iterations: if cloth.solver_iterations == 0 {
                5
            } else {
                cloth.solver_iterations
            },
            gravity: cloth.flags & Cloth::GRAVITY != 0,
            bending: cloth.flags & Cloth::BENDING != 0,
            damped: cloth.flags & Cloth::DAMPING != 0,
            external: Vec3::from_array(cloth.external_acceleration),
        }
    }
}

/// The sheet: particles joined along the mesh's edges, some held.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub places: Vec<Vec3>,
    before: Vec<Vec3>,
    held: Vec<Option<Vec3>>,
    /// Edges as (a, b, rest length) for stretch, and the opposite corners of each shared edge for bending.
    stretch: Vec<(usize, usize, f32)>,
    bend: Vec<(usize, usize, f32)>,
    indices: Vec<u32>,
    normals: Vec<Vec3>,
}

/// What stands for the vertices inside the object's shapes: those within [`HELD_BAND`] of the highest in the game's z
/// (left, see the module).
pub fn top_row(rest: &[Vec3]) -> Vec<usize> {
    let top = rest.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    rest.iter()
        .enumerate()
        .filter_map(|(i, p)| (p.z >= top - HELD_BAND).then_some(i))
        .collect()
}

/// The vertices a cloth at `rest` is held at (`PhysicsCloth::AttachToShapes` 0x008304F0, core's
/// `physics::cloth::held`): the ones its attachments name, and for an attachment to the object's shapes the ones
/// [`top_row`] stands in with. A cloth with no attachment is held nowhere.
pub fn held_vertices(rest: &[Vec3], attachments: &[Attachment]) -> Vec<usize> {
    let held = held(attachments, rest.len());
    let mut vertices = held.vertices;
    if held.by_shapes {
        for vertex in top_row(rest) {
            if !vertices.contains(&vertex) {
                vertices.push(vertex);
            }
        }
    }
    vertices
}

impl Sheet {
    /// A sheet at rest over a mesh's places (the game's frame) and triangle indices, holding `held`.
    pub fn new(rest: &[Vec3], indices: &[u32], held: &[usize]) -> Self {
        use std::collections::HashMap;
        let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for triangle in indices.as_chunks::<3>().0 {
            let t = [triangle[0] as usize, triangle[1] as usize, triangle[2] as usize];
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                edges.entry((a.min(b), a.max(b))).or_default().push(c);
            }
        }
        let mut keys: Vec<_> = edges.keys().copied().collect();
        keys.sort_unstable();
        let length = |a: usize, b: usize| rest[a].distance(rest[b]);
        let stretch = keys.iter().map(|&(a, b)| (a, b, length(a, b))).collect();
        let bend = keys
            .iter()
            .filter_map(|key| match edges[key].as_slice() {
                [c, d] if c != d => Some((*c, *d, length(*c, *d))),
                _ => None,
            })
            .collect();
        Self {
            places: rest.to_vec(),
            before: rest.to_vec(),
            held: rest
                .iter()
                .enumerate()
                .map(|(i, p)| held.contains(&i).then_some(*p))
                .collect(),
            stretch,
            bend,
            indices: indices.to_vec(),
            normals: vec![Vec3::ZERO; rest.len()],
        }
    }

    /// The vertex normals of the sheet as it lies, area weighted.
    #[cfg(test)]
    pub fn normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.places.len()];
        Self::fill_normals(&self.places, &self.indices, &mut normals);
        normals
    }

    fn fill_normals(places: &[Vec3], indices: &[u32], normals: &mut [Vec3]) {
        normals.fill(Vec3::ZERO);
        for t in indices.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let n = (places[b] - places[a]).cross(places[c] - places[a]);
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
        for n in normals {
            *n = n.normalize_or(Vec3::Z);
        }
    }

    /// One step: verlet over gravity and the cloth's external acceleration, which is the wind's vector, the same on
    /// every vertex, in place of the file's (core's `physics::cloth::external_acceleration`), damping per step, then
    /// the constraints `iterations` times with the held vertices fixed.
    pub fn step(&mut self, dt: f32, solver: &Solver, wind: Vec3) {
        let mut accel = external_acceleration(solver.external.core(), Some(wind.core())).glam();
        if solver.gravity {
            accel += Vec3::new(0.0, 0.0, SCENE_GRAVITY_Z);
        }
        let keep = if solver.damped { 1.0 - solver.damping } else { 1.0 };
        for ((place, before), held) in self.places.iter_mut().zip(&mut self.before).zip(&self.held) {
            if let Some(at) = *held {
                *place = at;
                *before = at;
                continue;
            }
            let now = *place;
            *place = now + (now - *before) * keep + accel * dt * dt;
            *before = now;
        }
        for _ in 0..solver.iterations {
            self.relax(solver.stretch, false);
            if solver.bending {
                self.relax(solver.bend, true);
            }
        }
    }

    fn relax(&mut self, stiffness: f32, bending: bool) {
        let Self {
            places,
            held,
            stretch,
            bend,
            ..
        } = self;
        let list = if bending { bend } else { stretch };
        for &(a, b, length) in list.iter() {
            let delta = places[b] - places[a];
            let distance = delta.length();
            if distance < 1e-6 {
                continue;
            }
            let correction = delta * ((distance - length) / distance * stiffness);
            let (wa, wb) = (held[a].is_none(), held[b].is_none());
            match (wa, wb) {
                (true, true) => {
                    places[a] += correction * 0.5;
                    places[b] -= correction * 0.5;
                }
                (true, false) => places[a] += correction,
                (false, true) => places[b] -= correction,
                (false, false) => {}
            }
        }
    }
}

/// A cloth node in play: its rest mesh, its solver and wind, and its sheet once it has first run.
#[derive(Component)]
pub struct ClothNode {
    rest: Vec<Vec3>,
    indices: Vec<u32>,
    solver: Solver,
    /// The file's attachment list, which says where the sheet is held.
    attachments: Vec<Attachment>,
    mesh: Handle<Mesh>,
    wind: Option<GustTrain>,
    sheet: Option<Sheet>,
    gpu_sheet: Option<compute::ClothState>,
    /// Whether the camera was last measured farther than [`RUN_DISTANCE_SQUARED`] from the sheet's centre (+0x5AD,
    /// clear in a new node, 0x0056507A); kept while there is no camera to measure from (0x005639EF, 0x00563A0A).
    far: bool,
    /// The frustum culler's gate (`simulateGate`): whether the sheet's bounding sphere was in the camera's frustum when
    /// last tested, set in a new node (the constructor 0x00564EB0) and kept while there is no camera frustum to test
    /// against (the culler writes it only when it is asked of the node, 0x00A24930).
    in_view: bool,
    /// Whether its simulation is on (+0x447): on from the constructor (0x00564EB0, at 0x00564FF3), switched by a cut's
    /// TogglePhysics on the model's cloth ([`set_cloth_simulation_in_tree`]).
    simulating: bool,
    attributes: [(MeshVertexAttribute, VertexAttributeValues); 2],
    solve_frame: Option<ClothSolveFrame>,
}

struct ClothSolveFrame {
    local_from_game: Mat4,
    wind: Vec3,
    steps: u32,
}

#[derive(Default)]
struct ClothScratch {
    active: Vec<Entity>,
    rest: Vec<Vec3>,
}

/// `GraphicsStructures::Object::SetClothSimulationInTree` (0x005429E0): every cloth node under `root`, `root` itself
/// included, has its simulation turned on (`ObjectNodeCloth::EnableSimulation` 0x00563570) or off (`DisableSimulation`
/// 0x00563590).
pub fn set_cloth_simulation_in_tree(
    root: Entity,
    enable: bool,
    children: &Query<&Children>,
    cloths: &mut Query<&mut ClothNode>,
) {
    for node in std::iter::once(root).chain(children.iter_descendants(root)) {
        if let Ok(mut cloth) = cloths.get_mut(node)
            && cloth.simulating != enable
        {
            cloth.simulating = enable;
        }
    }
}

/// The level's `.wnd` cloth block, when the area has a wind file.
#[derive(Resource, Default, Clone, Copy)]
pub struct LevelClothWind(pub Option<ClothWindBlock>);

/// A `.wnd`'s cloth block as DAOLib read it, as core's plain data.
pub fn wind_block(read: paragon_assets::ClothWindBlock) -> ClothWindBlock {
    ClothWindBlock {
        response: read.response,
        response_limit: read.response_limit,
        strength: read.strength,
        gust_strength: read.gust_strength,
        gust_duration: read.gust_duration,
        gust_interval: read.gust_interval,
        gust_direction_change: read.gust_direction_change,
        gust_axis_ratio: read.gust_axis_ratio,
        world_strength: read.world_strength,
        world_direction: read.world_direction,
    }
}

impl ClothNode {
    pub fn new(cloth: &Cloth, mesh: Handle<Mesh>) -> Self {
        Self {
            rest: cloth.positions.iter().map(|p| Vec3::from_array(*p)).collect(),
            indices: cloth.indices.clone(),
            solver: Solver::of(cloth),
            attachments: cloth
                .attachments
                .iter()
                .map(|a| Attachment {
                    kind: a.kind,
                    vertex: a.vertex,
                })
                .collect(),
            mesh,
            wind: None,
            sheet: None,
            gpu_sheet: None,
            far: false,
            in_view: true,
            simulating: true,
            attributes: [
                (Mesh::ATTRIBUTE_POSITION, Vec::<[f32; 3]>::new().into()),
                (Mesh::ATTRIBUTE_NORMAL, Vec::<[f32; 3]>::new().into()),
            ],
            solve_frame: None,
        }
    }

    /// Whether its simulation is on (+0x447), for the tests of what switches it.
    #[cfg(test)]
    pub fn simulating(&self) -> bool {
        self.simulating
    }
}

/// The cloth's mesh at rest, in the node's frame: positions, normals, texture coordinates twice (the second the
/// lightmap set the shaders' layout has) and a tangent frame the Cloth1 shader does not read (the game leaves it zero).
pub fn rest_mesh(cloth: &Cloth) -> Mesh {
    let rest: Vec<Vec3> = cloth.positions.iter().map(|p| Vec3::from_array(*p)).collect();
    let mut normals = vec![Vec3::ZERO; rest.len()];
    Sheet::fill_normals(&rest, &cloth.indices, &mut normals);
    let tangents: Vec<[f32; 4]> = normals
        .iter()
        .map(|n| n.any_orthonormal_vector().extend(1.0).to_array())
        .collect();
    let normals: Vec<[f32; 3]> = normals.iter().map(bevy::math::Vec3::to_array).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, cloth.positions.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, cloth.uvs.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, cloth.uvs.clone())
        .with_inserted_indices(Indices::U32(cloth.indices.clone()))
}

fn sheet_bounds(places: &[Vec3]) -> (Vec3, f32) {
    let (low, high) = places
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
    (
        bounding_sphere_centre(low.core(), high.core()).glam(),
        bounding_sphere_radius(low.core(), high.core()),
    )
}

/// `ObjectNodeCloth::Update` (0x00563950) for every cloth: the run gate, the wind, the sheet's steps, the mesh.
///
/// The far flag is measured only when there is a camera and kept otherwise (0x005639EF, 0x00563A0A); the rest of the
/// update goes on either way. The view gate is the culler's (0x00A24930): the sheet's bounding sphere against the
/// camera's frustum, kept likewise where there is none.
///
/// A cloth that runs advances its wind once a frame on the frame's time, and only when its
/// sheet has vertices (0x00563BF8), and that one wind is the wind of every step the sheet takes in the frame
/// (0x00563C54-0x00563CF2).
fn simulate_cloth(
    time: Res<Time>,
    physics: Res<crate::movement::ground::PhysicsStep>,
    wind: Res<LevelClothWind>,
    mut random: ResMut<ClothRandom>,
    cameras: Query<(&GlobalTransform, Option<&Frustum>), With<Camera3d>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut cloths: Query<(Entity, &mut ClothNode, &GlobalTransform, &InheritedVisibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut writes: ResMut<VertexWrites>,
    mut compute_frames: Option<ResMut<compute::ClothComputeFrames>>,
    mut scratch: Local<ClothScratch>,
) {
    if let Some(frames) = compute_frames.as_mut() {
        frames.frames.clear();
    }
    let Ok(root) = roots.single() else {
        return;
    };
    let dt = time.delta_secs();
    let to_game = root.affine().inverse();
    let root_matrix = root.to_matrix();
    let eye = cameras
        .iter()
        .next()
        .map(|(eye, frustum)| (to_game.transform_point3(eye.translation()).core(), frustum));
    let ClothScratch { active, rest } = &mut *scratch;
    active.clear();
    for (entity, mut cloth, node, shown) in &mut cloths {
        let world_from_node = Mat4::from(to_game) * node.to_matrix();
        let sheet_born = cloth.sheet.is_none() && cloth.gpu_sheet.is_none();
        if sheet_born {
            let mesh = if compute_frames.is_some() {
                let Some(mesh) = meshes.get(&cloth.mesh) else { continue };
                Some(mesh)
            } else {
                None
            };
            rest.clear();
            rest.extend(cloth.rest.iter().map(|p| world_from_node.transform_point3(*p)));
            let held = held_vertices(rest, &cloth.attachments);
            let sheet = Sheet::new(rest, &cloth.indices, &held);
            if let Some(mesh) = mesh {
                cloth.gpu_sheet = Some(compute::ClothState::new(&sheet, &cloth.solver, &cloth.rest, mesh));
            } else {
                cloth.sheet = Some(sheet);
            }
            cloth.wind = wind.0.map(GustTrain::new);
        }
        // The camera in the game's frame against the sheet's centre (0x00563A3A-0x00563A73), and the sheet's bounding
        // sphere against the camera's frustum (`IGenericMeshFrustumCuller::TestNode` 0x00A24930, its `TestSphere`).
        if let Some((eye_game, frustum)) = eye {
            let (centre, radius) = if let Some(gpu) = &cloth.gpu_sheet {
                // Use the transformed rest sphere for the host gate. The simulated bounds stay on the GPU.
                let (centre, radius) = gpu.bounds;
                let scale = world_from_node
                    .x_axis
                    .length()
                    .max(world_from_node.y_axis.length())
                    .max(world_from_node.z_axis.length());
                (world_from_node.transform_point3(centre), radius * scale)
            } else {
                sheet_bounds(&cloth.sheet.as_ref().expect("sheet").places)
            };
            cloth.far = !is_near(eye_game - centre.core());
            if let Some(frustum) = frustum {
                // The frustum is the world's; the level's root is turned, not scaled, so the radius stands.
                let sphere = bevy::camera::primitives::Sphere {
                    center: root.transform_point(centre).into(),
                    radius,
                };
                cloth.in_view = frustum.intersects_sphere(&sphere, true);
            }
        }
        let runs = cloth_runs(cloth.simulating, shown.get(), cloth.in_view, cloth.far);
        let mut blow = Vec3::ZERO;
        if runs {
            // Keep all shared random draws in the original query order, even with zero substeps.
            let has_vertices = !cloth.rest.is_empty();
            blow = match cloth.wind.as_mut() {
                Some(train) if has_vertices => {
                    train.update(dt, &mut random.0);
                    train.get_wind_vector().glam()
                }
                _ => Vec3::ZERO,
            };
        }
        let steps = if runs { physics.substeps } else { 0 };
        if let Some(frames) = compute_frames.as_mut() {
            if let Some(sheet) = &cloth.gpu_sheet
                && !cloth.rest.is_empty()
            {
                frames.frames.push((
                    entity,
                    sheet.update(cloth.mesh.id(), &cloth.solver, world_from_node, blow, steps),
                ));
            }
            continue;
        }
        if sheet_born || steps > 0 {
            cloth.solve_frame = Some(ClothSolveFrame {
                local_from_game: node.to_matrix().inverse() * root_matrix,
                wind: blow,
                steps,
            });
            active.push(entity);
        }
    }
    match active.as_slice() {
        [] => return,
        [entity] => cloths.get_mut(*entity).expect("active cloth").1.solve(),
        _ => cloths.par_iter_mut().for_each(|(_, mut cloth, _, _)| {
            if cloth.solve_frame.is_some() {
                cloth.solve();
            }
        }),
    }
    // Mesh writes stay ordered, including when two nodes share a mesh handle.
    let mut solved = cloths.iter_many_mut(active.iter().copied()).matched();
    while let Some((_, mut cloth, _, _)) = solved.fetch_next() {
        let cloth = &mut *cloth;
        writes.write_reusing(&mut meshes, &cloth.mesh, &mut cloth.attributes, None);
    }
}

impl ClothNode {
    fn solve(&mut self) {
        let ClothSolveFrame {
            local_from_game,
            wind,
            steps,
        } = self.solve_frame.take().expect("active cloth");
        let sheet = self.sheet.as_mut().expect("sheet");
        for _ in 0..steps {
            sheet.step(MAX_TIMESTEP, &self.solver, wind);
        }
        Sheet::fill_normals(&sheet.places, &sheet.indices, &mut sheet.normals);
        let local = Mat3::from_mat4(local_from_game);
        let [(_, positions), (_, normals)] = &mut self.attributes;
        fill_cloth_attribute(
            positions,
            sheet
                .places
                .iter()
                .map(|p| local_from_game.transform_point3(*p).to_array()),
        );
        fill_cloth_attribute(
            normals,
            sheet
                .normals
                .iter()
                .map(|n| (local * *n).normalize_or(Vec3::Y).to_array()),
        );
    }
}

fn fill_cloth_attribute(values: &mut VertexAttributeValues, vertices: impl ExactSizeIterator<Item = [f32; 3]>) {
    let VertexAttributeValues::Float32x3(values) = values else {
        *values = VertexAttributeValues::Float32x3(vertices.collect());
        return;
    };
    values.resize(vertices.len(), [0.0; 3]);
    for (value, vertex) in values.iter_mut().zip(vertices) {
        *value = vertex;
    }
}

pub struct ClothPlugin;

impl Plugin for ClothPlugin {
    fn build(&self, app: &mut App) {
        // Minimal headless apps have neither the asset registry nor a render world.
        if app
            .world()
            .contains_resource::<bevy::asset::io::embedded::EmbeddedAssetRegistry>()
        {
            bevy::asset::embedded_asset!(app, "shaders/dao_cloth_compute.wgsl");
        }
        compute::install(app);
        if !app.is_plugin_added::<crate::movement::ground::PhysicsClockPlugin>() {
            app.add_plugins(crate::movement::ground::PhysicsClockPlugin);
        }
        app.init_resource::<ClothRandom>()
            .init_resource::<VertexWrites>()
            .init_resource::<LevelClothWind>()
            .add_systems(PostUpdate, simulate_cloth.after(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::physics::cloth_wind::RUN_DISTANCE_SQUARED;

    #[test]
    #[ignore = "requires PARAGON_GPU_CLOTH=1 and a graphics adapter"]
    fn gpu_cloth_updates_bevy_slab_across_frames() {
        use crate::movement::ground::PhysicsStep;
        use bevy::render::{
            RenderApp, RenderPlugin,
            mesh::allocator::MeshAllocator,
            pipelined_rendering::PipelinedRenderingPlugin,
            render_resource::{BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode, PollType},
            renderer::{RenderDevice, RenderQueue},
        };
        use bevy::window::ExitCondition;
        use bevy::winit::WinitPlugin;

        #[derive(Resource, Default)]
        struct Steps(u32);

        let mut app = App::new();
        app.add_plugins(
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .set(RenderPlugin {
                    synchronous_pipeline_compilation: true,
                    ..default()
                })
                .disable::<WinitPlugin>()
                .disable::<PipelinedRenderingPlugin>()
                .disable::<bevy::audio::AudioPlugin>()
                .disable::<bevy::gilrs::GilrsPlugin>(),
        )
        .add_plugins(ClothPlugin)
        .init_resource::<Steps>()
        .add_systems(Update, |steps: Res<Steps>, mut physics: ResMut<PhysicsStep>| {
            physics.substeps = steps.0;
        });
        assert!(app.world().contains_resource::<compute::ClothComputeFrames>());
        app.finish();
        app.cleanup();

        app.world_mut().spawn((LevelRoot, Transform::IDENTITY));
        let rest = [Vec3::Z, Vec3::X + Vec3::Z, Vec3::Y];
        let mut cloth = cloth_of(&rest, vec![0, 1, 2]);
        cloth.stretching_stiffness = 0.0;
        let entity = place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
        let bone = app.world_mut().spawn(Transform::IDENTITY).id();
        app.world_mut()
            .entity_mut(entity)
            .insert((Transform::IDENTITY, ChildOf(bone)));
        let mesh = app.world().get::<ClothNode>(entity).unwrap().mesh.id();
        let original = app.world().resource::<Assets<Mesh>>().get(mesh).unwrap();
        let packed = original.create_packed_vertex_buffer_data();
        let stride = original.get_vertex_size();

        let read_mesh = |app: &App| {
            let render = app.sub_app(RenderApp).world();
            let device = render.resource::<RenderDevice>();
            let queue = render.resource::<RenderQueue>();
            let allocator = render.resource::<MeshAllocator>();
            let slab = allocator.mesh_vertex_slice(&mesh).unwrap();
            let size = packed.len() as u64;
            let readback = device.create_buffer(&BufferDescriptor {
                label: None,
                size,
                usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
            encoder.copy_buffer_to_buffer(slab.buffer, u64::from(slab.range.start) * stride, &readback, 0, size);
            let submission_index = queue.submit([encoder.finish()]);
            let slice = readback.slice(..);
            let (send, receive) = std::sync::mpsc::channel();
            slice.map_async(MapMode::Read, move |result| send.send(result).unwrap());
            device
                .poll(PollType::Wait {
                    submission_index: Some(submission_index),
                    timeout: None,
                })
                .unwrap();
            receive.recv().unwrap().unwrap();
            slice.get_mapped_range().unwrap().to_vec()
        };

        for _ in 0..30 {
            app.update();
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let mut expected = Sheet::new(&rest, &cloth.indices, &[0, 1]);
        app.world_mut().resource_mut::<Steps>().0 = 1;
        let mut translation = Vec3::ZERO;
        for step in 0..3 {
            if step == 1 {
                translation = Vec3::X * 0.3;
                app.world_mut().get_mut::<Transform>(bone).unwrap().translation = translation;
                for pin in expected.held.iter_mut().flatten() {
                    *pin += translation;
                }
            }
            app.update();
            expected.step(MAX_TIMESTEP, &Solver::of(&cloth), Vec3::ZERO);
            let gpu = read_mesh(&app);
            for (i, (position, normal)) in expected.places.iter().zip(expected.normals()).enumerate() {
                let start = i * stride as usize;
                for (j, value) in (*position - translation)
                    .to_array()
                    .into_iter()
                    .chain(normal.to_array())
                    .enumerate()
                {
                    let offset = start + j * 4;
                    assert!((f32::from_ne_bytes(gpu[offset..offset + 4].try_into().unwrap()) - value).abs() < 1e-5);
                }
                assert_eq!(
                    gpu[start + 24..start + stride as usize],
                    packed[start + 24..start + stride as usize]
                );
            }
        }

        app.world_mut().resource_mut::<Steps>().0 = 0;
        let before_pause = read_mesh(&app);
        app.update();
        assert_eq!(read_mesh(&app), before_pause);
        assert!(app.world().get::<ClothNode>(entity).unwrap().sheet.is_none());
        assert!(app.world().resource::<VertexWrites>().0.is_empty());
        assert_eq!(
            app.world()
                .resource::<Assets<Mesh>>()
                .get(mesh)
                .unwrap()
                .create_packed_vertex_buffer_data(),
            packed
        );
    }

    fn block() -> ClothWindBlock {
        // Redcliffe's (lak200d_13380.wnd, read with ghilana): response 10, limit 7, strength 0, gusts of 2 for 0.1 to
        // 0.2 s every 0.1 to 0.2 s, direction change 0.15, axis ratio (1, 1, 0.2), the wind (-0.877, -0.481, 0).
        ClothWindBlock {
            response: 10.0,
            response_limit: 7.0,
            strength: 0.0,
            gust_strength: [2.0, 2.0],
            gust_duration: [0.1, 0.2],
            gust_interval: [0.1, 0.2],
            gust_direction_change: 0.15,
            gust_axis_ratio: [1.0, 1.0, 0.2],
            world_strength: 1.0,
            world_direction: [-0.877, -0.481, 0.0],
        }
    }

    /// 0x0058661E: with no world wind the function returns at once; a cloth with no wind file gets no wind and nothing
    /// blows on it.
    #[test]
    fn with_no_world_wind_nothing_is_sampled() {
        let mut app = world_with(None);
        let cloth = spawn_cloth(&mut app);
        app.update();
        assert_eq!(taken(&app, cloth), None);
    }

    fn banner() -> (Vec<Vec3>, Vec<u32>) {
        // 4 columns by 4 rows, 0.4 m apart, hanging down from z 0.
        let mut places = Vec::new();
        for row in 0..4 {
            for column in 0..4 {
                places.push(Vec3::new(0.0, column as f32 * 0.4 - 0.6, -(row as f32) * 0.4));
            }
        }
        let mut indices = Vec::new();
        for row in 0..3u32 {
            for column in 0..3u32 {
                let a = row * 4 + column;
                indices.extend([a, a + 1, a + 4, a + 1, a + 5, a + 4]);
            }
        }
        (places, indices)
    }

    fn solver() -> Solver {
        Solver {
            stretch: 1.0,
            bend: 0.1,
            damping: 0.001,
            iterations: 5,
            gravity: true,
            bending: true,
            damped: true,
            external: Vec3::ZERO,
        }
    }

    /// A cloth shall be held at the vertices its attachments name; attached to its object's shapes it is held along
    /// its top, which stands for the vertices inside them; with no attachment it is held nowhere. [AttachToShapes
    /// 0x008304F0]
    #[test]
    fn a_cloth_is_held_where_its_attachments_say() {
        let (places, _) = banner();
        let vertex = |v| Attachment {
            kind: paragon_core::physics::cloth::ATTACH_VERTEX,
            vertex: Some(v),
        };
        let pole = [vertex(0), vertex(4), vertex(8), vertex(12)];
        assert_eq!(held_vertices(&places, &pole), vec![0, 4, 8, 12]);
        assert_eq!(held_vertices(&places, &to_object()), vec![0, 1, 2, 3]);
        assert_eq!(held_vertices(&places, &[]), Vec::<usize>::new());
    }

    /// The banners' one attachment: to the shapes of their object.
    fn to_object() -> Vec<Attachment> {
        vec![Attachment {
            kind: paragon_core::physics::cloth::ATTACH_TO_OBJECT,
            vertex: None,
        }]
    }

    /// The same, as the install's reader gives it.
    fn read_to_object() -> Vec<paragon_assets::ClothAttachment> {
        vec![paragon_assets::ClothAttachment {
            kind: paragon_core::physics::cloth::ATTACH_TO_OBJECT,
            vertex: None,
            two_way: true,
            ..Default::default()
        }]
    }

    #[test]
    fn a_banner_hangs_from_its_top_and_keeps_its_length() {
        let (places, indices) = banner();
        let mut sheet = Sheet::new(&places, &indices, &top_row(&places));
        for _ in 0..600 {
            sheet.step(MAX_TIMESTEP, &solver(), Vec3::ZERO);
        }
        assert_eq!(sheet.places[..4], places[..4]);
        // The bottom row hangs about 1.2 m below, stretched at most a little.
        let bottom = sheet.places[12].z;
        assert!(bottom < -1.1 && bottom > -1.4, "{bottom}");
    }

    /// While the wind blows, the cloth shall be pushed by the wind's vector as a whole, whichever way it faces: a wind
    /// across a banner held by its top swings it out, and a cloth held nowhere is carried as far by a wind along its
    /// own plane, edge-on, as by one across it.
    /// [ObjectNodeCloth::Update 0x00563950: the external acceleration set at 0x00563CBA-0x00563CF2]
    #[test]
    fn a_wind_pushes_the_whole_cloth_whichever_way_it_faces() {
        let (places, indices) = banner();
        let blown = |held: &[usize], wind: Vec3| {
            let mut sheet = Sheet::new(&places, &indices, held);
            // Half a second of the scene's substeps.
            for _ in 0..15 {
                sheet.step(MAX_TIMESTEP, &solver(), wind);
            }
            sheet.places[15] - places[15]
        };
        // The banner lies in the plane of y and z, so x is across it and y along it.
        let (across, along) = (Vec3::new(8.0, 0.0, 0.0), Vec3::new(0.0, 8.0, 0.0));
        let swung = blown(&top_row(&places), across);
        assert!(swung.x > 0.05, "{swung}");
        // Held nowhere, every vertex takes the wind's acceleration whole: half a second of 8 m/s2 is about a metre
        // either way (the held banner's own cloth holds it back along its plane, which is no rule of the wind's).
        let (carried_across, carried_along) = (blown(&[], across), blown(&[], along));
        assert!(carried_across.x > 0.9, "{carried_across}");
        assert!(
            (carried_along.y - carried_across.x).abs() < 1e-3,
            "{carried_along} against {carried_across}"
        );
    }

    /// While the wind blows, the file's own external acceleration shall not act: the wind's vector is the cloth's
    /// whole external acceleration. [PhysicsNxClothVariableSet<float>::Apply, parameters 12 to 14]
    #[test]
    fn the_files_external_acceleration_gives_way_to_the_wind() {
        let (places, indices) = banner();
        let pushed = Solver {
            external: Vec3::new(8.0, 0.0, 0.0),
            ..solver()
        };
        let mut with_file = Sheet::new(&places, &indices, &top_row(&places));
        let mut without = Sheet::new(&places, &indices, &top_row(&places));
        for _ in 0..30 {
            with_file.step(MAX_TIMESTEP, &pushed, Vec3::ZERO);
            without.step(MAX_TIMESTEP, &solver(), Vec3::ZERO);
        }
        assert_eq!(with_file.places, without.places);
    }

    /// An app running the cloth's update over a level root, an eye and nothing else.
    fn world_with(wind: Option<ClothWindBlock>) -> App {
        let mut app = App::new();
        app.add_plugins(ClothPlugin)
            .init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .insert_resource(LevelClothWind(wind));
        app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
        app.world_mut().spawn((Camera3d::default(), GlobalTransform::IDENTITY));
        app
    }

    /// A cloth node, the banner, at the root.
    fn spawn_cloth(app: &mut App) -> Entity {
        let (places, indices) = banner();
        let cloth = cloth_of(&places, indices);
        app.world_mut()
            .spawn((
                ClothNode::new(&cloth, Handle::default()),
                GlobalTransform::IDENTITY,
                InheritedVisibility::VISIBLE,
            ))
            .id()
    }

    /// The cloth's wind as it stands.
    fn wind(app: &App, cloth: Entity) -> GustTrain {
        app.world()
            .get::<ClothNode>(cloth)
            .expect("cloth")
            .wind
            .clone()
            .expect("wind")
    }

    fn taken(app: &App, cloth: Entity) -> Option<ClothWindBlock> {
        app.world()
            .get::<ClothNode>(cloth)
            .expect("cloth")
            .wind
            .as_ref()
            .map(|train| *train.block())
    }

    /// A cloth over these places and triangles, gravity on.
    fn cloth_of(places: &[Vec3], indices: Vec<u32>) -> Cloth {
        Cloth {
            material: String::new(),
            stretching_stiffness: 1.0,
            bending_stiffness: 0.1,
            damping: 0.0,
            density: 1.0,
            solver_iterations: 5,
            external_acceleration: [0.0; 3],
            flags: Cloth::GRAVITY,
            positions: places.iter().map(bevy::math::Vec3::to_array).collect(),
            uvs: vec![[0.0, 0.0]; places.len()],
            indices,
            attachments: read_to_object(),
        }
    }

    /// A cloth node with its own mesh, placed at `at`, shown or not.
    fn place_cloth(app: &mut App, cloth: &Cloth, at: Vec3, shown: InheritedVisibility) -> Entity {
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(rest_mesh(cloth));
        app.world_mut()
            .spawn((
                ClothNode::new(cloth, mesh),
                GlobalTransform::from_translation(at),
                shown,
            ))
            .id()
    }

    /// The banner at `at`, shown.
    fn banner_at(app: &mut App, at: Vec3) -> Entity {
        let (places, indices) = banner();
        place_cloth(app, &cloth_of(&places, indices), at, InheritedVisibility::VISIBLE)
    }

    /// One frame of `seconds`.
    fn frame(app: &mut App, seconds: f32) {
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_secs_f32(seconds));
        app.update();
    }

    /// Whether any cloth's wind has run: its first update always starts a gust, drawing from the generator.
    fn wind_ran(app: &App) -> bool {
        format!("{:?}", app.world().resource::<ClothRandom>()) != format!("{:?}", ClothRandom::default())
    }

    /// The cloth's mesh positions, in its node's frame.
    fn drawn(app: &App, cloth: Entity) -> Vec<Vec3> {
        mesh_of(app, cloth)
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .expect("positions")
            .as_float3()
            .expect("float3")
            .iter()
            .map(|p| Vec3::from_array(*p))
            .collect()
    }

    fn moved_from_rest(app: &App, cloth: Entity) -> bool {
        let (rest, _) = banner();
        drawn(app, cloth)
            .iter()
            .zip(&rest)
            .any(|(now, was)| now.distance(*was) > 1e-3)
    }

    /// `set_cloth_simulation_in_tree` (0x005429E0) run once on `root` with `enable`.
    fn switch_tree(app: &mut App, root: Entity, enable: bool) {
        use bevy::ecs::system::RunSystemOnce;
        app.world_mut()
            .run_system_once(move |children: Query<&Children>, mut cloths: Query<&mut ClothNode>| {
                set_cloth_simulation_in_tree(root, enable, &children, &mut cloths);
            })
            .expect("the switch runs");
    }

    fn simulating(app: &App, cloth: Entity) -> bool {
        app.world().get::<ClothNode>(cloth).expect("cloth").simulating()
    }

    /// `ObjectNodeCloth::ObjectNodeCloth` (0x00564EB0) sets the simulation byte +0x447 to 1 (0x00564FF3): a new cloth
    /// simulates and steps with no switch ever given.
    #[test]
    fn object_node_cloth_0x00564eb0_a_new_cloth_simulates() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::new(50.0, 0.0, 0.0));
        assert!(simulating(&app, cloth));
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(moved_from_rest(&app, cloth));
    }

    /// `SetClothSimulationInTree` (0x005429E0) recurses through every child (0x00542A0F to 0x00542A3A): the root and
    /// each cloth at any depth below it are switched, a cloth outside the tree is not.
    #[test]
    fn set_cloth_simulation_in_tree_0x005429e0_reaches_every_cloth_at_any_depth() {
        let mut app = world_with(None);
        let root = spawn_cloth(&mut app);
        let middle = app.world_mut().spawn(ChildOf(root)).id();
        let child = spawn_cloth(&mut app);
        app.world_mut().entity_mut(child).insert(ChildOf(root));
        let grandchild = spawn_cloth(&mut app);
        app.world_mut().entity_mut(grandchild).insert(ChildOf(middle));
        let outside = spawn_cloth(&mut app);
        switch_tree(&mut app, root, false);
        assert!(!simulating(&app, root), "the root itself");
        assert!(!simulating(&app, child));
        assert!(!simulating(&app, grandchild), "under a node that is no cloth");
        assert!(simulating(&app, outside));
        switch_tree(&mut app, middle, true);
        assert!(simulating(&app, grandchild));
        assert!(!simulating(&app, root), "only the subtree asked");
        assert!(!simulating(&app, child));
    }

    /// `ObjectNodeCloth::Update` (0x00563950): with +0x447 clear (`DisableSimulation` 0x00563590) the update leaves at
    /// 0x00563AD3 before the wind and the steps, so the cloth keeps its pose and its wind does not run; switched on
    /// again (`EnableSimulation` 0x00563570) it steps.
    #[test]
    fn object_node_cloth_0x00563950_a_cloth_switched_off_keeps_its_pose_until_switched_on() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::new(50.0, 0.0, 0.0));
        switch_tree(&mut app, cloth, false);
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(!wind_ran(&app));
        assert!(!moved_from_rest(&app, cloth));
        switch_tree(&mut app, cloth, true);
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(wind_ran(&app));
        assert!(moved_from_rest(&app, cloth));
    }

    /// 0x00563A1A-0x00563A6C: a cloth whose centre is within the run distance of the camera steps and blows.
    #[test]
    fn a_near_cloth_steps() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::new(50.0, 0.0, 0.0));
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(wind_ran(&app));
        assert!(moved_from_rest(&app, cloth));
    }

    /// 0x00563A63, 0x00563B8C -> 0x00563D2E: a cloth farther than the run distance does not step and keeps its pose.
    #[test]
    fn a_far_cloth_keeps_its_pose() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(!wind_ran(&app));
        assert!(!moved_from_rest(&app, cloth));
    }

    /// Three held vertices in a row at x = `x`: a sheet whose centre is exactly (x, 0, 0).
    fn bar_at(app: &mut App, x: f32) {
        let places = [Vec3::new(x, -1.0, 0.0), Vec3::new(x, 1.0, 0.0), Vec3::new(x, 0.0, 0.0)];
        place_cloth(
            app,
            &cloth_of(&places, vec![0, 1, 2]),
            Vec3::ZERO,
            InheritedVisibility::VISIBLE,
        );
    }

    /// 0x00563A5E: `TEST AH, 0x41` takes equal as near: a centre exactly at the limit runs, just past it does not.
    #[test]
    fn a_cloth_at_the_limit_runs() {
        let limit = RUN_DISTANCE_SQUARED.sqrt();
        let mut app = world_with(Some(block()));
        bar_at(&mut app, limit);
        frame(&mut app, 0.05);
        assert!(wind_ran(&app));
        let mut app = world_with(Some(block()));
        bar_at(&mut app, limit + 0.01);
        frame(&mut app, 0.05);
        assert!(!wind_ran(&app));
    }

    /// 0x00563A5E: an unordered compare (a NaN distance) sets C0, C2 and C3 and is taken as near.
    #[test]
    fn a_nan_distance_runs() {
        let mut app = world_with(Some(block()));
        put_eye(&mut app, Vec3::NAN);
        banner_at(&mut app, Vec3::new(500.0, 0.0, 0.0));
        frame(&mut app, 0.05);
        assert!(wind_ran(&app));
    }

    /// `GetBoundingSphere` (0x00830780): the centre is the middle of the vertices' box, not their mean. Three vertices
    /// at x 0 and one at 202 put the box's middle at 101 (far) and the mean at 50.5 (near).
    #[test]
    fn the_centre_is_the_middle_of_the_box() {
        let places = [
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(202.0, 0.0, 0.0),
        ];
        let mut app = world_with(Some(block()));
        place_cloth(
            &mut app,
            &cloth_of(&places, vec![0, 1, 2, 1, 3, 2]),
            Vec3::ZERO,
            InheritedVisibility::VISIBLE,
        );
        frame(&mut app, 0.05);
        assert!(!wind_ran(&app));
    }

    /// 0x00563B6A: a cloth whose object is not shown does not step, however near.
    #[test]
    fn a_hidden_cloth_does_not_step() {
        let mut app = world_with(Some(block()));
        let (places, indices) = banner();
        let cloth = place_cloth(
            &mut app,
            &cloth_of(&places, indices),
            Vec3::ZERO,
            InheritedVisibility::HIDDEN,
        );
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(!wind_ran(&app));
        assert!(!moved_from_rest(&app, cloth));
    }

    /// 0x00563BDD-0x00563C60: the wind runs once a frame on the frame's time, and the cloth is handed its vector.
    #[test]
    fn the_wind_runs_once_a_frame_on_the_frames_time() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::ZERO);
        frame(&mut app, 0.05);
        let mut once = GustTrain::new(block());
        let mut random = paragon_core::physics::cloth_wind::ClothRandom::default();
        once.update(0.05, &mut random);
        assert_eq!(wind(&app, cloth).get_wind_vector(), once.get_wind_vector());
        // The scene's substep, which the sheet is solved by, would have advanced it differently.
        let mut stepped = GustTrain::new(block());
        let mut random = paragon_core::physics::cloth_wind::ClothRandom::default();
        stepped.update(MAX_TIMESTEP, &mut random);
        assert_ne!(stepped.get_wind_vector(), once.get_wind_vector());
    }

    /// 0x00563C54 is past the gate: a cloth that does not run passes no time on its wind, and draws nothing.
    #[test]
    fn a_cloth_that_does_not_run_holds_its_wind() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::ZERO);
        frame(&mut app, 0.05);
        let before = wind(&app, cloth);
        let drawn_before = format!("{:?}", app.world().resource::<ClothRandom>());
        // The camera walks away: the sheet stays where it was born.
        let eye = app
            .world_mut()
            .query_filtered::<Entity, With<Camera3d>>()
            .iter(app.world())
            .next()
            .expect("camera");
        app.world_mut()
            .entity_mut(eye)
            .insert(GlobalTransform::from_translation(Vec3::new(500.0, 0.0, 0.0)));
        frame(&mut app, 0.05);
        assert_eq!(wind_of(&app, cloth), format!("{before:?}"));
        assert_eq!(format!("{:?}", app.world().resource::<ClothRandom>()), drawn_before);
    }

    /// Moves the eye to `at` in the game's frame (the root is the identity).
    fn put_eye(app: &mut App, at: Vec3) {
        let mut cameras = app.world_mut().query_filtered::<&mut GlobalTransform, With<Camera3d>>();
        for mut eye in cameras.iter_mut(app.world_mut()) {
            *eye = GlobalTransform::from_translation(at);
        }
    }

    fn remove_eye(app: &mut App) {
        let mut cameras = app.world_mut().query_filtered::<Entity, With<Camera3d>>();
        let eyes: Vec<Entity> = cameras.iter(app.world()).collect();
        for eye in eyes {
            app.world_mut().despawn(eye);
        }
    }

    /// The cloth's wind as it stands, every field.
    fn wind_of(app: &App, cloth: Entity) -> String {
        format!("{:?}", wind(app, cloth))
    }

    /// 0x00563A2E-0x00563A56: the squares are summed above float precision and only the sum is rounded to a float.
    /// A square of 0.0175 is under half a float's step at 10000 and is lost alone; two of them together pass it.
    #[test]
    fn the_squares_are_summed_before_rounding() {
        let limit = RUN_DISTANCE_SQUARED.sqrt();
        let mut app = world_with(Some(block()));
        bar_at(&mut app, 0.0);
        put_eye(&mut app, Vec3::new(limit, 0.0175, 0.0));
        frame(&mut app, 0.05);
        assert!(wind_ran(&app));
        let mut app = world_with(Some(block()));
        bar_at(&mut app, 0.0);
        put_eye(&mut app, Vec3::new(limit, 0.0175, 0.0175));
        frame(&mut app, 0.05);
        assert!(!wind_ran(&app));
    }

    /// 0x005639EF, 0x00563A0A: with no camera the far byte is not written and the update goes on as last judged.
    #[test]
    fn with_no_camera_the_far_flag_is_kept() {
        // Judged far, then no camera: still far.
        let mut app = world_with(Some(block()));
        banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
        frame(&mut app, 0.05);
        remove_eye(&mut app);
        frame(&mut app, 0.05);
        assert!(!wind_ran(&app));

        // Judged near, then no camera: still running.
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::ZERO);
        frame(&mut app, 0.05);
        let before = wind_of(&app, cloth);
        remove_eye(&mut app);
        frame(&mut app, 0.05);
        assert_ne!(wind_of(&app, cloth), before);

        // Never judged (0x0056507A leaves a new cloth not far): it runs.
        let mut app = world_with(Some(block()));
        remove_eye(&mut app);
        banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
        frame(&mut app, 0.05);
        assert!(wind_ran(&app));
    }

    /// Gives the eye, at the origin looking along -z, a frustum of a quarter turn each way from a tenth of a metre on.
    fn give_eye_a_frustum(app: &mut App) {
        // Bevy's own perspective projection, and the frustum it gives a camera standing unturned at the origin: the far
        // plane 1000 m out along the view.
        let projection = PerspectiveProjection {
            fov: std::f32::consts::FRAC_PI_2,
            aspect_ratio: 1.0,
            near: 0.1,
            far: 1000.0,
            ..Default::default()
        };
        let frustum = bevy::camera::CameraProjection::compute_frustum(&projection, &GlobalTransform::IDENTITY);
        let mut cameras = app.world_mut().query_filtered::<Entity, With<Camera3d>>();
        let eyes: Vec<Entity> = cameras.iter(app.world()).collect();
        for eye in eyes {
            app.world_mut().entity_mut(eye).insert(frustum);
        }
    }

    /// While a cloth's bounding sphere is outside the camera's frustum the cloth shall be frozen where it is, its wind
    /// not advanced; while it is inside it shall step. [IGenericMeshFrustumCuller::TestNode 0x00A24930 writes the
    /// cloth's gate from TestSphere; ObjectNodeCloth::Update 0x00563950 tests it at 0x00563B6A-0x00563B93]
    #[test]
    fn a_cloth_out_of_the_cameras_view_is_frozen() {
        // Behind the eye: frozen, its wind never run.
        let mut app = world_with(Some(block()));
        give_eye_a_frustum(&mut app);
        let behind = banner_at(&mut app, Vec3::new(0.0, 0.0, 20.0));
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(!wind_ran(&app));
        assert!(!moved_from_rest(&app, behind));

        // In front of it: it runs.
        let mut app = world_with(Some(block()));
        give_eye_a_frustum(&mut app);
        banner_at(&mut app, Vec3::new(0.0, 0.0, -20.0));
        frame(&mut app, 0.05);
        assert!(wind_ran(&app));
    }

    /// 0x00563BF8, 0x00563BFB: a running cloth with no vertices leaves before its wind: nothing is drawn.
    #[test]
    fn a_cloth_with_no_vertices_leaves_its_wind() {
        let mut app = world_with(Some(block()));
        let cloth = app
            .world_mut()
            .spawn((
                ClothNode::new(&cloth_of(&[], Vec::new()), Handle::default()),
                GlobalTransform::IDENTITY,
                InheritedVisibility::VISIBLE,
            ))
            .id();
        frame(&mut app, 0.05);
        let untouched = format!("{:?}", GustTrain::new(block()));
        assert_eq!(wind_of(&app, cloth), untouched);
        assert!(!wind_ran(&app));
    }

    /// 0x00563A6C, 0x00563B8C: the far byte is measured again each frame, so a far cloth runs once the camera is near.
    #[test]
    fn a_far_cloth_runs_again_once_near() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
        frame(&mut app, 0.05);
        assert!(!wind_ran(&app));
        put_eye(&mut app, Vec3::new(190.0, 0.0, 0.0));
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(wind_ran(&app));
        assert!(moved_from_rest(&app, cloth));
    }

    /// The banner with a texture coordinate of its own at every vertex.
    fn marked_banner() -> Cloth {
        let (places, indices) = banner();
        let mut cloth = cloth_of(&places, indices);
        cloth.uvs = (0..places.len())
            .map(|i| [i as f32 * 0.25, 1.0 - i as f32 * 0.5])
            .collect();
        cloth
    }

    /// A mesh's texture coordinate set.
    fn uvs_of(mesh: &Mesh, set: bevy::mesh::MeshVertexAttribute) -> Vec<[f32; 2]> {
        match mesh.attribute(set).expect("uvs") {
            bevy::mesh::VertexAttributeValues::Float32x2(uvs) => uvs.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn mesh_of(app: &App, cloth: Entity) -> Mesh {
        let handle = &app.world().get::<ClothNode>(cloth).expect("cloth").mesh;
        app.world()
            .resource::<Assets<Mesh>>()
            .get(handle)
            .expect("mesh")
            .clone()
    }

    /// 0x00565231-0x0056525A, `CreateMeshData` 0x005655AE: every texture coordinate set of the cloth's mesh is the
    /// rest mesh's.
    #[test]
    fn every_uv_set_is_the_rest_meshs() {
        let cloth = marked_banner();
        let mesh = rest_mesh(&cloth);
        assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_0), cloth.uvs);
        assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_1), cloth.uvs);
    }

    /// 0x0056521A-0x0056522A: only the normal's slot takes the simulation's output; the cloth steps and its texture
    /// coordinates stay the rest mesh's.
    #[test]
    fn stepping_keeps_the_uvs() {
        let mut app = world_with(Some(block()));
        let cloth = marked_banner();
        let node = place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
        for _ in 0..5 {
            frame(&mut app, 0.05);
        }
        assert!(moved_from_rest(&app, node));
        let mesh = mesh_of(&app, node);
        assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_0), cloth.uvs);
        assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_1), cloth.uvs);
    }

    /// 0x00565227 (`CreateMeshData`'s normal slot): the cloth's normals are the simulation's, those of the sheet as it
    /// lies, not the rest mesh's.
    #[test]
    fn the_normals_are_the_simulations() {
        let mut app = world_with(Some(block()));
        let cloth = marked_banner();
        let node = place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
        for _ in 0..20 {
            frame(&mut app, 0.05);
        }
        let places = drawn(&app, node);
        let lying = Sheet::new(&places, &cloth.indices, &[]).normals();
        let mesh = mesh_of(&app, node);
        let normals = mesh
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .expect("normals")
            .as_float3()
            .expect("float3");
        let rest: Vec<[f32; 3]> = rest_mesh(&cloth)
            .attribute(Mesh::ATTRIBUTE_NORMAL)
            .expect("normals")
            .as_float3()
            .expect("float3")
            .to_vec();
        for (drawn, lies) in normals.iter().zip(&lying) {
            assert!(Vec3::from_array(*drawn).distance(*lies) < 1e-4, "{drawn:?} {lies}");
        }
        assert_ne!(normals.to_vec(), rest);
    }

    /// `SetWind` (0x005329C0) stores the wind as the world's (+0x4): a cloth sampling the world's wind after it takes
    /// that wind's numbers.
    #[test]
    fn a_cloth_takes_the_wind_set_as_the_worlds() {
        let mut app = world_with(Some(block()));
        let cloth = spawn_cloth(&mut app);
        app.update();
        assert_eq!(taken(&app, cloth), Some(block()));
    }

    /// `SetWind` (0x005329C0) re-points every wind proxy (`UpdateWindProxies` 0x005324E0) at the new wind: what
    /// samples after a later `SetWind` reads the new wind, never the one it replaced.
    #[test]
    fn a_later_wind_replaces_the_one_before() {
        let mut app = world_with(Some(block()));
        let first = spawn_cloth(&mut app);
        app.update();
        let next = ClothWindBlock {
            world_strength: 3.0,
            world_direction: [0.0, 1.0, 0.0],
            ..block()
        };
        app.insert_resource(LevelClothWind(Some(next)));
        app.world_mut().despawn(first);
        let second = spawn_cloth(&mut app);
        app.update();
        assert_eq!(taken(&app, second), Some(next));
    }
}
