//! Contracts of the physics scene's rules held in core, through its public API. Each test is named for the exe function
//! whose behaviour it holds.

use paragon_core::physics_actor::loose_name_match;

/// PhysicsObject::FindActorByLooseName 0x008398F0: the names are compared as the characters they are (0x008399B1, 0x008399B4:
/// the raw 16-bit characters), so a node and an actor that differ in letter case are not bound.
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

/// 0x008398F0: a mismatched digit just before a '.' is let pass (0x008399BA, 0x008399E8, 0x00839A16, 0x00839A46, 0x00839A77) and the
/// comparison goes on (0x00839A86); a mismatch of any other kind, or one in the last place (0x008399BF), is not.
#[test]
fn find_actor_by_loose_name_0x008398f0_lets_a_digit_before_a_dot_differ() {
    assert!(loose_name_match("leaf1.0", "leaf2.0"));
    assert!(loose_name_match("a1.b2.c", "a9.b3.c"));
    assert!(!loose_name_match("leaf1.0", "leaf2.1"));
    assert!(!loose_name_match("leaf1x0", "leaf2x0"));
    assert!(!loose_name_match("leafa.0", "leafb.0"));
    assert!(!loose_name_match("leaf1", "leaf2"));
}
