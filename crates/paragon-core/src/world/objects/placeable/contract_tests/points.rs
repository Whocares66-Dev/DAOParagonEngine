//! The points a placeable offers others: its use points (`CollectNodePoints` 0x00751EA0, `GetNearestPointInList`
//! 0x0074F650) and the jump to it, its strike point (`GetStrikePoint` 0x0074D580) and whether it blocks sight
//! (`BlocksSight` 0x0067A670), and its height (`GetModelTopHeight` 0x0074CC80, `GetHeight` 0x00750F80).

use super::*;
use crate::game::combat::attack::line_of_sight::{
    SIGHT_BLOCKING_BASE_TYPE, SIGHT_BLOCKING_DOOR, attack_sight_ray, line_of_sight_passes, placeable_blocks_sight,
    placeable_strike_point,
};
use crate::world::objects::placeables::{
    ModelNode, USE_POINT_NODE, jump_point_of_placeable, model_top_height, nearest_use_point, node_point,
    use_points_of_model,
};

/// When a creature is jumped to a placeable, the placeable shall immediately give the use point nearest the creature,
/// facing the placeable, and with none its own place facing +x. [CSSubActionHandler::JumpToObject 0x007A3DC0,
/// Vector3::Normalized 0x00451A30 at 0x007A3DE2; GetNearestPointInList 0x0074F650]
#[test]
fn a_jump_to_a_placeable_lands_at_its_nearest_use_point_facing_it() {
    let (mut w, p) = made();
    assert_eq!(jump_point_of_placeable(&w, p), Some((Vec3::ZERO, Vec3::X)));
    w.placeable_mut(p).unwrap().use_points = vec![Vec3::new(5.0, 0.0, 0.0), Vec3::new(0.0, 2.0, 0.0)];
    assert_eq!(
        jump_point_of_placeable(&w, p),
        Some((Vec3::new(0.0, 2.0, 0.0), Vec3::new(0.0, -1.0, 0.0)))
    );
}

/// When the use point nearest a place is asked, the placeable shall immediately answer the first point at the least 3-D
/// distance, and with none its own place. [CCPlaceable::GetNearestPointInList 0x0074F650: 0x0074F686, 0x0074F69D,
/// 0x0074F6B3..0x0074F742, 0x0074F728]
#[test]
fn the_nearest_use_point_is_the_first_at_the_least_3d_distance() {
    struct Case {
        name: &'static str,
        at: Vec3,
        points: &'static [Vec3],
        from: Vec3,
        nearest: Vec3,
    }
    const fn row(name: &'static str, at: Vec3, points: &'static [Vec3], from: Vec3, nearest: Vec3) -> Case {
        Case {
            name,
            at,
            points,
            from,
            nearest,
        }
    }
    const fn v(x: f32, y: f32, z: f32) -> Vec3 {
        Vec3::new(x, y, z)
    }
    const LINE: &[Vec3] = &[v(10.0, 0.0, 0.0), v(3.0, 0.0, 0.0), v(-6.0, 0.0, 0.0)];
    const HIGH: &[Vec3] = &[v(1.0, 0.0, 10.0), v(3.0, 0.0, 0.0)];
    const EQUAL: &[Vec3] = &[v(9.0, 0.0, 0.0), v(0.0, 2.0, 0.0), v(-2.0, 0.0, 0.0), v(0.0, 0.0, 2.0)];
    const SINGLE: &[Vec3] = &[v(20.0, 0.0, 0.0)];
    const MIRRORED: &[Vec3] = &[v(9.0, 0.0, 0.0), v(-2.0, 0.0, 0.0), v(0.0, 2.0, 0.0), v(0.0, 0.0, 2.0)];
    #[rustfmt::skip]
    let cases = [
        row("no points: its place", v(1.0, 2.0, 3.0), &[], Vec3::ZERO, v(1.0, 2.0, 3.0)),
        row("no points, from far", v(1.0, 2.0, 3.0), &[], v(100.0, -50.0, 7.0), v(1.0, 2.0, 3.0)),
        row("the nearest", Vec3::ZERO, LINE, Vec3::ZERO, v(3.0, 0.0, 0.0)),
        row("a later nearer one", Vec3::ZERO, LINE, v(-5.0, 0.0, 0.0), v(-6.0, 0.0, 0.0)),
        row("the first nearer", Vec3::ZERO, LINE, v(9.0, 0.0, 0.0), v(10.0, 0.0, 0.0)),
        row("height counts", Vec3::ZERO, HIGH, Vec3::ZERO, v(3.0, 0.0, 0.0)),
        row("from up there, the high one", Vec3::ZERO, HIGH, v(0.0, 0.0, 10.0), v(1.0, 0.0, 10.0)),
        row("the first of equals", Vec3::ZERO, EQUAL, Vec3::ZERO, v(0.0, 2.0, 0.0)),
        row("the first of equals, reordered", Vec3::ZERO, MIRRORED, Vec3::ZERO, v(-2.0, 0.0, 0.0)),
        row("a single point over its own nearer place", Vec3::ZERO, SINGLE, v(0.5, 0.0, 0.0), v(20.0, 0.0, 0.0)),
    ];
    for case in cases {
        assert_eq!(
            nearest_use_point(case.at, case.points, case.from),
            case.nearest,
            "{}",
            case.name
        );
    }
}

/// When a placeable's model arrives, the placeable shall immediately add, after those it held, a point for each
/// use-point node in the model's order, placed by its place and rotation. [CCPlaceable::CollectNodePoints 0x00751EA0:
/// 0x00751EF1, 0x00751EF9, 0x00751F10..0x00751F95, 0x00751F8B; OnModelReady 0x00751FB0: 0x00752007, 0x00752015]
#[test]
fn a_models_arrival_adds_a_use_point_for_each_node_in_order() {
    use crate::math::Quat;
    let mut w = World::default();
    let p = standing(&mut w, 1, 0);
    arrive(&mut w, p, false);
    assert_eq!(w.placeable(p).unwrap().use_points, MODEL_USE_POINTS);
    arrive(&mut w, p, false);
    assert_eq!(
        w.placeable(p).unwrap().use_points,
        [MODEL_USE_POINTS, MODEL_USE_POINTS].concat(),
        "added after the ones held"
    );
    let bare = standing(&mut w, 5, 0);
    arrive(&mut w, bare, false);
    assert!(w.placeable(bare).unwrap().use_points.is_empty(), "a model with none");
    // Placed by the place and the quaternion: a quarter turn about z takes +x onto +y. Kept as made: a move after
    // keeps them, and the jump reads them.
    let p = standing(&mut w, 1, 0);
    w.place_mut(p).unwrap().position = Vec3::new(10.0, 20.0, 30.0);
    w.place_mut(p)
        .unwrap()
        .load_rotation(Quat::from_rotation_z(std::f32::consts::FRAC_PI_2));
    arrive(&mut w, p, false);
    let held = w.placeable(p).unwrap().use_points.clone();
    assert!((held[0] - Vec3::new(10.0, 21.0, 30.0)).length() < 1e-4, "{:?}", held[0]);
    assert!((held[1] - Vec3::new(8.0, 20.0, 30.5)).length() < 1e-4, "{:?}", held[1]);
    w.place_mut(p).unwrap().position = Vec3::new(8.0, 20.0, 30.0);
    assert_eq!(w.placeable(p).unwrap().use_points, held);
    assert_eq!(jump_point_of_placeable(&w, p).map(|(spot, _)| spot), Some(held[1]));
}

/// When a use-point node's place is read, the placeable shall immediately divide x, y and z by its w, a w of 0 (either
/// sign) by 1 and a NaN like any other. [CCPlaceable::CollectNodePoints 0x00751EA0: 0x00751F45, 0x00751F4E, 0x00751F52,
/// 0x00751F58, 0x00751F64]
#[test]
fn a_use_points_place_is_divided_by_its_w() {
    #[rustfmt::skip]
    let cases = [([2.0, 4.0, 6.0, 2.0], Vec3::new(1.0, 2.0, 3.0)), ([1.0, 2.0, 3.0, 4.0], Vec3::new(0.25, 0.5, 0.75)), ([1.0, -2.0, 3.0, -1.0], Vec3::new(-1.0, 2.0, -3.0)), ([7.0, 8.0, 9.0, 1.0], Vec3::new(7.0, 8.0, 9.0)), ([2.0, 4.0, 6.0, 0.0], Vec3::new(2.0, 4.0, 6.0)), ([2.0, 4.0, 6.0, -0.0], Vec3::new(2.0, 4.0, 6.0))];
    for (node, point) in cases {
        assert_eq!(node_point(node), point, "{node:?}");
    }
    let unordered = node_point([2.0, 4.0, 6.0, f32::NAN]);
    assert!(unordered.x.is_nan() && unordered.y.is_nan() && unordered.z.is_nan());
}

/// When a model's use points are read, the placeable shall immediately take the nodes labelled 0x70727375, each under
/// its parents' translation, rotation and scale, and no other node. [ReadUsePointBlueprint 0x00590CF0: 0x00590E53]
#[test]
fn a_models_use_points_are_its_usrp_nodes_under_their_parents() {
    use crate::math::Quat;
    assert_eq!(USE_POINT_NODE.as_bytes(), 0x7072_7375_u32.to_le_bytes());
    let node = |parent, use_point, translation| ModelNode {
        parent,
        use_point,
        translation,
        rotation: Quat::IDENTITY,
        scale: 1.0,
    };
    let nodes = [
        ModelNode {
            rotation: Quat::from_rotation_z(std::f32::consts::FRAC_PI_2),
            scale: 2.0,
            ..node(None, false, Vec3::new(1.0, 0.0, 0.0))
        },
        node(Some(0), true, Vec3::new(1.0, 0.0, 0.0)),
        node(Some(0), false, Vec3::new(0.0, 5.0, 0.0)),
        node(None, true, Vec3::new(0.0, 0.0, 3.0)),
    ];
    let points = use_points_of_model(&nodes);
    assert_eq!(points.len(), 2);
    assert!(
        (points[0] - Vec3::new(1.0, 2.0, 0.0)).length() < 1e-5,
        "{:?}",
        points[0]
    );
    assert_eq!(points[1], Vec3::new(0.0, 0.0, 3.0));
    assert!(use_points_of_model(&nodes[..1]).is_empty());
}

/// When a placeable's strike point is asked, the placeable shall immediately answer its first crust hook 1 node,
/// divided by its w unless 0, in place of its position, else its position. [GetStrikePoint 0x0074D580: 0x0074D5C2,
/// 0x0074D5C6, 0x0074D5F1; FindCrustHookNode 0x00547D20; NormalizeW 0x004D4650]
#[test]
fn a_placeables_strike_point_is_its_first_crust_hook_1_node() {
    const AT: Vec3 = Vec3::new(3.0, -2.0, 0.5);
    /// A node of hook 1's place.
    const NODE: Vec3 = Vec3::new(4.0, 1.0, 2.0);
    /// The float tolerance of a ray's ends.
    const TOLERANCE: f32 = 1e-5;
    // (case, the crust nodes, the strike point)
    #[rustfmt::skip]
    let cases: [(&str, Vec<(i32, Vec3)>, Vec3); 5] = [
        ("no model's nodes", vec![], AT),
        ("no node of hook 1", vec![(0, Vec3::X * 9.0), (2, Vec3::X * 7.0)], AT),
        ("the hook 1 node, not added", vec![(1, NODE)], NODE),
        ("the first of hook 1", vec![(4, Vec3::Y), (1, NODE), (1, Vec3::X * 5.0), (0, Vec3::Y)], NODE),
        ("two of hook 1: the first", vec![(1, NODE), (1, Vec3::X * 9.0)], NODE),
    ];
    for (case, nodes, point) in cases {
        let (mut w, area) = crate::test_support::world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, AT);
        w.model_state_mut(lever).unwrap().posed.crust_nodes = nodes;
        assert_eq!(
            placeable_strike_point(w.model_state(lever).unwrap(), w.place(lever).unwrap()),
            point,
            "{case}"
        );
        let me = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let ray = attack_sight_ray(&mut no_rules(&mut w).game, me, lever).unwrap();
        let d = ray.to - point;
        assert!(
            d.x.abs() < TOLERANCE && d.y.abs() < TOLERANCE && d.z.abs() < TOLERANCE,
            "{case}: the sight runs to it"
        );
    }
    // The node's world place divided through by its w; a w of 0 taken as 1.
    let at = Vec3::new(1.0, 1.0, 1.0);
    // (case, the node, the point)
    let cases: [(&str, Option<[f32; 4]>, Vec3); 4] = [
        ("w 2", Some([2.0, 4.0, 6.0, 2.0]), Vec3::new(1.0, 2.0, 3.0)),
        ("w 1", Some([2.0, 4.0, 6.0, 1.0]), Vec3::new(2.0, 4.0, 6.0)),
        ("w 0", Some([2.0, 4.0, 6.0, 0.0]), Vec3::new(2.0, 4.0, 6.0)),
        ("no node", None, at),
    ];
    for (case, node, point) in cases {
        assert_eq!(crate::world::doors::aim_point(at, node), point, "{case}");
    }
    // A host's node: its place over its w replaces the position, it is not added to it.
    assert_eq!(
        crate::world::doors::aim_point(Vec3::new(10.0, 20.0, 1.0), Some([2.0, 4.0, 1.0, 2.0])),
        Vec3::new(1.0, 2.0, 0.5)
    );
}

/// When a placeable is hit by a sight ray, the placeable shall immediately block the sight only for its BaseType 1, a
/// door, or 8. [BlocksSight 0x0067A670: 0x0067A676, 0x0067A67A, 0x0067A67E]
#[test]
fn only_a_door_or_base_type_8_blocks_sight() {
    for t in [SIGHT_BLOCKING_DOOR, SIGHT_BLOCKING_BASE_TYPE] {
        assert!(placeable_blocks_sight(Some(t)), "{t}");
        assert!(
            !line_of_sight_passes(true, Some((7, placeable_blocks_sight(Some(t)))), OBJECT_INVALID),
            "{t}"
        );
    }
    for t in [0, 2, 3, 4, 5, 6, 7, 9, 10, 255] {
        assert!(!placeable_blocks_sight(Some(t)), "base type {t}");
    }
    assert!(!placeable_blocks_sight(None), "no row");
}

/// When a placeable's model loads, the placeable shall immediately keep as its height its type's non-zero Height, else
/// its model box's top above its z, else 0. [GetModelTopHeight 0x0074CC80: 0x0074CCA1, 0x0074CCC6, 0x0074CCCF,
/// 0x0074CCD1..0x0074CCE6, 0x0074CD59..0x0074CE07, 0x0074CE11, 0x0074CE3F]
#[test]
fn a_placeables_height_is_its_types_or_its_boxs_top() {
    #[rustfmt::skip]
    let cases = [
        ("the type's height as it stands", Some(2.5), Some([9.0; 8]), 1.0, 2.5),
        ("a negative type height", Some(-1.5), None, 3.0, -1.5),
        ("no type height: the box", None, Some([9.0; 8]), 1.0, 8.0),
        ("a type height of 0: the box", Some(0.0), Some([9.0; 8]), 1.0, 8.0),
        ("a type height of -0: the box", Some(-0.0), Some([9.0; 8]), 1.0, 8.0),
        ("no type height, no box", None, None, 1.0, 0.0),
        ("a type height of 0, no box", Some(0.0), None, 1.0, 0.0),
        ("the highest corner, third", None, Some([1.0, 2.0, 7.0, 3.0, 0.0, 4.0, 5.0, 6.0]), 0.0, 7.0),
        ("the highest corner, first", None, Some([9.0, 2.0, 1.0, 3.0, 0.0, 4.0, 5.0, 6.0]), 0.0, 9.0),
        ("the highest corner, last", None, Some([1.0, 2.0, 1.0, 3.0, 0.0, 4.0, 5.0, 8.0]), 0.0, 8.0),
        ("a NaN later is passed over", None, Some([1.0, f32::NAN, 2.0, 0.0, 0.0, 0.0, 0.0, 0.0]), 0.0, 2.0),
        ("above its z", None, Some([4.0; 8]), 1.5, 2.5),
        ("below its z", None, Some([1.0; 8]), 3.0, -2.0),
    ];
    for (name, height, corners, z, top) in cases {
        assert_eq!(model_top_height(height, corners, z), top, "{}", name);
    }
    assert!(
        model_top_height(Some(f32::NAN), Some([9.0; 8]), 1.0).is_nan(),
        "a NaN type height is not 0"
    );
    assert!(
        model_top_height(None, Some([f32::NAN, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]), 0.0).is_nan(),
        "a NaN first corner stays"
    );
}

/// When the row gives zero the placeable shall answer the top of its rotated box above its origin.
/// [CCPlaceable::GetModelTopHeight 0x0074CC80, GetWorldBoundingBoxCorners 0x00543010]
#[test]
fn a_placeables_height_uses_its_placed_box_when_the_row_gives_zero() {
    struct Geometry;
    impl Data for Geometry {
        fn m2da_float(&self, _: i32, _: &str, row: i32, _: &str) -> Option<f32> {
            Some(if row == 7 { 2.5 } else { 0.0 })
        }

        fn placeable_bounds(&self, appearance: i32) -> Option<[Vec3; 2]> {
            assert_eq!(appearance, 8);
            Some([Vec3::new(-1.0, -3.0, 0.0), Vec3::new(1.0, 2.0, 0.96)])
        }
    }
    use crate::world::objects::get_height;
    let (mut w, area) = crate::test_support::world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(1.0, 2.0, 12.5));
    w.model_state_mut(p).unwrap().appearance = 8;
    assert_eq!(get_height(&w, &Geometry, p, false), 0.0);
    assert!((get_height(&w, &Geometry, p, true) - 0.96).abs() < 1e-5);
    w.place_mut(p)
        .unwrap()
        .load_rotation(crate::math::Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2));
    assert!((get_height(&w, &Geometry, p, true) - 3.0).abs() < 1e-5);
    w.model_state_mut(p).unwrap().appearance = 7;
    assert_eq!(get_height(&w, &Geometry, p, true), 2.5);
}

/// When a placeable's height is asked, the placeable shall immediately answer the height its model's load kept, 0 with
/// no model, whatever its z. [CCPlaceable::GetHeight 0x00750F80; GetModelTopHeight 0x0074CC80: 0x0074CCA1, 0x0074CCC6]
#[test]
fn a_placeables_height_is_its_types_with_a_model_whatever_its_place() {
    struct Case {
        name: &'static str,
        appearance: i32,
        z: f32,
        tables: Option<&'static str>,
        model: bool,
        height: f32,
    }
    const fn row(
        name: &'static str,
        appearance: i32,
        z: f32,
        tables: Option<&'static str>,
        model: bool,
        height: f32,
    ) -> Case {
        Case {
            name,
            appearance,
            z,
            tables,
            model,
            height,
        }
    }

    use crate::world::objects::get_height;
    let heights = crate::test_support::TableRows::default().float(93, "Height", 7, 2.5);
    let zero = crate::test_support::TableRows::default().float(93, "Height", crate::test_support::ANY, 0.0);
    #[rustfmt::skip]
    let cases = [
        row("its type's, with a model", 7, 0.0, Some("heights"), true, 2.5),
        row("its type's at z 5", 7, 5.0, Some("heights"), true, 2.5),
        row("its type's at z 40", 7, 40.0, Some("heights"), true, 2.5),
        row("no model", 7, 0.0, Some("heights"), false, 0.0),
        row("a row with no Height, no box", 8, 0.0, Some("heights"), true, 0.0),
        row("a Height of 0", 8, 0.0, Some("zero"), true, 0.0),
        row("no rules", 8, 0.0, None, true, 0.0),
    ];
    for case in cases {
        let (mut w, area) = crate::test_support::world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(0.0, 0.0, case.z));
        w.model_state_mut(p).unwrap().appearance = case.appearance;
        let data: &dyn Data = match case.tables {
            Some("heights") => &heights,
            Some(_) => &zero,
            None => &crate::game::NoTables,
        };
        assert_eq!(get_height(&w, data, p, case.model), case.height, "{}", case.name);
    }
}
