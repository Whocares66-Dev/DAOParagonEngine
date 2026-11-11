//! Contracts of the party's arrival (`GameModeLoading::PlaceParty` 0x006C73C0), through core's public API alone.

use paragon_core::transition::{Arrival, place_party};
use paragon_core::{ObjectType, World};

/// `GameModeLoading::PlaceParty` (0x006C73C0, the safe search at 0x006C762F): the pool walk includes the controlled creature, which
/// is put at the arrival point and then run through `GetSafeLocation` as an active member is, so a blocked arrival point moves it.
#[test]
fn place_party_0x006c73c0_runs_the_controlled_creature_through_the_safe_search() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
    world.get_mut(hero).unwrap().area = area;
    let arrival = Arrival {
        at: [10.0, 20.0, 0.5],
        right: [1.0, 0.0, 0.0],
        ahead: [0.0, 1.0, 0.0],
        facing: 0.0,
    };
    place_party(&mut world, arrival, |_, member, spot| {
        assert_eq!(member, hero);
        assert_eq!(spot, [10.0, 20.0, 0.5], "asked at the arrival point itself");
        Some([13.0, 20.0, 0.5])
    });
    assert_eq!(world.get(hero).unwrap().position, [13.0, 20.0, 0.5]);
    assert!(world.placed.contains(&hero), "the app moves the drawn hero to it");
}
