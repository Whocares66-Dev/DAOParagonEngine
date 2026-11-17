//! A sun shadow map's partition (`Renderer::ShadowMaps::Partition`): the sun's frame, the slice's hull in it, the box of
//! the casters the map's projection is made over, and who casts. The maps' switch, level and reaches are [`crate::rendering::shadow_maps`]; the
//! light camera that tests a caster against a slice is [`crate::rendering::light_camera`].

use crate::math::Vec3;
use crate::rendering::shadow_maps::ShadowMaps;

/// The most a sun's way is from straight up before it is held there (`s_lightAngleLimit`, the float at 0x00BF2090), in
/// radians.
pub const STEEPEST: f32 = 0.6;
/// The slice's depth in the sun's frame that a caster may pass it by on the light's side (0x00453DD5).
pub const NEAR_MARGIN: f32 = 3.0;
/// The least thickness of the caster box in x and y (the literal 1.0 at the end of `AddSphere`, 0x00452570, from
/// 0x00452824), in metres.
pub const LEAST_THICKNESS: f32 = 1.0;
/// The share of the way a map's bounds move to the frame's each frame (the float at 0x00BF2088).
pub const EASE: f32 = 0.35;
/// A map's side at detail level 3 (0x00455580, the level stored first by 0x004556E0).
const SIDE_AT_MOST_DETAIL: usize = 1024;
/// A map's side at the levels below 3, and with no maps (0x00455580).
pub const SIDE: usize = 512;
/// The least detail level whose near map is blurred (`BlurPartition` 0x004518E0).
const NEAR_BLUR_FROM: i32 = 2;

/// The sun's maps as a level gives them: their side and whether the near one is blurred.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Maps {
    pub size: usize,
    pub near_blurred: bool,
}

impl ShadowMaps {
    /// The maps the flag and level give: none while off or at level 0; else level 1 and 2 give a side of 512 and 3 gives
    /// 1024 (0x00455580), the near map blurred at 2 and 3 (0x004518E0).
    pub fn maps(&self) -> Option<Maps> {
        match self.detail() {
            _ if !self.enabled() => None,
            0 => None,
            detail => Some(Maps {
                size: if detail == crate::rendering::shadow_maps::DETAIL_MOST {
                    SIDE_AT_MOST_DETAIL
                } else {
                    SIDE
                },
                near_blurred: detail >= NEAR_BLUR_FROM,
            }),
        }
    }
}

/// Where a mesh comes from, for whether it can reach the sun's maps.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CasterSource {
    /// A room's own model or a model placed in a room (the level's geometry, its ground included).
    Level,
    /// An object's model: a creature, the hero, a placeable.
    Model,
}

/// Whether a mesh is drawn into the sun's maps. The sun's light camera reports the objects it sees and the exe marks a
/// node only when its instance's object carries one of two flags, and then only if the mesh's own casts-shadow slot is
/// true (`GetByte_0x48` 0x0055B450, MMHMeshCastRuntimeShadow). The level's geometry is no such object: its shadows are its
/// lightmaps (DAOElgaraShaders: drawing the level by the sun's matrix wrote 1375 of 262144 samples; Terrain1, Terrain3,
/// Static2 and the props have no shadow variant). Drawn in, the ground shaded itself by its own unbiased depth and
/// flickered (#452). The rule leaves out only the level's own geometry (the measured case); every object's own model
/// keeps its flag.
pub fn casts_into_sun_maps(source: CasterSource, mesh_flag: bool) -> bool {
    mesh_flag && source == CasterSource::Model
}

/// The place whose room is the scene's focus: the controlled creature's, and while a cut runs the camera rig's
/// (`GameModeCutscene::Update` 0x00692C60 compares the scene's focus with `CCArea::RoomAt` of the rig's place, rig +0x70,
/// at 0x00692CCD and sets it where they differ, every update the cut is running).
pub fn focus_place(creature: Vec3, cutscene_camera: Option<Vec3>) -> Vec3 {
    cutscene_camera.unwrap_or(creature)
}

/// `Renderer::ShadowMaps::SetLightDirection` (0x00452A90): the sun's frame for light going `going`, its rows across, up,
/// and toward the sun. The way is made unit by `Vector3::Normalized` (0x00451A30, called at 0x00452ABD: (1, 0, 0) for no
/// way); where the arc cosine of its z (0x00452ADF) is past [`STEEPEST`] (the limit less than the angle, 0x00452AF0, so
/// a NaN angle holds nothing) its z becomes minus the limit's cosine (0x00452AFB to 0x00452B14) and it is made unit
/// again (0x00452B1A). The second row is (1, 0, 0) x the way and the first the way x that, each through `Normalized`.
pub fn set_light_direction(going: Vec3) -> [Vec3; 3] {
    let mut d = going.normalized();
    if STEEPEST < d.z.acos() {
        d.z = -STEEPEST.cos();
        d = d.normalized();
    }
    let a = Vec3::X.cross(d).normalized();
    let b = d.cross(a).normalized();
    [b, a, -d]
}

/// The view's camera as `BuildFrustum` (0x00451DB0) asks it (a `Renderer::PerspectiveCamera`): its place (slot 0x38,
/// `GetPosition`), its forward and right (slots 0x2C and 0x34, `GetForward` and `GetRight`), its field of view in radians
/// (slot 0x84, `GetFieldOfView`, the vertical one) and its aspect ratio (slot 0x1C, `GetAspectRatio`, width over height).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewCamera {
    pub position: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub fov: f32,
    pub aspect: f32,
}

/// A view slice as `BuildFrustum` (0x00451DB0) leaves it on the partition: its eight corners (+0xD0, near first, each
/// plane top left, top right, bottom right, bottom left) and its centre (+0x690).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SliceFrustum {
    pub corners: [Vec3; 8],
    pub centre: Vec3,
}

/// `Renderer::ShadowMaps::Partition::BuildFrustum` (0x00451DB0): the slice of `camera`'s view from `near` (+0xC0) to `far`
/// (+0xC4). Up is right x forward (0x00451E8B to 0x00451EDB, not made unit); each plane's half height is its distance
/// times the tangent of half the field of view (0x00451E19) and its half width that times the aspect (0x00451E65; no
/// aspect correction). A plane's corners are its centre, the camera's place plus the distance along forward, plus and
/// less those (0x00451F97 to 0x0045206C near, 0x00452141 to 0x004521F1 far). The centre is the near plus half the way
/// to the far, along forward (0x00452278 to 0x004522CB).
pub fn build_frustum(camera: &ViewCamera, near: f32, far: f32) -> SliceFrustum {
    let ViewCamera {
        position,
        forward,
        right,
        fov,
        aspect,
    } = *camera;
    let tangent = (fov * 0.5).tan();
    let up = right.cross(forward);
    let plane = |distance: f32| {
        let half_height = tangent * distance;
        let (across, rise) = (right * (half_height * aspect), up * half_height);
        let centre = forward * distance + position;
        [
            rise + centre - across,
            rise + centre + across,
            centre - rise + across,
            centre - rise - across,
        ]
    };
    let ([a, b, c, d], [e, f, g, h]) = (plane(near), plane(far));
    let middle = (far - near) * 0.5 + near;
    SliceFrustum {
        corners: [a, b, c, d, e, f, g, h],
        centre: forward * middle + position,
    }
}

/// A box in the sun's frame: the slice's hull, or the casters' box being built.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub min: Vec3,
    pub max: Vec3,
}

impl Bounds {
    /// The box of `points`: each component's least and greatest.
    pub fn of(points: &[Vec3]) -> Self {
        points.iter().fold(
            Bounds {
                min: Vec3::new(f32::MAX, f32::MAX, f32::MAX),
                max: Vec3::new(f32::MIN, f32::MIN, f32::MIN),
            },
            |b, &p| Bounds {
                min: Vec3::new(b.min.x.min(p.x), b.min.y.min(p.y), b.min.z.min(p.z)),
                max: Vec3::new(b.max.x.max(p.x), b.max.y.max(p.y), b.max.z.max(p.z)),
            },
        )
    }
}

/// `Renderer::ShadowMaps::Partition::ComputeLightSpaceBounds` (0x004534A0): the slice's hull, the box of its eight
/// corners (level frame) taken through the sun's frame `axes` (the light's view rows at 0x00C1E830, 0x00453509): x and y
/// their least and greatest, z their range toward the sun. The exe stores z's greatest with the mins (+0x288) and its
/// least with the maxes (+0x298), and AddSphere (0x00452570) reads it so; here min and max are true.
pub fn compute_light_space_bounds(axes: &[Vec3; 3], corners: &[Vec3; 8]) -> Bounds {
    let [across, up, toward_sun] = *axes;
    Bounds::of(&corners.map(|p| Vec3::new(across.dot(p), up.dot(p), toward_sun.dot(p))))
}

/// `Renderer::ShadowMaps::Partition::BuildLightSpaceHull` (0x00453680), as `Partition::BeginFrame` (0x00453710) runs it
/// each frame: the slice's hull ([`compute_light_space_bounds`], 0x00453684) and the margin its casters' sun side may
/// pass it by, the hull's depth times [`NEAR_MARGIN`] (+0x6AC), made positive (`FABS` at 0x004536AB; +0x6B0). The casters'
/// box starts from [`EMPTY`] (0x004536BB to 0x004536F8) and the frame's casters from none (+0x67C, 0x00453729).
pub fn build_light_space_hull(axes: &[Vec3; 3], corners: &[Vec3; 8]) -> (Bounds, f32) {
    let hull = compute_light_space_bounds(axes, corners);
    let margin = ((hull.max.z - hull.min.z) * NEAR_MARGIN).abs();
    (hull, margin)
}

/// The inverted extreme a casters' box starts from (`BuildLightSpaceHull` 0x00453680).
const EMPTY_EXTREME: f32 = 1.0e33;

/// The casters' box before any sphere (`BuildLightSpaceHull` 0x00453680: inverted extremes of 1e33).
pub const EMPTY: Bounds = Bounds {
    min: Vec3::new(EMPTY_EXTREME, EMPTY_EXTREME, EMPTY_EXTREME),
    max: Vec3::new(-EMPTY_EXTREME, -EMPTY_EXTREME, -EMPTY_EXTREME),
};

/// `Partition::AddSphere` (0x00452570): a sphere (centre, radius, in the sun's frame) into the casters' box, x and y
/// held in the slice's `hull`, z's light side (the sun's, +z here) allowed `margin` past it, the far side held in it,
/// then x and y at least [`LEAST_THICKNESS`] thick, grown on the min side.
pub fn add_sphere(casters: &mut Bounds, hull: &Bounds, margin: f32, c: Vec3, r: f32) {
    casters.min.x = hull.min.x.max(casters.min.x.min(c.x - r));
    casters.max.x = hull.max.x.min(casters.max.x.max(c.x + r));
    casters.min.y = hull.min.y.max(casters.min.y.min(c.y - r));
    casters.max.y = hull.max.y.min(casters.max.y.max(c.y + r));
    casters.max.z = (hull.max.z + margin).min(casters.max.z.max(c.z + r));
    casters.min.z = hull.min.z.max(casters.min.z.min(c.z - r));
    // The end of AddSphere (0x00452570, from 0x00452824): in x and y, min = min(min, max - 1), then max = max(max, min + 1),
    // so a thin box (or an inverted one, a sphere outside the hull) grows on its min side only. z's two lines of the same
    // shape leave it as it is (max(z, z + 1) written with its arguments crossed).
    casters.min.x = casters.min.x.min(casters.max.x - LEAST_THICKNESS);
    casters.max.x = casters.max.x.max(casters.min.x + LEAST_THICKNESS);
    casters.min.y = casters.min.y.min(casters.max.y - LEAST_THICKNESS);
    casters.max.y = casters.max.y.max(casters.min.y + LEAST_THICKNESS);
}

/// One of an object's nodes as `MarkObjectInPartition` (0x00454BD0) reads it: its casts-shadow slot (the node's slot
/// 0x20, 0x00454C4F) and its hidden flag (0x400 at +0x24, 0x00454C5B).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PartitionNode {
    pub casts: bool,
    pub hidden: bool,
}

/// `Renderer::IPartitionUmbraCommander::MarkObjectInPartition` (0x00454BD0): an object the sun's camera reports goes into
/// the casters' box as its one world bounding `sphere` (level frame; none when the object answers no sphere, 0x00454C12),
/// and only when one of its `nodes` casts and is not hidden (the flag at [ESP+0x13], 0x00454D08). Its centre is taken
/// through the light's view rows `axes` (0x00C1E830, w 1 and divided through by it: a rotation, so the dot products,
/// 0x00454D3C and 0x00454D49), its radius as it is ([`add_sphere`], 0x00454D5E). Answers whether the sphere went in.
pub fn mark_object_in_partition(
    casters: &mut Bounds,
    hull: &Bounds,
    margin: f32,
    axes: &[Vec3; 3],
    sphere: Option<(Vec3, f32)>,
    nodes: &[PartitionNode],
) -> bool {
    let Some((centre, radius)) = sphere else {
        return false;
    };
    if !nodes.iter().any(|n| n.casts && !n.hidden) {
        return false;
    }
    let [across, up, toward_sun] = *axes;
    let at = Vec3::new(across.dot(centre), up.dot(centre), toward_sun.dot(centre));
    add_sphere(casters, hull, margin, at, radius);
    true
}

/// How far, squared, the camera may move in a frame before the maps' smoothing starts again (`s_cameraMoveThresholdSq`,
/// 25.0 at 0x00BF20D8: 5 m).
pub const CAMERA_JUMP_SQUARED: f32 = 25.0;
/// The least cosine of the camera's turn in a frame that keeps the smoothing (`s_cameraTurnThresholdCos`, 0.95 at
/// 0x00BF20DC).
pub const CAMERA_TURN_COSINE: f32 = 0.95;

/// `Renderer::ShadowMaps::SetCamera` (0x00452960): whether the view's camera, at `now` (its place and forward) after
/// `last`, jumped: moved more than 5 m or turned past the cosine 0.95. Then both partitions are invalidated
/// (`Partition::Invalidate` 0x004517F0), and the next fit takes the frame's bounds whole ([`fit_projection`] with no last
/// bounds) instead of easing in from the old view's.
pub fn camera_jumped(last: (Vec3, Vec3), now: (Vec3, Vec3)) -> bool {
    let (was_at, was_facing) = last;
    let (at, facing) = now;
    at.distance_squared(was_at) > CAMERA_JUMP_SQUARED || facing.dot(was_facing) < CAMERA_TURN_COSINE
}

/// A map's bounds in the sun's frame as last kept (the partition's +0x640 and +0x650), and whether any figure was in
/// them (+0x678).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CasterBounds {
    pub min: Vec3,
    pub max: Vec3,
    pub cast: bool,
}

/// `Renderer::ShadowMaps::Partition::FitProjection` (0x00453240), its bounds: when the last frame had casters (+0x678),
/// min and max move from the last frame's [`EASE`] of the way to this frame's (0x00453266 to 0x004532F5); else they are
/// this frame's as they are. What it returns is kept as the next frame's last (0x640 to 0x66C), its `cast` this frame's
/// (HasCasters 0x004517D0, at 0x0045342B).
pub fn fit_projection(last: Option<&CasterBounds>, now: CasterBounds) -> CasterBounds {
    match last {
        Some(was) if was.cast => CasterBounds {
            min: was.min + (now.min - was.min) * EASE,
            max: was.max + (now.max - was.max) * EASE,
            cast: now.cast,
        },
        _ => now,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a camera at (1, 2, 3) looking along +y, its right +x (so up is +z), a field of view whose half tangent
    /// is 0.5, and an aspect of 2.
    fn view_camera() -> ViewCamera {
        ViewCamera {
            position: Vec3::new(1.0, 2.0, 3.0),
            forward: Vec3::Y,
            right: Vec3::X,
            fov: 2.0 * 0.5f32.atan(),
            aspect: 2.0,
        }
    }

    fn near_enough(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-4
    }

    fn assert_corners(got: &[Vec3], expected: &[Vec3]) {
        for (i, (g, e)) in got.iter().zip(expected).enumerate() {
            assert!(near_enough(*g, *e), "corner {i}: {g:?} against {e:?}");
        }
    }

    /// BuildFrustum 0x00451DB0 (0x00451EDF to 0x0045206C): the near corners are on the plane `near` along forward,
    /// tan(fov / 2) x near up and down and that times the aspect across: top left, top right, bottom right, bottom left.
    #[test]
    fn build_frustum_0x00451db0_puts_the_near_corners_at_near_along_forward() {
        let slice = build_frustum(&view_camera(), 2.0, 10.0);
        // Centre (1, 4, 3); half height 1, half width 2.
        assert_corners(
            &slice.corners[..4],
            &[
                Vec3::new(-1.0, 4.0, 4.0),
                Vec3::new(3.0, 4.0, 4.0),
                Vec3::new(3.0, 4.0, 2.0),
                Vec3::new(-1.0, 4.0, 2.0),
            ],
        );
    }

    /// 0x00452073 to 0x004521F1: the far corners follow the near ones, the same way at `far`.
    #[test]
    fn build_frustum_0x00451db0_puts_the_far_corners_at_far_along_forward() {
        let slice = build_frustum(&view_camera(), 2.0, 10.0);
        // Centre (1, 12, 3); half height 5, half width 10.
        assert_corners(
            &slice.corners[4..],
            &[
                Vec3::new(-9.0, 12.0, 8.0),
                Vec3::new(11.0, 12.0, 8.0),
                Vec3::new(11.0, 12.0, -2.0),
                Vec3::new(-9.0, 12.0, -2.0),
            ],
        );
    }

    /// 0x00451E8B to 0x00451EDB: up is right x forward, not made unit; the camera's own up is never asked. A right of
    /// length 2 doubles both the height and the width, and a right turned over turns the slice over.
    #[test]
    fn build_frustum_0x00451db0_takes_up_as_right_cross_forward_unnormalised() {
        let long = ViewCamera {
            right: Vec3::new(2.0, 0.0, 0.0),
            ..view_camera()
        };
        let slice = build_frustum(&long, 2.0, 10.0);
        // up = (2, 0, 0) x (0, 1, 0) = (0, 0, 2): half height 2, half width 2 x 2 x 1 = 4.
        assert!(
            near_enough(slice.corners[0], Vec3::new(-3.0, 4.0, 5.0)),
            "{:?}",
            slice.corners[0]
        );
        let flipped = ViewCamera {
            right: -Vec3::X,
            ..view_camera()
        };
        let slice = build_frustum(&flipped, 2.0, 10.0);
        // up = -z: the first corner is below and on +x.
        assert!(
            near_enough(slice.corners[0], Vec3::new(3.0, 4.0, 2.0)),
            "{:?}",
            slice.corners[0]
        );
    }

    /// 0x00451E49 to 0x00451E69: the half width is the half height times the aspect ratio exactly, with no aspect
    /// correction, at any field of view.
    #[test]
    fn build_frustum_0x00451db0_widens_by_the_aspect_alone() {
        for (fov, aspect) in [(0.5f32, 1.0f32), (1.0, 16.0 / 9.0), (1.4, 0.75)] {
            let camera = ViewCamera {
                fov,
                aspect,
                ..view_camera()
            };
            let slice = build_frustum(&camera, 3.0, 7.0);
            for plane in [&slice.corners[..4], &slice.corners[4..]] {
                let width = (plane[1] - plane[0]).length();
                let height = (plane[0] - plane[3]).length();
                assert!((width / height - aspect).abs() < 1e-5, "{fov} {aspect}");
                let distance = (plane[0] - camera.position).dot(camera.forward);
                assert!((height * 0.5 - distance * (fov * 0.5).tan()).abs() < 1e-4);
            }
        }
    }

    /// 0x00452278 to 0x004522CB: the centre (+0x690) is the place plus near + (far - near) x 0.5 along forward.
    #[test]
    fn build_frustum_0x00451db0_puts_the_centre_halfway_between_the_planes() {
        let slice = build_frustum(&view_camera(), 2.0, 10.0);
        assert!(
            near_enough(slice.centre, Vec3::new(1.0, 8.0, 3.0)),
            "{:?}",
            slice.centre
        );
        let near_mid = slice.corners[..4].iter().fold(Vec3::ZERO, |s, &c| s + c) * 0.25;
        let far_mid = slice.corners[4..].iter().fold(Vec3::ZERO, |s, &c| s + c) * 0.25;
        assert!(near_enough(slice.centre, (near_mid + far_mid) * 0.5));
    }

    /// 0x00451EBB and 0x00452284: the place is only an offset; moving it moves every corner and the centre alike.
    #[test]
    fn build_frustum_0x00451db0_moves_with_the_cameras_place() {
        let at = build_frustum(&view_camera(), 2.0, 10.0);
        let shift = Vec3::new(-5.0, 7.0, 0.5);
        let moved = ViewCamera {
            position: view_camera().position + shift,
            ..view_camera()
        };
        let there = build_frustum(&moved, 2.0, 10.0);
        assert_corners(&there.corners, &at.corners.map(|c| c + shift));
        assert!(near_enough(there.centre, at.centre + shift));
    }

    /// 0x00451E22, 0x00451E57, 0x00452073: the planes are the slice's near and far (+0xC0, +0xC4), as given.
    #[test]
    fn build_frustum_0x00451db0_takes_the_slices_near_and_far() {
        let camera = view_camera();
        for (near, far) in [(10.0, 30.0), (0.5, 10.0)] {
            let slice = build_frustum(&camera, near, far);
            for c in &slice.corners[..4] {
                assert!(((*c - camera.position).dot(camera.forward) - near).abs() < 1e-4);
            }
            for c in &slice.corners[4..] {
                assert!(((*c - camera.position).dot(camera.forward) - far).abs() < 1e-4);
            }
        }
    }

    /// BeginFrame 0x00453710: BuildFrustum's corners are BuildLightSpaceHull's (0x00453680); in the level's own frame
    /// the hull is their box, the far plane's width and height bounding it.
    #[test]
    fn begin_frame_0x00453710_builds_the_hull_from_the_frustums_corners() {
        let slice = build_frustum(&view_camera(), 2.0, 10.0);
        let (hull, margin) = build_light_space_hull(&[Vec3::X, Vec3::Y, Vec3::Z], &slice.corners);
        assert!(near_enough(hull.min, Vec3::new(-9.0, 4.0, -2.0)), "{hull:?}");
        assert!(near_enough(hull.max, Vec3::new(11.0, 12.0, 8.0)), "{hull:?}");
        assert!((margin - 10.0 * NEAR_MARGIN).abs() < 1e-3);
    }

    /// SetUpLightCamera 0x00452F90 reads the slice's centre (+0x690) and first far corner (+0x110): every far corner is
    /// as far from the centre, so the light camera's reach does not hang on which one it is.
    #[test]
    fn build_frustum_0x00451db0_gives_far_corners_equally_far_from_the_centre() {
        let slice = build_frustum(&view_camera(), 2.0, 10.0);
        let first = (slice.corners[4] - slice.centre).length();
        for c in &slice.corners[5..] {
            assert!(((*c - slice.centre).length() - first).abs() < 1e-4);
        }
    }

    /// Fixture: the controlled creature's place.
    const CREATURE_PLACE: Vec3 = Vec3::new(1.0, 2.0, 3.0);
    /// Fixture: the cut's camera.
    const CAMERA_EYE: Vec3 = Vec3::new(40.0, 50.0, 60.0);

    fn splat(v: f32) -> Vec3 {
        Vec3::new(v, v, v)
    }

    /// `GameModeCutscene::Update` (0x00692C60, 0x00692CCD): a running cut's focus room is the camera rig's place's, not the
    /// controlled creature's.
    #[test]
    fn the_focus_follows_the_cuts_camera_rig() {
        let (creature, eye) = (CREATURE_PLACE, CAMERA_EYE);
        assert_eq!(focus_place(creature, None), creature);
        assert_eq!(focus_place(creature, Some(eye)), eye);
    }

    #[test]
    fn the_levels_geometry_never_casts_into_the_sun_maps() {
        assert!(!casts_into_sun_maps(CasterSource::Level, true));
        assert!(!casts_into_sun_maps(CasterSource::Level, false));
    }

    /// A model's mesh casts exactly when its own casts-shadow slot is set (`GetByte_0x48` 0x0055B450, the node's +0x48,
    /// MMHMeshCastRuntimeShadow): the flag decides, and nothing else changes it.
    #[test]
    fn a_models_mesh_casts_exactly_when_its_casts_shadow_slot_is_set() {
        assert!(casts_into_sun_maps(CasterSource::Model, true));
        assert!(!casts_into_sun_maps(CasterSource::Model, false));
    }

    /// 0x00452ABD: the way is made unit before anything else, so its length does not matter.
    #[test]
    fn the_way_is_made_unit_first() {
        let going = Vec3::new(0.1, 0.2, 1.0);
        let [_, _, toward] = set_light_direction(going);
        assert!((-toward - going.normalized()).length() < 1e-6, "{toward:?}");
        let [b, a, t] = set_light_direction(going * 7.0);
        let [b1, a1, t1] = set_light_direction(going);
        assert!((b - b1).length() < 1e-6 && (a - a1).length() < 1e-6 && (t - t1).length() < 1e-6);
    }

    /// 0x00452AF0: a way whose arc cosine of z is within [`STEEPEST`] is kept as it is, made unit only.
    #[test]
    fn a_way_within_the_limit_is_kept() {
        let going = Vec3::new(0.2, -0.3, 1.0).normalized();
        assert!(going.z.acos() < STEEPEST);
        let [_, _, toward] = set_light_direction(going);
        assert!((-toward - going).length() < 1e-6, "{toward:?}");
        // Just inside the limit on the other side of x.
        let just = Vec3::new((STEEPEST - 0.01).sin(), 0.0, (STEEPEST - 0.01).cos());
        let [_, _, toward] = set_light_direction(just);
        assert!((-toward - just.normalized()).length() < 1e-6, "{toward:?}");
    }

    /// 0x00452B58 to 0x00452B86: the second row is (1, 0, 0) x d made unit, (0, -d.z, d.y) normalised.
    #[test]
    fn the_second_row_is_x_cross_the_way() {
        let [_, a, toward] = set_light_direction(Vec3::new(0.3, -0.2, 0.9));
        let d = -toward;
        let expected = Vec3::new(0.0, -d.z, d.y).normalized();
        assert!((a - expected).length() < 1e-6, "{a:?} against {expected:?}");
    }

    /// 0x00452B8B to 0x00452BE0: the first row is d x the second, made unit.
    #[test]
    fn the_first_row_is_the_way_cross_the_second() {
        let [b, a, toward] = set_light_direction(Vec3::new(-0.4, 0.5, -0.7));
        let d = -toward;
        let expected = d.cross(a).normalized();
        assert!((b - expected).length() < 1e-6, "{b:?} against {expected:?}");
    }

    /// 0x00452BED to 0x00452C50: the rows are b, a and -d, each unit and each at right angles to the others.
    #[test]
    fn the_rows_are_orthonormal() {
        for going in [
            Vec3::new(0.3, -0.2, -0.9),
            Vec3::new(0.1, 0.1, 1.0),
            Vec3::new(-2.0, 3.0, -1.0),
        ] {
            let [b, a, toward] = set_light_direction(going);
            for r in [b, a, toward] {
                assert!((r.length() - 1.0).abs() < 1e-5, "{r:?}");
            }
            assert!(b.dot(a).abs() < 1e-5 && b.dot(toward).abs() < 1e-5 && a.dot(toward).abs() < 1e-5);
        }
    }

    #[test]
    fn a_low_sun_is_held_steeper() {
        // A sun 10 degrees above the horizon, going east: held to z = -cos 0.6 before normalising.
        let going = Vec3::new(10f32.to_radians().cos(), 0.0, -10f32.to_radians().sin());
        let [_, _, toward] = set_light_direction(going);
        let d = -toward;
        let expected = Vec3::new(going.x, 0.0, -0.6f32.cos()).normalized();
        assert!((d - expected).length() < 1e-5, "{d:?} against {expected:?}");
        // About 50 degrees from straight down, not 80.
        let from_down = 180.0 - d.z.acos().to_degrees();
        assert!((from_down - 50.0).abs() < 1.0, "{from_down}");
    }

    #[test]
    fn the_frame_is_right_handed_and_toward_the_sun() {
        let [b, a, toward] = set_light_direction(Vec3::new(0.3, -0.2, -0.9));
        assert!((b.cross(a) - toward).length() < 1e-5);
        assert!(toward.z > 0.0);
    }

    /// 0x00452ABD: the way is made unit by `Vector3::Normalized`, which gives (1, 0, 0) for no length, so no way at all is
    /// taken as +x and held steeper from there. A way straight down keeps its frame: (0, 1, 0) across, +z toward the sun.
    #[test]
    fn a_way_with_no_length_is_normalizeds_x_axis_and_straight_down_keeps_its_frame() {
        let [_, _, toward] = set_light_direction(Vec3::ZERO);
        let held = Vec3::new(1.0, 0.0, -STEEPEST.cos()).normalized();
        assert!((-toward - held).length() < 1e-6, "{toward:?}");
        // Straight down has no x or y to keep, so held and made unit again it is straight down still; its second row is
        // (1, 0, 0) x (0, 0, -1) = (0, 1, 0).
        let [_, a, toward] = set_light_direction(Vec3::new(0.0, 0.0, -1.0));
        assert!(
            (a - Vec3::Y).length() < 1e-6 && (toward - Vec3::Z).length() < 1e-6,
            "{a:?} {toward:?}"
        );
    }

    #[test]
    fn a_sphere_is_held_in_the_slice_but_for_the_light_side_of_z() {
        let hull = Bounds {
            min: Vec3::new(-5.0, -5.0, 0.0),
            max: Vec3::new(5.0, 5.0, 2.0),
        };
        let margin = 6.0;
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(4.0, 0.0, 30.0), 3.0);
        // x never leaves the hull; z's sun side passes it by 3 depths.
        assert_eq!((box_.min.x, box_.max.x, box_.max.z), (1.0, 5.0, 8.0));
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(1.0, 1.0, -9.0), 1.0);
        assert_eq!(box_.min.z, 0.0, "the far side is held in the hull");
        assert!((box_.max.x - box_.min.x - 2.0).abs() < 1e-6);
    }

    #[test]
    fn a_thin_box_grows_to_a_metre_on_its_min_side() {
        let hull = Bounds {
            min: splat(-9.0),
            max: splat(9.0),
        };
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, 0.0, Vec3::ZERO, 0.1);
        assert!((box_.max.x - box_.min.x - 1.0).abs() < 1e-6);
        assert!((box_.max.y - box_.min.y - 1.0).abs() < 1e-6);
        // 0x00452570's tail: max stays the sphere's far side (0.1), min goes to max - 1.
        assert!((box_.max.x - 0.1).abs() < 1e-6 && (box_.min.x + 0.9).abs() < 1e-6);
    }

    /// Fixture: a hull wide enough to hold nothing back.
    fn wide_hull() -> Bounds {
        Bounds {
            min: splat(-100.0),
            max: splat(100.0),
        }
    }

    /// Fixture: a hull of x and y from -5 to 5 and z from -1 to 1.
    fn small_hull() -> Bounds {
        Bounds {
            min: Vec3::new(-5.0, -5.0, -1.0),
            max: Vec3::new(5.0, 5.0, 1.0),
        }
    }

    /// AddSphere 0x00452570 (0x00452574 to 0x00452734): x and y take the sphere's sides, centre less and plus the
    /// radius as given, the box's min the least and max the greatest of it and what it held.
    #[test]
    fn add_sphere_0x00452570_takes_the_spheres_sides_in_x_and_y() {
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &wide_hull(), 0.0, Vec3::new(1.0, 2.0, 3.0), 2.0);
        assert_eq!((box_.min.x, box_.max.x, box_.min.y, box_.max.y), (-1.0, 3.0, 0.0, 4.0));
        add_sphere(&mut box_, &wide_hull(), 0.0, Vec3::new(-5.0, 3.0, 3.0), 1.0);
        assert_eq!((box_.min.x, box_.max.x, box_.min.y, box_.max.y), (-6.0, 3.0, 0.0, 4.0));
    }

    /// AddSphere 0x00452570 (0x004525AD, 0x0045261C, 0x0045268C, 0x004526FC): x and y are held in the hull, a min never
    /// below the hull's and a max never above it.
    #[test]
    fn add_sphere_0x00452570_holds_x_and_y_in_the_hull() {
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), 0.0, Vec3::ZERO, 10.0);
        assert_eq!((box_.min.x, box_.max.x, box_.min.y, box_.max.y), (-5.0, 5.0, -5.0, 5.0));
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), 0.0, Vec3::new(4.0, -4.0, 0.0), 3.0);
        assert_eq!((box_.min.x, box_.max.x, box_.min.y, box_.max.y), (1.0, 5.0, -5.0, -1.0));
    }

    /// AddSphere 0x00452570 (0x00452743 to 0x004527A8): z's sun side takes centre plus radius, capped at the hull's sun side
    /// plus the margin (+0x288 + +0x6B0, 0x00452768): within the margin it passes the hull, beyond it it stops there.
    #[test]
    fn add_sphere_0x00452570_lets_zs_sun_side_pass_the_hull_by_the_margin() {
        let margin = 6.0;
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), margin, Vec3::new(0.0, 0.0, 2.0), 1.0);
        assert_eq!(box_.max.z, 3.0, "past the hull's 1, within the margin");
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), margin, Vec3::new(0.0, 0.0, 30.0), 3.0);
        assert_eq!(
            box_.max.z,
            1.0 + margin,
            "capped at the hull's sun side plus the margin"
        );
    }

    /// AddSphere 0x00452570 (0x004527B6 to 0x0045281E): z's far side takes centre less radius, held up at the hull's far
    /// side (+0x298, 0x004527E6), whatever the margin.
    #[test]
    fn add_sphere_0x00452570_holds_zs_far_side_in_the_hull() {
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), 6.0, Vec3::new(0.0, 0.0, -9.0), 1.0);
        assert_eq!(box_.min.z, -1.0);
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), 6.0, Vec3::ZERO, 0.5);
        assert_eq!(box_.min.z, -0.5);
    }

    /// AddSphere 0x00452570 (0x00452824 to 0x004528BC): x and y are made at least [`LEAST_THICKNESS`] thick, min =
    /// min(min, max - 1) and then max = max(max, min + 1): a thin box keeps its max and moves its min.
    #[test]
    fn add_sphere_0x00452570_makes_x_and_y_a_metre_thick_on_the_min_side() {
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &wide_hull(), 0.0, Vec3::new(2.0, -3.0, 0.0), 0.25);
        assert_eq!((box_.min.x, box_.max.x), (2.25 - LEAST_THICKNESS, 2.25));
        assert_eq!((box_.min.y, box_.max.y), (-2.75 - LEAST_THICKNESS, -2.75));
    }

    /// AddSphere 0x00452570: a sphere wholly outside the hull in x is clamped to an inverted box, which the tail
    /// (0x00452824) turns into one a metre thick, its min its max less 1: on the hull's high side min 4 and max 5, on its
    /// low side the box lies past the hull, at the sphere's clamped side.
    #[test]
    fn add_sphere_0x00452570_leaves_a_sphere_outside_the_hull_a_metre_thick() {
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), 0.0, Vec3::new(20.0, 0.0, 0.0), 1.0);
        assert_eq!((box_.min.x, box_.max.x), (5.0 - LEAST_THICKNESS, 5.0));
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &small_hull(), 0.0, Vec3::new(-20.0, 0.0, 0.0), 1.0);
        assert_eq!((box_.min.x, box_.max.x), (-19.0 - LEAST_THICKNESS, -19.0));
        assert!(box_.min.x <= box_.max.x);
    }

    /// AddSphere 0x00452570 (0x004528C2 to 0x00452900): z gets no thickness; its tail lines leave a thin z as the clamps gave it.
    #[test]
    fn add_sphere_0x00452570_leaves_z_thin() {
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &wide_hull(), 0.0, Vec3::ZERO, 0.25);
        assert_eq!((box_.min.z, box_.max.z), (-0.25, 0.25));
    }

    /// AddSphere 0x00452570: spheres add up into one box, each widening what the last left; with no thickening it is the
    /// same box whichever goes first.
    #[test]
    fn add_sphere_0x00452570_adds_spheres_up_in_either_order() {
        let a = (Vec3::new(1.0, 2.0, 3.0), 2.0);
        let b = (Vec3::new(-4.0, 0.0, -1.0), 1.5);
        let mut ab = EMPTY;
        add_sphere(&mut ab, &wide_hull(), 0.0, a.0, a.1);
        add_sphere(&mut ab, &wide_hull(), 0.0, b.0, b.1);
        let mut ba = EMPTY;
        add_sphere(&mut ba, &wide_hull(), 0.0, b.0, b.1);
        add_sphere(&mut ba, &wide_hull(), 0.0, a.0, a.1);
        assert_eq!(ab, ba);
        assert_eq!(
            (ab.min, ab.max),
            (Vec3::new(-5.5, -1.5, -2.5), Vec3::new(3.0, 4.0, 5.0))
        );
    }

    fn caster_bounds(min: Vec3, max: Vec3, cast: bool) -> CasterBounds {
        CasterBounds { min, max, cast }
    }

    /// `FitProjection` (0x00453240, 0x00453266 to 0x004532F5): after a frame with casters, each of min and max x, y, z is the
    /// last's plus 0.35 (0x00BF2088) of the way to this frame's.
    #[test]
    fn the_bounds_ease_from_the_last_frames_with_casters() {
        let was = caster_bounds(Vec3::new(0.0, 0.0, 0.0), Vec3::new(10.0, 10.0, 10.0), true);
        let now = caster_bounds(Vec3::new(10.0, -10.0, 20.0), Vec3::new(30.0, 0.0, 10.0), true);
        let got = fit_projection(Some(&was), now);
        assert_eq!(got.min, was.min + (now.min - was.min) * EASE);
        assert_eq!(got.max, was.max + (now.max - was.max) * EASE);
        assert!((got.min - Vec3::new(3.5, -3.5, 7.0)).length() < 1e-5);
        assert!((got.max - Vec3::new(17.0, 6.5, 10.0)).length() < 1e-5);
        assert!(got.cast);
    }

    /// 0x00453260: after a frame without casters, or with no last frame, the bounds are this frame's as they are.
    #[test]
    fn the_bounds_are_the_frames_own_after_a_frame_without_casters() {
        let was = caster_bounds(Vec3::ZERO, splat(10.0), false);
        let now = caster_bounds(Vec3::new(10.0, -10.0, 20.0), Vec3::new(30.0, 0.0, 21.0), true);
        for last in [Some(&was), None] {
            let got = fit_projection(last, now);
            assert_eq!((got.min, got.max, got.cast), (now.min, now.max, true));
        }
    }

    /// 0x00453266 and 0x0045342B: what a frame fits is the next's last, and its casters decide whether the next eases: casters,
    /// casters (eased), none, casters (not eased).
    #[test]
    fn the_next_frame_eases_only_after_a_frame_with_casters() {
        let a = caster_bounds(Vec3::ZERO, splat(10.0), true);
        let b = caster_bounds(splat(10.0), splat(20.0), true);
        let first = fit_projection(None, a);
        let second = fit_projection(Some(&first), b);
        assert!((second.min - splat(3.5)).length() < 1e-5);
        let third = fit_projection(Some(&second), caster_bounds(EMPTY.min, EMPTY.max, false));
        assert!(!third.cast);
        let fourth = fit_projection(Some(&third), b);
        assert_eq!((fourth.min, fourth.max), (b.min, b.max));
    }

    /// Fixture: a slice's eight corners, a box from (0, -2, -1) to (4, 2, 1) in the level.
    fn slice_corners() -> [Vec3; 8] {
        let (lo, hi) = (Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0));
        std::array::from_fn(|i| {
            Vec3::new(
                if i & 1 == 0 { lo.x } else { hi.x },
                if i & 2 == 0 { lo.y } else { hi.y },
                if i & 4 == 0 { lo.z } else { hi.z },
            )
        })
    }

    /// `ComputeLightSpaceBounds` (0x004534A0): the hull is the corners' box in the sun's frame (the light's view rows,
    /// 0x00C1E830), not in the level's: a slanted sun gives the box of the corners' dot products with its rows.
    #[test]
    fn the_hull_is_the_corners_box_in_the_suns_frame() {
        let axes = set_light_direction(Vec3::new(1.0, 1.0, -2.0));
        let corners = slice_corners();
        let hull = compute_light_space_bounds(&axes, &corners);
        for (axis, row) in axes.iter().enumerate() {
            let dots = corners.map(|c| row.dot(c));
            let least = dots.iter().copied().fold(f32::MAX, f32::min);
            let most = dots.iter().copied().fold(f32::MIN, f32::max);
            assert_eq!(
                (hull.min.to_array()[axis], hull.max.to_array()[axis]),
                (least, most),
                "axis {axis}"
            );
        }
        let level_box = Bounds::of(&corners);
        assert_ne!(
            hull.max.x - hull.min.x,
            level_box.max.x - level_box.min.x,
            "not the level's box"
        );
    }

    /// 0x00453535 to 0x00453593: x and y are the corners' own extremes, and a caster's x and y are held in them
    /// (AddSphere 0x00452570).
    #[test]
    fn the_hull_holds_the_casters_x_and_y() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let hull = compute_light_space_bounds(&axes, &slice_corners());
        assert_eq!((hull.min.x, hull.max.x, hull.min.y, hull.max.y), (0.0, 4.0, -2.0, 2.0));
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, 0.0, Vec3::new(3.0, 1.0, 0.0), 2.0);
        assert_eq!((box_.min.x, box_.max.x, box_.min.y, box_.max.y), (1.0, 4.0, -1.0, 2.0));
    }

    /// 0x00453597 to 0x004535BF: z is the corners' range toward the sun (greatest at +0x288, least at +0x298). The caster
    /// box's sun side is capped at the greatest plus the margin (AddSphere 0x0045276E), its far side held at the least
    /// (0x004527E6).
    #[test]
    fn the_hulls_depth_caps_the_casters_sides() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let hull = compute_light_space_bounds(&axes, &slice_corners());
        assert_eq!((hull.min.z, hull.max.z), (-1.0, 1.0));
        let margin = (hull.max.z - hull.min.z) * NEAR_MARGIN;
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(2.0, 0.0, 0.0), 20.0);
        assert_eq!((box_.min.z, box_.max.z), (-1.0, 1.0 + margin));
    }

    /// `BeginFrame` (0x00453710) through `BuildLightSpaceHull` (0x00453684): the frame's hull is the corners' box in the
    /// sun's frame, `ComputeLightSpaceBounds`'s own.
    #[test]
    fn the_frames_hull_is_the_corners_box_in_the_suns_frame() {
        let axes = set_light_direction(Vec3::new(1.0, -1.0, -2.0));
        let corners = slice_corners();
        let (hull, _) = build_light_space_hull(&axes, &corners);
        assert_eq!(hull, compute_light_space_bounds(&axes, &corners));
        let identity = [Vec3::X, Vec3::Y, Vec3::Z];
        let (hull, _) = build_light_space_hull(&identity, &corners);
        assert_eq!(
            (hull.min, hull.max),
            (Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0))
        );
    }

    /// 0x00453689 to 0x004536B5: the margin is |depth x +0x6AC| ([`NEAR_MARGIN`]), positive whichever way the sun faces.
    #[test]
    fn the_margin_is_the_hulls_depth_times_the_factor_made_positive() {
        let corners = slice_corners();
        let (_, margin) = build_light_space_hull(&[Vec3::X, Vec3::Y, Vec3::Z], &corners);
        assert_eq!(margin, 2.0 * NEAR_MARGIN);
        let (_, flipped) = build_light_space_hull(&[Vec3::X, -Vec3::Y, -Vec3::Z], &corners);
        assert_eq!(flipped, 2.0 * NEAR_MARGIN);
        assert!(flipped > 0.0);
    }

    /// BuildLightSpaceHull 0x00453680 (0x00453689 to 0x0045369D): the margin is the hull's own depth toward the sun
    /// (+0x288 less +0x298) times [`NEAR_MARGIN`] (+0x6AC), under a slanted sun as under a straight one.
    #[test]
    fn build_light_space_hull_0x00453680_gives_the_hulls_depth_times_the_near_margin() {
        let axes = set_light_direction(Vec3::new(1.0, -1.0, -2.0));
        let (hull, margin) = build_light_space_hull(&axes, &slice_corners());
        let depth = hull.max.z - hull.min.z;
        assert!(
            depth > 2.0,
            "the slanted sun sees the slice deeper than its 2 m: {depth}"
        );
        assert_eq!(margin, depth * NEAR_MARGIN);
    }

    /// BuildLightSpaceHull 0x00453680 (FABS at 0x004536AB): the margin is never negative, whichever way the sun's frame
    /// faces the slice, and a slice flat toward the sun gives none.
    #[test]
    fn build_light_space_hull_0x00453680_makes_the_margin_positive() {
        let corners = slice_corners();
        for going in [
            Vec3::new(0.3, 0.2, -1.0),
            Vec3::new(-0.3, 0.5, 1.0),
            Vec3::new(2.0, -1.0, -0.5),
        ] {
            let (hull, margin) = build_light_space_hull(&set_light_direction(going), &corners);
            assert!(margin >= 0.0, "{going:?}");
            assert_eq!(margin, ((hull.max.z - hull.min.z) * NEAR_MARGIN).abs());
        }
        let flat = corners.map(|c| Vec3::new(c.x, c.y, 0.0));
        let (_, margin) = build_light_space_hull(&[Vec3::X, Vec3::Y, Vec3::Z], &flat);
        assert_eq!(margin, 0.0);
    }

    /// BuildLightSpaceHull 0x00453680 (0x004536BB to 0x004536F8, the floats at 0x00AE7124 and 0x00AE7120): the casters'
    /// box starts inverted at 1e33, x and y and the far side of z (+0x518) high, the maxes and z's sun side (+0x508) low.
    #[test]
    fn build_light_space_hull_0x00453680_starts_the_casters_box_empty() {
        assert_eq!(EMPTY.min, splat(1.0e33));
        assert_eq!(EMPTY.max, splat(-1.0e33));
    }

    /// BuildLightSpaceHull 0x00453680 then AddSphere 0x00452570 (0x00452768 reads +0x6B0): the frame's margin is how far
    /// the casters' sun side may pass the hull, and no further.
    #[test]
    fn build_light_space_hull_0x00453680_gives_add_sphere_its_margin() {
        let (hull, margin) = build_light_space_hull(&[Vec3::X, Vec3::Y, Vec3::Z], &slice_corners());
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(2.0, 0.0, 50.0), 1.0);
        assert_eq!(box_.max.z, hull.max.z + margin);
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(2.0, 0.0, 2.0), 1.0);
        assert_eq!(box_.max.z, 3.0, "within the margin the sphere's own side");
    }

    /// 0x004536BB to 0x004536F8: the casters' box starts at inverted extremes of 1e33, so the first sphere inside the hull
    /// is the box, exactly.
    #[test]
    fn the_first_sphere_sets_the_empty_box() {
        assert_eq!(EMPTY.min, splat(1.0e33));
        assert_eq!(EMPTY.max, splat(-1.0e33));
        let (hull, margin) = build_light_space_hull(&[Vec3::X, Vec3::Y, Vec3::Z], &slice_corners());
        let mut box_ = EMPTY;
        add_sphere(&mut box_, &hull, margin, Vec3::new(2.0, 0.0, 0.0), 1.0);
        assert_eq!(
            (box_.min, box_.max),
            (Vec3::new(1.0, -1.0, -1.0), Vec3::new(3.0, 1.0, 1.0))
        );
    }

    /// 0x00453729: the frame's casters start from none (+0x67C = 0), whatever the last frame had. A frame whose objects
    /// add no sphere (`MarkObjectInPartition` 0x00454BD0) leaves the box empty and the map without casters
    /// (`FitProjection` 0x00453240 keeps this frame's count, 0x0045342B).
    #[test]
    fn a_frame_starts_with_no_casters_whatever_the_last_had() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let (hull, margin) = build_light_space_hull(&axes, &slice_corners());
        let last = CasterBounds {
            min: Vec3::new(1.0, -1.0, -1.0),
            max: Vec3::new(3.0, 1.0, 1.0),
            cast: true,
        };
        let mut box_ = EMPTY;
        let hidden = PartitionNode {
            casts: true,
            hidden: true,
        };
        let sphere = Some((Vec3::new(2.0, 0.0, 0.0), 1.0));
        let cast = mark_object_in_partition(&mut box_, &hull, margin, &axes, sphere, &[hidden]);
        assert!(!cast);
        assert_eq!(box_, EMPTY);
        let now = CasterBounds {
            min: box_.min,
            max: box_.max,
            cast,
        };
        assert!(!fit_projection(Some(&last), now).cast);
    }

    /// Fixture: a node that casts and is shown.
    const CASTING: PartitionNode = PartitionNode {
        casts: true,
        hidden: false,
    };

    /// Fixture: a wide hull about the origin, its margin, and the level's own axes as the sun's frame.
    fn wide_slice() -> (Bounds, f32, [Vec3; 3]) {
        let hull = Bounds {
            min: splat(-50.0),
            max: splat(50.0),
        };
        (hull, 0.0, [Vec3::X, Vec3::Y, Vec3::Z])
    }

    /// 0x00454C0E and 0x00454C12: an object that answers no world bounding sphere adds nothing, whatever its nodes.
    #[test]
    fn an_object_without_a_sphere_adds_nothing() {
        let (hull, margin, axes) = wide_slice();
        let mut box_ = EMPTY;
        assert!(!mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &axes,
            None,
            &[CASTING]
        ));
        assert_eq!(box_, EMPTY);
    }

    /// 0x00454C4F, 0x00454C5B and 0x00454D0D: with no node that both casts and lacks the hidden flag 0x400, the object's
    /// sphere is not added.
    #[test]
    fn an_object_with_no_casting_shown_node_adds_nothing() {
        let (hull, margin, axes) = wide_slice();
        let sphere = Some((Vec3::new(1.0, 2.0, 3.0), 2.0));
        let not_casting = PartitionNode {
            casts: false,
            hidden: false,
        };
        let hidden = PartitionNode {
            casts: true,
            hidden: true,
        };
        for nodes in [&[][..], &[not_casting], &[hidden], &[not_casting, hidden]] {
            let mut box_ = EMPTY;
            assert!(!mark_object_in_partition(
                &mut box_, &hull, margin, &axes, sphere, nodes
            ));
            assert_eq!(box_, EMPTY, "{nodes:?}");
        }
    }

    /// 0x00454C6E and 0x00454D5E: one casting, shown node among others is enough, and the sphere goes in once however many
    /// there are: the box is that of the one sphere.
    #[test]
    fn an_object_with_a_casting_shown_node_adds_its_sphere_once() {
        let (hull, margin, axes) = wide_slice();
        let sphere = (Vec3::new(1.0, 2.0, 3.0), 2.0);
        let hidden = PartitionNode {
            casts: true,
            hidden: true,
        };
        let mut once = EMPTY;
        add_sphere(&mut once, &hull, margin, sphere.0, sphere.1);
        for nodes in [&[hidden, CASTING][..], &[CASTING, CASTING, CASTING]] {
            let mut box_ = EMPTY;
            assert!(mark_object_in_partition(
                &mut box_,
                &hull,
                margin,
                &axes,
                Some(sphere),
                nodes
            ));
            assert_eq!(box_, once, "{nodes:?}");
            assert_eq!(
                (box_.min, box_.max),
                (Vec3::new(-1.0, 0.0, 1.0), Vec3::new(3.0, 4.0, 5.0))
            );
        }
    }

    /// 0x00454D0F to 0x00454D49: the centre is (x, y, z, 1) through the light's view rows (0x00C1E830) and divided by w,
    /// so its place in the sun's frame is its dot products with the three rows.
    #[test]
    fn the_centre_is_taken_through_the_light_view_rows() {
        let hull = Bounds {
            min: splat(-50.0),
            max: splat(50.0),
        };
        let axes = set_light_direction(Vec3::new(1.0, 1.0, -2.0));
        let centre = Vec3::new(4.0, -3.0, 2.0);
        let mut box_ = EMPTY;
        assert!(mark_object_in_partition(
            &mut box_,
            &hull,
            0.0,
            &axes,
            Some((centre, 2.0)),
            &[CASTING]
        ));
        let at = Vec3::new(axes[0].dot(centre), axes[1].dot(centre), axes[2].dot(centre));
        assert!((box_.min - (at - splat(2.0))).length() < 1e-5, "{box_:?}");
        assert!((box_.max - (at + splat(2.0))).length() < 1e-5, "{box_:?}");
        // Rows that only swap the level's axes: the centre (1, 2, 3) lands at (2, 3, 1).
        let mut swapped = EMPTY;
        assert!(mark_object_in_partition(
            &mut swapped,
            &hull,
            0.0,
            &[Vec3::Y, Vec3::Z, Vec3::X],
            Some((Vec3::new(1.0, 2.0, 3.0), 2.0)),
            &[CASTING]
        ));
        assert_eq!(
            (swapped.min, swapped.max),
            (Vec3::new(0.0, 1.0, -1.0), Vec3::new(4.0, 5.0, 3.0))
        );
    }

    /// 0x00454D4E and 0x00454D5E: the radius goes to `AddSphere` as it is, so the box is held in the hull and the sun side
    /// only passes it by the margin.
    #[test]
    fn the_radius_goes_in_as_it_is_through_add_sphere() {
        let (hull, margin) = build_light_space_hull(&[Vec3::X, Vec3::Y, Vec3::Z], &slice_corners());
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let mut box_ = EMPTY;
        assert!(mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &axes,
            Some((Vec3::new(2.0, 0.0, 0.0), 0.5)),
            &[CASTING]
        ));
        assert_eq!((box_.min.x, box_.max.x), (1.5, 2.5));
        let mut big = EMPTY;
        mark_object_in_partition(
            &mut big,
            &hull,
            margin,
            &axes,
            Some((Vec3::new(2.0, 0.0, 0.0), 20.0)),
            &[CASTING],
        );
        assert_eq!(
            (big.min, big.max),
            (Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0 + margin))
        );
    }

    /// `MarkNodeInPartition` (0x00454D70), 0x00454DC8: a lone node that answers no sphere (its slot +0x7c) adds nothing,
    /// though it casts and is shown.
    #[test]
    fn a_lone_node_without_a_sphere_adds_nothing() {
        let (hull, margin, axes) = wide_slice();
        let mut box_ = EMPTY;
        assert!(!mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &axes,
            None,
            &[CASTING]
        ));
        assert_eq!(box_, EMPTY);
    }

    /// 0x00454DCE: a lone node with the hidden flag 0x400 adds nothing, though it casts and has a sphere.
    #[test]
    fn a_lone_hidden_node_adds_nothing() {
        let (hull, margin, axes) = wide_slice();
        let hidden = PartitionNode {
            casts: true,
            hidden: true,
        };
        let mut box_ = EMPTY;
        let sphere = Some((Vec3::new(1.0, 2.0, 3.0), 2.0));
        assert!(!mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &axes,
            sphere,
            &[hidden]
        ));
        assert_eq!(box_, EMPTY);
    }

    /// 0x00454DE6: a lone node whose casts-shadow slot (+0x20) is false adds nothing.
    #[test]
    fn a_lone_node_that_does_not_cast_adds_nothing() {
        let (hull, margin, axes) = wide_slice();
        let not_casting = PartitionNode {
            casts: false,
            hidden: false,
        };
        let mut box_ = EMPTY;
        let sphere = Some((Vec3::new(1.0, 2.0, 3.0), 2.0));
        assert!(!mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &axes,
            sphere,
            &[not_casting]
        ));
        assert_eq!(box_, EMPTY);
    }

    /// 0x00454E63: a lone node with a sphere, shown and casting, adds its sphere once: the box is `AddSphere`'s for it.
    #[test]
    fn a_lone_casting_node_adds_its_sphere_once() {
        let (hull, margin, axes) = wide_slice();
        let (centre, radius) = (Vec3::new(1.0, 2.0, 3.0), 2.0);
        let mut once = EMPTY;
        add_sphere(&mut once, &hull, margin, centre, radius);
        let mut box_ = EMPTY;
        assert!(mark_object_in_partition(
            &mut box_,
            &hull,
            margin,
            &axes,
            Some((centre, radius)),
            &[CASTING]
        ));
        assert_eq!(box_, once);
        assert_eq!(
            (box_.min, box_.max),
            (Vec3::new(-1.0, 0.0, 1.0), Vec3::new(3.0, 4.0, 5.0))
        );
    }

    /// 0x00454E41 and 0x00454E4E: a lone node's centre is (x, y, z, 1) through the light's view rows (0x00C1E830) divided
    /// by w: its dot products with the sun's frame `SetLightDirection` gives.
    #[test]
    fn a_lone_nodes_centre_goes_through_the_suns_rows() {
        let hull = Bounds {
            min: splat(-50.0),
            max: splat(50.0),
        };
        let axes = set_light_direction(Vec3::new(-1.0, 2.0, -3.0));
        let centre = Vec3::new(-2.0, 5.0, 1.0);
        let mut box_ = EMPTY;
        assert!(mark_object_in_partition(
            &mut box_,
            &hull,
            0.0,
            &axes,
            Some((centre, 3.0)),
            &[CASTING]
        ));
        let at = Vec3::new(axes[0].dot(centre), axes[1].dot(centre), axes[2].dot(centre));
        assert!((box_.min - (at - splat(3.0))).length() < 1e-5, "{box_:?}");
        assert!((box_.max - (at + splat(3.0))).length() < 1e-5, "{box_:?}");
    }

    /// 0x00454E53: a lone node's radius goes to `AddSphere` as it is: a small one gives its own width, a large one is
    /// held in the hull but for the sun side of z, which passes it by the margin.
    #[test]
    fn a_lone_nodes_radius_goes_in_as_it_is() {
        let axes = [Vec3::X, Vec3::Y, Vec3::Z];
        let (hull, margin) = build_light_space_hull(&axes, &slice_corners());
        let mut small = EMPTY;
        assert!(mark_object_in_partition(
            &mut small,
            &hull,
            margin,
            &axes,
            Some((Vec3::new(2.0, 0.0, 0.0), 0.75)),
            &[CASTING]
        ));
        assert_eq!(
            (small.min.x, small.max.x, small.min.y, small.max.y),
            (1.25, 2.75, -0.75, 0.75)
        );
        let mut big = EMPTY;
        assert!(mark_object_in_partition(
            &mut big,
            &hull,
            margin,
            &axes,
            Some((Vec3::new(2.0, 0.0, 0.0), 30.0)),
            &[CASTING]
        ));
        assert_eq!(
            (big.min, big.max),
            (Vec3::new(0.0, -2.0, -1.0), Vec3::new(4.0, 2.0, 1.0 + margin))
        );
    }

    /// 0x00455580 and 0x004518E0: no maps while off or at level 0; a side of 512 at 1 and 2 and 1024 at 3; the near map
    /// blurred from 2.
    #[test]
    fn the_levels_give_the_maps_side_and_the_near_blur() {
        let mut maps = ShadowMaps::at_start(&Default::default());
        maps.set_enabled(true);
        let at = |maps: &mut ShadowMaps, level: i32| {
            maps.set_graphics_detail_level(level);
            maps.maps()
        };
        assert_eq!(at(&mut maps, 0), None);
        assert_eq!(
            at(&mut maps, 1),
            Some(Maps {
                size: 512,
                near_blurred: false
            })
        );
        assert_eq!(
            at(&mut maps, 2),
            Some(Maps {
                size: 512,
                near_blurred: true
            })
        );
        assert_eq!(
            at(&mut maps, 3),
            Some(Maps {
                size: 1024,
                near_blurred: true
            })
        );
        maps.set_enabled(false);
        assert_eq!(maps.maps(), None);
    }

    /// The maps' side at a level given while the game runs (`SetGraphicsDetailLevel`, which sets the flag for any level but 0).
    fn side_at(maps: &mut ShadowMaps, level: i32) -> Option<usize> {
        maps.set_graphics_detail_level(level);
        maps.maps().map(|m| m.size)
    }

    /// Create 0x00455580 (0x004556AD): at level 0 no maps are made.
    #[test]
    fn create_0x00455580_makes_no_maps_at_level_0() {
        let mut maps = ShadowMaps::at_start(&Default::default());
        assert_eq!(side_at(&mut maps, 0), None);
        maps.set_enabled(true);
        assert_eq!(maps.maps(), None, "the shadows option on makes none at level 0 either");
    }

    /// Create 0x00455580 (0x0045569E): levels 1 and 2 make maps of side 512.
    #[test]
    fn create_0x00455580_makes_512_at_levels_1_and_2() {
        let mut maps = ShadowMaps::at_start(&Default::default());
        assert_eq!(side_at(&mut maps, 1), Some(SIDE));
        assert_eq!(side_at(&mut maps, 2), Some(SIDE));
        assert_eq!(SIDE, 512);
    }

    /// Create 0x00455580 (0x004555AE): level 3 makes maps of side 1024.
    #[test]
    fn create_0x00455580_makes_1024_at_level_3() {
        let mut maps = ShadowMaps::at_start(&Default::default());
        assert_eq!(
            side_at(&mut maps, crate::rendering::shadow_maps::DETAIL_MOST),
            Some(SIDE_AT_MOST_DETAIL)
        );
        assert_eq!(SIDE_AT_MOST_DETAIL, 1024);
    }

    /// Create 0x00455580 (0x004555E6 to 0x00455631): the maps are made reaching 10 m (0x00AE72F8) and the square root of
    /// the far reach squared (900 in the image at 0x00BF20B4), 30 m, until a level changes while the game runs.
    #[test]
    fn create_0x00455580_makes_the_maps_with_the_created_reaches() {
        use crate::rendering::shadow_maps::{CREATED_REACHES, FAR_REACH_SQUARED_CREATED};
        assert_eq!(CREATED_REACHES, (10.0, 30.0));
        assert_eq!(FAR_REACH_SQUARED_CREATED.sqrt(), CREATED_REACHES.1);
        let maps = ShadowMaps::at_start(&Default::default());
        assert_eq!(maps.reaches(), CREATED_REACHES);
    }

    /// SetDetailLevel 0x004556E0 (Shutdown and Create, 0x0045571E and 0x00455723): a level changed while the game runs
    /// remakes the maps at its own side: 2 to 3 gives 1024, 3 to 2 gives 512, to 0 they go and from 0 they come back.
    #[test]
    fn create_0x00455580_remakes_the_maps_at_a_changed_levels_side() {
        let mut maps = ShadowMaps::at_start(&Default::default());
        assert_eq!(side_at(&mut maps, 2), Some(SIDE));
        assert_eq!(side_at(&mut maps, 3), Some(SIDE_AT_MOST_DETAIL));
        assert_eq!(side_at(&mut maps, 2), Some(SIDE));
        assert_eq!(side_at(&mut maps, 0), None);
        assert_eq!(side_at(&mut maps, 1), Some(SIDE));
        assert_eq!(side_at(&mut maps, 0), None);
        assert_eq!(side_at(&mut maps, 3), Some(SIDE_AT_MOST_DETAIL));
    }

    /// The near map's blur at a level, the maps on.
    fn near_blurred_at(level: i32) -> Option<bool> {
        let mut maps = ShadowMaps::at_start(&Default::default());
        maps.set_graphics_detail_level(level);
        maps.set_enabled(true);
        maps.maps().map(|m| m.near_blurred)
    }

    /// BlurPartition 0x004518E0: at detail 2 and 3 (`CMP [0x00BF22C8], 0x2`, `JL` at 0x004518E7) the near map is blurred.
    #[test]
    fn blur_partition_0x004518e0_blurs_the_near_map_from_detail_2() {
        assert_eq!(near_blurred_at(NEAR_BLUR_FROM), Some(true));
        assert_eq!(near_blurred_at(crate::rendering::shadow_maps::DETAIL_MOST), Some(true));
    }

    /// BlurPartition 0x004518E0: below detail 2 the `JL` at 0x004518E7 returns, and the near map is left as drawn.
    #[test]
    fn blur_partition_0x004518e0_leaves_the_near_map_below_detail_2() {
        assert_eq!(near_blurred_at(NEAR_BLUR_FROM - 1), Some(false));
    }

    /// BlurPartition 0x004518E0: any partition but 0 returns at 0x004518EE, so the maps carry the near map's blur alone and
    /// no far one (the pattern below names every field: a far blur added to `Maps` fails it).
    #[test]
    fn blur_partition_0x004518e0_blurs_partition_0_alone() {
        let Some(Maps { size: _, near_blurred }) = ({
            let mut maps = ShadowMaps::at_start(&Default::default());
            maps.set_graphics_detail_level(crate::rendering::shadow_maps::DETAIL_MOST);
            maps.maps()
        }) else {
            panic!("the maps are on at detail 3");
        };
        assert!(near_blurred);
    }

    /// BlurPartition 0x004518E0: with the flag clear (`TEST [0x00C1E7E4], 0x3` at 0x004518F0) nothing is blurred: at
    /// detail 3 with the maps switched off there is no near map to blur.
    #[test]
    fn blur_partition_0x004518e0_blurs_nothing_with_the_maps_off() {
        let mut maps = ShadowMaps::at_start(&Default::default());
        maps.set_graphics_detail_level(crate::rendering::shadow_maps::DETAIL_MOST);
        maps.set_enabled(false);
        assert_eq!(maps.maps(), None);
    }
}
