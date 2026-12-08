use super::*;

/// `PhysicsActor::SetGroupsMask` 0x0081E5F0: the mask written stands for every shape's own, whatever that was; with
/// none written each shape keeps its own.
#[test]
fn set_groups_mask_0x0081e5f0_writes_over_every_shapes_own() {
    assert_eq!(shape_groups_mask(0x8100_0004, Some(0x1)), 0x1);
    assert_eq!(shape_groups_mask(0x1, Some(0x8100_0004)), 0x8100_0004);
    assert_eq!(shape_groups_mask(0x8100_0004, Some(0)), 0);
    assert_eq!(shape_groups_mask(0x8100_0004, None), 0x8100_0004);
}

/// `MakeTriggerBoxShapeDesc` 0x0081C9B0: each half extent grows by the margin passed, the 0.2 of `AddToScene` or
/// any other.
#[test]
fn make_trigger_box_shape_desc_0x0081c9b0_grows_each_half_extent_by_the_margin() {
    let half = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(trigger_twin_half_extents(half, 0.5), Vec3::new(1.5, 2.5, 3.5));
    assert_eq!(trigger_twin_half_extents(half, 0.0), half);
}

/// PhysicsObject::FindActorByLooseName 0x008398F0: the names are compared as the characters they are (0x008399B1,
/// 0x008399B4: the raw 16-bit characters), so a node and an actor that differ in letter case are not bound.
#[test]
fn find_actor_by_loose_name_0x008398f0_compares_case_sensitively() {
    assert!(loose_name_match("door_leaf", "door_leaf"));
    assert!(!loose_name_match("door_leaf", "Door_Leaf"));
}

/// 0x008398F0: a different length (0x00839955) or an empty wanted name (0x0083995D) matches nothing.
#[test]
fn find_actor_by_loose_name_0x008398f0_wants_the_same_nonzero_length() {
    assert!(!loose_name_match("leaf", "leaves"));
    assert!(!loose_name_match("", ""));
}

/// 0x008398F0: a mismatched digit just before a '.' is let pass (0x008399BA, 0x008399E8, 0x00839A16, 0x00839A46,
/// 0x00839A77) and the comparison goes on (0x00839A86); a mismatch of any other kind, or one in the last place
/// (0x008399BF), is not.
#[test]
fn find_actor_by_loose_name_0x008398f0_lets_a_digit_before_a_dot_differ() {
    assert!(loose_name_match("leaf1.0", "leaf2.0"));
    assert!(loose_name_match("a1.b2.c", "a9.b3.c"));
    assert!(!loose_name_match("leaf1.0", "leaf2.1"));
    assert!(!loose_name_match("leaf1x0", "leaf2x0"));
    assert!(!loose_name_match("leafa.0", "leafb.0"));
    assert!(!loose_name_match("leaf1", "leaf2"));
}
