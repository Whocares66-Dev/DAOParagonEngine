//! Sliding 3D dynamic irradiance probe grid for outdoor characters.
//!
//! Outdoor DAO levels (such as Brecilian Forest `brc100d`) often author only a single sunlit SH
//! probe for the entire map, while Paragon adds real-time SpeedTree and architectural shadows.
//! Instead of relying on that single sparse probe (or a per-pixel ray offset hack in the shader),
//! this module maintains a toroidal `16×16×4` grid (`40 m × 40 m × 10 m` at `2.5 m` spacing)
//! centered on the controlled character / camera. Each probe casts hemisphere rays against the
//! level's PhysX static geometry and SpeedTree leaf canopies (`TreeCanopies`), modulates the
//! level's authored SH irradiance by the resulting directional visibility, and projects the result
//! back into BioWare's exact 3×4×4 Ramamoorthi-Hanrahan SH matrix (`[Vec4; 12]`) so characters
//! sample smooth, directionally accurate local shade with zero shader hacks.

use crate::movement::ground::{SIGHT_MASK, walk_scene};
use crate::render::render_path::{AreaLook, PathCamera};
use crate::render::trees::TreeCanopies;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use crate::world::level::lights::LevelLights;
use bevy::prelude::*;
use paragon_core::input::pick::NONWALKABLE;
use paragon_core::rendering::lights::node::Body;
use std::sync::LazyLock;
use std::time::Instant;

const NX: usize = 16;
const NY: usize = 16;
const NZ: usize = 4;
const TOTAL_PROBES: usize = NX * NY * NZ;

const STEP_XY: f32 = 1.5;
const STEP_Z: f32 = 2.0;
const MAX_SKY_RAY: f32 = 24.0;
const MAX_SUN_RAY: f32 = 45.0;
const RAY_START_BIAS: f32 = 0.15;
const SOLID_BOUNCE_VIS: f32 = 0.12;
const CANOPY_SKY_EXTINCTION: f32 = 0.38;
const CANOPY_SKY_FLOOR: f32 = 0.22;
const CANOPY_SUN_EXTINCTION: f32 = 0.60;
const CANOPY_SUN_FLOOR: f32 = 0.10;
const PROBES_PER_FRAME: usize = 24;

/// Minimum light radius (metres) that identifies an authored far-field `_lc` global sky/sun-bounce
/// character fill lamp (400 m in `brc100d`, 1100–2000 m in `lak100d`/`den200d`/`ost100d`) rather
/// than a real local torch, campfire, or spell light (<= 30 m).
pub(super) const FAR_FIELD_FILL_RADIUS: f32 = 100.0;

const DIRS_COUNT: usize = 20;
const SH_COEFFS: usize = 9;

/// Precomputed Fibonacci-sphere directions, cosine-hemisphere weights, and exact 9×20 least-squares
/// pseudoinverse for projecting spherical irradiance samples into DAO's 4×4 quadratic SH matrices.
struct ShTables {
    dirs: [Vec3; DIRS_COUNT],
    cos_w: [[f32; DIRS_COUNT]; DIRS_COUNT],
    pinv: [[f32; DIRS_COUNT]; SH_COEFFS],
}

static SH_TABLES: LazyLock<ShTables> = LazyLock::new(build_sh_tables);

fn basis9(n: Vec3) -> [f32; SH_COEFFS] {
    [
        1.0,
        n.x,
        n.y,
        n.z,
        n.x * n.x - n.y * n.y,
        3.0 * n.z * n.z - 1.0,
        n.x * n.y,
        n.x * n.z,
        n.y * n.z,
    ]
}

fn build_sh_tables() -> ShTables {
    const GOLDEN_ANGLE: f32 = 2.399_963_2;
    let mut dirs = [Vec3::Z; DIRS_COUNT];
    for (i, d) in dirs.iter_mut().enumerate() {
        let z = 1.0 - (2.0 * i as f32 + 1.0) / DIRS_COUNT as f32;
        let r = (1.0 - z * z).max(0.0).sqrt();
        let phi = i as f32 * GOLDEN_ANGLE;
        *d = Vec3::new(r * phi.cos(), r * phi.sin(), z).normalize();
    }

    // Normalized cosine-hemisphere convolution weights across the 20 sphere directions.
    let mut cos_w = [[0.0f32; DIRS_COUNT]; DIRS_COUNT];
    for i in 0..DIRS_COUNT {
        let mut sum = 0.0f32;
        for j in 0..DIRS_COUNT {
            let c = dirs[i].dot(dirs[j]).max(0.0);
            cos_w[i][j] = c;
            sum += c;
        }
        let inv = if sum > 1e-6 { 1.0 / sum } else { 0.0 };
        for w in &mut cos_w[i] {
            *w *= inv;
        }
    }

    // Build B (20×9) and solve (B^T B)^{-1} B^T via Gauss-Jordan elimination in f64.
    let mut b = [[0.0f64; SH_COEFFS]; DIRS_COUNT];
    for i in 0..DIRS_COUNT {
        let row = basis9(dirs[i]);
        for c in 0..SH_COEFFS {
            b[i][c] = f64::from(row[c]);
        }
    }
    let mut gram = [[0.0f64; SH_COEFFS]; SH_COEFFS];
    for r in 0..SH_COEFFS {
        for c in 0..SH_COEFFS {
            let mut s = 0.0;
            for row in &b {
                s += row[r] * row[c];
            }
            gram[r][c] = s;
        }
    }
    let mut inv = [[0.0f64; SH_COEFFS]; SH_COEFFS];
    for (i, row) in inv.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    for col in 0..SH_COEFFS {
        let mut pivot = col;
        for row in (col + 1)..SH_COEFFS {
            if gram[row][col].abs() > gram[pivot][col].abs() {
                pivot = row;
            }
        }
        gram.swap(col, pivot);
        inv.swap(col, pivot);
        let div = gram[col][col];
        for c in 0..SH_COEFFS {
            gram[col][c] /= div;
            inv[col][c] /= div;
        }
        for row in 0..SH_COEFFS {
            if row == col {
                continue;
            }
            let f = gram[row][col];
            for c in 0..SH_COEFFS {
                gram[row][c] -= f * gram[col][c];
                inv[row][c] -= f * inv[col][c];
            }
        }
    }
    let mut pinv = [[0.0f32; DIRS_COUNT]; SH_COEFFS];
    for r in 0..SH_COEFFS {
        for j in 0..DIRS_COUNT {
            let mut s = 0.0;
            for k in 0..SH_COEFFS {
                s += inv[r][k] * b[j][k];
            }
            pinv[r][j] = s as f32;
        }
    }

    ShTables { dirs, cos_w, pinv }
}

/// Evaluates DAO's 3×4×4 SH irradiance matrix (`n^T M n` per channel) for a unit normal `n` in
/// game space (Z-up).
#[inline]
pub(crate) fn eval_sh_matrix(m: &[Vec4; 12], n: Vec3) -> Vec3 {
    let g = n.extend(1.0);
    let r = (g.x * m[0] + g.y * m[1] + g.z * m[2] + m[3]).dot(g);
    let gr = (g.x * m[4] + g.y * m[5] + g.z * m[6] + m[7]).dot(g);
    let b = (g.x * m[8] + g.y * m[9] + g.z * m[10] + m[11]).dot(g);
    Vec3::new(r, gr, b)
}

/// Packs 9 monomial-basis coefficients (`[1, x, y, z, x²-y², 3z²-1, xy, xz, yz]`) into one 4×4
/// symmetric matrix whose quadratic form `g^T M g` equals the polynomial on the unit sphere.
#[inline]
fn pack_channel_matrix(a: &[f32; SH_COEFFS]) -> [Vec4; 4] {
    [
        Vec4::new(a[4], 0.5 * a[6], 0.5 * a[7], 0.5 * a[1]),
        Vec4::new(0.5 * a[6], -a[4], 0.5 * a[8], 0.5 * a[2]),
        Vec4::new(0.5 * a[7], 0.5 * a[8], 3.0 * a[5], 0.5 * a[3]),
        Vec4::new(0.5 * a[1], 0.5 * a[2], 0.5 * a[3], a[0] - a[5]),
    ]
}

/// Fits a 3×4×4 SH irradiance matrix to 20 directional RGB irradiance samples at `SH_TABLES.dirs`.
pub(crate) fn fit_sh_matrix(samples: &[Vec3; DIRS_COUNT]) -> [Vec4; 12] {
    let pinv = &SH_TABLES.pinv;
    let mut ar = [0.0f32; SH_COEFFS];
    let mut ag = [0.0f32; SH_COEFFS];
    let mut ab = [0.0f32; SH_COEFFS];
    for c in 0..SH_COEFFS {
        let mut sr = 0.0f32;
        let mut sg = 0.0f32;
        let mut sb = 0.0f32;
        for (j, s) in samples.iter().enumerate() {
            let w = pinv[c][j];
            sr += w * s.x;
            sg += w * s.y;
            sb += w * s.z;
        }
        ar[c] = sr;
        ag[c] = sg;
        ab[c] = sb;
    }
    let mr = pack_channel_matrix(&ar);
    let mg = pack_channel_matrix(&ag);
    let mb = pack_channel_matrix(&ab);
    [
        mr[0], mr[1], mr[2], mr[3], mg[0], mg[1], mg[2], mg[3], mb[0], mb[1], mb[2], mb[3],
    ]
}

/// Modulates a base SH probe matrix by 20 per-direction visibilities (`vis[j]` in `[0, 1]` along
/// `SH_TABLES.dirs[j]`), using cosine-hemisphere weighting so `vis == [1.0; 20]` is an exact
/// identity and partial sky/canopy occlusion preserves full directional contrast.
pub(crate) fn modulate_sh_by_visibility(base: &[Vec4; 12], vis: &[f32; DIRS_COUNT]) -> [Vec4; 12] {
    let tables = &*SH_TABLES;
    let mut samples = [Vec3::ZERO; DIRS_COUNT];
    for i in 0..DIRS_COUNT {
        let mut v = 0.0f32;
        for j in 0..DIRS_COUNT {
            v += tables.cos_w[i][j] * vis[j];
        }
        samples[i] = eval_sh_matrix(base, tables.dirs[i]) * v;
    }
    fit_sh_matrix(&samples)
}

/// Local irradiance and visibility sampled from [`DynamicProbeGrid`] at a character's position.
#[derive(Clone, Copy, Debug)]
pub struct ProbeLighting {
    pub irradiance: [Vec4; 12],
    pub sun_vis: f32,
    /// L0+L1 SH projection `[c0, cx, cy, cz]` of the probe's upper-hemisphere sky/obstacle visibility.
    vis_sh1: Vec4,
}

impl ProbeLighting {
    pub fn unoccluded(irradiance: [Vec4; 12]) -> Self {
        Self {
            irradiance,
            sun_vis: 1.0,
            vis_sh1: Vec4::new(1.0, 0.0, 0.0, 0.0),
        }
    }

    /// Attenuation factor (`[0.24, 1.0]`) for an authored far-field `_lc` outdoor sky/sun-bounce
    /// character fill light arriving from `to_fill_game` (unit direction in game space, Z-up).
    /// Returns `1.0` in open sunlit clearings and smoothly shades in tree/building shadows without
    /// crushing dark leather/hair into pure black.
    #[inline]
    pub fn far_fill_scale(&self, to_fill_game: Vec3) -> f32 {
        let d = to_fill_game.normalize_or_zero();
        let dir_vis =
            (self.vis_sh1.x + self.vis_sh1.y * d.x + self.vis_sh1.z * d.y + self.vis_sh1.w * d.z).clamp(0.16, 1.0);
        (0.62 * self.sun_vis + 0.38 * dir_vis).clamp(0.24, 1.0)
    }
}

#[derive(Clone, Copy)]
struct ProbeSlot {
    coord: Option<IVec3>,
    irradiance: [Vec4; 12],
    sun_vis: f32,
    vis_sh1: Vec4,
}

impl Default for ProbeSlot {
    fn default() -> Self {
        Self {
            coord: None,
            irradiance: [Vec4::ZERO; 12],
            sun_vis: 1.0,
            vis_sh1: Vec4::new(1.0, 0.0, 0.0, 0.0),
        }
    }
}

/// Runtime toggle (`PARAGON_DYNAMIC_PROBES=0` disables the local probe grid for A/B comparison).
fn dynamic_probes_enabled() -> bool {
    static ENABLED: LazyLock<bool> = LazyLock::new(|| {
        !std::env::var("PARAGON_DYNAMIC_PROBES").is_ok_and(|v| {
            let v = v.trim().to_ascii_lowercase();
            matches!(v.as_str(), "0" | "false" | "off" | "no" | "vanilla")
        })
    });
    *ENABLED
}

/// Sliding toroidal 3D local irradiance probe grid centered on the active character / camera.
#[derive(Resource)]
pub struct DynamicProbeGrid {
    active: bool,
    origin: IVec3,
    slots: Vec<ProbeSlot>,
    canopy_gen: u64,
    level_entity: Option<Entity>,
    ready_count: usize,
    total_bake_us: u64,
    total_baked: u64,
    logged_ready: bool,
    pub last_frame_us: u32,
    pub last_frame_probes: u32,
    dirty_scratch: Vec<(f32, IVec3)>,
}

impl Default for DynamicProbeGrid {
    fn default() -> Self {
        Self {
            active: false,
            origin: IVec3::ZERO,
            slots: vec![ProbeSlot::default(); TOTAL_PROBES],
            canopy_gen: 0,
            level_entity: None,
            ready_count: 0,
            total_bake_us: 0,
            total_baked: 0,
            logged_ready: false,
            last_frame_us: 0,
            last_frame_probes: 0,
            dirty_scratch: Vec::with_capacity(TOTAL_PROBES),
        }
    }
}

impl DynamicProbeGrid {
    pub fn is_active(&self) -> bool {
        self.active
    }

    fn reset(&mut self) {
        for slot in &mut self.slots {
            slot.coord = None;
        }
        self.ready_count = 0;
        self.total_bake_us = 0;
        self.total_baked = 0;
        self.logged_ready = false;
    }

    #[inline]
    fn slot_index(coord: IVec3) -> usize {
        let x = coord.x.rem_euclid(NX as i32) as usize;
        let y = coord.y.rem_euclid(NY as i32) as usize;
        let z = coord.z.rem_euclid(NZ as i32) as usize;
        (z * NY + y) * NX + x
    }

    #[inline]
    fn coord_to_world(coord: IVec3) -> Vec3 {
        Vec3::new(
            coord.x as f32 * STEP_XY,
            coord.y as f32 * STEP_XY,
            coord.z as f32 * STEP_Z,
        )
    }

    #[inline]
    fn probe_at(&self, coord: IVec3) -> Option<&ProbeSlot> {
        let slot = &self.slots[Self::slot_index(coord)];
        (slot.coord == Some(coord)).then_some(slot)
    }

    fn set_probe(&mut self, coord: IVec3, baked: ProbeLighting) {
        let idx = Self::slot_index(coord);
        if self.slots[idx].coord != Some(coord) && self.in_bounds(coord) {
            self.ready_count = (self.ready_count + 1).min(TOTAL_PROBES);
        }
        self.slots[idx] = ProbeSlot {
            coord: Some(coord),
            irradiance: baked.irradiance,
            sun_vis: baked.sun_vis,
            vis_sh1: baked.vis_sh1,
        };
    }

    #[inline]
    fn in_bounds(&self, coord: IVec3) -> bool {
        coord.x >= self.origin.x
            && coord.x < self.origin.x + NX as i32
            && coord.y >= self.origin.y
            && coord.y < self.origin.y + NY as i32
            && coord.z >= self.origin.z
            && coord.z < self.origin.z + NZ as i32
    }

    /// Trilinearly interpolates the 8 surrounding probes at `pos_game` (game space Z-up), smoothly
    /// fading back to unoccluded `fallback` near the outer 1-cell border so distant NPCs never pop.
    pub fn sample_lighting(&self, pos_game: Vec3, fallback: &[Vec4; 12]) -> ProbeLighting {
        if !self.active {
            return ProbeLighting::unoccluded(*fallback);
        }
        let fx = pos_game.x / STEP_XY - self.origin.x as f32;
        let fy = pos_game.y / STEP_XY - self.origin.y as f32;
        let fz = pos_game.z / STEP_Z - self.origin.z as f32;

        let max_x = (NX - 1) as f32;
        let max_y = (NY - 1) as f32;
        let max_z = (NZ - 1) as f32;
        if fx <= 0.0 || fx >= max_x || fy <= 0.0 || fy >= max_y || fz <= 0.0 || fz >= max_z {
            return ProbeLighting::unoccluded(*fallback);
        }

        // Smooth 1-cell border fade so actors entering/leaving the local volume blend seamlessly.
        let edge_x = fx.min(max_x - fx).clamp(0.0, 1.0);
        let edge_y = fy.min(max_y - fy).clamp(0.0, 1.0);
        let edge_z = fz.min(max_z - fz).clamp(0.0, 1.0);
        let fade = edge_x.min(edge_y).min(edge_z);

        let ix = fx.floor() as i32;
        let iy = fy.floor() as i32;
        let iz = fz.floor() as i32;
        let tx = fx - ix as f32;
        let ty = fy - iy as f32;
        let tz = fz - iz as f32;
        let base = self.origin + IVec3::new(ix, iy, iz);

        let unoccluded_sh1 = Vec4::new(1.0, 0.0, 0.0, 0.0);
        let mut blended = [Vec4::ZERO; 12];
        let mut sun_vis = 0.0f32;
        let mut vis_sh1 = Vec4::ZERO;
        let mut any_ready = false;
        for dz in 0..=1 {
            let wz = if dz == 0 { 1.0 - tz } else { tz };
            for dy in 0..=1 {
                let wy = if dy == 0 { 1.0 - ty } else { ty };
                for dx in 0..=1 {
                    let wx = if dx == 0 { 1.0 - tx } else { tx };
                    let w = wx * wy * wz;
                    if let Some(slot) = self.probe_at(base + IVec3::new(dx, dy, dz)) {
                        any_ready = true;
                        for k in 0..12 {
                            blended[k] += slot.irradiance[k] * w;
                        }
                        sun_vis += slot.sun_vis * w;
                        vis_sh1 += slot.vis_sh1 * w;
                    } else {
                        for k in 0..12 {
                            blended[k] += fallback[k] * w;
                        }
                        sun_vis += w;
                        vis_sh1 += unoccluded_sh1 * w;
                    }
                }
            }
        }
        if !any_ready {
            return ProbeLighting::unoccluded(*fallback);
        }
        if fade < 1.0 {
            let inv = 1.0 - fade;
            for k in 0..12 {
                blended[k] = blended[k] * fade + fallback[k] * inv;
            }
            sun_vis = sun_vis * fade + inv;
            vis_sh1 = vis_sh1 * fade + unoccluded_sh1 * inv;
        }
        ProbeLighting {
            irradiance: blended,
            sun_vis,
            vis_sh1,
        }
    }
}

fn evaluate_probe(
    at: Vec3,
    base: &[Vec4; 12],
    sun_to_light: Vec3,
    collision: Option<&paragon_assets::Collision>,
    canopies: Option<&TreeCanopies>,
) -> ProbeLighting {
    // Lift probes that fall slightly under sloped terrain so double-sided PhysX ground triangles
    // never trap a near-ground probe underground while leaving ceiling/bridge probes untouched.
    let mut sample_at = at;
    if let Some(c) = collision {
        let top = [at.x, at.y, at.z + 1.4];
        let bot = [at.x, at.y, at.z - 0.5];
        if let Some(hit) = c.cast(top, bot, SIGHT_MASK)
            && hit.bits0 & NONWALKABLE == 0
            && hit.point[2] > at.z - 0.35
            && hit.point[2] < at.z + 1.35
        {
            sample_at.z = hit.point[2] + 0.55;
        }
    }

    let tables = &*SH_TABLES;
    let mut sky_vis = [1.0f32; DIRS_COUNT];
    let mut sky_sum = 0.0f32;
    let mut sky_count = 0u32;

    for (k, &dir) in tables.dirs.iter().enumerate() {
        if dir.z <= 0.0 {
            continue;
        }
        sky_count += 1;
        let from = sample_at + dir * RAY_START_BIAS;
        let to = sample_at + dir * MAX_SKY_RAY;
        let solid_hit = collision.and_then(|c| c.cast(from.to_array(), to.to_array(), SIGHT_MASK));
        sky_vis[k] = if solid_hit.is_some() {
            SOLID_BOUNCE_VIS
        } else {
            canopies.map_or(1.0, |c| {
                c.transmittance(from, dir, MAX_SKY_RAY, CANOPY_SKY_EXTINCTION, CANOPY_SKY_FLOOR)
            })
        };
        sky_sum += sky_vis[k];
    }

    let sky_avg = if sky_count > 0 { sky_sum / sky_count as f32 } else { 1.0 };

    let sun_vis = if sun_to_light.length_squared() > 1e-6 {
        let from = sample_at + sun_to_light * RAY_START_BIAS;
        let to = sample_at + sun_to_light * MAX_SUN_RAY;
        let solid_hit = collision.and_then(|c| c.cast(from.to_array(), to.to_array(), SIGHT_MASK));
        if solid_hit.is_some() {
            0.0
        } else {
            canopies.map_or(1.0, |c| {
                c.transmittance(from, sun_to_light, MAX_SUN_RAY, CANOPY_SUN_EXTINCTION, CANOPY_SUN_FLOOR)
            })
        }
    } else {
        sky_avg
    };

    // Project directional sky/obstacle visibility into L0+L1 SH for far-field `_lc` fill lights.
    for (k, &dir) in tables.dirs.iter().enumerate() {
        if dir.z <= 0.0 {
            sky_vis[k] = sky_avg;
        }
    }
    let mut sh1 = [0.0f32; 4];
    for (c, out) in sh1.iter_mut().enumerate() {
        let mut s = 0.0f32;
        for (j, &v) in sky_vis.iter().enumerate() {
            s += tables.pinv[c][j] * v;
        }
        *out = s;
    }
    let vis_sh1 = Vec4::from_array(sh1);

    // Couple direct-sun shadow into the SH probe using sRGB-aware floors: zenith sky stays open
    // (0.54 floor) while horizon bounce (0.36 floor) and ground bounce drop cleanly in shade
    // without crushing dark armor or hair to a black silhouette.
    let mut vis = [1.0f32; DIRS_COUNT];
    let ground_vis = (0.68 * sun_vis + 0.32 * sky_avg).clamp(0.16, 1.0);
    for (k, &dir) in tables.dirs.iter().enumerate() {
        if dir.z > 0.0 {
            let horizon = 1.0 - dir.z.clamp(0.0, 1.0);
            let bounce_floor = 0.54 - 0.18 * horizon;
            let bounce_scale = bounce_floor + (1.0 - bounce_floor) * sun_vis;
            vis[k] = (sky_vis[k] * bounce_scale).max(0.18);
        } else {
            vis[k] = ground_vis;
        }
    }

    ProbeLighting {
        irradiance: modulate_sh_by_visibility(base, &vis),
        sun_vis,
        vis_sh1,
    }
}

fn base_irradiance_at(lights: &LevelLights, at: Vec3) -> [Vec4; 12] {
    let body = Body {
        centre: at.core(),
        radius: 0.5,
        room: None,
    };
    let idx = lights
        .scene
        .figure_probe(&body)
        .and_then(|id| lights.scene.probe_index(id))
        .unwrap_or(0);
    let raw = lights.probes.get(idx).map_or(&[0.0; 48], |p| &p.irradiance);
    let (rows, _) = raw.as_chunks::<4>();
    std::array::from_fn(|i| Vec4::from_array(rows[i]))
}

/// Updates the local sliding irradiance probe grid around the controlled character (or camera) on
/// outdoor sunlit levels. Amortizes evaluation to at most `PROBES_PER_FRAME` probes per frame
/// (~0.15 ms CPU) after immediately priming the 8 probes bracketing the player on frame 1.
pub(super) fn update_probe_grid(
    mut grid: ResMut<DynamicProbeGrid>,
    lights: Option<Res<LevelLights>>,
    look: Option<Res<AreaLook>>,
    canopies: Option<Res<TreeCanopies>>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
    controlled: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
    cameras: Query<&GlobalTransform, With<PathCamera>>,
) {
    grid.last_frame_us = 0;
    grid.last_frame_probes = 0;

    if !dynamic_probes_enabled() {
        grid.active = false;
        return;
    }
    let (Some(lights), Ok((root_entity, root_tf))) = (lights, roots.single()) else {
        grid.active = false;
        return;
    };

    let Some((sun_direction, _)) = look.as_deref().and_then(AreaLook::outdoor_sun) else {
        if lights.is_added() || grid.active {
            info!("DynamicProbeGrid inactive: no outdoor sun");
        }
        grid.active = false;
        return;
    };
    if lights.probes.is_empty() {
        grid.active = false;
        return;
    }

    let canopy_gen = canopies.as_deref().map_or(0, TreeCanopies::generation);
    let ground = walk_scene();
    if canopies.as_deref().is_none_or(TreeCanopies::is_empty) && ground.is_none() {
        grid.active = false;
        return;
    }

    if !grid.active || grid.level_entity != Some(root_entity) || grid.canopy_gen != canopy_gen {
        grid.reset();
        grid.active = true;
        grid.level_entity = Some(root_entity);
        grid.canopy_gen = canopy_gen;
    }

    let to_level = root_tf.affine().inverse();
    let anchor_world = controlled
        .iter()
        .next()
        .or_else(|| cameras.iter().next())
        .map(GlobalTransform::translation);
    let Some(anchor_world) = anchor_world else {
        return;
    };
    let anchor = to_level.transform_point3(anchor_world);
    // Center horizontally on the player and vertically on chest height (anchor.z + 1 m) so
    // `body.centre.z` always lies in the interior `[1.0, 2.0)` Z slice with zero border fade bleed.
    let chest_z = anchor.z + 1.0;
    let desired_origin = IVec3::new(
        (anchor.x / STEP_XY).floor() as i32 - (NX as i32 / 2),
        (anchor.y / STEP_XY).floor() as i32 - (NY as i32 / 2),
        (chest_z / STEP_Z).floor() as i32 - 1,
    );
    if desired_origin != grid.origin {
        grid.origin = desired_origin;
        // Recompute ready count for the shifted bounds.
        let mut ready = 0usize;
        for z in 0..NZ as i32 {
            for y in 0..NY as i32 {
                for x in 0..NX as i32 {
                    let c = desired_origin + IVec3::new(x, y, z);
                    if grid.probe_at(c).is_some() {
                        ready += 1;
                    }
                }
            }
        }
        grid.ready_count = ready;
    }

    if grid.ready_count >= TOTAL_PROBES {
        return;
    }

    let started = Instant::now();
    let grid = &mut *grid;
    grid.dirty_scratch.clear();
    for z in 0..NZ as i32 {
        for y in 0..NY as i32 {
            for x in 0..NX as i32 {
                let c = grid.origin + IVec3::new(x, y, z);
                if grid.probe_at(c).is_none() {
                    let p = DynamicProbeGrid::coord_to_world(c);
                    grid.dirty_scratch.push((p.distance_squared(anchor), c));
                }
            }
        }
    }
    if grid.dirty_scratch.is_empty() {
        grid.ready_count = TOTAL_PROBES;
        return;
    }

    // Prioritize nearest probes so the 8 corners bracketing the player are always baked on frame 1.
    let budget = PROBES_PER_FRAME.min(grid.dirty_scratch.len());
    if budget < grid.dirty_scratch.len() {
        grid.dirty_scratch
            .select_nth_unstable_by(budget, |a, b| a.0.total_cmp(&b.0));
        grid.dirty_scratch.truncate(budget);
    }

    let sun_to_light = -sun_direction.normalize();
    let canopies_ref = canopies.as_deref();
    let batch: Vec<IVec3> = grid.dirty_scratch.iter().map(|&(_, c)| c).collect();
    let mut baked_results: Vec<(IVec3, ProbeLighting)> = Vec::with_capacity(batch.len());

    let mut eval_batch = |collision: Option<&paragon_assets::Collision>| {
        for &coord in &batch {
            let world_p = DynamicProbeGrid::coord_to_world(coord);
            let base = base_irradiance_at(&lights, world_p);
            let baked = evaluate_probe(world_p, &base, sun_to_light, collision, canopies_ref);
            baked_results.push((coord, baked));
        }
    };

    if let Some(ref scene) = ground {
        if scene.with_collision(|c| eval_batch(Some(c))).is_none() {
            eval_batch(None);
        }
    } else {
        eval_batch(None);
    }

    let count = baked_results.len();
    for (coord, baked) in baked_results {
        grid.set_probe(coord, baked);
    }

    let elapsed_us = started.elapsed().as_micros() as u64;
    grid.last_frame_us = elapsed_us.min(u64::from(u32::MAX)) as u32;
    grid.last_frame_probes = count as u32;
    grid.total_bake_us += elapsed_us;
    grid.total_baked += count as u64;

    if !grid.logged_ready && grid.ready_count >= TOTAL_PROBES {
        grid.logged_ready = true;
        let total_ms = grid.total_bake_us as f64 / 1000.0;
        let avg_us = grid.total_bake_us as f64 / grid.total_baked.max(1) as f64;
        info!(
            "dynamic probe grid: {}x{}x{} ({} probes @ {:.1}m) ready in {:.2} ms total CPU ({:.1} µs/probe), {} tree canopies",
            NX,
            NY,
            NZ,
            TOTAL_PROBES,
            STEP_XY,
            total_ms,
            avg_us,
            canopies_ref.map_or(0, TreeCanopies::len),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::trees::TreeCanopy;

    fn sample_bioware_probe() -> [Vec4; 12] {
        // Representative directional SH probe (warm sky top + darker ground bottom + side tint).
        let samples = std::array::from_fn(|i| {
            let d = SH_TABLES.dirs[i];
            let sky = (d.z * 0.5 + 0.5).clamp(0.0, 1.0);
            let east = (d.x * 0.5 + 0.5).clamp(0.0, 1.0);
            Vec3::new(0.18 + 0.25 * sky + 0.08 * east, 0.14 + 0.20 * sky, 0.10 + 0.14 * sky)
        });
        fit_sh_matrix(&samples)
    }

    #[test]
    fn enclosed_terrain_restores_authored_light_and_reentry_resets_grid() {
        let mut app = App::new();
        let outdoor = || AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::NEG_Z, Vec3::ONE)),
            ..default()
        };
        app.init_resource::<DynamicProbeGrid>()
            .insert_resource(outdoor())
            .insert_resource(LevelLights::of_lamps_and_probes(
                vec![],
                vec![],
                [(Vec3::ZERO, [0.5; 48])],
                2,
            ))
            .insert_resource(TreeCanopies::new(vec![TreeCanopy {
                center: Vec3::Z * 5.,
                inv_radii: Vec3::ONE,
                radius_xy: 1.,
            }]))
            .add_systems(Update, update_probe_grid);
        app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
        app.world_mut().spawn((PathCamera, GlobalTransform::IDENTITY));
        app.update();
        let first = app.world().resource::<DynamicProbeGrid>().total_baked;
        assert!(first > 0);
        app.insert_resource(AreaLook {
            sun: Some((Vec3::NEG_Z, Vec3::ZERO)),
            sun_char: outdoor().sun,
            ..default()
        });
        app.update();
        let grid = app.world().resource::<DynamicProbeGrid>();
        assert!(!grid.is_active());
        let base = sample_bioware_probe();
        let sample = grid.sample_lighting(Vec3::Z, &base);
        assert_eq!(sample.irradiance, base);
        assert_eq!(sample.far_fill_scale(Vec3::NEG_Y), 1.);
        app.insert_resource(outdoor()).update();
        let grid = app.world().resource::<DynamicProbeGrid>();
        assert!(grid.is_active());
        assert_eq!(grid.total_baked, first);
    }

    #[test]
    fn unoccluded_modulation_reproduces_authored_sh_probe_exactly() {
        let base = sample_bioware_probe();
        let rebuilt = modulate_sh_by_visibility(&base, &[1.0; DIRS_COUNT]);
        for n in [
            Vec3::X,
            Vec3::NEG_X,
            Vec3::Y,
            Vec3::NEG_Y,
            Vec3::Z,
            Vec3::NEG_Z,
            Vec3::new(0.5, -0.6, 0.6245).normalize(),
        ] {
            let orig = eval_sh_matrix(&base, n);
            let got = eval_sh_matrix(&rebuilt, n);
            assert!(
                orig.distance(got) < 1e-4,
                "unoccluded SH must reproduce authored probe for normal {n:?}: orig={orig:?}, got={got:?}"
            );
        }
    }

    #[test]
    fn overhead_tree_canopy_darkens_top_while_preserving_directional_clearing_bounce() {
        let base = sample_bioware_probe();
        // Dense tree canopy centered at (-1, 0, 5) with 4 m radius, leaving +X clearing open.
        let canopies = TreeCanopies::new(vec![TreeCanopy {
            center: Vec3::new(-1.0, 0.0, 5.0),
            inv_radii: Vec3::new(0.25, 0.25, 0.35),
            radius_xy: 4.0,
        }]);
        let under_tree = evaluate_probe(
            Vec3::new(-1.0, 0.0, 1.0),
            &base,
            Vec3::new(0.0, 0.0, 1.0),
            None,
            Some(&canopies),
        );
        let in_open = evaluate_probe(
            Vec3::new(20.0, 0.0, 1.0),
            &base,
            Vec3::new(0.0, 0.0, 1.0),
            None,
            Some(&canopies),
        );

        let top_open = eval_sh_matrix(&in_open.irradiance, Vec3::Z);
        let top_shaded = eval_sh_matrix(&under_tree.irradiance, Vec3::Z);
        assert!(
            top_shaded.x < top_open.x * 0.72,
            "overhead canopy must darken upward irradiance: open={top_open:?}, shaded={top_shaded:?}"
        );
        assert!(
            under_tree.far_fill_scale(Vec3::NEG_Y) < 0.65 && in_open.far_fill_scale(Vec3::NEG_Y) > 0.99,
            "far-field outdoor fill must stay 1.0 in clearing ({}) and attenuate under canopy ({})",
            in_open.far_fill_scale(Vec3::NEG_Y),
            under_tree.far_fill_scale(Vec3::NEG_Y),
        );

        // Diagonal tree shadow (tree off to -X along angled sun, open sky mostly overhead):
        let diag_sun = Vec3::new(-0.7, 0.0, 0.714).normalize();
        let in_diag_shadow = evaluate_probe(Vec3::new(3.0, 0.0, 1.0), &base, diag_sun, None, Some(&canopies));
        let back_open = eval_sh_matrix(&in_open.irradiance, Vec3::NEG_Y);
        let back_diag = eval_sh_matrix(&in_diag_shadow.irradiance, Vec3::NEG_Y);
        assert!(
            back_diag.x < back_open.x * 0.75,
            "diagonal tree shadow must attenuate sunlit bounce in SH probe: open={back_open:?}, diag={back_diag:?}"
        );
        assert!(
            in_diag_shadow.far_fill_scale(Vec3::NEG_Y) < 0.72,
            "diagonal tree shadow must attenuate far-field bounce fill, got {}",
            in_diag_shadow.far_fill_scale(Vec3::NEG_Y)
        );

        // Edge probe: tree canopy to the west (-X), open sky to the east (+X).
        let at_edge = evaluate_probe(
            Vec3::new(3.2, 0.0, 1.0),
            &base,
            Vec3::new(0.0, 0.0, 1.0),
            None,
            Some(&canopies),
        );
        let east_lit = eval_sh_matrix(&at_edge.irradiance, Vec3::X);
        let west_lit = eval_sh_matrix(&at_edge.irradiance, Vec3::NEG_X);
        assert!(
            east_lit.x > west_lit.x,
            "side facing open clearing must stay brighter than side facing canopy: east={east_lit:?}, west={west_lit:?}"
        );
    }

    #[test]
    fn trilinear_sampling_blends_smoothly_and_falls_back_outside_grid() {
        let mut grid = DynamicProbeGrid::default();
        grid.active = true;
        grid.origin = IVec3::ZERO;
        let bright = [Vec4::splat(1.0); 12];
        let dark = [Vec4::splat(0.2); 12];
        // Fill interior 2×2×2 cell at (2..=3, 2..=3, 1..=2) with dark on x=2 and bright on x=3.
        for z in 1..=2 {
            for y in 2..=3 {
                grid.set_probe(
                    IVec3::new(2, y, z),
                    ProbeLighting {
                        irradiance: dark,
                        sun_vis: 0.0,
                        vis_sh1: Vec4::new(0.2, 0.0, 0.0, 0.0),
                    },
                );
                grid.set_probe(IVec3::new(3, y, z), ProbeLighting::unoccluded(bright));
            }
        }
        let mid = grid.sample_lighting(Vec3::new(2.5 * STEP_XY, 2.5 * STEP_XY, 1.5 * STEP_Z), &bright);
        assert!(
            (mid.irradiance[0].x - 0.6).abs() < 1e-4,
            "midpoint should trilinearly blend 0.2 and 1.0 to 0.6, got {}",
            mid.irradiance[0].x
        );
        assert!(
            (mid.sun_vis - 0.5).abs() < 1e-4,
            "midpoint sun_vis should blend 0.0 and 1.0 to 0.5, got {}",
            mid.sun_vis
        );
        let far = grid.sample_lighting(Vec3::new(999.0, 999.0, 1.0), &bright);
        assert_eq!(far.irradiance, bright, "positions outside grid must fall back cleanly");
        assert!((far.far_fill_scale(Vec3::NEG_Y) - 1.0).abs() < 1e-4);
    }
}
