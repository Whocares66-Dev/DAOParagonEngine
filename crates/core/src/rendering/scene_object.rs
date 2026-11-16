//! The rules of the renderer's scene object (`GraphicsStructures::Object`, 0x310 bytes) and its nodes that need no engine,
//! read in the GOG exe (DAOLib dev/SCENE.md for the layout): what a change of the object's flag bits does to its nodes,
//! how its tint is made of a colour and an alpha, and its bounds from its mesh nodes. Paragon's Bevy side draws; these are
//! the rules it follows.
//!
//! - `Object::SetFlagBits` (0x00549640) and `ClearFlagBits` (0x00549660) change the flag word (+0x3C; SCENE.md's +0x260 of the
//!   interface) and call `OnFlagsChanged` (0x005489A0) with the old word. Setting calls it always; clearing only when the
//!   word changed.
//! - `OnFlagsChanged`: when flag 1 or flag 2 differs from before, every renderable node (the vector at +0x64) has its flag
//!   0x200 cleared when the object has 1 and not 2, set otherwise, and a node whose word changed has Umbra's properties
//!   synced (`IRenderableNode::SyncUmbraProperties` 0x0053AD40); then the object's Umbra proxy visibility is synced
//!   (`SyncUmbraProxyVisibility` 0x00543B40). Else when flag 0x4000 differs, only the proxy is synced.
//! - `Object::SetTintColor` (0x00546920) and `SetTintAlpha` (0x00546970) each build a four-float tint from the one given and
//!   the other half of the object's own, and hand it to `ApplyTintColor` (0x005452C0) for every mesh node.
//! - `Object::ComputeBoundsFromMeshNodes` (0x00549140): the box of the mesh nodes that have bounds, each box moved by its
//!   node's world translation and by minus the object's place; none gives zeros.
//! - `Object::SetUniformScale` (0x00545330): a scale other than the one held is kept, and the object's box is made again
//!   as its model's box times that scale.
//! - `Object::GetWorldBoundingSphere` (0x00545540): the sphere about its box placed in the world, or the one it holds.

use crate::math::Vec3;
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
/// The object's flag 0x80000: new or swapped, which `TakeNewOrSwappedFlag` tests (0x00542A81) and takes off (0x00542A88,
/// the mask 0xFFF7FFFF).
pub const NEW_OR_SWAPPED: u32 = 0x8_0000;
/// How far `ISceneInstance::ObjectLacksFlag0x100` (0x00537F90) shifts the flag word down: the `SHR EAX, 0x8` at
/// 0x00537F9E.
const FLAG_0X100_SHIFT: u32 = 8;
/// The bit of the shifted word it keeps: the `AND AL, 0x1` at 0x00537FA3.
const FLAG_0X100_LOW_BIT: u32 = 1;
/// The object's flag 0x100: the bit `ObjectLacksFlag0x100` (0x00537F90) tests, the word's bit 8 (its shift at 0x00537F9E
/// and mask at 0x00537FA3).
pub const FLAG_0X100: u32 = FLAG_0X100_LOW_BIT << FLAG_0X100_SHIFT;
/// A renderable node's own flag word's bit 0x200: hidden (the object's flags 1 and 2 decide it).
pub const NODE_HIDDEN: u32 = 0x200;
/// The object's flag 0x2000: its animation is timed by the animation manager's real clock, which goes on while the game is
/// paused (`GetFrameDelta` 0x005502D0: the word shifted down 13 at 0x005502E3 and inverted at 0x005502E6 is the `game`
/// argument of `AnimationManager::GetFrameDelta` 0x00810340). An effect's PauseAnimate row sets it (0x007EA9CA).
pub const PAUSE_ANIMATE: u32 = 0x2000;
/// The object's own animation speed (+0x2E8, a double) as its constructor leaves it: the `FLD1` at 0x0054FD5C. Only
/// `Object::SetAnimationSpeed` (0x0054F830) writes it otherwise, and no function of the exe calls that (a creature's
/// `SetAnimationSpeed`, slot 0x58, is `CCCreature`'s at 0x006A3700, which writes the creature's own +0xA94).
pub const ANIMATION_SPEED: f64 = 1.0;

/// An object's animation frame delta (`Object::GetFrameDelta` 0x005502D0, which `ModelAnimationTree::UpdateWeights` 0x00814340
/// inlines at 0x00814348..0x0081437A to step its weight tweens): the animation manager's delta of the frame, its real clock's
/// (+0x80) for an object with [`PAUSE_ANIMATE`] and its game clock's (+0x88) otherwise (`AnimationManager::GetFrameDelta`
/// 0x00810340), times the object's animation speed (the `FMUL` of +0x2E8 at 0x005502F3 and 0x0081436B), stored as a float.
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

/// A node's flag word with the object's verdict on it: the new word, and whether it changed (a change syncs the node's
/// Umbra properties, 0x0053AD40).
pub fn node_flags_after(node: u32, hidden: bool) -> (u32, bool) {
    let new = if hidden {
        node | NODE_HIDDEN
    } else {
        node & !NODE_HIDDEN
    };
    (new, new != node)
}

/// An object's flag word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectFlags(pub u32);

impl ObjectFlags {
    /// `GraphicsStructures::Object::GetFlags` (0x0054F850): the whole flag word, as it stands (the same word `SetFlagBits`
    /// and `ClearFlagBits` change).
    pub const fn get_flags(&self) -> u32 {
        self.0
    }

    /// `GraphicsStructures::Object::IsVisible` (0x0054F6B0, slot 0x94): whether the flag word (`GetFlags`, slot 0xA4, the call
    /// at 0x0054F6BC) has [`VISIBLE`]; no other bit counts. The animation task poses a figure only when this (or the
    /// new-or-swapped flag) says so: Paragon's figures read Bevy's `ViewVisibility` for it (paragon's creature/pose_gate.rs).
    pub const fn is_visible(&self) -> bool {
        self.get_flags() & VISIBLE == VISIBLE
    }

    /// `Graphics::ISceneInstance::ObjectLacksFlag0x100` (0x00537F90): whether the flag word (`GetFlags`, slot 0xA4 of the
    /// object, the call at 0x00537F9C) lacks [`FLAG_0X100`]; no other bit counts. `PlaceModelObject` (0x0053A510) asks
    /// it of the model it places, with the placement as its second argument; the function loads only its first
    /// (`MOV ECX, [ESP + 0x4]` at 0x00537F90) and pops both (`RET 0x8` at 0x00537FA5), so the answer is the word's alone.
    pub const fn object_lacks_flag_0x100(&self) -> bool {
        (self.get_flags() >> FLAG_0X100_SHIFT) & FLAG_0X100_LOW_BIT == 0
    }

    /// `SetFlagBits` (0x00549640): the bits on, and what to do (always asked, as the exe calls it whether or not the word
    /// changed; the answer is then empty).
    pub fn set_flag_bits(&mut self, mask: u32) -> FlagsChanged {
        let old = self.0;
        self.0 |= mask;
        on_flags_changed(old, self.0)
    }

    /// `ClearFlagBits` (0x00549660): the bits off; nothing is asked when the word did not change.
    pub fn clear_flag_bits(&mut self, mask: u32) -> Option<FlagsChanged> {
        let old = self.0;
        self.0 &= !mask;
        (self.0 != old).then(|| on_flags_changed(old, self.0))
    }

    /// `GraphicsStructures::Object::TakeNewOrSwappedFlag` (0x00542A70): whether the object is flagged new or swapped, the
    /// flag taken off by the asking, so that a second asking says no. The word is read through `GetFlags` (0x0054F850)
    /// and the bit cleared in the word itself (0x00542A88), not through `ClearFlagBits`: `OnFlagsChanged` is not called,
    /// and no other bit changes.
    pub fn take_new_or_swapped_flag(&mut self) -> bool {
        if self.get_flags() & NEW_OR_SWAPPED == 0 {
            return false;
        }
        self.0 &= !NEW_OR_SWAPPED;
        true
    }

    /// `GraphicsStructures::Object::UpdateAnimationNow` (0x00549600, slot +0xC of the object's vtable at 0x00AF85DC): the
    /// object is marked seen ([`VISIBLE`], by `SetFlagBits` through slot +0x9C of the interface at +8, so `OnFlagsChanged`
    /// is asked as for any set), and its animation is then run at once. Returns what the set asks of the nodes and the
    /// proxy: nothing, as the seen bit is none of the three `OnFlagsChanged` reads, whatever the word held.
    ///
    /// The word is all of the function that is state here. After the set the exe takes the object's animation task (slot
    /// +8, `GetAnimationTask` 0x0054F660, the pointer at +0x2A4) and calls the task's slot +8 with 0.0 (FLDZ at
    /// 0x0054961C, CALL at 0x00549629). The task is the `Animation::AnimationTask` the object's constructor makes
    /// (0x008154A0, called by `Object::Object` 0x0054F990), whose function of one stack argument is `Execute`
    /// (0x008154D0, RET 0x4; it takes its time from the animation manager and makes no use of the argument). With the
    /// bit just set `Execute`'s `IsVisible` is true, so the clip lists, the pose and the bounds are made with the
    /// weights and the controllers. Then `InvalidateDependencies` (0x00548E50) marks
    /// the object (+0xED) and clears the byte +0x28 of every entry of its two lists (+0x1F8, +0x264). LEFT: both are the
    /// renderer's, Bevy's animation systems and transform propagation, which run every frame for every figure
    /// (creature/pose_gate.rs holds the pose of one unseen); no caller of this slot is ported, so nothing asks for a run
    /// out of turn.
    pub fn update_animation_now(&mut self) -> FlagsChanged {
        self.set_flag_bits(VISIBLE)
    }

    /// `Animation::AnimationTask::Execute` (0x008154D0): one frame of the object's animation. The delta is the object's
    /// [`frame_delta`] (the clock its flag word picks, 0x008154E5..0x008154FE, times its speed, the `FMUL` at 0x00815500),
    /// the same one delta handed to every phase of the object's slot +0x64 (the exe keeps it a double, the spill at
    /// 0x0081550E; here it is the float [`frame_delta`] gives, as Paragon's clocks are floats). The tree weights and the controllers run
    /// always; the clip lists, the pose and the bounds only when the object [`Self::is_visible`] (slot 0x94) or, when it
    /// is not, [`Self::take_new_or_swapped_flag`] (slot 0x98) says yes, so the new-or-swapped flag is taken only from an
    /// object unseen (the `JNZ` at 0x00815544 passes over the take); the closing phase runs always.
    ///
    /// The phases are the renderer's (Bevy's clip player and transform propagation, creature/pose_gate.rs gating the pose);
    /// this is the rule of which run and on what delta.
    pub fn animation_task_execute(&mut self, game: f32, real: f32, speed: f64) -> AnimationTaskRun {
        let delta = frame_delta(self.get_flags(), game, real, speed);
        let posed = self.is_visible() || self.take_new_or_swapped_flag();
        AnimationTaskRun {
            delta,
            phases: if posed { &POSED_PHASES } else { &UNPOSED_PHASES },
        }
    }
}

/// The phase of the object's slot +0x64 that steps its trees' weight tweens (`UpdateTreeWeights` 0x00547640): the
/// `PUSH 0x100` at 0x00815512.
pub const PHASE_TREE_WEIGHTS: u32 = 0x100;
/// The phase that advances its trees and runs its controllers (`UpdateControllers` 0x00547580): the `PUSH 0x1` at
/// 0x0081552B.
pub const PHASE_CONTROLLERS: u32 = 0x1;
/// The phase that builds its clip lists: the `PUSH 0x10000` at 0x00815563.
pub const PHASE_CLIP_LISTS: u32 = 0x1_0000;
/// The phase that poses its skeleton (`UpdateAnimationControllers` 0x00549E30): the `PUSH 0x10` at 0x0081557C.
pub const PHASE_POSE: u32 = 0x10;
/// The phase that makes its bounds: the `PUSH 0x1000` at 0x00815592.
pub const PHASE_BOUNDS: u32 = 0x1000;
/// The phase that closes the frame: the `PUSH 0x0` at 0x008155AB.
pub const PHASE_CLOSE: u32 = 0;

/// The phases `Execute` (0x008154D0) runs on an object seen or new: all six, in its order.
const POSED_PHASES: [u32; 6] = [
    PHASE_TREE_WEIGHTS,
    PHASE_CONTROLLERS,
    PHASE_CLIP_LISTS,
    PHASE_POSE,
    PHASE_BOUNDS,
    PHASE_CLOSE,
];
/// The phases it runs on one neither (the `JZ` at 0x00815555 to 0x0081559F).
const UNPOSED_PHASES: [u32; 3] = [PHASE_TREE_WEIGHTS, PHASE_CONTROLLERS, PHASE_CLOSE];

/// What one run of `AnimationTask::Execute` (0x008154D0) does: the delta every phase is handed, and the phases of the
/// object's slot +0x64 run, in order.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationTaskRun {
    pub delta: f32,
    pub phases: &'static [u32],
}

/// An object's tint, as the colour and alpha `ApplyTintColor` (0x005452C0) is given: each setter keeps the other half.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectTint {
    pub rgb: [f32; 3],
    pub alpha: f32,
}

impl ObjectTint {
    /// `SetTintColor` (0x00546920): the colour from the caller, the alpha the object's. Returns the four floats applied.
    pub fn set_tint_color(&mut self, rgb: [f32; 3]) -> [f32; 4] {
        self.rgb = rgb;
        self.applied()
    }

    /// `SetTintAlpha` (0x00546970): the alpha from the caller, the colour the object's. Returns the four floats applied.
    pub fn set_tint_alpha(&mut self, alpha: f32) -> [f32; 4] {
        self.alpha = alpha;
        self.applied()
    }

    /// `AnimBase::SetTintColor` (0x00A5D730), the model's slot 0x24, unforced (every caller pushes 0: `CCPlaceable::SetGlow`
    /// 0x0074BD00, `CCCreature::SetGlow` 0x006A1B80): a colour equal to the one held, in each of x, y and z exactly
    /// (`Vector3::NotEquals` 0x004D4EF0), changes nothing and gives none; another is kept and handed on to
    /// [`Self::set_tint_color`] (slot 0x10c, 0x00546920), the four floats applied returned.
    pub fn anim_base_set_tint_color(&mut self, rgb: [f32; 3]) -> Option<[f32; 4]> {
        (self.rgb != rgb).then(|| self.set_tint_color(rgb))
    }

    fn applied(&self) -> [f32; 4] {
        [self.rgb[0], self.rgb[1], self.rgb[2], self.alpha]
    }
}

/// A mesh node's contribution to the object's bounds: its own box (None: the node has none, as its slot 0x84 answers) and its
/// world translation.
#[derive(Debug, Clone, Copy)]
pub struct NodeBox {
    pub bounds: Option<(Vec3, Vec3)>,
    pub world_translation: Vec3,
}

/// `ComputeBoundsFromMeshNodes` (0x00549140): the least box holding every node's box moved to the node's place, relative to
/// the object's `place` (+0x100). No node with a box gives (0, 0, 0) both (the out-parameters' `FLDZ` stores, 0x0054922F).
/// Only the place's position is taken off (no rotation). The first node with a box sets both corners (0x0054931B), then
/// every node's moved corners are folded in. Each moved corner is box + translation then minus the place on the x87
/// stack, rounded to a float once (0x005493A9). The fold keeps the held corner unless the moved one is strictly beyond it:
/// min takes the node's only when the held is greater (`TEST AH, 0x41`, `JZ` at 0x005493DE), max only when the held is less
/// (`TEST AH, 0x5`, `JNP` at 0x0054946E), so an equal or unordered compare keeps the held value.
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

/// The uniform scale an object is made with: `Object::Object` 0x0054F990 stores 1.0 (`FLD1` at 0x0054FA46, the store at
/// 0x0054FA49) in the float `SetUniformScale` 0x00545330 compares and writes (its +0x54).
pub const NEW_OBJECT_SCALE: f32 = 1.0;

/// The factor `SetUniformScale` 0x00545330 gives a box corner's w beside the scale on x, y and z: the `FLD1` at
/// 0x005453BD (0x00545464 for the other corner).
const CORNER_W_FACTOR: f32 = 1.0;

/// `GraphicsStructures::Object::SetUniformScale` (0x00545330): the object is given one scale for its three axes. `held`
/// is the object's scale (+0x54), `model_box` the least and greatest corners of its model's box, four floats each (the
/// model resource's +0xE0 and +0xF0, reached through the object's pointer at +0x38).
///
/// A scale equal to the one held changes nothing and answers None (the compare at 0x00545345, the leave at 0x0054534E);
/// a NaN is equal to nothing, so it is stored like any other. Else the scale is held (0x00545357) and the object's own
/// box is made again from the model's, not from the box it had: each corner times (scale, scale, scale, 1), lane by lane
/// (`MULPS`, 0x005453C8 and 0x0054546F), then over its w (`NormalizeW` 0x004D4650, [`crate::rendering::light::normalize_w`]). The
/// answer is that box, least corner then greatest (the object's +0x138 and +0x148, 0x005454A1 and 0x005453FC). So the
/// box follows the scale given, never the product of the scales given one after another.
///
/// Some is also the exe's word that the object changed: it then sets its two dirty bytes (+0xE4 and +0xE5, 0x0054551D
/// and 0x00545524), and an object that has a scene instance (+0x248, 0x005454AE) detaches it from its node, takes it
/// out of its scene (`ISceneInstance::RemoveObject` 0x005395B0), deletes it and makes it again in the same scene
/// (slot +0xB8 with 1 and the scene, 0x0054551B). Those are left to Bevy in the app: a changed `Transform` is its
/// dirty mark, and its own bounds and visibility stand where the scene instance does.
///
/// Left as the compiler's: the corners' float-by-float copies through the stack before each multiply (0x00545361 to
/// 0x005453A5, 0x00545408 to 0x0054544C), `SafePointer::Get` 0x004621C0 called once for each corner, and the second
/// null test of +0x248 (0x005454DB), which is the pointer's move to its second base and cannot fail after 0x005454AE.
pub fn set_uniform_scale(held: &mut f32, scale: f32, model_box: ([f32; 4], [f32; 4])) -> Option<([f32; 4], [f32; 4])> {
    if scale == *held {
        return None;
    }
    *held = scale;
    let corner = |[x, y, z, w]: crate::rendering::light::Vec4| {
        crate::rendering::light::normalize_w([x * scale, y * scale, z * scale, w * CORNER_W_FACTOR])
    };
    // The greatest corner is made first (0x005453F0), then the least (0x00545497); neither reads the other.
    let greatest = corner(model_box.1);
    let least = corner(model_box.0);
    Some((least, greatest))
}

/// `GraphicsStructures::Object::GetWorldBoundingBoxCorners` (0x00543010, slot 0xB0; the second base's `adjustor{4}`
/// 0x0054F930 jumps to it): the eight corners of the object's cached box placed in the world. `orientation` is the
/// object's turn (+0x11C), `position` its place (+0xFC), `scale` its uniform scale (+0x58, given on all three axes,
/// 0x0054304E-0x00543065), and `least`/`greatest` the box it holds (+0x13C and +0x14C), read as they stand: nothing is
/// computed or brought up to date here.
///
/// The matrix is `FromQuaternionTranslationScale` (0x004D3E30, called at 0x00543069) of the three, and each corner is
/// (x, y, z, 1) through it (`MultiplyVector4` 0x004D3730), all four floats kept: no division by the w. The corners, by
/// the index of the out-parameter each is written to, where X/Y/Z take the greatest and x/y/z the least:
/// 0 (X, Y, Z), 1 (X, y, Z), 2 (x, y, Z), 3 (x, Y, Z), 4 (X, Y, z), 5 (X, y, z), 6 (x, y, z), 7 (x, Y, z).
///
/// Left as the compiler's: the order the exe writes them in (1, 2, 3, 4, 5, 7, 0, 6) and its copy of each corner into the
/// out-parameter before the multiply (each read before any is written: its callers pass eight separate vectors), and the
/// pointer compares that skip a copy onto itself.
pub fn get_world_bounding_box_corners(
    orientation: crate::math::Quat,
    position: Vec3,
    scale: f32,
    least: Vec3,
    greatest: Vec3,
) -> [crate::rendering::light::Vec4; 8] {
    let matrix =
        crate::math::Mat4::from_quaternion_translation_scale(orientation, position, Vec3::new(scale, scale, scale));
    let (lo, hi) = (least, greatest);
    [
        [hi.x, hi.y, hi.z],
        [hi.x, lo.y, hi.z],
        [lo.x, lo.y, hi.z],
        [lo.x, hi.y, hi.z],
        [hi.x, hi.y, lo.z],
        [hi.x, lo.y, lo.z],
        [lo.x, lo.y, lo.z],
        [lo.x, hi.y, lo.z],
    ]
    .map(|[x, y, z]| matrix.multiply_vector4([x, y, z, 1.0]))
}

/// The object's flag 0x40: its world bounding sphere is the one it holds, never one made from its box (the
/// `TEST CL, 0x40` at 0x0054556D in `GetWorldBoundingSphere` 0x00545540).
pub const SPHERE_FROM_HELD: u32 = 0x40;
/// The object's flag 0x10000: a world bounding sphere made from its box is held, and [`SPHERE_HELD`] set
/// (`GetWorldBoundingSphere` 0x00545540, the `TEST ..., 0x10000` at 0x0054576C). The flag a prop-class mesh gives its
/// object (light_choice's `prop`).
pub const KEEPS_SPHERE: u32 = 0x1_0000;
/// The object's flag 0x20000: the sphere it holds was made (the `PUSH 0x20000` at 0x00545785). With [`KEEPS_SPHERE`]
/// the held one is answered from then on (the mask 0x30000 at 0x0054557C).
pub const SPHERE_HELD: u32 = 0x2_0000;
/// A box whose diagonal's square is at most this has no sphere: the double at 0x00AE7D58, compared at 0x005455C8.
pub const LEAST_BOX_DIAGONAL_SQUARED: f64 = 0.0001;

/// The world bounding sphere an object holds: the object's +0x2AC (centre, four floats) and +0x2BC (radius), zeros as
/// `Object::Object` 0x0054F990 makes them (0x0054FD0B to 0x0054FD23).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeldSphere {
    pub centre: crate::rendering::light::Vec4,
    pub radius: f32,
}

/// `GraphicsStructures::Object::GetWorldBoundingSphere` (0x00545540; the second base's `adjustor{4}` 0x0054F960 jumps to
/// it): the object's sphere in the world, its centre and radius, or None for the exe's false. `flags` is the object's
/// flag word (`GetFlags`, slot 0xA4, 0x00545569), `held` its held sphere, `placement` its place (+0xFC), turn (+0x11C)
/// and scale (+0x58), `least`/`greatest` the box it holds (+0x13C and +0x14C), and `tracked` the place its node at +0xE4
/// writes through that node's slot +0x74 (0x0054560E), None where the object has no such node.
///
/// - With [`SPHERE_FROM_HELD`], or both [`KEEPS_SPHERE`] and [`SPHERE_HELD`], the held sphere is answered: its centre
///   over its w (`NormalizeW` 0x004D4650, 0x00545800) and its radius (0x00545811).
/// - Else a box whose diagonal's square (`SUBPS` at 0x0054559C, the squares summed and stored as a float) is at most
///   [`LEAST_BOX_DIAGONAL_SQUARED`] answers None (0x005455D5); a NaN one goes on.
/// - The centre is the box's middle (least plus half the size, 0x00545660 to 0x005456AC) through the matrix of the
///   turn, a pivot and the scale on all three axes (`FromQuaternionTranslationScale` 0x004D3E30, `MultiplyVector4`
///   0x004D3730, `NormalizedW` 0x00452EF0). The pivot is `tracked` where the object has [`FLAG_0X100`] and the node
///   (0x005455F8, 0x00545602), else the place. The box is not rotated about its middle but about the pivot, and as
///   `SetUniformScale` 0x00545330 holds a box already scaled, a scale other than 1 scales its offset twice.
/// - The radius is half the diagonal (`FastSqrt` 0x0052CFF0, the double 0.5 at 0x00AE70F8), not scaled. With the flag
///   and the node it is instead the distance from the place to the centre (`DistanceSquared` 0x0045B080) where that
///   distance's square is above a quarter of the diagonal's (the double at 0x00AE7FE8, the compare at 0x0054571D); an
///   unordered compare keeps half the diagonal.
/// - With [`KEEPS_SPHERE`] the sphere made is held, w 1 (0x00545793 to 0x005457C1), and [`SPHERE_HELD`] set
///   (`SetFlagBits`, slot 0x9C, 0x005457C7), so the next asking answers it whatever the box then is.
///
/// `FastSqrt`'s `RSQRTSS` and Newton step are the processor's estimate; the exact root is taken. The roots are of
/// squares, so its 0 at 0 or less is the exact root's.
pub fn get_world_bounding_sphere(
    flags: &mut ObjectFlags,
    held: &mut HeldSphere,
    placement: &ObjectPlacement,
    least: Vec3,
    greatest: Vec3,
    tracked: Option<Vec3>,
) -> Option<(Vec3, f32)> {
    let word = flags.get_flags();
    if word & SPHERE_FROM_HELD != 0 || word & (KEEPS_SPHERE | SPHERE_HELD) == KEEPS_SPHERE | SPHERE_HELD {
        let [x, y, z, _] = crate::rendering::light::normalize_w(held.centre);
        return Some((Vec3::new(x, y, z), held.radius));
    }
    let diagonal_squared = greatest.distance_squared(least);
    if f64::from(diagonal_squared) <= LEAST_BOX_DIAGONAL_SQUARED {
        return None;
    }
    let [px, py, pz, _] = placement.place;
    let place = Vec3::new(px, py, pz);
    let tracked = tracked.filter(|_| word & FLAG_0X100 != 0);
    let scale = placement.scale;
    let matrix = crate::math::Mat4::from_quaternion_translation_scale(
        placement.orientation,
        tracked.unwrap_or(place),
        Vec3::new(scale, scale, scale),
    );
    let middle = least + (greatest - least) * 0.5;
    let centre = matrix.transform_point(middle);
    let half_diagonal = diagonal_squared.sqrt() * 0.5;
    let radius = match tracked {
        None => half_diagonal,
        Some(_) => {
            let distance_squared = place.distance_squared(centre);
            if ((f64::from(diagonal_squared) * 0.25) as f32) < distance_squared {
                distance_squared.sqrt()
            } else {
                half_diagonal
            }
        }
    };
    if word & KEEPS_SPHERE != 0 {
        *held = HeldSphere {
            centre: [centre.x, centre.y, centre.z, 1.0],
            radius,
        };
        flags.set_flag_bits(SPHERE_HELD);
    }
    Some((centre, radius))
}

/// The three bytes `Object::UpdateTransforms` (0x00548ED0) reads to tell whether the object's node tree is to be made
/// again, by their offsets from the `this` it is given (the object's base at +4, so each is 4 further in the object).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TransformDirty {
    /// +0xE8: the object was placed, turned or scaled since its tree was last made (`SetPlace` 0x005434AA,
    /// `SetOrientation` 0x005435FC, `SetUniformScale` 0x0054551D).
    pub moved: bool,
    /// +0xE9: an update is owed. The same three set it with `moved`, and `InvalidateDependencies` (0x00548E67) sets it
    /// alone after the object's animation has run.
    pub pending: bool,
    /// +0xEA: the tree is made again on every owed update (`SetForceUpdate` 0x00542960). Nothing here clears it.
    pub forced: bool,
}

/// What `Object::UpdateTransforms` (0x00548ED0) reads of the object's placement, by offsets from its `this`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ObjectPlacement {
    /// +0xFC: the place, four floats.
    pub place: crate::rendering::light::Vec4,
    /// +0x10C: the place `SetPlace` 0x00543470 last left (its copy at 0x0054355C).
    pub last_place: crate::rendering::light::Vec4,
    /// +0x11C: the turn.
    pub orientation: crate::math::Quat,
    /// +0x12C: the turn `SetOrientation` 0x005435D0 last left (its copy at 0x00543623).
    pub last_orientation: crate::math::Quat,
    /// +0x58: the uniform scale.
    pub scale: f32,
}

/// What a tree made again by `Object::UpdateTransforms` (0x00548ED0) is made with.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TransformsRebuild {
    /// The place differs from the one last left, so `SetPlace` is run first with the place held (0x00548F9C): the
    /// object's physics object is told of the move and the two are equal again.
    pub set_place: bool,
    /// The turn differs from the one last left, so `SetOrientation` is run with the turn held (0x00548FC2).
    pub set_orientation: bool,
    /// The object's world matrix, which its root node's update is given as its parent's (0x0054901D).
    pub world: crate::math::Mat4,
}

/// `GraphicsStructures::Object::UpdateTransforms` (0x00548ED0, slot 0 of the object's base at +4): the object's node
/// tree is made again where it is owed, and the answer is whether it was: Some, with what it is made with, for the
/// exe's 1 (0x00548F81), None for its 0.
///
/// `flags` is the object's flag word (slot 0xA4 of the base at +8, 0x00548EF2). An object with [`SUPPRESSED`] is not
/// touched at all (0x00548EF4): no byte changes and no dependency is asked. Else, with no update owed
/// ([`TransformDirty::pending`], 0x00548F03), nothing is made. With one owed, every one of `dependencies` is asked in
/// order whether it changed (the list at +0x1F4, each one's slot +0x10, as `ObjectAttachDependency::Update`
/// 0x00568DB0, their answers ORed with none skipped, 0x00548F36 to 0x00548F48); `dependencies` is taken only then, so
/// an iterator that runs each update as it is taken runs them as the exe does. When none changed and the object is
/// neither forced (0x00548F55) nor moved (0x00548F5E), the owed update is taken off (0x00548F67) and nothing is made.
///
/// Else the tree is made. A place that differs from the one last left, both over their w and compared float by float
/// (`NotEqualsHomogeneous` 0x004D4930), is put through `SetPlace`, and a turn that differs in any of its four floats
/// (`NotEquals4` 0x004CB390) through `SetOrientation`; an unordered compare counts as differing. The world matrix is
/// `FromQuaternionTranslationScale` (0x004D3E30, called at 0x00548FE5) of the turn, the place's x, y and z as they
/// stand, and the scale on all three axes. `pending` and `moved` are then cleared (0x0054902F, 0x00549036; `forced`
/// stays), after which the exe updates the root node under that matrix and runs the update of every dependent that
/// has a node (the list at +0x260, its entry's +8 not null, 0x00549052).
///
/// In Paragon the tree is Bevy's: an object's `Transform` holds the three, a change of it is the owed update, and
/// transform propagation makes the nodes' `GlobalTransform`s under it, attached objects included.
///
/// Left to the node's update (`ObjectNode::UpdateWorldTransform` 0x0055E9D0, [`crate::physics::object_node`]): the root node
/// (+0x54, tested at 0x00548FF0) is also handed the matrix's inverse (`InverseScaled` 0x004D3F80, called at
/// 0x0054900A), which only that function reads. Left as the caller's: the out-parameter, given the address of the
/// object's +0x5C when it is not null (0x00549066), whether or not anything was made. Left to the renderer: the
/// object's Umbra test models (+0x2FC, 0x00549072 on) are set to its bounding sphere (slot +0x1C, 0x0054909E) as a
/// matrix of the radius and the centre (`FromScale` 0x004D3AE0, `setObjectToCellMatrix` 0x00A1C72C), for Umbra's
/// occlusion culling, which Bevy's own visibility replaces. Left as the compiler's: the answer's stack byte
/// (0x00548EED), `Core::GetVectorRange` 0x005D2480, which only gives a vector's two ends, the scale copied three
/// times into a vector (0x00548FC4 to 0x00548FE1), the matrix's copy into the call's layout (0x005490FE) and the
/// alignment no-op at 0x0054904E.
pub fn update_transforms(
    flags: u32,
    dirty: &mut TransformDirty,
    dependencies: impl IntoIterator<Item = bool>,
    placement: &ObjectPlacement,
) -> Option<TransformsRebuild> {
    if flags & SUPPRESSED != 0 || !dirty.pending {
        return None;
    }
    let changed = dependencies.into_iter().fold(false, |any, one| any | one);
    if !(changed || dirty.forced || dirty.moved) {
        dirty.pending = false;
        return None;
    }
    let &ObjectPlacement {
        place,
        last_place,
        orientation,
        last_orientation,
        scale,
    } = placement;
    let set_place = crate::rendering::light::normalize_w(last_place) != crate::rendering::light::normalize_w(place);
    let set_orientation = orientation != last_orientation;
    let [x, y, z, _] = place;
    let world = crate::math::Mat4::from_quaternion_translation_scale(
        orientation,
        Vec3::new(x, y, z),
        Vec3::new(scale, scale, scale),
    );
    dirty.pending = false;
    dirty.moved = false;
    Some(TransformsRebuild {
        set_place,
        set_orientation,
        world,
    })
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

/// `GraphicsStructures::Object::RemoveRemoteMaterial` (0x00546490): an effect takes its remote material off the object,
/// if it is the one laid. `laid` is the object's remote material (+0x2F0 from the `this` the function is given, with
/// its "one is laid" byte at +0x2F4; `ApplyRemoteMaterial` 0x00546350 sets both), `effects` the remote material of the
/// effect given (its +0x2F4 once the pointer is moved back 8), None for no effect (null, 0x005464C1, or null once
/// moved, 0x005464CC). Nothing happens with no effect, with nothing laid (0x005464DA) or when the one laid is not the
/// effect's (0x005464E6). Else the object's slot and byte are cleared (0x005465C4, 0x005465CE) and true is returned:
/// every material of the object that has the `mml_tRMPDecal` texture parameter is to lose it (the loop at 0x0054650F:
/// `HasTextureParameter` 0x004FF330, `RemoveTextureParameter` 0x004F4CC0).
///
/// Left to the vector's accessor: its out-of-range default (0x00546529), which a loop up to the vector's own size
/// (0x005464F9) never takes.
pub fn remove_remote_material<M: PartialEq>(laid: &mut Option<M>, effects: Option<&M>) -> bool {
    let Some(effects) = effects else {
        return false;
    };
    if laid.as_ref() != Some(effects) {
        return false;
    }
    *laid = None;
    true
}

/// `GraphicsStructures::Object::ApplyRemoteMaterial` (0x00546350): the object lays `remote` on itself. Each mesh node's
/// material (slot +0x18) that has the `mml_tRMPDecal` texture parameter (`HasTextureParameter` 0x004FF330) is given the
/// remote material's decal (`SetTextureParameter` 0x004F5CE0, its +0x10); `takes_decal` says whether any of the object's
/// materials has it. When one does, the object holds `remote` as the one laid (+0x2F8, its byte +0x2FC set, 0x0054645C),
/// over whatever was laid, and true is returned. With no remote material (null, 0x0054637F; `TakeOverFrom` 0x0054E725
/// hands on the other object's slot, which may be empty) or no material taking the decal, nothing changes.
///
/// Left: the slot and byte are written once, not once per material taking the decal (0x0054645C in the loop writes the
/// same pointer each time); the vector accessor's out-of-range default (0x005463C2), which a loop up to the vector's
/// own size (0x0054646C) never takes; and the decal itself on each material (0x00546446), which the renderer sets
/// from the effect laid.
pub fn apply_remote_material<M>(laid: &mut Option<M>, remote: Option<M>, takes_decal: bool) -> bool {
    match remote {
        Some(remote) if takes_decal => {
            *laid = Some(remote);
            true
        }
        _ => false,
    }
}

/// One dependency on an object's list of those bound to it (the vector at +0x25C from the `this`
/// `Object::OnObjectAttached` 0x00549970 is given), as that function reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dependent<O> {
    /// Its virtual at +0x18 answers 1 (0x005499C9): an `ObjectAttachDependency` (vftable 0x00AF8354) does; a
    /// `NodeAttachDependency` (0x00AF837C) and the base `Dependency` (0x00AF832C) answer 0.
    pub object_attach: bool,
    /// The object it attaches (+0x2C, 0x005499CF).
    pub child: O,
}

/// `GraphicsStructures::ObjectAttachDependency::OnAttached` (0x00568C90): a dependency just made tells its parent of
/// the child attached to it. `parent` is the dependency's object bound to (+0x4), `child` the one it attaches (+0x2C).
/// With both (neither null: 0x00568C95, 0x00568C9C) it answers the parent to tell and the child to tell it of, the
/// call of the parent's slot +0x13C at 0x00568CAD, which for an `Object` is [`on_object_attached`] (0x00549970); with
/// either missing nobody is told.
///
/// Left to Rust's values: the `LEA ECX, [EDX + 0x8]` (0x00568C9E) and `ADD EAX, 0x8` (0x00568CA3), which move both
/// pointers to the objects' second base for the call (0x00549970 moves the child back, 0x00549983), and the vtable
/// dispatch itself (0x00568CA7).
pub fn on_attached<P, O>(parent: Option<P>, child: Option<O>) -> Option<(P, O)> {
    let parent = parent?;
    let child = child?;
    Some((parent, child))
}

/// `GraphicsStructures::Object::OnObjectAttached` (0x00549970): an object is told that `child` was attached to it
/// (`ObjectAttachDependency::OnAttached` 0x00568C90, for a dependency `Object::AttachToObjectNode` 0x0054D860 has just
/// made), and answers the remote material it is to lay on itself, the one `ApplyRemoteMaterial` 0x00546350 is called
/// with at 0x005499ED; None where that call is not made. `remote` is the child's own remote material (its +0x2F4 once
/// the pointer is moved back 8), `dependents` the object's dependents.
///
/// Nothing is laid with no child (null, 0x00549980, or null once moved, 0x00549988), with a child that has no remote
/// material (0x00549996), or when no dependent is an object attach (0x005499CB) whose child is this one (0x005499D2).
/// There is no Priority test: the material is laid over whatever is laid.
///
/// Left to Rust's slice: `Core::GetVectorRange` 0x005D2480 (0x005499AA), which only gives the vector's two ends. The
/// exe's scan goes on past a match (0x005499D9) with nothing but the flag in BL to show for it, so `any` answers the
/// same. The `ADD ECX, -0x8` at 0x005499EA moves `this` between the object's bases for the call.
pub fn on_object_attached<O: PartialEq, M>(
    child: Option<&O>,
    remote: Option<M>,
    dependents: &[Dependent<O>],
) -> Option<M> {
    let child = child?;
    let remote = remote?;
    dependents
        .iter()
        .any(|d| d.object_attach && d.child == *child)
        .then_some(remote)
}

/// The emit type of a burst emitter, the only kind `TriggerEmitterBurst` arms (the emitter's +0x414 compared with 1 at
/// 0x005498A1 and 0x0054992D).
pub const BURST_EMIT_TYPE: u32 = 1;

/// `GraphicsStructures::Object::TriggerEmitterBurst` (0x00549800): which of the object's emitters (the list at +0x98, in
/// order, each given as its emit type and its name) a burst event naming `name` arms (their byte +0x410 set to 1,
/// 0x005498AA, 0x0054994C). Only a burst emitter ([`BURST_EMIT_TYPE`]) is armed. An empty name (the first character 0,
/// 0x00549808) arms every one; another name arms every one whose name (the emitter's slot +0x28) equals it with ASCII case
/// ignored (`EqualsNoCase` 0x004C0AA0), each match and not only the first. An emitter armed before stays armed: the
/// byte is only set.
pub fn trigger_emitter_burst<'a>(
    emitters: impl IntoIterator<Item = (u32, &'a str)>,
    name: &str,
) -> impl Iterator<Item = usize> {
    let name = name.to_owned();
    emitters
        .into_iter()
        .enumerate()
        .filter(move |(_, (emit_type, own))| {
            *emit_type == BURST_EMIT_TYPE && (name.is_empty() || own.eq_ignore_ascii_case(&name))
        })
        .map(|(at, _)| at)
}

/// The name of the owner's node an effect object is attached at (the wide string at 0x00AF83B8, pushed at 0x00543C2C for
/// the lookup and at 0x00543C67 for the attach).
pub const EFFECT_OBJECT_NODE: &str = "GOB";

/// `GraphicsStructures::Object::AttachEffectObject` (0x00543BD0): which of the owner's nodes the effect object is attached
/// at. `names` are the owner's nodes depth first from its root, each node before its children's subtrees in order, as the
/// owner's `FindNodeByName` (slot 0x10, CALL 0x00543C52: 0x005426A0 from the root node at +0x58, then
/// `ObjectNode::FindNodeByName` 0x0055E280) walks them: the first named [`EFFECT_OBJECT_NODE`] in any case (`EqualsNoCase`,
/// 0x0055E29F) is the node, its index answered. The effect's `AttachToObjectNode` (slot 0xF0, CALL 0x00543C92; 0x0054D860)
/// is given it with no offsets (0x00543C7D, 0x00543C7F), so the effect sits on the node itself. None where no node has the
/// name: `AttachToObjectNode` refuses a null node (0x0054D898) and the effect object is left attached to nothing.
///
/// Before the lookup, where both the owner and the effect object hold a crust hook map (+0x274 of each: 0x00543BF8,
/// 0x00543C10), the effect's crust hooks are paired with the owner's (`CrustHookMap::AttachObject` 0x00562FE0, CALL
/// 0x00543C27), which Paragon does as it spawns the effect's nodes; the pairing does not decide the attach.
///
/// Left: `SetForceUpdate` (0x00542960, CALL 0x00543C1C) writes the effect's byte +0xEE, and Paragon simulates every
/// playing effect each frame with no culling of its update to switch off. The null test on the effect (0x00543C05) only
/// adjusts the pointer: the effect is dereferenced unconditionally at 0x00543C75 and its one caller (`AttachToOwnerModel`
/// 0x0079D690) passes a model it has tested. The answer is the constant true (0x00543CA5) whatever the attach did, and
/// Paragon's caller does not branch on it. The two temporary strings, the SEH frame and the cookie are plumbing.
pub fn attach_effect_object<'a>(names: impl IntoIterator<Item = &'a str>) -> Option<usize> {
    names
        .into_iter()
        .position(|name| name.eq_ignore_ascii_case(EFFECT_OBJECT_NODE))
}

/// How [`attach_to_owner_model`] attaches an effect to the model it chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerAttach<M> {
    /// At the model's GOB node (its slot 0xDC, [`attach_effect_object`]), the effect marked crust-attached (+0x440 = 1).
    Crust(M),
    /// A child of the model (its slot 0xD4) at the model's transform (its slot 0x34 into the effect's slot 0x18).
    Child(M),
}

impl<M> OwnerAttach<M> {
    /// The effect's +0x440, which `DuplicateAttachedEffects` (0x0079EF50) copies by.
    pub fn crust_attached(&self) -> bool {
        matches!(self, Self::Crust(_))
    }
}

/// `VfxManager::AttachToOwnerModel` (0x0079D690): how an effect is attached to its owner's model, or none where it is not
/// and its placement fails (`FinishPlacement` 0x0079D9F0 removes it, 0x0079DA6E).
///
/// `owner` is the owner's own model (slot 0x10C, CALL 0x0079D6BD) where the owner is a game object the client finds
/// (`GetObjectById`, tested at 0x0079D6AD), none where it is not. `given` (the crust target's model) replaces it
/// (0x0079D6C4); with neither there is no model (0x0079D6CC). `has_object` is whether the effect has its graphics object
/// (0x0079D6E8). A crust row (the vfx cache entry's +0xE, 0x0079D6FB) whose effect object holds a crust map (its slot
/// 0x80, 0x0079D70C) is attached at the model's GOB; any other at the model itself.
///
/// Left: the crust attach's answer is `AttachEffectObject`'s, the constant true (0x00543CA5).
pub fn attach_to_owner_model<M>(
    owner: Option<Option<M>>,
    given: Option<M>,
    has_object: bool,
    crust_row: bool,
    crust_map: bool,
) -> Option<OwnerAttach<M>> {
    let own = owner?;
    let model = given.or(own)?;
    if !has_object {
        return None;
    }
    Some(if crust_row && crust_map {
        OwnerAttach::Crust(model)
    } else {
        OwnerAttach::Child(model)
    })
}

/// `VfxManager::AddEffectToScene` (0x0079D410): the scene a visual effect is added to, or none, where the effect is not
/// added and its placement fails (`VfxManager::FinishPlacement` 0x0079D9F0 then removes it, 0x0079DA2F).
///
/// `current` is the scene shown (the graphics' slot +0x24, CALL 0x0079D41D), the choice where nothing below replaces it.
/// `crust_target` is given where the effect has a crust target (0x0079D42B): the scene that target is in (its slot
/// +0xA4, CALL 0x0079D438), taken whole, so a target in no scene leaves the effect in none and its owner is not asked.
/// `owner` is given where the effect has no crust target and its owner (+0x450) is a game object drawn by a model
/// (`CClientExoApp::GetGameObjectById` 0x005D5840 at 0x0079D451): the scene that model is in, taken whole as well: a
/// creature's from its animated model (`AnimBase::GetSceneInstance` 0x00A5CBA0, CALL 0x0079D482), any other object's
/// from its model's +0x62C (0x0079D49D). An effect with no owner (-1, 0x0079D447), with one that is no game object (an
/// area: 0x0079D45A) or with one that has no model (0x0079D47E, 0x0079D492) keeps the current scene.
///
/// Left: the scene's own add (the effect's slot +0x104, CALL 0x0079D4B3) is the caller's, which spawns the effect in
/// the scene answered. The owner's slots +0x18 and +0x8 are each called twice (0x0079D463 and 0x0079D470, 0x0079D48E
/// and 0x0079D49B): the same getter answering the same object. The -8 on the crust target (0x0079D42D) is its
/// interface's offset in its object.
pub fn add_effect_to_scene<S>(
    current: Option<S>,
    crust_target: Option<Option<S>>,
    owner: Option<Option<S>>,
) -> Option<S> {
    match (crust_target, owner) {
        (Some(scene), _) | (None, Some(scene)) => scene,
        (None, None) => current,
    }
}

/// `GraphicsStructures::CrustHookMap::HasSameNodeCounts` (0x00562E50): whether `CrustHookMap::AttachObject` (0x00562FE0,
/// CALL 0x00563025) may pair this map's crust nodes with the other's. `own` is the hook id of each crust node this map
/// holds and `other` of each the other map holds, one entry per node, as `CrustHookMap::AddNode` (0x00563450) files a
/// node in the vector of its id. Every id of `own` is walked (0x00562E6F-0x00562FB9); one the other map does not hold
/// is not compared (0x00562F52-0x00562F58), and one both hold must have as many nodes in each (0x00562F80), the first
/// that does not answering false (0x00562FCB). A map with no id answers true (0x00562E69). The other map's ids this one
/// does not hold are never looked at.
///
/// Left: the `_invalid_parameter_noinfo` calls (0x008E11F2) are the checked iterators' traps, and finding each key again
/// in its own map (CALL 0x00562EC8) is how the walk reads its value. A vector held with no storage counts as none
/// (0x00562F61, 0x00562F74), which a list of nodes cannot hold: `AddNode` makes an id's vector only to push a node.
pub fn has_same_node_counts<T: PartialEq>(own: &[T], other: &[T]) -> bool {
    own.iter().all(|id| {
        let theirs = other.iter().filter(|o| *o == id).count();
        theirs == 0 || theirs == own.iter().filter(|o| *o == id).count()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Quat;

    /// Fixture: a box's least corner.
    const LEAST: Vec3 = Vec3::new(-1.0, -2.0, -3.0);
    /// Fixture: a box's greatest corner.
    const GREATEST: Vec3 = Vec3::new(4.0, 5.0, 6.0);

    /// Fixture: an object at `place` with the turn and scale given; the last place and turn are its own.
    fn placed(place: Vec3, orientation: Quat, scale: f32) -> ObjectPlacement {
        let place = [place.x, place.y, place.z, 1.0];
        ObjectPlacement {
            place,
            last_place: place,
            orientation,
            last_orientation: orientation,
            scale,
        }
    }

    /// Fixture: a box two long on x from the origin: its middle (1, 0, 0), half its diagonal 1.
    const BAR: (Vec3, Vec3) = (Vec3::new(0.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0));

    /// Fixture: the sphere of an object with the flags given, a fresh held sphere, and none tracked.
    fn sphere_of(word: u32, at: &ObjectPlacement, (least, greatest): (Vec3, Vec3)) -> Option<(Vec3, f32)> {
        let mut flags = ObjectFlags(word);
        let mut held = HeldSphere::default();
        get_world_bounding_sphere(&mut flags, &mut held, at, least, greatest, None)
    }

    /// 0x0054556D, 0x00545800, 0x00545811: with flag 0x40 the held sphere is answered, its centre over its w (a w of 0
    /// leaves it), whatever the box: even one too small for a sphere of its own.
    #[test]
    fn get_world_bounding_sphere_0x00545540_answers_the_held_sphere_under_flag_0x40() {
        let at = placed(Vec3::new(100.0, 0.0, 0.0), Quat::IDENTITY, 1.0);
        for (centre, want) in [
            ([2.0, 4.0, 6.0, 2.0], Vec3::new(1.0, 2.0, 3.0)),
            ([2.0, 4.0, 6.0, 0.0], Vec3::new(2.0, 4.0, 6.0)),
        ] {
            let mut flags = ObjectFlags(SPHERE_FROM_HELD);
            let mut held = HeldSphere { centre, radius: 7.0 };
            let got = get_world_bounding_sphere(&mut flags, &mut held, &at, Vec3::ZERO, Vec3::ZERO, None);
            assert_eq!(got, Some((want, 7.0)));
            assert_eq!(flags, ObjectFlags(SPHERE_FROM_HELD), "nothing is set");
        }
    }

    /// 0x0054557C: the held sphere is answered with both 0x10000 and 0x20000; either alone makes it from the box.
    #[test]
    fn get_world_bounding_sphere_0x00545540_answers_the_held_sphere_only_with_both_flags() {
        let at = placed(Vec3::ZERO, Quat::IDENTITY, 1.0);
        let stored = HeldSphere {
            centre: [5.0, 5.0, 5.0, 1.0],
            radius: 9.0,
        };
        let ask = |word| {
            let mut flags = ObjectFlags(word);
            let mut held = stored;
            get_world_bounding_sphere(&mut flags, &mut held, &at, BAR.0, BAR.1, None)
        };
        assert_eq!(ask(KEEPS_SPHERE | SPHERE_HELD), Some((Vec3::new(5.0, 5.0, 5.0), 9.0)));
        assert_eq!(ask(KEEPS_SPHERE), Some((Vec3::new(1.0, 0.0, 0.0), 1.0)));
        assert_eq!(ask(SPHERE_HELD), Some((Vec3::new(1.0, 0.0, 0.0), 1.0)));
    }

    /// 0x005455C8: a box whose diagonal's square is at most 0.0001 (0x00AE7D58) has no sphere; one just over has.
    #[test]
    fn get_world_bounding_sphere_0x00545540_has_no_sphere_for_a_box_of_diagonal_at_most_the_least() {
        let at = placed(Vec3::ZERO, Quat::IDENTITY, 1.0);
        assert_eq!(sphere_of(0, &at, (Vec3::ZERO, Vec3::ZERO)), None);
        // The float 0.01 is a little under a hundredth, so its square is under the least whichever way it rounds.
        let side = 0.01f32;
        assert!(f64::from(side * side) <= LEAST_BOX_DIAGONAL_SQUARED);
        assert_eq!(sphere_of(0, &at, (Vec3::ZERO, Vec3::new(side, 0.0, 0.0))), None);
        let over = 0.0101f32;
        assert!(f64::from(over * over) > LEAST_BOX_DIAGONAL_SQUARED);
        let (centre, radius) = sphere_of(0, &at, (Vec3::ZERO, Vec3::new(over, 0.0, 0.0))).expect("a sphere just over");
        assert_eq!(centre, Vec3::new(over * 0.5, 0.0, 0.0));
        assert!((radius - over * 0.5).abs() < 1e-6, "half the diagonal: {radius}");
    }

    /// 0x004D3E30, 0x004D3730, 0x00452EF0: the box's middle is turned about the place, not about itself, then moved by
    /// it. A half turn about z puts the middle (1, 0, 0) at (-1, 0, 0) from the place.
    #[test]
    fn get_world_bounding_sphere_0x00545540_turns_the_middle_about_the_place() {
        let at = placed(Vec3::new(10.0, 0.0, 0.0), Quat::from_xyzw(0.0, 0.0, 1.0, 0.0), 1.0);
        assert_eq!(sphere_of(0, &at, BAR), Some((Vec3::new(9.0, 0.0, 0.0), 1.0)));
    }

    /// 0x00545630, 0x00545750: the scale moves the middle out from the place (three times as far), but the radius is
    /// half the box's diagonal unscaled.
    #[test]
    fn get_world_bounding_sphere_0x00545540_scales_the_centre_but_not_the_radius() {
        let at = placed(Vec3::ZERO, Quat::IDENTITY, 3.0);
        assert_eq!(sphere_of(0, &at, BAR), Some((Vec3::new(3.0, 0.0, 0.0), 1.0)));
    }

    /// 0x005455F8, 0x0054560E: with flag 0x100 and a tracked node the box is placed about the node's place; the radius
    /// reaches from the object's place to the centre when that is farther than half the diagonal.
    #[test]
    fn get_world_bounding_sphere_0x00545540_places_the_box_at_the_tracked_node() {
        let at = placed(Vec3::ZERO, Quat::IDENTITY, 1.0);
        let mut flags = ObjectFlags(FLAG_0X100);
        let mut held = HeldSphere::default();
        let got = get_world_bounding_sphere(
            &mut flags,
            &mut held,
            &at,
            BAR.0,
            BAR.1,
            Some(Vec3::new(0.0, 10.0, 0.0)),
        );
        assert_eq!(got, Some((Vec3::new(1.0, 10.0, 0.0), 101.0f32.sqrt())));
    }

    /// 0x0054571D (the 0.25 at 0x00AE7FE8): the distance from the place is the radius only when its square is above a
    /// quarter of the diagonal's; at it or below, half the diagonal. The box (0..4 on x) has a diagonal squared of 16.
    #[test]
    fn get_world_bounding_sphere_0x00545540_takes_the_distance_only_past_half_the_diagonal() {
        let at = placed(Vec3::ZERO, Quat::IDENTITY, 1.0);
        let wide = (Vec3::ZERO, Vec3::new(4.0, 0.0, 0.0));
        let radius = |node: f32| {
            let mut flags = ObjectFlags(FLAG_0X100);
            let mut held = HeldSphere::default();
            get_world_bounding_sphere(
                &mut flags,
                &mut held,
                &at,
                wide.0,
                wide.1,
                Some(Vec3::new(node, 0.0, 0.0)),
            )
            .expect("a sphere")
            .1
        };
        // Centres at -1, -2 and -2.5 from the place.
        assert_eq!(radius(-3.0), 2.0, "below: half the diagonal");
        assert_eq!(radius(-4.0), 2.0, "equal: half the diagonal");
        assert_eq!(radius(-4.5), 2.5, "above: the distance");
    }

    /// 0x005455F8, 0x00545602, 0x005456C0: the flag without a node, or a node without the flag, is the plain sphere.
    #[test]
    fn get_world_bounding_sphere_0x00545540_needs_both_the_flag_and_the_node() {
        let at = placed(Vec3::new(0.0, 5.0, 0.0), Quat::IDENTITY, 1.0);
        let plain = Some((Vec3::new(1.0, 5.0, 0.0), 1.0));
        for (word, node) in [(FLAG_0X100, None), (0, Some(Vec3::new(0.0, 50.0, 0.0)))] {
            let mut flags = ObjectFlags(word);
            let mut held = HeldSphere::default();
            assert_eq!(
                get_world_bounding_sphere(&mut flags, &mut held, &at, BAR.0, BAR.1, node),
                plain
            );
        }
    }

    /// 0x00545793 to 0x005457C7: with flag 0x10000 the sphere made is held, w 1, and 0x20000 set; the next asking
    /// answers it though the box and place have changed.
    #[test]
    fn get_world_bounding_sphere_0x00545540_holds_the_sphere_it_makes_under_flag_0x10000() {
        let mut flags = ObjectFlags(KEEPS_SPHERE);
        let mut held = HeldSphere::default();
        let first = placed(Vec3::new(0.0, 0.0, 3.0), Quat::IDENTITY, 1.0);
        let made = get_world_bounding_sphere(&mut flags, &mut held, &first, BAR.0, BAR.1, None);
        assert_eq!(made, Some((Vec3::new(1.0, 0.0, 3.0), 1.0)));
        assert_eq!(
            held,
            HeldSphere {
                centre: [1.0, 0.0, 3.0, 1.0],
                radius: 1.0
            }
        );
        assert_eq!(flags, ObjectFlags(KEEPS_SPHERE | SPHERE_HELD));
        let moved = placed(Vec3::new(50.0, 0.0, 0.0), Quat::IDENTITY, 1.0);
        let again = get_world_bounding_sphere(&mut flags, &mut held, &moved, LEAST, GREATEST, None);
        assert_eq!(again, made);
    }

    /// 0x0054576C: without flag 0x10000 nothing is held nor flagged, and each asking follows the box as it is.
    #[test]
    fn get_world_bounding_sphere_0x00545540_holds_nothing_without_flag_0x10000() {
        let mut flags = ObjectFlags(0);
        let mut held = HeldSphere::default();
        let at = placed(Vec3::ZERO, Quat::IDENTITY, 1.0);
        let first = get_world_bounding_sphere(&mut flags, &mut held, &at, BAR.0, BAR.1, None);
        assert_eq!(first, Some((Vec3::new(1.0, 0.0, 0.0), 1.0)));
        assert_eq!((flags, held), (ObjectFlags(0), HeldSphere::default()));
        let wide = Vec3::new(4.0, 0.0, 0.0);
        let second = get_world_bounding_sphere(&mut flags, &mut held, &at, Vec3::ZERO, wide, None);
        assert_eq!(second, Some((Vec3::new(2.0, 0.0, 0.0), 2.0)));
    }

    /// 0x00543010: by out-parameter, X/Y/Z the greatest and x/y/z the least: 0 (X,Y,Z), 1 (X,y,Z), 2 (x,y,Z), 3 (x,Y,Z),
    /// 4 (X,Y,z), 5 (X,y,z), 6 (x,y,z), 7 (x,Y,z); unplaced, each is the box's own point with w 1.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_gives_the_corners_in_its_order() {
        let c = get_world_bounding_box_corners(Quat::IDENTITY, Vec3::ZERO, 1.0, LEAST, GREATEST);
        assert_eq!(
            c,
            [
                [4.0, 5.0, 6.0, 1.0],
                [4.0, -2.0, 6.0, 1.0],
                [-1.0, -2.0, 6.0, 1.0],
                [-1.0, 5.0, 6.0, 1.0],
                [4.0, 5.0, -3.0, 1.0],
                [4.0, -2.0, -3.0, 1.0],
                [-1.0, -2.0, -3.0, 1.0],
                [-1.0, 5.0, -3.0, 1.0],
            ]
        );
    }

    /// 0x00543010: the place (+0xFC) is the matrix's translation, and moves every corner by itself.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_moves_each_corner_by_the_place() {
        let c = get_world_bounding_box_corners(Quat::IDENTITY, Vec3::new(10.0, 20.0, 30.0), 1.0, LEAST, GREATEST);
        assert_eq!(c[0], [14.0, 25.0, 36.0, 1.0]);
        assert_eq!(c[6], [9.0, 18.0, 27.0, 1.0]);
        assert_eq!(c[1], [14.0, 18.0, 36.0, 1.0]);
    }

    /// 0x0054304E-0x00543065: the one scale (+0x58) on all three axes, applied before the place is added.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_scales_all_three_axes_by_the_one_scale() {
        let c = get_world_bounding_box_corners(Quat::IDENTITY, Vec3::new(1.0, 1.0, 1.0), 2.0, LEAST, GREATEST);
        assert_eq!(c[0], [9.0, 11.0, 13.0, 1.0]);
        assert_eq!(c[6], [-1.0, -3.0, -5.0, 1.0]);
    }

    /// 0x00543048: the turn rotates the scaled corner before the place: a quarter turn about z sends the box's +x onto +y.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_turns_the_scaled_corner_then_places_it() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let c = get_world_bounding_box_corners(
            quarter,
            Vec3::new(10.0, 0.0, 0.0),
            2.0,
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
        );
        // Corner 0 (X, Y, Z) = (1, 0, 0): scaled to (2, 0, 0), turned to (0, 2, 0), placed at (10, 2, 0).
        let want = [10.0, 2.0, 0.0, 1.0];
        for (got, want) in c[0].iter().zip(want) {
            assert!((got - want).abs() < 1e-5, "{:?}", c[0]);
        }
        // Corner 6, the least, is the origin: only the place.
        for (got, want) in c[6].iter().zip([10.0, 0.0, 0.0, 1.0]) {
            assert!((got - want).abs() < 1e-5, "{:?}", c[6]);
        }
    }

    /// 0x004D3730 of (x, y, z, 1): all four floats kept, no division by w; the matrix of 0x004D3E30 has the last row
    /// (0, 0, 0, 1), so w is 1 for any turn, place and scale.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_keeps_w_undivided() {
        let c = get_world_bounding_box_corners(
            Quat::from_xyzw(0.0, 0.0, 1.0, 0.0),
            Vec3::new(3.0, 3.0, 3.0),
            5.0,
            LEAST,
            GREATEST,
        );
        assert!(c.iter().all(|corner| corner[3] == 1.0));
        // A half turn about z, exact: (4, 5, 6) * 5 is (-20, -25, 30), placed (-17, -22, 33).
        assert_eq!(c[0], [-17.0, -22.0, 33.0, 1.0]);
    }

    /// 0x004D3E30, called at 0x00543069, does not normalise the turn: a quaternion of length 2 scales the corners by 4.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_takes_the_turn_as_given() {
        let c = get_world_bounding_box_corners(Quat::from_xyzw(0.0, 0.0, 0.0, 2.0), Vec3::ZERO, 1.0, LEAST, GREATEST);
        assert_eq!(c[0], [16.0, 20.0, 24.0, 1.0]);
    }

    /// 0x00543010 reads the cached box as it stands: the constructor's flat box (least equal to greatest) gives eight
    /// equal corners.
    #[test]
    fn get_world_bounding_box_corners_0x00543010_of_a_flat_box_are_all_one_point() {
        let at = Vec3::new(1.0, 2.0, 3.0);
        let c = get_world_bounding_box_corners(Quat::IDENTITY, Vec3::new(7.0, 8.0, 9.0), 2.0, at, at);
        assert!(c.iter().all(|corner| *corner == [9.0, 12.0, 15.0, 1.0]), "{c:?}");
    }

    /// `GetFrameDelta` 0x005502D0 (inlined by `UpdateWeights` 0x00814340): the game clock's delta, 0 while the game is
    /// paused, unless the object's flag 0x2000 takes the real clock's, which goes on; whatever else the word holds; times the
    /// object's speed.
    #[test]
    fn frame_delta_0x005502d0_is_the_clock_flag_0x2000_picks_times_the_speed() {
        /// Fixture: a frame of the real clock.
        const REAL: f32 = 0.02;
        /// Fixture: the game clock's frame, slowed.
        const GAME: f32 = 0.016;
        assert_eq!(
            frame_delta(0, 0.0, REAL, ANIMATION_SPEED),
            0.0,
            "paused, the game clock stands"
        );
        assert_eq!(
            frame_delta(PAUSE_ANIMATE, 0.0, REAL, ANIMATION_SPEED),
            REAL,
            "the real clock goes on"
        );
        assert_eq!(
            frame_delta(SHOWN | VISIBLE | PROXY_ONLY, GAME, REAL, ANIMATION_SPEED),
            GAME
        );
        assert_eq!(frame_delta(0, GAME, REAL, 0.5), GAME / 2.0);
        assert_eq!(frame_delta(PAUSE_ANIMATE, GAME, REAL, 0.0), 0.0);
    }

    /// Without flag 0x2000 the inverted bit is 1 (0x005502E3..0x005502E8), so `AnimationManager::GetFrameDelta` gives the
    /// game clock's delta (+0x88, 0x00810347), the real one unread, and none while the game is paused.
    #[test]
    fn frame_delta_without_pause_animate_is_the_game_clocks() {
        assert_eq!(frame_delta(0, 0.25, 0.5, ANIMATION_SPEED), 0.25);
        assert_eq!(frame_delta(0, 0.0, 0.5, ANIMATION_SPEED), 0.0);
    }

    /// With flag 0x2000 the bit is 0, so the real clock's delta (+0x80, 0x00810350) is given, the game one unread: it goes
    /// on while the game is paused.
    #[test]
    fn frame_delta_with_pause_animate_is_the_real_clocks() {
        assert_eq!(frame_delta(PAUSE_ANIMATE, 0.25, 0.5, ANIMATION_SPEED), 0.5);
        assert_eq!(frame_delta(PAUSE_ANIMATE, 0.0, 0.5, ANIMATION_SPEED), 0.5);
    }

    /// Only bit 13 picks the clock (the AND with 1 at 0x005502E8 after the shift): every other bit, on or off, leaves the
    /// pick as flag 0x2000 alone makes it.
    #[test]
    fn frame_delta_reads_only_pause_animate_of_the_word() {
        let others = !PAUSE_ANIMATE;
        assert_eq!(frame_delta(others, 0.25, 0.5, ANIMATION_SPEED), 0.25);
        assert_eq!(frame_delta(u32::MAX, 0.25, 0.5, ANIMATION_SPEED), 0.5);
        assert_eq!(
            frame_delta(
                SHOWN | SUPPRESSED | VISIBLE | PROXY_ONLY | NEW_OR_SWAPPED,
                0.25,
                0.5,
                ANIMATION_SPEED
            ),
            0.25
        );
    }

    /// The delta is multiplied by the object's speed (`FMUL` of the double +0x2E8 at 0x005502F3): the constructor's 1 gives
    /// the delta itself, a half gives half, 0 stops it, 2 doubles it, whichever clock was picked.
    #[test]
    fn frame_delta_is_times_the_objects_speed() {
        assert_eq!(frame_delta(0, 0.25, 0.5, ANIMATION_SPEED), 0.25);
        assert_eq!(frame_delta(0, 0.25, 0.5, 0.5), 0.125);
        assert_eq!(frame_delta(0, 0.25, 0.5, 0.0), 0.0);
        assert_eq!(frame_delta(PAUSE_ANIMATE, 0.25, 0.5, 2.0), 1.0);
    }

    /// `AnimationManager::GetFrameDelta` (0x00810340) asked with `game` true, as an object without flag 0x2000 asks it,
    /// loads the game clock (+0x88, 0x00810347), however the real clock stands.
    #[test]
    fn manager_frame_delta_0x00810340_with_game_gives_the_game_clock() {
        assert_eq!(frame_delta(0, 0.125, 0.0, ANIMATION_SPEED), 0.125);
        assert_eq!(frame_delta(0, 0.125, 3.0, ANIMATION_SPEED), 0.125);
    }

    /// Asked with `game` false, as an object with flag 0x2000 asks it, it loads the real clock (+0x80, 0x00810350),
    /// however the game clock stands.
    #[test]
    fn manager_frame_delta_0x00810340_without_game_gives_the_real_clock() {
        assert_eq!(frame_delta(PAUSE_ANIMATE, 0.0, 0.125, ANIMATION_SPEED), 0.125);
        assert_eq!(frame_delta(PAUSE_ANIMATE, 3.0, 0.125, ANIMATION_SPEED), 0.125);
    }

    /// The clock picked comes back as held: no clamp of a long frame, a paused zero stays zero, and the clock not
    /// picked is never read, so not even a NaN in it shows.
    #[test]
    fn manager_frame_delta_0x00810340_gives_the_clock_as_held() {
        assert_eq!(frame_delta(0, 5.0, 0.1, ANIMATION_SPEED), 5.0);
        assert_eq!(frame_delta(PAUSE_ANIMATE, 0.1, 5.0, ANIMATION_SPEED), 5.0);
        assert_eq!(frame_delta(0, 0.0, 5.0, ANIMATION_SPEED), 0.0);
        assert_eq!(frame_delta(0, 0.25, f32::NAN, ANIMATION_SPEED), 0.25);
        assert_eq!(frame_delta(PAUSE_ANIMATE, f32::NAN, 0.25, ANIMATION_SPEED), 0.25);
    }

    /// All six phases of `Execute` (0x008154D0), in its order (0x00815512..0x008155AB).
    const ALL_PHASES: [u32; 6] = [
        PHASE_TREE_WEIGHTS,
        PHASE_CONTROLLERS,
        PHASE_CLIP_LISTS,
        PHASE_POSE,
        PHASE_BOUNDS,
        PHASE_CLOSE,
    ];
    /// The three it runs on an object neither seen nor new (the JZ at 0x00815555 to 0x0081559F).
    const UNSEEN_PHASES: [u32; 3] = [PHASE_TREE_WEIGHTS, PHASE_CONTROLLERS, PHASE_CLOSE];

    /// Every phase of `Execute` is handed the object's frame delta: the game clock, or the real one under flag 0x2000
    /// (0x008154E5..0x008154FE), times its speed (0x00815500), seen or not.
    #[test]
    fn animation_task_execute_hands_the_objects_frame_delta() {
        assert_eq!(
            ObjectFlags(0).animation_task_execute(0.25, 0.5, ANIMATION_SPEED).delta,
            0.25
        );
        assert_eq!(
            ObjectFlags(PAUSE_ANIMATE)
                .animation_task_execute(0.25, 0.5, ANIMATION_SPEED)
                .delta,
            0.5
        );
        assert_eq!(ObjectFlags(VISIBLE).animation_task_execute(0.25, 0.5, 0.5).delta, 0.125);
        assert_eq!(
            ObjectFlags(VISIBLE | PAUSE_ANIMATE)
                .animation_task_execute(0.0, 0.5, 2.0)
                .delta,
            1.0
        );
    }

    /// An object neither seen nor new runs the weights, the controllers and the close, in that order, and nothing else.
    #[test]
    fn animation_task_execute_of_an_unseen_object_runs_three_phases() {
        let mut f = ObjectFlags(0);
        let run = f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED);
        assert_eq!(run.phases, &UNSEEN_PHASES[..]);
        assert_eq!(f, ObjectFlags(0));
    }

    /// A seen object (flag 0x20, `IsVisible` slot 0x94) runs all six phases, in order.
    #[test]
    fn animation_task_execute_of_a_seen_object_runs_all_six_phases() {
        let mut f = ObjectFlags(VISIBLE);
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &ALL_PHASES[..]
        );
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &ALL_PHASES[..]
        );
    }

    /// A seen object keeps its new-or-swapped flag: the JNZ at 0x00815544 passes over `TakeNewOrSwappedFlag`, so the
    /// flag is still there for the first run the object is unseen.
    #[test]
    fn animation_task_execute_of_a_seen_object_keeps_the_new_flag() {
        let mut f = ObjectFlags(VISIBLE | NEW_OR_SWAPPED);
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &ALL_PHASES[..]
        );
        assert_eq!(f.get_flags(), VISIBLE | NEW_OR_SWAPPED);
        f.clear_flag_bits(VISIBLE);
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &ALL_PHASES[..]
        );
        assert_eq!(f.get_flags(), 0);
    }

    /// An unseen object new or swapped runs all six once and the flag is taken (slot 0x98, 0x00542A70): the next run,
    /// still unseen, runs three.
    #[test]
    fn animation_task_execute_takes_the_new_flag_of_an_unseen_object_once() {
        let mut f = ObjectFlags(NEW_OR_SWAPPED | SHOWN);
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &ALL_PHASES[..]
        );
        assert_eq!(f.get_flags(), SHOWN);
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &UNSEEN_PHASES[..]
        );
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// Only flags 0x20 and 0x80000 decide the phases: every other bit on, flag 0x2000 among them, still runs three.
    #[test]
    fn animation_task_execute_phases_read_only_the_seen_and_new_flags() {
        let mut f = ObjectFlags(!(VISIBLE | NEW_OR_SWAPPED));
        assert_eq!(
            f.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &UNSEEN_PHASES[..]
        );
        assert_eq!(f.get_flags(), !(VISIBLE | NEW_OR_SWAPPED));
        let mut g = ObjectFlags(SHOWN | SUPPRESSED | PROXY_ONLY | PAUSE_ANIMATE | FLAG_0X100);
        assert_eq!(
            g.animation_task_execute(0.25, 0.5, ANIMATION_SPEED).phases,
            &UNSEEN_PHASES[..]
        );
    }

    /// `UpdateAnimationNow` (0x00549600) sets the seen bit before it runs the task, so the run it asks for poses, even
    /// of an object unseen till then.
    #[test]
    fn update_animation_now_makes_the_task_run_all_six_phases() {
        let mut f = ObjectFlags(0);
        f.update_animation_now();
        assert_eq!(
            f.animation_task_execute(0.0, 0.0, ANIMATION_SPEED).phases,
            &ALL_PHASES[..]
        );
    }

    /// 0x00543C2C-0x00543C92: the effect object is attached at the owner's node named GOB (0x00AF83B8), wherever it is
    /// in the walk.
    #[test]
    fn attach_effect_object_attaches_at_the_node_named_gob() {
        assert_eq!(attach_effect_object([EFFECT_OBJECT_NODE]), Some(0));
        assert_eq!(
            attach_effect_object(["root", "spine", EFFECT_OBJECT_NODE, "head"]),
            Some(2)
        );
    }

    /// `ObjectNode::FindNodeByName`'s `EqualsNoCase` (0x0055E29F): the name is matched in any case, and whole: a name
    /// that only contains GOB is not it.
    #[test]
    fn attach_effect_object_matches_gob_in_any_case_and_whole() {
        assert_eq!(attach_effect_object(["mesh", "gob"]), Some(1));
        assert_eq!(attach_effect_object(["Gob"]), Some(0));
        assert_eq!(attach_effect_object(["GOBLIN", "gob_01", "a gob", "gOB"]), Some(3));
    }

    /// 0x005426A0 -> 0x0055E280: the walk is depth first from the root, so of several nodes named GOB the first in that
    /// order is the one.
    #[test]
    fn attach_effect_object_takes_the_first_gob_in_the_walk() {
        assert_eq!(attach_effect_object(["root", "GOB", "gob"]), Some(1));
        assert_eq!(attach_effect_object(["gob", "GOB"]), Some(0));
    }

    /// Fixture: the owner's own model.
    const OWN_MODEL: u32 = 1;
    /// Fixture: the crust target's model the caller gives.
    const TARGET_MODEL: u32 = 2;

    /// `AttachToOwnerModel` (0x0079D690), 0x0079D6AD: an owner the client does not find is not attached to, even where
    /// a model is given: the given model is read only after the owner is found (0x0079D6C1).
    #[test]
    fn attach_to_owner_model_0x0079d690_fails_for_an_owner_the_client_does_not_find() {
        for crust in [false, true] {
            assert_eq!(attach_to_owner_model::<u32>(None, None, true, crust, crust), None);
            assert_eq!(
                attach_to_owner_model(None, Some(TARGET_MODEL), true, crust, crust),
                None
            );
        }
    }

    /// 0x0079D6CC: an owner with no model of its own and none given has nothing to attach to.
    #[test]
    fn attach_to_owner_model_0x0079d690_fails_with_no_model() {
        for crust in [false, true] {
            assert_eq!(attach_to_owner_model::<u32>(Some(None), None, true, crust, crust), None);
        }
    }

    /// 0x0079D6E8: an effect with no graphics object is not attached, whichever model was chosen.
    #[test]
    fn attach_to_owner_model_0x0079d690_fails_for_an_effect_with_no_object() {
        for crust in [false, true] {
            assert_eq!(
                attach_to_owner_model(Some(Some(OWN_MODEL)), None, false, crust, crust),
                None
            );
            assert_eq!(
                attach_to_owner_model(Some(None), Some(TARGET_MODEL), false, crust, crust),
                None
            );
        }
    }

    /// 0x0079D75B and 0x0079D726 (`AttachEffectObject`'s constant true, 0x00543CA5): with a model and the effect's
    /// object there, the attach succeeds on either path.
    #[test]
    fn attach_to_owner_model_0x0079d690_succeeds_with_a_model_and_an_object() {
        for crust_row in [false, true] {
            for crust_map in [false, true] {
                assert!(attach_to_owner_model(Some(Some(OWN_MODEL)), None, true, crust_row, crust_map).is_some());
                assert!(attach_to_owner_model(Some(None), Some(TARGET_MODEL), true, crust_row, crust_map).is_some());
            }
        }
    }

    /// 0x0079D6C4: the model the caller gives replaces the owner's own, and stands in for an owner with none.
    #[test]
    fn attach_to_owner_model_0x0079d690_takes_the_given_model_over_the_owners() {
        assert_eq!(
            attach_to_owner_model(Some(Some(OWN_MODEL)), Some(TARGET_MODEL), true, false, false),
            Some(OwnerAttach::Child(TARGET_MODEL))
        );
        assert_eq!(
            attach_to_owner_model(Some(None), Some(TARGET_MODEL), true, true, true),
            Some(OwnerAttach::Crust(TARGET_MODEL))
        );
        assert_eq!(
            attach_to_owner_model(Some(Some(OWN_MODEL)), None, true, false, false),
            Some(OwnerAttach::Child(OWN_MODEL))
        );
    }

    /// 0x0079D70E-0x0079D726: a crust row whose effect holds a crust map is attached at the model's GOB (slot 0xDC) and
    /// marked crust-attached (+0x440 = 1), the mark `DuplicateAttachedEffects` (0x0079EF50) copies by.
    #[test]
    fn attach_to_owner_model_0x0079d690_a_crust_row_with_a_crust_map_is_crust_attached() {
        let a = attach_to_owner_model(Some(Some(OWN_MODEL)), None, true, true, true);
        assert_eq!(a, Some(OwnerAttach::Crust(OWN_MODEL)));
        assert!(a.unwrap().crust_attached());
    }

    /// 0x0079D736-0x0079D75B: a row that is no crust, or a crust row whose effect has no crust map, is made a child of the
    /// model at its transform (slots 0xD4, 0x34, 0x18), not marked crust-attached, and the attach succeeds.
    #[test]
    fn attach_to_owner_model_0x0079d690_any_other_is_a_child_of_the_model() {
        for (crust_row, crust_map) in [(false, false), (false, true), (true, false)] {
            let a = attach_to_owner_model(Some(Some(OWN_MODEL)), None, true, crust_row, crust_map);
            assert_eq!(a, Some(OwnerAttach::Child(OWN_MODEL)), "{crust_row} {crust_map}");
            assert!(!a.unwrap().crust_attached());
        }
    }

    /// 0x0055E302 and 0x0054D898: with no node named GOB there is no node, and the effect object is attached to nothing.
    #[test]
    fn attach_effect_object_without_a_gob_attaches_nowhere() {
        assert_eq!(attach_effect_object(["root", "spine", "GOBX"]), None);
        assert_eq!(attach_effect_object(std::iter::empty()), None);
        assert_eq!(attach_effect_object([""]), None);
    }

    /// 0x00562E58-0x00562E69: a map that holds no id answers true, whatever the other holds.
    #[test]
    fn has_same_node_counts_passes_a_map_with_no_id() {
        assert!(has_same_node_counts::<u32>(&[], &[]));
        assert!(has_same_node_counts(&[], &[4u32, 4, 9]));
    }

    /// 0x00562F80 falls through for every id, 0x00562FC1: each id this map holds has as many nodes in the other, in
    /// whatever order the nodes were filed.
    #[test]
    fn has_same_node_counts_passes_equal_counts_of_every_id() {
        assert!(has_same_node_counts(&[4u32], &[4]));
        assert!(has_same_node_counts(&[4u32, 9, 4, 9, 9], &[9, 9, 4, 9, 4]));
    }

    /// 0x00562F80-0x00562F82, 0x00562FCE: one id both hold with different counts answers false, more or fewer, even
    /// where every other id agrees.
    #[test]
    fn has_same_node_counts_refuses_an_id_held_by_both_with_different_counts() {
        assert!(!has_same_node_counts(&[4u32, 4], &[4]));
        assert!(!has_same_node_counts(&[4u32], &[4, 4]));
        assert!(!has_same_node_counts(&[4u32, 9, 9, 7], &[4, 9, 7]));
        assert!(!has_same_node_counts(&[7u32, 4, 9, 9], &[4, 9, 7]));
    }

    /// 0x00562F52-0x00562F58: an id this map holds and the other does not is not compared.
    #[test]
    fn has_same_node_counts_skips_an_id_the_other_map_lacks() {
        assert!(has_same_node_counts(&[4u32, 4, 4], &[]));
        assert!(has_same_node_counts(&[4u32, 9, 9], &[4]));
        assert!(!has_same_node_counts(&[4u32, 4, 9, 9], &[4]));
    }

    /// 0x00562E6F-0x00562FB9 walks this map's ids only: an id only the other map holds, with any count, is never
    /// looked at, so the answer depends on which map asks.
    #[test]
    fn has_same_node_counts_walks_only_its_own_ids() {
        assert!(has_same_node_counts(&[4u32], &[4, 9, 9, 9]));
        assert!(has_same_node_counts(&[4u32], &[9, 9]));
        assert!(has_same_node_counts(&[9u32, 9], &[4]));
    }

    /// `CrustHookMap::AddNode` (0x00563450) files a node under the id the node itself carries (GetHookID 0x0057B930,
    /// CALL 0x0056347C): the node counts toward that id and no other.
    #[test]
    fn add_node_files_a_node_under_its_own_hook_id() {
        // One node of id 4 filed: the map holds 4 once, so it matches a map with one 4 and not one with two.
        assert!(has_same_node_counts(&[4u32], &[4]));
        assert!(!has_same_node_counts(&[4u32], &[4, 4]));
        // It is not filed under 9: a map with 9 asking about it still finds its 9 missing there.
        assert!(has_same_node_counts(&[9u32, 9], &[4]));
    }

    /// 0x00563497-0x005634E5: an id the map does not hold yet gets a list of just this node, counting one.
    #[test]
    fn add_node_makes_a_list_of_one_for_a_new_id() {
        assert!(has_same_node_counts(&[4u32, 9], &[4, 9]));
        assert!(!has_same_node_counts(&[4u32, 9], &[4, 9, 9]));
    }

    /// 0x00563497 JNZ to the push_back at 0x005634E5: an id already held keeps its list, and the node is added on,
    /// so its count rises by one, wherever among the other ids' nodes it is filed.
    #[test]
    fn add_node_appends_to_an_id_already_held() {
        assert!(has_same_node_counts(&[4u32, 9, 4], &[4, 4, 9]));
        assert!(!has_same_node_counts(&[4u32, 9, 4], &[4, 9]));
        assert!(has_same_node_counts(&[4u32, 9, 4, 4], &[4, 4, 4, 9]));
    }

    /// Filing a node of one id leaves every other id's count as it was.
    #[test]
    fn add_node_leaves_the_other_ids_alone() {
        assert!(has_same_node_counts(&[9u32, 9, 4], &[9, 9, 4]));
        assert!(has_same_node_counts(&[9u32, 9, 4, 4, 4], &[9, 9, 4, 4, 4]));
        assert!(!has_same_node_counts(&[9u32, 9, 4, 4, 4], &[9, 4, 4, 4]));
    }

    /// push_back (0x0049D170) does not check for a node already held: the same node filed twice counts twice.
    #[test]
    fn add_node_holds_a_node_filed_twice_twice() {
        let node = 4u32;
        assert!(has_same_node_counts(&[node, node], &[4, 4]));
        assert!(!has_same_node_counts(&[node, node], &[4]));
    }

    /// A shown object's nodes are drawn; either hiding it or flagging it suppressed takes them off, and a change that
    /// touches neither flag leaves the nodes alone (`OnFlagsChanged` 0x005489A0).
    #[test]
    fn nodes_follow_the_shown_and_suppressed_flags_only() {
        let mut f = ObjectFlags(0);
        assert_eq!(f.set_flag_bits(SHOWN).nodes_hidden, Some(false));
        assert_eq!(f.set_flag_bits(SUPPRESSED).nodes_hidden, Some(true));
        assert_eq!(f.clear_flag_bits(SUPPRESSED).unwrap().nodes_hidden, Some(false));
        let other = f.set_flag_bits(0x20);
        assert_eq!(other.nodes_hidden, None);
        assert!(!other.sync_proxy);
        assert!(f.set_flag_bits(PROXY_ONLY).sync_proxy);
    }

    /// Clearing a bit that is not set asks for nothing; setting one that is set asks, and gets an empty answer
    /// (0x00549660 tests the change, 0x00549640 does not).
    #[test]
    fn clearing_an_unset_bit_is_silent() {
        let mut f = ObjectFlags(SHOWN);
        assert_eq!(f.clear_flag_bits(SUPPRESSED), None);
        let again = f.set_flag_bits(SHOWN);
        assert_eq!(
            again,
            FlagsChanged {
                nodes_hidden: None,
                sync_proxy: false
            }
        );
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

    /// The word `GetFlags` (0x0054F850) reads is the one `SetFlagBits` (0x00549640) ORs into and `ClearFlagBits`
    /// (0x00549660) takes bits from (all at +0x258).
    #[test]
    fn get_flags_reads_the_word_set_and_clear_change() {
        let mut f = ObjectFlags(0x100);
        f.set_flag_bits(SHOWN | PROXY_ONLY);
        assert_eq!(f.get_flags(), 0x100 | SHOWN | PROXY_ONLY);
        f.clear_flag_bits(SHOWN);
        assert_eq!(f.get_flags(), 0x100 | PROXY_ONLY);
        f.clear_flag_bits(SUPPRESSED);
        assert_eq!(f.get_flags(), 0x100 | PROXY_ONLY);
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

    /// `SetFlagBits` jumps to `OnFlagsChanged` (0x00549659) with no test of a change, and gives it the word from before
    /// the OR: a mask whose bits are all on already asks it, and the answer is empty.
    #[test]
    fn set_flag_bits_asks_even_when_nothing_changes() {
        let empty = FlagsChanged {
            nodes_hidden: None,
            sync_proxy: false,
        };
        let mut f = ObjectFlags(SHOWN | SUPPRESSED | PROXY_ONLY);
        assert_eq!(f.set_flag_bits(SHOWN | SUPPRESSED | PROXY_ONLY), empty);
        assert_eq!(f.get_flags(), SHOWN | SUPPRESSED | PROXY_ONLY);
    }

    /// Setting flag 1 or 2 where it was off gives the nodes a verdict, read from the whole new word (hidden unless it
    /// has 1 and lacks 2), and syncs the proxy.
    #[test]
    fn set_flag_bits_of_shown_or_suppressed_gives_the_nodes_verdict() {
        let mut f = ObjectFlags(0);
        assert_eq!(
            f.set_flag_bits(SHOWN),
            FlagsChanged {
                nodes_hidden: Some(false),
                sync_proxy: true
            }
        );
        let mut g = ObjectFlags(SUPPRESSED);
        assert_eq!(
            g.set_flag_bits(SHOWN),
            FlagsChanged {
                nodes_hidden: Some(true),
                sync_proxy: true
            }
        );
        let mut h = ObjectFlags(SHOWN);
        assert_eq!(
            h.set_flag_bits(SUPPRESSED),
            FlagsChanged {
                nodes_hidden: Some(true),
                sync_proxy: true
            }
        );
    }

    /// Setting only flag 0x4000, flags 1 and 2 as they were, syncs the proxy and gives the nodes no verdict.
    #[test]
    fn set_flag_bits_of_proxy_only_syncs_only_the_proxy() {
        let mut f = ObjectFlags(SHOWN);
        assert_eq!(
            f.set_flag_bits(PROXY_ONLY),
            FlagsChanged {
                nodes_hidden: None,
                sync_proxy: true
            }
        );
        assert_eq!(f.get_flags(), SHOWN | PROXY_ONLY);
    }

    /// Setting a bit outside the three `OnFlagsChanged` compares (flags 1 and 2, then 0x4000), such as the seen bit 0x20
    /// or the bit 0x100, asks for nothing.
    #[test]
    fn set_flag_bits_of_another_bit_asks_nothing() {
        let empty = FlagsChanged {
            nodes_hidden: None,
            sync_proxy: false,
        };
        let mut f = ObjectFlags(SHOWN);
        assert_eq!(f.set_flag_bits(VISIBLE), empty);
        assert_eq!(f.set_flag_bits(FLAG_0X100), empty);
        assert_eq!(f.get_flags(), SHOWN | VISIBLE | FLAG_0X100);
    }

    /// `ClearFlagBits` (0x00549660) ANDs the inverted mask into the word (0x0054966A, 0x0054966C): the mask's bits go
    /// off, every other bit stays, and a mask bit already off stays off.
    #[test]
    fn clear_flag_bits_takes_the_mask_off_the_word() {
        let mut f = ObjectFlags(0x8000_0111);
        f.clear_flag_bits(0x0000_0013);
        assert_eq!(f.get_flags(), 0x8000_0100);
        f.clear_flag_bits(0);
        assert_eq!(f.get_flags(), 0x8000_0100);
    }

    /// A mask with no bit on in the word leaves it as it was and asks `OnFlagsChanged` nothing (the CMP at 0x0054966E
    /// and JZ to the RET at 0x00549676), even when the mask names flags 1, 2 and 0x4000.
    #[test]
    fn clear_flag_bits_of_bits_already_off_asks_nothing() {
        let mut f = ObjectFlags(0x100);
        assert_eq!(f.clear_flag_bits(SHOWN | SUPPRESSED | PROXY_ONLY), None);
        assert_eq!(f.get_flags(), 0x100);
    }

    /// Clearing flag 1 or 2 where it was on asks `OnFlagsChanged` with the old word, whose verdict is read from the whole
    /// new word (hidden unless it has 1 and lacks 2), and the proxy is synced.
    #[test]
    fn clear_flag_bits_of_shown_or_suppressed_gives_the_nodes_verdict() {
        let mut f = ObjectFlags(SHOWN | SUPPRESSED);
        assert_eq!(
            f.clear_flag_bits(SUPPRESSED),
            Some(FlagsChanged {
                nodes_hidden: Some(false),
                sync_proxy: true
            })
        );
        assert_eq!(
            f.clear_flag_bits(SHOWN),
            Some(FlagsChanged {
                nodes_hidden: Some(true),
                sync_proxy: true
            })
        );
        let mut g = ObjectFlags(SHOWN | SUPPRESSED);
        assert_eq!(
            g.clear_flag_bits(SHOWN),
            Some(FlagsChanged {
                nodes_hidden: Some(true),
                sync_proxy: true
            })
        );
    }

    /// Clearing only flag 0x4000, flags 1 and 2 as they were, syncs the proxy and gives the nodes no verdict.
    #[test]
    fn clear_flag_bits_of_proxy_only_syncs_only_the_proxy() {
        let mut f = ObjectFlags(SHOWN | PROXY_ONLY);
        assert_eq!(
            f.clear_flag_bits(PROXY_ONLY),
            Some(FlagsChanged {
                nodes_hidden: None,
                sync_proxy: true
            })
        );
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// Clearing a bit that is on but outside the three `OnFlagsChanged` compares (1, 2, 0x4000) changes the word, so it
    /// is asked, and the answer is empty.
    #[test]
    fn clear_flag_bits_of_another_bit_asks_and_gets_nothing() {
        let mut f = ObjectFlags(SHOWN | VISIBLE | FLAG_0X100);
        let empty = Some(FlagsChanged {
            nodes_hidden: None,
            sync_proxy: false,
        });
        assert_eq!(f.clear_flag_bits(VISIBLE), empty);
        assert_eq!(f.clear_flag_bits(FLAG_0X100), empty);
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// An object flagged new or swapped says so (`TakeNewOrSwappedFlag` 0x00542A70: the test at 0x00542A81).
    #[test]
    fn take_new_or_swapped_flag_says_yes_when_the_flag_is_set() {
        let mut f = ObjectFlags(NEW_OR_SWAPPED);
        assert!(f.take_new_or_swapped_flag());
        assert_eq!(NEW_OR_SWAPPED, 0x80000);
    }

    /// The asking takes the flag off: a second asking says no, until the flag is set again (0x00542A88).
    #[test]
    fn take_new_or_swapped_flag_consumes_the_flag() {
        let mut f = ObjectFlags(NEW_OR_SWAPPED);
        assert!(f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), 0);
        assert!(!f.take_new_or_swapped_flag());
        f.set_flag_bits(NEW_OR_SWAPPED);
        assert!(f.take_new_or_swapped_flag());
        assert!(!f.take_new_or_swapped_flag());
    }

    /// An object not flagged says no and its word is left as it was, whatever else is set (0x00542A86 to 0x00542A96).
    #[test]
    fn take_new_or_swapped_flag_says_no_and_writes_nothing_when_clear() {
        let mut f = ObjectFlags(0xFFF7_FFFF);
        assert!(!f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), 0xFFF7_FFFF);
        let mut f = ObjectFlags(0);
        assert!(!f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), 0);
    }

    /// Only the one bit goes (the mask 0xFFF7FFFF at 0x00542A88): the shown, suppressed and proxy bits beside it stay,
    /// as do its neighbours 0x40000 and 0x100000.
    #[test]
    fn take_new_or_swapped_flag_leaves_every_other_bit() {
        let others = SHOWN | SUPPRESSED | PROXY_ONLY | 0x4_0000 | 0x10_0000 | 0x8000_0020;
        let mut f = ObjectFlags(others | NEW_OR_SWAPPED);
        assert!(f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), others);
        let mut f = ObjectFlags(0xFFFF_FFFF);
        assert!(f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), 0xFFF7_FFFF);
    }

    /// The flag is one of the word `SetFlagBits` (0x00549640) and `ClearFlagBits` (0x00549660) change: set by the one it
    /// is taken, cleared by the other it is not there to take, and neither asks anything of the nodes or the proxy for it.
    #[test]
    fn take_new_or_swapped_flag_reads_the_word_set_and_clear_change() {
        let mut f = ObjectFlags(SHOWN);
        let asked = f.set_flag_bits(NEW_OR_SWAPPED);
        assert_eq!(asked.nodes_hidden, None);
        assert!(!asked.sync_proxy);
        assert!(f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), SHOWN);
        f.set_flag_bits(NEW_OR_SWAPPED);
        f.clear_flag_bits(NEW_OR_SWAPPED);
        assert!(!f.take_new_or_swapped_flag());
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// An element as wide as the exe's (`ECDynArray<ExportValue>::GetSize` 0x00546850 steps by 0x30 bytes): the object's
    /// lists are `Vec`s here, and their `len` is that function.
    type Element = [u8; 0x30];

    /// A list never given storage has size 0 (the null begin at 0x00546853), so the not-empty test `UpdatePhase` makes
    /// of it (0x00546BD4, 0x00546C1E) fails.
    #[test]
    fn get_size_of_a_list_without_storage_is_zero() {
        let list: Vec<Element> = Vec::new();
        assert_eq!(list.capacity(), 0);
        assert_eq!(list.len(), 0);
        assert!(list.is_empty());
    }

    /// A list with storage has as its size the count of its elements, not their bytes (0x00546858 to 0x0054686C); with
    /// storage kept and every element gone (begin == end) it is 0 again.
    #[test]
    fn get_size_counts_the_elements_between_begin_and_end() {
        let mut list: Vec<Element> = Vec::with_capacity(8);
        assert_eq!(list.len(), 0);
        for n in 1..=5 {
            list.push([n as u8; 0x30]);
            assert_eq!(list.len(), n);
        }
        assert!(!list.is_empty());
        list.pop();
        assert_eq!(list.len(), 4);
        list.clear();
        assert!(list.capacity() >= 8);
        assert_eq!(list.len(), 0);
        assert!(list.is_empty());
    }

    /// Asking the size writes nothing (0x00546850 only reads +4 and +8): the elements are as they were and a second
    /// asking gives the same number.
    #[test]
    fn get_size_changes_nothing() {
        let list: Vec<Element> = vec![[1; 0x30], [2; 0x30], [3; 0x30]];
        let before = list.clone();
        assert_eq!(list.len(), 3);
        assert_eq!(list.len(), 3);
        assert_eq!(list, before);
    }

    /// The positions `trigger_emitter_burst` (0x00549800) arms of the emitters given as (emit type, name).
    fn burst(emitters: &[(u32, &str)], name: &str) -> Vec<usize> {
        trigger_emitter_burst(emitters.iter().copied(), name).collect()
    }

    /// An empty name (0x00549808) arms every burst emitter (+0x414 == 1, 0x005498A1), whatever its name.
    #[test]
    fn trigger_emitter_burst_0x00549800_empty_name_arms_every_burst_emitter() {
        let emitters = [
            (BURST_EMIT_TYPE, "spark"),
            (BURST_EMIT_TYPE, ""),
            (BURST_EMIT_TYPE, "Smoke"),
        ];
        assert_eq!(burst(&emitters, ""), [0, 1, 2]);
    }

    /// An emitter of another emit type is never armed, by an empty name or by its own name (0x005498A8, 0x00549934).
    #[test]
    fn trigger_emitter_burst_0x00549800_never_arms_another_emit_type() {
        let emitters = [(0, "spark"), (BURST_EMIT_TYPE, "spark"), (2, "spark"), (3, "glow")];
        assert_eq!(burst(&emitters, ""), [1]);
        assert_eq!(burst(&emitters, "spark"), [1]);
        assert!(burst(&emitters, "glow").is_empty());
    }

    /// A name arms the burst emitter whose name equals it, case aside (`EqualsNoCase` 0x004C0AA0), and no other.
    #[test]
    fn trigger_emitter_burst_0x00549800_name_arms_its_own_ignoring_case() {
        let emitters = [(BURST_EMIT_TYPE, "Spark"), (BURST_EMIT_TYPE, "smoke")];
        assert_eq!(burst(&emitters, "spark"), [0]);
        assert_eq!(burst(&emitters, "SPARK"), [0]);
        assert_eq!(burst(&emitters, "SmOkE"), [1]);
    }

    /// Every burst emitter of the name is armed, not only the first: the walk goes on to the end (0x00549953). A
    /// non-burst one of the same name before them does not stop it.
    #[test]
    fn trigger_emitter_burst_0x00549800_arms_every_match() {
        let emitters = [
            (0, "spark"),
            (BURST_EMIT_TYPE, "spark"),
            (BURST_EMIT_TYPE, "smoke"),
            (BURST_EMIT_TYPE, "SPARK"),
        ];
        assert_eq!(burst(&emitters, "Spark"), [1, 3]);
    }

    /// A name no burst emitter has arms nothing, even one a non-burst emitter has.
    #[test]
    fn trigger_emitter_burst_0x00549800_unknown_name_arms_nothing() {
        let emitters = [(BURST_EMIT_TYPE, "spark"), (0, "smoke")];
        assert!(burst(&emitters, "flare").is_empty());
        assert!(burst(&emitters, "smoke").is_empty());
    }

    /// The lengths must agree before the characters are compared (0x004C0AC6): a prefix, a longer name or one letter
    /// off is no match.
    #[test]
    fn trigger_emitter_burst_0x00549800_no_prefix_or_near_match() {
        let emitters = [(BURST_EMIT_TYPE, "spark")];
        assert!(burst(&emitters, "spar").is_empty());
        assert!(burst(&emitters, "sparks").is_empty());
        assert!(burst(&emitters, "spork").is_empty());
        assert!(burst(&emitters, "spark ").is_empty());
    }

    /// The byte is only set (0x005498AA, 0x0054994C): the picks ORed onto the emitters' armed bytes leave one already
    /// armed armed, and no emitter is picked that the event does not arm.
    #[test]
    fn trigger_emitter_burst_0x00549800_only_sets_the_armed_byte() {
        let emitters = [(BURST_EMIT_TYPE, "spark"), (BURST_EMIT_TYPE, "smoke"), (0, "glow")];
        let mut armed = [false, true, true];
        for at in trigger_emitter_burst(emitters.iter().copied(), "spark") {
            armed[at] = true;
        }
        assert_eq!(armed, [true, true, true]);
        let mut armed = [true, false, false];
        for at in trigger_emitter_burst(emitters.iter().copied(), "spark") {
            armed[at] = true;
        }
        assert_eq!(armed, [true, false, false]);
    }

    /// An object with no emitters (0x00549821-0x0054982F) arms nothing, with or without a name.
    #[test]
    fn trigger_emitter_burst_0x00549800_no_emitters_arms_nothing() {
        assert!(burst(&[], "").is_empty());
        assert!(burst(&[], "spark").is_empty());
    }

    /// `IsVisible` (0x0054F6B0) is the flag word's bit 0x20: set, the object is seen; clear, it is not.
    #[test]
    fn is_visible_is_the_flag_0x20() {
        assert!(ObjectFlags(VISIBLE).is_visible());
        assert!(!ObjectFlags(0).is_visible());
        assert!(ObjectFlags(VISIBLE | SHOWN).is_visible());
    }

    /// No bit but 0x20 counts (the `AND AL, 0x20` at 0x0054F6BE): every other bit set is unseen, the shown flag included,
    /// and the bits about it (0x10, 0x40) do not stand in for it.
    #[test]
    fn is_visible_ignores_every_other_bit() {
        assert!(!ObjectFlags(!VISIBLE).is_visible());
        assert!(!ObjectFlags(SHOWN).is_visible());
        assert!(!ObjectFlags(0x10 | 0x40).is_visible());
        assert!(ObjectFlags(0xFFFF_FFFF).is_visible());
    }

    /// `IsVisible` reads the word `SetFlagBits` (0x00549640) and `ClearFlagBits` (0x00549660) change, as it stands, and asking
    /// changes nothing.
    #[test]
    fn is_visible_follows_set_and_clear() {
        let mut f = ObjectFlags(SHOWN);
        assert!(!f.is_visible());
        f.set_flag_bits(VISIBLE);
        assert!(f.is_visible());
        assert!(f.is_visible());
        assert_eq!(f.get_flags(), SHOWN | VISIBLE);
        f.clear_flag_bits(VISIBLE);
        assert!(!f.is_visible());
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// `UpdateAnimationNow` (0x00549600) turns the seen bit on, whatever the word held (PUSH 0x20 at 0x0054960F).
    #[test]
    fn update_animation_now_0x00549600_marks_the_object_seen() {
        for start in [0, SHOWN, SHOWN | SUPPRESSED, 0x8000_0100] {
            let mut f = ObjectFlags(start);
            f.update_animation_now();
            assert_eq!(f.get_flags() & VISIBLE, 0x20, "from {start:#x}");
        }
    }

    /// The bit is ORed in (0x00549648): every other bit of the word stays, named or not.
    #[test]
    fn update_animation_now_0x00549600_keeps_the_other_bits() {
        let mut f = ObjectFlags(0x8000_0100 | SHOWN | SUPPRESSED | PROXY_ONLY);
        f.update_animation_now();
        assert_eq!(f.get_flags(), 0x8000_0100 | SHOWN | SUPPRESSED | PROXY_ONLY | 0x20);
    }

    /// `OnFlagsChanged` is asked with the old word (0x00549659) and the seen bit is none of those it reads: nothing is
    /// asked of the nodes or the proxy, whatever the shown, suppressed and proxy bits are.
    #[test]
    fn update_animation_now_0x00549600_asks_nothing_of_nodes_or_proxy() {
        let quiet = FlagsChanged {
            nodes_hidden: None,
            sync_proxy: false,
        };
        for start in [0, SHOWN, SUPPRESSED, SHOWN | SUPPRESSED, PROXY_ONLY, SHOWN | PROXY_ONLY] {
            let mut f = ObjectFlags(start);
            assert_eq!(f.update_animation_now(), quiet, "from {start:#x}");
        }
    }

    /// On an object already seen the word does not change and the answer is still the empty one (0x00549640 does not test
    /// for a change).
    #[test]
    fn update_animation_now_0x00549600_twice_is_the_same_as_once() {
        let mut f = ObjectFlags(SHOWN);
        f.update_animation_now();
        let once = f;
        let again = f.update_animation_now();
        assert_eq!(f, once);
        assert_eq!(
            again,
            FlagsChanged {
                nodes_hidden: None,
                sync_proxy: false
            }
        );
    }

    /// The seen bit is the word's own: `ClearFlagBits` (0x00549660) takes it off again, as the draw's clear does each
    /// frame, and that too asks nothing of the nodes.
    #[test]
    fn update_animation_now_0x00549600_sets_the_bit_clear_flag_bits_takes_off() {
        let mut f = ObjectFlags(SHOWN);
        f.update_animation_now();
        let cleared = f.clear_flag_bits(VISIBLE).expect("the word changed");
        assert_eq!(cleared.nodes_hidden, None);
        assert!(!cleared.sync_proxy);
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// 0x00537F9E to 0x00537FA3: the word's bit 0x100 set, the object does not lack it.
    #[test]
    fn object_lacks_flag_0x100_0x00537f90_says_no_when_the_bit_is_set() {
        assert!(!ObjectFlags(FLAG_0X100).object_lacks_flag_0x100());
        assert!(!ObjectFlags(FLAG_0X100 | SHOWN).object_lacks_flag_0x100());
    }

    /// The bit clear, the object lacks it, an empty word included.
    #[test]
    fn object_lacks_flag_0x100_0x00537f90_says_yes_when_the_bit_is_clear() {
        assert!(ObjectFlags(0).object_lacks_flag_0x100());
        assert!(ObjectFlags(SHOWN).object_lacks_flag_0x100());
    }

    /// The `AND AL, 0x1` at 0x00537FA3 keeps bit 8 alone: no other bit, named or neighbouring, counts.
    #[test]
    fn object_lacks_flag_0x100_0x00537f90_ignores_every_other_bit() {
        assert!(ObjectFlags(!FLAG_0X100).object_lacks_flag_0x100());
        assert!(!ObjectFlags(0xFFFF_FFFF).object_lacks_flag_0x100());
        for other in [0x80, 0x200, SHOWN, SUPPRESSED, VISIBLE, PROXY_ONLY, NEW_OR_SWAPPED] {
            assert!(ObjectFlags(other).object_lacks_flag_0x100(), "{other:#x}");
            assert!(!ObjectFlags(other | FLAG_0X100).object_lacks_flag_0x100(), "{other:#x}");
        }
    }

    /// The word asked (`GetFlags`, slot 0xA4) is the one `SetFlagBits` (0x00549640) and `ClearFlagBits` (0x00549660)
    /// change.
    #[test]
    fn object_lacks_flag_0x100_0x00537f90_follows_set_and_clear() {
        let mut f = ObjectFlags(SHOWN);
        assert!(f.object_lacks_flag_0x100());
        f.set_flag_bits(FLAG_0X100);
        assert!(!f.object_lacks_flag_0x100());
        f.clear_flag_bits(FLAG_0X100);
        assert!(f.object_lacks_flag_0x100());
        assert_eq!(f.get_flags(), SHOWN);
    }

    /// The function only reads the word: it stays, and a second asking answers the same.
    #[test]
    fn object_lacks_flag_0x100_0x00537f90_changes_nothing() {
        for word in [0, FLAG_0X100, 0x8000_4123] {
            let f = ObjectFlags(word);
            let first = f.object_lacks_flag_0x100();
            assert_eq!(f.object_lacks_flag_0x100(), first);
            assert_eq!(f.get_flags(), word);
        }
    }

    /// A node is synced with Umbra only when the verdict changes its flag word (0x005489A0).
    #[test]
    fn a_node_changes_only_by_the_hidden_bit() {
        assert_eq!(node_flags_after(0x5, true), (0x205, true));
        assert_eq!(node_flags_after(0x205, true), (0x205, false));
        assert_eq!(node_flags_after(0x205, false), (0x5, true));
    }

    /// `OnFlagsChanged` (0x005489A0): a change of flag 1 or 2 shows the nodes only with 1 and not 2 in the new word
    /// (0x005489F5..0x00548A03), hides them for every other pair, and syncs the proxy (0x00548A5D).
    #[test]
    fn on_flags_changed_0x005489a0_a_change_of_shown_or_suppressed_decides_the_nodes() {
        let shown = FlagsChanged {
            nodes_hidden: Some(false),
            sync_proxy: true,
        };
        let hidden = FlagsChanged {
            nodes_hidden: Some(true),
            sync_proxy: true,
        };
        assert_eq!(on_flags_changed(0, SHOWN), shown);
        assert_eq!(on_flags_changed(SHOWN | SUPPRESSED, SHOWN), shown);
        assert_eq!(on_flags_changed(SHOWN, 0), hidden);
        assert_eq!(on_flags_changed(SHOWN, SHOWN | SUPPRESSED), hidden);
        assert_eq!(on_flags_changed(0, SUPPRESSED), hidden);
        assert_eq!(on_flags_changed(SUPPRESSED, 0), hidden);
        assert_eq!(on_flags_changed(SUPPRESSED, SHOWN | SUPPRESSED), hidden);
        // Other bits of the new word do not touch the verdict.
        assert_eq!(on_flags_changed(VISIBLE, SHOWN | VISIBLE), shown);
    }

    /// 0x00548A3B, 0x00548A42, 0x00548A47: only bit 0x200 of a node's word moves, and a node is synced with Umbra only
    /// when its word changed.
    #[test]
    fn on_flags_changed_0x005489a0_a_node_moves_only_its_hidden_bit() {
        assert_eq!(node_flags_after(0x5, true), (0x5 | NODE_HIDDEN, true));
        assert_eq!(node_flags_after(0x5 | NODE_HIDDEN, true), (0x5 | NODE_HIDDEN, false));
        assert_eq!(node_flags_after(0x5 | NODE_HIDDEN, false), (0x5, true));
        assert_eq!(node_flags_after(0x5, false), (0x5, false));
        assert_eq!(node_flags_after(u32::MAX, false), (!NODE_HIDDEN, true));
    }

    /// 0x005489D0..0x005489E9: with 1 and 2 as they were, a change of 0x4000 syncs only the proxy.
    #[test]
    fn on_flags_changed_0x005489a0_a_change_of_proxy_only_syncs_only_the_proxy() {
        let proxy = FlagsChanged {
            nodes_hidden: None,
            sync_proxy: true,
        };
        assert_eq!(on_flags_changed(0, PROXY_ONLY), proxy);
        assert_eq!(on_flags_changed(SHOWN | PROXY_ONLY, SHOWN), proxy);
    }

    /// 0x005489E1: no change of 1, 2 or 0x4000 does nothing, whatever other bits moved.
    #[test]
    fn on_flags_changed_0x005489a0_other_bits_do_nothing() {
        let nothing = FlagsChanged {
            nodes_hidden: None,
            sync_proxy: false,
        };
        assert_eq!(on_flags_changed(SHOWN, SHOWN), nothing);
        assert_eq!(on_flags_changed(SHOWN, SHOWN | VISIBLE | NODE_HIDDEN), nothing);
        assert_eq!(on_flags_changed(u32::MAX, u32::MAX), nothing);
    }

    /// The 0x4000 test is never reached once 1 or 2 changed: the proxy is synced once, with the nodes' verdict, whether
    /// or not 0x4000 moved too.
    #[test]
    fn on_flags_changed_0x005489a0_shown_or_suppressed_wins_over_proxy_only() {
        let shown = FlagsChanged {
            nodes_hidden: Some(false),
            sync_proxy: true,
        };
        assert_eq!(on_flags_changed(0, SHOWN | PROXY_ONLY), shown);
        assert_eq!(on_flags_changed(PROXY_ONLY, SHOWN), shown);
        assert_eq!(
            on_flags_changed(SHOWN | PROXY_ONLY, SHOWN | SUPPRESSED),
            FlagsChanged {
                nodes_hidden: Some(true),
                sync_proxy: true
            }
        );
    }

    /// Its callers: `SetFlagBits` (0x00549640) asks it always, so a set changing nothing answers nothing;
    /// `ClearFlagBits` (0x00549660) asks only when the word changed.
    #[test]
    fn on_flags_changed_0x005489a0_as_its_callers_ask_it() {
        let mut f = ObjectFlags(SHOWN);
        assert_eq!(
            f.set_flag_bits(SHOWN),
            FlagsChanged {
                nodes_hidden: None,
                sync_proxy: false
            }
        );
        assert_eq!(f.clear_flag_bits(SUPPRESSED), None);
        assert_eq!(
            f.clear_flag_bits(SHOWN),
            Some(FlagsChanged {
                nodes_hidden: Some(true),
                sync_proxy: true
            })
        );
    }

    /// The two tint setters each keep the object's other half (0x00546920, 0x00546970).
    #[test]
    fn tint_color_and_alpha_are_set_apart() {
        let mut t = ObjectTint {
            rgb: [0.1, 0.2, 0.3],
            alpha: 0.5,
        };
        assert_eq!(t.set_tint_color([1.0, 0.0, 0.0]), [1.0, 0.0, 0.0, 0.5]);
        assert_eq!(t.set_tint_alpha(0.25), [1.0, 0.0, 0.0, 0.25]);
    }

    /// `SetTintColor` (0x00546920): the caller's x, y, z (`CopyXYZ` 0x004D4580) with the held alpha as w (0x00546939),
    /// which the object then keeps; its alpha is unchanged.
    #[test]
    fn set_tint_color_0x00546920_applies_the_colour_with_the_alpha_held() {
        let mut t = tint([0.1, 0.2, 0.3], 0.4);
        assert_eq!(t.set_tint_color([0.5, 0.6, 0.7]), [0.5, 0.6, 0.7, 0.4]);
        assert_eq!(t, tint([0.5, 0.6, 0.7], 0.4));
    }

    /// `SetTintColor` (0x00546920) has no sameness test (that is 0x00A5D730's): the colour held is applied again.
    #[test]
    fn set_tint_color_0x00546920_applies_an_unchanged_colour_too() {
        let mut t = tint([0.5, 0.6, 0.7], 0.4);
        assert_eq!(t.set_tint_color([0.5, 0.6, 0.7]), [0.5, 0.6, 0.7, 0.4]);
        assert_eq!(t, tint([0.5, 0.6, 0.7], 0.4));
        assert_eq!(t.anim_base_set_tint_color([0.5, 0.6, 0.7]), None);
    }

    /// `SetTintAlpha` (0x00546970): the held rgb (+0x2BC..+0x2C4 of the interface) with the caller's alpha as w, which
    /// the object then keeps; its colour is unchanged.
    #[test]
    fn set_tint_alpha_0x00546970_applies_the_alpha_with_the_colour_held() {
        let mut t = tint([0.1, 0.2, 0.3], 0.4);
        assert_eq!(t.set_tint_alpha(0.9), [0.1, 0.2, 0.3, 0.9]);
        assert_eq!(t, tint([0.1, 0.2, 0.3], 0.9));
    }

    /// `SetTintAlpha` (0x00546970) has no sameness test: the alpha held is applied again.
    #[test]
    fn set_tint_alpha_0x00546970_applies_an_unchanged_alpha_too() {
        let mut t = tint([0.1, 0.2, 0.3], 0.4);
        assert_eq!(t.set_tint_alpha(0.4), [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(t, tint([0.1, 0.2, 0.3], 0.4));
    }

    /// `ApplyTintColor` (0x005452C0): the four floats each mesh node is handed through slot +0x24 (0x0054530A) are
    /// the ones the object keeps (+0x2C4, 0x0054531A). Every node gets the one value returned.
    #[test]
    fn apply_tint_color_0x005452c0_every_node_is_handed_the_tint_held() {
        let mut t = tint([0.1, 0.2, 0.3], 0.5);
        let handed = t.set_tint_color([0.6, 0.7, 0.8]);
        assert_eq!(handed, [t.rgb[0], t.rgb[1], t.rgb[2], t.alpha]);
        let handed = t.set_tint_alpha(0.25);
        assert_eq!(handed, [t.rgb[0], t.rgb[1], t.rgb[2], t.alpha]);
        assert_eq!(handed, [0.6, 0.7, 0.8, 0.25]);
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

    /// With no mesh node to hand it to (0x005452E1 jumps straight to 0x00545313), the object still keeps the tint.
    #[test]
    fn apply_tint_color_0x005452c0_an_object_without_nodes_still_keeps_it() {
        let mut t = tint([0.1, 0.2, 0.3], 0.5);
        let _ = t.set_tint_color([0.4, 0.4, 0.4]);
        let _ = t.set_tint_alpha(0.75);
        assert_eq!(t, tint([0.4, 0.4, 0.4], 0.75));
    }

    /// `AnimBase::SetTintColor` (0x00A5D730): the colour held again is not handed on (the `JZ` at 0x00A5D74E to the
    /// return); nothing of the tint changes.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_an_unchanged_colour_is_not_handed_on() {
        let mut t = ObjectTint {
            rgb: [0.2, 0.3, 0.4],
            alpha: 0.5,
        };
        assert_eq!(t.anim_base_set_tint_color([0.2, 0.3, 0.4]), None);
        assert_eq!(
            t,
            ObjectTint {
                rgb: [0.2, 0.3, 0.4],
                alpha: 0.5
            }
        );
    }

    /// A colour differing in any one channel is kept (0x00A5D750-0x00A5D75E) and handed on through slot 0x10c.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_a_new_colour_is_kept_and_handed_on() {
        for rgb in [[0.9, 0.3, 0.4], [0.2, 0.9, 0.4], [0.2, 0.3, 0.9]] {
            let mut t = ObjectTint {
                rgb: [0.2, 0.3, 0.4],
                alpha: 0.5,
            };
            assert_eq!(t.anim_base_set_tint_color(rgb), Some([rgb[0], rgb[1], rgb[2], 0.5]));
            assert_eq!(t.rgb, rgb);
        }
    }

    /// The colour handed on replaces only the rgb: `Object::SetTintColor` (0x00546920) keeps the object's own alpha.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_keeps_the_objects_alpha() {
        let mut t = ObjectTint {
            rgb: [0.0; 3],
            alpha: 0.75,
        };
        assert_eq!(t.anim_base_set_tint_color([0.5, 0.5, 0.5]), Some([0.5, 0.5, 0.5, 0.75]));
        assert_eq!(t.alpha, 0.75);
    }

    /// Black (`Vector3::Zero`, level 0's colour) given to a lit model is a change, so the glow goes out; given again it
    /// is not handed on.
    #[test]
    fn anim_base_set_tint_color_0x00a5d730_black_puts_a_glow_out_once() {
        let mut t = ObjectTint {
            rgb: [0.0; 3],
            alpha: 1.0,
        };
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

    fn tint(rgb: [f32; 3], alpha: f32) -> ObjectTint {
        ObjectTint { rgb, alpha }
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
        let rgb = [0.5, 0.5, 0.5];
        assert_eq!(
            wield_set_tint_color(&mut body, &mut weapons, rgb),
            (Some([0.5, 0.5, 0.5, 1.0]), [None, Some([0.5, 0.5, 0.5, 1.0])])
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

    fn node(lo: Vec3, hi: Vec3, at: Vec3) -> NodeBox {
        NodeBox {
            bounds: Some((lo, hi)),
            world_translation: at,
        }
    }

    /// With no node that has a box, both corners are the out-parameters' initial zeros (0x0054922F).
    #[test]
    fn bounds_without_a_box_are_zero() {
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::new(5.0, 6.0, 7.0), &[]),
            (Vec3::ZERO, Vec3::ZERO)
        );
        let boxless = [NodeBox {
            bounds: None,
            world_translation: Vec3::new(1.0, 2.0, 3.0),
        }];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::new(5.0, 6.0, 7.0), &boxless),
            (Vec3::ZERO, Vec3::ZERO)
        );
    }

    /// Each box is moved by its node's translation and by minus the object's place: (box + translation) - place.
    #[test]
    fn bounds_move_each_box_by_its_translation_less_the_place() {
        let nodes = [node(
            Vec3::new(-1.0, -2.0, -3.0),
            Vec3::new(1.0, 2.0, 3.0),
            Vec3::new(10.0, 20.0, 30.0),
        )];
        let (min, max) = bounds_from_mesh_nodes(Vec3::new(4.0, 5.0, 6.0), &nodes);
        assert_eq!(min, Vec3::new(5.0, 13.0, 21.0));
        assert_eq!(max, Vec3::new(7.0, 17.0, 27.0));
    }

    /// The bounds are the per-axis union of the moved boxes: least min, greatest max, each axis on its own.
    #[test]
    fn bounds_are_the_union_of_the_moved_boxes() {
        let nodes = [
            node(
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(1.0, 1.0, 2.0),
                Vec3::new(10.0, 0.0, 0.0),
            ),
            node(
                Vec3::new(0.0, 0.0, 0.0),
                Vec3::new(1.0, 3.0, 1.0),
                Vec3::new(10.0, 0.0, 1.0),
            ),
            node(
                Vec3::new(-4.0, 0.0, 0.0),
                Vec3::new(0.0, 0.0, 5.0),
                Vec3::new(10.0, 0.0, 0.0),
            ),
        ];
        let (min, max) = bounds_from_mesh_nodes(Vec3::new(10.0, 0.0, 0.0), &nodes);
        assert_eq!(min, Vec3::new(-4.0, -1.0, 0.0));
        assert_eq!(max, Vec3::new(1.0, 3.0, 5.0));
    }

    /// A chunk's box is its stored corners as held (`MeshChunk::GetBounds` 0x0057E640 copies them, 0x0057E66A..0x0057E67F,
    /// with no compare and no arithmetic): a lone node at the object's place gives back exactly the two corners it
    /// stores, each in its own slot, even where the stored least corner lies beyond the stored most.
    #[test]
    fn bounds_of_a_lone_chunk_are_its_stored_corners_unchanged() {
        let stored_low = Vec3::new(-0.125, 0.3, -7.75);
        let stored_high = Vec3::new(2.5, 0.7, 11.0);
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &[node(stored_low, stored_high, Vec3::ZERO)]),
            (stored_low, stored_high)
        );
        // Not sorted, not normalised: the corners come through in the slots the chunk keeps them in.
        let crossed_low = Vec3::new(3.0, -1.0, 4.0);
        let crossed_high = Vec3::new(1.0, 2.0, -4.0);
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &[node(crossed_low, crossed_high, Vec3::ZERO)]),
            (crossed_low, crossed_high)
        );
    }

    /// A node with no box (its slot 0x84 answers no, 0x005492A2) adds nothing, wherever it stands.
    #[test]
    fn bounds_pass_over_a_node_without_a_box() {
        let nodes = [
            NodeBox {
                bounds: None,
                world_translation: Vec3::new(-99.0, -99.0, -99.0),
            },
            node(Vec3::new(1.0, 1.0, 1.0), Vec3::new(2.0, 2.0, 2.0), Vec3::ZERO),
            NodeBox {
                bounds: None,
                world_translation: Vec3::new(99.0, 99.0, 99.0),
            },
        ];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &nodes),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(2.0, 2.0, 2.0))
        );
    }

    /// The first node with a box sets both corners (0x0054931B): a box wholly away from the place is not stretched to the
    /// initial zeros, on either side.
    #[test]
    fn bounds_start_from_the_first_box_not_from_zero() {
        let above = [node(Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0), Vec3::ZERO)];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &above),
            (Vec3::new(1.0, 2.0, 3.0), Vec3::new(4.0, 5.0, 6.0))
        );
        let below = [node(
            Vec3::new(-6.0, -5.0, -4.0),
            Vec3::new(-3.0, -2.0, -1.0),
            Vec3::ZERO,
        )];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &below),
            (Vec3::new(-6.0, -5.0, -4.0), Vec3::new(-3.0, -2.0, -1.0))
        );
    }

    /// A held corner is replaced only by one strictly beyond it (0x005493DE, 0x0054946E): a tie keeps the held value
    /// (+0 against -0), a later NaN does not replace a number, and a held NaN stays.
    #[test]
    fn bounds_keep_the_held_corner_on_a_tie_or_nan() {
        // A -0 translation keeps each corner's sign through the place's sum (-0 + +0 would be +0, as on the x87).
        let zero_then_negative_zero = [
            node(Vec3::ZERO, Vec3::new(-0.0, -0.0, -0.0), Vec3::new(-0.0, -0.0, -0.0)),
            node(Vec3::new(-0.0, -0.0, -0.0), Vec3::ZERO, Vec3::new(-0.0, -0.0, -0.0)),
        ];
        let (min, max) = bounds_from_mesh_nodes(Vec3::ZERO, &zero_then_negative_zero);
        assert!(min.to_array().iter().all(|v| v.to_bits() == 0.0f32.to_bits()));
        assert!(max.to_array().iter().all(|v| v.to_bits() == (-0.0f32).to_bits()));

        let nan = f32::NAN;
        let number_then_nan = [
            node(Vec3::new(1.0, 1.0, 1.0), Vec3::new(2.0, 2.0, 2.0), Vec3::ZERO),
            node(Vec3::new(nan, nan, nan), Vec3::new(nan, nan, nan), Vec3::ZERO),
        ];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &number_then_nan),
            (Vec3::new(1.0, 1.0, 1.0), Vec3::new(2.0, 2.0, 2.0))
        );

        let nan_then_number = [
            node(Vec3::new(nan, nan, nan), Vec3::new(nan, nan, nan), Vec3::ZERO),
            node(Vec3::new(-5.0, -5.0, -5.0), Vec3::new(5.0, 5.0, 5.0), Vec3::ZERO),
        ];
        let (min, max) = bounds_from_mesh_nodes(Vec3::ZERO, &nan_then_number);
        assert!(min.to_array().iter().chain(max.to_array().iter()).all(|v| v.is_nan()));
    }

    /// Min and max fold apart, each from its own corner of each box: an inverted box is taken as given, no swap.
    #[test]
    fn bounds_fold_min_and_max_apart() {
        let inverted = [node(Vec3::new(3.0, 3.0, 3.0), Vec3::new(1.0, 1.0, 1.0), Vec3::ZERO)];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &inverted),
            (Vec3::new(3.0, 3.0, 3.0), Vec3::new(1.0, 1.0, 1.0))
        );
        let nodes = [
            node(Vec3::new(3.0, 3.0, 3.0), Vec3::new(1.0, 1.0, 1.0), Vec3::ZERO),
            node(Vec3::new(2.0, 2.0, 2.0), Vec3::new(0.0, 0.0, 0.0), Vec3::ZERO),
        ];
        assert_eq!(
            bounds_from_mesh_nodes(Vec3::ZERO, &nodes),
            (Vec3::new(2.0, 2.0, 2.0), Vec3::new(1.0, 1.0, 1.0))
        );
    }

    /// 0x005464C1, 0x005464CC: no effect given, nothing is removed and the material laid stays.
    #[test]
    fn remove_remote_material_without_an_effect_does_nothing() {
        let mut laid = Some(7);
        assert!(!remove_remote_material(&mut laid, None));
        assert_eq!(laid, Some(7));
    }

    /// 0x005464DA: nothing laid on the object, nothing is removed whatever the effect.
    #[test]
    fn remove_remote_material_with_nothing_laid_does_nothing() {
        let mut laid: Option<i32> = None;
        assert!(!remove_remote_material(&mut laid, Some(&7)));
        assert_eq!(laid, None);
    }

    /// 0x005464E6: the material laid is another effect's, it stays.
    #[test]
    fn remove_remote_material_of_another_effect_keeps_the_one_laid() {
        let mut laid = Some(7);
        assert!(!remove_remote_material(&mut laid, Some(&8)));
        assert_eq!(laid, Some(7));
    }

    /// 0x005465C4, 0x005465CE: the material laid is the effect's, the object's slot is cleared; the same effect asking
    /// again finds nothing laid.
    #[test]
    fn remove_remote_material_of_the_effect_laid_clears_the_slot() {
        let mut laid = Some(7);
        remove_remote_material(&mut laid, Some(&7));
        assert_eq!(laid, None);
        assert!(!remove_remote_material(&mut laid, Some(&7)));
        assert_eq!(laid, None);
    }

    /// The loop at 0x0054650F: the materials lose their decal only when the material laid is the effect's.
    #[test]
    fn remove_remote_material_takes_the_decal_off_only_for_the_effect_laid() {
        assert!(remove_remote_material(&mut Some(7), Some(&7)));
        assert!(!remove_remote_material(&mut Some(7), Some(&8)));
        assert!(!remove_remote_material(&mut None, Some(&7)));
        assert!(!remove_remote_material(&mut Some(7), None));
    }

    /// With `ApplyRemoteMaterial` (0x00546350), which lays over what is there: an earlier effect whose material was
    /// replaced takes nothing off when it goes, and the later one's stays until that one goes.
    #[test]
    fn remove_remote_material_by_a_replaced_effect_leaves_the_later_one() {
        let mut laid = Some(1);
        assert!(apply_remote_material(&mut laid, Some(2), true));
        assert!(!remove_remote_material(&mut laid, Some(&1)));
        assert_eq!(laid, Some(2));
        assert!(remove_remote_material(&mut laid, Some(&2)));
        assert_eq!(laid, None);
    }

    /// 0x0054637F: with no remote material nothing is laid, and the one laid stays.
    #[test]
    fn apply_remote_material_0x00546350_without_a_material_changes_nothing() {
        let mut laid = Some(1);
        assert!(!apply_remote_material(&mut laid, None, true));
        assert_eq!(laid, Some(1));
        let mut none: Option<u32> = None;
        assert!(!apply_remote_material(&mut none, None, true));
        assert_eq!(none, None);
    }

    /// 0x005463D4, 0x0054641F: no material of the object has `mml_tRMPDecal`, so the slot is not written; what was laid
    /// stays, and an empty slot stays empty.
    #[test]
    fn apply_remote_material_0x00546350_with_no_material_taking_the_decal_lays_nothing() {
        let mut laid = Some(1);
        assert!(!apply_remote_material(&mut laid, Some(2), false));
        assert_eq!(laid, Some(1));
        let mut none = None;
        assert!(!apply_remote_material(&mut none, Some(2), false));
        assert_eq!(none, None);
    }

    /// 0x0054645C: a material taking the decal has the object hold the remote material as the one laid.
    #[test]
    fn apply_remote_material_0x00546350_a_material_taking_the_decal_lays_it() {
        let mut laid = None;
        assert!(apply_remote_material(&mut laid, Some(7), true));
        assert_eq!(laid, Some(7));
    }

    /// No priority or sameness test: the new material replaces the one laid, and laying the same one again keeps it.
    #[test]
    fn apply_remote_material_0x00546350_lays_over_the_one_laid() {
        let mut laid = Some(1);
        assert!(apply_remote_material(&mut laid, Some(2), true));
        assert_eq!(laid, Some(2));
        assert!(apply_remote_material(&mut laid, Some(2), true));
        assert_eq!(laid, Some(2));
        assert!(!remove_remote_material(&mut laid, Some(&1)));
        assert!(remove_remote_material(&mut laid, Some(&2)));
        assert_eq!(laid, None);
    }

    /// A dependent of an owner: an object attach or not, of `child`.
    fn dependent(object_attach: bool, child: u32) -> Dependent<u32> {
        Dependent { object_attach, child }
    }

    /// 0x00549980, 0x00549988: with no child nothing is laid, whatever the dependents and the material given.
    #[test]
    fn on_object_attached_without_a_child_lays_nothing() {
        assert_eq!(
            on_object_attached::<u32, &str>(None, Some("rim"), &[dependent(true, 5)]),
            None
        );
        assert_eq!(on_object_attached::<u32, &str>(None, Some("rim"), &[]), None);
        assert_eq!(on_object_attached::<u32, &str>(None, None, &[dependent(true, 5)]), None);
    }

    /// 0x00549996: a child with no remote material lays nothing, though the owner's object attach holds it.
    #[test]
    fn on_object_attached_of_a_child_without_a_remote_material_lays_nothing() {
        assert_eq!(
            on_object_attached::<u32, &str>(Some(&5), None, &[dependent(true, 5)]),
            None
        );
    }

    /// 0x005499B9, 0x005499D2: no dependents, or none whose child is this one, lays nothing.
    #[test]
    fn on_object_attached_with_no_dependent_of_the_child_lays_nothing() {
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &[]), None);
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(true, 4), dependent(true, 6)]),
            None
        );
    }

    /// 0x005499CB: a dependent that is not an object attach (a node attach, the base kind) does not count, though it
    /// holds the child.
    #[test]
    fn on_object_attached_by_a_dependent_that_is_no_object_attach_lays_nothing() {
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &[dependent(false, 5)]), None);
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(false, 5), dependent(false, 5)]),
            None
        );
    }

    /// 0x005499ED: the child's own remote material is the one laid, wherever its object attach is on the list.
    #[test]
    fn on_object_attached_lays_the_childs_remote_material() {
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(true, 5)]),
            Some("rim")
        );
        let first = [dependent(true, 5), dependent(false, 5), dependent(true, 6)];
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &first), Some("rim"));
        let last = [dependent(true, 6), dependent(false, 5), dependent(true, 5)];
        assert_eq!(on_object_attached(Some(&5), Some("glow"), &last), Some("glow"));
        // Two object attaches of the child lay it all the same: the scan runs to the list's end (0x005499D9).
        let twice = [dependent(true, 5), dependent(true, 5)];
        assert_eq!(on_object_attached(Some(&5), Some("rim"), &twice), Some("rim"));
    }

    /// 0x005499CB and 0x005499D2 test one record: an object attach of another child and a dependent of this child
    /// that is no object attach do not add up.
    #[test]
    fn on_object_attached_needs_both_on_one_dependent() {
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(true, 6), dependent(false, 5)]),
            None
        );
        assert_eq!(
            on_object_attached(Some(&5), Some("rim"), &[dependent(false, 5), dependent(true, 6)]),
            None
        );
    }

    /// 0x00568CAD: with a parent and a child, the parent is told of that child, each the dependency's own.
    #[test]
    fn on_attached_tells_the_parent_of_the_child() {
        assert_eq!(on_attached(Some("owner"), Some(5)), Some(("owner", 5)));
        assert_eq!(on_attached(Some(3), Some(9)), Some((3, 9)));
        assert_eq!(on_attached(Some(9), Some(3)), Some((9, 3)));
    }

    /// 0x00568C95: with no parent nobody is told, whatever the child.
    #[test]
    fn on_attached_without_a_parent_tells_nobody() {
        assert_eq!(on_attached::<&str, u32>(None, Some(5)), None);
        assert_eq!(on_attached::<&str, u32>(None, None), None);
    }

    /// 0x00568C9C: with a parent and no child nobody is told.
    #[test]
    fn on_attached_without_a_child_tells_nobody() {
        assert_eq!(on_attached::<&str, u32>(Some("owner"), None), None);
    }

    /// The function tests nothing but the two pointers: the parent is told of a child with no remote material or one
    /// no object attach of its list holds, and it is `OnObjectAttached` (0x00549970), told, that lays or does not.
    #[test]
    fn on_attached_leaves_the_laying_to_on_object_attached() {
        let told = |remote: Option<&'static str>, dependents: &[Dependent<u32>]| {
            let (parent, child) = on_attached(Some("owner"), Some(5)).expect("both are there");
            assert_eq!(parent, "owner");
            on_object_attached(Some(&child), remote, dependents)
        };
        assert_eq!(told(Some("rim"), &[dependent(true, 5)]), Some("rim"));
        assert_eq!(told(None, &[dependent(true, 5)]), None);
        assert_eq!(told(Some("rim"), &[dependent(false, 5)]), None);
        assert_eq!(told(Some("rim"), &[dependent(true, 6)]), None);
        assert_eq!(told(Some("rim"), &[]), None);
    }

    /// With `ApplyRemoteMaterial` (0x00546350) and `RemoveRemoteMaterial` (0x00546490): there is no Priority test, so
    /// an attach lays over the material laid; the effect replaced then takes nothing off, and the one attached does.
    #[test]
    fn on_object_attached_lays_over_the_material_laid() {
        let mut laid = Some(1);
        let remote = on_object_attached(Some(&5), Some(2), &[dependent(true, 5)]);
        assert!(apply_remote_material(&mut laid, remote, true));
        assert_eq!(laid, Some(2));
        assert!(!remove_remote_material(&mut laid, Some(&1)));
        assert!(remove_remote_material(&mut laid, Some(&2)));
        assert_eq!(laid, None);
        // An attach that lays nothing leaves the one laid.
        let mut kept = Some(1);
        let remote = on_object_attached(Some(&5), Some(2), &[dependent(false, 5)]);
        assert!(!apply_remote_material(&mut kept, remote, true));
        assert_eq!(kept, Some(1));
    }

    /// 0x0079D447, 0x0079D45A: an effect with no crust target and no owner that is a game object with a model (none,
    /// or an area) is added to the scene shown (0x0079D41D).
    #[test]
    fn add_effect_to_scene_without_target_or_owner_takes_the_scene_shown() {
        assert_eq!(add_effect_to_scene(Some(1), None, None), Some(1));
    }

    /// 0x0079D438: a crust target's scene is the one taken, whatever is shown and wherever the owner is.
    #[test]
    fn add_effect_to_scene_takes_the_crust_targets_scene_over_every_other() {
        assert_eq!(add_effect_to_scene(Some(1), Some(Some(2)), Some(Some(3))), Some(2));
        assert_eq!(add_effect_to_scene(Some(1), Some(Some(2)), None), Some(2));
        assert_eq!(add_effect_to_scene(None, Some(Some(2)), None), Some(2));
    }

    /// 0x0079D43A-0x0079D43C: a crust target in no scene leaves the effect in none; the jump passes the owner's
    /// branch and the shown scene is already written over.
    #[test]
    fn add_effect_to_scene_with_a_crust_target_in_no_scene_adds_to_none() {
        assert_eq!(add_effect_to_scene(Some(1), Some(None), Some(Some(3))), None);
        assert_eq!(add_effect_to_scene(Some(1), Some(None), None), None);
    }

    /// 0x0079D482, 0x0079D49D: with no crust target, the owner's model's scene is taken, not the one shown.
    #[test]
    fn add_effect_to_scene_takes_the_owners_scene_over_the_one_shown() {
        assert_eq!(add_effect_to_scene(Some(1), None, Some(Some(3))), Some(3));
        assert_eq!(add_effect_to_scene(None, None, Some(Some(3))), Some(3));
    }

    /// 0x0079D487, 0x0079D49D: an owner whose model is in no scene leaves the effect in none, though a scene is shown.
    #[test]
    fn add_effect_to_scene_with_an_owner_in_no_scene_adds_to_none() {
        assert_eq!(add_effect_to_scene(Some(1), None, Some(None)), None);
    }

    /// 0x0079D4A4-0x0079D4BD: with no scene shown and none from a target or an owner the effect is not added.
    #[test]
    fn add_effect_to_scene_with_no_scene_at_all_adds_to_none() {
        assert_eq!(add_effect_to_scene::<u32>(None, None, None), None);
    }

    /// A model's box for the `SetUniformScale` tests: its least and greatest corners, each a point (w = 1).
    const MODEL_BOX: ([f32; 4], [f32; 4]) = ([-1.0, -2.0, -4.0, 1.0], [1.0, 3.0, 5.0, 1.0]);

    /// 0x00545345, 0x0054534E: a scale equal to the one held leaves the function at once: the scale stays and no box is
    /// made.
    #[test]
    fn set_uniform_scale_0x00545330_does_nothing_for_the_scale_held() {
        let mut held = 2.5;
        assert_eq!(set_uniform_scale(&mut held, 2.5, MODEL_BOX), None);
        assert_eq!(held, 2.5);
    }

    /// 0x00545357: a scale other than the one held is stored as the object's.
    #[test]
    fn set_uniform_scale_0x00545330_holds_a_different_scale() {
        let mut held = 2.5;
        assert!(set_uniform_scale(&mut held, 0.5, MODEL_BOX).is_some());
        assert_eq!(held, 0.5);
    }

    /// 0x005453C8, 0x0054546F: the object's box is the model's, x, y and z of each corner times the scale: the least
    /// corner (the model's +0xE0) to +0x138 and the greatest (+0xF0) to +0x148.
    #[test]
    fn set_uniform_scale_0x00545330_scales_the_models_box() {
        let mut held = NEW_OBJECT_SCALE;
        let made = set_uniform_scale(&mut held, 2.0, MODEL_BOX);
        assert_eq!(made, Some(([-2.0, -4.0, -8.0, 1.0], [2.0, 6.0, 10.0, 1.0])));
    }

    /// The box is read from the model each time (0x00545361, 0x00545408), not from the object's own: two scales one
    /// after the other give the model's box times the last, not times their product.
    #[test]
    fn set_uniform_scale_0x00545330_makes_the_box_from_the_model_each_time() {
        let mut held = NEW_OBJECT_SCALE;
        set_uniform_scale(&mut held, 2.0, MODEL_BOX);
        let made = set_uniform_scale(&mut held, 4.0, MODEL_BOX);
        assert_eq!(made, Some(([-4.0, -8.0, -16.0, 1.0], [4.0, 12.0, 20.0, 1.0])));
        assert_eq!(held, 4.0);
    }

    /// 0x005453BD, 0x00545464: a corner's w is multiplied by 1, not by the scale, and the corner is then put over its w
    /// (`NormalizeW` 0x004D4650 at 0x005453F0 and 0x00545497): a w of 2 halves the scaled corner and comes out 1.
    #[test]
    fn set_uniform_scale_0x00545330_keeps_w_from_the_scale_and_divides_by_it() {
        let mut held = NEW_OBJECT_SCALE;
        let made = set_uniform_scale(&mut held, 4.0, ([-1.0, -2.0, -4.0, 2.0], [1.0, 3.0, 5.0, 2.0]));
        assert_eq!(made, Some(([-2.0, -4.0, -8.0, 1.0], [2.0, 6.0, 10.0, 1.0])));
    }

    /// With `NormalizeW` (0x004D4650): a corner whose w is 0 is not divided (the compare with the 0 at 0x00B190A4), so
    /// it comes out scaled with its w still 0.
    #[test]
    fn set_uniform_scale_0x00545330_leaves_a_corner_of_no_w_undivided() {
        let mut held = NEW_OBJECT_SCALE;
        let made = set_uniform_scale(&mut held, 2.0, ([-1.0, -2.0, -4.0, 0.0], [1.0, 3.0, 5.0, 0.0]));
        assert_eq!(made, Some(([-2.0, -4.0, -8.0, 0.0], [2.0, 6.0, 10.0, 0.0])));
    }

    /// An object is made with scale 1 (`Object::Object`'s store at 0x0054FA49): setting 1 on a new object is the
    /// unchanged case, and any other scale is a change.
    #[test]
    fn set_uniform_scale_0x00545330_on_a_new_object() {
        let mut held = NEW_OBJECT_SCALE;
        assert_eq!(set_uniform_scale(&mut held, 1.0, MODEL_BOX), None);
        assert_eq!(held, 1.0);
        assert!(set_uniform_scale(&mut held, 1.5, MODEL_BOX).is_some());
        assert_eq!(held, 1.5);
    }

    /// 0x0054534E: an unordered compare is not the equal one, so a NaN scale is stored and the box made again, and once
    /// more when a NaN is given to an object that holds one.
    #[test]
    fn set_uniform_scale_0x00545330_takes_a_nan_as_a_change() {
        let mut held = NEW_OBJECT_SCALE;
        let made = set_uniform_scale(&mut held, f32::NAN, MODEL_BOX).expect("a change");
        assert!(held.is_nan());
        assert!(made.0[0].is_nan() && made.1[0].is_nan());
        assert!(set_uniform_scale(&mut held, f32::NAN, MODEL_BOX).is_some());
    }

    /// 0x005459F9: a name equal to the one held leaves it as it was and tells no node, mesh or not.
    #[test]
    fn set_texture_variant_0x005459e0_an_equal_name_changes_nothing() {
        let mut variant = "Inst_0".to_owned();
        assert!(set_texture_variant(&mut variant, "Inst_0", &[true, false, true]).is_empty());
        assert_eq!(variant, "Inst_0");
    }

    /// 0x0054FB9B: a new object's variant is empty, so an empty name tells no node and any other is a change.
    #[test]
    fn set_texture_variant_0x005459e0_on_a_new_object() {
        let mut variant = String::new();
        assert!(set_texture_variant(&mut variant, "", &[true, true]).is_empty());
        assert_eq!(variant, "");
        assert_eq!(set_texture_variant(&mut variant, "Inst_0", &[true, true]), [0, 1]);
        assert_eq!(variant, "Inst_0");
    }

    /// FUN_004c0e50 at 0x005459F2 compares exactly: a name of another case is a change.
    #[test]
    fn set_texture_variant_0x005459e0_compares_with_case() {
        let mut variant = "Inst_0".to_owned();
        assert_eq!(set_texture_variant(&mut variant, "inst_0", &[true]), [0]);
        assert_eq!(variant, "inst_0");
    }

    /// 0x00545A02: a changed name is held, so the same name again is no change; an empty name after one is a change.
    #[test]
    fn set_texture_variant_0x005459e0_holds_a_changed_name() {
        let mut variant = String::new();
        assert_eq!(set_texture_variant(&mut variant, "a", &[true]), [0]);
        assert_eq!(variant, "a");
        assert!(set_texture_variant(&mut variant, "a", &[true]).is_empty());
        assert_eq!(set_texture_variant(&mut variant, "b", &[true]), [0]);
        assert_eq!(variant, "b");
        assert_eq!(set_texture_variant(&mut variant, "", &[true]), [0]);
        assert_eq!(variant, "");
    }

    /// 0x00545A4B: only mesh nodes are told; the name is held even with no mesh node (or no node, 0x00545A1E).
    #[test]
    fn set_texture_variant_0x005459e0_tells_mesh_nodes_only() {
        let mut variant = String::new();
        assert_eq!(
            set_texture_variant(&mut variant, "a", &[false, true, false, true]),
            [1, 3]
        );
        let mut variant = String::new();
        assert!(set_texture_variant(&mut variant, "b", &[false, false]).is_empty());
        assert_eq!(variant, "b");
        let mut variant = String::new();
        assert!(set_texture_variant(&mut variant, "c", &[]).is_empty());
        assert_eq!(variant, "c");
    }

    /// 0x00545A20 to 0x00545A84: the mesh nodes are told first to last, each once.
    #[test]
    fn set_texture_variant_0x005459e0_tells_in_list_order_once_each() {
        let mut variant = String::new();
        assert_eq!(set_texture_variant(&mut variant, "a", &[true; 4]), [0, 1, 2, 3]);
    }

    /// A zero scale is a scale like another: the box closes on the object's origin, its corners' w still 1.
    #[test]
    fn set_uniform_scale_0x00545330_takes_a_scale_of_zero() {
        let mut held = NEW_OBJECT_SCALE;
        let made = set_uniform_scale(&mut held, 0.0, MODEL_BOX);
        assert_eq!(made, Some(([0.0, 0.0, 0.0, 1.0], [0.0, 0.0, 0.0, 1.0])));
        assert_eq!(held, 0.0);
    }

    /// An object at rest: its place and turn as last left, scale 1.
    fn resting() -> ObjectPlacement {
        ObjectPlacement {
            place: [1.0, 2.0, 3.0, 1.0],
            last_place: [1.0, 2.0, 3.0, 1.0],
            orientation: Quat::IDENTITY,
            last_orientation: Quat::IDENTITY,
            scale: 1.0,
        }
    }

    const ALL_DIRTY: TransformDirty = TransformDirty {
        moved: true,
        pending: true,
        forced: true,
    };

    /// Answers that count how many were taken, as the exe's calls of each dependency's update.
    fn counted<'a>(answers: &'a [bool], asked: &'a std::cell::Cell<usize>) -> impl Iterator<Item = bool> + 'a {
        answers.iter().map(move |&a| {
            asked.set(asked.get() + 1);
            a
        })
    }

    /// Object::UpdateTransforms 0x00548ED0: flag 2 leaves at once with 0 (0x00548EF4): no byte changes and no
    /// dependency is asked, whatever else the word holds.
    #[test]
    fn update_transforms_0x00548ed0_a_suppressed_object_is_not_touched() {
        for flags in [SUPPRESSED, SHOWN | SUPPRESSED, SUPPRESSED | VISIBLE | PROXY_ONLY] {
            let mut dirty = ALL_DIRTY;
            let asked = std::cell::Cell::new(0);
            let made = update_transforms(flags, &mut dirty, counted(&[true, true], &asked), &resting());
            assert_eq!(made, None);
            assert_eq!(dirty, ALL_DIRTY);
            assert_eq!(asked.get(), 0);
        }
    }

    /// 0x00548ED0: with the pending byte clear (0x00548F03) nothing is made, no dependency is asked and the other two
    /// bytes stay.
    #[test]
    fn update_transforms_0x00548ed0_nothing_is_made_with_no_update_pending() {
        let before = TransformDirty {
            moved: true,
            pending: false,
            forced: true,
        };
        let mut dirty = before;
        let asked = std::cell::Cell::new(0);
        let made = update_transforms(SHOWN, &mut dirty, counted(&[true], &asked), &resting());
        assert_eq!(made, None);
        assert_eq!(dirty, before);
        assert_eq!(asked.get(), 0);
    }

    /// 0x00548ED0: the loop at 0x00548F36 calls every dependency and ORs the answers; one yes does not end it.
    #[test]
    fn update_transforms_0x00548ed0_every_dependency_is_asked() {
        for answers in [[true, false, false], [false, false, true], [false, false, false]] {
            let mut dirty = TransformDirty {
                pending: true,
                ..Default::default()
            };
            let asked = std::cell::Cell::new(0);
            let made = update_transforms(SHOWN, &mut dirty, counted(&answers, &asked), &resting());
            assert_eq!(asked.get(), 3);
            assert_eq!(made.is_some(), answers.contains(&true));
        }
    }

    /// 0x00548ED0: pending with nothing changed, not forced (0x00548F55) and not moved (0x00548F5E): the pending byte is
    /// cleared (0x00548F67) and the answer is 0.
    #[test]
    fn update_transforms_0x00548ed0_an_idle_pending_update_is_taken_off() {
        let mut dirty = TransformDirty {
            pending: true,
            ..Default::default()
        };
        assert_eq!(update_transforms(0, &mut dirty, [false, false], &resting()), None);
        assert_eq!(dirty, TransformDirty::default());
        let mut dirty = TransformDirty {
            pending: true,
            ..Default::default()
        };
        assert_eq!(update_transforms(0, &mut dirty, [], &resting()), None);
        assert!(!dirty.pending);
    }

    /// 0x00548ED0: a changed dependency (0x00548F53), the forced byte (0x00548F5C) or the moved byte (0x00548F65), each
    /// alone with an update pending, makes the tree: the answer is 1 (0x00548F81).
    #[test]
    fn update_transforms_0x00548ed0_each_cause_alone_makes_the_tree() {
        let pending = TransformDirty {
            pending: true,
            ..Default::default()
        };
        let mut dirty = pending;
        assert!(update_transforms(SHOWN, &mut dirty, [true], &resting()).is_some());
        let mut dirty = TransformDirty {
            forced: true,
            ..pending
        };
        assert!(update_transforms(SHOWN, &mut dirty, [false], &resting()).is_some());
        let mut dirty = TransformDirty { moved: true, ..pending };
        assert!(update_transforms(SHOWN, &mut dirty, [], &resting()).is_some());
    }

    /// 0x00548ED0: a made tree clears pending and moved (0x0054902F, 0x00549036) and leaves forced. So a moved object is
    /// made once, and a forced one again whenever an update is pending.
    #[test]
    fn update_transforms_0x00548ed0_a_made_tree_clears_pending_and_moved_but_not_forced() {
        let mut dirty = TransformDirty {
            moved: true,
            pending: true,
            forced: false,
        };
        assert!(update_transforms(SHOWN, &mut dirty, [], &resting()).is_some());
        assert_eq!(dirty, TransformDirty::default());
        assert_eq!(
            update_transforms(SHOWN, &mut dirty, [true], &resting()),
            None,
            "nothing pending"
        );

        let mut dirty = ALL_DIRTY;
        assert!(update_transforms(SHOWN, &mut dirty, [], &resting()).is_some());
        assert_eq!(
            dirty,
            TransformDirty {
                moved: false,
                pending: false,
                forced: true
            }
        );
        dirty.pending = true;
        assert!(update_transforms(SHOWN, &mut dirty, [false], &resting()).is_some());
        assert!(dirty.forced);
    }

    /// 0x00548ED0: the place against the one last left (NotEqualsHomogeneous 0x004D4930, called at 0x00548F86): both over
    /// their w first, so one point at two w's is equal; another point, or a NaN (the unordered JP at 0x004D48E3),
    /// differs and SetPlace is run (0x00548F9C).
    #[test]
    fn update_transforms_0x00548ed0_a_place_not_as_last_left_is_set_again() {
        let made = |place, last_place| {
            let mut dirty = ALL_DIRTY;
            let at = ObjectPlacement {
                place,
                last_place,
                ..resting()
            };
            update_transforms(SHOWN, &mut dirty, [], &at).expect("made").set_place
        };
        assert!(!made([1.0, 2.0, 3.0, 1.0], [1.0, 2.0, 3.0, 1.0]));
        assert!(
            !made([2.0, 4.0, 6.0, 2.0], [1.0, 2.0, 3.0, 1.0]),
            "one point at two w's"
        );
        assert!(made([1.0, 2.0, 3.5, 1.0], [1.0, 2.0, 3.0, 1.0]));
        assert!(made([1.0, 2.0, 3.0, 2.0], [1.0, 2.0, 3.0, 1.0]), "half the point");
        assert!(made([f32::NAN, 2.0, 3.0, 1.0], [f32::NAN, 2.0, 3.0, 1.0]), "unordered");
    }

    /// 0x00548ED0: the turn against the one last left (NotEquals4 0x004CB390, called at 0x00548FAC): any of the four
    /// floats differing runs SetOrientation (0x00548FC2), and the place's compare is its own.
    #[test]
    fn update_transforms_0x00548ed0_a_turn_not_as_last_left_is_set_again() {
        let made = |orientation, last_orientation| {
            let mut dirty = ALL_DIRTY;
            let at = ObjectPlacement {
                orientation,
                last_orientation,
                ..resting()
            };
            update_transforms(SHOWN, &mut dirty, [], &at).expect("made")
        };
        let same = made(Quat::IDENTITY, Quat::IDENTITY);
        assert!(!same.set_orientation && !same.set_place);
        for last in [
            Quat::from_xyzw(0.5, 0.0, 0.0, 1.0),
            Quat::from_xyzw(0.0, 0.5, 0.0, 1.0),
            Quat::from_xyzw(0.0, 0.0, 0.5, 1.0),
            Quat::from_xyzw(0.0, 0.0, 0.0, 0.5),
        ] {
            let turned = made(Quat::IDENTITY, last);
            assert!(turned.set_orientation);
            assert!(!turned.set_place);
        }
    }

    /// 0x00548ED0: the matrix is FromQuaternionTranslationScale (0x00548FE5) of the turn, the place and the scale at
    /// +0x58 on all three axes: +x doubled, turned onto +y, then moved to the place.
    #[test]
    fn update_transforms_0x00548ed0_the_world_matrix_scales_turns_then_places() {
        let quarter = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let at = ObjectPlacement {
            place: [10.0, 20.0, 30.0, 1.0],
            last_place: [10.0, 20.0, 30.0, 1.0],
            orientation: quarter,
            last_orientation: quarter,
            scale: 2.0,
        };
        let mut dirty = ALL_DIRTY;
        let world = update_transforms(SHOWN, &mut dirty, [], &at).expect("made").world;
        assert!((world.transform_point(Vec3::X) - Vec3::new(10.0, 22.0, 30.0)).length() < 1e-4);
        assert!((world.transform_vector(Vec3::new(0.0, 1.0, 0.0)) - Vec3::new(-2.0, 0.0, 0.0)).length() < 1e-4);
        assert!((world.transform_vector(Vec3::new(0.0, 0.0, 1.0)) - Vec3::new(0.0, 0.0, 2.0)).length() < 1e-4);
        assert_eq!(world.rows[3], [0.0, 0.0, 0.0, 1.0]);
    }

    /// 0x00548ED0: the matrix builder copies the place's x, y and z as they stand (0x004D3F58 to 0x004D3F66): a place
    /// with a w of 2 is not halved in the matrix, though its compare is over the w.
    #[test]
    fn update_transforms_0x00548ed0_the_matrix_takes_the_place_undivided() {
        let at = ObjectPlacement {
            place: [2.0, 4.0, 6.0, 2.0],
            last_place: [1.0, 2.0, 3.0, 1.0],
            ..resting()
        };
        let mut dirty = ALL_DIRTY;
        let made = update_transforms(SHOWN, &mut dirty, [], &at).expect("made");
        assert_eq!(made.world.translation(), Vec3::new(2.0, 4.0, 6.0));
        assert!(!made.set_place);
    }

    /// 0x00548ED0: the compares and the matrix sit past 0x00548F73, which only a made tree reaches: a place and turn
    /// that differ give nothing on the paths that answer 0.
    #[test]
    fn update_transforms_0x00548ed0_no_path_answering_zero_gives_a_matrix() {
        let off = ObjectPlacement {
            place: [9.0, 9.0, 9.0, 1.0],
            orientation: Quat::from_rotation_z(1.0),
            ..resting()
        };
        let mut dirty = ALL_DIRTY;
        assert_eq!(update_transforms(SUPPRESSED, &mut dirty, [true], &off), None);
        let mut dirty = TransformDirty {
            pending: false,
            ..ALL_DIRTY
        };
        assert_eq!(update_transforms(SHOWN, &mut dirty, [true], &off), None);
        let mut dirty = TransformDirty {
            pending: true,
            ..Default::default()
        };
        assert_eq!(update_transforms(SHOWN, &mut dirty, [false], &off), None);
    }
}
