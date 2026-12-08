//! Stateless CPU PhysX geometry queries for animated bodies, camera fading and fallback picking.

/// The C ABI of native/paragon_native.h's stateless PhysX primitives.
mod sys {
    /// `dl_geometry`: a sphere's centre is `a`; a box's centre is `a` and half extents `b`; a capsule's spine
    /// endpoints are `a` and `b`. Only a box uses `rotation` (x, y, z, w).
    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct dl_geometry {
        /// 1 sphere, 2 box, 3 capsule.
        pub kind: i32,
        pub a: [f32; 3],
        pub b: [f32; 3],
        pub rotation: [f32; 4],
        pub radius: f32,
    }

    unsafe extern "C" {
        pub fn dl_geometry_ray(
            geometry: *const dl_geometry,
            from: *const f32,
            direction: *const f32,
            reach: f32,
            distance: *mut f32,
        ) -> i32;
        pub fn dl_geometry_overlaps_sphere(geometry: *const dl_geometry, centre: *const f32, radius: f32) -> i32;
        pub fn dl_geometry_overlaps(a: *const dl_geometry, b: *const dl_geometry) -> i32;
    }
}

/// A posed primitive, in any one consistent coordinate frame. Scale belongs in the dimensions/endpoints.
#[derive(Clone, Copy, Debug)]
pub enum Geometry {
    Sphere {
        centre: [f32; 3],
        radius: f32,
    },
    Box {
        centre: [f32; 3],
        /// Quaternion x, y, z, w.
        rotation: [f32; 4],
        half_extents: [f32; 3],
    },
    Capsule {
        /// The centres of the hemispheres; equal endpoints make a sphere.
        a: [f32; 3],
        b: [f32; 3],
        radius: f32,
    },
}

impl Geometry {
    fn raw(self) -> sys::dl_geometry {
        let mut raw = sys::dl_geometry::default();
        match self {
            Self::Sphere { centre, radius } => {
                raw.kind = 1;
                raw.a = centre;
                raw.radius = radius;
            }
            Self::Box {
                centre,
                rotation,
                half_extents,
            } => {
                raw.kind = 2;
                raw.a = centre;
                raw.b = half_extents;
                raw.rotation = rotation;
            }
            Self::Capsule { a, b, radius } => {
                raw.kind = 3;
                raw.a = a;
                raw.b = b;
                raw.radius = radius;
            }
        }
        raw
    }

    /// Surface-entry distance in metres, up to `reach`. Direction is normalized internally.
    /// Follows SDK semantics: starting inside returns zero. A zero reach tests point containment.
    /// Invalid geometry/rays and misses return none.
    pub fn raycast(self, from: [f32; 3], direction: [f32; 3], reach: f32) -> Option<f32> {
        let mut distance = 0.0;
        // SAFETY: all arguments point to live plain C values for the duration of the call.
        let met = unsafe { sys::dl_geometry_ray(&self.raw(), from.as_ptr(), direction.as_ptr(), reach, &mut distance) };
        (met != 0).then_some(distance)
    }

    /// Whether this solid overlaps the sphere; invalid inputs return false.
    pub fn overlaps_sphere(self, centre: [f32; 3], radius: f32) -> bool {
        // SAFETY: as in raycast; the SDK keeps no reference to these values.
        unsafe { sys::dl_geometry_overlaps_sphere(&self.raw(), centre.as_ptr(), radius) != 0 }
    }

    /// Whether the two solids overlap; invalid geometry returns false.
    pub fn overlaps(self, other: Self) -> bool {
        // SAFETY: both descriptors are live for this call; the SDK retains neither.
        unsafe { sys::dl_geometry_overlaps(&self.raw(), &other.raw()) != 0 }
    }
}
