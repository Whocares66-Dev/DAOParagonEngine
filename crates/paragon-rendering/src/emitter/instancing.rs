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

    // A model for the target tests: 0 root, 1 "a" under 0, 2 "Aim" under 1, 3 "aim" under 0. Depth first: 0, 1, 2, 3.
    const NAMES: [&str; 4] = ["root", "a", "Aim", "aim"];
    const PARENTS: [Option<usize>; 4] = [None, Some(0), Some(1), Some(0)];

    /// 0x00560377 (flag +0x131 bit 0x40, set only for a name, 0x00593A9B-0x00593AA9): no name, no target.
    #[test]
    fn a_blueprint_with_no_target_name_has_no_target() {
        assert_eq!(resolve_target_node(&["", "x"], &[None, Some(0)], |_| true, ""), None);
    }

    /// 0x0055E280's EqualsNoCase, 0x00560399-0x005603A2: a target node of the name, in any case, is the target.
    #[test]
    fn the_target_is_the_target_node_named_so_in_any_case() {
        let kinds = [0, 0, EMITTER_TARGET_KIND, 0];
        assert_eq!(
            resolve_target_node(&NAMES, &PARENTS, |i| kinds[i] == EMITTER_TARGET_KIND, "AIM"),
            Some(2)
        );
    }

    /// 0x005426E0, 0x0055E280: depth first from the root, the first of two targets of the name in a child's subtree.
    #[test]
    fn of_two_targets_the_first_depth_first_is_taken() {
        let kinds = [0, 0, EMITTER_TARGET_KIND, EMITTER_TARGET_KIND];
        assert_eq!(
            resolve_target_node(&NAMES, &PARENTS, |i| kinds[i] == EMITTER_TARGET_KIND, "aim"),
            Some(2)
        );
        // Tree order, not index order: 3 in the first child's subtree is met before the root's later child 2.
        let names = ["root", "a", "aim", "AIM"];
        let parents = [None, Some(0), Some(0), Some(1)];
        let kinds = [0, 0, EMITTER_TARGET_KIND, EMITTER_TARGET_KIND];
        assert_eq!(
            resolve_target_node(&names, &parents, |i| kinds[i] == EMITTER_TARGET_KIND, "aim"),
            Some(3)
        );
    }

    /// 0x0056039C: the first node of the name not a target leaves none, though a target of the name comes later.
    #[test]
    fn a_first_node_of_the_name_not_a_target_gives_none() {
        let kinds = [0, 0, 0, EMITTER_TARGET_KIND];
        assert_eq!(
            resolve_target_node(&NAMES, &PARENTS, |i| kinds[i] == EMITTER_TARGET_KIND, "aim"),
            None
        );
    }

    /// 0x0056038E: a name no node has gives no target.
    #[test]
    fn a_name_no_node_has_gives_no_target() {
        assert_eq!(resolve_target_node(&NAMES, &PARENTS, |_| true, "missing"), None);
        assert_eq!(resolve_target_node::<&str>(&[], &[], |_| true, "aim"), None);
    }
}
