//! A model's physics shapes (core's `collision::ShapesOf` over its .phy, native/daolib_shim.h): what an effect's
//! emitters are born on.

use crate::{ffi, text};

/// A shape's kind (MMHShapeType).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShapeKind {
    Sphere,
    Box,
    Capsule,
    Other,
}

/// One shape of a model's .phy, in the frame of the node it hangs under. `position` and `rotation` are the local pose
/// the engine hands PhysX: the file's, and for a capsule its own frame inside it (a turn of -pi/2 about x and
/// radius + height / 2 up the file's z: CapsuleShapePrototype 0x005AF440, SetShapeRadius 0x005AF750, SetShapeHeight
/// 0x005AF7E0, composed by 0x0081B420; native/daolib_shim.cpp's `ShapeLocalPose`), so a capsule lies along its y as
/// PhysX 2.8's does, standing on the file's position along the file frame's +z.
#[derive(Clone, Debug, PartialEq)]
pub struct PhysicsShape {
    /// The node it hangs under: "Chest1", "GOB".
    pub node: String,
    pub kind: ShapeKind,
    pub position: [f32; 3],
    /// x, y, z, w.
    pub rotation: [f32; 4],
    /// A box's half extents.
    pub dimensions: [f32; 3],
    pub radius: f32,
    /// A capsule's distance between its hemispheres' centres.
    pub height: f32,
    /// MMHShapeAllowEmitterSpawn.
    pub allow_emitter_spawn: bool,
    /// MMHShapeVolume: its weight among the shapes an emitter is born on.
    pub volume: f32,
    /// bits0, as the engine builds it from the MMHShapeCollisionMask* flags (0x00589DB0; DAOLib dev/COLLISION.md
    /// section 1): a creature's body capsules are Creatures | Nonwalkable (0x2 | 0x01000000).
    pub mask: u32,
}

/// `Physics::PhysicsObject::GetGroupsMask` (0x00839080) of a model's physics object as made from its `.phy` and `.mmh`
/// (`mmh` empty for none): the first of its actors' groups masks that is not 0, 0 for none or for bytes that are no
/// `.phy`. Each model node makes one actor of the shapes under it, children before their node
/// (`ObjectNode::CreatePhysicsActors` 0x0055E310), and an actor's mask is the OR of its shapes' bits0
/// (`PhysicsActor::GetGroupsMask` 0x0081E6C0). What the engine keeps at a placeable's +0x6D8. The rule is the shim's
/// `PhysicsObjectGroupsMask`, which [`crate::Collision::prop_own_mask`] answers from too. Left: the array's start and
/// count read again and tested on every pass (0x008390A0-0x008390B1) and the default actor taken for an index past
/// the count (0x008390BA), which the loop's own test (0x008390CF-0x008390D1) never lets happen. Not read: where the
/// actor of a `.phy` node the model has not stands; those are asked after the model's, in the file's order.
pub fn physics_object_get_groups_mask(phy: &[u8], mmh: &[u8]) -> u32 {
    unsafe { ffi::dl_physics_object_groups_mask(phy.as_ptr(), phy.len(), mmh.as_ptr(), mmh.len()) }
}

/// The shapes of a .phy's bytes, in the file's order; none for bytes that are no .phy.
pub fn physics_shapes(phy: &[u8]) -> Vec<PhysicsShape> {
    let raw = unsafe { ffi::dl_shapes_parse(phy.as_ptr(), phy.len()) };
    if raw.is_null() {
        return Vec::new();
    }
    let shapes = (0..unsafe { ffi::dl_shapes_count(raw) })
        .filter_map(|i| {
            let mut s = ffi::dl_shape::default();
            (unsafe { ffi::dl_shapes_at(raw, i, &mut s) } != 0).then(|| PhysicsShape {
                node: text(unsafe { ffi::dl_shapes_node(raw, i) }),
                kind: match s.kind {
                    1 => ShapeKind::Sphere,
                    2 => ShapeKind::Box,
                    3 => ShapeKind::Capsule,
                    _ => ShapeKind::Other,
                },
                position: s.position,
                rotation: s.rotation,
                dimensions: s.dimensions,
                radius: s.radius,
                height: s.height,
                allow_emitter_spawn: s.allow_emitter_spawn != 0,
                volume: s.volume,
                mask: s.mask,
            })
        })
        .collect();
    unsafe { ffi::dl_shapes_free(raw) };
    shapes
}

#[cfg(test)]
mod tests {
    use super::physics_object_get_groups_mask;

    /// `PhysicsObject::GetGroupsMask` 0x00839080: an object with no actors never asks one (the loop skipped at 0x0083909E)
    /// and answers the zeroed EAX (0x00839098), 0: bytes that are no `.phy`, with a model or without, make no actor.
    #[test]
    fn physics_object_get_groups_mask_of_no_actors_is_zero() {
        assert_eq!(physics_object_get_groups_mask(&[], &[]), 0);
        assert_eq!(physics_object_get_groups_mask(b"not a phy", &[]), 0);
        assert_eq!(physics_object_get_groups_mask(b"not a phy", b"not a model"), 0);
    }
}
