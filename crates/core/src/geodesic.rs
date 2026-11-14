//! The geodesic sphere: the table of unit vectors an emitter's shape sampler draws its random direction from
//! (`GeodesicSphere::GeodesicSphere` 0x00A3CD60, `SubdivideTriangle` 0x00A3CAF0, `AddUniqueVertex` 0x00A3CA10,
//! `GetRandomVertex` 0x00A3C9E0, the game's one table `Physics::GetGeodesicSphere` 0x008187E0 with 2 levels; DAOLib's
//! dev/EFFECTS.md). An icosahedron (12 vertices, its 20 faces in the exe's index table at 0x00C1CBD0) cut twice, each
//! triangle into four by its edges' midpoints pushed to the sphere: 12, 42, 162 vertices, kept in the order they are
//! first met. A draw is `table[rand % 162]` from the table's own generator, `s = s * 0x343FD + 0x269EC3` and
//! `(s >> 16) & 0x7FFF`, the seed a static (0x00C4BF74) that starts at 0 and is never set.

use crate::math::Vec3;
use std::sync::{Mutex, OnceLock};

/// The icosahedron's faces (0x00C1CBD0), three vertex indices each.
const FACES: [u32; 60] = [
    1, 4, 6, 0, 6, 4, 0, 2, 10, 0, 8, 2, 1, 3, 9, 1, 11, 3, 2, 5, 7, 3, 7, 5, 6, 10, 11, 7, 11, 10, 4, 9, 8, 5, 8, 9,
    0, 10, 6, 0, 4, 8, 1, 6, 11, 1, 9, 4, 3, 11, 7, 3, 5, 9, 2, 7, 10, 2, 8, 5,
];

/// The levels the game's table is cut to.
pub const LEVELS: u32 = 2;

/// `AddUniqueVertex`'s tolerance: a point within this of a vertex on every axis, strictly, is that vertex (the float at
/// 0x00B58D38, compared at 0x00A3CA65, 0x00A3CA85 and 0x00A3CAA5).
pub const SAME_VERTEX: f32 = 1e-6;

// `Vector3::Normalized` (0x00451A30), which the constructor (0x00A3CDFB on) and `AddUniqueVertex` (0x00A3CA26) call.

/// The table of unit vectors.
pub struct GeodesicSphere {
    vertices: Vec<Vec3>,
}

impl GeodesicSphere {
    /// The sphere cut `levels` times.
    pub fn new(levels: u32) -> Self {
        let g = (5.0f32.sqrt() + 1.0) * 0.5;
        let mut sphere = Self {
            vertices: [
                Vec3::new(0.0, 1.0, g),
                Vec3::new(0.0, 1.0, -g),
                Vec3::new(0.0, -1.0, g),
                Vec3::new(0.0, -1.0, -g),
                Vec3::new(1.0, g, 0.0),
                Vec3::new(1.0, -g, 0.0),
                Vec3::new(-1.0, g, 0.0),
                Vec3::new(-1.0, -g, 0.0),
                Vec3::new(g, 0.0, 1.0),
                Vec3::new(g, 0.0, -1.0),
                Vec3::new(-g, 0.0, 1.0),
                Vec3::new(-g, 0.0, -1.0),
            ]
            .map(Vec3::normalized)
            .to_vec(),
        };
        let mut faces = FACES.to_vec();
        for _ in 0..levels {
            let mut cut = Vec::with_capacity(faces.len() * 4);
            let (triangles, _) = faces.as_chunks();
            for &[i0, i1, i2] in triangles {
                sphere.subdivide_triangle(i0, i1, i2, &mut cut);
            }
            faces = cut;
        }
        sphere
    }

    /// `GeodesicSphere::SubdivideTriangle` (0x00A3CAF0): the midpoints of (i0, i1), (i0, i2) and (i2, i1), and four
    /// triangles appended to `out`.
    pub fn subdivide_triangle(&mut self, i0: u32, i1: u32, i2: u32, out: &mut Vec<u32>) {
        let mid = |s: &mut Self, a: u32, b: u32| {
            let (a, b) = (s.vertices[a as usize], s.vertices[b as usize]);
            s.add_unique_vertex(Vec3::new(
                a.x * 0.5 + b.x * 0.5,
                a.y * 0.5 + b.y * 0.5,
                a.z * 0.5 + b.z * 0.5,
            ))
        };
        let m01 = mid(self, i0, i1);
        let m02 = mid(self, i0, i2);
        let m21 = mid(self, i2, i1);
        out.extend_from_slice(&[i0, m01, m02, m01, i1, m21, m01, m21, m02, m02, m21, i2]);
    }

    /// `GeodesicSphere::AddUniqueVertex` (0x00A3CA10): the point normalised (`Vector3::Normalized`, so a point too short
    /// to have a direction is (1, 0, 0)), and the index of the first vertex within [`SAME_VERTEX`] of it on all three
    /// axes (the float difference's magnitude, strictly under; a NaN is never the same). With none, it is added at the
    /// end and its index is the old count.
    pub fn add_unique_vertex(&mut self, point: Vec3) -> u32 {
        let p = point.normalized();
        if let Some(at) = self.vertices.iter().position(|&v| {
            let d = p - v;
            d.x.abs() < SAME_VERTEX && d.y.abs() < SAME_VERTEX && d.z.abs() < SAME_VERTEX
        }) {
            return at as u32;
        }
        self.vertices.push(p);
        (self.vertices.len() - 1) as u32
    }

    pub fn vertices(&self) -> &[Vec3] {
        &self.vertices
    }

    /// 0x00A3C9E0: the vertex a draw of the generator `seed` (advanced here) picks.
    pub fn random_vertex(&self, seed: &mut u32) -> Vec3 {
        *seed = seed.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
        self.vertices[((*seed >> 16) & 0x7FFF) as usize % self.vertices.len()]
    }
}

/// `Physics::GetGeodesicSphere` (0x008187E0): the game's table, made once.
pub fn get_geodesic_sphere() -> &'static GeodesicSphere {
    static SPHERE: OnceLock<GeodesicSphere> = OnceLock::new();
    SPHERE.get_or_init(|| GeodesicSphere::new(LEVELS))
}

/// A random unit vector from the game's table and the one seed all its draws share (0x00C4BF74; 0 at the start).
pub fn random_direction() -> Vec3 {
    static SEED: Mutex<u32> = Mutex::new(0);
    let mut seed = SEED.lock().unwrap_or_else(|e| e.into_inner());
    get_geodesic_sphere().random_vertex(&mut seed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_162_unit_vectors_with_the_icosahedron_first() {
        let s = GeodesicSphere::new(LEVELS);
        assert_eq!(s.vertices().len(), 162);
        assert_eq!(GeodesicSphere::new(0).vertices().len(), 12);
        assert_eq!(GeodesicSphere::new(1).vertices().len(), 42);
        for v in s.vertices() {
            let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
            assert!((l - 1.0).abs() < 1e-5);
        }
        assert_eq!(s.vertices()[..12], GeodesicSphere::new(0).vertices()[..]);
    }

    #[test]
    fn a_draw_is_the_table_entry_the_generator_picks() {
        let s = GeodesicSphere::new(LEVELS);
        let mut seed = 0;
        // 0 * 0x343FD + 0x269EC3 = 0x269EC3; >> 16 = 0x26 = 38.
        assert_eq!(s.random_vertex(&mut seed), s.vertices()[38]);
        assert_eq!(seed, 0x0026_9EC3);
    }

    #[test]
    fn every_call_returns_the_one_shared_table() {
        let a = get_geodesic_sphere();
        let b = get_geodesic_sphere();
        assert!(std::ptr::eq(a, b));
    }

    #[test]
    fn the_table_is_built_once_and_later_calls_get_it_unchanged() {
        let before = get_geodesic_sphere().vertices().to_vec();
        for _ in 0..10 {
            random_direction();
        }
        let after = get_geodesic_sphere();
        assert_eq!(after.vertices(), &before[..]);
        assert!(std::ptr::eq(
            after.vertices().as_ptr(),
            get_geodesic_sphere().vertices().as_ptr()
        ));
    }

    #[test]
    fn the_table_is_the_sphere_cut_to_2_levels() {
        assert_eq!(LEVELS, 2);
        let s = get_geodesic_sphere();
        assert_eq!(s.vertices().len(), 162);
        assert_eq!(s.vertices(), GeodesicSphere::new(2).vertices());
    }

    #[test]
    fn an_added_point_is_normalised_by_vector3_normalized() {
        let mut s = GeodesicSphere::new(0);
        // Too short to have a direction: (1, 0, 0).
        assert_eq!(s.add_unique_vertex(Vec3::new(0.0, 0.0, 0.0)), 12);
        assert_eq!(s.vertices()[12], Vec3::new(1.0, 0.0, 0.0));
        // Scaled by the float reciprocal of the length, multiplied in.
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, 2.0, 3.0)), 13);
        let k = 1.0 / 14.0f32.sqrt();
        assert_eq!(s.vertices()[13], Vec3::new(k * 1.0, k * 2.0, k * 3.0));
        assert_eq!(s.vertices()[13], Vec3::new(1.0, 2.0, 3.0).normalized());
        // A longer point along the same direction is that vertex.
        assert_eq!(s.add_unique_vertex(Vec3::new(2.0, 0.0, 0.0)), 12);
        assert_eq!(s.vertices().len(), 14);
    }

    #[test]
    fn a_vertex_is_the_same_only_strictly_within_the_tolerance_on_every_axis() {
        let mut s = GeodesicSphere::new(0);
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, 0.0, 0.0)), 12);
        // Exactly the tolerance apart on y: not the same.
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, SAME_VERTEX, 0.0)), 13);
        assert_eq!(s.vertices()[13], Vec3::new(1.0, SAME_VERTEX, 0.0));
        // Half of it on z: the same.
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, 0.0, -SAME_VERTEX * 0.5)), 12);
        assert_eq!(s.vertices().len(), 14);
    }

    #[test]
    fn a_nan_point_is_never_the_same_and_is_always_added() {
        let mut s = GeodesicSphere::new(0);
        assert_eq!(s.add_unique_vertex(Vec3::new(f32::NAN, 0.0, 0.0)), 12);
        assert_eq!(s.add_unique_vertex(Vec3::new(f32::NAN, 0.0, 0.0)), 13);
        assert_eq!(s.vertices().len(), 14);
        assert!(s.vertices()[12].to_array().iter().all(|c| c.is_nan()));
    }

    #[test]
    fn the_first_vertex_that_matches_is_returned_not_the_nearest() {
        let mut s = GeodesicSphere::new(0);
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, 0.0, 0.0)), 12);
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, 1.5e-6, 0.0)), 13);
        // 0.9e-6 from vertex 12 and 0.6e-6 from vertex 13: both match, the first wins.
        assert_eq!(s.add_unique_vertex(Vec3::new(1.0, 0.9e-6, 0.0)), 12);
        assert_eq!(s.vertices().len(), 14);
    }

    #[test]
    fn a_match_returns_its_index_and_leaves_the_table_unchanged() {
        let mut s = GeodesicSphere::new(0);
        let before = s.vertices().to_vec();
        let v = before[5];
        assert_eq!(s.add_unique_vertex(Vec3::new(v.x * 3.0, v.y * 3.0, v.z * 3.0)), 5);
        assert_eq!(s.vertices(), &before[..]);
    }

    #[test]
    fn with_no_match_the_point_is_added_at_the_end_and_its_index_is_the_old_count() {
        let mut s = GeodesicSphere::new(0);
        let before = s.vertices().to_vec();
        assert_eq!(s.add_unique_vertex(Vec3::new(0.0, 0.0, 4.0)), 12);
        assert_eq!(s.vertices().len(), 13);
        assert_eq!(s.vertices()[..12], before[..]);
        assert_eq!(s.vertices()[12], Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(s.add_unique_vertex(Vec3::new(0.0, -3.0, 0.0)), 13);
        assert_eq!(s.vertices()[13], Vec3::new(0.0, -1.0, 0.0));
    }

    #[test]
    fn subdividing_shares_each_edge_midpoint_between_its_two_triangles() {
        // 20 faces have 30 edges: one cut adds 30 vertices, not 60.
        assert_eq!(GeodesicSphere::new(1).vertices().len(), 12 + 30);
        // Every vertex is unique beyond the tolerance.
        let s = GeodesicSphere::new(LEVELS);
        for (i, a) in s.vertices().iter().enumerate() {
            for b in &s.vertices()[..i] {
                let d = *a - *b;
                assert!(d.x.abs() >= SAME_VERTEX || d.y.abs() >= SAME_VERTEX || d.z.abs() >= SAME_VERTEX);
            }
        }
    }

    fn half_sum(a: Vec3, b: Vec3) -> Vec3 {
        Vec3::new(a.x * 0.5 + b.x * 0.5, a.y * 0.5 + b.y * 0.5, a.z * 0.5 + b.z * 0.5)
    }

    #[test]
    fn an_edge_midpoint_is_the_half_sum_pushed_to_the_sphere() {
        let mut s = GeodesicSphere::new(0);
        let v = s.vertices().to_vec();
        let mut out = Vec::new();
        s.subdivide_triangle(1, 4, 6, &mut out);
        assert_eq!(s.vertices()[12], half_sum(v[1], v[4]).normalized());
        assert_eq!(s.vertices()[13], half_sum(v[1], v[6]).normalized());
        assert_eq!(s.vertices()[14], half_sum(v[6], v[4]).normalized());
        let m = s.vertices()[12];
        assert!(((m.x * m.x + m.y * m.y + m.z * m.z).sqrt() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn midpoints_are_added_01_then_02_then_21_and_a_shared_edge_adds_nothing() {
        let mut s = GeodesicSphere::new(0);
        let mut out = Vec::new();
        s.subdivide_triangle(1, 4, 6, &mut out);
        assert_eq!(s.vertices().len(), 15);
        // The same triangle again: every midpoint is already there.
        let mut again = Vec::new();
        s.subdivide_triangle(1, 4, 6, &mut again);
        assert_eq!(again, out);
        assert_eq!(s.vertices().len(), 15);
        // A neighbour sharing the edge 6-4: (0, 6) is 15, (0, 4) is 16, (4, 6) is the earlier 14.
        let mut next = Vec::new();
        s.subdivide_triangle(0, 6, 4, &mut next);
        assert_eq!(s.vertices().len(), 17);
        assert_eq!(next, [0, 15, 16, 15, 6, 14, 15, 14, 16, 16, 14, 4]);
    }

    #[test]
    fn the_four_triangles_are_the_three_corners_then_the_middle() {
        let mut s = GeodesicSphere::new(0);
        let mut out = Vec::new();
        s.subdivide_triangle(1, 4, 6, &mut out);
        // m01 = 12, m02 = 13, m21 = 14.
        assert_eq!(out, [1, 12, 13, 12, 4, 14, 12, 14, 13, 13, 14, 6]);
    }

    #[test]
    fn the_output_is_appended_to() {
        let mut s = GeodesicSphere::new(0);
        let mut out = vec![7, 8, 9];
        s.subdivide_triangle(1, 4, 6, &mut out);
        assert_eq!(out.len(), 15);
        assert_eq!(out[..3], [7, 8, 9]);
        assert_eq!(out[3..], [1, 12, 13, 12, 4, 14, 12, 14, 13, 13, 14, 6]);
    }

    /// The golden ratio the exe computes: sqrt(5) as a double stored to a float, + 1.0 and * 0.5 in double, stored
    /// to a float (0x00A3CD9B-0x00A3CDC3).
    fn exe_golden_ratio() -> f32 {
        let s = 5.0f64.sqrt() as f32;
        ((s as f64 + 1.0) * 0.5) as f32
    }

    #[test]
    fn the_golden_ratio_is_sqrt5_plus_1_halved() {
        let g = exe_golden_ratio();
        let s = GeodesicSphere::new(0);
        assert_eq!(s.vertices()[0], Vec3::new(0.0, 1.0, g).normalized());
    }

    #[test]
    fn with_no_levels_the_sphere_is_the_12_normalised_icosahedron_vertices_in_order() {
        let g = exe_golden_ratio();
        let expected = [
            Vec3::new(0.0, 1.0, g),
            Vec3::new(0.0, 1.0, -g),
            Vec3::new(0.0, -1.0, g),
            Vec3::new(0.0, -1.0, -g),
            Vec3::new(1.0, g, 0.0),
            Vec3::new(1.0, -g, 0.0),
            Vec3::new(-1.0, g, 0.0),
            Vec3::new(-1.0, -g, 0.0),
            Vec3::new(g, 0.0, 1.0),
            Vec3::new(g, 0.0, -1.0),
            Vec3::new(-g, 0.0, 1.0),
            Vec3::new(-g, 0.0, -1.0),
        ]
        .map(Vec3::normalized);
        assert_eq!(GeodesicSphere::new(0).vertices(), &expected[..]);
    }

    #[test]
    fn the_icosahedron_vertices_are_unit_vectors() {
        for v in GeodesicSphere::new(0).vertices() {
            let l = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
            assert!((l - 1.0).abs() < 1e-6);
        }
    }

    /// Every triangle of `faces`, in order, cut once into `sphere`; the faces it makes.
    fn cut_all(sphere: &mut GeodesicSphere, faces: &[u32]) -> Vec<u32> {
        let mut out = Vec::new();
        let (triangles, _) = faces.as_chunks();
        for &[i0, i1, i2] in triangles {
            sphere.subdivide_triangle(i0, i1, i2, &mut out);
        }
        out
    }

    #[test]
    fn one_level_cuts_the_index_tables_faces_in_order() {
        let mut s = GeodesicSphere::new(0);
        let made = cut_all(&mut s, &FACES);
        assert_eq!(made.len(), 240);
        assert_eq!(GeodesicSphere::new(1).vertices(), s.vertices());
    }

    #[test]
    fn a_later_level_cuts_only_the_faces_the_level_before_made() {
        let mut s = GeodesicSphere::new(0);
        let level1 = cut_all(&mut s, &FACES);
        cut_all(&mut s, &level1);
        assert_eq!(s.vertices().len(), 162);
        assert_eq!(GeodesicSphere::new(2).vertices(), s.vertices());
        // Three levels: the 240 faces cut again into 960, never the earlier lists.
        let mut t = GeodesicSphere::new(0);
        let a = cut_all(&mut t, &FACES);
        let b = cut_all(&mut t, &a);
        cut_all(&mut t, &b);
        assert_eq!(GeodesicSphere::new(3).vertices(), t.vertices());
        assert_eq!(t.vertices().len(), 642);
    }

    #[test]
    fn a_random_direction_is_an_entry_of_the_shared_table() {
        let table = get_geodesic_sphere().vertices();
        for _ in 0..20 {
            let d = random_direction();
            assert!(table.contains(&d));
        }
    }
}
