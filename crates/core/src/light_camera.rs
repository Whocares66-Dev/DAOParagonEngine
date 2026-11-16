//! The shadow maps' light camera of a view slice (`Renderer::ShadowMaps::Partition::SetUpLightCamera`, 0x00452F90): the
//! orthographic camera Umbra is asked from (`ResolveCasterVisibility` 0x00452E90) which casters the slice's map needs.

use crate::math::Vec3;
/// The near plane of the camera's frustum (0x00AE7110, 0.001).
pub const NEAR: f32 = 0.001;
/// The least distance the camera stands back from the slice's centre (0x00AE7114, 80).
pub const LEAST_DISTANCE: f32 = 80.0;

/// The camera a slice's casters are asked from: where it stands, its three axes (the rows of the camera-to-cell matrix
/// the exe sets, 0x00453119 to 0x004531C6, which are not made perpendicular), and its orthographic frustum, `half` to
/// each side in x and y and from `NEAR` to `far` along z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightCamera {
    pub position: Vec3,
    pub axes: [Vec3; 3],
    pub half: f32,
    pub far: f32,
}

/// `SetUpLightCamera` (0x00452F90) for light travelling along `direction` (`s_lightDirection`, 0x00BF2100) over a slice of
/// that `centre` (+0x690) and first far `corner` (+0x110).
/// - up is (0, 1, 0) where the test `|d.z| - 1 < 0.001` (0x0045300C, the double at 0x00AE7118) holds, which it does for any
///   direction of unit length, else (0, 0, 1); the camera's x axis is `Normalized(d x up)` (0x00453014) and its z axis is `d`;
/// - `half` is the distance from the centre to the corner, and the camera stands back from the centre by `max(half, 80)`
///   (0x004530C6) along the light, so that its far plane is twice that.
pub fn set_up_light_camera(direction: Vec3, centre: Vec3, corner: Vec3) -> LightCamera {
    let dz = direction.z;
    // The test at 0x0045300C against the double at 0x00AE7118.
    let up = if dz.abs() - 1.0 < 0.001 { Vec3::Y } else { Vec3::Z };
    let half = (corner - centre).length();
    let back = half.max(LEAST_DISTANCE);
    LightCamera {
        position: centre - direction * back,
        axes: [direction.cross(up).normalized(), up, direction],
        half,
        far: back + back,
    }
}

impl LightCamera {
    /// Whether a sphere is inside the camera's frustum or meets it, as a frustum is tested: against each pair of its planes
    /// in turn. The axes are not perpendicular, so a plane's distance from the sphere's centre is its coordinate over the
    /// length of the plane's normal (the dual vector of the axes). Umbra's own query (`Camera::resolveVisibility`, a closed
    /// library, note 0x00452E90 in dev/ledger_notes.csv) also takes occlusion and cells into account, which this does not; a
    /// camera whose axes lie in one plane takes every sphere.
    pub fn meets_sphere(&self, centre: Vec3, radius: f32) -> bool {
        let [a, b, c] = self.axes;
        let det = a.dot(b.cross(c));
        if det == 0.0 {
            return true;
        }
        let rel = centre - self.position;
        let [gx, gy, gz] =
            [b.cross(c), c.cross(a), a.cross(b)].map(|Vec3 { x, y, z }| Vec3::new(x / det, y / det, z / det));
        let (x, y, z) = (rel.dot(gx), rel.dot(gy), rel.dot(gz));
        x.abs() <= self.half + radius * gx.length()
            && y.abs() <= self.half + radius * gy.length()
            && z >= NEAR - radius * gz.length()
            && z <= self.far + radius * gz.length()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unit(v: Vec3) -> Vec3 {
        let n = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
        Vec3::new(v.x / n, v.y / n, v.z / n)
    }

    fn at(from: Vec3, along: Vec3, t: f32) -> Vec3 {
        Vec3::new(from.x + along.x * t, from.y + along.y * t, from.z + along.z * t)
    }

    /// Partition::SetUpLightCamera 0x00452F90: up is world (0, 1, 0) for a light of unit length (0x0045300C, the test
    /// |d.z| - 1 < 0.001 holds), the camera's x axis is `Normalized(d x up)` (0x00453014) and its z axis the light's own
    /// direction; the axes are not made perpendicular.
    #[test]
    fn set_up_light_camera_0x00452f90_has_the_exes_axes() {
        let d = unit(Vec3::new(0.3, 0.5, -0.8));
        let camera = set_up_light_camera(d, Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0));
        assert_eq!(camera.axes[1], Vec3::new(0.0, 1.0, 0.0));
        assert_eq!(camera.axes[2], d);
        // d x Y = (-dz, 0, dx), over its length.
        let n = (d.z * d.z + d.x * d.x).sqrt();
        let expected = [-d.z / n, 0.0, d.x / n];
        for (a, e) in camera.axes[0].to_array().iter().zip(expected) {
            assert!((a - e).abs() < 1e-6, "{:?} against {expected:?}", camera.axes[0]);
        }
    }

    /// 0x00452F90: where |d.z| - 1 is 0.001 or more (0x0045300C), up stays world (0, 0, 1), and the x axis is
    /// `Normalized(d x Z)`: for d = (1, 0, -2), d x Z = (0, -1, 0).
    #[test]
    fn set_up_light_camera_0x00452f90_keeps_z_up_past_the_test() {
        let d = Vec3::new(1.0, 0.0, -2.0);
        let camera = set_up_light_camera(d, Vec3::ZERO, Vec3::new(3.0, 4.0, 0.0));
        assert_eq!(camera.axes[1], Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(camera.axes[0], Vec3::new(0.0, -1.0, 0.0));
        assert_eq!(camera.axes[2], d);
        assert_eq!(camera.half, 5.0);
        assert_eq!(camera.position, Vec3::new(-LEAST_DISTANCE, 0.0, 2.0 * LEAST_DISTANCE));
    }

    /// 0x00452F90: a z that is NaN fails the test (the compare is unordered and the jump at 0x0045300C is taken): up
    /// stays world (0, 0, 1).
    #[test]
    fn set_up_light_camera_0x00452f90_keeps_z_up_for_a_nan_z() {
        let camera = set_up_light_camera(Vec3::new(0.0, 0.0, f32::NAN), Vec3::ZERO, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(camera.axes[1], Vec3::new(0.0, 0.0, 1.0));
    }

    /// 0x00452F90: the frustum's half extent is the centre's distance to the corner itself, unclamped, over all three
    /// axes (0x0045308C to 0x004530A4), while the stand-back is clamped to 80.
    #[test]
    fn set_up_light_camera_0x00452f90_half_is_the_unclamped_distance() {
        let d = Vec3::new(0.0, 0.0, -1.0);
        let camera = set_up_light_camera(d, Vec3::new(1.0, 1.0, 1.0), Vec3::new(3.0, 4.0, 7.0));
        assert_eq!(camera.half, 7.0);
        assert_eq!(camera.far, 2.0 * LEAST_DISTANCE);
    }

    /// 0x00452F90: the camera stands back from the slice's centre by max(the centre's distance to the corner, 80) (0x004530C6)
    /// along the light, and looks 2D deep.
    #[test]
    fn set_up_light_camera_0x00452f90_stands_back_by_at_least_eighty() {
        let d = Vec3::new(0.0, 0.0, -1.0);
        let near = set_up_light_camera(d, Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0 + 5.0, 3.0));
        assert_eq!(near.half, 5.0);
        assert_eq!(near.position, Vec3::new(1.0, 2.0, 3.0 + LEAST_DISTANCE));
        assert_eq!(near.far, 2.0 * LEAST_DISTANCE);
        let far = set_up_light_camera(d, Vec3::ZERO, Vec3::new(0.0, 120.0, 0.0));
        assert_eq!(far.position, Vec3::new(0.0, 0.0, 120.0));
        assert_eq!(far.far, 240.0);
    }

    /// 0x00452F90: the box's y runs along world Y, not along a perpendicular to the light: a point `half` away along Y is on
    /// its edge for a slanting sun, where a perpendicular frame's would put it beyond.
    #[test]
    fn set_up_light_camera_0x00452f90_the_y_extent_runs_along_world_y() {
        let d = unit(Vec3::new(0.3, 0.5, -0.8));
        let centre = Vec3::new(4.0, -2.0, 1.0);
        let camera = set_up_light_camera(d, centre, Vec3::new(centre.x + 10.0, centre.y, centre.z));
        assert!(camera.meets_sphere(at(centre, Vec3::new(0.0, 1.0, 0.0), 9.9), 0.0));
        assert!(!camera.meets_sphere(at(centre, Vec3::new(0.0, 1.0, 0.0), 10.1), 0.0));
        // The x extent runs along the camera's x axis, and a sphere's radius reaches in.
        assert!(camera.meets_sphere(at(centre, camera.axes[0], 9.9), 0.0));
        assert!(!camera.meets_sphere(at(centre, camera.axes[0], 10.1), 0.0));
        assert!(camera.meets_sphere(at(centre, camera.axes[0], 10.9), 2.0));
    }

    /// 0x00452F90: along the light the camera sees from 0.001 past its position (0x00AE7110) to twice its distance back:
    /// a sphere behind the camera is not seen, one beyond the slice by up to D is.
    #[test]
    fn set_up_light_camera_0x00452f90_sees_from_the_near_plane_to_twice_the_distance() {
        let d = Vec3::new(0.0, 0.0, -1.0);
        let camera = set_up_light_camera(d, Vec3::ZERO, Vec3::new(5.0, 0.0, 0.0));
        // The camera is at z = +80 looking down: the centre is 80 in front, z = -79 is 159 in front, z = 90 is behind it.
        assert!(camera.meets_sphere(Vec3::new(0.0, 0.0, -79.0), 0.0));
        assert!(!camera.meets_sphere(Vec3::new(0.0, 0.0, -81.0), 0.0));
        assert!(!camera.meets_sphere(Vec3::new(0.0, 0.0, 90.0), 0.0));
        assert!(camera.meets_sphere(Vec3::new(0.0, 0.0, 90.0), 11.0));
    }
}
