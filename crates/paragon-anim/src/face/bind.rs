//! Skeleton bind levels (`Object::SetFacialAnimationPlayer` 0x0054BCC0) and `headBase` subtree lookup
//! (`Object::ResetHeadBaseNodeToRest` 0x00543410).

use std::collections::VecDeque;

/// Whether a bone takes the face's pose: its bind level (`BoneArray` +0x54) is at least the player's (+0x80;
/// `ApplyPose` 0x0084F550). `PlayVO` plays at level 0, so every bound bone; a cut's face at its `FaHeadMove` byte.
pub fn bone_takes(bone_level: i32, player_level: i32) -> bool {
    player_level <= bone_level
}

/// The nodes whose subtrees `Object::SetFacialAnimationPlayer` (0x0054BCC0) binds, by level, as the object's vtable
/// slots 60, 59 and 61 name them (`g_neckNodeName`, `g_headBaseNodeName`, `g_mouthBaseNodeName`: constants, L"Neck",
/// L"headBase", L"mouthBase"; read by lib-agent-2, DAOLib 69d990e, ANIMATION.md "The face's level").
pub const BIND_ROOTS: [&str; 3] = ["Neck", "headBase", "mouthBase"];

/// Compressed-sparse-row child index built from a skeleton's parent array using two flat allocations instead of one
/// `Vec` per bone.
struct ChildTree {
    offsets: Vec<usize>,
    nodes: Vec<usize>,
}

impl ChildTree {
    fn new(node_count: usize, parents: &[Option<usize>]) -> Self {
        let mut offsets = vec![0usize; node_count + 2];
        let mut edge_count = 0usize;
        for &p in parents.iter().flatten() {
            offsets[p + 2] += 1;
            edge_count += 1;
        }
        for i in 1..offsets.len() {
            offsets[i] += offsets[i - 1];
        }
        let mut nodes = vec![0usize; edge_count];
        for (node, parent) in parents.iter().enumerate() {
            if let Some(p) = *parent {
                let slot = offsets[p + 1];
                nodes[slot] = node;
                offsets[p + 1] = slot + 1;
            }
        }
        Self { offsets, nodes }
    }

    fn children(&self, node: usize) -> &[usize] {
        &self.nodes[self.offsets[node]..self.offsets[node + 1]]
    }

    /// Depth first from each root in turn, a node before its children, matching `target` without ASCII case. Only a
    /// tree hangs from a root: a cycle in `parents` has none and is never entered.
    fn find_first_dfs<S: AsRef<str>>(
        &self,
        names: &[S],
        parents: &[Option<usize>],
        target: &str,
        stack: &mut Vec<usize>,
    ) -> Option<usize> {
        stack.clear();
        stack.extend((0..names.len()).filter(|&n| parents[n].is_none()).rev());
        while let Some(node) = stack.pop() {
            if names[node].as_ref().eq_ignore_ascii_case(target) {
                return Some(node);
            }
            stack.extend(self.children(node).iter().rev().copied());
        }
        None
    }
}

/// The levels the three bind passes of `Object::SetFacialAnimationPlayer` (0x0054BCC0) give a skeleton's nodes
/// (`BindBone` 0x0084EA30 binds one node, writing its level at +0x54). `Neck` is found from the root down, depth first
/// (a node, then each child's subtree in turn) and without case (`FindRootNodeByName` 0x005426E0,
/// `ObjectNode::FindNodeByName` 0x0055E280's `EqualsNoCase`); none under a root fails the bind (0x0054BD7A): None for
/// the whole. Each pass walks its root's subtree breadth first (a list queue, 0x005671E0), binding each node it takes
/// at its level, and looks among the children it meets for the next pass's root, by the exact name (`std::operator==`
/// 0x004C0DE0): the first met is the next root and is not queued, so neither it nor its subtree takes this level. Pass
/// 0 starts from `Neck`'s children (`Neck` itself is not bound) and looks for `headBase`; pass 1 starts from that
/// `headBase` and looks for `mouthBase`; pass 2 binds that `mouthBase` and its subtree. A pass whose root was not met
/// is skipped, and the passes after it: a `headBase` not under `Neck`, or a `mouthBase` not under `headBase`, binds
/// nothing. A node under none is not bound (None) and no face moves it. `names` and `parents` (a node's parent's index)
/// describe the nodes; a node's children are met in index order, and each node with no parent is a root, in index
/// order.
///
/// Left: the release of the object's last player (0x0054BCE9) and the player's own root node (0x0054BD27), the exe's
/// player objects where Paragon has one `FaceRig` a creature; the bool returned (0x0054BE43), `BindBone`'s results
/// ORed, where Paragon's rig resolves each actor bone's level by its name.
pub fn bind_levels<S: AsRef<str>>(names: &[S], parents: &[Option<usize>]) -> Option<Vec<Option<i32>>> {
    if names.is_empty() {
        return None;
    }
    let tree = ChildTree::new(names.len(), parents);
    let mut stack = Vec::new();
    let neck = tree.find_first_dfs(names, parents, BIND_ROOTS[0], &mut stack)?;
    let mut levels = vec![None; names.len()];
    let mut queue: VecDeque<usize> = tree.children(neck).iter().copied().collect();
    let mut level = 0;
    loop {
        // The next pass's root, looked for by name among the children this pass meets (none after mouthBase's pass).
        let wanted = BIND_ROOTS.get(level as usize + 1).copied();
        let mut next = None;
        while let Some(node) = queue.pop_front() {
            levels[node] = Some(level);
            for &child in tree.children(node) {
                if next.is_none() && wanted.is_some_and(|w| names[child].as_ref() == w) {
                    next = Some(child);
                } else {
                    queue.push_back(child);
                }
            }
        }
        let Some(root) = next else { break };
        queue.push_back(root);
        level += 1;
    }
    Some(levels)
}

/// The nodes `Object::ResetHeadBaseNodeToRest` (0x00543410) puts at rest: the first node named `headBase`
/// ([`BIND_ROOTS`]) from the root down, depth first (a node, then each child's subtree in turn) and without case
/// (`FindRootNodeByName` 0x005426E0, `ObjectNode::FindNodeByName` 0x0055E280's `EqualsNoCase`), and every node under it
/// (`ObjectNode::ResetToRestPose` 0x0055E160 runs on each child in turn). With no such node none is (the `JZ` at
/// 0x00543428). `names` and `parents` (a node's parent's index) describe the nodes as [`bind_levels`] takes them: a
/// node's children are met in index order, and each node with no parent is a root, in index order.
pub fn head_base_subtree<S: AsRef<str>>(names: &[S], parents: &[Option<usize>]) -> Vec<bool> {
    if names.is_empty() {
        return Vec::new();
    }
    let tree = ChildTree::new(names.len(), parents);
    let mut under = vec![false; names.len()];
    let mut stack = Vec::new();
    let Some(head_base) = tree.find_first_dfs(names, parents, BIND_ROOTS[1], &mut stack) else {
        return under;
    };
    stack.clear();
    stack.push(head_base);
    while let Some(node) = stack.pop() {
        under[node] = true;
        stack.extend_from_slice(tree.children(node));
    }
    under
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The three passes (0x0054BCC0): Neck's descendants at 0, the headBase met under it and below at 1, the mouthBase
    /// met under that and below at 2; a bone outside Neck is not bound; a face at level 1 moves only headBase's
    /// subtree's (BindBone 0x0084EA30, ApplyPose 0x0084F550).
    #[test]
    fn the_three_bind_passes_give_the_levels() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 root, 1 spine, 2 Neck, 3 head, 4 headBase, 5 jaw, 6 mouthBase, 7 lip, 8 arm, 9 twist.
        let names = [
            "root", "spine", neck, "head", head_base, "jaw", mouth_base, "lip", "arm", "twist",
        ];
        let parents = [
            None,
            Some(0),
            Some(1),
            Some(2),
            Some(3),
            Some(4),
            Some(4),
            Some(6),
            Some(1),
            Some(2),
        ];
        let levels = bind_levels(&names, &parents).expect("neck");
        assert_eq!(
            levels,
            [
                None,
                None,
                None,
                Some(0),
                Some(1),
                Some(1),
                Some(2),
                Some(2),
                None,
                Some(0)
            ]
        );
        let takes = |level| -> Vec<bool> { levels.iter().map(|l| l.is_some_and(|l| bone_takes(l, level))).collect() };
        assert_eq!(
            takes(0),
            [false, false, false, true, true, true, true, true, false, true]
        );
        assert_eq!(
            takes(1),
            [false, false, false, false, true, true, true, true, false, false]
        );
        assert_eq!(
            takes(2),
            [false, false, false, false, false, false, true, true, false, false]
        );
    }

    /// No node named Neck fails the bind (0x0054BD7A), even with a headBase and mouthBase.
    #[test]
    fn no_neck_fails_the_bind() {
        assert_eq!(bind_levels::<&str>(&[], &[]), None);
        assert_eq!(head_base_subtree::<&str>(&[], &[]), Vec::<bool>::new());
        assert_eq!(bind_levels(&["a", "b"], &[None, Some(0)]), None);
        let [_, head_base, mouth_base] = BIND_ROOTS;
        assert_eq!(
            bind_levels(&["a", head_base, mouth_base], &[None, Some(0), Some(1)]),
            None
        );
    }

    /// Neck is found without case (0x0055E280's EqualsNoCase) and is not bound itself; its descendants are, at 0.
    #[test]
    fn neck_is_found_without_case_and_not_bound() {
        let levels = bind_levels(&["root", "nEcK", "x", "y"], &[None, Some(0), Some(1), Some(2)]).expect("neck");
        assert_eq!(levels, [None, None, Some(0), Some(0)]);
    }

    /// Pass 0 queues Neck's children unlooked-at (0x0054BDB0): a headBase that is Neck's own child is not found, and it
    /// and everything under it take level 0.
    #[test]
    fn a_head_base_right_under_neck_is_not_found() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        let levels = bind_levels(&[neck, head_base, mouth_base], &[None, Some(0), Some(1)]).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(0)]);
    }

    /// headBase is compared exactly (`std::operator==` 0x004C0DE0): one in another case is not found, so nothing takes
    /// 1 or 2.
    #[test]
    fn a_head_base_in_another_case_is_not_found() {
        let [neck, _, mouth_base] = BIND_ROOTS;
        let levels =
            bind_levels(&[neck, "a", "headbase", mouth_base], &[None, Some(0), Some(1), Some(2)]).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(0), Some(0)]);
    }

    /// headBase is looked for under Neck alone: one elsewhere binds nothing, nor does a mouthBase under it
    /// (0x0054BF25).
    #[test]
    fn a_head_base_outside_neck_binds_nothing() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        let names = ["root", neck, "a", head_base, "b", mouth_base];
        let levels = bind_levels(&names, &[None, Some(0), Some(1), Some(0), Some(3), Some(3)]).expect("neck");
        assert_eq!(levels, [None, None, Some(0), None, None, None]);
    }

    /// mouthBase is looked for under the headBase found alone, by its exact name: one under Neck but not under
    /// headBase, or one in another case, is not found and takes the level of the pass that met it (0x0054C05D).
    #[test]
    fn a_mouth_base_outside_head_base_is_not_found() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 Neck, 1 a, 2 headBase, 3 x, 4 mouthBase beside headBase.
        let levels = bind_levels(
            &[neck, "a", head_base, "x", mouth_base],
            &[None, Some(0), Some(1), Some(2), Some(1)],
        )
        .expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(0)]);
        // 0 Neck, 1 a, 2 headBase, 3 mouthbase under it, 4 lip.
        let levels = bind_levels(
            &[neck, "a", head_base, "mouthbase", "lip"],
            &[None, Some(0), Some(1), Some(2), Some(3)],
        )
        .expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(1)]);
    }

    /// Of two children of the next root's name, the first met is the root (0x0054BEC0, 0x0054BFFA): the second is
    /// queued as any node and, with its subtree, takes the pass's level.
    #[test]
    fn the_first_root_met_is_taken() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 Neck, 1 a, 2 headBase, 3 headBase, 4 y under 3, 5 mouthBase under 2.
        let names = [neck, "a", head_base, head_base, "y", mouth_base];
        let levels = bind_levels(&names, &[None, Some(0), Some(1), Some(1), Some(3), Some(2)]).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(0), Some(0), Some(2)]);
    }

    /// Neck is found from the root down, depth first and without case (FindNodeByName 0x0055E280: the node, then each
    /// child's subtree in turn): of two, the one in the first child's subtree, not the root's later child.
    #[test]
    fn neck_is_the_first_depth_first() {
        // 0 root, 1 a, 2 NECK under root, 3 neck under a, 4 x under 2, 5 y under 3.
        let names = ["root", "a", "NECK", "neck", "x", "y"];
        let levels = bind_levels(&names, &[None, Some(0), Some(0), Some(1), Some(2), Some(3)]).expect("neck");
        assert_eq!(levels, [None, None, None, None, None, Some(0)]);
    }

    /// The mouthBase met under headBase by its exact name (0x0054C01C) and all under it bind at 2; with none there,
    /// pass 2 does not run and headBase's subtree stays at 1 (0x0054C05D).
    #[test]
    fn the_mouth_base_pass_runs_only_for_one_met_under_head_base() {
        let [neck, head_base, mouth_base] = BIND_ROOTS;
        // 0 Neck, 1 a, 2 headBase, 3 jaw, 4 mouthBase under jaw, 5 lip, 6 tip.
        let parents = [None, Some(0), Some(1), Some(2), Some(3), Some(4), Some(5)];
        let levels = bind_levels(&[neck, "a", head_base, "jaw", mouth_base, "lip", "tip"], &parents).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(2), Some(2), Some(2)]);
        let levels = bind_levels(&[neck, "a", head_base, "jaw", "b", "lip", "tip"], &parents).expect("neck");
        assert_eq!(levels, [None, Some(0), Some(1), Some(1), Some(1), Some(1), Some(1)]);
    }

    /// `FindRootNodeByName` (0x005426E0) through `ObjectNode::FindNodeByName` (0x0055E280): a node, then each child's
    /// subtree in turn, the name compared without case (`EqualsNoCase` at 0x0055E29F). The first met is the one reset;
    /// a second of the name in a later subtree is not.
    #[test]
    fn head_base_subtree_0x00543410_is_under_the_first_head_base_met_depth_first_without_case() {
        // root -> a -> HEADBASE -> x ; root -> headBase -> y. The first child's subtree is searched whole before the
        // second.
        let names = ["root", "a", "HEADBASE", "x", BIND_ROOTS[1], "y"];
        let parents = [None, Some(0), Some(1), Some(2), Some(0), Some(4)];
        assert_eq!(
            head_base_subtree(&names, &parents),
            [false, false, true, true, false, false]
        );
    }
}
