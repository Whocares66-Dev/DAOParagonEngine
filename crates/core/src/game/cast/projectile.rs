//! Where a cast's projectile flies to: hook-node lookup with CrustHook1 fallback (`CProjectile::GetTargetHookNode`
//! 0x007E6F00, `CProjectile::GetDestination` 0x007E7120).

use crate::math::Vec3;
use crate::world::World;

/// The height above the feet a projectile flies at (not read).
pub(crate) const PROJECTILE_HEIGHT: f32 = 1.4;

/// The crust hook a projectile's aim falls back to when the target's model lacks the projectile's own
/// (`GetTargetHookNode` 0x007E6F00 stores it at 0x007E6F4A and looks again, 0x007E6F59): CrustHook1.
pub(crate) const FALLBACK_TARGET_HOOK: u32 = 1;

/// The node of its target a projectile aims at (`CProjectile::GetTargetHookNode` 0x007E6F00): the target's crust node
/// of the projectile's own hook (`hook`, +0x4A8, 0x007E6F38), where the host last posed it. A model without that hook
/// makes the projectile's hook [`FALLBACK_TARGET_HOOK`] for good (0x007E6F4A), found or not, and that node is the
/// answer (0x007E6F5D), so later reads ask hook 1 first. None, the hook left as it was, where the target is gone
/// (0x007E6F1A) or has no model (0x007E6F29, 0x007E6F34): Paragon's is a target the host has posed no node of.
pub(crate) fn get_target_hook_node(world: &World, target: u32, hook: &mut u32) -> Option<Vec3> {
    let nodes = &world.model_state(target)?.posed.crust_nodes;
    if nodes.is_empty() {
        return None;
    }
    let node = |wanted: u32| {
        nodes
            .iter()
            .find(|(id, _)| u32::try_from(*id) == Ok(wanted))
            .map(|(_, at)| *at)
    };
    node(*hook).or_else(|| {
        *hook = FALLBACK_TARGET_HOOK;
        node(FALLBACK_TARGET_HOOK)
    })
}

/// Where a projectile flies to (`CProjectile::GetDestination` 0x007E7120), one rule for every projectile: the point it
/// keeps (`point`, +0x4E0) with no target (+0x4C0 is -1, 0x007E7151); with one, the place of the target's hook node
/// ([`get_target_hook_node`], 0x007E7153, which may change `hook`), and with no node the target's position as it stands
/// (+0x120, 0x007E71AA), dead or not, with no height added; a target that has gone leaves the point kept (0x007E71A8).
/// It is read afresh at each call, so a target that moves is followed.
///
/// The node's place is its transform of the origin made a point by `NormalizedW` (0x007E715C to 0x007E7185): the host
/// already writes the nodes as world places. The fourth float the exe copies with the target's position (the MOVAPS at
/// 0x007E71AA) has no part in a `Vec3`: every caller reads x, y and z.
pub(crate) fn get_destination(world: &World, target: u32, hook: &mut u32, point: Vec3) -> Vec3 {
    if target == crate::scripting::value::OBJECT_INVALID {
        return point;
    }
    if let Some(node) = get_target_hook_node(world, target, hook) {
        return node;
    }
    world.place(target).map_or(point, |o| o.position)
}
