//! The ground page's contract (combat's second page: the melee ring and the area-of-effect object, part 5), the properties
//! this turn changed, a property a test, at the boundary a command and a model's build observe: a claim of a place on a
//! target's ring and the target's model built again. The ring's approach ending -5 and the shared end's release (the
//! page's properties 1 and 4 for the attack) are `attack/contract_tests.rs`'s `g1` and `g4`. Each property is exact.

use crate::game::combat::melee_ring::melee_ring_spot;
use crate::math::{Vec2, Vec3};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature in the hero's area, at `at`.
fn creature(world: &mut World, at: Vec3) -> u32 {
    let area = world.get(world.hero()).unwrap().area;
    world.add(ObjectType::Creature, "c", "c", area, at)
}

/// Property 1 (`CCCreature::MeleeRingSpot` 0x006A8EE0, the attacker's slot 39 read at 0x006A8F47, down to `PointFits`
/// 0x007CB0E0): every point a claim fits to the walk grid is fitted with the attacker's own personal space, whatever the
/// caller passed; the swing's lunge, whose call pushes 0.0, is fitted the same way.
#[test]
fn g1_a_claims_points_are_fitted_with_the_attackers_own_personal_space() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let attacker = creature(&mut world, Vec3::new(0.0, 3.0, 0.0));
    let mut f = crate::world::game::human_spaces(&mut world);
    let own = crate::game::combat::attack::reach::per_space(&f, attacker);
    assert!(own > 0.0, "a human's personal space");
    let asked = std::cell::RefCell::new(Vec::new());
    let fits = |_: Vec2, radius: f32| {
        asked.borrow_mut().push(radius);
        Some(0.0)
    };
    assert!(melee_ring_spot(&mut f, attacker, target, true, &fits).is_some());
    assert!(!asked.borrow().is_empty());
    assert!(asked.borrow().iter().all(|r| *r == own), "{:?}", asked.borrow());
    asked.borrow_mut().clear();
    let _ = crate::game::combat::attack::swing::swing_lunge(
        &mut f,
        attacker,
        target,
        crate::game::combat::melee_ring::RingFit::By(&fits),
    );
    assert!(
        asked.borrow().iter().all(|r| *r == own),
        "the lunge: {:?}",
        asked.borrow()
    );
}

/// Property 4 (`CCCreature::CreateMeleeRings` 0x006AC2A0 destroying the rings first, 0x006AC2B4, from `BuildModel`
/// 0x006BDC70 at 0x006BE1E6 and `OnModelLoaded` 0x006C04C0 at 0x006C058E): a target whose model is built again for a new
/// appearance, or loaded, has no claim on its rings; an unchanged rebuild (an equip's) leaves them.
#[test]
fn g4_a_targets_model_built_again_drops_every_claim_on_its_rings() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let attacker = creature(&mut world, Vec3::new(0.0, 3.0, 0.0));
    let claim = |world: &mut World| {
        let mut f = crate::world::game::human_spaces(world);
        assert!(melee_ring_spot(&mut f, attacker, target, true, &|_, _| Some(0.0)).is_some());
        assert_eq!(world.melee.holders(target, 0).len(), 1);
    };
    claim(&mut world);
    crate::game::items::equipment::build_model(
        &mut crate::scripting::commands::Functions::new(&mut world),
        target,
        false,
    );
    assert_eq!(
        world.melee.holders(target, 0).len(),
        1,
        "an unchanged rebuild keeps the rings"
    );
    crate::game::items::equipment::build_model(
        &mut crate::scripting::commands::Functions::new(&mut world),
        target,
        true,
    );
    assert!(
        world.melee.holders(target, 0).is_empty(),
        "a new appearance's rings are empty"
    );
    claim(&mut world);
    crate::world::creature::model_loaded::on_model_loaded(
        &mut world,
        target,
        crate::world::creature::model_loaded::MODEL_LOADED,
    );
    assert!(
        world.melee.holders(target, 0).is_empty(),
        "a model's load makes them empty"
    );
}
