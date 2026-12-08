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

mod appearance;
mod bounds;
mod flags;

pub use appearance::{ObjectTint, set_texture_variant};
pub use bounds::{BAKED_STATIC, KEEPS_SPHERE, NodeBox, ObjectBounds, ROOT_BONE, SPHERE_HELD, bounds_from_mesh_nodes};
pub use flags::{
    ANIMATION_SPEED, FLAG_0X100, FlagsChanged, ObjectFlags, PAUSE_ANIMATE, PROXY_ONLY, SHOWN, SUPPRESSED, VISIBLE,
    frame_delta, on_flags_changed,
};
