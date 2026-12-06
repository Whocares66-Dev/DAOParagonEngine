//! The rules of the renderer's scene object (`GraphicsStructures::Object`, 0x310 bytes) and its nodes that need no
//! engine, read in the GOG exe (DAOLib dev/SCENE.md for the layout): what a change of the object's flag bits does to
//! its nodes, how its tint is made of a colour and an alpha, and its bounds from its mesh nodes. Paragon's Bevy side
//! draws; these are the rules it follows.
//!
//! - `Object::SetFlagBits` (0x00549640) changes the flag word (+0x3C; SCENE.md's +0x260 of the
//!   interface) and calls `OnFlagsChanged` (0x005489A0) with the old word, always.
//! - `OnFlagsChanged`: when flag 1 or flag 2 differs from before, every renderable node (the vector at +0x64) has its
//!   flag 0x200 cleared when the object has 1 and not 2, set otherwise, and a node whose word changed has Umbra's
//!   properties synced (`IRenderableNode::SyncUmbraProperties` 0x0053AD40); then the object's Umbra proxy visibility is
//!   synced (`SyncUmbraProxyVisibility` 0x00543B40). Else when flag 0x4000 differs, only the proxy is synced.
//! - `Object::SetTintColor` (0x00546920) and `SetTintAlpha` (0x00546970) each build a four-float tint from the one
//!   given and the other half of the object's own, and hand it to `ApplyTintColor` (0x005452C0) for every mesh node.
//! - `Object::ComputeBoundsFromMeshNodes` (0x00549140): the box of the mesh nodes that have bounds, each box moved by
//!   its node's world translation and by minus the object's place; none gives zeros.

use crate::math::vec4::{Vec4, normalize_w};
use crate::math::{Mat4, Quat, Vec3};
/// The object's flag 1: shown (SCENE.md; 0x00543B40's proxy and the node flag read it).
pub const SHOWN: u32 = 0x1;
/// The object's flag 2: the second half of the node-visible test of `OnFlagsChanged` (set, the nodes are hidden).
pub const SUPPRESSED: u32 = 0x2;
/// The object's flag 0x20: seen in the last draw (Umbra's visibility sets it), what `IsVisible` (0x0054F6B0) tests: the
/// `AND AL, 0x20` and `CMP AL, 0x20` at 0x0054F6BE and 0x0054F6C2. The animation task reads it before it poses, and
/// `UpdateAnimationNow` sets it itself (PUSH 0x20 at 0x0054960F).
pub const VISIBLE: u32 = 0x20;
/// The object's flag 0x4000: only its Umbra proxy follows it.
pub const PROXY_ONLY: u32 = 0x4000;
/// How far `ISceneInstance::ObjectLacksFlag0x100` (0x00537F90) shifts the flag word down: the `SHR EAX, 0x8` at
/// 0x00537F9E.
const FLAG_0X100_SHIFT: u32 = 8;
/// The bit of the shifted word it keeps: the `AND AL, 0x1` at 0x00537FA3.
const FLAG_0X100_LOW_BIT: u32 = 1;
/// The object's flag 0x100: the bit `ObjectLacksFlag0x100` (0x00537F90) tests, the word's bit 8 (its shift at
/// 0x00537F9E and mask at 0x00537FA3).
pub const FLAG_0X100: u32 = FLAG_0X100_LOW_BIT << FLAG_0X100_SHIFT;
/// The object's flag 0x2000: its animation is timed by the animation manager's real clock, which goes on while the game
/// is paused (`GetFrameDelta` 0x005502D0: the word shifted down 13 at 0x005502E3 and inverted at 0x005502E6 is the
/// `game` argument of `AnimationManager::GetFrameDelta` 0x00810340). An effect's PauseAnimate row sets it (0x007EA9CA).
pub const PAUSE_ANIMATE: u32 = 0x2000;
/// The object's own animation speed (+0x2E8, a double) as its constructor leaves it: the `FLD1` at 0x0054FD5C. Only
/// `Object::SetAnimationSpeed` (0x0054F830) writes it otherwise, and no function of the exe calls that (the effects
/// holder's slot 0x58 on a creature is `CCCreature::SetMovementSpeedMultiplier` 0x006A3700, which writes the movement
/// controller's speed multiplier).
pub const ANIMATION_SPEED: f64 = 1.0;

/// An object's animation frame delta (`Object::GetFrameDelta` 0x005502D0, which `ModelAnimationTree::UpdateWeights`
/// 0x00814340 inlines at 0x00814348..0x0081437A to step its weight tweens): the animation manager's delta of the frame,
/// its real clock's (+0x80) for an object with [`PAUSE_ANIMATE`] and its game clock's (+0x88) otherwise
/// (`AnimationManager::GetFrameDelta` 0x00810340), times the object's animation speed (the `FMUL` of +0x2E8 at
/// 0x005502F3 and 0x0081436B), stored as a float.
pub fn frame_delta(flags: u32, game: f32, real: f32, speed: f64) -> f32 {
    let delta = if flags & PAUSE_ANIMATE != 0 { real } else { game };
    (f64::from(delta) * speed) as f32
}

/// What `OnFlagsChanged` (0x005489A0) asks of the nodes and the proxy after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlagsChanged {
    /// Set when flag 1 or 2 changed: the nodes are to be hidden (true) or shown (false).
    pub nodes_hidden: Option<bool>,
    /// The Umbra proxy's visibility is to be synced (`SyncUmbraProxyVisibility`).
    pub sync_proxy: bool,
}

/// What a change of the object's flags from `old` to `new` does (`OnFlagsChanged`).
pub fn on_flags_changed(old: u32, new: u32) -> FlagsChanged {
    if (old ^ new) & (SHOWN | SUPPRESSED) != 0 {
        FlagsChanged {
            nodes_hidden: Some(!(new & SHOWN != 0 && new & SUPPRESSED == 0)),
            sync_proxy: true,
        }
    } else {
        FlagsChanged {
            nodes_hidden: None,
            sync_proxy: (old ^ new) & PROXY_ONLY != 0,
        }
    }
}

/// An object's flag word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectFlags(pub u32);

impl ObjectFlags {
    /// `GraphicsStructures::Object::GetFlags` (0x0054F850): the whole flag word, as it stands (the same word
    /// `SetFlagBits` and `ClearFlagBits` change).
    pub const fn get_flags(&self) -> u32 {
        self.0
    }

    /// `SetFlagBits` (0x00549640): the bits on, and what to do (always asked, as the exe calls it whether or not the
    /// word changed; the answer is then empty).
    pub fn set_flag_bits(&mut self, mask: u32) -> FlagsChanged {
        let old = self.0;
        self.0 |= mask;
        on_flags_changed(old, self.0)
    }
}

/// An object's tint, as the colour and alpha `ApplyTintColor` (0x005452C0) is given: each setter keeps the other half.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectTint {
    pub rgb: [f32; 3],
    pub alpha: f32,
}

impl ObjectTint {
    /// `SetTintColor` (0x00546920): the colour from the caller, the alpha the object's. Returns the four floats
    /// applied.
    pub fn set_tint_color(&mut self, rgb: [f32; 3]) -> [f32; 4] {
        self.rgb = rgb;
        self.applied()
    }

    /// `SetTintAlpha` (0x00546970): the alpha from the caller, the colour the object's. Returns the four floats
    /// applied.
    pub fn set_tint_alpha(&mut self, alpha: f32) -> [f32; 4] {
        self.alpha = alpha;
        self.applied()
    }

    /// `AnimBase::SetTintColor` (0x00A5D730), the model's slot 0x24, unforced (every caller pushes 0:
    /// `CCPlaceable::SetGlow` 0x0074BD00, `CCCreature::SetGlow` 0x006A1B80): a colour equal to the one held, in each of
    /// x, y and z exactly (`Vector3::NotEquals` 0x004D4EF0), changes nothing and gives none; another is kept and handed
    /// on to [`Self::set_tint_color`] (slot 0x10c, 0x00546920), the four floats applied returned.
    pub fn anim_base_set_tint_color(&mut self, rgb: [f32; 3]) -> Option<[f32; 4]> {
        (self.rgb != rgb).then(|| self.set_tint_color(rgb))
    }

    fn applied(&self) -> [f32; 4] {
        [self.rgb[0], self.rgb[1], self.rgb[2], self.alpha]
    }
}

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
        let [min, max] = blueprint;
        let mut bounds = Self {
            box_min: corner_over_w(min),
            box_max: corner_over_w(max),
            ..Self::default()
        };
        let times_reciprocal = |[x, y, z, w]: Vec4| {
            let f = if w != 0.0 { 1.0 / w } else { 1.0 };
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

    /// `GetWorldBoundingSphere` (0x00545540): the object's sphere in the world, none where its box is too small to make
    /// one.
    ///
    /// An object with [`BAKED_STATIC`], or with both [`KEEPS_SPHERE`] and [`SPHERE_HELD`], gives the sphere it holds
    /// (0x005457D4). Else its box's squared diagonal (y² + x² + z², stored as a float at 0x005455C0) no greater than
    /// [`LEAST_SQUARED_DIAGONAL`] gives none (an unordered compare goes on: `TEST AH, 0x41` and `JP` at 0x005455D0).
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

/// `GraphicsStructures::Object::SetTextureVariant` (0x005459E0): the object is given the name of its texture variant.
/// `variant` is the name the object holds (the wide string at +0x158 from the `this` the function is given, which
/// `Object::Object` 0x0054F990 makes empty, 0x0054FB9B), `mesh_nodes` the object's node list in order (+0x5C), true
/// for a node whose kind (its slot +0x1C) is a mesh's, 1 (0x00545A48).
///
/// A name equal to the one held changes nothing and tells no node (`FUN_004c0e50`, the strings' exact compare, case
/// included; the `JZ` at 0x005459F9). Else the name is held first (0x00545A02), and the answer is the nodes then told
/// of it, by their index in the list, first to last and each once (the loop 0x00545A20 to 0x00545A84): every mesh node,
/// each to run `ObjectNodeMesh::ApplyTextureVariant` 0x0055AB10 with the new name. Any other node is passed over
/// (the `JNZ` at 0x00545A4B). A name is held even when no node is a mesh's.
///
/// Left to the vector's accessor: its out-of-range default (0x00545A3A, and 0x00545A65 for the second read of the same
/// element), which a loop up to the vector's own size (0x00545A12) never takes. Left as the compiler's: the null test
/// and the move of the node pointer back to its `ObjectNodeMesh` base (0x00545A6C, 0x00545A70), and the loop's signed
/// compares (0x00545A1E, 0x00545A84), which differ from unsigned ones only past 2^31 nodes.
pub fn set_texture_variant(variant: &mut String, name: &str, mesh_nodes: &[bool]) -> Vec<usize> {
    if *variant == name {
        return Vec::new();
    }
    name.clone_into(variant);
    mesh_nodes
        .iter()
        .enumerate()
        .filter_map(|(at, &mesh)| mesh.then_some(at))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_delta_0x005502d0() {
        const SPEED: f64 = ANIMATION_SPEED;
        let nan = f32::NAN;
        for (flags, game, real, speed, delta) in [
            // Without flag 0x2000 the inverted bit is 1 (0x005502E3..0x005502E8), so `AnimationManager::GetFrameDelta`
            // gives the game clock's delta (+0x88, 0x00810347), the real one unread, and none while the game is paused.
            (0, 0.25, 0.5, SPEED, 0.25),
            (0, 0.0, 0.5, SPEED, 0.0),
            // With flag 0x2000 the bit is 0, so the real clock's delta (+0x80, 0x00810350) is given, the game one
            // unread: it goes on while the game is paused.
            (PAUSE_ANIMATE, 0.25, 0.5, SPEED, 0.5),
            (PAUSE_ANIMATE, 0.0, 0.5, SPEED, 0.5),
            // The delta is multiplied by the object's speed (`FMUL` of the double +0x2E8 at 0x005502F3): the
            // constructor's 1 gives the delta itself, a half gives half, 0 stops it, 2 doubles it, whichever clock was
            // picked.
            (0, 0.25, 0.5, 0.5, 0.125),
            (0, 0.25, 0.5, 0.0, 0.0),
            (PAUSE_ANIMATE, 0.25, 0.5, 2.0, 1.0),
            // `AnimationManager::GetFrameDelta` (0x00810340) asked with `game` true, as an object without flag 0x2000
            // asks it, loads the game clock (+0x88, 0x00810347), however the real clock stands.
            (0, 0.125, 0.0, SPEED, 0.125),
            (0, 0.125, 3.0, SPEED, 0.125),
            // Asked with `game` false, as an object with flag 0x2000 asks it, it loads the real clock (+0x80,
            // 0x00810350), however the game clock stands.
            (PAUSE_ANIMATE, 0.0, 0.125, SPEED, 0.125),
            (PAUSE_ANIMATE, 3.0, 0.125, SPEED, 0.125),
            // The clock picked comes back as held: no clamp of a long frame, a paused zero stays zero, and the clock
            // not picked is never read, so not even a NaN in it shows.
            (0, 5.0, 0.1, SPEED, 5.0),
            (PAUSE_ANIMATE, 0.1, 5.0, SPEED, 5.0),
            (0, 0.0, 5.0, SPEED, 0.0),
            (0, 0.25, nan, SPEED, 0.25),
            (PAUSE_ANIMATE, nan, 0.25, SPEED, 0.25),
        ] {
            assert_eq!(
                frame_delta(flags, game, real, speed),
                delta,
                "{flags:#x} {game} {real} {speed}"
            );
        }
    }

    /// `GetFlags` (0x0054F850) gives the whole word, unmasked, bits Paragon does not name included, and reading it
    /// changes nothing.
    #[test]
    fn get_flags_returns_the_whole_word() {
        let f = ObjectFlags(0x8000_4023);
        assert_eq!(f.get_flags(), 0x8000_4023);
        assert_eq!(f.get_flags(), 0x8000_4023);
        assert_eq!(f, ObjectFlags(0x8000_4023));
    }

    /// `SetFlagBits` (0x00549640) ORs the mask into the word (0x00549648, 0x00549650): its bits go on and no bit
    /// already on goes off, whatever the mask lacks.
    #[test]
    fn set_flag_bits_ors_the_mask_into_the_word() {
        let mut f = ObjectFlags(0x8000_0101);
        f.set_flag_bits(0x0000_0110);
        assert_eq!(f.get_flags(), 0x8000_0111);
        f.set_flag_bits(0);
        assert_eq!(f.get_flags(), 0x8000_0111);
    }

    fn changed(nodes_hidden: Option<bool>, sync_proxy: bool) -> FlagsChanged {
        FlagsChanged {
            nodes_hidden,
            sync_proxy,
        }
    }

    #[test]
    fn set_flag_bits_0x00549640() {
        let all = SHOWN | SUPPRESSED | PROXY_ONLY;
        for (word, mask, asked, after) in [
            // `SetFlagBits` jumps to `OnFlagsChanged` (0x00549659) with no test of a change, and gives it the word from
            // before the OR: a mask whose bits are all on already asks it, and the answer is empty.
            (all, all, changed(None, false), all),
            // Setting flag 1 or 2 where it was off gives the nodes a verdict, read from the whole new word (hidden
            // unless it has 1 and lacks 2), and syncs the proxy.
            (0, SHOWN, changed(Some(false), true), SHOWN),
            (SUPPRESSED, SHOWN, changed(Some(true), true), SHOWN | SUPPRESSED),
            (SHOWN, SUPPRESSED, changed(Some(true), true), SHOWN | SUPPRESSED),
            // Setting only flag 0x4000, flags 1 and 2 as they were, syncs the proxy and gives the nodes no verdict.
            (SHOWN, PROXY_ONLY, changed(None, true), SHOWN | PROXY_ONLY),
        ] {
            let mut f = ObjectFlags(word);
            assert_eq!(f.set_flag_bits(mask), asked, "{word:#x} | {mask:#x}");
            assert_eq!(f.get_flags(), after);
        }
    }

    #[test]
    fn on_flags_changed_0x005489a0() {
        for (old, new, asked) in [
            // 0x005489D0..0x005489E9: with 1 and 2 as they were, a change of 0x4000 syncs only the proxy.
            (0, PROXY_ONLY, changed(None, true)),
            (SHOWN | PROXY_ONLY, SHOWN, changed(None, true)),
            // The 0x4000 test is never reached once 1 or 2 changed: the proxy is synced once, with the nodes' verdict,
            // whether or not 0x4000 moved too.
            (0, SHOWN | PROXY_ONLY, changed(Some(false), true)),
            (PROXY_ONLY, SHOWN, changed(Some(false), true)),
            (SHOWN | PROXY_ONLY, SHOWN | SUPPRESSED, changed(Some(true), true)),
        ] {
            assert_eq!(on_flags_changed(old, new), asked, "{old:#x} to {new:#x}");
        }
    }

    fn tint(rgb: [f32; 3], alpha: f32) -> ObjectTint {
        ObjectTint { rgb, alpha }
    }

    /// The two tint setters each keep the object's other half (0x00546920, 0x00546970).
    /// `SetTintColor` (0x00546920): the caller's x, y, z (`CopyXYZ` 0x004D4580) with the held alpha as w (0x00546939),
    /// which the object then keeps; its alpha is unchanged.
    /// `SetTintAlpha` (0x00546970): the held rgb (+0x2BC..+0x2C4 of the interface) with the caller's alpha as w, which
    /// the object then keeps; its colour is unchanged.
    #[test]
    fn tint_color_and_alpha_are_set_apart() {
        let mut t = tint([0.1, 0.2, 0.3], 0.4);
        assert_eq!(t.set_tint_color([0.5, 0.6, 0.7]), [0.5, 0.6, 0.7, 0.4]);
        assert_eq!(t, tint([0.5, 0.6, 0.7], 0.4));
        assert_eq!(t.set_tint_alpha(0.9), [0.5, 0.6, 0.7, 0.9]);
        assert_eq!(t, tint([0.5, 0.6, 0.7], 0.9));
    }

    /// `SetTintColor` (0x00546920) has no sameness test (that is 0x00A5D730's): the colour held is applied again.
    /// `SetTintAlpha` (0x00546970) has no sameness test: the alpha held is applied again.
    #[test]
    fn the_tint_setters_apply_an_unchanged_half_too() {
        let mut t = tint([0.5, 0.6, 0.7], 0.4);
        assert_eq!(t.set_tint_color([0.5, 0.6, 0.7]), [0.5, 0.6, 0.7, 0.4]);
        assert_eq!(t.set_tint_alpha(0.4), [0.5, 0.6, 0.7, 0.4]);
        assert_eq!(t, tint([0.5, 0.6, 0.7], 0.4));
        assert_eq!(t.anim_base_set_tint_color([0.5, 0.6, 0.7]), None);
    }

    /// `ApplyTintColor` (0x005452C0): the four floats each mesh node is handed through slot +0x24 (0x0054530A) are
    /// the ones the object keeps (+0x2C4, 0x0054531A). Every node gets the one value returned.
    /// With no mesh node to hand it to (0x005452E1 jumps straight to 0x00545313), the object still keeps the tint.
    #[test]
    fn apply_tint_color_0x005452c0_every_node_is_handed_the_tint_held() {
        let mut t = tint([0.1, 0.2, 0.3], 0.5);
        let handed = t.set_tint_color([0.6, 0.7, 0.8]);
        assert_eq!(handed, [t.rgb[0], t.rgb[1], t.rgb[2], t.alpha]);
        let handed = t.set_tint_alpha(0.25);
        assert_eq!(handed, [t.rgb[0], t.rgb[1], t.rgb[2], t.alpha]);
        assert_eq!(handed, [0.6, 0.7, 0.8, 0.25]);
        assert_eq!(t, tint([0.6, 0.7, 0.8], 0.25));
    }

    /// `Object::SetTintColor` 0x00546920 and `SetTintAlpha` 0x00546970 build the four floats as given, with no clamp of
    /// their own: a channel of 1 or more reaches `ApplyTintColor` (0x005452C0) unchanged. The 0.98 clamp is done after
    /// that, by each mesh node in the buffer it is handed (`ObjectNodeMesh::SetTintColor` 0x0055A970, core's
    /// `object_node::set_tint_color`), before the object copies the buffer (0x0054531A).
    #[test]
    fn apply_tint_color_0x005452c0_is_handed_the_tint_unclamped() {
        let mut t = tint([0.0; 3], 1.0);
        assert_eq!(t.set_tint_color([1.0, 1.5, 0.0]), [1.0, 1.5, 0.0, 1.0]);
        assert_eq!(t.set_tint_alpha(2.0), [1.0, 1.5, 0.0, 2.0]);
        assert_eq!(t, tint([1.0, 1.5, 0.0], 2.0));
    }

    /// `AnimBase::SetTintColor` (0x00A5D730): the colour held again is not handed on (the `JZ` at 0x00A5D74E to the
    /// return); nothing of the tint changes.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_an_unchanged_colour_is_not_handed_on() {
        let mut t = tint([0.2, 0.3, 0.4], 0.5);
        assert_eq!(t.anim_base_set_tint_color([0.2, 0.3, 0.4]), None);
        assert_eq!(t, tint([0.2, 0.3, 0.4], 0.5));
    }

    /// A colour differing in any one channel is kept (0x00A5D750-0x00A5D75E) and handed on through slot 0x10c.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_a_new_colour_is_kept_and_handed_on() {
        for rgb in [[0.9, 0.3, 0.4], [0.2, 0.9, 0.4], [0.2, 0.3, 0.9]] {
            let mut t = tint([0.2, 0.3, 0.4], 0.5);
            assert_eq!(t.anim_base_set_tint_color(rgb), Some([rgb[0], rgb[1], rgb[2], 0.5]));
            assert_eq!(t.rgb, rgb);
        }
    }

    /// The colour handed on replaces only the rgb: `Object::SetTintColor` (0x00546920) keeps the object's own alpha.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_keeps_the_objects_alpha() {
        let mut t = tint([0.0; 3], 0.75);
        assert_eq!(t.anim_base_set_tint_color([0.5, 0.5, 0.5]), Some([0.5, 0.5, 0.5, 0.75]));
        assert_eq!(t.alpha, 0.75);
    }

    /// Black (`Vector3::Zero`, level 0's colour) given to a lit model is a change, so the glow goes out; given again it
    /// is not handed on.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_black_puts_a_glow_out_once() {
        let mut t = tint([0.0; 3], 1.0);
        let lit = crate::world::interact::PLACEABLE_GLOW_LIT;
        assert_eq!(t.anim_base_set_tint_color(lit), Some([lit[0], lit[1], lit[2], 1.0]));
        assert_eq!(t.anim_base_set_tint_color([0.0; 3]), Some([0.0, 0.0, 0.0, 1.0]));
        assert_eq!(t.anim_base_set_tint_color([0.0; 3]), None);
    }

    /// A wielding model as Paragon's glow draws it: the body and its two weapon slots (+0x230, +0x234), each mesh
    /// given the colour through `anim_base_set_tint_color`. Returns what each was handed.
    fn wield_set_tint_color(
        body: &mut ObjectTint,
        weapons: &mut [Option<ObjectTint>; 2],
        rgb: [f32; 3],
    ) -> (Option<[f32; 4]>, [Option<[f32; 4]>; 2]) {
        let handed = [0, 1].map(|i| weapons[i].as_mut().and_then(|w| w.anim_base_set_tint_color(rgb)));
        (body.anim_base_set_tint_color(rgb), handed)
    }

    /// `AnimBaseWield::SetTintColor` (0x00A67010): the colour held again (`NotEquals` 0x004D4EF0, `JZ` at 0x00A6702E)
    /// goes to neither weapon, and the body (0x00A5D730) skips it too.
    #[test]
    fn anim_base_wield_set_tint_color_0x00a67010_an_unchanged_colour_reaches_nothing() {
        let held = [0.2, 0.3, 0.4];
        let mut body = tint(held, 0.5);
        let mut weapons = [Some(tint(held, 0.25)), Some(tint(held, 0.75))];
        assert_eq!(
            wield_set_tint_color(&mut body, &mut weapons, held),
            (None, [None, None])
        );
        assert_eq!(body, tint(held, 0.5));
        assert_eq!(weapons, [Some(tint(held, 0.25)), Some(tint(held, 0.75))]);
    }

    /// 0x00A67056: a new colour goes to each weapon's `Object::SetTintColor` (0x00546920), each keeping its own alpha.
    #[test]
    fn anim_base_wield_set_tint_color_0x00a67010_a_new_colour_reaches_each_weapon_with_its_alpha() {
        let mut body = tint([0.0; 3], 0.5);
        let mut weapons = [Some(tint([0.0; 3], 0.25)), Some(tint([0.0; 3], 0.75))];
        let rgb = [0.5, 0.25, 0.125];
        let (_, handed) = wield_set_tint_color(&mut body, &mut weapons, rgb);
        assert_eq!(handed, [Some([0.5, 0.25, 0.125, 0.25]), Some([0.5, 0.25, 0.125, 0.75])]);
        assert_eq!(weapons, [Some(tint(rgb, 0.25)), Some(tint(rgb, 0.75))]);
    }

    /// 0x00A67062-0x00A67067: the body is given the same colour after, kept with its own alpha; body and weapons end
    /// with one rgb.
    #[test]
    fn anim_base_wield_set_tint_color_0x00a67010_the_body_takes_the_same_colour() {
        let mut body = tint([0.0; 3], 0.5);
        let mut weapons = [Some(tint([0.0; 3], 1.0)), Some(tint([0.0; 3], 1.0))];
        let rgb = crate::world::interact::PLACEABLE_GLOW_LIT;
        let (b, _) = wield_set_tint_color(&mut body, &mut weapons, rgb);
        assert_eq!(b, Some([rgb[0], rgb[1], rgb[2], 0.5]));
        assert_eq!(body.rgb, rgb);
        assert!(weapons.iter().all(|w| w.is_some_and(|w| w.rgb == rgb)));
    }

    /// 0x00A67044, 0x00A6704B: an empty slot is passed over; the other weapon and the body are still tinted.
    #[test]
    fn anim_base_wield_set_tint_color_0x00a67010_an_empty_slot_is_skipped() {
        let mut body = tint([0.0; 3], 1.0);
        let mut weapons = [None, Some(tint([0.0; 3], 1.0))];
        let grey = Some([0.5, 0.5, 0.5, 1.0]);
        assert_eq!(
            wield_set_tint_color(&mut body, &mut weapons, [0.5; 3]),
            (grey, [None, grey])
        );
        assert_eq!(weapons[0], None);
    }

    /// Black after a glow puts it out on the body and both weapons once; black again reaches nothing.
    #[test]
    fn anim_base_wield_set_tint_color_0x00a67010_black_puts_the_glow_out_once() {
        let lit = crate::world::interact::PLACEABLE_GLOW_LIT;
        let mut body = tint([0.0; 3], 1.0);
        let mut weapons = [Some(tint([0.0; 3], 1.0)), Some(tint([0.0; 3], 1.0))];
        wield_set_tint_color(&mut body, &mut weapons, lit);
        let black = Some([0.0, 0.0, 0.0, 1.0]);
        assert_eq!(
            wield_set_tint_color(&mut body, &mut weapons, [0.0; 3]),
            (black, [black, black])
        );
        assert_eq!(
            wield_set_tint_color(&mut body, &mut weapons, [0.0; 3]),
            (None, [None, None])
        );
    }

    fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }

    fn node(lo: Vec3, hi: Vec3, at: Vec3) -> NodeBox {
        NodeBox {
            bounds: Some((lo, hi)),
            world_translation: at,
        }
    }

    fn boxless(at: Vec3) -> NodeBox {
        NodeBox {
            bounds: None,
            world_translation: at,
        }
    }

    #[test]
    fn bounds_from_mesh_nodes_0x00549140() {
        let zero = Vec3::ZERO;
        let rows: &[(Vec3, &[NodeBox], (Vec3, Vec3))] = &[
            // With no node that has a box, both corners are the out-parameters' initial zeros (0x0054922F).
            (v(5.0, 6.0, 7.0), &[], (zero, zero)),
            (v(5.0, 6.0, 7.0), &[boxless(v(1.0, 2.0, 3.0))], (zero, zero)),
            // Each box is moved by its node's translation and by minus the object's place: (box + translation) - place.
            (
                v(4.0, 5.0, 6.0),
                &[node(v(-1.0, -2.0, -3.0), v(1.0, 2.0, 3.0), v(10.0, 20.0, 30.0))],
                (v(5.0, 13.0, 21.0), v(7.0, 17.0, 27.0)),
            ),
            // The bounds are the per-axis union of the moved boxes: least min, greatest max, each axis on its own.
            (
                v(10.0, 0.0, 0.0),
                &[
                    node(v(-1.0, -1.0, 0.0), v(1.0, 1.0, 2.0), v(10.0, 0.0, 0.0)),
                    node(v(0.0, 0.0, 0.0), v(1.0, 3.0, 1.0), v(10.0, 0.0, 1.0)),
                    node(v(-4.0, 0.0, 0.0), v(0.0, 0.0, 5.0), v(10.0, 0.0, 0.0)),
                ],
                (v(-4.0, -1.0, 0.0), v(1.0, 3.0, 5.0)),
            ),
            // A chunk's box is its stored corners as held (`MeshChunk::GetBounds` 0x0057E640 copies them,
            // 0x0057E66A..0x0057E67F, with no compare and no arithmetic): a lone node at the object's place gives back
            // exactly the two corners it stores, each in its own slot, even where the stored least corner lies beyond
            // the stored most.
            (
                zero,
                &[node(v(-0.125, 0.3, -7.75), v(2.5, 0.7, 11.0), zero)],
                (v(-0.125, 0.3, -7.75), v(2.5, 0.7, 11.0)),
            ),
            // Not sorted, not normalised: the corners come through in the slots the chunk keeps them in.
            (
                zero,
                &[node(v(3.0, -1.0, 4.0), v(1.0, 2.0, -4.0), zero)],
                (v(3.0, -1.0, 4.0), v(1.0, 2.0, -4.0)),
            ),
            // A node with no box (its slot 0x84 answers no, 0x005492A2) adds nothing, wherever it stands.
            (
                zero,
                &[
                    boxless(v(-99.0, -99.0, -99.0)),
                    node(v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0), zero),
                    boxless(v(99.0, 99.0, 99.0)),
                ],
                (v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0)),
            ),
            // The first node with a box sets both corners (0x0054931B): a box wholly away from the place is not
            // stretched to the initial zeros, on either side.
            (
                zero,
                &[node(v(1.0, 2.0, 3.0), v(4.0, 5.0, 6.0), zero)],
                (v(1.0, 2.0, 3.0), v(4.0, 5.0, 6.0)),
            ),
            (
                zero,
                &[node(v(-6.0, -5.0, -4.0), v(-3.0, -2.0, -1.0), zero)],
                (v(-6.0, -5.0, -4.0), v(-3.0, -2.0, -1.0)),
            ),
            // Min and max fold apart, each from its own corner of each box: an inverted box is taken as given, no swap.
            (
                zero,
                &[node(v(3.0, 3.0, 3.0), v(1.0, 1.0, 1.0), zero)],
                (v(3.0, 3.0, 3.0), v(1.0, 1.0, 1.0)),
            ),
            (
                zero,
                &[
                    node(v(3.0, 3.0, 3.0), v(1.0, 1.0, 1.0), zero),
                    node(v(2.0, 2.0, 2.0), zero, zero),
                ],
                (v(2.0, 2.0, 2.0), v(1.0, 1.0, 1.0)),
            ),
        ];
        for (i, &(place, nodes, corners)) in rows.iter().enumerate() {
            assert_eq!(bounds_from_mesh_nodes(place, nodes), corners, "row {i}");
        }
    }

    /// A held corner is replaced only by one strictly beyond it (0x005493DE, 0x0054946E): a tie keeps the held value
    /// (+0 against -0), a later NaN does not replace a number, and a held NaN stays.
    #[test]
    fn bounds_keep_the_held_corner_on_a_tie_or_nan() {
        // A -0 translation keeps each corner's sign through the place's sum (-0 + +0 would be +0, as on the x87).
        let minus = v(-0.0, -0.0, -0.0);
        let zero_then_negative_zero = [node(Vec3::ZERO, minus, minus), node(minus, Vec3::ZERO, minus)];
        let (min, max) = bounds_from_mesh_nodes(Vec3::ZERO, &zero_then_negative_zero);
        assert!(min.to_array().iter().all(|v| v.to_bits() == 0.0f32.to_bits()));
        assert!(max.to_array().iter().all(|v| v.to_bits() == (-0.0f32).to_bits()));

        let nan = v(f32::NAN, f32::NAN, f32::NAN);
        let (one, two) = (v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0));
        let number_then_nan = [node(one, two, Vec3::ZERO), node(nan, nan, Vec3::ZERO)];
        assert_eq!(bounds_from_mesh_nodes(Vec3::ZERO, &number_then_nan), (one, two));

        let nan_then_number = [
            node(nan, nan, Vec3::ZERO),
            node(v(-5.0, -5.0, -5.0), v(5.0, 5.0, 5.0), Vec3::ZERO),
        ];
        let (min, max) = bounds_from_mesh_nodes(Vec3::ZERO, &nan_then_number);
        assert!(min.to_array().iter().chain(max.to_array().iter()).all(|v| v.is_nan()));
    }

    #[test]
    fn set_texture_variant_0x005459e0() {
        // 0x005459F9: a name equal to the one held leaves it as it was and tells no node, mesh or not.
        let mut variant = "Inst_0".to_owned();
        assert!(set_texture_variant(&mut variant, "Inst_0", &[true, false, true]).is_empty());
        assert_eq!(variant, "Inst_0");
        // FUN_004c0e50 at 0x005459F2 compares exactly: a name of another case is a change.
        assert_eq!(set_texture_variant(&mut variant, "inst_0", &[true]), [0]);
        assert_eq!(variant, "inst_0");

        // 0x0054FB9B: a new object's variant is empty, so an empty name tells no node and any other is a change.
        let mut variant = String::new();
        assert!(set_texture_variant(&mut variant, "", &[true, true]).is_empty());
        assert_eq!(variant, "");
        assert_eq!(set_texture_variant(&mut variant, "Inst_0", &[true, true]), [0, 1]);
        assert_eq!(variant, "Inst_0");

        // 0x00545A02: a changed name is held, so the same name again is no change; an empty name after one is a change.
        let mut variant = String::new();
        let steps: &[(&str, &[usize])] = &[("a", &[0]), ("a", &[]), ("b", &[0]), ("", &[0])];
        for &(name, told) in steps {
            assert_eq!(set_texture_variant(&mut variant, name, &[true]), told, "{name:?}");
            assert_eq!(variant, name);
        }

        // 0x00545A4B: only mesh nodes are told; the name is held even with no mesh node (or no node, 0x00545A1E).
        // 0x00545A20 to 0x00545A84: the mesh nodes are told first to last, each once.
        let rows: &[(&[bool], &[usize])] = &[
            (&[false, true, false, true], &[1, 3]),
            (&[false, false], &[]),
            (&[], &[]),
            (&[true; 4], &[0, 1, 2, 3]),
        ];
        for &(meshes, told) in rows {
            let mut variant = String::new();
            assert_eq!(set_texture_variant(&mut variant, "a", meshes), told, "{meshes:?}");
            assert_eq!(variant, "a");
        }
    }
}

#[cfg(test)]
mod bounds_tests {
    use super::*;

    /// A humanoid's box: a metre square about its feet, two high.
    const FIGURE_BOX: [Vec4; 2] = [[-0.5, -0.5, 0.0, 1.0], [0.5, 0.5, 2.0, 1.0]];

    fn close(a: Vec3, b: Vec3) -> bool {
        a.distance(b) < 1e-5
    }

    fn figure_at(place: Vec3) -> ObjectBounds {
        ObjectBounds {
            place,
            ..ObjectBounds::instantiate(FIGURE_BOX, [])
        }
    }

    /// `Instantiate` (0x00568590) and `ExpandObjectBounds` (0x00566410): an object's box shall be its blueprint's, each
    /// corner over its w, widened by each part's blueprint's box, a part's corner of w 0 taken as it is.
    #[test]
    fn instantiate_0x00568590_widens_the_blueprints_box_by_each_parts() {
        let bounds = ObjectBounds::instantiate(
            [[-2.0, -2.0, 0.0, 2.0], [2.0, 2.0, 4.0, 2.0]],
            [
                [[-2.0, 0.0, 0.0, 2.0], [4.0, 4.0, 4.0, 2.0]],
                [[0.0, -3.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]],
            ],
        );
        assert_eq!(bounds.box_min, Vec3::new(-1.0, -3.0, 0.0));
        assert_eq!(bounds.box_max, Vec3::new(2.0, 2.0, 2.0));
        assert_eq!(
            (bounds.flags, bounds.scale, bounds.tracked),
            (0, 1.0, None),
            "the rest as the constructor leaves it"
        );
    }

    /// 0x0054556D-0x005455DD: an object whose box's squared diagonal is no more than 0.0001 shall make no sphere; one a
    /// little longer shall.
    #[test]
    fn world_bounding_sphere_0x00545540_a_box_too_small_makes_none() {
        assert_eq!(ObjectBounds::default().world_bounding_sphere(), None);
        let mut thin = ObjectBounds::instantiate([[0.0; 4], [0.02, 0.0, 0.0, 1.0]], []);
        assert!(thin.world_bounding_sphere().is_some());
    }

    /// 0x00545612-0x005456B5, 0x00545750: an object that tracks no node shall have the middle of its box, turned and
    /// scaled with it, at its place as the centre, and half its box's diagonal as the radius.
    #[test]
    fn world_bounding_sphere_0x00545540_is_the_box_about_the_place() {
        let (centre, radius) = figure_at(Vec3::new(10.0, 0.0, 0.0)).world_bounding_sphere().unwrap();
        assert!(close(centre, Vec3::new(10.0, 0.0, 1.0)), "{centre:?}");
        assert!((radius - 6.0f32.sqrt() * 0.5).abs() < 1e-6, "{radius}");
        let half_turn = std::f32::consts::FRAC_1_SQRT_2;
        let mut turned = ObjectBounds {
            orientation: Quat::from_xyzw(0.0, 0.0, half_turn, half_turn),
            scale: 2.0,
            ..ObjectBounds::instantiate([[0.0, -0.5, 0.0, 1.0], [2.0, 0.5, 2.0, 1.0]], [])
        };
        let (centre, _) = turned.world_bounding_sphere().unwrap();
        assert!(close(centre, Vec3::new(0.0, 2.0, 2.0)), "{centre:?}");
    }

    /// 0x005455E2-0x0054560E, 0x005456C0-0x0054574E: an object with flag 0x100 that tracks a node shall have its box's
    /// middle about that node's world translation, and its radius the distance from its place to that centre where that
    /// is more than half the diagonal, half the diagonal otherwise; without flag 0x100 the node shall not count.
    #[test]
    fn world_bounding_sphere_0x00545540_a_figure_follows_its_root_bone() {
        let half_diagonal = 6.0f32.sqrt() * 0.5;
        let mut lifted = ObjectBounds {
            flags: FLAG_0X100,
            tracked: Some(Vec3::new(0.0, 0.0, 0.5)),
            ..figure_at(Vec3::ZERO)
        };
        let (centre, radius) = lifted.world_bounding_sphere().unwrap();
        assert!(close(centre, Vec3::new(0.0, 0.0, 1.5)), "{centre:?}");
        assert!((radius - 1.5).abs() < 1e-6, "the place 1.5 from the centre: {radius}");
        let mut sunk = ObjectBounds {
            tracked: Some(Vec3::new(0.0, 0.0, -1.0)),
            ..lifted
        };
        let (centre, radius) = sunk.world_bounding_sphere().unwrap();
        assert!(close(centre, Vec3::ZERO), "{centre:?}");
        assert!(
            (radius - half_diagonal).abs() < 1e-6,
            "the place at the centre: {radius}"
        );
        let mut untracked = ObjectBounds { flags: 0, ..lifted };
        let (centre, radius) = untracked.world_bounding_sphere().unwrap();
        assert!(close(centre, Vec3::new(0.0, 0.0, 1.0)), "{centre:?}");
        assert!((radius - half_diagonal).abs() < 1e-6, "{radius}");
    }

    /// 0x00545582, 0x0054576C-0x005457C7: an object with flag 0x10000 shall hold the first sphere it makes and give
    /// that one after, wherever it goes; one without shall make its sphere anew each time.
    #[test]
    fn world_bounding_sphere_0x00545540_flag_0x10000_holds_the_first_sphere() {
        let mut kept = ObjectBounds {
            flags: KEEPS_SPHERE,
            ..figure_at(Vec3::ZERO)
        };
        let first = kept.world_bounding_sphere().unwrap();
        assert_eq!(kept.flags, KEEPS_SPHERE | SPHERE_HELD);
        kept.place = Vec3::new(5.0, 0.0, 0.0);
        assert_eq!(kept.world_bounding_sphere(), Some(first), "the held sphere");
        let mut moving = figure_at(Vec3::ZERO);
        moving.world_bounding_sphere();
        moving.place = Vec3::new(5.0, 0.0, 0.0);
        let (centre, _) = moving.world_bounding_sphere().unwrap();
        assert!(close(centre, Vec3::new(5.0, 0.0, 1.0)), "{centre:?}");
        assert_eq!(moving.flags, 0, "nothing held");
    }

    /// 0x0054556D: an object with flag 0x40 (baked static) shall give the sphere it holds, whatever its box.
    #[test]
    fn world_bounding_sphere_0x00545540_a_baked_object_gives_its_held_sphere() {
        let mut baked = ObjectBounds {
            flags: BAKED_STATIC,
            sphere_centre: Vec3::new(1.0, 2.0, 3.0),
            sphere_radius: 4.0,
            ..figure_at(Vec3::ZERO)
        };
        assert_eq!(baked.world_bounding_sphere(), Some((Vec3::new(1.0, 2.0, 3.0), 4.0)));
    }
}
