//! The rings' requirements: the build, `CCCreature::CreateMeleeRings` (0x006AC2A0), and the centres,
//! `CCCreature::UpdateMeleeRingCentre` (0x006A3060).

use super::*;
use crate::game::combat::melee_ring::update_melee_ring_centre;

/// Every ring centre `c` has, ring 0 first, as GetMeleeRingPosition answers them up to the first index with none.
fn centres(world: &mut World, c: u32) -> Vec<Vec3> {
    (0..)
        .map_while(|i| crate::game::combat::melee_ring::built_ring_centre(world, &Book, c, i))
        .collect()
}

/// Ring 0's centre made from where the creature stands, its offset along the facing.
const OFFSET_CENTRE: Vec3 = xyz(0.0, MOST_OFFSET * OFFSET_SHARE, 0.0);

/// When a creature's model is built, the creature shall immediately have ring 0 and then one ring per meleering table's
/// row, each on its node's first entry, else on the position. [CreateMeleeRings 0x006AC2A0: 0x006AC409, 0x006AC42D,
/// 0x006AC4F9; UpdateMeleeRingCentre 0x006A3060: 0x006A3092, 0x006A30C7]
#[test]
fn a_built_creature_has_ring_0_and_a_ring_for_each_meleering_row() {
    const ORIGIN: Vec3 = Vec3::ZERO;
    const HAND_L: Vec3 = xyz(3.0, 0.0, 0.0);
    const HAND_R: Vec3 = xyz(-3.0, 0.0, 0.0);
    const ASIDE: Vec3 = xyz(3.0, 4.0, 0.5);
    const OFF_ASIDE: Vec3 = xyz(3.0, 4.0 + MOST_OFFSET * OFFSET_SHARE, 0.5);
    const FIRST_L: Vec3 = xyz(5.0, 0.0, 1.0);
    const FIRST_R: Vec3 = xyz(-5.0, 0.0, 1.0);
    const UP_30: Vec3 = xyz(0.0, 30.0, 0.0);
    const ELSEWHERE: Vec3 = xyz(9.0, 9.0, 9.0);
    const DRAGON_NODES: &[(i32, Vec3)] = &[(LEFT, HAND_L), (RIGHT, HAND_R), (NEVER, UP_30)];
    const DRAGON_RINGS: &[Vec3] = &[OFFSET_CENTRE, HAND_L, HAND_R];
    const TWICE_NAMED: &[(i32, Vec3)] = &[(RIGHT, FIRST_R), (LEFT, FIRST_L), (LEFT, ELSEWHERE)];
    // (case, appearance, where it stands, its crust nodes, the centres of its rings in order)
    #[rustfmt::skip]
    const CASES: &[(&str, i32, Vec3, &[(i32, Vec3)], &[Vec3])] = &[
        ("a human: ring 0 alone, on its position", HUMAN, xyz(1.0, 2.0, 3.0), &[], &[xyz(1.0, 2.0, 3.0)]),
        ("a dragon: 125, 126, and 127 lacking the row ends them", HANDS, ORIGIN, DRAGON_NODES, DRAGON_RINGS),
        ("rings whose nodes it lacks are on its position", HANDS, ASIDE, &[], &[OFF_ASIDE, ASIDE, ASIDE]),
        ("a ring on its node's first entry", HANDS, ORIGIN, TWICE_NAMED, &[OFFSET_CENTRE, FIRST_L, FIRST_R]),
        ("two rings", TWO, ORIGIN, &[(LEFT, HAND_L)], &[ORIGIN, HAND_L]),
    ];
    for &(case, row, at, nodes, want) in CASES {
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
    const AT: Vec3 = xyz(50.0, 0.0, 0.0);
    // (case, appearance, the ring's node and where it is asked from, its space)
    #[rustfmt::skip]
    let cases: [(&str, i32, Option<i32>, f32); 8] = [
        ("a human's ring 0", HUMAN, None, HUMAN_SPACE),
        ("a wide creature's ring 0", WIDE, None, WIDE_SPACE),
        ("a broodmother's ring 0", BROOD, None, BROOD_SPACE),
        ("a meleering ring takes its row's Radius", HANDS, Some(LEFT), LEFT_RADIUS),
        ("the next meleering ring takes its own", HANDS, Some(RIGHT), RIGHT_RADIUS),
        ("a row lacking Radius keeps ring 0's space", SPARSE, Some(LEFT), HALF_SPACE),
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
        assert!((got - radius(space)).abs() < RING_CLOSE, "{case}: {got}");
    }
}

/// When ring 0's centre is made, the creature shall immediately place it at its position plus its MeleeRingOffset,
/// held to 0.5 either way and times 0.6, times its orientation vector as stored. [CreateMeleeRings 0x006AC2A0:
/// 0x006AC346..0x006AC39E; UpdateMeleeRingCentre 0x006A3060: 0x006A3103..0x006A313E]
#[test]
fn ring_0_is_centred_off_the_position_by_its_offset_along_the_orientation() {
    const SHARE: f32 = OFFSET * OFFSET_SHARE;
    const TILTED: Vec3 = xyz(0.0, 2.0 * SHARE, SHARE);
    // (case, appearance, orientation vector, ring 0's centre for a creature at the origin)
    #[rustfmt::skip]
    let cases: [(&str, i32, Vec3, Vec3); 5] = [
        ("no offset: the position", HUMAN, Vec3::Y, Vec3::ZERO),
        ("the offset's share along the facing", OFFSET_ROW, Vec3::Y, xyz(0.0, OFFSET * OFFSET_SHARE, 0.0)),
        ("an offset past the limit forward is held to it", FAR_FORWARD, Vec3::Y, OFFSET_CENTRE),
        ("and backward", FAR_BACK, Vec3::Y, xyz(0.0, -MOST_OFFSET * OFFSET_SHARE, 0.0)),
        ("a tilted orientation longer than a unit, as stored", OFFSET_ROW, xyz(0.0, 2.0, 1.0), TILTED),
    ];
    for (case, row, orientation, want) in cases {
        let mut world = World::default();
        let c = creature(&mut world, row, Vec3::ZERO);
        world.place_mut(c).unwrap().orientation = orientation;
        let got = centre(&mut world, c, 0);
        assert!(near(got, want), "{case}: {got:?}");
    }
}

/// After a ring's centre is made, the melee ring shall keep it until the centre is made again by the client pass's
/// centre update, by the owner's refresh while it is not shown, or by a build. [UpdateMeleeRingCentre 0x006A3060 at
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
    // (case, what runs after the creature moved, turned and its node moved, the centres made again)
    let cases = [
        ("nothing run: the old centres", Remake::Nothing, false),
        ("the client pass's centre update", Remake::ClientPass, true),
        ("the refresh of a creature shown", Remake::RefreshShown, false),
        ("the refresh of a creature not shown", Remake::RefreshHidden, true),
    ];
    let (old_node, new_node, new_at) = (xyz(5.0, 0.0, 0.0), xyz(7.0, 0.0, 0.0), xyz(10.0, 0.0, 0.0));
    for (case, remake, again) in cases {
        let mut world = World::default();
        let c = with_nodes(&mut world, HANDS, Vec3::ZERO, &[(LEFT, old_node)]);
        let _ = centres(&mut world, c);
        let o = world.place_mut(c).unwrap();
        o.position = new_at;
        o.orientation = Vec3::X;
        world.model_state_mut(c).unwrap().posed.crust_nodes = vec![(LEFT, new_node)];
        match remake {
            Remake::Nothing => {}
            Remake::ClientPass => update_melee_ring_centre(&mut world, c),
            Remake::RefreshShown => refresh_open(&mut world, c),
            Remake::RefreshHidden => {
                world.model_state_mut(c).unwrap().scene = crate::world::objects::scene::Scene::gone();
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

/// Whenever the frame's client pass gives a creature its client update, the creature's rings shall be centred where it
/// stands then, so a claim on them is made about the creature and not about the place its model was loaded at (#589:
/// an attacker beside the hero found no place on a ring left where the hero's model was loaded); a creature off the
/// shown list keeps its old centres. [AIUpdate 0x006BD4D0: the loop 0x006BD5D2..0x006BD5F4, UpdateMeleeRingCentre
/// 0x006A3060; ClientAIMaster::Update 0x0064A2D0 at 0x0064A463]
#[test]
fn the_client_pass_centres_a_shown_creatures_rings_where_it_stands() {
    /// The frame's seconds.
    const STEP: f32 = 0.016;
    // (case, whether it is shown, the centres made again)
    let cases = [
        ("shown: its client update makes them again", true, true),
        ("off the shown list: no client update", false, false),
    ];
    let (old_node, new_node, new_at) = (xyz(5.0, 0.0, 0.0), xyz(7.0, 0.0, 0.0), xyz(10.0, 0.0, 0.0));
    for (case, shown, again) in cases {
        let mut world = World::default();
        let c = with_nodes(&mut world, HANDS, Vec3::ZERO, &[(LEFT, old_node)]);
        let _ = centres(&mut world, c);
        if !shown {
            // Hidden by `SetVisible(0)` (0x0069A950), its fade run out: off the client master's list.
            let mut f = crate::scripting::delivery::functions(&mut world);
            crate::world::objects::scene::set_visible(&mut f.game, c, false, 0.0, 0.0);
            for dt in [0.5, 0.0] {
                crate::world::objects::scene::tick_scene(&mut world, dt, 0.0);
            }
        }
        let o = world.place_mut(c).unwrap();
        o.position = new_at;
        o.orientation = Vec3::X;
        world.model_state_mut(c).unwrap().posed.crust_nodes = vec![(LEFT, new_node)];
        crate::frame::client_parts(&mut crate::scripting::delivery::functions(&mut world).game, STEP);
        let want = if again {
            [new_at + Vec3::X * MOST_OFFSET * OFFSET_SHARE, new_node]
        } else {
            [OFFSET_CENTRE, old_node]
        };
        let got = centres(&mut world, c);
        assert!(near(got[0], want[0]) && near(got[1], want[1]), "{case}: {got:?}");
    }
}

/// When a creature's model is built for a new appearance or loaded, the creature shall immediately hold no claim and no
/// body on its rings, and have the rings of its appearance now. [CreateMeleeRings 0x006AC2A0 at 0x006AC2B4, from
/// BuildModel 0x006BDC70 at 0x006BE1E6 and OnModelLoaded 0x006C04C0 at 0x006C058E]
#[test]
fn a_model_built_for_a_new_appearance_or_loaded_drops_every_claim_and_body() {
    let mut world = World::default();
    let target = creature(&mut world, ALWAYS, Vec3::ZERO);
    let attacker = creature(&mut world, HUMAN, xyz(0.0, 3.0, 0.0));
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
    crate::game::items::equipment::build_model(&mut with_book(&mut world).game, target, false);
    assert_eq!(
        holders(&world, target, 0),
        [attacker],
        "a build of the same appearance keeps the claim"
    );
    assert_eq!(bodies_on(&world, target, 0, 20), [body], "and the body");
    world.model_state_mut(target).unwrap().appearance = WIDE;
    crate::game::items::equipment::build_model(&mut with_book(&mut world).game, target, true);
    assert!(
        holders(&world, target, 0).is_empty(),
        "a new appearance's rings hold no claim"
    );
    assert!(bodies_on(&world, target, 0, 20).is_empty(), "nor any body");
    let (_, wide) = nearest(&mut world, target, Vec3::ZERO).unwrap();
    assert!(
        (wide - radius(WIDE_SPACE)).abs() < RING_CLOSE,
        "the new appearance's ring: {wide}"
    );
    world.model_state_mut(target).unwrap().appearance = ALWAYS;
    crate::game::items::equipment::build_model(&mut with_book(&mut world).game, target, true);
    held(&mut world);
    crate::world::creature::model_loaded::on_model_loaded(
        &mut with_book(&mut world).game,
        target,
        crate::world::creature::model_loaded::MODEL_LOADED,
    );
    assert!(holders(&world, target, 0).is_empty(), "a model's load holds no claim");
    assert!(bodies_on(&world, target, 0, 20).is_empty(), "nor any body");
}
