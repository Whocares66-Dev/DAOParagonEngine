//! A sprite emitter's update (`ObjectNodeEmitterSprite<SpriteParticle>::Update` 0x00552CF0, which the linked emitter
//! inherits): whether it runs at all, and how its births are shared over the physics shapes it is bound to; and the
//! target node its blueprint gives it (`ObjectNodeEmitterBlueprint::ResolveTargetNode` 0x00560370).

/// The kind (slot 0x34) of a node an emitter may take as its target, an `ObjectNodeEmitterTarget` ("emtg"): the only kind
/// kept (`CMP EAX, 0x12` at 0x00560399).
pub const EMITTER_TARGET_KIND: u32 = 0x12;

/// `ObjectNodeEmitterBlueprint::ResolveTargetNode` (0x00560370): the node an emitter takes as its target (+0x418). Only a
/// blueprint with a target name has the flag (+0x131 bit 0x40, set by `ReadEmitterBlueprint` 0x00593A9B-0x00593AA9 when the
/// name at +0x288 is not empty; 0x00560370). The name is looked for in the emitter's model from its root down, depth first
/// (a node, then each child's subtree in turn) and without case (`FindRootNodeByName` 0x005426E0, `ObjectNode::
/// FindNodeByName` 0x0055E280's `EqualsNoCase`); the first so named is the target only if it is an emitter target
/// ([`EMITTER_TARGET_KIND`], 0x00560399): another node of the name first leaves the emitter with none, though a target of
/// that name comes later. `names` and `parents` (a node's parent's index) describe the model's nodes, a node's children met
/// in index order and each node with no parent a root, in index order; `is_target` tells a node of the target kind.
pub fn resolve_target_node<S: AsRef<str>>(
    names: &[S],
    parents: &[Option<usize>],
    is_target: impl Fn(usize) -> bool,
    target_name: &str,
) -> Option<usize> {
    // An empty name has no flag (0x00560377), and FindNodeByName finds nothing by it (0x0055E285).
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

/// Whether a sprite emitter's update runs this frame (0x00552D00-0x00552D57). An emitter updated only when seen (blueprint
/// +0x131 bit 2) whose object was not seen runs nothing (0x00552D44), and neither does one whose opacity (+0x4E0) is 0 or
/// less, or a NaN (`FCOM` with 0, `TEST AH, 0x5; JP` at 0x00552D57: skipped where 0 is not below it): no motion frames, no
/// ageing, no births. The exe writes the float at +0x398 as 0 then (0x0055349C); its use is not read.
pub fn update_runs(update_only_when_visible: bool, seen: bool, opacity: f32) -> bool {
    (seen || !update_only_when_visible) && opacity > 0.0
}

/// One bound record's share of a step's births (0x00553212-0x00553284): `count` (the spawn count, 0x0053EC80) times the
/// shape's volume over the volume of all the bound shapes (+0x4D4, summed by `BindToPhysicsShapes` 0x005420F0) is added to
/// the record's carry (+4), and only a carry above 1 (`FLD1; FCOMPP`, `TEST AH, 0x5; JP` at 0x00553253: exactly 1 waits)
/// gives births: its whole part (`CVTTSS2SI`, 0x00553260), taken from it. Gives the new carry and the births. With no
/// bound volume (`total` 0 or less, which the exe would divide by) the share is nothing. The sum is the x87's, in doubles,
/// stored as a float once (0x0055323F).
pub fn shape_share(carry: f32, count: u32, volume: f32, total: f32) -> (f32, u32) {
    let part = if total > 0.0 {
        f64::from(volume) / f64::from(total)
    } else {
        0.0
    };
    let carry = (f64::from(count) * part + f64::from(carry)) as f32;
    if carry > 1.0 {
        let whole = carry as u32;
        ((f64::from(carry) - f64::from(whole)) as f32, whole)
    } else {
        (carry, 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0x00552D44-0x00552D46: limited to updates when seen and not seen, the update runs nothing.
    #[test]
    fn an_emitter_updated_only_when_seen_does_not_run_unseen() {
        assert!(!update_runs(true, false, 1.0));
        assert!(update_runs(true, true, 1.0));
    }

    /// 0x00552D4C-0x00552D57: an opacity of 0 or less, or a NaN, runs nothing, even when seen.
    #[test]
    fn an_emitter_with_no_opacity_does_not_run() {
        for opacity in [0.0, -0.5, f32::NAN] {
            assert!(!update_runs(false, true, opacity), "opacity {opacity}");
            assert!(!update_runs(true, true, opacity), "opacity {opacity}");
        }
        assert!(update_runs(false, true, 0.01));
    }

    /// 0x00552D40-0x00552D57: not limited to updates when seen, it runs whether or not it is seen.
    #[test]
    fn an_emitter_not_limited_to_being_seen_runs_unseen() {
        assert!(update_runs(false, false, 1.0));
    }

    /// 0x00553212-0x00553284: count x volume / total added to the carry; only above 1 its whole part is born.
    #[test]
    fn a_shapes_share_is_its_volume_over_the_total() {
        // 4 x 3 / 4 = 3 > 1: 3 born, nothing carried.
        assert_eq!(shape_share(0.0, 4, 3.0, 4.0), (0.0, 3));
        // 0.5 + 5 x 1 / 2 = 3.0: 3 born.
        assert_eq!(shape_share(0.5, 5, 1.0, 2.0), (0.0, 3));
        // 0.25 + 2 x 1 / 4 = 0.75: none, carried.
        assert_eq!(shape_share(0.25, 2, 1.0, 4.0), (0.75, 0));
        // 0.5 + 3 x 1 / 2 = 2.0 > 1: the whole part, 2, taken from it.
        assert_eq!(shape_share(0.5, 3, 1.0, 2.0), (0.0, 2));
        // 0.4 + 3 x 1 / 1 = 3.4: 3 born, about 0.4 kept.
        let (carry, born) = shape_share(0.4, 3, 1.0, 1.0);
        assert_eq!(born, 3);
        assert!((carry - 0.4).abs() < 1e-6);
    }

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

    /// 0x00553253 (`FLD1; FCOMPP`, `TEST AH, 0x5; JP`): a carry of exactly 1 is not above 1 and waits.
    #[test]
    fn a_carry_of_exactly_one_waits() {
        assert_eq!(shape_share(0.0, 4, 1.0, 4.0), (1.0, 0));
        assert_eq!(shape_share(1.0, 0, 1.0, 4.0), (1.0, 0));
        assert_eq!(shape_share(1.0, 4, 1.0, 4.0), (0.0, 2));
    }
}
