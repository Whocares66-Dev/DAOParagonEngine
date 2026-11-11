//! Contracts of `CCObject::ReadFields` 0x0069AAD0 on an `.are` instance's reaction block, through core's public API.

use paragon_core::area_rules::{InstanceReactions, LAST_HOSTILE_ACTOR};

mod common;

/// 0x0069B0CB: a field the instance has replaces the object's value; one it lacks leaves it. The override pair is the
/// `reaction_override` state (present while overridden, its value the hostility).
#[test]
fn read_fields_0x0069b0cb_reaction_override_and_last_hostile_actor() {
    let (mut w, area) = common::world();
    let c = common::creature(&mut w, area, 1, [0.0; 3]);
    w.read_instance_reactions(c, &InstanceReactions::default());
    assert!(!w.get(c).unwrap().state.contains_key("reaction_override"));
    assert!(!w.get(c).unwrap().state.contains_key(LAST_HOSTILE_ACTOR));

    w.read_instance_reactions(
        c,
        &InstanceReactions {
            last_hostile_actor: Some(7),
            group_overridden: Some(1),
            group_force_hostile: Some(1),
            ..Default::default()
        },
    );
    let o = w.get(c).unwrap();
    assert_eq!(o.state.get(LAST_HOSTILE_ACTOR), Some(&7));
    assert_eq!(o.state.get("reaction_override"), Some(&1));

    // An instance without the three leaves them.
    w.read_instance_reactions(c, &InstanceReactions::default());
    assert_eq!(w.get(c).unwrap().state.get("reaction_override"), Some(&1));

    // Overridden 0 takes the override off.
    w.read_instance_reactions(
        c,
        &InstanceReactions {
            group_overridden: Some(0),
            ..Default::default()
        },
    );
    assert!(!w.get(c).unwrap().state.contains_key("reaction_override"));
}

/// 0x0069B0B1: each EventListeners record is appended with its ids.
#[test]
fn read_fields_0x0069b0b1_event_listeners_are_registered() {
    let (mut w, area) = common::world();
    let c = common::creature(&mut w, area, 1, [0.0; 3]);
    w.read_instance_reactions(
        c,
        &InstanceReactions {
            listeners: vec![(3, vec![11, 12]), (4, vec![13])],
            ..Default::default()
        },
    );
    assert_eq!(w.listeners_of(c, 3), [11, 12]);
    assert_eq!(w.listeners_of(c, 4), [13]);
}
