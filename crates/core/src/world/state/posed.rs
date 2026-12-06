//! What the presentation hands back to the rules: where an object's model was last posed. The game's rules ask the
//! model for a node's world place (`Object::FindCrustHookNode`, slot 0x7C; the `head` node; `Prop01`; the node named
//! "root") and the model's own rotation (the object's slot 0x10); in Paragon the model is drawn by the app, so the
//! app's performer writes these each frame for every object it poses, a creature's and a placeable's alike
//! (crates/paragon/src/scripting/performer/places.rs), and the rules read them here. It is the one place the
//! presentation gives the rules a value.

use crate::math::{Quat, Vec3};

/// An object's model as the app last posed it, in the game's space; empty (each part none) for an object the app has
/// not posed or whose model has no such node.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Posed {
    /// Where its model's crust nodes are, by `MMHNodeCrustHookID`, in the order the model has them (the first of an id
    /// is the node the engine finds, `0x00547D20`): the animated nodes' world positions. The melee rings 1 to 9 are
    /// centred on them (melee_ring.rs, DAOLib dev/TURN_BASED.md), a projectile aims at its target's
    /// ([`crate::game::cast::get_target_hook_node`]) and a placeable is struck at its hook 1
    /// ([`crate::game::combat::attack::line_of_sight::placeable_strike_point`]).
    pub crust_nodes: Vec<(i32, Vec3)>,
    /// The world rotation of each of [`Self::crust_nodes`] (x, y, z, w; the node's slot 0xC, as `GetModelEyePlacement`
    /// 0x006CA450 reads the hook's), in the same order; empty where the app gave none (each is then no turn).
    pub crust_turns: Vec<Quat>,
    /// The model's own world rotation (the object's slot 0x10, which `GetModelEyePlacement` hands out as the eyes'
    /// orientation); none where the app gave none (no turn).
    pub model_turn: Option<Quat>,
    /// Where its model's node `Prop01` (the right hand) is and its world rotation (x, y, z, w): where a plain ranged
    /// attack's arrow is held, and the place and turn it leaves with (0x007E80E0, DAOLib dev/COMBAT.md:149,
    /// [`crate::game::combat::projectile::Flying::held_in`]); none where it has no such node.
    pub prop01: Option<(Vec3, Quat)>,
    /// How far its model's node `head` is above the model's own z (slot 0x1B0, 0x006A1A30 with 1; the attack's sight
    /// test raises each end by it, 0x0067C750); none with no model or no such node (then 1.75 m).
    pub head: Option<f32>,
    /// Where its model's node named "root" is (the node's slots 8 and 0xC asked with the identity: its world place and
    /// rotation, x, y, z, w), none with no model or no such node. The sync-align's record keeps the node
    /// (`UpdateRecord` 0x007C17C0's `FindRootNodeByName`) and `AdjustRootMotion` (0x007C1B70) reads its place.
    pub root_node: Option<(Vec3, Quat)>,
}
