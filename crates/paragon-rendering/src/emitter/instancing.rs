//! What an emitter is given once, when its model is made (`ObjectNodeEmitterBlueprint`'s makers 0x005609E0 and
//! 0x00560E10): the node its particles are pulled toward, resolved by name in its own model
//! (`ObjectNodeEmitterBlueprint::ResolveTargetNode` 0x00560370). The kind of node and its material's contact sheet are
//! the blueprint's own answers ([`super::blueprint::Emitter::node_kind`],
//! [`super::blueprint::Emitter::contact_sheet`]).

/// The kind (slot 0x34) of a node an emitter may take as its target, an `ObjectNodeEmitterTarget` ("emtg").
pub const EMITTER_TARGET_KIND: u32 = 0x12;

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

impl Target {
    /// The target of an emitter whose blueprint names `target_name`, in a model of these nodes (see
    /// [`resolve_target_node`]).
    pub fn resolve<S: AsRef<str>>(
        names: &[S],
        parents: &[Option<usize>],
        is_target: impl Fn(usize) -> bool,
        target_name: &str,
    ) -> Self {
        if target_name.is_empty() {
            return Self::Untargeted;
        }
        resolve_target_node(names, parents, is_target, target_name).map_or(Self::Origin, Self::Node)
    }
}

/// `ObjectNodeEmitterBlueprint::ResolveTargetNode` (0x00560370): the node an emitter takes as its target (+0x418).
/// Only a blueprint with a target name has one. The name is looked for in the emitter's model from its root down, depth
/// first (a node, then each child's subtree in turn) and without case (`FindRootNodeByName` 0x005426E0,
/// `ObjectNode::FindNodeByName` 0x0055E280); the first so named is the target only if it is an emitter target
/// ([`EMITTER_TARGET_KIND`], 0x00560399): another node of the name first leaves the emitter with none, though a target
/// of that name comes later. `names` and `parents` (a node's parent's index) describe the model's nodes, a node's
/// children met in index order and each node with no parent a root, in index order.
pub fn resolve_target_node<S: AsRef<str>>(
    names: &[S],
    parents: &[Option<usize>],
    is_target: impl Fn(usize) -> bool,
    target_name: &str,
) -> Option<usize> {
    if target_name.is_empty() {
        return None;
    }
    let mut children = vec![Vec::new(); names.len()];
    for (node, parent) in parents.iter().enumerate().take(names.len()) {
        if let Some(p) = *parent
            && p < names.len()
        {
            children[p].push(node);
        }
    }
    let mut stack: Vec<usize> = (0..names.len())
        .filter(|&n| parents.get(n).copied().flatten().is_none_or(|p| p >= names.len()))
        .rev()
        .collect();
    let found = loop {
        let node = stack.pop()?;
        if names[node].as_ref().eq_ignore_ascii_case(target_name) {
            break node;
        }
        stack.extend(children[node].iter().rev());
    };
    is_target(found).then_some(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ResolveTargetNode (0x00560370) takes the first case-insensitive match in depth-first
    /// order (0x0055E280), then checks its kind. A wrong kind blocks later matches.
    #[test]
    fn the_first_named_node_must_be_a_target() {
        let names = ["root", "a", "Aim", "aim"];
        let parents = [None, Some(0), Some(1), Some(0)];
        let reversed = [None, Some(0), Some(0), Some(1)];
        for (tree, targets, name, expected) in [
            (parents, [true, false], "AIM", Some(2)),
            (parents, [true, true], "aim", Some(2)),
            (reversed, [true, true], "aim", Some(3)),
            (parents, [false, true], "aim", None),
            (parents, [true, true], "missing", None),
        ] {
            let found = resolve_target_node(&names, &tree, |i| i >= 2 && targets[i - 2], name);
            assert_eq!(found, expected, "{tree:?} {targets:?} {name}");
        }
        assert_eq!(resolve_target_node::<&str>(&[], &[], |_| true, "aim"), None);
        assert_eq!(resolve_target_node(&["", "x"], &[None, Some(0)], |_| true, ""), None);
    }
}
