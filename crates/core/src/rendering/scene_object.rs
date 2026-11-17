//! The rules of the renderer's scene object (`GraphicsStructures::Object`, 0x310 bytes) and its nodes that need no engine,
//! read in the GOG exe (DAOLib dev/SCENE.md for the layout): what a change of the object's flag bits does to its nodes,
//! how its tint is made of a colour and an alpha, and its bounds from its mesh nodes. Paragon's Bevy side draws; these are
//! the rules it follows.
//!
//! - `Object::SetFlagBits` (0x00549640) changes the flag word (+0x3C; SCENE.md's +0x260 of the
//!   interface) and calls `OnFlagsChanged` (0x005489A0) with the old word, always.
//! - `OnFlagsChanged`: when flag 1 or flag 2 differs from before, every renderable node (the vector at +0x64) has its flag
//!   0x200 cleared when the object has 1 and not 2, set otherwise, and a node whose word changed has Umbra's properties
//!   synced (`IRenderableNode::SyncUmbraProperties` 0x0053AD40); then the object's Umbra proxy visibility is synced
//!   (`SyncUmbraProxyVisibility` 0x00543B40). Else when flag 0x4000 differs, only the proxy is synced.
//! - `Object::SetTintColor` (0x00546920) and `SetTintAlpha` (0x00546970) each build a four-float tint from the one given and
//!   the other half of the object's own, and hand it to `ApplyTintColor` (0x005452C0) for every mesh node.
//! - `Object::ComputeBoundsFromMeshNodes` (0x00549140): the box of the mesh nodes that have bounds, each box moved by its
//!   node's world translation and by minus the object's place; none gives zeros.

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
/// How far `ISceneInstance::ObjectLacksFlag0x100` (0x00537F90) shifts the flag word down: the `SHR EAX, 0x8` at
/// 0x00537F9E.
const FLAG_0X100_SHIFT: u32 = 8;
/// The bit of the shifted word it keeps: the `AND AL, 0x1` at 0x00537FA3.
const FLAG_0X100_LOW_BIT: u32 = 1;
/// The object's flag 0x100: the bit `ObjectLacksFlag0x100` (0x00537F90) tests, the word's bit 8 (its shift at 0x00537F9E
/// and mask at 0x00537FA3).
pub const FLAG_0X100: u32 = FLAG_0X100_LOW_BIT << FLAG_0X100_SHIFT;
/// The object's flag 0x2000: its animation is timed by the animation manager's real clock, which goes on while the game is
/// paused (`GetFrameDelta` 0x005502D0: the word shifted down 13 at 0x005502E3 and inverted at 0x005502E6 is the `game`
/// argument of `AnimationManager::GetFrameDelta` 0x00810340). An effect's PauseAnimate row sets it (0x007EA9CA).
pub const PAUSE_ANIMATE: u32 = 0x2000;
/// The object's own animation speed (+0x2E8, a double) as its constructor leaves it: the `FLD1` at 0x0054FD5C. Only
/// `Object::SetAnimationSpeed` (0x0054F830) writes it otherwise, and no function of the exe calls that (the effects
/// holder's slot 0x58 on a creature is `CCCreature::SetMovementSpeedMultiplier` 0x006A3700, which writes the movement
/// controller's speed multiplier).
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

/// An object's flag word.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ObjectFlags(pub u32);

impl ObjectFlags {
    /// `GraphicsStructures::Object::GetFlags` (0x0054F850): the whole flag word, as it stands (the same word `SetFlagBits`
    /// and `ClearFlagBits` change).
    pub const fn get_flags(&self) -> u32 {
        self.0
    }

    /// `SetFlagBits` (0x00549640): the bits on, and what to do (always asked, as the exe calls it whether or not the word
    /// changed; the answer is then empty).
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

/// The object's flag 0x10000: a world bounding sphere made from its box is held
/// (`GetWorldBoundingSphere`, the `TEST ..., 0x10000` at 0x0054576C). The flag a prop-class mesh gives its
/// object (the light manager's `prop`).
pub const KEEPS_SPHERE: u32 = 0x1_0000;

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
}
