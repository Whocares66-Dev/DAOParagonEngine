use super::*;

const IDENTITY: [Vec3; 3] = [Vec3::X, Vec3::Y, Vec3::Z];

/// An unturned box.
fn aligned(centre: Vec3, half: Vec3) -> WorldShape {
    WorldShape::Box {
        centre,
        half,
        axes: IDENTITY,
    }
}

/// A box about (10, 20, 30) of half extents (1, 2, 3), turned by `axes`.
fn a_box(axes: [Vec3; 3]) -> WorldShape {
    WorldShape::Box {
        centre: Vec3::new(10.0, 20.0, 30.0),
        half: Vec3::new(1.0, 2.0, 3.0),
        axes,
    }
}

fn capsule(p0: Vec3, p1: Vec3, radius: f32) -> WorldShape {
    WorldShape::Capsule { p0, p1, radius }
}

fn sphere(centre: Vec3, radius: f32) -> WorldShape {
    WorldShape::Sphere { centre, radius }
}

/// Runs the sampler on `draws` given in order, with a fixed `dir`: the point, how many draws it took and how many
/// directions it asked for.
fn sample(shape: WorldShape, draws: &[u32], dir: Vec3) -> (Vec3, usize, usize) {
    let (mut taken, mut asked) = (0, 0);
    let next = || {
        taken += 1;
        draws[taken - 1]
    };
    let p = get_random_point_in_shape(&shape, next, || {
        asked += 1;
        dir
    });
    (p, taken, asked)
}

/// Runs the surface sampler on `draws` given in order, with a fixed `dir`: the point, the normal, how many draws it
/// took and how many directions it asked for.
fn surface(shape: WorldShape, draws: &[u32], dir: Vec3) -> (Vec3, Vec3, usize, usize) {
    let (mut taken, mut asked) = (0, 0);
    let next = || {
        taken += 1;
        draws[taken - 1]
    };
    let (p, n) = get_random_point_and_normal_in_shape(&shape, next, || {
        asked += 1;
        dir
    });
    (p, n, taken, asked)
}

fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() <= 1e-4 && d.y.abs() <= 1e-4 && d.z.abs() <= 1e-4
}

// GetRandomPointInShape 0x0081CE60, box branch 0x0081CF15–0x0081CFC7.
// Draws arrive z, y, x. The signed offset rounds to f32 before scaling.
#[test]
fn box_draws_fill_axis_aligned_extents_in_reverse_order() {
    for (shape, draws, point) in [
        (a_box(IDENTITY), [32767; 3], [11., 22., 33.]),
        (a_box(IDENTITY), [0; 3], [9., 18., 27.]),
        (
            aligned(Vec3::ZERO, Vec3::new(1., 1., 1.)),
            [0, 8192, 32767],
            [1., -0.499_984_74, -1.],
        ),
        (
            aligned(Vec3::ZERO, Vec3::new(4., 4., 4.)),
            [1, 16384, 32767],
            [4., 0.000_122_070_31, -3.999_755_9],
        ),
        (
            aligned(Vec3::new(-50., 0., 50.), Vec3::new(1., 1., 1.)),
            [0; 3],
            [-51., -1., 49.],
        ),
    ] {
        assert_eq!(
            sample(shape, &draws, Vec3::X),
            (Vec3::from_array(point), 3, 0),
            "{draws:?}"
        );
    }
}

// 0x0081D020–0x0081D0C7: the first draw weights p0 and the second chooses the radial distance.
#[test]
fn capsule_draws_interpolate_from_p1_to_p0_then_move_radially() {
    let shape = capsule(Vec3::ZERO, Vec3::new(0., 10., 0.), 2.);
    for (draws, expected) in [
        ([0, 32767], [2., 10., 0.]),
        ([32767, 0], [0.; 3]),
        ([8192, 16384], [1.000_030_5, 7.499_923_7, 0.]),
    ] {
        assert_eq!(sample(shape, &draws, Vec3::X), (Vec3::from_array(expected), 2, 1));
    }
}

// 0x0081D109–0x0081D164: one radial draw and one direction, even at the centre.
#[test]
fn sphere_draws_span_centre_to_surface_in_world_space() {
    for (draw, x) in [(0, 0.), (1, 3.051_851e-5), (32767, 1.)] {
        assert_eq!(
            sample(sphere(Vec3::ZERO, 1.), &[draw], Vec3::X),
            (Vec3::new(x, 0., 0.), 1, 1)
        );
    }
    let shape = sphere(Vec3::new(1., 2., 3.), 4.);
    assert_eq!(sample(shape, &[16384], Vec3::Z), (Vec3::new(1., 2., 5.000_061), 1, 1));
    let far = sphere(Vec3::new(100., 200., 300.), 1.);
    for (r, y) in [(0, 200.), (100, 200.003_05), (20000, 200.610_37), (32767, 201.)] {
        assert_eq!(sample(far, &[r], Vec3::Y), (Vec3::new(100., y, 300.), 1, 1));
    }
}

// 0x0081D16F and 0x0081DA65.
#[test]
fn unsupported_shapes_use_the_origin_without_random_draws() {
    assert_eq!(sample(WorldShape::Other, &[], Vec3::X), (Vec3::ZERO, 0, 0));
    assert_eq!(surface(WorldShape::Other, &[], Vec3::X), (Vec3::ZERO, Vec3::Z, 0, 0));
}

/// With the geodesic sphere's own vertices as the direction (0x00A3C9E0), a sphere's point lies at the unit draw
/// times the radius from the centre, and its generator moves once a point; a box leaves it where it was.
#[test]
fn the_geodesic_vertex_sets_the_spheres_distance_and_moves_once_a_point() {
    let table = paragon_math::geodesic::get_geodesic_sphere();
    let mut seed = 0u32;
    let centre = Vec3::new(5.0, 5.0, 5.0);
    for (r, distance, next) in [
        (1000, 0.091_555_53, 0x0026_9ec3),
        (16384, 1.500_045_8, 0x1e27_8e7a),
        (32767, 3., 0xd2f6_5b55),
    ] {
        let p = get_random_point_in_shape(&sphere(centre, 3.0), || r, || table.random_vertex(&mut seed));
        assert_eq!(seed, next);
        let d = (p - centre).length();
        assert!((d - distance).abs() <= 1e-4, "{d}");
    }
    let before = seed;
    let boxed = aligned(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
    get_random_point_in_shape(&boxed, || 7, || table.random_vertex(&mut seed));
    assert_eq!(seed, before);
}

// 0x0081D34F–0x0081D5F7. A face draw fixes one axis. Draws 8192 and 16384
// spread the remaining two about the translated centre, in coordinate order.
#[test]
fn box_face_selects_one_extent_and_two_signed_coordinates() {
    for (face, point, normal) in [
        (0, [9., 19.000_03, 30.000_092], -Vec3::X),
        (1, [11., 19.000_03, 30.000_092], Vec3::X),
        (2, [9.500_015, 18., 30.000_092], -Vec3::Y),
        (3, [9.500_015, 22., 30.000_092], Vec3::Y),
        (4, [9.500_015, 20.000_061, 27.], -Vec3::Z),
        (5, [9.500_015, 20.000_061, 33.], Vec3::Z),
    ] {
        for draw in [face, face + 6, face + 12] {
            assert_eq!(
                surface(a_box(IDENTITY), &[draw, 8192, 16384], Vec3::X),
                (Vec3::from_array(point), normal, 3, 0),
                "draw {draw}",
            );
        }
    }
}

// 0x0081D34F–0x0081D5F7: signed offsets are rounded to floats before the face is filled.
#[test]
fn box_surface_signed_draws_cover_endpoints_and_midpoint() {
    for (half, draws, point) in [
        ([1., 2., 3.], [1, 0, 32767], [1., -2., 3.]),
        ([1.; 3], [1, 0, 32767], [1., -1., 1.]),
        ([1.; 3], [1, 12345, 23456], [1., -0.246_497_99, 0.431_684_26]),
        ([1.; 3], [1, 16384, 16384], [1., 3.051_757_8e-5, 3.051_757_8e-5]),
    ] {
        let shape = aligned(Vec3::ZERO, Vec3::from_array(half));
        assert_eq!(
            surface(shape, &draws, Vec3::X),
            (Vec3::from_array(point), Vec3::X, 3, 0)
        );
    }
}

/// A turned box's point is the same as an unturned one's: the turn never moves it.
#[test]
fn a_boxs_surface_point_is_axis_aligned() {
    let turned = [Vec3::Y, -Vec3::X, Vec3::Z];
    for face in 0..6 {
        let draws = [face, 1000, 30000];
        let (p, _, _, _) = surface(a_box(turned), &draws, Vec3::ZERO);
        let (q, _, _, _) = surface(a_box(IDENTITY), &draws, Vec3::ZERO);
        assert_eq!(p, q, "face {face}");
    }
}

/// A capsule draws u, then v, then one direction: x = p0 * u + p1 * (1 - u) + dir * (v * radius). With p0 = p1 the
/// point is x itself, so v's place shows; along a real segment, u sets where x lies.
#[test]
fn a_capsule_draws_u_then_v_then_a_direction() {
    let c = Vec3::new(1.0, 2.0, 3.0);
    let (p, _, taken, asked) = surface(capsule(c, c, 2.0), &[8192, 16384], Vec3::Z);
    assert_eq!((taken, asked), (2, 1));
    assert_eq!(p, Vec3::new(1., 2., 4.000_030_5));
    let shape = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 1.0);
    let (p, n, _, _) = surface(shape, &[8192, 16384], Vec3::X);
    assert!(near(p, Vec3::new(1.0, 0.0, 7.499_923_7)), "{p:?}");
    assert!(near(n, Vec3::X), "{n:?}");
}

/// A segment of no length: the point is x, the normal x less p0 normalised.
#[test]
fn a_capsule_of_no_length_gives_x_and_its_way_from_p0() {
    let c = Vec3::new(1.0, 2.0, 3.0);
    let (p, n, _, _) = surface(capsule(c, c, 2.0), &[0, 16384], Vec3::new(0.0, 0.6, 0.8));
    assert!(near(p, Vec3::new(1.0, 2.600_018_3, 3.800_024_4)), "{p:?}");
    assert!(near(n, Vec3::new(0.0, 0.6, 0.8)), "{n:?}");
}

/// The closest place on the segment is clamped to its ends: a draw past p1 is pushed out from p1 itself, one past
/// p0 from p0; the normal is x less that place, normalised.
#[test]
fn a_capsules_closest_place_is_clamped_to_its_ends() {
    let shape = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 1.0);
    // u = 0: x is p1 plus the direction times h, past the end.
    let (p, n, _, _) = surface(shape, &[0, 16384], Vec3::Z);
    assert!(near(n, Vec3::Z), "{n:?}");
    assert!(near(p, Vec3::new(0.0, 0.0, 11.0)), "{p:?}");
    // u = 1: x is p0 less the direction times h, before the start.
    let (p, n, _, _) = surface(shape, &[32767, 16384], -Vec3::Z);
    assert!(near(n, -Vec3::Z), "{n:?}");
    assert!(near(p, -Vec3::Z), "{p:?}");
    // Past the end and off to the side: the normal leans from p1, not straight out from the axis.
    let (_, n, _, _) = surface(shape, &[0, 32767], Vec3::new(0.6, 0.0, 0.8));
    assert!(near(n, Vec3::new(0.6, 0.0, 0.8)), "{n:?}");
}

/// Nearer the segment than the radius, x is pushed out to the radius; at the radius or farther (a capsule of no
/// radius puts x on its segment, 0 from it) x stays where it is.
#[test]
fn a_capsules_point_is_pushed_out_only_when_inside_the_radius() {
    let shape = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 2.0);
    for v in [8192, 16384, 32000] {
        let (p, n, _, _) = surface(shape, &[16384, v], Vec3::Y);
        assert!(near(p, Vec3::new(0.0, 2.0, 4.999_847_4)), "{p:?}");
        assert!(near(n, Vec3::Y), "{n:?}");
    }
    let thin = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 0.0);
    let (p, n, _, _) = surface(thin, &[16384, 32767], Vec3::Y);
    assert_eq!(p, Vec3::new(0.0, 0.0, 4.999_847_4));
    assert_eq!(n, Vec3::X);
}

/// Every normal is `Vector3::Normalized`'s: one whose squared length is at most 1e-6 is (1, 0, 0), as a sphere of
/// no radius and a box whose turn is too short give.
#[test]
fn a_too_short_normal_is_unit_x() {
    let (p, n, _, _) = surface(sphere(Vec3::new(4.0, 5.0, 6.0), 0.0), &[], Vec3::Y);
    assert_eq!((p, n), (Vec3::new(4.0, 5.0, 6.0), Vec3::X));
    let short = 0.0005;
    let tiny = [Vec3::Y * short, Vec3::Z * short, Vec3::X * short];
    let (_, n, _, _) = surface(a_box(tiny), &[1, 0, 0], Vec3::ZERO);
    assert_eq!(n, Vec3::X);
    let (_, n, _, _) = surface(a_box(tiny), &[0, 0, 0], Vec3::ZERO);
    assert_eq!(n, -Vec3::X);
}

/// The points are in the shape's world space: about a far-off centre or segment, never at the origin.
#[test]
fn the_surface_point_is_in_the_shapes_world_space() {
    let (p, _, _, _) = surface(sphere(Vec3::new(100.0, 200.0, 300.0), 1.0), &[], Vec3::X);
    assert_eq!(p, Vec3::new(101.0, 200.0, 300.0));
    let boxed = aligned(Vec3::new(-50.0, 0.0, 50.0), Vec3::new(1.0, 1.0, 1.0));
    let (p, _, _, _) = surface(boxed, &[5, 0, 0], Vec3::ZERO);
    assert_eq!(p, Vec3::new(-51.0, -1.0, 51.0));
    let segment = capsule(Vec3::new(100.0, 0.0, 0.0), Vec3::new(100.0, 0.0, 10.0), 1.0);
    let (p, _, _, _) = surface(segment, &[16384, 100], -Vec3::Y);
    assert!(near(p, Vec3::new(100.0, -1.0, 4.999_847_4)), "{p:?}");
}

/// With the geodesic sphere's own vertices (0x00A3C9E0), a sphere's surface point is a radius from the centre with
/// the vertex as its normal, and the vertex generator moves once a point for spheres and capsules; a box and
/// another shape leave it where it was.
#[test]
fn the_geodesic_vertex_moves_once_for_spheres_and_capsules_only() {
    let table = paragon_math::geodesic::get_geodesic_sphere();
    let mut seed = 0u32;
    let centre = Vec3::new(5.0, 5.0, 5.0);
    // GeodesicSphere::GetRandomVertex (0x00A3C9E0), starting at seed zero.
    for next in [
        0x0026_9ec3,
        0x1e27_8e7a,
        0xd2f6_5b55,
        0x0985_20c4,
        0xa297_4c77,
        0x2e15_555e,
        0x20ad_96a9,
        0x7e1d_bec8,
    ] {
        let (p, n) =
            get_random_point_and_normal_in_shape(&sphere(centre, 3.0), || 0, || table.random_vertex(&mut seed));
        assert_eq!(seed, next);
        let d = p - centre;
        let r = d.length();
        assert!((r - 3.0).abs() <= 1e-4, "{r}");
        assert!(near(n, d * (1.0 / 3.0)), "{n:?}");
    }
    let segment = capsule(Vec3::ZERO, Vec3::Z, 0.5);
    get_random_point_and_normal_in_shape(&segment, || 100, || table.random_vertex(&mut seed));
    assert_eq!(seed, 0xa8d2_826b);
    let before = seed;
    get_random_point_and_normal_in_shape(&a_box(IDENTITY), || 7, || table.random_vertex(&mut seed));
    get_random_point_and_normal_in_shape(&WorldShape::Other, || 7, || table.random_vertex(&mut seed));
    assert_eq!(seed, before);
}
