//! The ground page's contract (combat's second page: the melee rings and the area-of-effect object, part 5), a property a
//! test or two, at the boundary a command, a script, the creature's update and a model's build observe: a claim of a place
//! on a target's rings, the target's refresh, the scripts' ring reads, an area of effect's apply, a creature's move and
//! jump, the object's removal and its load. The ring's approach ending -5 and the shared end's release (properties 1 and 4
//! for the attack) are also asked through a whole attack in `attack/contract_tests.rs`'s `g1` and `g4`. Every property is
//! exact: places, lists and events are counts and orders.

use crate::game::combat::aoe::{AoeData, ENTER, EXIT};
use crate::game::combat::melee_ring::{
    RingWalls, Walls, claimants, creatures_in_ring, melee_ring_spot, refresh_melee_ring, release_melee_ring_claim,
    ring_centre, striking_point,
};
use crate::game::effects::EffectData;
use crate::game::effects::life::Notify;
use crate::math::{Vec2, Vec3};
use crate::scripting::commands::Functions;
use crate::scripting::events::EventData;
use crate::test_support::{ANY, Tables};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature in the hero's area, at `at`, facing +Y (a bearing of 0: the arc is measured from there).
fn creature(world: &mut World, at: Vec3) -> u32 {
    let area = world.get(world.hero()).unwrap().area;
    let c = world.add(ObjectType::Creature, "c", "c", area, at);
    world.get_mut(c).unwrap().orientation = Vec3::Y;
    c
}

/// Every point fits, on level ground.
fn open(_: Vec2, _: f32) -> Option<f32> {
    Some(0.0)
}

/// `attacker`'s claim on `target`'s rings over `tables`, every point fitting.
fn claim(world: &mut World, tables: &Tables, attacker: u32, target: u32) -> Option<Vec2> {
    let mut f = Functions::new(world);
    f.data = Some(tables);
    melee_ring_spot(&mut f, attacker, target, true, &open)
}

/// `owner`'s own refresh of its rings (its update's), over `walls`.
fn refresh(world: &mut World, tables: &Tables, owner: u32, walls: &RingWalls<'_>) {
    let mut f = Functions::new(world);
    f.data = Some(tables);
    refresh_melee_ring(&mut f, owner, Walls::Given(walls));
}

/// The bearing of a point from the origin, degrees clockwise from +Y, in [0, 360).
fn bearing(p: Vec2) -> f32 {
    p.x.atan2(p.y).to_degrees().rem_euclid(360.0)
}

/// No table but the defaults: human personal spaces, no arc, no offset.
const PLAIN: Tables = Tables::NONE;

/// Ring 0 with a disabled arc from 45 degrees left of the facing to 45 right (`MeleeRingDisabledStart`, `End`).
const ARC: Tables = Tables {
    floats: &[
        (crate::TABLE_APPEARANCE, "MeleeRingDisabledStart", ANY, -45.0),
        (crate::TABLE_APPEARANCE, "MeleeRingDisabledEnd", ANY, 45.0),
    ],
    ..Tables::NONE
};

/// Ring 0 closed all round: an arc of a whole turn.
const CLOSED: Tables = Tables {
    floats: &[
        (crate::TABLE_APPEARANCE, "MeleeRingDisabledStart", ANY, 0.0),
        (crate::TABLE_APPEARANCE, "MeleeRingDisabledEnd", ANY, 360.0),
    ],
    ..Tables::NONE
};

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

/// Property 2 (`MeleeRing::PlaceFree` 0x007CAED0, `MarkClaimMargin` 0x007CB870): an attacker listed on a ring holds its run
/// and two places each side; a second attacker from the same bearing is given a place beyond them.
#[test]
fn g2_a_claimed_run_and_its_margin_are_refused_to_another_attacker() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let b = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let first = claim(&mut world, &PLAIN, a, target).unwrap();
    let second = claim(&mut world, &PLAIN, b, target).unwrap();
    // A's run of three places (27 degrees) about place 0, and two places of margin each side: the nearest free middle is
    // four places (36 degrees) along.
    let turn = (bearing(second) - bearing(first)).rem_euclid(360.0);
    let turn = turn.min(360.0 - turn);
    assert!(turn >= 36.0 - 0.01, "{first:?} {second:?}");
    assert_eq!(claimants(&world, target, 0), [a, b]);
}

/// Property 2 (`MarkPerceivedBody` 0x007CC870, `MarkMargin` 0x007CB920): a body the target perceives, standing on its ring,
/// takes the places it covers at the target's next refresh, the claims under it gone; the scripts see it there
/// (GetCreaturesInMeleeRing, property 5), and no attacker is given a place it covers.
#[test]
fn g2_a_perceived_body_takes_its_places_at_the_targets_refresh() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let first = claim(&mut world, &PLAIN, a, target).unwrap();
    // A body standing where A's place is.
    let body = creature(&mut world, first.extend(0.0));
    world.get_mut(target).unwrap().creature.perception.insert(body);
    refresh(&mut world, &PLAIN, target, &RingWalls::open());
    assert_eq!(creatures_in_ring(&world, target, -20.0, 20.0, false, 0), [body]);
    let b = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let second = claim(&mut world, &PLAIN, b, target).unwrap();
    assert!(second.distance(first) > 0.85, "{first:?} {second:?}");
}

/// Property 3 (`MeleeRing::MarkDisabledArc` 0x007CB240 from `RefreshMeleeRing` 0x006AC510; `MeleeRing::Clear` 0x007CBDD0):
/// the table's arc closes places only from the owner's first refresh of a ring in use, measured from its facing then. A
/// first claim on a fresh ring meets no arc; after the refresh, an attacker under the arc is given a place outside it.
#[test]
fn g3_the_disabled_arc_closes_places_from_the_owners_first_refresh_of_a_ring_in_use() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let first = claim(&mut world, &ARC, a, target).unwrap();
    assert!(bearing(first) < 9.0, "no arc before a refresh: {first:?}");
    refresh(&mut world, &ARC, target, &RingWalls::open());
    let b = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let second = claim(&mut world, &ARC, b, target).unwrap();
    assert!((45.0..=315.0).contains(&bearing(second)), "{second:?}");
}

/// Property 3 (`MeleeRing::Claim` 0x007CC2B0 at 0x007CC2E2; `NearestUsableRing` 0x007CC1A0, slot 29 0x006A4EA0): a ring whose
/// arc is a whole turn is never claimed, and the strike point passes it over: with no other ring, the creature's position.
#[test]
fn g3_a_ring_closed_all_round_is_never_claimed_and_gives_no_strike_point() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::new(1.0, 2.0, 0.0));
    let a = creature(&mut world, Vec3::new(1.0, 7.0, 0.0));
    assert_eq!(claim(&mut world, &CLOSED, a, target), None);
    let mut f = Functions::new(&mut world);
    f.data = Some(&CLOSED);
    assert_eq!(
        striking_point(&f, target, Vec3::new(1.0, 7.0, 0.0)),
        Vec3::new(1.0, 2.0, 0.0)
    );
}

/// Property 3 (`RefreshMeleeRing` 0x006AC510, the walls; `PlaceFree` 0x007CAED0's near-only test): a place a wall cuts off is
/// given only to an attacker already inside the stand distance.
#[test]
fn g3_a_walled_place_is_given_only_to_an_attacker_already_inside() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let near = creature(&mut world, Vec3::new(0.0, 1.0, 0.0));
    assert!(claim(&mut world, &PLAIN, near, target).is_some());
    let walled = RingWalls {
        ring_clear: &|_, _| false,
        wedge_clear: &|_| false,
        cell_height: &|_| 0.0,
    };
    refresh(&mut world, &PLAIN, target, &walled);
    let far = creature(&mut world, Vec3::new(0.0, -5.0, 0.0));
    assert_eq!(
        claim(&mut world, &PLAIN, far, target),
        None,
        "outside the stand distance"
    );
    assert!(claim(&mut world, &PLAIN, near, target).is_some(), "inside it");
}

/// Property 4 (`CCCreature::CreateMeleeRings` 0x006AC2A0 destroying the rings first, 0x006AC2B4, from `BuildModel`
/// 0x006BDC70 at 0x006BE1E6 and `OnModelLoaded` 0x006C04C0 at 0x006C058E): a target whose model is built again for a new
/// appearance, or loaded, has no claim on its rings; an unchanged rebuild (an equip's) leaves them.
#[test]
fn g4_a_targets_model_built_again_drops_every_claim_on_its_rings() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let attacker = creature(&mut world, Vec3::new(0.0, 3.0, 0.0));
    let held = |world: &mut World| {
        assert!(claim(world, &PLAIN, attacker, target).is_some());
        assert_eq!(claimants(world, target, 0), [attacker]);
    };
    held(&mut world);
    crate::game::items::equipment::build_model(&mut Functions::new(&mut world), target, false);
    assert_eq!(
        claimants(&world, target, 0),
        [attacker],
        "an unchanged rebuild keeps the rings"
    );
    crate::game::items::equipment::build_model(&mut Functions::new(&mut world), target, true);
    assert!(
        claimants(&world, target, 0).is_empty(),
        "a new appearance's rings are empty"
    );
    held(&mut world);
    crate::world::creature::model_loaded::on_model_loaded(
        &mut Functions::new(&mut world),
        target,
        crate::world::creature::model_loaded::MODEL_LOADED,
    );
    assert!(
        claimants(&world, target, 0).is_empty(),
        "a model's load makes them empty"
    );
}

/// Property 5 (GetMeleeRingPosition 0x0066CAC0): ring i's stored centre; none (the script's (0, 0, 0)) for an object that is
/// not a creature or an index at or past the ring count.
#[test]
fn g5_get_melee_ring_position_answers_a_rings_stored_centre() {
    let mut world = World::default();
    let c = creature(&mut world, Vec3::new(1.0, 2.0, 3.0));
    let area = world.get(c).unwrap().area;
    let chest = world.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let mut f = Functions::new(&mut world);
    assert_eq!(ring_centre(&mut f, c, 0), Some(Vec3::new(1.0, 2.0, 3.0)));
    assert_eq!(ring_centre(&mut f, c, 1), None);
    assert_eq!(ring_centre(&mut f, c, -1), None);
    assert_eq!(ring_centre(&mut f, chest, 0), None);
}

/// Property 5 (`MeleeRing::Clear` 0x007CBDD0; GetCreaturesInMeleeRing 0x006712F0): a ring nobody claims is emptied at its
/// owner's refresh, its bodies with it.
#[test]
fn g5_a_ring_nobody_claims_has_no_bodies_after_its_owners_refresh() {
    let mut world = World::default();
    let target = creature(&mut world, Vec3::ZERO);
    let a = creature(&mut world, Vec3::new(0.0, 5.0, 0.0));
    let first = claim(&mut world, &PLAIN, a, target).unwrap();
    let body = creature(&mut world, first.extend(0.0));
    world.get_mut(target).unwrap().creature.perception.insert(body);
    refresh(&mut world, &PLAIN, target, &RingWalls::open());
    assert_eq!(creatures_in_ring(&world, target, 0.0, 360.0, false, 0), [body]);
    release_melee_ring_claim(&mut world, a, target);
    refresh(&mut world, &PLAIN, target, &RingWalls::open());
    assert!(creatures_in_ring(&world, target, 0.0, 360.0, false, 0).is_empty());
}

/// `persistent.gda` (table 96)'s row of a sphere of radius 3.
const SPHERE_ROW: i32 = 1;
const SPHERE: Tables = Tables {
    floats: &[(96, "Radius", SPHERE_ROW, 3.0)],
    strings: &[(96, "Shape", SPHERE_ROW, "C"), (96, "Label", SPHERE_ROW, "AOE_TEST")],
    ..Tables::NONE
};
/// The effect's ability.
const ABILITY: i32 = 7;

/// An area-of-effect effect of the sphere's row, from `creator`, applied at `at` when its holder is an area.
fn aoe_effect(creator: u32, at: Vec3) -> EffectData {
    EffectData {
        id: 41,
        kind: crate::game::effects::TYPE_AOE,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        creator,
        ability: ABILITY,
        script: crate::game::effects::Arguments {
            ints: vec![SPHERE_ROW],
            vectors: vec![at, Vec3::ZERO],
            ..crate::game::effects::Arguments::default()
        },
        ..Default::default()
    }
}

/// The type-5 apply handler on `holder`, its scripts told or not: the area of effect it made.
fn apply(world: &mut World, holder: u32, e: &mut EffectData, notify: Notify) -> u32 {
    let mut f = Functions::new(world);
    f.data = Some(&SPHERE);
    f.apply_area_of_effect(holder, e, notify);
    e.script.objects[0]
}

/// The ENTER and EXIT events queued since, in order: (the object told, the event).
fn crossings(world: &mut World) -> Vec<(u32, EventData)> {
    std::iter::from_fn(|| world.next_due_to())
        .map(|(to, q)| (to, q.event))
        .filter(|(_, e)| e.kind == ENTER || e.kind == EXIT)
        .collect()
}

/// An area of its own, the holder an effect at a location is applied to.
fn an_area(world: &mut World) -> u32 {
    let module = world.module();
    world.add(ObjectType::Area, "a", "a", module, Vec3::ZERO)
}

/// A living creature in `area` at `at`.
fn living(world: &mut World, area: u32, at: Vec3) -> u32 {
    let c = world.add(ObjectType::Creature, "c", "c", area, at);
    world.set_dead_for_test(c, false);
    c
}

/// Property 6 (`ApplyAreaOfEffect` 0x007A0230, `SetLocation` 0x007E60D0, `ScanCreatures` 0x007E5950, the event 0x00698850):
/// each living creature inside is listed and its ENTER (8) queued to the object, creator the effect's, target the creature,
/// int 0 the ability, object 0 the object; one outside is neither.
#[test]
fn g6_an_area_effects_placement_lists_those_inside_and_queues_their_enter() {
    let mut world = World::default();
    let area = an_area(&mut world);
    let inside = living(&mut world, area, Vec3::new(1.0, 0.0, 0.0));
    let outside = living(&mut world, area, Vec3::new(10.0, 0.0, 0.0));
    let caster = world.hero();
    crossings(&mut world);
    let aoe = apply(&mut world, area, &mut aoe_effect(caster, Vec3::ZERO), Notify::Told);
    assert_eq!(crate::game::combat::aoe::creatures_in(&world, aoe), [inside]);
    assert!(!crate::game::combat::aoe::listed(&world, outside, aoe));
    let due = crossings(&mut world);
    assert_eq!(due.len(), 1, "{due:?}");
    let (to, e) = &due[0];
    assert_eq!(
        (*to, e.kind, e.creator, e.target, e.ints.clone(), e.objects.clone()),
        (aoe, ENTER, caster, inside, vec![ABILITY], vec![aoe])
    );
}

/// Property 6 (0x007A0435..0x007A047D): with the holder's scripts not told, those inside are listed with no ENTER.
#[test]
fn g6_a_quiet_holders_area_effect_lists_those_inside_with_no_enter() {
    let mut world = World::default();
    let area = an_area(&mut world);
    let inside = living(&mut world, area, Vec3::new(1.0, 0.0, 0.0));
    crossings(&mut world);
    let caster = world.hero();
    let aoe = apply(&mut world, area, &mut aoe_effect(caster, Vec3::ZERO), Notify::Quiet);
    assert_eq!(crate::game::combat::aoe::creatures_in(&world, aoe), [inside]);
    assert!(crossings(&mut world).is_empty());
}

/// Property 7 (`CCCreature::RefreshTriggerMembership` 0x006B2F70, `UpdateTriggerSet` 0x006AE100): a creature's position set
/// lists it in the regions holding its new place before the call returns, ENTER queued for one entered and EXIT for one
/// left; a dead creature is in none.
#[test]
fn g7_a_creatures_position_set_diffs_its_regions_inside_the_call() {
    let mut world = World::default();
    let area = an_area(&mut world);
    let walker = living(&mut world, area, Vec3::new(10.0, 0.0, 0.0));
    let caster = world.hero();
    let aoe = apply(&mut world, area, &mut aoe_effect(caster, Vec3::ZERO), Notify::Told);
    crossings(&mut world);
    let step = |world: &mut World, to: Vec3| {
        let was = std::mem::replace(&mut world.get_mut(walker).unwrap().position, to);
        crate::game::combat::aoe::position_set(world, walker, was);
    };
    let kinds =
        |world: &mut World| -> Vec<(u32, i32)> { crossings(world).into_iter().map(|(to, e)| (to, e.kind)).collect() };
    step(&mut world, Vec3::new(1.0, 0.0, 0.0));
    assert!(crate::game::combat::aoe::listed(&world, walker, aoe));
    assert_eq!(kinds(&mut world), [(aoe, ENTER)]);
    step(&mut world, Vec3::new(10.0, 0.0, 0.0));
    assert!(!crate::game::combat::aoe::listed(&world, walker, aoe));
    assert_eq!(kinds(&mut world), [(aoe, EXIT)]);
    world.set_dead_for_test(walker, true);
    step(&mut world, Vec3::new(1.0, 0.0, 0.0));
    assert!(
        !crate::game::combat::aoe::listed(&world, walker, aoe),
        "a dead creature is in none"
    );
}

/// Property 8 (`RemoveFromArea` 0x007E5670, `ExitListedCreatures(1)` 0x007E5560): at the object's removal every listed
/// creature still inside is taken off (its EXIT run at once, not queued). The EXIT a listed creature standing outside does
/// not get is a script's to see, and is asked by aoe.rs's tests with the plate's script.
#[test]
fn g8_the_removal_exits_the_listed_creatures_still_inside() {
    let mut world = World::default();
    let area = an_area(&mut world);
    let stays = living(&mut world, area, Vec3::new(1.0, 0.0, 0.0));
    let left = living(&mut world, area, Vec3::new(2.0, 0.0, 0.0));
    let caster = world.hero();
    let aoe = apply(&mut world, area, &mut aoe_effect(caster, Vec3::ZERO), Notify::Told);
    // `left` is moved out with no diff of its own: its listing stands until its next position set.
    world.get_mut(left).unwrap().position = Vec3::new(10.0, 0.0, 0.0);
    crate::game::combat::aoe::area_of_effect_effect_ended(&mut world, aoe);
    Functions::new(&mut world).area_of_effect_destroy_event(aoe);
    assert!(world.get(aoe).is_none());
    assert!(!crate::game::combat::aoe::listed(&world, stays, aoe));
    assert!(
        crossings(&mut world).iter().all(|(_, e)| e.kind != EXIT),
        "the removal's EXIT is run, not queued"
    );
}

/// Property 9 (`ReattachAreasOfEffect` 0x006B3070, `ReattachToOwner` 0x007E5D80): the owner of an attached area effect
/// placed again while active and alive: every other listed creature inside gets EXIT at once and a queued ENTER, and the
/// owner neither.
#[test]
fn g9_an_owners_placement_gives_the_others_inside_exit_then_enter() {
    let mut world = World::default();
    let area = an_area(&mut world);
    let owner = living(&mut world, area, Vec3::ZERO);
    let other = living(&mut world, area, Vec3::new(1.0, 0.0, 0.0));
    let aoe = apply(&mut world, owner, &mut aoe_effect(owner, Vec3::ZERO), Notify::Told);
    crossings(&mut world);
    Functions::new(&mut world).carry_attached(owner);
    let due: Vec<(u32, i32, u32)> = crossings(&mut world)
        .into_iter()
        .map(|(to, e)| (to, e.kind, e.target))
        .collect();
    assert_eq!(due, [(aoe, ENTER, other)]);
    assert!(crate::game::combat::aoe::listed(&world, other, aoe));
}

/// Property 10 (`CCAreaOfEffectObject::Load` 0x007E5060, through `read_fields`): the object returns with its row, shape,
/// sizes, creator, time left, duration type, ability, flags and stationary, and its first heartbeat not pending, so a
/// loaded area effect never has the engine's heartbeat again.
#[test]
fn g10_a_loaded_area_effect_keeps_its_saved_fields_and_has_no_heartbeat_pending() {
    let mut world = World::default();
    let area = world.get(world.hero()).unwrap().area;
    let id = world.add(ObjectType::AreaOfEffect, "e", "", area, Vec3::ZERO);
    let saved = AoeData {
        row: SPHERE_ROW,
        shape: b'S',
        radius: 3.0,
        creator: 5,
        duration_ms: 4000,
        duration_type: crate::game::effects::DURATION_TEMPORARY,
        ability: ABILITY,
        flags: 2,
        stationary: true,
        ..AoeData::default()
    };
    let mut f = Functions::new(&mut world);
    f.data = Some(&SPHERE);
    crate::game::combat::aoe::read_fields(&mut f, id, saved.clone());
    let a = world.get(id).unwrap().aoe.clone().unwrap();
    let fields = |a: &AoeData| {
        (
            a.row,
            a.shape,
            a.radius,
            a.creator,
            a.duration_ms,
            a.duration_type,
            a.ability,
            a.flags,
            a.stationary,
        )
    };
    assert_eq!(fields(&a), fields(&saved));
    assert!(!a.heartbeat_pending);
}
