//! The geodesic sphere: the table of unit vectors an emitter's shape sampler draws its random direction from
//! (`GeodesicSphere::GeodesicSphere` 0x00A3CD60, `SubdivideTriangle` 0x00A3CAF0, `AddUniqueVertex` 0x00A3CA10,
//! `GetRandomVertex` 0x00A3C9E0, the game's one table `Physics::GetGeodesicSphere` 0x008187E0 with 2 levels; DAOLib's
//! dev/EFFECTS.md). An icosahedron (12 vertices, its 20 faces in the exe's index table at 0x00C1CBD0) cut twice, each
//! triangle into four by its edges' midpoints pushed to the sphere: 12, 42, 162 vertices, kept in the order they are
//! first met. A draw is `table[rand % 162]` from the table's own generator, `s = s * 0x343FD + 0x269EC3` and
//! `(s >> 16) & 0x7FFF`, the seed a static (0x00C4BF74) that starts at 0 and is never set.

use std::sync::{Mutex, OnceLock};

/// The icosahedron's faces (0x00C1CBD0), three vertex indices each.
const FACES: [u32; 60] = [
    1, 4, 6, 0, 6, 4, 0, 2, 10, 0, 8, 2, 1, 3, 9, 1, 11, 3, 2, 5, 7, 3, 7, 5, 6, 10, 11, 7, 11, 10, 4, 9, 8, 5, 8, 9,
    0, 10, 6, 0, 4, 8, 1, 6, 11, 1, 9, 4, 3, 11, 7, 3, 5, 9, 2, 7, 10, 2, 8, 5,
];

/// The levels the game's table is cut to.
pub const LEVELS: u32 = 2;

type V3 = [f32; 3];

fn normalized(v: V3) -> V3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l > 0.0 { [v[0] / l, v[1] / l, v[2] / l] } else { v }
}

/// The table of unit vectors.
pub struct GeodesicSphere {
    vertices: Vec<V3>,
}

impl GeodesicSphere {
    /// The sphere cut `levels` times.
    pub fn new(levels: u32) -> Self {
        let g = (5.0f32.sqrt() + 1.0) * 0.5;
        let mut sphere = Self {
            vertices: [
                [0.0, 1.0, g],
                [0.0, 1.0, -g],
                [0.0, -1.0, g],
                [0.0, -1.0, -g],
                [1.0, g, 0.0],
                [1.0, -g, 0.0],
                [-1.0, g, 0.0],
                [-1.0, -g, 0.0],
                [g, 0.0, 1.0],
                [g, 0.0, -1.0],
                [-g, 0.0, 1.0],
                [-g, 0.0, -1.0],
            ]
            .map(normalized)
            .to_vec(),
        };
        let mut faces = FACES.to_vec();
        for _ in 0..levels {
            let mut cut = Vec::with_capacity(faces.len() * 4);
            for t in faces.as_chunks::<3>().0 {
                sphere.subdivide(t[0], t[1], t[2], &mut cut);
            }
            faces = cut;
        }
        sphere
    }

    /// 0x00A3CAF0: the midpoints of (i0, i1), (i0, i2) and (i2, i1), and four triangles.
    fn subdivide(&mut self, i0: u32, i1: u32, i2: u32, out: &mut Vec<u32>) {
        let mid = |s: &mut Self, a: u32, b: u32| {
            let (a, b) = (s.vertices[a as usize], s.vertices[b as usize]);
            s.add_unique([
                a[0] * 0.5 + b[0] * 0.5,
                a[1] * 0.5 + b[1] * 0.5,
                a[2] * 0.5 + b[2] * 0.5,
            ])
        };
        let m01 = mid(self, i0, i1);
        let m02 = mid(self, i0, i2);
        let m21 = mid(self, i2, i1);
        out.extend_from_slice(&[i0, m01, m02, m01, i1, m21, m01, m21, m02, m02, m21, i2]);
    }

    /// 0x00A3CA10: the point normalised, its index among the vertices (one within 1e-6 on each axis is the same).
    fn add_unique(&mut self, point: V3) -> u32 {
        let p = normalized(point);
        if let Some(at) = self
            .vertices
            .iter()
            .position(|v| (0..3).all(|k| (p[k] - v[k]).abs() < 1e-6))
        {
            return at as u32;
        }
        self.vertices.push(p);
        (self.vertices.len() - 1) as u32
    }

    pub fn vertices(&self) -> &[V3] {
        &self.vertices
    }

    /// 0x00A3C9E0: the vertex a draw of the generator `seed` (advanced here) picks.
    pub fn random_vertex(&self, seed: &mut u32) -> V3 {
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
pub fn random_direction() -> V3 {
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
            let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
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
    fn a_random_direction_is_an_entry_of_the_shared_table() {
        let table = get_geodesic_sphere().vertices();
        for _ in 0..20 {
            let d = random_direction();
            assert!(table.contains(&d));
        }
    }
}
