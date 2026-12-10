//! Bounds from mesh nodes and cached world bounding spheres.

use super::FLAG_0X100;
use paragon_math::math::vec4::{Vec4, normalize_w};
use paragon_math::math::{Mat4, Quat, Vec3};

/// A mesh node's contribution to the object's bounds: its own box (None: the node has none, as its slot 0x84 answers)
/// and its world translation.
#[derive(Debug, Clone, Copy)]
pub struct NodeBox {
    pub bounds: Option<(Vec3, Vec3)>,
    pub world_translation: Vec3,
}

/// `ComputeBoundsFromMeshNodes` (0x00549140): the least box holding every node's box moved to the node's place,
/// relative to the object's `place` (+0x100). No node with a box gives (0, 0, 0) both (the out-parameters' `FLDZ`
/// stores, 0x0054922F). Only the place's position is taken off (no rotation). The first node with a box sets both
/// corners (0x0054931B), then every node's moved corners are folded in. Each moved corner is box + translation then
/// minus the place on the x87 stack, rounded to a float once (0x005493A9). The fold keeps the held corner unless the
/// moved one is strictly beyond it: min takes the node's only when the held is greater (`TEST AH, 0x41`, `JZ` at
/// 0x005493DE), max only when the held is less (`TEST AH, 0x5`, `JNP` at 0x0054946E), so an equal or unordered compare
/// keeps the held value.
pub fn bounds_from_mesh_nodes(place: Vec3, nodes: &[NodeBox]) -> (Vec3, Vec3) {
    let moved = |corner: Vec3, at: Vec3| -> [f32; 3] {
        let one = |corner: f32, at: f32, place: f32| ((f64::from(corner) + f64::from(at)) - f64::from(place)) as f32;
        [
            one(corner.x, at.x, place.x),
            one(corner.y, at.y, place.y),
            one(corner.z, at.z, place.z),
        ]
    };
    let mut min = [0.0f32; 3];
    let mut max = [0.0f32; 3];
    let mut first = true;
    for node in nodes {
        let Some((lo, hi)) = node.bounds else { continue };
        let nlo = moved(lo, node.world_translation);
        let nhi = moved(hi, node.world_translation);
        if first {
            first = false;
            min = nlo;
            max = nhi;
        }
        for i in 0..3 {
            if min[i] > nlo[i] {
                min[i] = nlo[i];
            }
            if max[i] < nhi[i] {
                max[i] = nhi[i];
            }
        }
    }
    (Vec3::from_array(min), Vec3::from_array(max))
}

/// The object's flag 0x10000: a world bounding sphere made from its box is held
/// (`GetWorldBoundingSphere`, the `TEST ..., 0x10000` at 0x0054576C). The flag a prop-class mesh gives its
/// object (the light manager's `prop`).
pub const KEEPS_SPHERE: u32 = 0x1_0000;

/// The object's flag 0x40: its placement baked (`Object::BakeStatic` 0x00545E30 sets it with the sphere it holds), so
/// `GetWorldBoundingSphere` gives the held sphere (the `TEST CL, 0x40` at 0x0054556D).
pub const BAKED_STATIC: u32 = 0x40;
/// The object's flag 0x20000: the sphere it holds is made (the `PUSH 0x20000` to `SetFlagBits` at 0x00545785, and
/// `BakeStatic`'s). With [`KEEPS_SPHERE`] the held one is given (the `CMP EDX, 0x30000` at 0x00545582).
pub const SPHERE_HELD: u32 = 0x2_0000;
/// The least squared diagonal of an object's box that makes a sphere: the float 0.0001 as a double (0x00AE7D58), which
/// the squared length, stored as a float, is compared with (`FCOMP` at 0x005455C8): one no longer makes none.
const LEAST_SQUARED_DIAGONAL: f32 = 0.0001;
/// The half of the box's diagonal a radius is, and of its sides the centre is (the double 0.5 at 0x00AE70F8).
const HALF: f64 = 0.5;
/// The quarter of the squared diagonal a tracked object's place is compared with (the double 0.25 at 0x00AE7FE8): the
/// square of the half diagonal.
const QUARTER: f64 = 0.25;
/// The name of the node an object tracks (`Object::s_rootBoneName`, `L"Root"`): `Object::RegisterBoneNode` (0x00546D10)
/// keeps the first bone node so named, the case not compared (`EqualsNoCase`), while the game draws.
pub const ROOT_BONE: &str = "Root";

/// What `GraphicsStructures::Object::GetWorldBoundingSphere` (0x00545540, the `IBaseObject`'s slot 47) reads of an
/// object: its flags (slot 41, `GetFlags` 0x0054F850), its box (`boundsMin`, `boundsMax`), its place, orientation and
/// uniform scale, the world translation of the node it tracks (`trackedNode`, [`ROOT_BONE`]), and the sphere it holds
/// (`boundingSphereCenter`, `boundingSphereRadius`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ObjectBounds {
    pub flags: u32,
    /// The primary blueprint corners, before normalization or expansion by parts.
    pub blueprint: [Vec4; 2],
    pub box_min: Vec3,
    pub box_max: Vec3,
    pub place: Vec3,
    pub orientation: Quat,
    /// `Object::Object` (0x0054F990) makes it 1; only `SetUniformScale` (0x00545330) changes it.
    pub scale: f32,
    /// The tracked node's world translation (its slot 0x74, called at 0x0054560E), none where the object has no such
    /// node.
    pub tracked: Option<Vec3>,
    pub sphere_centre: Vec3,
    pub sphere_radius: f32,
}

impl Default for ObjectBounds {
    /// As `Object::Object` (0x0054F990) leaves it: no flags, a box of zeros, at the origin unturned, a scale of 1, no
    /// node tracked and no sphere held.
    fn default() -> Self {
        Self {
            flags: 0,
            blueprint: [[0.0; 4]; 2],
            box_min: Vec3::ZERO,
            box_max: Vec3::ZERO,
            place: Vec3::ZERO,
            orientation: Quat::IDENTITY,
            scale: 1.0,
            tracked: None,
            sphere_centre: Vec3::ZERO,
            sphere_radius: 0.0,
        }
    }
}

/// A lane of `MINPS`: the held value where it is less than the other, else the other.
fn min_lane(held: f32, other: f32) -> f32 {
    if held < other { held } else { other }
}

/// A lane of `MAXPS`: the held value where it is greater than the other, else the other.
fn max_lane(held: f32, other: f32) -> f32 {
    if held > other { held } else { other }
}

/// A blueprint's corner as the file keeps it (x, y, z, w) put over its w: `Math::Vector4f::NormalizeW` (0x004D4650).
fn corner_over_w(corner: Vec4) -> Vec3 {
    let [x, y, z, _] = normalize_w(corner);
    Vec3::new(x, y, z)
}

impl ObjectBounds {
    /// `ObjectBlueprint::Instantiate` (0x00568590): the object's box is its blueprint's (the model's last `bbox`,
    /// `ModelHierarchyReader::ReadNodeBoundingBox` 0x0058D2F0), each corner over its w; then each part's
    /// `ExpandObjectBounds` (0x00566410), in the parts' order, widens it by the part's blueprint's box: each corner
    /// times 1 over its w (1 where the w is 0: the `FDIVRP` at 0x005664F0, the `FLD1` at 0x005664F4), the minimum by
    /// `MINPS` (0x00566538) and the maximum by `MAXPS`, which keep the object's lane only where it is strictly beyond
    /// the part's, so an equal or unordered compare takes the part's. Everything else is as [`ObjectBounds::default`].
    pub fn instantiate(blueprint: [Vec4; 2], parts: impl IntoIterator<Item = [Vec4; 2]>) -> Self {
        let [box_min, box_max] = blueprint.map(corner_over_w);
        let mut bounds = Self {
            blueprint,
            box_min,
            box_max,
            ..Self::default()
        };
        let times_reciprocal = |[x, y, z, w]: Vec4| {
            let f = if w == 0.0 { 1.0 } else { 1.0 / w };
            [x * f, y * f, z * f]
        };
        for part in parts {
            let [lo, hi] = part.map(times_reciprocal);
            let held = (bounds.box_min.to_array(), bounds.box_max.to_array());
            bounds.box_min = Vec3::from_array(std::array::from_fn(|i| min_lane(held.0[i], lo[i])));
            bounds.box_max = Vec3::from_array(std::array::from_fn(|i| max_lane(held.1[i], hi[i])));
        }
        bounds
    }

    /// `Object::SetUniformScale` (0x00545330) replaces the stored corners from the primary blueprint
    /// on a scale change. It multiplies xyz before normalizing w, and leaves the cached sphere flags alone.
    pub fn set_uniform_scale(&mut self, scale: f32) {
        if self.scale != scale {
            self.scale = scale;
            [self.box_min, self.box_max] = self
                .blueprint
                .map(|[x, y, z, w]| corner_over_w([x * scale, y * scale, z * scale, w]));
        }
    }

    /// `GetWorldBoundingSphere` (0x00545540): the object's sphere in the world, none where its box is too small to make
    /// one.
    ///
    /// An object with [`BAKED_STATIC`], or with both [`KEEPS_SPHERE`] and [`SPHERE_HELD`], gives the sphere it holds
    /// (0x005457D4). Else its box's squared diagonal (y² + x² + z², stored as a float at 0x005455C0) no greater than
    /// `LEAST_SQUARED_DIAGONAL` gives none (an unordered compare goes on: `TEST AH, 0x41` and `JP` at 0x005455D0).
    /// The centre is the box's middle (each side's half added to its least corner, 0x00545660-0x005456A6) through the
    /// matrix of the object's orientation, scale and a translation (`FromQuaternionTranslationScale` 0x004D3E30,
    /// `MultiplyVector4` 0x004D3730, then over its w): the tracked node's world translation where the object has
    /// [`FLAG_0X100`] and tracks a node (0x005455E2-0x0054560E), its place otherwise. The radius is half the diagonal
    /// (0x00545750); for an object so tracked, the distance from its place to the centre where its square is more than
    /// a quarter of the squared diagonal (stored as a float, 0x0054570D; an unordered compare takes the half diagonal).
    /// An object with [`KEEPS_SPHERE`] then holds the sphere made, its centre's w 1, and takes [`SPHERE_HELD`]
    /// (0x0054576C-0x005457C7).
    ///
    /// `Math::FastSqrt` (0x0052CFF0) is the processor's estimate refined; the exact root is taken.
    pub fn world_bounding_sphere(&mut self) -> Option<(Vec3, f32)> {
        let flags = self.flags;
        let keeps = KEEPS_SPHERE | SPHERE_HELD;
        if flags & BAKED_STATIC != 0 || flags & keeps == keeps {
            return Some((self.sphere_centre, self.sphere_radius));
        }
        let side = self.box_max - self.box_min;
        let squared_diagonal = side.y * side.y + side.x * side.x + side.z * side.z;
        if f64::from(squared_diagonal) <= f64::from(LEAST_SQUARED_DIAGONAL) {
            return None;
        }
        let tracked = self.tracked.filter(|_| flags & FLAG_0X100 != 0);
        let matrix = Mat4::from_quaternion_translation_scale(
            self.orientation,
            tracked.unwrap_or(self.place),
            Vec3::new(self.scale, self.scale, self.scale),
        );
        let middle = |least: f32, side: f32| (f64::from(side) * HALF + f64::from(least)) as f32;
        let centre = matrix.transform_point(Vec3::new(
            middle(self.box_min.x, side.x),
            middle(self.box_min.y, side.y),
            middle(self.box_min.z, side.z),
        ));
        let half_diagonal = (f64::from(squared_diagonal.sqrt()) * HALF) as f32;
        let radius = match tracked {
            Some(_) => {
                let squared_distance = self.place.distance_squared(centre);
                let quarter = (f64::from(squared_diagonal) * QUARTER) as f32;
                if squared_distance > quarter {
                    squared_distance.sqrt()
                } else {
                    half_diagonal
                }
            }
            None => half_diagonal,
        };
        if flags & KEEPS_SPHERE != 0 {
            self.sphere_centre = centre;
            self.sphere_radius = radius;
            self.flags |= SPHERE_HELD;
        }
        Some((centre, radius))
    }
}

#[cfg(test)]
mod tests;
