//! Light-space hulls and the world objects that contribute caster bounds.

use paragon_math::math::Vec3;

/// The slice's depth in the sun's frame that a caster may pass it by on the light's side (0x00453DD5).
pub const NEAR_MARGIN: f32 = 3.0;
/// The least thickness of the caster box in x and y (the literal 1.0 at the end of `AddSphere`, 0x00452570, from
/// 0x00452824), in metres.
pub const LEAST_THICKNESS: f32 = 1.0;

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
/// true (`GetByte_0x48` 0x0055B450, MMHMeshCastRuntimeShadow). The level's geometry is no such object: its shadows are
/// its lightmaps (DAOElgaraShaders: drawing the level by the sun's matrix wrote 1375 of 262144 samples; Terrain1,
/// Terrain3, Static2 and the props have no shadow variant). Drawn in, the ground shaded itself by its own unbiased
/// depth and flickered (#452). The rule leaves out only the level's own geometry (the measured case); every object's
/// own model keeps its flag.
pub fn casts_into_sun_maps(source: CasterSource, mesh_flag: bool) -> bool {
    mesh_flag && source == CasterSource::Model
}

/// Draw category bit 18 (`"eye"`, `0x004F6660`), excluded by all four `Shadow*` submission groups in
/// `dadefaultsub.sub.xml`.
pub const EYE_SHADOW_CATEGORY: u64 = 1 << 18;
/// Node render-modifier attribute bits (`0x00472670`) that exclude a caster from `dadefaultsub.sub.xml`'s `Shadow*`
/// submission groups: `fadeoutobject` (`0x10`), `hidden` (`0x400`), and `UnsupportedCaster` (`0x20000`,
/// `NODE_NO_PSSM`).
pub const SHADOW_EXCLUDED_ATTRIBUTES: u32 = 0x10 | 0x400 | 0x2_0000;

/// Whether a renderable mesh enters `dadefaultsub.sub.xml`'s shadow partition groups (`Shadow0_visible`,
/// `Shadow0_invisible`, `Shadow1_visible`, `Shadow1_invisible`): [`casts_into_sun_maps`] holds, its semantic does not
/// carry `class eye`, and its node carries none of `fadeoutobject`, `hidden`, or `UnsupportedCaster`.
pub fn casts_in_shadow_group(source: CasterSource, mesh_flag: bool, categories: u64, attributes: u32) -> bool {
    casts_into_sun_maps(source, mesh_flag)
        && (categories & EYE_SHADOW_CATEGORY) == 0
        && (attributes & SHADOW_EXCLUDED_ATTRIBUTES) == 0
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
            Self {
                min: Vec3::new(f32::MAX, f32::MAX, f32::MAX),
                max: Vec3::new(f32::MIN, f32::MIN, f32::MIN),
            },
            |b, &p| Self {
                min: Vec3::new(b.min.x.min(p.x), b.min.y.min(p.y), b.min.z.min(p.z)),
                max: Vec3::new(b.max.x.max(p.x), b.max.y.max(p.y), b.max.z.max(p.z)),
            },
        )
    }
}

/// `Renderer::ShadowMaps::Partition::ComputeLightSpaceBounds` (0x004534A0): the slice's hull, the box of its eight
/// corners (level frame) taken through the sun's frame `axes` (the light's view rows at 0x00C1E830, 0x00453509): x and
/// y their least and greatest, z their range toward the sun. The exe stores z's greatest with the mins (+0x288) and its
/// least with the maxes (+0x298), and AddSphere (0x00452570) reads it so; here min and max are true.
pub fn compute_light_space_bounds(axes: &[Vec3; 3], corners: &[Vec3; 8]) -> Bounds {
    let [across, up, toward_sun] = *axes;
    Bounds::of(&corners.map(|p| Vec3::new(across.dot(p), up.dot(p), toward_sun.dot(p))))
}

/// `Renderer::ShadowMaps::Partition::BuildLightSpaceHull` (0x00453680), as `Partition::BeginFrame` (0x00453710) runs it
/// each frame: the slice's hull ([`compute_light_space_bounds`], 0x00453684) and the margin its casters' sun side may
/// pass it by, the hull's depth times [`NEAR_MARGIN`] (+0x6AC), made positive (`FABS` at 0x004536AB; +0x6B0). The
/// casters' box starts from [`EMPTY`] (0x004536BB to 0x004536F8) and the frame's casters from none (+0x67C,
/// 0x00453729).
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
    // The end of AddSphere (0x00452570, from 0x00452824): in x and y, min = min(min, max - 1), then max = max(max,
    // min + 1), so a thin box (or an inverted one, a sphere outside the hull) grows on its min side only. z's two lines
    // of the same shape leave it as it is (max(z, z + 1) written with its arguments crossed).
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

/// `Renderer::IPartitionUmbraCommander::MarkObjectInPartition` (0x00454BD0): an object the sun's camera reports goes
/// into the casters' box as its one world bounding `sphere` (level frame; none when the object answers no sphere,
/// 0x00454C12), and only when one of its `nodes` casts and is not hidden (the flag at [ESP+0x13], 0x00454D08). Its
/// centre is taken through the light's view rows `axes` (0x00C1E830, w 1 and divided through by it: a rotation, so the
/// dot products, 0x00454D3C and 0x00454D49), its radius as it is ([`add_sphere`], 0x00454D5E). Answers whether the
/// sphere went in.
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

#[cfg(test)]
mod tests;
