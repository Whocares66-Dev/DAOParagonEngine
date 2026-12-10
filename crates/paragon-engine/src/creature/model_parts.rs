//! What level.rs marks on a creature's model nodes for the effects that play on it: a node's crust hook, and a part's
//! physics file; read by render/vfx, the scripting that holds a projectile at a hook and the camera fade.

use bevy::prelude::*;

/// A crust hook of a creature's model: its MMHNodeCrustHookID (crusts.gda's ids: 1 Default,
/// 2 Right Cast, 3 Left Cast, 4 Root, 5 Head ...), set where level.rs spawns the node.
#[derive(Component, Clone, Copy, Debug)]
#[component(storage = "SparseSet")]
pub struct CrustHook(pub u8);

/// A model part's physics file (`<model>.phy`), where level.rs spawns the part: what an effect's emitters with an
/// attachment ("emat") are born on is the shapes of the owner's parts (`bind_shapes`; lib-agent-2's emat notes,
/// 0x0054DD80). `scope` is the entity whose descendants are the part's nodes; `order` the part's place in the
/// merge (a later part's shapes replace an earlier part's under the same bone, 0x00571670); `item` a weapon or shield,
/// an object of its own, not in its wielder's list.
#[derive(Component, Clone, Debug)]
pub struct PhysicsPart {
    pub model: String,
    pub scope: Entity,
    pub order: u32,
    pub item: bool,
}
