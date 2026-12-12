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
//!   With a renderer, GPU compute steps the sheet and writes the vertices by default.
//!   Set `PARAGON_GPU_CLOTH=0` to use the CPU sheet and vertex writer.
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
mod sheet;
mod simulation;
#[cfg(test)]
mod tests;

use crate::render::dynamic_mesh::VertexWrites;
use crate::vector::{ToCore, ToGlam};
use bevy::mesh::{MeshVertexAttribute, VertexAttributeValues};
use bevy::prelude::*;
use paragon_assets::Cloth;
use paragon_core::physics::cloth::Attachment;
use paragon_core::physics::cloth_wind::{ClothWindBlock, GustTrain, bounding_sphere_centre, bounding_sphere_radius};
use paragon_core::physics::physics_scene::MAX_TIMESTEP;

pub use sheet::{ClothShape, cloth_shapes_for_node, held_vertices, rest_mesh, shape_held_vertices, top_row};

/// The physics scene's gravity along z, which a cloth with the gravity flag falls by: -9.8 (`g_physicsGravityZ`, the
/// float at 0x00B27634, given to the scene's description by `CreateScene` 0x00837410), not standard gravity's 9.81.
const SCENE_GRAVITY_Z: f32 = -9.8;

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

/// A cloth node in play: its rest mesh, its solver and wind, and its sheet once it has first run.
#[derive(Component)]
pub struct ClothNode {
    rest: Vec<Vec3>,
    indices: Vec<u32>,
    solver: Solver,
    /// The file's attachment list, which says where the sheet is held.
    attachments: Vec<Attachment>,
    /// Vertices held by exact `.phy` shape containment (`AttachToShapes`, 0x008304F0); empty falls back to `top_row`.
    shape_held: Vec<usize>,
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
    solve_frame: Option<simulation::ClothSolveFrame>,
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
        Self::with_shape_held(cloth, mesh, Vec::new())
    }

    pub fn with_shape_held(cloth: &Cloth, mesh: Handle<Mesh>, shape_held: Vec<usize>) -> Self {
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
            shape_held,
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

fn sheet_bounds(places: &[Vec3]) -> (Vec3, f32) {
    if places.is_empty() {
        return (Vec3::ZERO, 0.0);
    }
    let (low, high) = places
        .iter()
        .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
    (
        bounding_sphere_centre(low.core(), high.core()).glam(),
        bounding_sphere_radius(low.core(), high.core()),
    )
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
        let setting = crate::settings::Settings::in_world(app.world())
            .graphics
            .gpu_cloth
            .clone();
        compute::install(app, setting.as_deref());
        if !app.is_plugin_added::<crate::movement::ground::PhysicsClockPlugin>() {
            app.add_plugins(crate::movement::ground::PhysicsClockPlugin);
        }
        app.init_resource::<ClothRandom>()
            .init_resource::<VertexWrites>()
            .init_resource::<LevelClothWind>();
        simulation::install(app);
    }
}
