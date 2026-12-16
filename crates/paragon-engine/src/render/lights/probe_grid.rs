//! Local canopy shade for outdoor character irradiance.
//!
//! A sliding 16×16×4 grid samples SpeedTree crowns above each probe. Only the sky contribution
//! to authored SH irradiance is attenuated. Ground bounce and character fill lights keep their
//! authored strength. The cosine-weighted result is fit back to DAO's three 4×4 SH matrices.
//! Levels without canopies use their authored probes directly.

use crate::render::frame_space::WORKING_GAMMA;
use crate::render::render_path::{AreaLook, PathCamera};
use crate::render::trees::TreeCanopies;
use crate::vector::ToCore;
use crate::world::level::LevelRoot;
use crate::world::level::lights::LevelLights;
use bevy::prelude::*;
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
const RAY_START_BIAS: f32 = 0.15;
const CANOPY_SKY_EXTINCTION: f32 = 0.38;
const CANOPY_SKY_FLOOR: f32 = 0.22;
/// Estimated fraction of upward irradiance supplied by the sky, in linear light.
const SKY_FRACTION: f32 = 0.50;
const PROBES_PER_FRAME: usize = 24;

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

/// Attenuate the sky fraction in linear light, then convert the multiplier to the authored
/// working space of the SH coefficients. Rays below the horizon carry only ground bounce.
fn canopy_visibility(at: Vec3, canopies: &TreeCanopies) -> [f32; DIRS_COUNT] {
    SH_TABLES.dirs.map(|dir| {
        if dir.z <= 0.0 {
            return 1.0;
        }
        let from = at + dir * RAY_START_BIAS;
        let transmission = canopies.transmittance(from, dir, MAX_SKY_RAY, CANOPY_SKY_EXTINCTION, CANOPY_SKY_FLOOR);
        let linear_vis = 1.0 - SKY_FRACTION * (1.0 - transmission);
        linear_vis.powf(WORKING_GAMMA.recip())
    })
}

/// Cosine-weight the directional visibility for each sample normal before refitting the SH probe.
/// Skip the fit entirely in clearings to preserve the authored matrix exactly.
fn modulate_sh_by_visibility(base: &[Vec4; 12], vis: &[f32; DIRS_COUNT]) -> [Vec4; 12] {
    if *vis == [1.0; DIRS_COUNT] {
        return *base;
    }
    let tables = &*SH_TABLES;
    let mut samples = [Vec3::ZERO; DIRS_COUNT];
    for (i, sample) in samples.iter_mut().enumerate() {
        let mut v = 0.0f32;
        for (&weight, &visibility) in tables.cos_w[i].iter().zip(vis) {
            v += weight * visibility;
        }
        *sample = eval_sh_matrix(base, tables.dirs[i]) * v;
    }
    fit_sh_matrix(&samples)
}

#[derive(Clone, Copy, Default)]
struct ProbeSlot {
    coord: Option<IVec3>,
    irradiance: [Vec4; 12],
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

    fn set_probe(&mut self, coord: IVec3, irradiance: [Vec4; 12]) {
        let idx = Self::slot_index(coord);
        if self.slots[idx].coord != Some(coord) && self.in_bounds(coord) {
            self.ready_count = (self.ready_count + 1).min(TOTAL_PROBES);
        }
        self.slots[idx] = ProbeSlot {
            coord: Some(coord),
            irradiance,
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
    pub fn sample_irradiance(&self, pos_game: Vec3, fallback: &[Vec4; 12]) -> [Vec4; 12] {
        if !self.active {
            return *fallback;
        }
        let fx = pos_game.x / STEP_XY - self.origin.x as f32;
        let fy = pos_game.y / STEP_XY - self.origin.y as f32;
        let fz = pos_game.z / STEP_Z - self.origin.z as f32;

        let max_x = (NX - 1) as f32;
        let max_y = (NY - 1) as f32;
        let max_z = (NZ - 1) as f32;
        if fx <= 0.0 || fx >= max_x || fy <= 0.0 || fy >= max_y || fz <= 0.0 || fz >= max_z {
            return *fallback;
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

        let mut blended = [Vec4::ZERO; 12];
        let mut any_ready = false;
        for dz in 0..=1 {
            let wz = if dz == 0 { 1.0 - tz } else { tz };
            for dy in 0..=1 {
                let wy = if dy == 0 { 1.0 - ty } else { ty };
                for dx in 0..=1 {
                    let wx = if dx == 0 { 1.0 - tx } else { tx };
                    let w = wx * wy * wz;
                    let slot = self.probe_at(base + IVec3::new(dx, dy, dz));
                    any_ready |= slot.is_some();
                    let irradiance = slot.map_or(fallback, |slot| &slot.irradiance);
                    for k in 0..12 {
                        blended[k] += irradiance[k] * w;
                    }
                }
            }
        }
        if !any_ready {
            return *fallback;
        }
        if fade < 1.0 {
            let inv = 1.0 - fade;
            for k in 0..12 {
                blended[k] = blended[k] * fade + fallback[k] * inv;
            }
        }
        blended
    }
}

fn base_irradiance_at(lights: &LevelLights, at: Vec3) -> [Vec4; 12] {
    let body = Body {
        centre: at.core(),
        radius: 0.5,
        room: None,
        second_room: None,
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

/// Bake up to `PROBES_PER_FRAME` probes nearest the character or camera on sunlit outdoor
/// levels with both authored irradiance and SpeedTree canopies.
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

    if look.as_deref().and_then(AreaLook::outdoor_sun).is_none() {
        if lights.is_added() || grid.active {
            info!("DynamicProbeGrid inactive: no outdoor sun");
        }
        grid.active = false;
        return;
    }
    if lights.probes.is_empty() {
        grid.active = false;
        return;
    }
    let Some(canopies) = canopies.as_deref().filter(|c| !c.is_empty()) else {
        grid.active = false;
        return;
    };

    let canopy_gen = canopies.generation();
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

    while let Some((_, coord)) = grid.dirty_scratch.pop() {
        let at = DynamicProbeGrid::coord_to_world(coord);
        let base = base_irradiance_at(&lights, at);
        let vis = canopy_visibility(at, canopies);
        grid.set_probe(coord, modulate_sh_by_visibility(&base, &vis));
    }

    let elapsed_us = started.elapsed().as_micros() as u64;
    grid.last_frame_us = elapsed_us.min(u64::from(u32::MAX)) as u32;
    grid.last_frame_probes = budget as u32;
    grid.total_bake_us += elapsed_us;
    grid.total_baked += budget as u64;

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
            canopies.len(),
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

    fn outdoor() -> AreaLook {
        AreaLook {
            sky: Some(default()),
            sun: Some((Vec3::NEG_Z, Vec3::ONE)),
            ..default()
        }
    }

    fn overhead_canopy() -> TreeCanopies {
        TreeCanopies::new(vec![TreeCanopy {
            center: Vec3::Z * 5.0,
            inv_radii: Vec3::splat(0.25),
            radius_xy: 4.0,
        }])
    }

    fn outdoor_level() -> App {
        let mut app = App::new();
        let base = sample_bioware_probe();
        let raw = std::array::from_fn(|i| base[i / 4][i % 4]);
        app.init_resource::<DynamicProbeGrid>()
            .insert_resource(outdoor())
            .insert_resource(LevelLights::of_lamps_and_probes(vec![], vec![], [(Vec3::ZERO, raw)], 2))
            .add_systems(Update, update_probe_grid);
        app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
        app.world_mut().spawn((PathCamera, GlobalTransform::IDENTITY));
        app
    }

    #[test]
    fn outdoor_level_without_canopies_skips_baking_and_preserves_authored_sh() {
        let mut app = outdoor_level();
        let base = sample_bioware_probe();
        // Denerim Market has an outdoor sun and an authored probe, but no SpeedTree crowns.
        app.insert_resource(TreeCanopies::default()).update();
        let grid = app.world().resource::<DynamicProbeGrid>();
        assert!(!grid.is_active());
        assert_eq!(grid.total_baked, 0);
        assert_eq!(grid.last_frame_probes, 0);
        assert_eq!(grid.last_frame_us, 0);
        assert_eq!(grid.sample_irradiance(Vec3::Z, &base), base);

        // Removing the resource after a shaded frame must also bypass cached probes.
        app.insert_resource(overhead_canopy()).update();
        let grid = app.world().resource::<DynamicProbeGrid>();
        assert!(grid.is_active());
        assert_ne!(grid.sample_irradiance(Vec3::Z, &base), base);
        app.world_mut().remove_resource::<TreeCanopies>();
        app.update();
        let grid = app.world().resource::<DynamicProbeGrid>();
        assert!(!grid.is_active());
        assert_eq!(grid.last_frame_probes, 0);
        assert_eq!(grid.sample_irradiance(Vec3::Z, &base), base);
    }

    #[test]
    fn enclosed_terrain_restores_authored_light_and_reentry_resets_grid() {
        let mut app = outdoor_level();
        app.insert_resource(overhead_canopy()).update();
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
        assert_eq!(grid.sample_irradiance(Vec3::Z, &base), base);
        app.insert_resource(outdoor()).update();
        let grid = app.world().resource::<DynamicProbeGrid>();
        assert!(grid.is_active());
        assert_eq!(grid.total_baked, first);
    }

    #[test]
    fn clearing_misses_every_canopy_ray_and_preserves_authored_sh() {
        let base = sample_bioware_probe();
        let vis = canopy_visibility(Vec3::X * 30.0, &overhead_canopy());
        assert_eq!(vis, [1.0; 20]);
        let open = modulate_sh_by_visibility(&base, &vis);
        assert_eq!(open, base);
        for n in SH_TABLES.dirs {
            assert!(eval_sh_matrix(&open, n).abs_diff_eq(eval_sh_matrix(&base, n), 1e-4));
        }
    }

    #[test]
    fn dense_canopy_attenuates_only_the_sky_fraction_in_linear_light() {
        let vis = canopy_visibility(Vec3::ZERO, &overhead_canopy());
        // The most vertical ray crosses enough foliage to reach the transmission floor.
        assert!((vis[0] - 0.799).abs() < 0.001);
        assert!((vis[0].powf(WORKING_GAMMA) - 0.61).abs() < 1e-5);
        for (dir, v) in SH_TABLES.dirs.into_iter().zip(vis) {
            if dir.z <= 0.0 {
                assert_eq!(v, 1.0, "ground bounce at {dir:?}");
            } else {
                assert!((vis[0]..=1.0).contains(&v), "sky visibility at {dir:?}: {v}");
            }
        }
        let base = sample_bioware_probe();
        let shaded = modulate_sh_by_visibility(&base, &vis);
        let ratio = eval_sh_matrix(&shaded, Vec3::Z) / eval_sh_matrix(&base, Vec3::Z);
        assert!(ratio.min_element() > 0.79 && ratio.max_element() < 0.95, "{ratio:?}");
    }

    #[test]
    fn canopy_edge_preserves_directional_shade_towards_the_tree() {
        let vis = canopy_visibility(Vec3::new(4.2, 0.0, 1.0), &overhead_canopy());
        // An isotropic base isolates the difference between the clearing (+X) and canopy (-X).
        let base = fit_sh_matrix(&[Vec3::ONE; DIRS_COUNT]);
        let shaded = modulate_sh_by_visibility(&base, &vis);
        let east = eval_sh_matrix(&shaded, Vec3::X);
        let west = eval_sh_matrix(&shaded, Vec3::NEG_X);
        assert!((east - west).min_element() > 0.02, "east={east:?}, west={west:?}");
    }

    #[test]
    fn trilinear_sampling_blends_smoothly_and_falls_back_outside_grid() {
        let mut grid = DynamicProbeGrid {
            active: true,
            ..default()
        };
        let bright = [Vec4::splat(1.0); 12];
        let dark = [Vec4::splat(0.2); 12];
        for z in 1..=2 {
            for y in 2..=3 {
                grid.set_probe(IVec3::new(2, y, z), dark);
                grid.set_probe(IVec3::new(3, y, z), bright);
            }
        }
        let mid = grid.sample_irradiance(Vec3::new(2.5 * STEP_XY, 2.5 * STEP_XY, 1.5 * STEP_Z), &bright);
        assert!(mid.iter().all(|row| row.abs_diff_eq(Vec4::splat(0.6), 1e-4)));
        let far = grid.sample_irradiance(Vec3::new(999.0, 999.0, 1.0), &bright);
        assert_eq!(far, bright);
    }
}
