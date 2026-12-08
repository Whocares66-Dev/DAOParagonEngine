//! How a model node finds the physics actor that follows it (`Physics::PhysicsObject::FindActorByLooseName`,
//! 0x008398F0, which `AttachPhysicsActors` calls with the node's own name, `ObjectNode` +0x64, as it is, no case
//! folded), and the random point inside one of an actor's shapes, or on its surface with the normal there, the emitters
//! are born at (`Physics::GetRandomPointInShape`, 0x0081CE60; `Physics::GetRandomPointAndNormalInShape`, 0x0081D190).

use paragon_math::math::Vec3;

mod sampling;

pub use sampling::{WorldShape, get_random_point_and_normal_in_shape, get_random_point_in_shape};

/// Whether the actor named `actor` answers to the node named `wanted` (0x008398F0): the names have the same length,
/// which is not 0 (0x00839955, 0x0083995D), and agree character by character, as 16-bit characters and so
/// case-sensitively (0x008399B1, 0x008399B4). A mismatch at a place that is not the last (0x008399BF) is let pass where
/// both names have a '.' next (0x008399E8, 0x00839A16) and both characters there are digits (0x00839A46, 0x00839A77):
/// "leaf1.0" answers to "leaf2.0" (0x008399BA). The comparison goes on after such a pass (0x00839A86).
pub fn loose_name_match(wanted: &str, actor: &str) -> bool {
    if wanted.is_empty() {
        return false;
    }
    let mut wanted = wanted.encode_utf16().peekable();
    let mut actor = actor.encode_utf16().peekable();
    let dot = u16::from(b'.');
    let digits = u16::from(b'0')..=u16::from(b'9');
    loop {
        match (wanted.next(), actor.next()) {
            (Some(a), Some(b)) => {
                if a != b
                    && !(digits.contains(&a)
                        && digits.contains(&b)
                        && wanted.peek() == Some(&dot)
                        && actor.peek() == Some(&dot))
                {
                    return false;
                }
            }
            (None, None) => return true,
            _ => return false,
        }
    }
}

/// `Physics::PhysicsActor::SetGroupsMask` (0x0081E5F0) as a shape holds it after: one groups mask, `{mask, 0, 0, 0}`,
/// written over every shape of each of the actor's NxActors (`getNbShapes` and `getShapes`, then `setGroupsMask` on
/// each). That takes in the trigger twins, which `PhysicsActor::CreateTriggerShapes` (0x00820120) makes on their box's
/// own NxActor (`getActor().createShape`), each with a copy of its box's mask (`desc->groupsMask = getGroupsMask()`). A
/// shape over which nothing has been written keeps its own: its `.phy`'s bits0, or for a twin the copy of its box's.
pub fn shape_groups_mask(own: u32, written: Option<u32>) -> u32 {
    written.unwrap_or(own)
}

/// `Physics::MakeTriggerBoxShapeDesc` (0x0081C9B0, 0x0081CAE8-0x0081CB07): a box's trigger twin is the box at the box's
/// own local pose with each of its three half extents grown by `margin`, and no more.
pub fn trigger_twin_half_extents(half: Vec3, margin: f32) -> Vec3 {
    half + Vec3::new(margin, margin, margin)
}

#[cfg(test)]
mod tests;
