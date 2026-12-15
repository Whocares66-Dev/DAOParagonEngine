//! CPU sun-ray occlusion index for open-sky room levels with an angled sun (e.g. Castle Cousland
//! `hrt201d`, Howe Estate `den401d`, Fort Drakon `den602d`, Soldier's Peak `kcc200d`, Vigil's Keep
//! `vgk310d`).
//!
//! Room-based levels (`chunked == false`) carry their courtyard wall shadows baked into static floor
//! lightmaps (`lm_raw.rgb`), while characters are lit by room-wide 600–750 m `_lc` fill lights and a
//! single probe per room. Casting a handful of sun rays per visible character against opaque room
//! geometry lets characters darken smoothly when stepping into courtyard wall shadows without
//! double-darkening baked floor shadows or adding extra shadow-map passes.

use bevy::mesh::{Indices, VertexAttributeValues};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// XY spatial hash cell edge length in metres (game space, Z-up).
const CELL_SIZE: f32 = 4.0;
/// Maximum distance (metres) to trace toward the sun for wall/tower occlusion.
const MAX_SUN_RAY: f32 = 60.0;
/// Maximum distance (metres) to trace straight up (+Z) to detect an indoor roof/ceiling overhead.
const MAX_CEILING_RAY: f32 = 30.0;
/// Minimum ray hit distance (metres) so a figure never self-intersects nearby floor/step bevels.
const MIN_HIT_DIST: f32 = 0.35;
/// Skip pathological giant triangles spanning more than this many cells per axis.
const MAX_CELLS_PER_AXIS: i32 = 16;
/// Vertical sample offsets (metres) around `body.centre.z` (legs, chest, head) for smooth transitions.
const SAMPLE_Z_OFFSETS: [f32; 3] = [-0.35, 0.10, 0.55];

/// Returns the normalized game-space (Z-up) unit vector pointing toward the sun when a room's
/// `DynamicShadowVectorGame` (`[dx, dy, dz, _]`, light travel direction) is an angled sun ray
/// rather than a vertical indoor drop shadow (`[0, 0, -1]`).
pub(crate) fn angled_room_sun(vector: [f32; 4]) -> Option<Vec3> {
    let dir = Vec3::new(vector[0], vector[1], vector[2]);
    if !dir.is_finite() {
        return None;
    }
    let len = dir.length();
    if len <= 1e-4 {
        return None;
    }
    let unit = dir / len;
    let horiz = unit.x.hypot(unit.y);
    (horiz > 0.15 && unit.z < -0.15).then_some(-unit)
}

#[derive(Clone, Copy)]
struct OccluderTri {
    a: Vec3,
    e1: Vec3,
    e2: Vec3,
    max_z: f32,
}

impl OccluderTri {
    fn from_points(a: Vec3, b: Vec3, c: Vec3) -> Option<Self> {
        let e1 = b - a;
        let e2 = c - a;
        if e1.cross(e2).length_squared() < 1e-6 {
            return None;
        }
        Some(Self {
            a,
            e1,
            e2,
            max_z: a.z.max(b.z).max(c.z),
        })
    }

    #[inline]
    fn intersect(&self, origin: Vec3, dir: Vec3, max_dist: f32) -> bool {
        if self.max_z < origin.z {
            return false;
        }
        let h = dir.cross(self.e2);
        let det = self.e1.dot(h);
        if det.abs() < 1e-6 {
            return false;
        }
        let inv_det = 1.0 / det;
        let s = origin - self.a;
        let u = inv_det * s.dot(h);
        if !(0.0..=1.0).contains(&u) {
            return false;
        }
        let q = s.cross(self.e1);
        let v = inv_det * dir.dot(q);
        if v < 0.0 || u + v > 1.0 {
            return false;
        }
        let t = inv_det * self.e2.dot(q);
        t > MIN_HIT_DIST && t < max_dist
    }
}

/// Level-wide spatial index of opaque static room triangles in game space (Z-up) for angled-sun
/// open-sky room levels. Empty on chunked outdoor levels, caves, and purely indoor room levels.
#[derive(Resource, Default)]
pub struct RoomSunOccluders {
    tris: Vec<OccluderTri>,
    cells: HashMap<(i32, i32), Vec<u32>>,
}

impl RoomSunOccluders {
    pub fn is_empty(&self) -> bool {
        self.tris.is_empty()
    }

    pub fn triangle_count(&self) -> usize {
        self.tris.len()
    }

    /// Indexes every triangle of `mesh` transformed into game space (Z-up) by `matrix`.
    pub(crate) fn push_mesh(&mut self, mesh: &Mesh, matrix: Mat4) {
        let Some(VertexAttributeValues::Float32x3(positions)) = mesh.attribute(Mesh::ATTRIBUTE_POSITION) else {
            return;
        };
        let mut push_tri = |i0: usize, i1: usize, i2: usize| {
            let (Some(&p0), Some(&p1), Some(&p2)) = (positions.get(i0), positions.get(i1), positions.get(i2)) else {
                return;
            };
            let a = matrix.transform_point3(Vec3::from_array(p0));
            let b = matrix.transform_point3(Vec3::from_array(p1));
            let c = matrix.transform_point3(Vec3::from_array(p2));
            self.push_triangle(a, b, c);
        };
        match mesh.indices() {
            Some(Indices::U32(indices)) => {
                for &[i0, i1, i2] in indices.as_chunks::<3>().0 {
                    push_tri(i0 as usize, i1 as usize, i2 as usize);
                }
            }
            Some(Indices::U16(indices)) => {
                for &[i0, i1, i2] in indices.as_chunks::<3>().0 {
                    push_tri(usize::from(i0), usize::from(i1), usize::from(i2));
                }
            }
            None => {
                for base in (0..positions.len()).step_by(3) {
                    if base + 2 < positions.len() {
                        push_tri(base, base + 1, base + 2);
                    }
                }
            }
        }
    }

    pub(crate) fn push_triangle(&mut self, a: Vec3, b: Vec3, c: Vec3) {
        let Some(tri) = OccluderTri::from_points(a, b, c) else {
            return;
        };
        let min_x = (a.x.min(b.x).min(c.x) / CELL_SIZE).floor() as i32;
        let max_x = (a.x.max(b.x).max(c.x) / CELL_SIZE).floor() as i32;
        let min_y = (a.y.min(b.y).min(c.y) / CELL_SIZE).floor() as i32;
        let max_y = (a.y.max(b.y).max(c.y) / CELL_SIZE).floor() as i32;
        if max_x - min_x > MAX_CELLS_PER_AXIS || max_y - min_y > MAX_CELLS_PER_AXIS {
            return;
        }
        let Ok(idx) = u32::try_from(self.tris.len()) else {
            return;
        };
        self.tris.push(tri);
        for gx in min_x..=max_x {
            for gy in min_y..=max_y {
                self.cells.entry((gx, gy)).or_default().push(idx);
            }
        }
    }

    /// Returns `true` if a ray from `origin` along unit `to_sun` hits any indexed triangle within `max_dist`.
    pub(crate) fn ray_occluded(&self, origin: Vec3, to_sun: Vec3, max_dist: f32) -> bool {
        if self.tris.is_empty() || max_dist <= MIN_HIT_DIST {
            return false;
        }
        // 2D Amanatides-Woo DDA across XY grid cells visited by the ray segment.
        let end = origin + to_sun * max_dist;
        let mut gx = (origin.x / CELL_SIZE).floor() as i32;
        let mut gy = (origin.y / CELL_SIZE).floor() as i32;
        let end_gx = (end.x / CELL_SIZE).floor() as i32;
        let end_gy = (end.y / CELL_SIZE).floor() as i32;

        let step_x = if to_sun.x > 0.0 { 1 } else { -1 };
        let step_y = if to_sun.y > 0.0 { 1 } else { -1 };

        let next_boundary_x = if to_sun.x > 0.0 {
            (gx + 1) as f32 * CELL_SIZE
        } else {
            gx as f32 * CELL_SIZE
        };
        let next_boundary_y = if to_sun.y > 0.0 {
            (gy + 1) as f32 * CELL_SIZE
        } else {
            gy as f32 * CELL_SIZE
        };

        let mut t_max_x = if to_sun.x.abs() > 1e-6 {
            (next_boundary_x - origin.x) / to_sun.x
        } else {
            f32::INFINITY
        };
        let mut t_max_y = if to_sun.y.abs() > 1e-6 {
            (next_boundary_y - origin.y) / to_sun.y
        } else {
            f32::INFINITY
        };
        let t_delta_x = if to_sun.x.abs() > 1e-6 {
            CELL_SIZE / to_sun.x.abs()
        } else {
            f32::INFINITY
        };
        let t_delta_y = if to_sun.y.abs() > 1e-6 {
            CELL_SIZE / to_sun.y.abs()
        } else {
            f32::INFINITY
        };

        // Bound iterations safely against floating-point edge cases.
        let max_steps = (end_gx - gx).abs() + (end_gy - gy).abs() + 2;
        for _ in 0..max_steps {
            if let Some(bucket) = self.cells.get(&(gx, gy)) {
                for &idx in bucket {
                    if self.tris[idx as usize].intersect(origin, to_sun, max_dist) {
                        return true;
                    }
                }
            }
            if gx == end_gx && gy == end_gy {
                break;
            }
            if t_max_x < t_max_y {
                if t_max_x > max_dist {
                    break;
                }
                t_max_x += t_delta_x;
                gx += step_x;
            } else {
                if t_max_y > max_dist {
                    break;
                }
                t_max_y += t_delta_y;
                gy += step_y;
            }
        }
        false
    }

    /// Fraction (`0.0..=1.0`) of vertical samples across a figure's body that have an unobstructed
    /// line of sight to the sun along unit `to_sun` (game space, Z-up).
    ///
    /// Returns `1.0` immediately when a roof or ceiling lies directly overhead so roofed indoor
    /// halls inside mixed courtyard levels (e.g. Castle Cousland `hrt201d` library / great hall)
    /// keep their full authored indoor lighting.
    pub(crate) fn sun_visibility(&self, centre: Vec3, to_sun: Vec3) -> f32 {
        if self.tris.is_empty() || to_sun.z <= 0.0 {
            return 1.0;
        }
        if self.ray_occluded(centre + Vec3::new(0.0, 0.0, 0.5), Vec3::Z, MAX_CEILING_RAY) {
            return 1.0;
        }
        let mut lit = 0u32;
        for dz in SAMPLE_Z_OFFSETS {
            let origin = centre + Vec3::new(0.0, 0.0, dz);
            if !self.ray_occluded(origin, to_sun, MAX_SUN_RAY) {
                lit += 1;
            }
        }
        lit as f32 / SAMPLE_Z_OFFSETS.len() as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn angled_room_sun_accepts_courtyard_sun_and_rejects_vertical_indoor_drop() {
        // Castle Cousland (`hrt201d`): angled sun vector.
        let sun = angled_room_sun([-0.331459, -0.263029, -0.9060633, 0.0]).expect("angled sun");
        assert!((sun.length() - 1.0).abs() < 1e-5);
        assert!(sun.z > 0.85 && sun.x > 0.3);

        // Redcliffe Castle (`lak201d`) / indoor vertical drop shadow: rejected.
        assert!(angled_room_sun([0.0, 0.0, -1.0, 0.0]).is_none());
        // Upward or zero vector: rejected.
        assert!(angled_room_sun([0.5, 0.5, 0.5, 0.0]).is_none());
        assert!(angled_room_sun([0.0, 0.0, 0.0, 0.0]).is_none());
    }

    #[test]
    fn wall_occluder_shades_behind_wall_and_clears_in_open_sunlight() {
        let mut occ = RoomSunOccluders::default();
        // Vertical 10 m wall at x = 2.0, y in [-5, 5], z in [0, 10].
        occ.push_triangle(
            Vec3::new(2.0, -5.0, 0.0),
            Vec3::new(2.0, 5.0, 0.0),
            Vec3::new(2.0, 5.0, 10.0),
        );
        occ.push_triangle(
            Vec3::new(2.0, -5.0, 0.0),
            Vec3::new(2.0, 5.0, 10.0),
            Vec3::new(2.0, -5.0, 10.0),
        );
        // Floor slab at z = 0 should never occlude upward rays.
        occ.push_triangle(
            Vec3::new(-10.0, -5.0, 0.0),
            Vec3::new(10.0, -5.0, 0.0),
            Vec3::new(10.0, 5.0, 0.0),
        );

        let to_sun = angled_room_sun([-0.5, 0.0, -0.866, 0.0]).unwrap();
        // Standing just behind the wall (x = 0.0): ray toward +x,+z hits the wall at z ~ 3.5 m.
        assert_eq!(occ.sun_visibility(Vec3::new(0.0, 0.0, 1.0), to_sun), 0.0);
        // Standing well out in the courtyard (x = -6.0): ray clears the 10 m wall top.
        assert_eq!(occ.sun_visibility(Vec3::new(-6.0, 0.0, 1.0), to_sun), 1.0);
        // Standing in front of the wall (x = 4.0): unobstructed.
        assert_eq!(occ.sun_visibility(Vec3::new(4.0, 0.0, 1.0), to_sun), 1.0);

        // Adding a roof slab at z = 6.0 over x in [-2, 2] turns (0, 0, 1) into a roofed indoor room,
        // so it must keep full authored indoor lighting (1.0) rather than dimming as a courtyard shadow.
        occ.push_triangle(
            Vec3::new(-2.0, -5.0, 6.0),
            Vec3::new(2.0, -5.0, 6.0),
            Vec3::new(2.0, 5.0, 6.0),
        );
        occ.push_triangle(
            Vec3::new(-2.0, -5.0, 6.0),
            Vec3::new(2.0, 5.0, 6.0),
            Vec3::new(-2.0, 5.0, 6.0),
        );
        assert_eq!(occ.sun_visibility(Vec3::new(0.0, 0.0, 1.0), to_sun), 1.0);
    }
}
