//! Cloth (issue #363; DAOLib dev/SCENE.md section 8, the exe read as `ObjectNodeCloth` 0x00563950 and `ClothWind` 0x00586850):
//! the banners, flags and tent cloth of a level, a model's `nclt` nodes.
//!
//! - **The game**: PhysX 2.x cloth (a cooked mesh, `PhysicsCloth::CreateNxCloth` 0x008308B0) under the node, drawn from
//!   the simulated vertices every frame with an identity world matrix (the vertices are PhysX's, in world space; only the
//!   texture coordinates come from the rest mesh, 0x005651F0). Collision is always off (0x00830C30), the file's flags
//!   set gravity, bending and damping, the attachments (type 1, 0x008304F0) hold the cloth to the physics shapes of the
//!   object. The wind is the level's: each cloth takes the `.wnd`'s cloth block once, at its first update (the sample
//!   interval is 10000 s, 0x00AFB900), and runs [`GustTrain`] (`ClothWind::Update`) from then on, handing the cloth
//!   `direction * strength` as its wind acceleration (0x005865B0, 0x00563CA3).
//! - **The run gate** (0x00563A3A-0x00563B93): the cloth steps only while its centre is within 100 m of the camera
//!   (`d^2 <= 10000.0`, 0x00BF87B0) and its object is shown; otherwise it is made static and keeps its last pose, and
//!   steps again when the test passes.
//! - **Here**: a position-based sheet (stretch along every edge, bending across every shared edge, the top row held)
//!   stands for PhysX's solver, which Paragon does not step (its scene only answers queries). The mesh is rewritten
//!   from it each frame in the node's own frame, which is the game's world frame turned back by the node's matrix:
//!   the same picture as an identity matrix, with the node's place in the scene graph kept.
//!
//! Inferred (#169): which vertices the attachments hold (the game attaches to the physics shapes of the object,
//! 0x008304F0, and PhysX takes the vertices the shapes overlap: here the top row of the sheet in the game's z); the
//! solver (stiffness per iteration, damping per step); the wind acceleration applied along each vertex normal; the
//! generator's seed.
//!
//! The level's wind a cloth samples (settled, #169): `ClothWind::SampleWorldWind` asks the scene's `SpeedTreeWorld` for a
//! wind proxy (`CreateWindProxy` 0x00536570: `WindProxy` 0x0052E630 draws `rand() / 32767` once, and
//! `GetWindByFraction` 0x0052D060, core's `Wind::get_wind_by_fraction`, takes `wind[trunc(5 * (fraction - 1e-5))]` of the
//! five `CSpeedTreeWind::WindInstance`s,
//! re-picked by `UpdateWindProxies` 0x005324E0 when `SetWind` 0x005329C0 gives the world a new wind), and reads that
//! instance's strength (the smoother's +0x48) and direction (+0x54, +0x64, +0x74). `LoadWnd` 0x00A57680 gives all five
//! the file's `WndStrength` and `WndDirection` (`SetStrengthAndDirection` 0x00A56450, `all` true, which fills both the
//! target and the current of each smoother), and nothing advances them afterwards: `SpeedTreeWorld::Update` 0x0052E5A0
//! calls `Advance` only when `g_debugSpeedTreeWorldTime` (0x00C31668) has grown by 0.001, and nothing in the exe writes
//! it. So every instance answers the file's strength and direction for ever, the pick changes nothing seen, and
//! [`GustTrain::sample`] taking them from the block is the exe's. The proxy's `rand()` is the only trace of the pick, one
//! draw of the C runtime's stream a cloth, which no game rule observes.

use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use daolib_sys::{Cloth, ClothWindBlock};

/// A cloth farther than this from the camera (centre to eye, squared; 0x00BF87B0 is 10000.0) is made static.
pub const RUN_DISTANCE_SQUARED: f32 = 10000.0;

/// `ClothWindChannel::Advance`'s clamp on dt (0x00AF70B0, 0x00AFAFF8).
const MOST_STEP: f32 = 0.05;

/// The time step the sheet is solved at.
const STEP: f32 = 1.0 / 60.0;

/// The steps one frame may take.
const MOST_STEPS: usize = 4;

/// The world sample interval the cloth's blueprint gives (0x00AFB900): the level's wind is read once per cloth.
const SAMPLE_INTERVAL: f32 = 10000.0;

/// How near the top of the sheet a vertex must be to be held, in metres.
const HELD_BAND: f32 = 0.02;

/// 1/32767, the double at 0x00AF7EB0 a 15-bit random number is scaled by to 0..=1 (core's `random_unit_float` reads the
/// same constant).
const UNIT_SCALE: f64 = 3.051_850_947_599_719e-5;

/// 2/32767, the double at 0x00AF7EB8 a gust direction's 15-bit random numbers are scaled by (read at 0x0058698D; the
/// lamp flicker's `SCALE` is the same constant).
const SIGNED_SCALE: f64 = 6.103_701_895_199_438e-5;

/// `PhysicsCloth::GetBoundingSphere`'s halving of the bounds' min + max for the centre: the double at 0x00AE70F8
/// (read at 0x008307FC).
const BOUNDS_HALF: f32 = 0.5;

/// The generator of `RandomFloatInRange` and the gust directions: MSVC's `rand` on its own stream ([0x00C32238],
/// 0x00586770), never seeded in the game; the seed is inferred.
#[derive(Resource, Debug, Clone)]
pub struct ClothRandom(u32);

impl Default for ClothRandom {
    fn default() -> Self {
        Self(1)
    }
}

impl ClothRandom {
    fn raw(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(0x343FD).wrapping_add(0x269EC3);
        ((self.0 >> 16) & 0x7FFF) as f32
    }

    /// `RandomFloatInRange` (0x00586770): the next 15 bits times [`UNIT_SCALE`] in double, kept as a float
    /// (0x00586791-0x0058679A), then `(most - least) * that + least` on the x87, rounded to a float once
    /// (0x0058679D-0x005867B0).
    fn random_float_in_range(&mut self, [least, most]: [f32; 2]) -> f32 {
        let unit = (f64::from(self.raw()) * UNIT_SCALE) as f32;
        ((f64::from(most) - f64::from(least)) * f64::from(unit) + f64::from(least)) as f32
    }

    /// A gust direction component (`ClothWind::Update` 0x00586983-0x005869EB): the 15 bits times [`SIGNED_SCALE`] in
    /// double, less 1, rounded to a float once.
    fn signed(&mut self) -> f32 {
        (f64::from(self.raw()) * SIGNED_SCALE - 1.0) as f32
    }
}

/// One of the wind's four channels (`ClothWindChannel`): a value chasing its target.
#[derive(Debug, Clone, Copy, Default)]
struct Channel {
    target: f32,
    current: f32,
    last_step: f32,
    last_dt: f32,
}

impl Channel {
    fn set(&mut self, value: f32) {
        self.target = value;
    }

    /// `ClothWindChannel::Advance` (0x00586270): the current value goes `(dt * response) * (target - current)` nearer
    /// (one rounding to a float, 0x00586291-0x0058629E), dt cut to 0.05 s only when greater (a NaN dt stays,
    /// 0x0058627C). With a limit (any but 0; a NaN limit counts, 0x005862B0), a step strictly larger than the last
    /// (0x005862DA), with dt and the last dt both positive (0x005862E9, 0x005862F9), is held to `limit` per second:
    /// the rate is raised to `-limit` and then cut to `limit`, each only on an ordered compare (0x00586322, 0x00586337),
    /// so a negative limit gives `limit` and a NaN limit leaves the rate. The step and dt are kept.
    fn advance(&mut self, dt: f32, response: f32, limit: f32) {
        let dt = if dt > MOST_STEP { MOST_STEP } else { dt };
        let mut step =
            ((f64::from(dt) * f64::from(response)) * (f64::from(self.target) - f64::from(self.current))) as f32;
        if limit != 0.0 {
            if step.abs() > self.last_step.abs() && dt > 0.0 && self.last_dt > 0.0 {
                let mut rate = step / dt;
                if -limit > rate {
                    rate = -limit;
                }
                if rate > limit {
                    rate = limit;
                }
                step = rate * dt;
            }
            self.last_step = step;
            self.last_dt = dt;
        }
        self.current += step;
    }
}

/// A cloth's wind (`GraphicsStructures::ClothWind`, 0x005867C0 and 0x00586850): a base wind taken from the level once,
/// and a train of gusts and calms over it, smoothed by four channels (strength and the direction's three).
#[derive(Debug, Clone)]
pub struct GustTrain {
    block: ClothWindBlock,
    /// Seconds to the next sample of the level (+0x5C): 0 at the start, so the first update samples.
    sample_in: f32,
    /// The base direction (+0x00) and strength (+0x60).
    direction: Vec3,
    base_strength: f32,
    /// The current gust's extra strength (+0x64), the seconds left of the gust or calm (+0x68), whether in a gust
    /// (+0x6C) and its direction offset (+0x70).
    extra: f32,
    left: f32,
    in_gust: bool,
    offset: Vec3,
    strength: Channel,
    axes: [Channel; 3],
}

impl GustTrain {
    /// A train over the level's `.wnd` (flags +0x50, +0x51 and +0x52 on, as every cloth's blueprint leaves them
    /// 0x0058E581-0x0058E599). With no wind file, nothing blows.
    ///
    /// The state is `ClothWind::ClothWind`'s (0x005867C0): the direction (+0x00) and everything else zero, and its
    /// `Reset` (0x005864E0, called at 0x00586847) leaves the gust, the sample countdown and all four channels zero.
    pub fn new(block: ClothWindBlock) -> Self {
        Self {
            block,
            sample_in: 0.0,
            direction: Vec3::ZERO,
            base_strength: 0.0,
            extra: 0.0,
            left: 0.0,
            in_gust: false,
            offset: Vec3::ZERO,
            strength: Channel::default(),
            axes: [Channel::default(); 3],
        }
    }

    /// `SampleWorldWind` (0x005865F0): the base direction is the gust offset (+0x70) plus the level's, normalised by
    /// `Vector3::Normalized` (0x00451A30, called at 0x00586727: (1, 0, 0) for a squared length of 1e-6 or less), and
    /// set as the three direction channels' targets (+0x90, +0xA0, +0xB0); the base strength (+0x60) is the level's
    /// (+0x58) times the block's (+0x18).
    pub fn sample_world_wind(&mut self) {
        let world = Vec3::from_array(self.block.world_direction);
        self.direction = (self.offset + world).core().normalized().glam();
        self.base_strength = self.block.world_strength * self.block.strength;
        for (channel, value) in self.axes.iter_mut().zip(self.direction.to_array()) {
            channel.set(value);
        }
    }

    /// `ClothWind::Update` (0x00586850): the time left of the gust or calm and the sample countdown go down by dt; a
    /// countdown below 0 samples the level (0x00586895-0x005868AB, a NaN does not). Time left below 0 (0x005868B4, a NaN
    /// is not) ends a gust (no extra strength, the base direction as the targets, no offset, a calm of the interval's
    /// length) or ends a calm (a gust's strength and length drawn, its offset the normalised random direction times the
    /// direction change, the targets the base direction plus the offset, normalised). Then the strength's target is the
    /// extra plus the base, and all four channels advance by dt.
    pub fn update(&mut self, dt: f32, random: &mut ClothRandom) {
        self.left -= dt;
        self.sample_in -= dt;
        if self.sample_in < 0.0 {
            self.sample_world_wind();
            self.sample_in = SAMPLE_INTERVAL;
        }
        if self.left < 0.0 {
            if self.in_gust {
                // A calm: no extra strength, the base direction again.
                self.extra = 0.0;
                for (channel, value) in self.axes.iter_mut().zip(self.direction.to_array()) {
                    channel.set(value);
                }
                self.offset = Vec3::ZERO;
                self.left = random.random_float_in_range(self.block.gust_interval);
                self.in_gust = false;
            } else {
                self.extra = random.random_float_in_range(self.block.gust_strength);
                self.left = random.random_float_in_range(self.block.gust_duration);
                // The draws r1, r2, r3 go to z, y, x of the axis ratio's vector (0x0058694D-0x005869FF).
                let (r1, r2, r3) = (random.signed(), random.signed(), random.signed());
                let ratio = Vec3::from_array(self.block.gust_axis_ratio);
                // Normalised by `Vector3::Normalized` (CALL 0x00451A30 at 0x00586A02: (1, 0, 0) when too short), then
                // scaled by the direction change and kept so (0x00586A0D-0x00586A2F): the offset a later sample adds.
                let unit = (Vec3::new(r3, r2, r1) * ratio).core().normalized();
                self.offset = unit.glam() * self.block.gust_direction_change;
                // The base direction plus the offset, normalised likewise (0x00586A32-0x00586A4A).
                let turned = (self.offset + self.direction).core().normalized();
                for (channel, value) in self.axes.iter_mut().zip(turned.to_array()) {
                    channel.set(value);
                }
                self.in_gust = true;
            }
        }
        self.strength.set(self.extra + self.base_strength);
        let (response, limit) = (self.block.response, self.block.response_limit);
        self.strength.advance(dt, response, limit);
        for channel in &mut self.axes {
            channel.advance(dt, response, limit);
        }
    }

    /// `GetWindVector` (0x005865B0): the direction channels each times the strength channel; the direction is not
    /// renormalised after the smoothing.
    pub fn get_wind_vector(&self) -> Vec3 {
        Vec3::new(self.axes[0].current, self.axes[1].current, self.axes[2].current) * self.strength.current
    }
}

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
            // The description's constructor gives 5 (0x0058E4B5); a file with none keeps it.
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

/// The sheet: particles joined along the mesh's edges, the top row held.
#[derive(Debug, Clone)]
pub struct Sheet {
    pub places: Vec<Vec3>,
    before: Vec<Vec3>,
    held: Vec<Option<Vec3>>,
    /// Edges as (a, b, rest length) for stretch, and the opposite corners of each shared edge for bending.
    stretch: Vec<(usize, usize, f32)>,
    bend: Vec<(usize, usize, f32)>,
    indices: Vec<u32>,
}

/// The vertices to hold: those within [`HELD_BAND`] of the highest in the game's z (inferred, see the module).
pub fn top_row(rest: &[Vec3]) -> Vec<usize> {
    let top = rest.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    (0..rest.len()).filter(|&i| rest[i].z >= top - HELD_BAND).collect()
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
            held: (0..rest.len()).map(|i| held.contains(&i).then_some(rest[i])).collect(),
            stretch,
            bend,
            indices: indices.to_vec(),
        }
    }

    /// The vertex normals of the sheet as it lies, area weighted.
    pub fn normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.places.len()];
        for t in self.indices.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let n = (self.places[b] - self.places[a]).cross(self.places[c] - self.places[a]);
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
        normals.into_iter().map(|n| n.normalize_or(Vec3::Z)).collect()
    }

    /// One step: verlet over gravity, the file's external acceleration and the wind (along each vertex's normal,
    /// either side), damping per step, then the constraints `iterations` times with the held vertices fixed.
    pub fn step(&mut self, dt: f32, solver: &Solver, wind: Vec3) {
        let normals = if wind == Vec3::ZERO { Vec::new() } else { self.normals() };
        let mut accel = solver.external;
        if solver.gravity {
            accel += Vec3::new(0.0, 0.0, -9.81);
        }
        let keep = if solver.damped { 1.0 - solver.damping } else { 1.0 };
        for i in 0..self.places.len() {
            if let Some(at) = self.held[i] {
                self.places[i] = at;
                self.before[i] = at;
                continue;
            }
            let a = accel + normals.get(i).map_or(Vec3::ZERO, |n| *n * n.dot(wind));
            let now = self.places[i];
            self.places[i] = now + (now - self.before[i]) * keep + a * dt * dt;
            self.before[i] = now;
        }
        for _ in 0..solver.iterations {
            self.relax(solver.stretch, false);
            if solver.bending {
                self.relax(solver.bend, true);
            }
        }
    }

    fn relax(&mut self, stiffness: f32, bending: bool) {
        let list = if bending { &self.bend } else { &self.stretch };
        for &(a, b, length) in list.clone().iter() {
            let delta = self.places[b] - self.places[a];
            let distance = delta.length();
            if distance < 1e-6 {
                continue;
            }
            let correction = delta * ((distance - length) / distance * stiffness);
            let (wa, wb) = (self.held[a].is_none(), self.held[b].is_none());
            match (wa, wb) {
                (true, true) => {
                    self.places[a] += correction * 0.5;
                    self.places[b] -= correction * 0.5;
                }
                (true, false) => self.places[a] += correction,
                (false, true) => self.places[b] -= correction,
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
    mesh: Handle<Mesh>,
    wind: Option<GustTrain>,
    sheet: Option<Sheet>,
    owed: f32,
    /// Whether the camera was last measured farther than [`RUN_DISTANCE_SQUARED`] from the sheet's centre (+0x5AD,
    /// clear in a new node, 0x0056507A); kept while there is no camera to measure from (0x005639EF, 0x00563A0A).
    far: bool,
}

/// The level's `.wnd` cloth block, when the area has a wind file.
#[derive(Resource, Default, Clone, Copy)]
pub struct LevelClothWind(pub Option<ClothWindBlock>);

impl ClothNode {
    pub fn new(cloth: &Cloth, mesh: Handle<Mesh>) -> Self {
        Self {
            rest: cloth.positions.iter().map(|p| Vec3::from_array(*p)).collect(),
            indices: cloth.indices.clone(),
            solver: Solver::of(cloth),
            mesh,
            wind: None,
            sheet: None,
            owed: 0.0,
            far: false,
        }
    }
}

/// The cloth's mesh at rest, in the node's frame: positions, normals, texture coordinates twice (the second the
/// lightmap set the shaders' layout has) and a tangent frame the Cloth1 shader does not read (the game leaves it zero).
pub fn rest_mesh(cloth: &Cloth) -> Mesh {
    let places: Vec<[f32; 3]> = cloth.positions.clone();
    let rest: Vec<Vec3> = places.iter().map(|p| Vec3::from_array(*p)).collect();
    let sheet = Sheet::new(&rest, &cloth.indices, &[]);
    let normals: Vec<[f32; 3]> = sheet.normals().iter().map(|n| n.to_array()).collect();
    let tangents: Vec<[f32; 4]> = sheet
        .normals()
        .iter()
        .map(|n| n.any_orthonormal_vector().extend(1.0).to_array())
        .collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, places)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, cloth.uvs.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, cloth.uvs.clone())
        .with_inserted_indices(Indices::U32(cloth.indices.clone()))
}

/// The run gate's distance test (0x00563A1A-0x00563A73): the camera less the sphere's centre, `(y^2 + x^2) + z^2` on the
/// x87 and stored as a float, is near unless it is greater than [`RUN_DISTANCE_SQUARED`] (`TEST AH, 0x41` takes less,
/// equal and unordered alike), so a NaN is near.
fn is_near(apart: Vec3) -> bool {
    let [x, y, z] = apart.to_array().map(f64::from);
    let squared = ((y * y + x * x) + z * z) as f32;
    squared.partial_cmp(&RUN_DISTANCE_SQUARED) != Some(std::cmp::Ordering::Greater)
}

/// `ObjectNodeCloth::Update` (0x00563950) for every cloth: the run gate, the wind, the sheet's steps, the mesh.
///
/// The far flag is measured only when there is a camera and kept otherwise (0x005639EF, 0x00563A0A); the rest of the
/// update goes on either way. A cloth that runs advances its wind once a frame on the frame's time, and only when its
/// sheet has vertices (0x00563BF8), and that one wind is the wind of every step the sheet takes in the frame
/// (0x00563C54-0x00563CF2).
fn simulate_cloth(
    time: Res<Time>,
    wind: Res<LevelClothWind>,
    mut random: ResMut<ClothRandom>,
    cameras: Query<&GlobalTransform, With<Camera3d>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut cloths: Query<(&mut ClothNode, &GlobalTransform, &InheritedVisibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
) {
    let Ok(root) = roots.single() else {
        return;
    };
    let eye = cameras.iter().next();
    let dt = time.delta_secs();
    let to_game = root.affine().inverse();
    for (mut cloth, node, shown) in &mut cloths {
        let world_from_node = Mat4::from(to_game) * node.to_matrix();
        let sheet_born = cloth.sheet.is_none();
        if sheet_born {
            let rest: Vec<Vec3> = cloth
                .rest
                .iter()
                .map(|p| world_from_node.transform_point3(*p))
                .collect();
            let held = top_row(&rest);
            cloth.sheet = Some(Sheet::new(&rest, &cloth.indices.clone(), &held));
            cloth.wind = wind.0.map(GustTrain::new);
        }
        // The camera in the game's frame against the sheet's centre (0x00563A3A-0x00563A73).
        if let Some(eye) = eye {
            let eye_game = to_game.transform_point3(eye.translation());
            let centre = {
                let places = &cloth.sheet.as_ref().expect("sheet").places;
                let (low, high) = places
                    .iter()
                    .fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
                (low + high) * BOUNDS_HALF
            };
            cloth.far = !is_near(eye_game - centre);
        }
        let runs = shown.get() && !cloth.far;
        let mut moved = sheet_born;
        if runs {
            // The wind runs once a frame on the frame's time and is handed to the cloth for its steps
            // (0x00563BD8-0x00563CF2); a sheet with no vertices leaves before it (0x00563BF8).
            let has_vertices = !cloth.sheet.as_ref().expect("sheet").places.is_empty();
            let blow = match cloth.wind.as_mut() {
                Some(train) if has_vertices => {
                    train.update(dt, &mut random);
                    train.get_wind_vector()
                }
                _ => Vec3::ZERO,
            };
            cloth.owed = (cloth.owed + dt).min(STEP * MOST_STEPS as f32);
            while cloth.owed >= STEP {
                cloth.owed -= STEP;
                let solver = cloth.solver;
                cloth.sheet.as_mut().expect("sheet").step(STEP, &solver, blow);
                moved = true;
            }
        }
        if !moved {
            continue;
        }
        let local_from_game = node.to_matrix().inverse() * root.to_matrix();
        let sheet = cloth.sheet.as_ref().expect("sheet");
        let places: Vec<[f32; 3]> = sheet
            .places
            .iter()
            .map(|p| local_from_game.transform_point3(*p).to_array())
            .collect();
        let normals: Vec<[f32; 3]> = {
            let local = Mat3::from_mat4(local_from_game);
            sheet
                .normals()
                .iter()
                .map(|n| (local * *n).normalize_or(Vec3::Y).to_array())
                .collect()
        };
        if let Some(mut mesh) = meshes.get_mut(&cloth.mesh) {
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, places);
            mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
        }
    }
}

pub struct ClothPlugin;

impl Plugin for ClothPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ClothRandom>()
            .init_resource::<LevelClothWind>()
            .add_systems(PostUpdate, simulate_cloth.after(TransformSystems::Propagate));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_channel_chases_its_target_and_clamps_dt() {
        let mut c = Channel::default();
        c.set(1.0);
        c.advance(1.0, 2.0, 0.0);
        // dt is held to 0.05: a step of 1 * 0.05 * 2.
        assert!((c.current - 0.1).abs() < 1e-6);
    }

    #[test]
    fn a_limit_holds_a_growing_step_to_its_rate() {
        let mut c = Channel::default();
        c.set(100.0);
        c.advance(0.05, 10.0, 7.0);
        // The first step has no earlier dt to compare with; it is kept whole and recorded.
        assert!((c.current - 50.0).abs() < 1e-4);
        c.target = 1000.0;
        c.advance(0.05, 10.0, 7.0);
        // The step grew: held to limit * dt.
        assert!((c.current - 50.35).abs() < 1e-3);
    }

    /// A channel chasing `target` from 0, having last stepped `last_step` over `last_dt`.
    fn channel(target: f32, last_step: f32, last_dt: f32) -> Channel {
        Channel {
            target,
            current: 0.0,
            last_step,
            last_dt,
        }
    }

    /// 0x00586274-0x0058628D: dt is cut to [`MOST_STEP`] only when greater; at or under it, dt is used as given.
    #[test]
    fn the_dt_is_cut_only_past_the_cap() {
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(MOST_STEP, 2.0, 0.0);
        assert_eq!(c.current, ((f64::from(MOST_STEP) * 2.0) * 1.0) as f32);
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(0.03, 2.0, 0.0);
        assert_eq!(c.current, ((f64::from(0.03f32) * 2.0) * 1.0) as f32);
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(0.2, 2.0, 0.0);
        assert_eq!(c.current, ((f64::from(MOST_STEP) * 2.0) * 1.0) as f32);
    }

    /// 0x0058627C: an unordered compare keeps a NaN dt; the step is NaN, not one of 0.05 s.
    #[test]
    fn a_nan_dt_is_not_cut() {
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(f32::NAN, 2.0, 0.0);
        assert!(c.current.is_nan());
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(f32::NAN, 2.0, 7.0);
        assert!(c.last_dt.is_nan());
    }

    /// 0x00586291-0x0058629E: the step is `(dt * response) * (target - current)` rounded to a float once.
    #[test]
    fn the_step_is_rounded_once() {
        let mut c = Channel {
            target: 1.1,
            current: 0.3,
            last_step: 0.0,
            last_dt: 0.0,
        };
        c.advance(0.03, 7.3, 0.0);
        let step = ((f64::from(0.03f32) * f64::from(7.3f32)) * (f64::from(1.1f32) - f64::from(0.3f32))) as f32;
        assert_eq!(c.current, 0.3 + step);
    }

    /// 0x005862B0 -> 0x005863C3: with no limit the step is taken and the last step and dt stay as they were.
    #[test]
    fn with_no_limit_nothing_is_remembered() {
        let mut c = channel(1.0, 5.0, 0.5);
        c.advance(0.05, 10.0, 0.0);
        assert_eq!(c.current, ((f64::from(0.05f32) * 10.0) * 1.0) as f32);
        assert_eq!((c.last_step, c.last_dt), (5.0, 0.5));
    }

    /// 0x005862DA -> 0x00586382: a step no larger than the last is taken whole and remembered.
    #[test]
    fn a_smaller_step_is_taken_whole() {
        let mut c = channel(1.0, 10.0, 0.05);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, 0.5);
        assert_eq!((c.last_step, c.last_dt), (0.5, 0.05));
    }

    /// 0x005862E9 -> 0x00586397: a larger step over a dt that is not positive is taken whole and remembered.
    #[test]
    fn a_step_over_no_time_is_taken_whole() {
        let mut c = channel(1.0, 0.0, 0.05);
        c.advance(-0.01, 10.0, 2.0);
        let step = ((f64::from(-0.01f32) * 10.0) * 1.0) as f32;
        assert_eq!(c.current, step);
        assert_eq!((c.last_step, c.last_dt), (step, -0.01));
    }

    /// 0x005862F9 -> 0x005863AE: a larger step with no positive last dt is taken whole and remembered.
    #[test]
    fn a_first_step_is_taken_whole() {
        let mut c = channel(1.0, 0.0, 0.0);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, 0.5);
        assert_eq!((c.last_step, c.last_dt), (0.5, 0.05));
    }

    /// 0x00586302-0x0058637C: a larger step, dt and the last dt positive, is held to `limit` per second either way, and
    /// the held step is what is remembered.
    #[test]
    fn a_larger_step_is_held_to_the_rate() {
        for (target, held) in [(1.0, 2.0f32 * 0.05), (-1.0, -2.0f32 * 0.05)] {
            let mut c = channel(target, 0.01, 0.05);
            c.advance(0.05, 10.0, 2.0);
            assert_eq!(c.current, held);
            assert_eq!((c.last_step, c.last_dt), (held, 0.05));
        }
    }

    /// 0x00586322, 0x00586337: the rate is raised to `-limit`, then cut to `limit`: a negative limit gives `limit`.
    #[test]
    fn a_negative_limit_gives_the_limit() {
        for target in [1.0, -1.0] {
            let mut c = channel(target, 0.01, 0.05);
            c.advance(0.05, 10.0, -2.0);
            assert_eq!(c.current, -2.0f32 * 0.05);
        }
    }

    /// 0x005862B0: a NaN limit takes the limited path; 0x00586322 and 0x00586337 leave the rate on unordered compares.
    #[test]
    fn a_nan_limit_leaves_the_rate() {
        let mut c = channel(1.0, 0.01, 0.05);
        c.advance(0.05, 10.0, f32::NAN);
        let step = ((f64::from(0.05f32) * 10.0) * 1.0) as f32;
        let kept = step / 0.05 * 0.05;
        assert_eq!(c.current, kept);
        assert_eq!((c.last_step, c.last_dt), (kept, 0.05));
    }

    /// 0x005862DA: a step exactly as large as the last is not held.
    #[test]
    fn an_equal_step_is_not_held() {
        let mut c = channel(1.0, 0.5, 0.05);
        c.advance(0.05, 10.0, 2.0);
        assert_eq!(c.current, 0.5);
        assert_eq!(c.last_step, 0.5);
    }

    /// A train whose channels stand at these currents (and targets elsewhere).
    fn train_at(axes: [f32; 3], strength: f32) -> GustTrain {
        let mut train = GustTrain::new(block());
        for (channel, value) in train.axes.iter_mut().zip(axes) {
            channel.current = value;
            channel.target = 100.0;
        }
        train.strength.current = strength;
        train.strength.target = 100.0;
        train
    }

    /// 0x005865B0-0x005865DD: each axis's current times the strength's current, one float product each.
    #[test]
    fn the_wind_is_each_axis_times_the_strength() {
        let train = train_at([0.3, -0.7, 1.9], 2.5);
        assert_eq!(train.get_wind_vector(), Vec3::new(0.3 * 2.5, -0.7 * 2.5, 1.9 * 2.5));
    }

    /// 0x005865B0-0x005865DD: the targets are never read; a target the current has not reached does not show.
    #[test]
    fn the_targets_do_not_show() {
        let mut train = train_at([0.0, 1.0, 0.0], 3.0);
        let before = train.get_wind_vector();
        for channel in &mut train.axes {
            channel.target = -50.0;
        }
        train.strength.target = 0.0;
        assert_eq!(train.get_wind_vector(), before);
        assert_eq!(before, Vec3::new(0.0, 3.0, 0.0));
    }

    /// 0x005865B0-0x005865DD: the direction is not renormalised; a short direction gives a short wind.
    #[test]
    fn the_direction_is_not_renormalised() {
        let train = train_at([0.3, 0.4, 0.0], 2.0);
        let wind = train.get_wind_vector();
        assert_eq!(wind, Vec3::new(0.3 * 2.0, 0.4 * 2.0, 0.0));
        assert!((wind.length() - 1.0).abs() < 1e-6, "{wind}");
    }

    /// MSVC's `rand` step (0x00586776-0x0058677C).
    fn next_seed(seed: u32) -> u32 {
        seed.wrapping_mul(0x343FD).wrapping_add(0x269EC3)
    }

    /// The seed whose next step is `next`: the step undone with the multiplier's inverse mod 2^32.
    fn seed_before(next: u32) -> u32 {
        let mut inverse: u32 = 0x343FD;
        for _ in 0..5 {
            inverse = inverse.wrapping_mul(2u32.wrapping_sub(0x343FD_u32.wrapping_mul(inverse)));
        }
        next.wrapping_sub(0x269EC3).wrapping_mul(inverse)
    }

    /// 0x00586791-0x0058679A: the 15 bits of `seed` times 1/32767 in double, kept as a float.
    fn unit_of(seed: u32) -> f32 {
        (f64::from((seed >> 16) & 0x7FFF) * UNIT_SCALE) as f32
    }

    /// 0x00586771-0x00586781: each call steps the stream once.
    #[test]
    fn each_draw_steps_the_stream_once() {
        let mut random = ClothRandom(1);
        random.random_float_in_range([0.0, 1.0]);
        assert_eq!(random.0, next_seed(1));
        random.random_float_in_range([3.0, 5.0]);
        assert_eq!(random.0, next_seed(next_seed(1)));
    }

    /// 0x00586786-0x0058679A: the draw is bits 16-30 of the new seed times 1/32767, kept as a float.
    #[test]
    fn the_draw_is_fifteen_bits_over_32767() {
        for seed in [1u32, 12345, 0xDEAD_BEEF] {
            let mut random = ClothRandom(seed);
            assert_eq!(random.random_float_in_range([0.0, 1.0]), unit_of(next_seed(seed)));
        }
    }

    /// 0x0058679D-0x005867B0: `(hi - lo) * unit + lo`, rounded to a float once.
    #[test]
    fn the_range_is_lerped_and_rounded_once() {
        for seed in [1u32, 777, 0x1234_5678] {
            let (lo, hi) = (0.1f32, 0.7f32);
            let unit = unit_of(next_seed(seed));
            let wide = ((f64::from(hi) - f64::from(lo)) * f64::from(unit) + f64::from(lo)) as f32;
            assert_eq!(ClothRandom(seed).random_float_in_range([lo, hi]), wide);
        }
    }

    /// A draw of 0 gives `lo` exactly; a draw of 0x7FFF gives `hi`.
    #[test]
    fn the_ends_are_reached() {
        let at_zero = seed_before(0);
        let at_top = seed_before(0x7FFF << 16);
        assert_eq!(next_seed(at_zero), 0);
        assert_eq!(next_seed(at_top) >> 16, 0x7FFF);
        assert_eq!(ClothRandom(at_zero).random_float_in_range([0.1, 0.2]), 0.1);
        assert_eq!(ClothRandom(at_top).random_float_in_range([0.1, 0.2]), 0.2);
    }

    /// Bounds high first are no error: the same formula lands between them.
    #[test]
    fn reversed_bounds_land_between() {
        for seed in [1u32, 99, 0xCAFE_F00D] {
            let unit = unit_of(next_seed(seed));
            let got = ClothRandom(seed).random_float_in_range([0.7, 0.1]);
            let wide = ((f64::from(0.1f32) - f64::from(0.7f32)) * f64::from(unit) + f64::from(0.7f32)) as f32;
            assert_eq!(got, wide);
            assert!((0.1..=0.7).contains(&got), "{got}");
        }
    }

    #[test]
    fn redcliffe_blows_only_in_gusts() {
        let mut train = GustTrain::new(block());
        let mut random = ClothRandom::default();
        let mut most = 0.0f32;
        for _ in 0..600 {
            train.update(1.0 / 60.0, &mut random);
            most = most.max(train.get_wind_vector().length());
        }
        // The base is the level's strength times the block's, 0: only the gusts move it, and the smoothing keeps them
        // below the gust's own strength.
        assert!(most > 0.1 && most <= 2.05, "{most}");
        assert_eq!(train.base_strength, 0.0);
    }

    #[test]
    fn the_level_is_sampled_once() {
        let mut train = GustTrain::new(block());
        let mut random = ClothRandom::default();
        train.update(0.016, &mut random);
        assert!((train.sample_in - SAMPLE_INTERVAL).abs() < 1.0);
        assert!((train.direction - Vec3::new(-0.877, -0.481, 0.0).normalize()).length() < 1e-5);
    }

    /// 0x00586712-0x0058672F: the base direction is the gust offset plus the world's direction, normalised.
    #[test]
    fn the_base_direction_is_the_offset_plus_the_worlds_normalised() {
        let mut train = GustTrain::new(block());
        train.offset = Vec3::new(0.0, 0.0, 2.0);
        train.sample_world_wind();
        let sum = Vec3::new(-0.877, -0.481, 2.0);
        let k = 1.0 / sum.length_squared().sqrt();
        assert!((train.direction - sum * k).length() < 1e-6, "{}", train.direction);
    }

    /// `Vector3::Normalized` (0x00451A30): a sum of squared length 1e-6 or less is (1, 0, 0), not zero.
    #[test]
    fn a_vanishing_wind_points_along_x() {
        for way in [[0.0, 0.0, 0.0], [0.0, 0.0, 5e-4]] {
            let mut train = GustTrain::new(ClothWindBlock {
                world_direction: way,
                ..block()
            });
            train.direction = Vec3::new(0.0, 1.0, 0.0);
            train.sample_world_wind();
            assert_eq!(train.direction, Vec3::X, "{way:?}");
            assert_eq!(
                [train.axes[0].target, train.axes[1].target, train.axes[2].target],
                [1.0, 0.0, 0.0]
            );
        }
    }

    /// 0x00586732-0x00586749: the direction's x, y and z become the three channels' targets; their currents stay.
    #[test]
    fn the_direction_becomes_the_channels_targets_only() {
        let mut train = GustTrain::new(ClothWindBlock {
            world_direction: [0.0, 3.0, 4.0],
            ..block()
        });
        for (i, channel) in train.axes.iter_mut().enumerate() {
            channel.current = i as f32 + 0.5;
        }
        train.sample_world_wind();
        let targets: Vec<f32> = train.axes.iter().map(|c| c.target).collect();
        let currents: Vec<f32> = train.axes.iter().map(|c| c.current).collect();
        assert!((targets[0]).abs() < 1e-6 && (targets[1] - 0.6).abs() < 1e-6 && (targets[2] - 0.8).abs() < 1e-6);
        assert_eq!(currents, vec![0.5, 1.5, 2.5]);
    }

    /// 0x00586701, 0x00586755-0x0058675B: the base strength is the world's strength times the block's.
    #[test]
    fn the_base_strength_is_the_worlds_times_the_blocks() {
        let mut train = GustTrain::new(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            ..block()
        });
        train.sample_world_wind();
        assert_eq!(train.base_strength, 6.0);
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

    /// `ClothWind::ClothWind` (0x005867C0, 0x0095BA40) and its `Reset` (0x00586525-0x0058655A): all four channels'
    /// targets and currents are 0, so a new wind blows nothing.
    #[test]
    fn a_new_wind_blows_nothing() {
        let train = GustTrain::new(block());
        assert_eq!(train.get_wind_vector(), Vec3::ZERO);
        for channel in train.axes.iter().chain([&train.strength]) {
            assert_eq!((channel.target, channel.current), (0.0, 0.0));
        }
    }

    /// 0x005867C4-0x005867D1: the base direction is zero, not (1, 0, 0); `Reset` copies the zeroed +0x18 into the base
    /// strength (0x005864F4-0x005864F8).
    #[test]
    fn a_new_wind_has_no_direction_or_strength() {
        let train = GustTrain::new(ClothWindBlock {
            strength: 3.0,
            world_strength: 2.0,
            ..block()
        });
        assert_eq!(train.direction, Vec3::ZERO);
        assert_eq!(train.base_strength, 0.0);
    }

    /// `Reset` (0x005864ED-0x00586518): no gust, no extra strength, no time left and no offset; so the first update
    /// that moves time on starts a gust.
    #[test]
    fn a_new_wind_is_out_of_a_gust() {
        let mut train = GustTrain::new(block());
        assert!(!train.in_gust);
        assert_eq!((train.extra, train.left, train.offset), (0.0, 0.0, Vec3::ZERO));
        train.update(0.016, &mut ClothRandom::default());
        assert!(train.in_gust);
        assert_eq!(train.extra, 2.0);
    }

    /// `Reset` (0x0058651C): the sample countdown is 0, so a first update with a positive dt samples the level, and an
    /// update over no time neither samples nor draws.
    #[test]
    fn a_new_wind_samples_on_its_first_step() {
        let mut still = GustTrain::new(block());
        let mut random = ClothRandom::default();
        still.update(0.0, &mut random);
        assert_eq!(still.sample_in, 0.0);
        assert_eq!(still.direction, Vec3::ZERO);
        assert_eq!(random.0, ClothRandom::default().0);
        assert_eq!(still.get_wind_vector(), Vec3::ZERO);

        let mut train = GustTrain::new(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            ..block()
        });
        train.update(0.016, &mut ClothRandom::default());
        assert_eq!(train.sample_in, SAMPLE_INTERVAL);
        assert_eq!(train.base_strength, 6.0);
        assert!((train.direction - Vec3::new(-0.877, -0.481, 0.0).normalize()).length() < 1e-6);
    }

    /// 0x0095BA40 and `ClothWindChannel::Reset` (0x005863E9-0x005863EE): no last step or dt, so the first step of a
    /// new wind is taken whole, not held to the response limit.
    #[test]
    fn a_new_wind_takes_its_first_step_whole() {
        let train = GustTrain::new(block());
        for channel in train.axes.iter().chain([&train.strength]) {
            assert_eq!((channel.last_step, channel.last_dt), (0.0, 0.0));
        }
        let mut train = GustTrain::new(ClothWindBlock {
            strength: 100.0,
            world_strength: 1.0,
            ..block()
        });
        train.update(0.016, &mut ClothRandom::default());
        // The target is the base 100 plus the gust's 2; a held step would be 7 * 0.016.
        let whole = ((f64::from(0.016f32) * 10.0) * 102.0) as f32;
        assert_eq!(train.strength.current, whole);
        assert_eq!((train.strength.last_step, train.strength.last_dt), (whole, 0.016));
    }

    /// `ClothWind::Update` (0x00586850) samples before it starts the first gust: the gust turns the sampled direction.
    #[test]
    fn the_first_gust_turns_the_sampled_direction() {
        let mut train = GustTrain::new(ClothWindBlock {
            world_direction: [0.0, 1.0, 0.0],
            ..block()
        });
        let mut random = ClothRandom::default();
        train.update(0.016, &mut random);
        assert_eq!(train.direction, Vec3::Y);
        // The offset is kept already scaled by the direction change (0x00586A2F).
        let turned = (train.offset + Vec3::Y).core().normalized();
        assert_eq!(targets_of(&train), turned.to_array());
    }

    fn targets_of(train: &GustTrain) -> [f32; 3] {
        [train.axes[0].target, train.axes[1].target, train.axes[2].target]
    }

    /// A gust direction component of the seed `seed` (0x00586983-0x005869EB): the 15 bits times 2/32767 in double, less
    /// 1, rounded once.
    fn signed_of(seed: u32) -> f32 {
        (f64::from((seed >> 16) & 0x7FFF) * SIGNED_SCALE - 1.0) as f32
    }

    /// A train that has sampled the level and will not sample again for a while.
    fn sampled(block: ClothWindBlock) -> GustTrain {
        let mut train = GustTrain::new(block);
        train.sample_world_wind();
        train.sample_in = 100.0;
        train
    }

    /// 0x00586883-0x005868AB: the countdown goes down by dt; only below 0 is the level sampled and the countdown
    /// restarted; at 0 or NaN nothing is sampled.
    #[test]
    fn the_level_is_sampled_only_below_zero() {
        let mut train = GustTrain::new(block());
        let mut random = ClothRandom::default();
        // No gust, so no offset joins the sample.
        train.left = 100.0;
        train.sample_in = 0.5;
        train.update(0.5, &mut random);
        assert_eq!(train.sample_in, 0.0);
        assert_eq!(train.direction, Vec3::ZERO);
        train.update(0.25, &mut random);
        assert_eq!(train.sample_in, SAMPLE_INTERVAL);
        assert_eq!(
            train.direction.to_array(),
            paragon_core::math::Vec3::from_array(block().world_direction)
                .normalized()
                .to_array()
        );

        let mut train = GustTrain::new(block());
        train.sample_in = f32::NAN;
        train.update(0.25, &mut random);
        assert_eq!(train.direction, Vec3::ZERO);
        assert!(train.sample_in.is_nan());
    }

    /// 0x005868B4-0x005868BC: time left of exactly 0 or NaN ends nothing: no draw, no switch, the targets kept.
    #[test]
    fn a_gust_ends_only_below_zero() {
        for left in [0.5, f32::NAN] {
            let mut train = sampled(block());
            train.left = left;
            let mut random = ClothRandom(7);
            train.update(0.5, &mut random);
            assert_eq!(random.0, 7);
            assert!(!train.in_gust);
            assert_eq!((train.extra, train.offset), (0.0, Vec3::ZERO));
            assert_eq!(targets_of(&train), train.direction.to_array());
        }
    }

    /// 0x005868CD-0x0058690F: a gust's end zeroes the extra and the offset, turns the targets back to the base
    /// direction and draws the calm's length from the interval, one draw.
    #[test]
    fn a_gust_ends_in_a_calm() {
        let block = ClothWindBlock {
            gust_interval: [0.3, 0.9],
            ..block()
        };
        let mut train = sampled(block);
        train.in_gust = true;
        train.extra = 5.0;
        train.offset = Vec3::new(1.0, 2.0, 3.0);
        for channel in &mut train.axes {
            channel.target = 9.0;
        }
        let mut random = ClothRandom(7);
        train.update(0.01, &mut random);
        assert_eq!(random.0, next_seed(7));
        assert_eq!(train.left, ClothRandom(7).random_float_in_range([0.3, 0.9]));
        assert!(!train.in_gust);
        assert_eq!((train.extra, train.offset), (0.0, Vec3::ZERO));
        assert_eq!(targets_of(&train), train.direction.to_array());
    }

    /// 0x00586919-0x00586945: a calm's end draws the gust's strength, then its length, and is in a gust.
    #[test]
    fn a_calm_ends_in_a_gust() {
        let block = ClothWindBlock {
            gust_strength: [1.0, 3.0],
            gust_duration: [0.3, 0.9],
            ..block()
        };
        let mut train = sampled(block);
        let mut random = ClothRandom(7);
        train.update(0.01, &mut random);
        let mut expected = ClothRandom(7);
        assert_eq!(train.extra, expected.random_float_in_range([1.0, 3.0]));
        assert_eq!(train.left, expected.random_float_in_range([0.3, 0.9]));
        assert!(train.in_gust);
        // Three more draws for the direction.
        assert_eq!(random.0, next_seed(next_seed(next_seed(expected.0))));
    }

    /// 0x0058694D-0x005869F2: the third draw times the ratio's x, the second its y, the first its z, each draw
    /// `r * 2/32767 - 1` rounded once.
    #[test]
    fn the_gust_direction_takes_the_draws_backwards() {
        let ratio = [1.0, 0.5, 0.2];
        let block = ClothWindBlock {
            gust_axis_ratio: ratio,
            gust_direction_change: 1.0,
            ..block()
        };
        let mut train = sampled(block);
        train.update(0.01, &mut ClothRandom(7));
        let s1 = next_seed(next_seed(next_seed(7)));
        let (s2, s3) = (next_seed(s1), next_seed(next_seed(s1)));
        let raw = [
            signed_of(s3) * ratio[0],
            signed_of(s2) * ratio[1],
            signed_of(s1) * ratio[2],
        ];
        assert_eq!(
            train.offset.to_array(),
            paragon_core::math::Vec3::from_array(raw).normalized().to_array()
        );
        assert_eq!(signed_of(0), -1.0);
    }

    /// 0x00586A02-0x00586A2F: the offset is the normalised vector ((1, 0, 0) when too short) times the direction change,
    /// kept scaled: the next sample adds the scaled offset.
    #[test]
    fn the_offset_is_kept_scaled() {
        let block = ClothWindBlock {
            gust_axis_ratio: [0.0, 0.0, 0.0],
            gust_direction_change: 0.5,
            world_direction: [0.0, 1.0, 0.0],
            ..block()
        };
        let mut train = sampled(block);
        train.update(0.01, &mut ClothRandom(7));
        assert_eq!(train.offset, Vec3::new(0.5, 0.0, 0.0));
        train.sample_world_wind();
        assert_eq!(
            train.direction.to_array(),
            Vec3::new(0.5, 1.0, 0.0).core().normalized().to_array()
        );
    }

    /// 0x00586A32-0x00586A79: the targets are the base direction plus the offset, normalised by `Vector3::Normalized`:
    /// a sum that vanishes gives (1, 0, 0).
    #[test]
    fn the_gust_targets_are_the_turned_direction() {
        let block = ClothWindBlock {
            gust_axis_ratio: [0.0, 0.0, 0.0],
            gust_direction_change: 1.0,
            world_direction: [-1.0, 0.0, 0.0],
            ..block()
        };
        let mut train = sampled(block);
        assert_eq!(train.direction, Vec3::NEG_X);
        train.update(0.01, &mut ClothRandom(7));
        assert_eq!(train.offset, Vec3::X);
        assert_eq!(targets_of(&train), [1.0, 0.0, 0.0]);
    }

    /// 0x00586A86-0x00586A95: the strength's target is the extra plus the base strength, every update.
    #[test]
    fn the_strength_target_is_the_extra_plus_the_base() {
        let mut train = GustTrain::new(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            gust_strength: [1.5, 1.5],
            ..block()
        });
        let mut random = ClothRandom::default();
        train.update(0.01, &mut random);
        assert_eq!(train.strength.target, 7.5);
        train.left = 1.0;
        train.extra = 0.25;
        train.update(0.01, &mut random);
        assert_eq!(train.strength.target, 6.25);
    }

    /// 0x00586AAB-0x00586B11: all four channels advance by the update's dt with the block's response and limit.
    #[test]
    fn every_channel_advances_by_the_updates_dt() {
        let mut train = sampled(ClothWindBlock {
            strength: 2.0,
            world_strength: 3.0,
            response: 4.0,
            response_limit: 0.0,
            ..block()
        });
        train.left = 1.0;
        train.update(0.02, &mut ClothRandom(7));
        let step = |target: f32| ((f64::from(0.02f32) * 4.0) * f64::from(target)) as f32;
        assert_eq!(train.strength.current, step(6.0));
        for channel in &train.axes {
            assert_eq!(channel.current, step(channel.target));
        }
        // A limit of 0 keeps no last step (`ClothWindChannel::Advance` 0x005862B0); the block's limit is passed.
        assert_eq!(train.strength.last_dt, 0.0);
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

    #[test]
    fn the_top_row_is_held() {
        let (places, _) = banner();
        assert_eq!(top_row(&places), vec![0, 1, 2, 3]);
    }

    #[test]
    fn a_banner_hangs_from_its_top_and_keeps_its_length() {
        let (places, indices) = banner();
        let mut sheet = Sheet::new(&places, &indices, &top_row(&places));
        for _ in 0..600 {
            sheet.step(STEP, &solver(), Vec3::ZERO);
        }
        assert_eq!(sheet.places[..4], places[..4]);
        // The bottom row hangs about 1.2 m below, stretched at most a little.
        let bottom = sheet.places[12].z;
        assert!(bottom < -1.1 && bottom > -1.4, "{bottom}");
    }

    #[test]
    fn a_wind_along_the_normal_swings_it_out() {
        let (places, indices) = banner();
        let mut sheet = Sheet::new(&places, &indices, &top_row(&places));
        for _ in 0..30 {
            sheet.step(STEP, &solver(), Vec3::new(8.0, 0.0, 0.0));
        }
        assert!(sheet.places[15].x > 0.05, "{}", sheet.places[15].x);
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
        let cloth = Cloth {
            material: String::new(),
            stretching_stiffness: 1.0,
            bending_stiffness: 0.1,
            damping: 0.0,
            density: 1.0,
            solver_iterations: 5,
            external_acceleration: [0.0; 3],
            flags: Cloth::GRAVITY,
            positions: places.iter().map(|p| p.to_array()).collect(),
            uvs: vec![[0.0, 0.0]; places.len()],
            indices,
            attachments: Vec::new(),
        };
        app.world_mut()
            .spawn((
                ClothNode::new(&cloth, Handle::default()),
                GlobalTransform::IDENTITY,
                InheritedVisibility::VISIBLE,
            ))
            .id()
    }

    fn taken(app: &App, cloth: Entity) -> Option<ClothWindBlock> {
        app.world()
            .get::<ClothNode>(cloth)
            .expect("cloth")
            .wind
            .as_ref()
            .map(|train| train.block)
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
            positions: places.iter().map(|p| p.to_array()).collect(),
            uvs: vec![[0.0, 0.0]; places.len()],
            indices,
            attachments: Vec::new(),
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
        let handle = &app.world().get::<ClothNode>(cloth).expect("cloth").mesh;
        let mesh = app.world().resource::<Assets<Mesh>>().get(handle).expect("mesh");
        let places = mesh.attribute(Mesh::ATTRIBUTE_POSITION).expect("positions");
        places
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
        let mut app = App::new();
        app.add_plugins(ClothPlugin)
            .init_resource::<Time>()
            .init_resource::<Assets<Mesh>>()
            .insert_resource(LevelClothWind(Some(block())));
        app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
        app.world_mut()
            .spawn((Camera3d::default(), GlobalTransform::from_translation(Vec3::NAN)));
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
        let mut random = ClothRandom::default();
        once.update(0.05, &mut random);
        let train = app
            .world()
            .get::<ClothNode>(cloth)
            .expect("cloth")
            .wind
            .clone()
            .expect("wind");
        assert_eq!(train.get_wind_vector(), once.get_wind_vector());
        // Three steps of 1/60 s would have advanced it differently.
        let mut stepped = GustTrain::new(block());
        let mut random = ClothRandom::default();
        for _ in 0..3 {
            stepped.update(STEP, &mut random);
        }
        assert_ne!(stepped.get_wind_vector(), once.get_wind_vector());
    }

    /// 0x00563C54 is past the gate: a cloth that does not run passes no time on its wind, and draws nothing.
    #[test]
    fn a_cloth_that_does_not_run_holds_its_wind() {
        let mut app = world_with(Some(block()));
        let cloth = banner_at(&mut app, Vec3::ZERO);
        frame(&mut app, 0.05);
        let before = app
            .world()
            .get::<ClothNode>(cloth)
            .expect("cloth")
            .wind
            .clone()
            .expect("wind");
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
        let after = app
            .world()
            .get::<ClothNode>(cloth)
            .expect("cloth")
            .wind
            .clone()
            .expect("wind");
        assert_eq!(format!("{:?}", after), format!("{:?}", before));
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
        format!("{:?}", app.world().get::<ClothNode>(cloth).expect("cloth").wind)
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
        let untouched = format!("{:?}", Some(GustTrain::new(block())));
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
