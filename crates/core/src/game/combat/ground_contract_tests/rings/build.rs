//! The rings' requirements: the build, `CCCreature::CreateMeleeRings` (0x006AC2A0), and the centres,
//! `CCCreature::UpdateMeleeRingCentre` (0x006A3060).

use super::*;
use crate::game::combat::melee_ring::update_melee_ring_centre;

/// A creature of `row` at `at` with crust nodes `nodes`.
fn with_nodes(world: &mut World, row: i32, at: Vec3, nodes: &[(i32, Vec3)]) -> u32 {
    let c = creature(world, row, at);
    world.get_mut(c).unwrap().creature.crust_nodes = nodes.to_vec();
    c
}

/// Every ring centre `c` has, ring 0 first, as GetMeleeRingPosition answers them up to the first index with none.
fn centres(world: &mut World, c: u32) -> Vec<Vec3> {
    (0..).map_while(|i| ring_centre(&mut with_book(world), c, i)).collect()
}

/// Ring 0's centre made from where the creature stands, its offset along the facing.
const OFFSET_CENTRE: Vec3 = Vec3::new(0.0, MOST_OFFSET * OFFSET_SHARE, 0.0);

/// When a creature's model is built, the creature shall immediately have ring 0 and then one ring per meleering table's
/// row, each on its node's first entry, else on the position. [CreateMeleeRings 0x006AC2A0: 0x006AC409, 0x006AC42D,
/// 0x006AC4F9; UpdateMeleeRingCentre 0x006A3060: 0x006A3092, 0x006A30C7]
#[test]
fn a_built_creature_has_ring_0_and_a_ring_for_each_meleering_row() {
    /// (case, appearance, where it stands, its crust nodes, the centres of its rings in order)
    struct Case(&'static str, i32, Vec3, &'static [(i32, Vec3)], &'static [Vec3]);
    const ORIGIN: Vec3 = Vec3::ZERO;
    const HAND_L: Vec3 = Vec3::new(3.0, 0.0, 0.0);
    const HAND_R: Vec3 = Vec3::new(-3.0, 0.0, 0.0);
    const ASIDE: Vec3 = Vec3::new(3.0, 4.0, 0.5);
    const OFF_ASIDE: Vec3 = Vec3::new(3.0, 4.0 + MOST_OFFSET * OFFSET_SHARE, 0.5);
    const FIRST_L: Vec3 = Vec3::new(5.0, 0.0, 1.0);
    const CASES: &[Case] = &[
        Case(
            "a human: ring 0 alone, on its position",
            HUMAN,
            Vec3::new(1.0, 2.0, 3.0),
            &[],
            &[Vec3::new(1.0, 2.0, 3.0)],
        ),
        Case(
            "a dragon: 125's ring, 126's, and 127 without the row ends them",
            HANDS,
            ORIGIN,
            &[(LEFT, HAND_L), (RIGHT, HAND_R), (NEVER, Vec3::new(0.0, 30.0, 0.0))],
            &[OFFSET_CENTRE, HAND_L, HAND_R],
        ),
        Case(
            "rings whose nodes it lacks are on its position",
            HANDS,
            ASIDE,
            &[],
            &[OFF_ASIDE, ASIDE, ASIDE],
        ),
        Case(
            "a ring on its node's first entry",
            HANDS,
            ORIGIN,
            &[
                (RIGHT, Vec3::new(-5.0, 0.0, 1.0)),
                (LEFT, FIRST_L),
                (LEFT, Vec3::new(9.0, 9.0, 9.0)),
            ],
            &[OFFSET_CENTRE, FIRST_L, Vec3::new(-5.0, 0.0, 1.0)],
        ),
        Case("two rings", TWO, ORIGIN, &[(LEFT, HAND_L)], &[ORIGIN, HAND_L]),
    ];
    for &Case(case, row, at, nodes, want) in CASES {
        let mut world = World::default();
        let c = with_nodes(&mut world, row, at, nodes);
        let got = centres(&mut world, c);
        assert_eq!(got.len(), want.len(), "{case}: {got:?}");
        for (g, w) in got.iter().zip(want) {
            assert!(near(*g, *w), "{case}: {got:?}");
        }
    }
}

/// When a creature's model is built, each ring shall immediately have the radius of its space and 1.3 m: the personal
/// space, its row's Radius, or the ring before's where the row lacks it. [CreateMeleeRings 0x006AC2A0:
/// 0x006AC3B0..0x006AC3C4, 0x006AC438..0x006AC481; BuildPlaces 0x007CB400]
#[test]
fn each_ring_is_its_space_and_1_3_m_wide() {
    /// (case, appearance, the ring's node and where it is asked from, its space)
    type Case = (&'static str, i32, Option<i32>, f32);
    const AT: Vec3 = Vec3::new(50.0, 0.0, 0.0);
    let cases: [Case; 8] = [
        ("a human's ring 0", HUMAN, None, HUMAN_SPACE),
        ("a wide creature's ring 0", WIDE, None, WIDE_SPACE),
        ("a broodmother's ring 0", BROOD, None, BROOD_SPACE),
        (
            "a meleering ring takes its row's Radius",
            HANDS,
            Some(LEFT),
            LEFT_RADIUS,
        ),
        (
            "the next meleering ring takes its own",
            HANDS,
            Some(RIGHT),
            RIGHT_RADIUS,
        ),
        (
            "a row lacking Radius keeps ring 0's space",
            SPARSE,
            Some(LEFT),
            HALF_SPACE,
        ),
        ("the next row's own Radius", SPARSE, Some(RIGHT), SPARSE_RADIUS),
        ("a ring wider than its creature's", EDGE, Some(LEFT), EDGE_RADIUS),
    ];
    for (case, row, node, space) in cases {
        let mut world = World::default();
        let nodes: Vec<(i32, Vec3)> = node.map(|n| (n, AT)).into_iter().collect();
        let c = with_nodes(&mut world, row, Vec3::ZERO, &nodes);
        let from = if node.is_some() { AT } else { Vec3::ZERO };
        let (got_centre, got) = nearest(&mut world, c, from).expect(case);
        assert!(near(got_centre, from), "{case}: the ring asked, {got_centre:?}");
        assert!((got - radius(space)).abs() < CLOSE, "{case}: {got}");
    }
}

/// When ring 0's centre is made, the creature shall immediately place it at its position plus its MeleeRingOffset,
/// held to 0.5 either way and times 0.6, times its orientation vector as stored. [CreateMeleeRings 0x006AC2A0:
/// 0x006AC346..0x006AC39E; UpdateMeleeRingCentre 0x006A3060: 0x006A3103..0x006A313E]
#[test]
fn ring_0_is_centred_off_the_position_by_its_offset_along_the_orientation() {
    /// (case, appearance, orientation vector, ring 0's centre for a creature at the origin)
    type Case = (&'static str, i32, Vec3, Vec3);
    let cases: [Case; 5] = [
        ("no offset: the position", HUMAN, Vec3::Y, Vec3::ZERO),
        (
            "the offset's share along the facing",
            OFFSET_ROW,
            Vec3::Y,
            Vec3::new(0.0, OFFSET * OFFSET_SHARE, 0.0),
        ),
        (
            "an offset past the limit forward is held to it",
            FAR_FORWARD,
            Vec3::Y,
            OFFSET_CENTRE,
        ),
        (
            "and backward",
            FAR_BACK,
            Vec3::Y,
            Vec3::new(0.0, -MOST_OFFSET * OFFSET_SHARE, 0.0),
        ),
        (
            "a tilted orientation longer than a unit, as stored",
            OFFSET_ROW,
            Vec3::new(0.0, 2.0, 1.0),
            Vec3::new(0.0, 2.0 * OFFSET * OFFSET_SHARE, OFFSET * OFFSET_SHARE),
        ),
    ];
    for (case, row, orientation, want) in cases {
        let mut world = World::default();
        let c = creature(&mut world, row, Vec3::ZERO);
        world.get_mut(c).unwrap().orientation = orientation;
        let got = centre(&mut world, c, 0);
        assert!(near(got, want), "{case}: {got:?}");
    }
}

/// After a ring's centre is made, the ring shall keep it until the centre is made again by the client pass's centre
/// update, by the owner's refresh while it is not shown, or by a build. [UpdateMeleeRingCentre 0x006A3060 at
/// 0x006A313E, from AIUpdate 0x006BD4D0 at 0x006BD5F4; RefreshMeleeRing 0x006AC510 at 0x006AC51F, 0x006AC54C]
#[test]
fn a_rings_centre_stays_until_it_is_made_again() {
    #[derive(Clone, Copy)]
    enum Remake {
        Nothing,
        ClientPass,
        RefreshShown,
        RefreshHidden,
    }
    /// (case, what runs after the creature moved, turned and its node moved, whether the centres are made again)
    type Case = (&'static str, Remake, bool);
    let cases: [Case; 4] = [
        ("nothing run: the old centres", Remake::Nothing, false),
        ("the client pass's centre update", Remake::ClientPass, true),
        ("the refresh of a creature shown", Remake::RefreshShown, false),
        ("the refresh of a creature not shown", Remake::RefreshHidden, true),
    ];
    let (old_node, new_node, new_at) = (
        Vec3::new(5.0, 0.0, 0.0),
        Vec3::new(7.0, 0.0, 0.0),
        Vec3::new(10.0, 0.0, 0.0),
    );
    for (case, remake, again) in cases {
        let mut world = World::default();
        let c = with_nodes(&mut world, HANDS, Vec3::ZERO, &[(LEFT, old_node)]);
        let _ = centres(&mut world, c);
        let o = world.get_mut(c).unwrap();
        o.position = new_at;
        o.orientation = Vec3::X;
        o.creature.crust_nodes = vec![(LEFT, new_node)];
        match remake {
            Remake::Nothing => {}
            Remake::ClientPass => update_melee_ring_centre(&mut world, c),
            Remake::RefreshShown => refresh_open(&mut world, c),
            Remake::RefreshHidden => {
                world.get_mut(c).unwrap().scene = crate::world::objects::scene::Scene::gone();
                refresh_open(&mut world, c);
            }
        }
        let want = if again {
            [new_at + Vec3::X * MOST_OFFSET * OFFSET_SHARE, new_node]
        } else {
            [OFFSET_CENTRE, old_node]
        };
        let got = centres(&mut world, c);
        assert!(near(got[0], want[0]) && near(got[1], want[1]), "{case}: {got:?}");
    }
}

/// When a creature's model is built for a new appearance or loaded, its rings shall immediately hold no claim and no
/// body and be those of its appearance now. [CreateMeleeRings 0x006AC2A0 at 0x006AC2B4, from BuildModel 0x006BDC70 at
/// 0x006BE1E6 and OnModelLoaded 0x006C04C0 at 0x006C058E]
#[test]
fn a_model_built_for_a_new_appearance_or_loaded_drops_every_claim_and_body() {
    let mut world = World::default();
    let target = creature(&mut world, ALWAYS, Vec3::ZERO);
    let attacker = creature(&mut world, HUMAN, Vec3::new(0.0, 3.0, 0.0));
    let body = creature(
        &mut world,
        NARROW,
        at_bearing(Vec3::ZERO, middle(20), radius(HUMAN_SPACE)),
    );
    let held = |world: &mut World| {
        assert!(claim(world, attacker, target).is_some());
        perceive(world, target, &[body]);
        refresh_open(world, target);
        assert_eq!(holders(world, target, 0), [attacker]);
        assert_eq!(bodies_on(world, target, 0, 20), [body]);
    };
    held(&mut world);
    crate::game::items::equipment::build_model(&mut with_book(&mut world), target, false);
    assert_eq!(
        holders(&world, target, 0),
        [attacker],
        "a build of the same appearance keeps the claim"
    );
    assert_eq!(bodies_on(&world, target, 0, 20), [body], "and the body");
    world.get_mut(target).unwrap().appearance = WIDE;
    crate::game::items::equipment::build_model(&mut with_book(&mut world), target, true);
    assert!(
        holders(&world, target, 0).is_empty(),
        "a new appearance's rings hold no claim"
    );
    assert!(bodies_on(&world, target, 0, 20).is_empty(), "nor any body");
    let (_, wide) = nearest(&mut world, target, Vec3::ZERO).unwrap();
    assert!(
        (wide - radius(WIDE_SPACE)).abs() < CLOSE,
        "the new appearance's ring: {wide}"
    );
    world.get_mut(target).unwrap().appearance = ALWAYS;
    crate::game::items::equipment::build_model(&mut with_book(&mut world), target, true);
    held(&mut world);
    crate::world::creature::model_loaded::on_model_loaded(
        &mut with_book(&mut world),
        target,
        crate::world::creature::model_loaded::MODEL_LOADED,
    );
    assert!(holders(&world, target, 0).is_empty(), "a model's load holds no claim");
    assert!(bodies_on(&world, target, 0, 20).is_empty(), "nor any body");
}
