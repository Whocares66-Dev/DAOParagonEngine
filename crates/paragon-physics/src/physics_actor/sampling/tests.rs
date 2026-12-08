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

/// The box's signed draw worked out here, apart from the sampler's own: r * 2/32767 - 1 rounded to a float.
fn signed(r: u32) -> f32 {
    (f64::from(r) * paragon_math::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32
}

/// The unit draw worked out here, apart from the sampler's own: r * 1/32767 rounded to a float.
fn unit(r: u32) -> f32 {
    (f64::from(r) * paragon_math::random::UNIT_SCALE) as f32
}

fn near(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() <= 1e-4 && d.y.abs() <= 1e-4 && d.z.abs() <= 1e-4
}

/// A box is its centre plus its half extents times the draws, axis-aligned: the highest draws reach the + corner,
/// the lowest the - corner, with nothing turned.
#[test]
fn a_box_is_its_centre_plus_its_half_extents_axis_aligned() {
    let shape = aligned(Vec3::new(10.0, 20.0, 30.0), Vec3::new(1.0, 2.0, 3.0));
    let (high, _, _) = sample(shape, &[32767; 3], Vec3::ZERO);
    assert!(near(high, Vec3::new(11.0, 22.0, 33.0)), "{high:?}");
    let (low, _, _) = sample(shape, &[0; 3], Vec3::ZERO);
    assert_eq!(low, Vec3::new(9.0, 18.0, 27.0));
}

/// The box draws three times: the third draw is x's, the second y's, the first z's.
#[test]
fn a_boxs_third_draw_is_x_and_its_first_is_z() {
    let (p, taken, _) = sample(
        aligned(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)),
        &[0, 8192, 32767],
        Vec3::ZERO,
    );
    assert_eq!(taken, 3);
    assert_eq!(p, Vec3::new(signed(32767), signed(8192), signed(0)));
    assert_eq!(p.z, -1.0);
    assert!(p.x > 0.99);
}

/// Each signed draw is r * 2/32767 - 1 rounded to a float before the half extent scales it: -1 at 0, +1 at 32767.
#[test]
fn a_boxs_signed_draw_is_r_times_two_over_32767_less_one() {
    let (p, _, _) = sample(
        aligned(Vec3::ZERO, Vec3::new(4.0, 4.0, 4.0)),
        &[1, 16384, 32767],
        Vec3::ZERO,
    );
    assert_eq!(p, Vec3::new(signed(32767) * 4.0, signed(16384) * 4.0, signed(1) * 4.0));
    assert_eq!(signed(0), -1.0);
    assert!((signed(32767) - 1.0).abs() <= 1e-6);
    assert!((signed(16384) - 1.0 / 32767.0).abs() <= 1e-6);
    assert_eq!(signed_draw(0), -1.0);
    assert!((signed_draw(32767) - 1.0).abs() <= 1e-6);
    assert!((signed_draw(16384) - 1.0 / 32767.0).abs() <= 1e-6);
}

/// A box asks for no geodesic direction.
#[test]
fn a_box_draws_no_direction() {
    let (_, _, asked) = sample(aligned(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0)), &[5, 6, 7], Vec3::X);
    assert_eq!(asked, 0);
}

/// A capsule's first draw u weighs p0 and 1 - u weighs p1; its second, times the radius, goes along one direction.
#[test]
fn a_capsule_is_p0_times_u_plus_p1_times_one_less_u_plus_the_direction() {
    let shape = capsule(Vec3::ZERO, Vec3::new(0.0, 10.0, 0.0), 2.0);
    let (at_p1, taken, asked) = sample(shape, &[0, 32767], Vec3::X);
    assert_eq!((taken, asked), (2, 1));
    assert!(near(at_p1, Vec3::new(2.0, 10.0, 0.0)), "{at_p1:?}");
    let (at_p0, _, _) = sample(shape, &[32767, 0], Vec3::X);
    assert!(near(at_p0, Vec3::new(0.0, 0.0, 0.0)), "{at_p0:?}");
    let (p, _, _) = sample(shape, &[8192, 16384], Vec3::X);
    let u = unit(8192);
    let h = unit(16384) * 2.0;
    assert_eq!(p, Vec3::new(h, 10.0 * (1.0 - u), 0.0));
}

/// A sphere draws one unit and one direction: centre plus the direction times the unit times the radius.
#[test]
fn a_sphere_is_its_centre_plus_the_direction_times_a_draw_times_the_radius() {
    let (p, taken, asked) = sample(sphere(Vec3::new(1.0, 2.0, 3.0), 4.0), &[16384], Vec3::Z);
    assert_eq!((taken, asked), (1, 1));
    assert_eq!(p, Vec3::new(1.0, 2.0, 3.0 + unit(16384) * 4.0));
}

/// The unit draw is r times 1/32767: 0 at the centre, the whole radius at 32767.
#[test]
fn a_unit_draw_runs_from_zero_to_one_inclusive() {
    let shape = sphere(Vec3::ZERO, 1.0);
    let (zero, _, _) = sample(shape, &[0], Vec3::X);
    assert_eq!(zero, Vec3::ZERO);
    let (one, _, _) = sample(shape, &[32767], Vec3::X);
    assert!((one.x - 1.0).abs() <= 1e-6);
    assert_eq!(unit_draw(1), (1.0f64 * paragon_math::random::UNIT_SCALE) as f32);
    assert!((unit_draw(1) - 1.0 / 32767.0).abs() <= 1e-9);
}

/// Any other shape, and no shape, is the origin, with no draw and no direction.
#[test]
fn another_shape_is_the_origin_and_draws_nothing() {
    let (p, taken, asked) = sample(WorldShape::Other, &[], Vec3::new(1.0, 1.0, 1.0));
    assert_eq!((p, taken, asked), (Vec3::ZERO, 0, 0));
}

/// The point is in the shape's world space: about a far-off centre, never at the origin.
#[test]
fn the_point_is_in_the_shapes_world_space() {
    let shape = sphere(Vec3::new(100.0, 200.0, 300.0), 1.0);
    for r in [0, 100, 20000, 32767] {
        let (p, _, _) = sample(shape, &[r], Vec3::Y);
        assert!(near(p, Vec3::new(100.0, p.y, 300.0)) && (199.0..=201.0).contains(&p.y));
    }
    let (p, _, _) = sample(
        aligned(Vec3::new(-50.0, 0.0, 50.0), Vec3::new(1.0, 1.0, 1.0)),
        &[0, 0, 0],
        Vec3::ZERO,
    );
    assert_eq!(p, Vec3::new(-51.0, -1.0, 49.0));
}

/// With the geodesic sphere's own vertices as the direction (0x00A3C9E0), a sphere's point lies at the unit draw
/// times the radius from the centre, and its generator moves once a point; a box leaves it where it was.
#[test]
fn the_geodesic_vertex_sets_the_spheres_distance_and_moves_once_a_point() {
    let table = paragon_math::geodesic::get_geodesic_sphere();
    let mut seed = 0u32;
    let centre = Vec3::new(5.0, 5.0, 5.0);
    for r in [1000, 16384, 32767] {
        let before = seed;
        let p = get_random_point_in_shape(&sphere(centre, 3.0), || r, || table.random_vertex(&mut seed));
        assert_ne!(seed, before);
        let d = (p - centre).length();
        assert!((d - unit(r) * 3.0).abs() <= 1e-4, "{d}");
    }
    let before = seed;
    let boxed = aligned(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
    get_random_point_in_shape(&boxed, || 7, || table.random_vertex(&mut seed));
    assert_eq!(seed, before);
}

/// half * signed(r) + centre, worked wide and rounded once, as the x87 does.
fn spread(half: f32, r: u32, centre: f32) -> f32 {
    (f64::from(half) * f64::from(signed(r)) + f64::from(centre)) as f32
}

/// The first draw modulo 6 is the face (-x, +x, -y, +y, -z, +z); the box takes exactly three draws, the second and
/// the third signed as r * 2/32767 - 1.
#[test]
fn a_boxs_first_draw_modulo_six_picks_the_face_and_the_others_are_signed() {
    let faces = [-Vec3::X, Vec3::X, -Vec3::Y, Vec3::Y, -Vec3::Z, Vec3::Z];
    let shape = aligned(Vec3::ZERO, Vec3::new(1.0, 2.0, 3.0));
    for r in 0..18u32 {
        let (_, n, taken, _) = surface(shape, &[r, 0, 0], Vec3::ZERO);
        assert_eq!(taken, 3);
        assert_eq!(n, faces[(r % 6) as usize], "draw {r}");
    }
    let (p, _, _, _) = surface(shape, &[1, 0, 32767], Vec3::ZERO);
    assert_eq!(p, Vec3::new(1.0, spread(2.0, 0, 0.0), spread(3.0, 32767, 0.0)));
    assert_eq!(p.y, -2.0);
    assert!((p.z - 3.0).abs() <= 1e-5);
    assert_eq!(
        signed_draw(16384),
        (16384.0 * paragon_math::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32
    );
}

/// Faces 0 to 5, a row each: the face's axis at the centre less (even) or plus (odd) its half extent, the other two
/// spread in order by the second and the third draw. The rows' sentences:
/// - Faces 0 and 1: x at the centre less and plus half.x; y by the second draw, z by the third.
/// - Faces 2 and 3: y at the centre less and plus half.y; x by the second draw, z by the third.
/// - Faces 4 and 5: z at the centre less and plus half.z; x by the second draw, y by the third.
#[test]
fn a_boxs_faces_put_their_axis_at_the_half_extent_and_spread_the_others() {
    let (x, y, z) = (
        spread(1.0, 8192, 10.0),
        spread(2.0, 8192, 20.0),
        spread(3.0, 16384, 30.0),
    );
    let y3 = spread(2.0, 16384, 20.0);
    let rows = [
        (0, Vec3::new(9.0, y, z)),
        (1, Vec3::new(11.0, y, z)),
        (2, Vec3::new(x, 18.0, z)),
        (3, Vec3::new(x, 22.0, z)),
        (4, Vec3::new(x, y3, 27.0)),
        (5, Vec3::new(x, y3, 33.0)),
    ];
    for (face, want) in rows {
        let (p, _, _, _) = surface(a_box(IDENTITY), &[face, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, want, "face {face}");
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

/// The normal is the box's turned axis for the face, normalised, negated on the even faces.
#[test]
fn a_boxs_normal_is_its_turned_axis_normalised_and_negated_on_even_faces() {
    // A quarter turn about z, scaled by 2: local x is world +y, local y world -x.
    let turned = [Vec3::Y * 2.0, -Vec3::X * 2.0, Vec3::Z * 2.0];
    let expected = [-Vec3::Y, Vec3::Y, Vec3::X, -Vec3::X, -Vec3::Z, Vec3::Z];
    for face in 0..6u32 {
        let (_, n, _, _) = surface(a_box(turned), &[face, 0, 0], Vec3::ZERO);
        assert_eq!(n, expected[face as usize], "face {face}");
    }
}

/// The second and the third draw are each r * 2/32767 - 1 rounded to a float: 0 is -1, the highest draw 1 to a
/// float's rounding, and a draw between them is the float of that sum, on a unit box about the origin the
/// coordinate itself.
#[test]
fn a_boxs_second_and_third_draws_are_signed_to_a_float() {
    let shape = aligned(Vec3::ZERO, Vec3::new(1.0, 1.0, 1.0));
    let (p, _, _, _) = surface(shape, &[1, 0, 32767], Vec3::ZERO);
    assert_eq!(p.y, -1.0);
    assert!((p.z - 1.0).abs() <= 1e-6, "{p:?}");
    let (p, _, _, _) = surface(shape, &[1, 12345, 23456], Vec3::ZERO);
    let second = (12345.0 * paragon_math::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32;
    let third = (23456.0 * paragon_math::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32;
    assert_eq!(p, Vec3::new(1.0, second, third));
    // Not the unit draw's scale: half the way up is about 0, not about a half less 1.
    let (p, _, _, _) = surface(shape, &[1, 16384, 16384], Vec3::ZERO);
    assert!(p.y.abs() <= 1e-4 && p.z.abs() <= 1e-4, "{p:?}");
}

/// A box asks for no geodesic direction.
#[test]
fn a_boxs_surface_draws_no_direction() {
    let (_, _, _, asked) = surface(a_box(IDENTITY), &[3, 4, 5], Vec3::X);
    assert_eq!(asked, 0);
}

/// A capsule draws u, then v, then one direction: x = p0 * u + p1 * (1 - u) + dir * (v * radius). With p0 = p1 the
/// point is x itself, so v's place shows; along a real segment, u sets where x lies.
#[test]
fn a_capsule_draws_u_then_v_then_a_direction() {
    let c = Vec3::new(1.0, 2.0, 3.0);
    let (p, _, taken, asked) = surface(capsule(c, c, 2.0), &[8192, 16384], Vec3::Z);
    assert_eq!((taken, asked), (2, 1));
    let (u, h) = (unit(8192), unit(16384) * 2.0);
    let x = (c * u + c * (1.0 - u)) + Vec3::Z * h;
    assert_eq!(p, x);
    let shape = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 1.0);
    let (p, n, _, _) = surface(shape, &[8192, 16384], Vec3::X);
    assert!(near(p, Vec3::new(1.0, 0.0, 10.0 * (1.0 - unit(8192)))), "{p:?}");
    assert!(near(n, Vec3::X), "{n:?}");
}

/// A segment of no length: the point is x, the normal x less p0 normalised.
#[test]
fn a_capsule_of_no_length_gives_x_and_its_way_from_p0() {
    let c = Vec3::new(1.0, 2.0, 3.0);
    let (p, n, _, _) = surface(capsule(c, c, 2.0), &[0, 16384], Vec3::new(0.0, 0.6, 0.8));
    let h = unit(16384) * 2.0;
    assert!(near(p, Vec3::new(1.0, 2.0 + 0.6 * h, 3.0 + 0.8 * h)), "{p:?}");
    assert!(near(n, Vec3::new(0.0, 0.6, 0.8)), "{n:?}");
}

/// The closest place on the segment is clamped to its ends: a draw past p1 is pushed out from p1 itself, one past
/// p0 from p0; the normal is x less that place, normalised.
#[test]
fn a_capsules_closest_place_is_clamped_to_its_ends() {
    let shape = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 1.0);
    // u = 0: x is p1 plus the direction times h, past the end.
    let (p, n, _, _) = surface(shape, &[0, 16384], Vec3::Z);
    let end = (10.0 * SEGMENT_PLACE_MAX) as f32;
    assert!(near(n, Vec3::Z), "{n:?}");
    assert!(near(p, Vec3::new(0.0, 0.0, end + 1.0)), "{p:?}");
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
        assert!(near(p, Vec3::new(0.0, 2.0, 10.0 * (1.0 - unit(16384)))), "{p:?}");
        assert!(near(n, Vec3::Y), "{n:?}");
    }
    let thin = capsule(Vec3::ZERO, Vec3::new(0.0, 0.0, 10.0), 0.0);
    let (p, n, _, _) = surface(thin, &[16384, 32767], Vec3::Y);
    assert_eq!(p, Vec3::new(0.0, 0.0, 10.0 * (1.0 - unit(16384))));
    assert_eq!(n, Vec3::X);
}

/// A sphere: one direction, no draw; the point is centre + dir * radius, the normal that point less the centre,
/// normalised: a negative radius turns it inward.
#[test]
fn a_spheres_surface_point_is_its_centre_plus_the_direction_times_the_radius() {
    let centre = Vec3::new(1.0, 2.0, 3.0);
    let (p, n, taken, asked) = surface(sphere(centre, 2.0), &[], Vec3::Z);
    assert_eq!((taken, asked), (0, 1));
    assert_eq!(p, Vec3::new(1.0, 2.0, 5.0));
    assert_eq!(n, Vec3::Z);
    let (p, n, _, _) = surface(sphere(centre, -2.0), &[], Vec3::Z);
    assert_eq!(p, Vec3::new(1.0, 2.0, 1.0));
    assert_eq!(n, -Vec3::Z);
}

/// Any other shape is the origin with the normal unit z, and draws nothing.
#[test]
fn another_shapes_surface_is_the_origin_facing_unit_z() {
    let (p, n, taken, asked) = surface(WorldShape::Other, &[], Vec3::new(1.0, 1.0, 1.0));
    assert_eq!((p, n, taken, asked), (Vec3::ZERO, Vec3::Z, 0, 0));
}

/// Every normal is `Vector3::Normalized`'s: one whose squared length is at most 1e-6 is (1, 0, 0), as a sphere of
/// no radius and a box whose turn is too short give.
#[test]
fn a_too_short_normal_is_unit_x() {
    let (p, n, _, _) = surface(sphere(Vec3::new(4.0, 5.0, 6.0), 0.0), &[], Vec3::Y);
    assert_eq!((p, n), (Vec3::new(4.0, 5.0, 6.0), Vec3::X));
    let short = paragon_math::math::NO_DIRECTION_SQUARED.sqrt() * 0.5;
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
    assert!(near(p, Vec3::new(100.0, -1.0, 10.0 * (1.0 - unit(16384)))), "{p:?}");
}

/// With the geodesic sphere's own vertices (0x00A3C9E0), a sphere's surface point is a radius from the centre with
/// the vertex as its normal, and the vertex generator moves once a point for spheres and capsules; a box and
/// another shape leave it where it was.
#[test]
fn the_geodesic_vertex_moves_once_for_spheres_and_capsules_only() {
    let table = paragon_math::geodesic::get_geodesic_sphere();
    let mut seed = 0u32;
    let step = |s: u32| s.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3);
    let centre = Vec3::new(5.0, 5.0, 5.0);
    for _ in 0..8 {
        let before = seed;
        let (p, n) =
            get_random_point_and_normal_in_shape(&sphere(centre, 3.0), || 0, || table.random_vertex(&mut seed));
        assert_eq!(seed, step(before));
        let d = p - centre;
        let r = d.length();
        assert!((r - 3.0).abs() <= 1e-4, "{r}");
        assert!(near(n, d * (1.0 / 3.0)), "{n:?}");
    }
    let segment = capsule(Vec3::ZERO, Vec3::Z, 0.5);
    let before = seed;
    get_random_point_and_normal_in_shape(&segment, || 100, || table.random_vertex(&mut seed));
    assert_eq!(seed, step(before));
    let before = seed;
    get_random_point_and_normal_in_shape(&a_box(IDENTITY), || 7, || table.random_vertex(&mut seed));
    get_random_point_and_normal_in_shape(&WorldShape::Other, || 7, || table.random_vertex(&mut seed));
    assert_eq!(seed, before);
}
