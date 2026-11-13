//! Contracts of the explore mode's marking of the aimed area, through core's public API (the exe's address in each name).

use paragon_core::{ObjectType, RoomMask, World, creatures_near, rebuild_creature_trees};

/// GameModeExplore::MarkAimedArea 0x00710B90 (0x00710E09): the creatures of the second pass come only from the area's room query
/// about the aim's centre, a sphere of radius + 5 in three dimensions, inclusive: a creature beyond it, or one in no room, is
/// not met, and with no tree built nothing is.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_meets_only_the_creatures_the_room_query_returns() {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), [0.0; 3]);
    let near = w.add(ObjectType::Creature, "near", "near", area, [3.0, 0.0, 0.0]);
    // The aiming creature is the controlled one: its area's tree is the one World_Update rebuilds (0x00686C31).
    w.party_state.selection = vec![near];
    let high = w.add(ObjectType::Creature, "high", "high", area, [0.0, 0.0, 9.0]);
    let homeless = w.add(ObjectType::Creature, "homeless", "homeless", area, [1.0, 0.0, 0.0]);
    assert!(
        creatures_near(&w, area, RoomMask::ALL, [0.0; 3], 6.0).is_empty(),
        "no tree built"
    );
    rebuild_creature_trees(&mut w, &|_, _, id| id != homeless, &|_, _| RoomMask::ALL);
    let met = creatures_near(&w, area, RoomMask::ALL, [0.0; 3], 6.0);
    assert!(met.contains(&near));
    assert!(!met.contains(&high), "the distance is the sphere's, not the ground's");
    assert!(!met.contains(&homeless), "a creature in no room is not in the tree");
}
