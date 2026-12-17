use super::*;

fn v(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3::new(x, y, z)
}

fn node(lo: Vec3, hi: Vec3, at: Vec3) -> NodeBox {
    NodeBox {
        bounds: Some((lo, hi)),
        world_translation: at,
    }
}

fn boxless(at: Vec3) -> NodeBox {
    NodeBox {
        bounds: None,
        world_translation: at,
    }
}

#[test]
fn bounds_from_mesh_nodes_0x00549140() {
    let zero = Vec3::ZERO;
    let rows: &[(Vec3, &[NodeBox], (Vec3, Vec3))] = &[
        // With no node that has a box, both corners are the out-parameters' initial zeros (0x0054922F).
        (v(5.0, 6.0, 7.0), &[], (zero, zero)),
        (v(5.0, 6.0, 7.0), &[boxless(v(1.0, 2.0, 3.0))], (zero, zero)),
        // Each box is moved by its node's translation and by minus the object's place: (box + translation) - place.
        (
            v(4.0, 5.0, 6.0),
            &[node(v(-1.0, -2.0, -3.0), v(1.0, 2.0, 3.0), v(10.0, 20.0, 30.0))],
            (v(5.0, 13.0, 21.0), v(7.0, 17.0, 27.0)),
        ),
        // A sub-pixel corner at this distance rounds away before subtracting the object's position.
        (
            v(1024.0, 0.0, 0.0),
            &[node(zero, v(0.00005, 1.0, 1.0), v(1024.0, 0.0, 0.0))],
            (zero, v(0.0, 1.0, 1.0)),
        ),
        // The bounds are the per-axis union of the moved boxes: least min, greatest max, each axis on its own.
        (
            v(10.0, 0.0, 0.0),
            &[
                node(v(-1.0, -1.0, 0.0), v(1.0, 1.0, 2.0), v(10.0, 0.0, 0.0)),
                node(v(0.0, 0.0, 0.0), v(1.0, 3.0, 1.0), v(10.0, 0.0, 1.0)),
                node(v(-4.0, 0.0, 0.0), v(0.0, 0.0, 5.0), v(10.0, 0.0, 0.0)),
            ],
            (v(-4.0, -1.0, 0.0), v(1.0, 3.0, 5.0)),
        ),
        // A chunk's box is its stored corners as held (`MeshChunk::GetBounds` 0x0057E640 copies them,
        // 0x0057E66A..0x0057E67F, with no compare and no arithmetic): a lone node at the object's place gives back
        // exactly the two corners it stores, each in its own slot, even where the stored least corner lies beyond
        // the stored most.
        (
            zero,
            &[node(v(-0.125, 0.3, -7.75), v(2.5, 0.7, 11.0), zero)],
            (v(-0.125, 0.3, -7.75), v(2.5, 0.7, 11.0)),
        ),
        // Not sorted, not normalised: the corners come through in the slots the chunk keeps them in.
        (
            zero,
            &[node(v(3.0, -1.0, 4.0), v(1.0, 2.0, -4.0), zero)],
            (v(3.0, -1.0, 4.0), v(1.0, 2.0, -4.0)),
        ),
        // A node with no box (its slot 0x84 answers no, 0x005492A2) adds nothing, wherever it stands.
        (
            zero,
            &[
                boxless(v(-99.0, -99.0, -99.0)),
                node(v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0), zero),
                boxless(v(99.0, 99.0, 99.0)),
            ],
            (v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0)),
        ),
        // The first node with a box sets both corners (0x0054931B): a box wholly away from the place is not
        // stretched to the initial zeros, on either side.
        (
            zero,
            &[node(v(1.0, 2.0, 3.0), v(4.0, 5.0, 6.0), zero)],
            (v(1.0, 2.0, 3.0), v(4.0, 5.0, 6.0)),
        ),
        (
            zero,
            &[node(v(-6.0, -5.0, -4.0), v(-3.0, -2.0, -1.0), zero)],
            (v(-6.0, -5.0, -4.0), v(-3.0, -2.0, -1.0)),
        ),
        // Min and max fold apart, each from its own corner of each box: an inverted box is taken as given, no swap.
        (
            zero,
            &[node(v(3.0, 3.0, 3.0), v(1.0, 1.0, 1.0), zero)],
            (v(3.0, 3.0, 3.0), v(1.0, 1.0, 1.0)),
        ),
        (
            zero,
            &[
                node(v(3.0, 3.0, 3.0), v(1.0, 1.0, 1.0), zero),
                node(v(2.0, 2.0, 2.0), zero, zero),
            ],
            (v(2.0, 2.0, 2.0), v(1.0, 1.0, 1.0)),
        ),
    ];
    for (i, &(place, nodes, corners)) in rows.iter().enumerate() {
        assert_eq!(bounds_from_mesh_nodes(place, nodes), corners, "row {i}");
    }
}

/// A held corner is replaced only by one strictly beyond it (0x005493DE, 0x0054946E): a tie keeps the held value
/// (+0 against -0), a later NaN does not replace a number, and a held NaN stays.
#[test]
fn bounds_keep_the_held_corner_on_a_tie_or_nan() {
    // A -0 translation keeps each corner's sign through the place's sum (-0 + +0 would be +0, as on the x87).
    let minus = v(-0.0, -0.0, -0.0);
    let zero_then_negative_zero = [node(Vec3::ZERO, minus, minus), node(minus, Vec3::ZERO, minus)];
    let (min, max) = bounds_from_mesh_nodes(Vec3::ZERO, &zero_then_negative_zero);
    assert!(min.to_array().iter().all(|v| v.to_bits() == 0.0f32.to_bits()));
    assert!(max.to_array().iter().all(|v| v.to_bits() == (-0.0f32).to_bits()));

    let nan = v(f32::NAN, f32::NAN, f32::NAN);
    let (one, two) = (v(1.0, 1.0, 1.0), v(2.0, 2.0, 2.0));
    let number_then_nan = [node(one, two, Vec3::ZERO), node(nan, nan, Vec3::ZERO)];
    assert_eq!(bounds_from_mesh_nodes(Vec3::ZERO, &number_then_nan), (one, two));

    let nan_then_number = [
        node(nan, nan, Vec3::ZERO),
        node(v(-5.0, -5.0, -5.0), v(5.0, 5.0, 5.0), Vec3::ZERO),
    ];
    let (min, max) = bounds_from_mesh_nodes(Vec3::ZERO, &nan_then_number);
    assert!(min.to_array().iter().chain(max.to_array().iter()).all(|v| v.is_nan()));
}

/// A humanoid's box: a metre square about its feet, two high.
const FIGURE_BOX: [Vec4; 2] = [[-0.5, -0.5, 0.0, 1.0], [0.5, 0.5, 2.0, 1.0]];

fn close(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-5
}

fn figure_at(place: Vec3) -> ObjectBounds {
    ObjectBounds {
        place,
        ..ObjectBounds::instantiate(FIGURE_BOX, [])
    }
}

/// `Instantiate` (0x00568590) and `ExpandObjectBounds` (0x00566410): an object's box shall be its blueprint's, each
/// corner over its w, widened by each part's blueprint's box, a part's corner of w 0 taken as it is.
#[test]
fn instantiate_0x00568590_widens_the_blueprints_box_by_each_parts() {
    let bounds = ObjectBounds::instantiate(
        [[-2.0, -2.0, 0.0, 2.0], [2.0, 2.0, 4.0, 2.0]],
        [
            [[-2.0, 0.0, 0.0, 2.0], [4.0, 4.0, 4.0, 2.0]],
            [[0.0, -3.0, 0.0, 0.0], [0.0, 0.0, 0.0, 0.0]],
        ],
    );
    assert_eq!(bounds.box_min, Vec3::new(-1.0, -3.0, 0.0));
    assert_eq!(bounds.box_max, Vec3::new(2.0, 2.0, 2.0));
    assert_eq!(
        (bounds.flags, bounds.scale, bounds.tracked),
        (0, 1.0, None),
        "the rest as the constructor leaves it"
    );
}

#[test]
fn set_uniform_scale_0x00545330_rebuilds_the_primary_box_on_changes() {
    let blueprint = [[-2.0, 0.0, 0.0, 2.0], [6.0, 0.0, 4.0, 2.0]];
    let parts = [[[-8.0, -8.0, -8.0, 1.0], [8.0, 8.0, 8.0, 1.0]]];
    let mut bounds = ObjectBounds::instantiate(blueprint, parts);
    bounds.set_uniform_scale(1.0);
    assert_eq!(bounds.box_min, Vec3::new(-8.0, -8.0, -8.0));
    assert_eq!(bounds.box_max, Vec3::new(8.0, 8.0, 8.0));

    bounds.set_uniform_scale(2.0);
    assert_eq!(bounds.box_min, Vec3::new(-2.0, 0.0, 0.0));
    assert_eq!(bounds.box_max, Vec3::new(6.0, 0.0, 4.0));
    let (centre, radius) = bounds.world_bounding_sphere().unwrap();
    assert_eq!(centre, Vec3::new(4.0, 0.0, 4.0));
    assert_eq!(radius, 80.0f32.sqrt() * 0.5);

    bounds.set_uniform_scale(1.0);
    assert_eq!(
        (bounds.box_min, bounds.box_max),
        (Vec3::new(-1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 2.0))
    );
}

/// 0x0054556D-0x005455DD: an object whose box's squared diagonal is no more than 0.0001 shall make no sphere; one a
/// little longer shall.
#[test]
fn world_bounding_sphere_0x00545540_a_box_too_small_makes_none() {
    assert_eq!(ObjectBounds::default().world_bounding_sphere(), None);
    let mut thin = ObjectBounds::instantiate([[0.0; 4], [0.02, 0.0, 0.0, 1.0]], []);
    assert!(thin.world_bounding_sphere().is_some());
}

/// 0x00545612-0x005456B5, 0x00545750: an object that tracks no node shall have the middle of its box, turned and
/// scaled with it, at its place as the centre, and half its box's diagonal as the radius.
#[test]
fn world_bounding_sphere_0x00545540_is_the_box_about_the_place() {
    let (centre, radius) = figure_at(Vec3::new(10.0, 0.0, 0.0)).world_bounding_sphere().unwrap();
    assert!(close(centre, Vec3::new(10.0, 0.0, 1.0)), "{centre:?}");
    assert!((radius - 6.0f32.sqrt() * 0.5).abs() < 1e-6, "{radius}");
    let half_turn = std::f32::consts::FRAC_1_SQRT_2;
    let mut turned = ObjectBounds {
        orientation: Quat::from_xyzw(0.0, 0.0, half_turn, half_turn),
        scale: 2.0,
        ..ObjectBounds::instantiate([[0.0, -0.5, 0.0, 1.0], [2.0, 0.5, 2.0, 1.0]], [])
    };
    let (centre, _) = turned.world_bounding_sphere().unwrap();
    assert!(close(centre, Vec3::new(0.0, 2.0, 2.0)), "{centre:?}");
}

/// 0x005455E2-0x0054560E, 0x005456C0-0x0054574E: an object with flag 0x100 that tracks a node shall have its box's
/// middle about that node's world translation, and its radius the distance from its place to that centre where that
/// is more than half the diagonal, half the diagonal otherwise; without flag 0x100 the node shall not count.
#[test]
fn world_bounding_sphere_0x00545540_a_figure_follows_its_root_bone() {
    let half_diagonal = 6.0f32.sqrt() * 0.5;
    let mut lifted = ObjectBounds {
        flags: FLAG_0X100,
        tracked: Some(Vec3::new(0.0, 0.0, 0.5)),
        ..figure_at(Vec3::ZERO)
    };
    let (centre, radius) = lifted.world_bounding_sphere().unwrap();
    assert!(close(centre, Vec3::new(0.0, 0.0, 1.5)), "{centre:?}");
    assert!((radius - 1.5).abs() < 1e-6, "the place 1.5 from the centre: {radius}");
    let mut sunk = ObjectBounds {
        tracked: Some(Vec3::new(0.0, 0.0, -1.0)),
        ..lifted
    };
    let (centre, radius) = sunk.world_bounding_sphere().unwrap();
    assert!(close(centre, Vec3::ZERO), "{centre:?}");
    assert!(
        (radius - half_diagonal).abs() < 1e-6,
        "the place at the centre: {radius}"
    );
    let mut untracked = ObjectBounds { flags: 0, ..lifted };
    let (centre, radius) = untracked.world_bounding_sphere().unwrap();
    assert!(close(centre, Vec3::new(0.0, 0.0, 1.0)), "{centre:?}");
    assert!((radius - half_diagonal).abs() < 1e-6, "{radius}");
}

/// 0x00545582, 0x0054576C-0x005457C7: an object with flag 0x10000 shall hold the first sphere it makes and give
/// that one after, wherever it goes; one without shall make its sphere anew each time.
#[test]
fn world_bounding_sphere_0x00545540_flag_0x10000_holds_the_first_sphere() {
    let mut kept = ObjectBounds {
        flags: KEEPS_SPHERE,
        ..figure_at(Vec3::ZERO)
    };
    let first = kept.world_bounding_sphere().unwrap();
    assert_eq!(kept.flags, KEEPS_SPHERE | SPHERE_HELD);
    kept.place = Vec3::new(5.0, 0.0, 0.0);
    assert_eq!(kept.world_bounding_sphere(), Some(first), "the held sphere");
    let mut moving = figure_at(Vec3::ZERO);
    moving.world_bounding_sphere();
    moving.place = Vec3::new(5.0, 0.0, 0.0);
    let (centre, _) = moving.world_bounding_sphere().unwrap();
    assert!(close(centre, Vec3::new(5.0, 0.0, 1.0)), "{centre:?}");
    assert_eq!(moving.flags, 0, "nothing held");
}

/// 0x0054556D: an object with flag 0x40 (baked static) shall give the sphere it holds, whatever its box.
#[test]
fn world_bounding_sphere_0x00545540_a_baked_object_gives_its_held_sphere() {
    let mut baked = ObjectBounds {
        flags: BAKED_STATIC,
        sphere_centre: Vec3::new(1.0, 2.0, 3.0),
        sphere_radius: 4.0,
        ..figure_at(Vec3::ZERO)
    };
    assert_eq!(baked.world_bounding_sphere(), Some((Vec3::new(1.0, 2.0, 3.0), 4.0)));
}
