//! What an emitter is given once, when its model is made (`ObjectNodeEmitterBlueprint`'s makers 0x005609E0 and
//! 0x00560E10): the node its particles are pulled toward, resolved by name in its own model
//! (`ObjectNodeEmitterBlueprint::ResolveTargetNode` 0x00560370). The kind of node and its material's contact sheet are
//! the blueprint's own answers ([`super::blueprint::Emitter::node_kind`],
//! [`super::blueprint::Emitter::contact_sheet`]).

/// What an emitter's particles are pulled toward, as resolved when its model is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// The blueprint names no target: no pull.
    Untargeted,
    /// It names one its model has not as a target node: the pull goes toward the world's origin, the place an unset
    /// target holds (0x00542440 writes it each update from the node, or leaves it at 0).
    Origin,
    /// The model's node of this index.
    Node(usize),
}
