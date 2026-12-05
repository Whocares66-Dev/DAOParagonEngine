//! The rings' requirements: a claim, the target's `MeleeRingSpot` (slot 38, 0x006A8EE0) through
//! `MeleeRings::ClaimNearest` (0x007CC5B0), `MeleeRing::Claim` (0x007CC2B0) and `MeleeRing::StandPoint` (0x007CBA90).

use super::*;
use crate::game::combat::melee_ring::melee_place;

/// The point `attacker` is given on `target`'s ring `ring`: its bearing and its distance from the ring's centre.
fn polar(world: &mut World, target: u32, ring: i32, p: Vec2) -> (f32, f32) {
    let c = centre(world, target, ring).xy();
    (bearing(p, c), p.distance(c))
}

/// When an attacker asks a creature's ring, the melee ring shall immediately answer the point on the middle ray of the
/// place under its bearing, R - 0.1 + its personal space and ring 0 offset out. [MeleeRingSpot 0x006A8EE0: 0x006A8F0F,
/// 0x006A8F47, 0x006A8F61; Claim 0x007CC2B0: 0x007CC2FB..0x007CC313, 0x007CC346; PlaceOfPoint 0x007CAF60; StandPoint
/// 0x007CBA90]
#[test]
fn a_claim_answers_the_middle_of_the_place_under_the_attacker_at_the_stand_distance() {
    /// A claim's case: the target's row and crust nodes, the attacker's row and place, and the ring, place and distance
    /// from the ring's centre it is given.
    struct Case {
        case: &'static str,
        target_row: i32,
        nodes: &'static [(i32, Vec3)],
        attacker_row: i32,
        at: Vec3,
        ring: i32,
        place: usize,
        distance: f32,
    }
    /// A claim on a target of `target_row` with no crust nodes, given ring 0.
    fn on_ring_0(
        case: &'static str,
        target_row: i32,
        attacker_row: i32,
        at: Vec3,
        place: usize,
        distance: f32,
    ) -> Case {
        Case {
            case,
            target_row,
            nodes: &[],
            attacker_row,
            at,
            ring: 0,
            place,
            distance,
        }
    }
    const T: Vec3 = xyz(10.0, 10.0, 0.0);
    const NORTH: Vec3 = xyz(10.0, 15.0, 0.0);
    const HAND: Vec3 = xyz(13.0, 10.0, 0.0);
    const DRAGON_NODES: &[(i32, Vec3)] = &[(LEFT, HAND), (RIGHT, xyz(7.0, 10.0, 0.0))];
    let human = stand(radius(HUMAN_SPACE), HUMAN_SPACE, 0.0);
    let on_hand = stand(radius(LEFT_RADIUS), HUMAN_SPACE, 0.0);
    let thirteen = at_bearing(T, 13.0, RING_FAR);
    let wide_attacker = stand(radius(HUMAN_SPACE), WIDE_SPACE, 0.0);
    let offset = stand(radius(HUMAN_SPACE), HUMAN_SPACE, OFFSET * OFFSET_SHARE);
    let wide_target = stand(radius(WIDE_SPACE), HUMAN_SPACE, 0.0);
    let dragon = on_ring_0("a dragon's nearer hand", HANDS, HUMAN, T, 0, 0.0);
    #[rustfmt::skip]
    let cases = [
        on_ring_0("due north: place 0", HUMAN, HUMAN, NORTH, 0, human),
        on_ring_0("due east: place 10", HUMAN, HUMAN, xyz(15.0, 10.0, 0.0), 10, human),
        on_ring_0("just west of north: the last place", HUMAN, HUMAN, xyz(9.99, 15.0, 0.0), 39, human),
        on_ring_0("a bearing inside a place: that place", HUMAN, HUMAN, thirteen, 1, human),
        on_ring_0("far above the ring: as if level", HUMAN, HUMAN, xyz(10.0, 15.0, 50.0), 0, human),
        on_ring_0("on the centre: due east", HUMAN, HUMAN, T, 10, human),
        on_ring_0("a wider attacker farther out", HUMAN, WIDE, NORTH, 0, wide_attacker),
        on_ring_0("the attacker's own ring offset", HUMAN, OFFSET_ROW, NORTH, 0, offset),
        on_ring_0("not the target's offset", OFFSET_ROW, HUMAN, NORTH, 0, human),
        on_ring_0("a wide target's ring", WIDE, HUMAN, NORTH, 0, wide_target),
        Case { at: xyz(18.0, 10.0, 0.0), nodes: DRAGON_NODES, ring: 1, place: 10, distance: on_hand, ..dragon },
    ];
    for Case {
        case,
        target_row,
        nodes,
        attacker_row,
        at,
        ring,
        place,
        distance,
    } in cases
    {
        let mut world = World::default();
        let target = creature(&mut world, target_row, T);
        world.model_state_mut(target).unwrap().posed.crust_nodes = nodes.to_vec();
        let attacker = creature(&mut world, attacker_row, at);
        let p = claim(&mut world, attacker, target).expect(case);
        let (b, d) = polar(&mut world, target, ring, p);
        assert!((b - middle(place)).abs() < 1e-3, "{case}: bearing {b}");
        assert!((d - distance).abs() < RING_CLOSE, "{case}: distance {d}");
        assert_eq!(holders(&world, target, ring as usize), [attacker], "{case}");
    }
}

/// If the attacker or the target is no creature, then the melee ring shall immediately give no place and list no
/// claimant. [MeleeRingSpot 0x006A8EE0 at 0x006A8EFC, GetCreatureById 0x005D58C0]
#[test]
fn an_attacker_or_a_target_that_is_no_creature_is_given_no_place() {
    let mut world = World::default();
    let target = creature(&mut world, HUMAN, Vec3::ZERO);
    let attacker = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
    let area = world.place(target).unwrap().area;
    let chest = world.add(ObjectType::Placeable, "p", "p", area, xyz(0.0, RING_FAR, 0.0));
    let missing = (1..u32::MAX).find(|id| world.get(*id).is_none()).unwrap();
    // (case, attacker, target)
    let cases = [
        ("a placeable attacking", chest, target),
        ("an id naming no object attacking", missing, target),
        ("a placeable attacked", attacker, chest),
        ("an id naming no object attacked", attacker, missing),
    ];
    for (case, a, t) in cases {
        assert_eq!(claim(&mut world, a, t), None, "{case}");
        assert!(holders(&world, target, 0).is_empty(), "{case}");
    }
}

/// When the place under the attacker is not free to it, the melee ring shall immediately try the places in this order:
/// the one under it, one below, one above, two below, two above, and on round the ring. [Claim 0x007CC2B0:
/// 0x007CC3B3..0x007CC3C8, 0x007CC439..0x007CC446]
#[test]
fn a_claim_tries_the_places_in_this_order() {
    #[derive(Clone, Copy)]
    enum Shut {
        /// A wall over the places' triangles: near-only to an attacker from afar.
        Wall,
        /// No point that fits the walk grid over them.
        NoFit,
    }
    /// An order's case: how the places are shut, which, and the place given.
    struct Case {
        case: &'static str,
        shut: Shut,
        places: &'static [usize],
        given: usize,
    }
    const fn row(case: &'static str, shut: Shut, places: &'static [usize], given: usize) -> Case {
        Case {
            case,
            shut,
            places,
            given,
        }
    }
    const ALL_BUT_20: [usize; 39] = {
        let mut out = [0; 39];
        let mut i = 0;
        while i < 39 {
            out[i] = if i < 20 { i } else { i + 1 };
            i += 1;
        }
        out
    };
    let cases = [
        row("the place under it", Shut::Wall, &[], 0),
        row("then one below", Shut::Wall, &[0], 39),
        row("then one above", Shut::Wall, &[0, 39], 1),
        row("then two below", Shut::Wall, &[0, 39, 1], 38),
        row("then two above", Shut::Wall, &[0, 39, 1, 38], 2),
        row("a place with no point that fits is passed over", Shut::NoFit, &[0], 39),
        row("and on round the ring", Shut::NoFit, &ALL_BUT_20, 20),
    ];
    for Case {
        case,
        shut,
        places,
        given: want,
    } in cases
    {
        let mut world = World::default();
        let target = creature(&mut world, ALWAYS, Vec3::ZERO);
        let shut_here = |p: Vec2| places.contains(&place_of(p, Vec2::ZERO));
        let ring_clear = |_: Vec2, _: f32| false;
        let wedge_clear = |t: [Vec2; 3]| {
            let middle = (t[1] + t[2]) * 0.5;
            !matches!(shut, Shut::Wall) || !shut_here(middle)
        };
        refresh(
            &mut world,
            target,
            &RingWalls {
                ring_clear: &ring_clear,
                wedge_clear: &wedge_clear,
                cell_height: &|_: Vec2| 0.0,
            },
        );
        // A narrow attacker: a run of one place, its bearing place 0's middle.
        let attacker = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(0), RING_FAR));
        let fits = |p: Vec2| (!matches!(shut, Shut::NoFit) || !shut_here(p)).then_some(0.0);
        let got = claim_fitting(&mut world, attacker, target, &fits).expect(case);
        assert_eq!(place_of(got.xy(), Vec2::ZERO), want, "{case}");
    }
}

/// After an attacker claims, the melee ring shall refuse every other attacker its run and the two places beyond each
/// end of it, listing the claimants in the order they claimed. [Claim 0x007CC2B0: 0x007CC317..0x007CC32B,
/// 0x007CC483..0x007CC4D2; WidthInPlaces 0x007CB9E0; MarkClaimMargin 0x007CB870; RunFree 0x007CB010; PlaceFree
/// 0x007CAED0]
#[test]
fn a_claim_holds_its_run_and_two_places_beyond_each_end_against_other_attackers() {
    /// A run's case: the first attacker's row, the second's, and the place the second is given; both come from due
    /// north.
    struct Case {
        case: &'static str,
        first_row: i32,
        second_row: i32,
        second_given: usize,
    }
    const fn row(case: &'static str, first_row: i32, second_row: i32, second_given: usize) -> Case {
        Case {
            case,
            first_row,
            second_row,
            second_given,
        }
    }
    #[rustfmt::skip]
    let cases = [
        row("a human holds 39 to 1 and its margin 37, 38, 2, 3", HUMAN, HUMAN, 35),
        row("a narrow attacker stands beside the margin", HUMAN, NARROW, 36),
        row("a wide attacker holds 37 to 3 and its margin 35, 36, 4, 5", WIDE, HUMAN, 33),
        row("a narrow attacker holds place 0 and its margin 38, 39, 1, 2", NARROW, NARROW, 37),
    ];
    for Case {
        case,
        first_row,
        second_row,
        second_given: want,
    } in cases
    {
        let mut world = World::default();
        let target = creature(&mut world, HUMAN, Vec3::ZERO);
        let north = at_bearing(Vec3::ZERO, middle(0), RING_FAR);
        let first = creature(&mut world, first_row, north);
        let second = creature(&mut world, second_row, north);
        let p = claim(&mut world, first, target).unwrap();
        assert_eq!(place_of(p, Vec2::ZERO), 0, "{case}: the first");
        let q = claim(&mut world, second, target).expect(case);
        assert_eq!(place_of(q, Vec2::ZERO), want, "{case}");
        assert_eq!(holders(&world, target, 0), [first, second], "{case}");
    }
}

/// When an attacker claims on a target, the melee ring shall immediately release its earlier claim on that target's
/// rings first, and keep its claims on other targets. [ClaimNearest 0x007CC5B0: 0x007CC5D9..0x007CC5E5;
/// MeleeRings::ReleaseClaim 0x007CC060]
#[test]
fn a_claim_first_releases_the_attackers_earlier_claim_on_that_target() {
    let mut world = World::default();
    let a_target = creature(&mut world, HUMAN, Vec3::ZERO);
    let b_target = creature(&mut world, HUMAN, xyz(10.0, 0.0, 0.0));
    let a = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
    claim(&mut world, a, a_target).unwrap();
    claim(&mut world, a, b_target).unwrap();
    world.place_mut(a).unwrap().position = xyz(RING_FAR, 0.0, 0.0);
    let east = claim(&mut world, a, a_target).unwrap();
    assert_eq!(place_of(east, Vec2::ZERO), 10, "the new claim, from the east");
    assert_eq!(holders(&world, a_target, 0), [a], "listed once");
    let next = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
    let north = claim(&mut world, next, a_target).unwrap();
    assert_eq!(place_of(north, Vec2::ZERO), 0, "its old run is free");
    assert_eq!(holders(&world, b_target, 0), [a], "its claim on another target stays");
}

/// When an attacker asks without claiming, the melee ring shall immediately answer the place a claim would give it and
/// change no claim. [MeleeRingSpot 0x006A8EE0: 0x006A8F35, 0x006A8F46; ClaimNearest 0x007CC5B0: 0x007CC5DE,
/// 0x007CC668..0x007CC695; Claim 0x007CC2B0: 0x007CC46B..0x007CC46F]
#[test]
fn a_find_answers_the_place_a_claim_would_give_and_changes_no_claim() {
    let mut world = World::default();
    let target = creature(&mut world, HUMAN, Vec3::ZERO);
    let a = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
    let found = find(&mut world, a, target).unwrap();
    assert!(holders(&world, target, 0).is_empty(), "a find claims nothing");
    let claimed = claim(&mut world, a, target).unwrap();
    assert_eq!(found, claimed, "the place a claim gives");
    assert_eq!(
        find(&mut world, a, target),
        Some(claimed),
        "its own claim is free to it"
    );
    world.place_mut(a).unwrap().position = xyz(RING_FAR, 0.0, 0.0);
    let east = find(&mut world, a, target).unwrap();
    assert_eq!(place_of(east, Vec2::ZERO), 10, "found from the east");
    assert_eq!(holders(&world, target, 0), [a], "its claim stays");
    let b = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
    let beside = claim(&mut world, b, target).unwrap();
    assert_eq!(place_of(beside, Vec2::ZERO), 35, "and holds its run");
    for row in [TWO, TWO_CLOSED_1] {
        let mut world = World::default();
        let t = creature(&mut world, row, Vec3::ZERO);
        world.model_state_mut(t).unwrap().posed.crust_nodes = vec![(LEFT, xyz(20.0, 0.0, 0.0))];
        let c = creature(&mut world, HUMAN, xyz(15.0, 0.0, 0.0));
        assert!(find(&mut world, c, t).is_some());
        assert!(
            holders(&world, t, 0).is_empty() && holders(&world, t, 1).is_empty(),
            "a find marks no ring"
        );
    }
}

/// When a target has several rings, the melee ring shall immediately try them by the attacker's 3-D distance to each
/// centre less its radius, the lower first on a tie, and take the first giving a place. [ClaimNearest 0x007CC5B0:
/// 0x007CC69C; BuildEdgeDistanceKeys 0x007CBCA0: 0x007CBD13..0x007CBDB1; the sort 0x007CC0B0]
#[test]
fn a_targets_rings_are_tried_nearest_edge_first() {
    /// A nearest-edge case: the target's row, place and crust nodes, the attacker's place, and the ring it claims.
    struct Case {
        case: &'static str,
        row: i32,
        at: Vec3,
        nodes: &'static [(i32, Vec3)],
        from: Vec3,
        claims: usize,
    }
    const fn row(
        case: &'static str,
        row: i32,
        at: Vec3,
        nodes: &'static [(i32, Vec3)],
        from: Vec3,
        claims: usize,
    ) -> Case {
        Case {
            case,
            row,
            at,
            nodes,
            from,
            claims,
        }
    }
    const O: Vec3 = Vec3::ZERO;
    const fn x(d: f32) -> Vec3 {
        xyz(d, 0.0, 0.0)
    }
    const FAR_OFF: Vec3 = xyz(500.0, 500.0, 0.0);
    #[rustfmt::skip]
    const CASES: &[Case] = &[
        row("ring 1 nearer than ring 0", TWO, O, &[(LEFT, x(20.0))], x(15.0), 1),
        row("equal keys: ring 0", TWO, O, &[(LEFT, x(4.0))], x(2.0), 0),
        row("equal keys, the rings swapped: ring 0", TWO, x(4.0), &[(LEFT, O)], x(2.0), 0),
        row("a nearer ring closed all round is passed over", TWO_CLOSED_1, O, &[(LEFT, x(20.0))], x(15.0), 0),
        row("a dragon's nearer hand", HANDS, O, &[(LEFT, x(3.0)), (RIGHT, x(-3.0))], x(8.0), 1),
        row("the height counts", EDGE, FAR_OFF, &[(LEFT, xyz(0.0, 0.0, 8.0)), (RIGHT, x(5.0))], O, 2),
        row("a key below zero inside a smaller ring", EDGE, FAR_OFF, &[(LEFT, x(3.0)), (RIGHT, O)], O, 2),
        row("the distance less the radius, not squared", EDGE, FAR_OFF, &[(LEFT, x(-6.0)), (RIGHT, x(3.6))], O, 1),
    ];
    for &Case {
        case,
        row,
        at,
        nodes,
        from,
        claims: want,
    } in CASES
    {
        let mut world = World::default();
        let target = creature(&mut world, row, at);
        world.model_state_mut(target).unwrap().posed.crust_nodes = nodes.to_vec();
        let attacker = creature(&mut world, HUMAN, from);
        claim(&mut world, attacker, target).expect(case);
        for ring in 0..3 {
            let held = holders(&world, target, ring);
            let want_held = if ring == want { vec![attacker] } else { vec![] };
            assert_eq!(held, want_held, "{case}: ring {ring}");
        }
    }
}

/// If no ring gives the attacker a place, then the melee ring shall immediately answer none, mark no ring and leave the
/// attacker's earlier claim on that target released. [ClaimNearest 0x007CC5B0: 0x007CC5E5, 0x007CC6AA..0x007CC6B3;
/// Claim 0x007CC2B0: 0x007CC2DA..0x007CC2E5, 0x007CC453..0x007CC459]
#[test]
fn with_no_ring_giving_a_place_the_claim_answers_none() {
    /// Whether the attacker claimed first, with every point fitting.
    #[derive(Clone, Copy, PartialEq)]
    enum Before {
        NoClaim,
        Claimed,
    }
    /// Whether any point fits the walk grid now.
    #[derive(Clone, Copy, PartialEq)]
    enum Ground {
        NoPointFits,
        EveryPointFits,
    }
    use {Before::*, Ground::*};
    // (case, the target's row, a claim before, the ground now)
    let cases = [
        ("no point fits", HUMAN, NoClaim, NoPointFits),
        ("ring 0 closed all round and no other", CLOSED, NoClaim, EveryPointFits),
        ("the earlier claim stays released", HUMAN, Claimed, NoPointFits),
    ];
    for (case, row, before, ground) in cases {
        let (before, fits_now) = (before == Claimed, ground == EveryPointFits);
        let mut world = World::default();
        let target = creature(&mut world, row, Vec3::ZERO);
        let a = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
        if before {
            claim(&mut world, a, target).unwrap();
        }
        let fits = |_: Vec2| fits_now.then_some(0.0);
        assert_eq!(claim_fitting(&mut world, a, target, &fits), None, "{case}");
        assert!(holders(&world, target, 0).is_empty(), "{case}");
        if before {
            let b = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, 0.0));
            let free = claim(&mut world, b, target).unwrap();
            assert_eq!(place_of(free, Vec2::ZERO), 0, "{case}: its run is free");
        }
    }
}

/// If the point at the stand distance does not fit, then the melee ring shall immediately try radii inward by max(0.1 x
/// (stand distance - its distance), 0.01) while above the attacker's distance. [Claim 0x007CC2B0:
/// 0x007CC38C..0x007CC39D; StandPoint 0x007CBA90: 0x007CBB2A, 0x007CBB3A..0x007CBB5B, 0x007CBB73, 0x007CBBD6;
/// s_standPointStepFraction 0x00C111D4, s_standPointMinStep 0x00C111D8]
#[test]
fn an_attacker_inside_the_stand_distance_may_be_given_a_point_nearer_in() {
    /// A retry's case: the attacker's distance due north, the farthest from the centre a point fits, the distance
    /// given.
    struct Case {
        case: &'static str,
        from: f32,
        fits_within: f32,
        given: Option<f32>,
    }
    const fn row(case: &'static str, from: f32, fits_within: f32, given: Option<f32>) -> Case {
        Case {
            case,
            from,
            fits_within,
            given,
        }
    }
    let at_stand = stand(radius(HUMAN_SPACE), HUMAN_SPACE, 0.0);
    #[rustfmt::skip]
    let cases = [
        row("the stand distance fits", RING_FAR, f32::INFINITY, Some(at_stand)),
        row("from outside, nothing inward is tried", RING_FAR, 1.85, None),
        row("from 0.9 m inside, steps of 0.09 m", 1.0, 1.85, Some(1.81)),
        row("the outermost radius that fits", 1.0, 1.75, Some(1.72)),
        row("steps of the 1 cm floor, over the attacker's distance", 1.85, 1.865, Some(1.86)),
        row("none at or under the attacker's distance", 1.85, 1.84, None),
    ];
    for Case {
        case,
        from,
        fits_within: limit,
        given: want,
    } in cases
    {
        let mut world = World::default();
        let target = creature(&mut world, HUMAN, Vec3::ZERO);
        let a = creature(&mut world, HUMAN, xyz(0.0, from, 0.0));
        let fits = |p: Vec2| (p.length() <= limit).then_some(0.0);
        let got = claim_fitting(&mut world, a, target, &fits).map(|p| p.xy().length());
        match (got, want) {
            (Some(g), Some(w)) => assert!((g - w).abs() < 1e-3, "{case}: {g}"),
            (g, w) => assert_eq!(g, w, "{case}"),
        }
    }
}

/// When a point is tried, the melee ring shall immediately take it only where the walk grid's ground under it lies at
/// most 60 degrees above or below the ring's centre, and give it that ground's height. [StandPoint 0x007CBA90;
/// PointFits 0x007CB0E0: 0x007CB103, 0x007CB10E, 0x007CB13F against the double at 0x00B03BF8]
#[test]
fn a_point_is_taken_on_ground_at_most_60_degrees_from_the_centre() {
    /// A slope's case: the target's height, the ground's height everywhere, the height of the point given.
    struct Case {
        case: &'static str,
        target_z: f32,
        ground: f32,
        given_z: Option<f32>,
    }
    const fn row(case: &'static str, target_z: f32, ground: f32, given_z: Option<f32>) -> Case {
        Case {
            case,
            target_z,
            ground,
            given_z,
        }
    }
    // The stand point is 1.9 m out: ground 3 m up is 57.7 degrees above the centre, 3.4 m up 60.8 degrees.
    let cases = [
        row("level ground", 0.0, 0.0, Some(0.0)),
        row("ground under 60 degrees up", 0.0, 3.0, Some(3.0)),
        row("ground over 60 degrees up", 0.0, 3.4, None),
        row("ground over 60 degrees down", 0.0, -3.4, None),
        row("a raised target over its own ground", 10.0, 10.0, Some(10.0)),
        row("a raised target over ground at 0", 10.0, 0.0, None),
        row("ground that is not a number", 0.0, f32::NAN, None),
    ];
    for Case {
        case,
        target_z: z,
        ground,
        given_z: want,
    } in cases
    {
        let mut world = World::default();
        let target = creature(&mut world, HUMAN, xyz(0.0, 0.0, z));
        let a = creature(&mut world, HUMAN, xyz(0.0, RING_FAR, z));
        let got = claim_fitting(&mut world, a, target, &|_| Some(ground)).map(|p| p.z);
        assert_eq!(got, want, "{case}");
    }
}

/// When a claim fits a point, the melee ring shall immediately ask the walk grid for a circle of the attacker's own
/// personal space, whatever the caller passed, the swing's lunge as the approach. [MeleeRingSpot 0x006A8EE0, the
/// attacker's slot 39 at 0x006A8F47; PointFits 0x007CB0E0; Swing 0x007A87C0]
#[test]
fn a_point_is_fitted_with_the_attackers_own_personal_space() {
    for (case, row, space) in [("a human", HUMAN, HUMAN_SPACE), ("a wide attacker", WIDE, WIDE_SPACE)] {
        let mut world = World::default();
        let target = creature(&mut world, HUMAN, Vec3::ZERO);
        let attacker = creature(&mut world, row, xyz(0.0, 3.0, 0.0));
        let asked = std::cell::RefCell::new(Vec::new());
        let fits = |_: Vec2, r: f32| {
            asked.borrow_mut().push(r);
            Some(0.0)
        };
        let f = with_book(&mut world);
        let claimed = crate::game::combat::melee_ring::melee_ring_spot(
            f.game.world,
            f.game.tables(),
            attacker,
            target,
            true,
            &fits,
        );
        assert!(claimed.is_some(), "{case}");
        let _ = crate::game::combat::attack::swing::swing_lunge(
            f.game.world,
            f.game.tables(),
            attacker,
            target,
            RingFit::By(&fits),
        );
        let asked = asked.borrow().clone();
        assert!(
            !asked.is_empty() && asked.iter().all(|r| *r == space),
            "{case}: {asked:?}"
        );
    }
}

/// When the melee approach claims on the walk grid, the melee ring shall immediately fit each point with the attacker's
/// own stamp lifted, and put the stamp back before it returns. [MeleeRingSpot 0x006A8EE0: 0x006A8F25..0x006A8F30,
/// 0x006A8F7D; CircleClear 0x00A46FC0 from PointFits 0x007CB0E0 at 0x007CB15E, flags 1 and 0; 0x00A46FE0]
#[test]
fn the_approach_claims_on_the_walk_grid_with_its_own_stamp_lifted() {
    use crate::ai::pathfinding::CreatureStamp;
    use crate::ai::pathfinding::grid::WalkGrid;
    #[derive(Clone, Copy, PartialEq, Debug)]
    enum Given {
        Nothing,
        Place(usize),
        NotPlace(usize),
    }
    /// What stands on the walk grid at place 0's point: no grid at all, nothing, the attacker's own stamp (the attacker
    /// standing there), another creature's stamp.
    #[derive(Clone, Copy, PartialEq)]
    enum Grid {
        Absent,
        Open,
        OwnStamp,
        OtherStamp,
    }
    /// A 20 m grid of 0.5 m cells, every cell open (kind 1).
    const SIDE: i32 = 40;
    const OPEN_CELL: u8 = 1;
    // (case, the walk grid, what the attacker due north is given)
    #[rustfmt::skip]
    let cases = [
        ("no walk grid: no place", Grid::Absent, Given::Nothing),
        ("its own stamp on its place: lifted, the place under it", Grid::OwnStamp, Given::Place(0)),
        ("no stamp: the place under it", Grid::Open, Given::Place(0)),
        ("another's stamp on the place: another place", Grid::OtherStamp, Given::NotPlace(0)),
    ];
    let c = xyz(10.0, 10.0, 0.0);
    let want_at = at_bearing(c, middle(0), stand(radius(HUMAN_SPACE), HUMAN_SPACE, 0.0)).xy();
    for (case, on_grid, want) in cases {
        let (grid, own, other) = (
            on_grid != Grid::Absent,
            on_grid == Grid::OwnStamp,
            on_grid == Grid::OtherStamp,
        );
        let mut world = World::default();
        let target = creature(&mut world, HUMAN, c);
        let at = if own {
            want_at.extend(0.0)
        } else {
            at_bearing(c, middle(0), RING_FAR)
        };
        let a = creature(&mut world, HUMAN, at);
        let stamp = |position| CreatureStamp {
            position,
            personal_space: HUMAN_SPACE,
            ghost: false,
            soft: false,
        };
        if grid {
            let mut g = WalkGrid::test_grid(vec![OPEN_CELL; (SIDE * SIDE) as usize], SIDE);
            if own {
                g.place_creature(a, stamp(want_at));
            }
            if other {
                g.place_creature(target + 1000, stamp(want_at));
            }
            let area = world.place(a).unwrap().area;
            world.set_walk_grid(
                area,
                g,
                std::sync::Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
            );
        }
        let got = melee_place(&mut world, &Book, a, target);
        let given = got.map_or(Given::Nothing, |p| Given::Place(place_of(p, c.xy())));
        match want {
            Given::NotPlace(p) => assert!(given != Given::Place(p) && given != Given::Nothing, "{case}: {given:?}"),
            _ => assert_eq!(given, want, "{case}"),
        }
        if own {
            let area = world.place(a).unwrap().area;
            let back = world.walk_grid(area).unwrap().creature_stamp(a);
            assert_eq!(back, Some(&stamp(want_at)), "{case}: put back");
        } else if grid {
            let area = world.place(a).unwrap().area;
            let none = world.walk_grid(area).unwrap().creature_stamp(a);
            assert_eq!(none, None, "{case}: none placed");
        }
    }
}
