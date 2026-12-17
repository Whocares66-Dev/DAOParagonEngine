use super::shapes::read_shapes;
use paragon_formats::{collision, model};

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
/// pushed to them at 0x005B0307-0x005B0316), so its actor follows that node's other children's; a [`super::PhysicsShape`]
/// carries its node's name alone, not the node it was read under, so here a shape's node is the model's first of the
/// name, and the actors of the names the model lacks are asked after the model's, in the file's order, as all are
/// without a model.
pub fn physics_object_get_groups_mask(phy: &[u8], mmh: &[u8]) -> u32 {
    let shapes = read_shapes(phy);
    if shapes.is_empty() {
        return 0;
    }
    let nodes = if mmh.is_empty() {
        Vec::new()
    } else {
        model::read(mmh).map_or_default(|m| m.nodes)
    };
    groups_mask_of(&shapes, &nodes)
}

/// GetGroupsMask for callers that already parsed the shapes and model hierarchy.
pub fn groups_mask_of(shapes: &[collision::Shape], nodes: &[model::Node]) -> u32 {
    if shapes.is_empty() {
        return 0;
    }
    let mut actors = vec![0u32; nodes.len()];
    let mut others: Vec<(&str, u32)> = Vec::new();
    for shape in shapes.iter().filter(|shape| shape.kind != collision::Kind::Unknown) {
        if let Some(at) = nodes.iter().position(|n| n.name == shape.node) {
            actors[at] |= shape.mask;
        } else if let Some(other) = others.iter_mut().find(|o| o.0 == shape.node) {
            other.1 |= shape.mask;
        } else {
            others.push((&shape.node, shape.mask));
        }
    }
    nodes
        .iter()
        .enumerate()
        .filter(|(_, node)| node.parent.is_none())
        .find_map(|(at, _)| model_mask(nodes, &actors, at))
        .or_else(|| others.into_iter().map(|(_, mask)| mask).find(|&mask| mask != 0))
        .unwrap_or(0)
}

// The reader already links each node's children in file order and bounds the hierarchy's depth.
fn model_mask(nodes: &[model::Node], actors: &[u32], at: usize) -> Option<u32> {
    nodes[at]
        .children
        .iter()
        .find_map(|&child| model_mask(nodes, actors, child))
        .or_else(|| (actors[at] != 0).then_some(actors[at]))
}
