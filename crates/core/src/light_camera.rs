//! The shadow maps' light camera of a view slice (`Renderer::ShadowMaps::Partition::SetUpLightCamera`, 0x00452F90): the
//! orthographic camera Umbra is asked from (`ResolveCasterVisibility` 0x00452E90) which casters the slice's map needs.

/// The near plane of the camera's frustum (0x00AE7110, 0.001).
pub const NEAR: f32 = 0.001;
/// The least distance the camera stands back from the slice's centre (0x00AE7114, 80).
pub const LEAST_DISTANCE: f32 = 80.0;

type V = [f32; 3];

fn sub([ax, ay, az]: V, [bx, by, bz]: V) -> V {
    [ax - bx, ay - by, az - bz]
}
fn dot([ax, ay, az]: V, [bx, by, bz]: V) -> f32 {
    ax * bx + ay * by + az * bz
}
fn cross([ax, ay, az]: V, [bx, by, bz]: V) -> V {
    [ay * bz - az * by, az * bx - ax * bz, ax * by - ay * bx]
}
fn length(a: V) -> f32 {
    dot(a, a).sqrt()
}

/// `Vector3::Normalized` (0x00451A30): the vector over its length, or (1, 0, 0) where its squared length is below the
/// constant at 0x00AE7094 (1e-6).
fn normalized([x, y, z]: V) -> V {
    let squared = x * x + y * y + z * z;
    // The constant at 0x00AE7094.
    if squared < 1e-6 {
        return [1.0, 0.0, 0.0];
    }
    let f = 1.0 / squared.sqrt();
    [x * f, y * f, z * f]
}

/// The camera a slice's casters are asked from: where it stands, its three axes (the rows of the camera-to-cell matrix
/// the exe sets, 0x00453119 to 0x004531C6, which are not made perpendicular), and its orthographic frustum, `half` to
/// each side in x and y and from `NEAR` to `far` along z.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LightCamera {
    pub position: V,
    pub axes: [V; 3],
    pub half: f32,
    pub far: f32,
}

/// `SetUpLightCamera` (0x00452F90) for light travelling along `direction` (`s_lightDirection`, 0x00BF2100) over a slice of
/// that `centre` (+0x690) and first far `corner` (+0x110).
/// - up is (0, 1, 0) where the test `|d.z| - 1 < 0.001` (0x0045300C, the double at 0x00AE7118) holds, which it does for any
///   direction of unit length, else (0, 0, 1); the camera's x axis is `Normalized(d x up)` (0x00453014) and its z axis is `d`;
/// - `half` is the distance from the centre to the corner, and the camera stands back from the centre by `max(half, 80)`
///   (0x004530C6) along the light, so that its far plane is twice that.
pub fn set_up_light_camera(direction: V, centre: V, corner: V) -> LightCamera {
    let [dx, dy, dz] = direction;
    // The test at 0x0045300C against the double at 0x00AE7118.
    let up = if dz.abs() - 1.0 < 0.001 {
        [0.0, 1.0, 0.0]
    } else {
        [0.0, 0.0, 1.0]
    };
    let half = length(sub(corner, centre));
    let back = half.max(LEAST_DISTANCE);
    let [cx, cy, cz] = centre;
    LightCamera {
        position: [cx - back * dx, cy - back * dy, cz - back * dz],
        axes: [normalized(cross(direction, up)), up, direction],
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
    pub fn meets_sphere(&self, centre: V, radius: f32) -> bool {
        let [a, b, c] = self.axes;
        let det = dot(a, cross(b, c));
        if det == 0.0 {
            return true;
        }
        let rel = sub(centre, self.position);
        let [gx, gy, gz] = [cross(b, c), cross(c, a), cross(a, b)].map(|[x, y, z]| [x / det, y / det, z / det]);
        let (x, y, z) = (dot(rel, gx), dot(rel, gy), dot(rel, gz));
        x.abs() <= self.half + radius * length(gx)
            && y.abs() <= self.half + radius * length(gy)
            && z >= NEAR - radius * length(gz)
            && z <= self.far + radius * length(gz)
    }
}
