//! The rings' requirements: the owner's refresh, `CCCreature::RefreshMeleeRing` (0x006AC510), from its own update: the
//! emptying, the disabled arc, the walls and slopes, and the bodies it perceives.

use super::*;
use crate::game::combat::melee_ring::refresh_bodies;

/// A narrow creature standing on place `p`'s middle ray at `distance` from `owner`'s ring 0 centre.
fn narrow_on(world: &mut World, owner: u32, p: usize, distance: f32) -> u32 {
    let c = centre(world, owner, 0);
    creature(world, NARROW, at_bearing(c, middle(p), distance))
}

/// The ring radius of a human's ring 0.
fn human_ring() -> f32 {
    radius(HUMAN_SPACE)
}

/// Every place, in order.
fn all_places() -> Vec<usize> {
    (0..PLACES).collect()
}

/// When the owner refreshes a ring with no claimant that is not update-always, the ring shall immediately be emptied of
/// its bodies and its near-only places. [RefreshMeleeRing 0x006AC510: 0x006AC579, 0x006AC583; MeleeRing::Clear
/// 0x007CBDD0: 0x007CBE0F..0x007CBE98]
#[test]
fn a_ring_nobody_claims_is_emptied_at_its_owners_refresh() {
    /// (case, the owner's row, the ring read, whether the claimant leaves before the second refresh, whether the body
    /// is still listed after it)
    type Case = (&'static str, i32, i32, bool, bool);
    let cases: [Case; 4] = [
        ("its claimant left: emptied", HUMAN, 0, true, false),
        ("a claimant still on it: kept", HUMAN, 0, false, true),
        ("update-always: kept with no claimant", ALWAYS, 0, true, true),
        (
            "a meleering ring lacking the column keeps ring 0's update-always",
            SPARSE,
            1,
            true,
            true,
        ),
    ];
    const NODE: Vec3 = Vec3::new(20.0, 0.0, 0.0);
    for (case, row, ring, leaves, kept) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, row, Vec3::ZERO);
        world.get_mut(owner).unwrap().creature.crust_nodes = vec![(LEFT, NODE)];
        let a = creature(&mut world, HUMAN, Vec3::new(0.0, FAR, 0.0));
        claim(&mut world, a, owner).unwrap();
        let c = centre(&mut world, owner, ring);
        let r = nearest(&mut world, owner, c).unwrap().1;
        let body = creature(&mut world, NARROW, at_bearing(c, middle(20), r));
        perceive(&mut world, owner, &[body]);
        refresh_open(&mut world, owner);
        assert_eq!(bodies_on(&world, owner, ring, 20), [body], "{case}: marked");
        if leaves {
            crate::game::combat::melee_ring::release_melee_ring_claim(&mut world, a, owner);
        }
        refresh_open(&mut world, owner);
        assert_eq!(!bodies_on(&world, owner, ring, 20).is_empty(), kept, "{case}");
    }
    // Its near-only places go with it, though the walls that made them stand.
    let mut world = World::default();
    let owner = creature(&mut world, HUMAN, Vec3::ZERO);
    let a = creature(&mut world, HUMAN, Vec3::new(0.0, FAR, 0.0));
    claim(&mut world, a, owner).unwrap();
    let walled = RingWalls {
        ring_clear: &|_, _| false,
        wedge_clear: &|_| false,
        cell_height: &|_| 0.0,
    };
    refresh(&mut world, owner, &walled);
    assert_eq!(given(&mut world, owner, 20, FAR), None, "walled all round");
    crate::game::combat::melee_ring::release_melee_ring_claim(&mut world, a, owner);
    refresh(&mut world, owner, &walled);
    assert_eq!(given(&mut world, owner, 20, FAR), Some(20), "emptied, walls and all");
}

/// When the owner refreshes a ring in use, the ring shall immediately mark as bodies, in ascending id, the creatures
/// the owner perceives up to its own id. [RefreshMeleeRing 0x006AC510: 0x006AC8DE..0x006AC971, 0x006AC908, 0x006AC91E]
#[test]
fn the_refresh_marks_the_perceived_creatures_up_to_the_owners_own_id() {
    #[derive(Clone, Copy)]
    enum Who {
        /// A creature on place 10 made before the owner, so of a lower id.
        Low,
        Owner,
        /// A creature on place 30 made after the owner.
        High,
        /// A placeable on place 20.
        Chest,
        /// An id naming no object.
        Missing,
    }
    /// (case, the perceived set, the bodies listed, lowest place first)
    type Case = (&'static str, &'static [Who], &'static [Who]);
    let cases: [Case; 3] = [
        (
            "the owner's own id ends the walk",
            &[Who::Low, Who::Owner, Who::High],
            &[Who::Low],
        ),
        (
            "in ascending id whatever the order perceived",
            &[Who::High, Who::Low],
            &[Who::Low, Who::High],
        ),
        (
            "a placeable and an id of no object passed over",
            &[Who::Chest, Who::Missing, Who::High],
            &[Who::High],
        ),
    ];
    for (case, perceived, want) in cases {
        let mut world = World::default();
        let low = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(10), human_ring()));
        let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
        let high = narrow_on(&mut world, owner, 30, human_ring());
        let area = world.get(owner).unwrap().area;
        let chest = world.add(
            ObjectType::Placeable,
            "p",
            "p",
            area,
            at_bearing(Vec3::ZERO, middle(20), human_ring()),
        );
        let missing = (1..u32::MAX).find(|id| world.get(*id).is_none()).unwrap();
        assert!(low < owner && owner < high);
        let id = |w: &Who| match w {
            Who::Low => low,
            Who::Owner => owner,
            Who::High => high,
            Who::Chest => chest,
            Who::Missing => missing,
        };
        let ids: Vec<u32> = perceived.iter().map(id).collect();
        world.get_mut(owner).unwrap().creature.perception.replace(ids);
        refresh_open(&mut world, owner);
        let want: Vec<u32> = want.iter().map(id).collect();
        assert_eq!(creatures_in_ring(&world, owner, 0.0, 360.0, false, 0), want, "{case}");
    }
}

/// When a body is marked, the ring shall immediately list it on the place under its bearing and on, each way, every
/// place its personal space reaches up to one that faces away from it or is near-only. [MarkPerceivedBody 0x007CC870:
/// 0x007CC8B5..0x007CC9C7, 0x007CCA1F; PlacesCoveredBy 0x007CC730: 0x007CC74A, 0x007CC75F..0x007CC85C; PlaceFacesAway
/// 0x007CB700; PlaceCoveredByCircle 0x007CB790; PointAtRingHeight 0x007CAF30]
#[test]
fn a_body_is_listed_on_the_places_its_personal_space_reaches() {
    /// (case, the body's row, its bearing, distance and height from the centre, a near-only place, the places listed
    /// (or, where not `exact`, some of them))
    struct Case(&'static str, i32, f32, f32, f32, Option<usize>, &'static [usize], bool);
    const R: f32 = HUMAN_SPACE + MELEE_REACH + PAD;
    const HALF: [usize; 20] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19];
    let cases = [
        Case(
            "a narrow body on a place's middle: that place",
            NARROW,
            4.5,
            R,
            0.0,
            None,
            &[0],
            true,
        ),
        Case(
            "a human: the places its circle reaches",
            HUMAN,
            4.5,
            R,
            0.0,
            None,
            &[0, 1, 39],
            true,
        ),
        Case(
            "inside the radius: tested on it",
            HUMAN,
            4.5,
            0.5,
            0.0,
            None,
            &[0, 1, 39],
            true,
        ),
        Case(
            "high above the ring: the places under it",
            HUMAN,
            94.5,
            R,
            20.0,
            None,
            &[9, 10, 11],
            true,
        ),
        Case(
            "a wider body: more places",
            WIDE,
            4.5,
            R,
            0.0,
            None,
            &[0, 1, 2, 3, 4, 36, 37, 38, 39],
            true,
        ),
        Case(
            "on the centre: the half ring it faces, due east",
            HUMAN,
            90.0,
            0.0005,
            0.0,
            None,
            &HALF,
            true,
        ),
        Case(
            "past its radius and personal space: nowhere",
            HUMAN,
            4.5,
            2.01,
            0.0,
            None,
            &[],
            true,
        ),
        Case(
            "within them: the place under it",
            HUMAN,
            4.5,
            1.99,
            0.0,
            None,
            &[0],
            false,
        ),
        Case(
            "a near-only place stops that way",
            HUMAN,
            4.5,
            R,
            0.0,
            Some(1),
            &[0, 39],
            true,
        ),
    ];
    for Case(case, row, b, d, z, wall, want, exact) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
        let body = creature(&mut world, row, at_bearing(Vec3::ZERO, b, d) + Vec3::new(0.0, 0.0, z));
        perceive(&mut world, owner, &[body]);
        let ring_clear = |_: Vec2, _: f32| wall.is_none();
        let wedge_clear = |t: [Vec2; 3]| Some(place_of((t[1] + t[2]) * 0.5, t[0])) != wall;
        refresh(
            &mut world,
            owner,
            &RingWalls {
                ring_clear: &ring_clear,
                wedge_clear: &wedge_clear,
                cell_height: &|_| 0.0,
            },
        );
        let mut got = places_of(&world, owner, body);
        got.sort_unstable();
        if exact {
            assert_eq!(got, want, "{case}");
        } else {
            assert!(want.iter().all(|p| got.contains(p)), "{case}: {got:?}");
        }
    }
}

/// When two bodies cover one place, the ring shall immediately keep there the one nearer its centre, the lower id on a
/// tie. [MarkPerceivedBody 0x007CC870: 0x007CCA61..0x007CCA78; RefreshMeleeRing 0x006AC510, the walk in ascending id]
#[test]
fn a_place_two_bodies_cover_is_the_nearer_ones() {
    /// (case, the lower id's distance, the higher id's distance, both due north of place 0's middle; whether the lower
    /// keeps place 0)
    type Case = (&'static str, f32, f32, bool);
    let r = human_ring();
    let cases: [Case; 3] = [
        ("the same spot: the lower id", r, r, true),
        ("a nearer higher id takes it", r, 0.8, false),
        ("a farther higher id leaves it", 0.8, r, true),
    ];
    for (case, low_at, high_at, low_keeps) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
        let low = creature(&mut world, HUMAN, at_bearing(Vec3::ZERO, middle(0), low_at));
        let high = creature(&mut world, HUMAN, at_bearing(Vec3::ZERO, middle(0), high_at));
        perceive(&mut world, owner, &[high, low]);
        refresh_open(&mut world, owner);
        assert_eq!(
            bodies_on(&world, owner, 0, 0),
            [if low_keeps { low } else { high }],
            "{case}"
        );
    }
}

/// After the refresh marks a body, the ring shall refuse every other attacker the places the body covers and two places
/// beyond each side of them, and leave them free to the body itself. [MarkPerceivedBody 0x007CC870:
/// 0x007CCA91..0x007CCAB3; MarkMargin 0x007CB920; PlaceFree 0x007CAED0: 0x007CAEEC..0x007CAF06]
#[test]
fn a_body_holds_its_places_and_two_beyond_against_every_other_attacker() {
    /// (case, the body's row, the attacker (none: the body itself), the place given to a narrow attacker due north)
    type Case = (&'static str, i32, bool, usize);
    let cases: [Case; 3] = [
        ("a narrow body on place 0 holds 38 to 2", NARROW, true, 37),
        ("a human body on 39 to 1 holds 37 to 3", HUMAN, true, 36),
        ("its places are free to the body itself", HUMAN, false, 0),
    ];
    for (case, row, other, want) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
        let body = creature(&mut world, row, at_bearing(Vec3::ZERO, middle(0), human_ring()));
        perceive(&mut world, owner, &[body]);
        refresh_open(&mut world, owner);
        let attacker = if other {
            creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(0), FAR))
        } else {
            body
        };
        let p = claim(&mut world, attacker, owner).expect(case);
        assert_eq!(place_of(p, Vec2::ZERO), want, "{case}");
    }
}

/// When a body is marked over a claimed place, the ring shall immediately take that claim away and keep its claimant
/// listed. [MarkPerceivedBody 0x007CC870: 0x007CCA80..0x007CCA86]
#[test]
fn a_body_over_a_claim_takes_it_away_and_its_claimant_stays_listed() {
    let mut world = World::default();
    let owner = creature(&mut world, HUMAN, Vec3::ZERO);
    let first = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(20), FAR));
    let held = claim(&mut world, first, owner).unwrap();
    assert_eq!(place_of(held, Vec2::ZERO), 20);
    let body = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(20), human_ring()));
    perceive(&mut world, owner, &[body]);
    refresh_open(&mut world, owner);
    assert_eq!(bodies_on(&world, owner, 0, 20), [body]);
    assert_eq!(holders(&world, owner, 0), [first], "still a claimant");
    // The claim under the body is gone: the body, attacking, is given its own place.
    assert_eq!(place_of(claim(&mut world, body, owner).unwrap(), Vec2::ZERO), 20);
}

/// After a body is marked, the ring shall keep it on its places through its death and the owner's later refreshes until
/// the owner's perception loses it, marking it afresh where it stands at each refresh. [MarkPerceivedBody 0x007CC870 at
/// 0x007CC8A5; ClearBody 0x007CBBF0; MeleeRings::ClearBody 0x007CBC50 from UpdatePerception 0x006B89B0 at 0x006B8BF6]
#[test]
fn a_body_stays_on_the_ring_until_the_owners_perception_loses_it() {
    // The hero put in an area, so the owner and the body stand where perception looks.
    let (mut world, _) = crate::test_support::world();
    let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
    crate::test_support::set_health(&mut world, owner, 10.0);
    world.get_mut(owner).unwrap().active = true;
    let body = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, middle(10), human_ring()));
    crate::test_support::set_health(&mut world, body, 10.0);
    perceive(&mut world, owner, &[body]);
    refresh_open(&mut world, owner);
    assert_eq!(places_of(&world, owner, body), [10]);
    world.get_mut(body).unwrap().position = at_bearing(Vec3::ZERO, middle(30), human_ring());
    refresh_open(&mut world, owner);
    assert_eq!(places_of(&world, owner, body), [30], "marked afresh where it stands");
    crate::test_support::set_health(&mut world, body, 0.0);
    refresh_open(&mut world, owner);
    assert_eq!(places_of(&world, owner, body), [30], "dead, still on its place");
    // The owner's next perception drops the dead body.
    let see = |_: &World, _: u32, _: u32| true;
    let rooms = |_: &World, _: u32| crate::world::rooms::RoomMask::ALL;
    let frame = crate::game::combat::perception::begin_perception(&mut world, &see, &rooms).unwrap();
    let senses = crate::game::combat::perception::Senses {
        view: &see,
        rooms: &rooms,
        sight: &see,
    };
    crate::game::combat::perception::perceive_one(&mut world, &frame, owner, None, senses);
    assert!(!world.get(owner).unwrap().creature.perception.perceives(body));
    assert!(places_of(&world, owner, body).is_empty(), "let go with the perception");
}

/// When the owner refreshes a ring in use, the ring shall immediately close ceil(arc length / 9) places clockwise from
/// the place of the arc's start plus the owner's facing, opening the old arc's. [RefreshMeleeRing 0x006AC510:
/// 0x006AC5BF; ClearDisabled 0x007CB180; MarkDisabledArc 0x007CB240: 0x007CB264..0x007CB2DA; ArcLength 0x007CAD50;
/// FloorToPlace 0x007CAE30; CeilToPlace 0x007CAE80; PlaceFree 0x007CAED4]
#[test]
fn the_disabled_arc_is_closed_from_the_owners_facing_at_its_refresh() {
    /// (case, the owner's row, its facing at the first refresh, at the second (none: no second), whether it is
    /// refreshed at all, the places closed)
    struct Case(&'static str, i32, Vec3, Option<Vec3>, bool, &'static [usize]);
    const FRONT: [usize; 10] = [0, 1, 2, 3, 4, 35, 36, 37, 38, 39];
    const RIGHT_SIDE: [usize; 10] = [5, 6, 7, 8, 9, 10, 11, 12, 13, 14];
    const BACK: [usize; 25] = [
        8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32,
    ];
    let cases = [
        Case("no arc: none", ALWAYS, Vec3::Y, None, true, &[]),
        Case("before any refresh: none", ARC, Vec3::Y, None, false, &[]),
        Case("-45 to 45 facing +Y", ARC, Vec3::Y, None, true, &FRONT),
        Case("the arc turns with the facing", ARC, Vec3::X, None, true, &RIGHT_SIDE),
        Case(
            "a new facing opens the old arc",
            ARC,
            Vec3::Y,
            Some(Vec3::X),
            true,
            &RIGHT_SIDE,
        ),
        Case("18 degrees: two places", ARC_18, Vec3::Y, None, true, &[0, 1]),
        Case(
            "18.5 degrees reaches a third",
            ARC_18_5,
            Vec3::Y,
            None,
            true,
            &[0, 1, 2],
        ),
        Case(
            "350 to 10 goes round through place 0",
            WRAP_10,
            Vec3::Y,
            None,
            true,
            &[0, 38, 39],
        ),
        Case(
            "a broodmother's 75 to -67 closes her back",
            BROOD,
            Vec3::Y,
            None,
            true,
            &BACK,
        ),
        Case(
            "a start a turn past its end closes none",
            PAST_TURN,
            Vec3::Y,
            None,
            true,
            &[],
        ),
    ];
    for Case(case, row, facing, then, refreshed, want) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, row, Vec3::ZERO);
        world.get_mut(owner).unwrap().orientation = facing;
        if refreshed {
            refresh_open(&mut world, owner);
        }
        if let Some(turned) = then {
            world.get_mut(owner).unwrap().orientation = turned;
            refresh_open(&mut world, owner);
        }
        assert_eq!(refused_from_afar(&mut world, owner), want, "{case}");
    }
}

/// When the owner refreshes a ring in use, the ring shall immediately make near-only each open place whose triangle the
/// walk grid does not hold clear of walls, and none where the whole ring is clear. [RefreshMeleeRing 0x006AC510:
/// 0x006AC659, 0x006AC76B..0x006AC77D, 0x006AC79C; CircleClear 0x00A46FC0; TriangleClear 0x00A471E0; with no walk grid
/// 0x00A46FE0, 0x00A4720E]
#[test]
fn a_place_a_wall_cuts_off_is_near_only() {
    #[derive(Clone, Copy)]
    enum Ground {
        East,
        West,
        EastThenWest,
        ClearRing,
        NoGrid,
        OpenGrid,
    }
    /// (case, the walls, the places refused to an attacker from afar)
    type Case = (&'static str, Ground, Vec<usize>);
    let cases: [Case; 6] = [
        ("a wall east: the east half", Ground::East, (0..20).collect()),
        ("a wall west: the west half", Ground::West, (20..40).collect()),
        (
            "the wall moved: marked afresh",
            Ground::EastThenWest,
            (20..40).collect(),
        ),
        (
            "the whole ring clear: none, whatever a triangle says",
            Ground::ClearRing,
            vec![],
        ),
        ("no walk grid: every place", Ground::NoGrid, all_places()),
        ("an open walk grid: none", Ground::OpenGrid, vec![]),
    ];
    let c = Vec3::new(10.0, 10.0, 0.0);
    for (case, ground, want) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, c);
        let east = |t: [Vec2; 3]| t.iter().all(|p| p.x <= c.x + 0.2);
        let west = |t: [Vec2; 3]| t.iter().all(|p| p.x >= c.x - 0.2);
        let walls = |wedge: &dyn Fn([Vec2; 3]) -> bool, world: &mut World| {
            refresh(
                world,
                owner,
                &RingWalls {
                    ring_clear: &|_, _| false,
                    wedge_clear: wedge,
                    cell_height: &|_| 0.0,
                },
            );
        };
        match ground {
            Ground::East => walls(&east, &mut world),
            Ground::West => walls(&west, &mut world),
            Ground::EastThenWest => {
                walls(&east, &mut world);
                walls(&west, &mut world);
            }
            Ground::ClearRing => {
                refresh(
                    &mut world,
                    owner,
                    &RingWalls {
                        ring_clear: &|_, _| true,
                        wedge_clear: &|_| false,
                        cell_height: &|_| 0.0,
                    },
                );
            }
            Ground::NoGrid => refresh_melee_ring(&mut with_book(&mut world), owner, Walls::WalkGrid),
            Ground::OpenGrid => {
                let area = world.get(owner).unwrap().area;
                world.set_walk_grid(
                    area,
                    crate::ai::pathfinding::grid::WalkGrid::test_grid(vec![0u8; 1600], 40),
                    std::sync::Arc::new(crate::world::objects::walk_patch::test_types::OneType::default()),
                );
                refresh_melee_ring(&mut with_book(&mut world), owner, Walls::WalkGrid);
            }
        }
        assert_eq!(refused_from_afar(&mut world, owner), want, "{case}");
    }
}

/// After the refresh makes a place near-only, the ring shall give it only to an attacker already inside the stand
/// distance. [PlaceFree 0x007CAED0: 0x007CAEDF..0x007CAEEA; Claim 0x007CC2B0: 0x007CC38C..0x007CC39D]
#[test]
fn a_near_only_place_is_given_only_to_an_attacker_inside_the_stand_distance() {
    /// (case, whether every place is walled (else the east half), the narrow attacker's bearing and distance, the
    /// place)
    type Case = (&'static str, bool, f32, f32, Option<usize>);
    let cases: [Case; 4] = [
        ("walled all round, from afar: none", true, middle(0), FAR, None),
        (
            "walled all round, from inside: the place under it",
            true,
            middle(0),
            1.0,
            Some(0),
        ),
        (
            "walled east, from afar east: the first place west",
            false,
            90.0,
            FAR,
            Some(20),
        ),
        (
            "walled east, from inside east: the place under it",
            false,
            90.0,
            1.0,
            Some(10),
        ),
    ];
    for (case, all, b, d, want) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
        let wedge_clear = |t: [Vec2; 3]| !all && t.iter().all(|p| p.x <= 0.2);
        refresh(
            &mut world,
            owner,
            &RingWalls {
                ring_clear: &|_, _| false,
                wedge_clear: &wedge_clear,
                cell_height: &|_| 0.0,
            },
        );
        let a = creature(&mut world, NARROW, at_bearing(Vec3::ZERO, b, d));
        assert_eq!(
            claim(&mut world, a, owner).map(|p| place_of(p, Vec2::ZERO)),
            want,
            "{case}"
        );
    }
}

/// When the owner refreshes a ring in use, the ring shall immediately make near-only each open place whose middle, at
/// the grid's ground height, lies over 60 degrees above or below the centre. [RefreshMeleeRing 0x006AC510:
/// 0x006AC7C7..0x006AC8BD, 0x006AC846, 0x006AC892 against the double at 0x00B03BF8; PlaceMiddle 0x007CB620;
/// GetCellHeight 0x00A473A0, 0x00A473EA]
#[test]
fn a_place_on_a_slope_over_60_degrees_is_near_only() {
    #[derive(Clone, Copy)]
    enum Ground {
        Level,
        LedgeEast,
        OnePlace,
    }
    /// (case, the owner's height, the ground, the places refused to an attacker from afar)
    type Case = (&'static str, f32, Ground, Vec<usize>);
    let cases: [Case; 4] = [
        ("level ground: none", 0.0, Ground::Level, vec![]),
        (
            "a ledge 4 m up east of the centre: the places over it",
            0.0,
            Ground::LedgeEast,
            (1..19).collect(),
        ),
        (
            "a target 4 m above ground at 0: every place",
            4.0,
            Ground::Level,
            all_places(),
        ),
        (
            "ground 100 m up under place 10's middle alone: place 10",
            0.0,
            Ground::OnePlace,
            vec![10],
        ),
    ];
    // A place's middle is the middle of its chord: radius x cos 4.5 degrees from the centre.
    let middle_10 = at_bearing(Vec3::ZERO, middle(10), human_ring() * (STEP / 2.0).to_radians().cos()).xy();
    for (case, z, ground, want) in cases {
        let mut world = World::default();
        let owner = creature(&mut world, ALWAYS, Vec3::new(0.0, 0.0, z));
        let height = |p: Vec2| match ground {
            Ground::Level => 0.0,
            Ground::LedgeEast => {
                if p.x > 0.2 {
                    4.0
                } else {
                    0.0
                }
            }
            Ground::OnePlace => {
                if p.distance(middle_10) < 0.01 {
                    100.0
                } else {
                    0.0
                }
            }
        };
        refresh(
            &mut world,
            owner,
            &RingWalls {
                ring_clear: &|_, _| true,
                wedge_clear: &|_| true,
                cell_height: &height,
            },
        );
        assert_eq!(refused_from_afar(&mut world, owner), want, "{case}");
    }
}

/// In an update that does not reach the owner's statue block, the owner's rings shall never be refreshed. [Update
/// 0x006BE4B0: the statue block, RefreshMeleeRing at 0x006BE83B]
#[test]
fn a_ring_is_refreshed_only_in_its_owners_update() {
    let mut world = World::default();
    let owner = creature(&mut world, ALWAYS, Vec3::ZERO);
    let body = narrow_on(&mut world, owner, 10, human_ring());
    perceive(&mut world, owner, &[body]);
    world.get_mut(owner).unwrap().state.insert("statue", 1);
    refresh_bodies(&mut with_book(&mut world), &RingWalls::open());
    assert!(
        places_of(&world, owner, body).is_empty(),
        "a statue's update does not reach the block"
    );
    world.get_mut(owner).unwrap().state.insert("statue", 0);
    refresh_bodies(&mut with_book(&mut world), &RingWalls::open());
    assert_eq!(places_of(&world, owner, body), [10]);
}
