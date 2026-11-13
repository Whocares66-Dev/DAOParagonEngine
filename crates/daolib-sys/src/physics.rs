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
/// (`mmh` empty for none): the object's actors are asked from the first up (0x008390CC-0x008390D1), each for its own
/// groups mask (the actor's slot 0x64 at 0x008390C3-0x008390C6, `PhysicsActor::GetGroupsMask` 0x0081E6C0: the OR of
/// its shapes' bits0), and the first answer that is not 0 is returned (0x008390C8-0x008390CA); 0 with no actor (the
/// zeroed EAX of 0x00839098, the loop skipped at 0x0083909E), as for bytes that are no `.phy`, or with every actor's 0
/// (0x008390D1). The actors are in the order `PhysicsObject::CreateActor` 0x00839DA0 appended them (the push at
/// 0x00839EEF): one for each model node that holds a `.phy` cobj's prototype
/// (`PHYToBlueprintBuilder::EndCollisionObject` 0x005B00D0 keeps it at the node's +0x11C), each node's children in
/// their order before the node itself (`ObjectNode::CreatePhysicsActors` 0x0055E310: the children's slot 0x54 at
/// 0x0055E333-0x0055E361, its own actor at 0x0055E3B5), from the object's root
/// (`Object::CreateNodePhysicsActors` 0x0054D730). A node with no shape has no actor or one of mask 0: passed over
/// either way. What the engine keeps at a placeable's +0x6D8. Left: the array's start and count read again and tested
/// on every pass (0x008390A0-0x008390B1) and the default actor taken for an index past the count (0x008390BA), which
/// the loop's own test (0x008390CF-0x008390D1) never lets happen. Left too: a `.phy` node that is no child of that
/// name of the node it is read under (`ReadPHYNode` 0x0058BA10) is made a new last child of that node
/// (`PHYToBlueprintBuilder::BeginNode` 0x005B01F0: the children searched at 0x005B0285-0x005B02C5, the new node
/// pushed to them at 0x005B0307-0x005B0316), so its actor follows that node's other children's; a [`PhysicsShape`]
/// carries its node's name alone, not the node it was read under, so here a shape's node is the model's first of the
/// name, and the actors of the names the model lacks are asked after the model's, in the file's order, as all are
/// without a model.
pub fn physics_object_get_groups_mask(phy: &[u8], mmh: &[u8]) -> u32 {
    let shapes = physics_shapes(phy);
    let nodes = if mmh.is_empty() {
        Vec::new()
    } else {
        crate::Model::parse(mmh).map(|m| m.nodes()).unwrap_or_default()
    };
    let mut actors = vec![0u32; nodes.len()];
    let mut others: Vec<(&str, u32)> = Vec::new();
    for shape in &shapes {
        if let Some(at) = nodes.iter().position(|n| n.name == shape.node) {
            actors[at] |= shape.mask;
        } else if let Some(other) = others.iter_mut().find(|o| o.0 == shape.node) {
            other.1 |= shape.mask;
        } else {
            others.push((&shape.node, shape.mask));
        }
    }
    // The model's nodes come each before its children: a node's children are those after it that name it, in their
    // order, and a node with no such parent is a top.
    let mut children = vec![Vec::new(); nodes.len()];
    let mut tops = Vec::new();
    for (at, node) in nodes.iter().enumerate() {
        match node.parent {
            Some(parent) if parent < at => children[parent].push(at),
            _ => tops.push(at),
        }
    }
    // Each top's tree, children before their node: the node on the stack with the next of its children to enter.
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for top in tops {
        stack.push((top, 0));
        while let Some(&(at, next)) = stack.last() {
            if let Some(&child) = children[at].get(next) {
                if let Some(entered) = stack.last_mut() {
                    entered.1 += 1;
                }
                stack.push((child, 0));
            } else if actors[at] != 0 {
                return actors[at];
            } else {
                stack.pop();
            }
        }
    }
    others.into_iter().map(|o| o.1).find(|&mask| mask != 0).unwrap_or(0)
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
