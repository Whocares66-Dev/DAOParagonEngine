//! Tests for box and mesh spawn volume sampling (`SpawnVolumeBox::Sample`, `SpawnVolumeMesh::Sample`).

use super::super::blueprint::SpawnVolume;
use super::super::sim::Lcg;
use super::super::test_frames::{Components, assert_close, state_before};
use super::test_support::{TENT, TENT_INDICES, draw_of, flag_sets, rewound};
use super::volume::sample_volume;
use paragon_math::math::Vec3;

fn boxed(within: bool, as_direction: bool, invert: bool) -> SpawnVolume {
    SpawnVolume {
        kind: 3,
        within,
        normals_as_direction: as_direction,
        invert_normals: invert,
        box_min: [-1.0, -2.0, -3.0],
        box_max: [1.0, 4.0, 3.0],
        ..Default::default()
    }
}

/// The point the box's first three draws give: min + (max - min) * u, u = rand / 32767 as a float
/// (0x0053E7CF-0x0053E866).
fn box_point(v: &SpawnVolume, random: &mut Lcg) -> Vec3 {
    Vec3::from_array(std::array::from_fn(|axis| {
        let u = (f64::from(random.raw()) * paragon_math::random::UNIT_SCALE) as f32;
        let (lo, hi) = (f64::from(v.box_min[axis]), f64::from(v.box_max[axis]));
        ((hi - lo) * f64::from(u) + lo) as f32
    }))
}

/// 0x0053E799-0x0053E83A, 0x0053E9B4: five draws, whatever the flags.
#[test]
fn the_box_always_draws_five_times() {
    for seed in [1u32, 321, 0xFEED_BEEF] {
        let mut expected = Lcg(seed);
        (0..5).for_each(|_| {
            expected.raw();
        });
        for (within, as_direction, invert) in flag_sets() {
            let mut random = Lcg(seed);
            sample_volume(&boxed(within, as_direction, invert), &mut random);
            assert_eq!(
                random.0, expected.0,
                "within {within}, as direction {as_direction}, invert {invert}"
            );
        }
    }
}

/// 0x0053E7CF-0x0053E866: each coordinate is min + (max - min) * u of its own draw, x first; 0 is min, 32767 max.
#[test]
fn the_boxs_three_draws_place_the_point_between_its_corners() {
    let v = boxed(true, true, false);
    for seed in [2u32, 4000, 0x0ACE_0FBA] {
        let want = box_point(&v, &mut Lcg(seed));
        let (p, _) = sample_volume(&v, &mut Lcg(seed));
        assert_close!(p, want);
        for axis in 0..3 {
            assert!(
                v.box_min[axis] <= p.to_array()[axis] && p.to_array()[axis] <= v.box_max[axis],
                "{p:?}"
            );
        }
    }
    let (p, _) = sample_volume(&v, &mut rewound(0x0000_1234, 1));
    assert_eq!(p.x, -1.0, "a draw of 0 is the min");
    let (p, _) = sample_volume(&v, &mut rewound(0x7FFF_0000, 1));
    assert_eq!(p.x, 1.0, "a draw of 32767 is the max");
    let (p, _) = sample_volume(&v, &mut rewound(0x7FFF_0000, 2));
    assert_eq!(p.y, 4.0);
    let (p, _) = sample_volume(&v, &mut rewound(0x0000_0000, 3));
    assert_eq!(p.z, -3.0);
}

/// 0x0053E871-0x0053E96B: on the surface the fourth draw % 6 is the face, -x, +x, -y, +y, -z, +z, the point set on
/// it (the other coordinates the draws') and the normal its outward unit (`UnitX` 0x00451960, `UnitY` 0x004EDE20,
/// `UnitZ` 0x0057C4F0).
#[test]
fn on_the_boxs_surface_the_fourth_draw_picks_the_face_in_order() {
    let v = boxed(false, true, false);
    let faces = [
        (0, -1.0, (-Vec3::X)),
        (0, 1.0, Vec3::X),
        (1, -2.0, (-Vec3::Y)),
        (1, 4.0, Vec3::Y),
        (2, -3.0, (-Vec3::Z)),
        (2, 3.0, Vec3::Z),
    ];
    for draw in [0u32, 1, 2, 3, 4, 5, 6, 11, 32767] {
        let (axis, bound, normal) = faces[(draw % 6) as usize];
        let state = (draw << 16) | 0x0000_9876;
        let mut drawn = rewound(state, 4);
        let inside = box_point(&v, &mut Lcg(drawn.0));
        let (p, n) = sample_volume(&v, &mut drawn);
        assert_eq!(n, normal, "draw {draw}");
        for k in 0..3 {
            assert_close!(
                p.to_array()[k],
                if k == axis { bound } else { inside.to_array()[k] },
                "draw {draw}, axis {k}"
            );
        }
    }
}

/// 0x0053E9DB: on the surface the invert is not applied: the face's outward normal either way.
#[test]
fn on_the_boxs_surface_the_invert_is_ignored() {
    for seed in [6u32, 66, 0x6666_6666, 0x1234_0000] {
        let (p, n) = sample_volume(&boxed(false, true, false), &mut Lcg(seed));
        let (q, m) = sample_volume(&boxed(false, true, true), &mut Lcg(seed));
        assert_eq!((p, n), (q, m));
    }
}

/// 0x0053E848: within, the face draw is taken but the point stays where the three draws put it.
#[test]
fn within_the_box_the_face_draw_moves_nothing() {
    let v = boxed(true, true, false);
    for draw in 0u32..6 {
        let mut drawn = rewound((draw << 16) | 0x0000_4321, 4);
        let inside = box_point(&v, &mut Lcg(drawn.0));
        let (p, _) = sample_volume(&v, &mut drawn);
        assert_close!(p, inside, "face draw {draw}");
    }
}

/// 0x0053E9E5-0x0053EAED: within, the fifth draw % 3 is the axis, and the normal its unit toward the nearer face: +
/// when max - p <= p - min (a tie, or an unordered NaN, is +).
#[test]
fn within_the_box_the_fifth_draw_picks_the_axis_toward_the_nearer_face() {
    let v = boxed(true, true, false);
    for draw in [0u32, 1, 2, 3, 4, 5, 32767] {
        for low in [0x0000_0000u32, 0x0000_ABCD, 0x0000_FFFF] {
            let axis = (draw % 3) as usize;
            let (p, n) = sample_volume(&v, &mut rewound((draw << 16) | low, 5));
            let mut want = [0.0f32; 3];
            want[axis] = if v.box_max[axis] - p.to_array()[axis] <= p.to_array()[axis] - v.box_min[axis] {
                1.0
            } else {
                -1.0
            };
            let want = Vec3::from_array(want);
            assert_eq!(n, want, "draw {draw}, point {p:?}");
        }
    }
    let mut v_low = boxed(true, true, false);
    v_low.box_min = [-1.0, 0.0, 0.0];
    v_low.box_max = [1.0, 0.0, 0.0];
    // A flat box on y and z: there p - min = max - p = 0, a tie, so +.
    for (draw, n) in [(1u32, Vec3::Y), (2, Vec3::Z)] {
        let (_, got) = sample_volume(&v_low, &mut rewound(draw << 16, 5));
        assert_eq!(got, n, "a tie is +");
    }
    // An unordered comparison (a NaN corner) is + too.
    let mut v_nan = boxed(true, true, false);
    v_nan.box_min[0] = f32::NAN;
    let (_, got) = sample_volume(&v_nan, &mut rewound(0, 5));
    assert_eq!(got, Vec3::X);
}

/// 0x0053EAF0-0x0053EB18: within, the invert negates the axis normal; the point is the same.
#[test]
fn within_the_box_the_invert_negates_the_axis_normal() {
    for seed in [8u32, 88, 0x8888_0008] {
        let (p, n) = sample_volume(&boxed(true, true, false), &mut Lcg(seed));
        let (q, m) = sample_volume(&boxed(true, true, true), &mut Lcg(seed));
        assert_eq!(p, q);
        assert_eq!(m, -n);
        assert_eq!(n.abs().max_element(), 1.0);
    }
}

/// 0x0053EB24-0x0053EB54: without NormalsAsDirection the normal is unit z, within or not, inverted or not, and the
/// point is as with it.
#[test]
fn without_normals_as_direction_the_boxs_normal_is_unit_z() {
    for seed in [10u32, 1010, 0x0000_0000, 0x5555_AAAA] {
        for (within, _, invert) in flag_sets() {
            let (p, n) = sample_volume(&boxed(within, false, invert), &mut Lcg(seed));
            let (q, _) = sample_volume(&boxed(within, true, invert), &mut Lcg(seed));
            assert_eq!(n, Vec3::Z);
            assert_eq!(p, q);
        }
    }
}

fn mesh(points: &[[f32; 3]], indices: &[u16], within: bool, as_direction: bool, invert: bool) -> SpawnVolume {
    SpawnVolume {
        kind: 0,
        within,
        normals_as_direction: as_direction,
        invert_normals: invert,
        points: points.to_vec(),
        indices: indices.to_vec(),
        ..Default::default()
    }
}

/// Four points, the last far off: within, it is never picked.
const SPREAD: [[f32; 3]; 4] = [
    [0.0, 0.0, 0.0],
    [10.0, 0.0, 0.0],
    [0.0, 10.0, 0.0],
    [100.0, 100.0, 100.0],
];

/// A draw as the mesh scales it: rand / 32767, rounded to a float.
fn mesh_unit(random: &mut Lcg) -> f32 {
    (f64::from(random.raw()) * paragon_math::random::UNIT_SCALE) as f32
}

/// The surface's three weights after the triangle draw: each draw times the float 1 / (w2 + w1 + w3)
/// (0x0053F6E6-0x0053F79F).
fn mesh_weights(random: &mut Lcg) -> (f32, f32, f32) {
    let (a, b, c) = (mesh_unit(random), mesh_unit(random), mesh_unit(random));
    let inverse = (1.0 / (f64::from(b) + f64::from(a) + f64::from(c))) as f32;
    (a * inverse, b * inverse, c * inverse)
}

/// 0x0053F466-0x0053F54F: within, i and j are rand % (count - 1) and t a third draw; the point is t * p[i] + (1 -
/// t) * p[j].
#[test]
fn within_the_mesh_three_draws_blend_two_points_short_of_the_last() {
    let v = mesh(&SPREAD, &[], true, true, false);
    for seed in [1u32, 13, 777, 0xABCD_0123, 0x7FFF_FFFF] {
        let mut expected = Lcg(seed);
        let i = expected.raw() as usize % 3;
        let j = expected.raw() as usize % 3;
        let t = mesh_unit(&mut expected);
        let mut random = Lcg(seed);
        let (p, _) = sample_volume(&v, &mut random);
        assert_eq!(random.0, expected.0, "three draws");
        let want = Vec3::from_array(SPREAD[i]) * t + Vec3::from_array(SPREAD[j]) * (1.0 - t);
        assert!((p - want).length() < 1e-5, "{p:?} against {want:?}");
        assert!(p.max_element() <= 10.0, "the last point is never picked");
    }
}

/// 0x0053F558-0x0053F5AB with 0x00451A30: within, the normal is p[j] - p[i] normalised, (1, 0, 0) for coincident
/// points; inverted, negated.
#[test]
fn within_the_mesh_the_normal_runs_from_the_first_point_to_the_second() {
    let v = mesh(&SPREAD, &[], true, true, false);
    for seed in [2u32, 22, 0x1111_2222, 0x0F00_000F] {
        let mut expected = Lcg(seed);
        let i = expected.raw() as usize % 3;
        let j = expected.raw() as usize % 3;
        let d = Vec3::from_array(SPREAD[j]) - Vec3::from_array(SPREAD[i]);
        let want = if d == Vec3::ZERO { Vec3::X } else { d.normalized() };
        let (_, n) = sample_volume(&v, &mut Lcg(seed));
        assert!((n - want).length() < 1e-6, "{n:?} against {want:?}");
        let (_, m) = sample_volume(&mesh(&SPREAD, &[], true, true, true), &mut Lcg(seed));
        assert_eq!(m, -n);
    }
    // Points 0 and 1 drawn (j is the second draw, 1): the normal is +x.
    let (_, n) = sample_volume(&v, &mut rewound(1 << 16, 2));
    let first = draw_of(state_before(1 << 16)) as usize % 3;
    let want = (Vec3::from_array(SPREAD[1]) - Vec3::from_array(SPREAD[first])).normalized();
    assert!((n - want).length() < 1e-6, "{n:?}");
    // Coincident points have no direction: (1, 0, 0).
    let same = [[1.0, 2.0, 3.0]; 3];
    for seed in [3u32, 33] {
        let (p, n) = sample_volume(&mesh(&same, &[], true, true, false), &mut Lcg(seed));
        assert_eq!(n, Vec3::X);
        assert!((p - Vec3::new(1.0, 2.0, 3.0)).length() < 1e-6);
    }
}

/// 0x0053F5B7-0x0053F5D5, 0x0053F91D-0x0053F969: with no triangle (no index, or fewer than three), the origin and
/// unit z whatever the flags, and no draw; within with no point takes this path too.
#[test]
fn a_mesh_without_a_triangle_gives_the_origin_and_unit_z_with_no_draw() {
    for indices in [&[][..], &[0, 1][..]] {
        for (within, as_direction, invert) in flag_sets() {
            let points: &[[f32; 3]] = if within { &[] } else { &TENT };
            let mut random = Lcg(4321);
            let (p, n) = sample_volume(&mesh(points, indices, within, as_direction, invert), &mut random);
            assert_eq!((p, n), (Vec3::ZERO, Vec3::Z));
            assert_eq!(random.0, 4321, "no draw");
        }
    }
}

/// 0x0053F5DB-0x0053F740: on the surface the first draw is the triangle, rand % T with T the whole triples only,
/// then three weight draws.
#[test]
fn on_the_mesh_the_first_draw_picks_a_whole_triangle() {
    let v = mesh(&TENT, &TENT_INDICES, false, true, false);
    for draw in [0u32, 1, 2, 3, 32767] {
        let tri = (draw % 2) as usize;
        let mut drawn = rewound((draw << 16) | 0x0000_0BAD, 1);
        let mut expected = Lcg(drawn.0);
        expected.raw();
        let (w1, w2, w3) = mesh_weights(&mut expected);
        let corner = |k: usize| Vec3::from_array(TENT[usize::from(TENT_INDICES[tri * 3 + k])]);
        let (p, _) = sample_volume(&v, &mut drawn);
        assert_eq!(drawn.0, expected.0, "four draws");
        let want = corner(0) * w1 + corner(1) * w2 + corner(2) * w3;
        assert!((p - want).length() < 1e-6, "draw {draw:?}: {p:?} against {want:?}");
        if tri == 0 {
            assert_eq!(p.z, 0.0, "the first triangle lies in z = 0");
        } else {
            assert_eq!(p.y, 0.0, "the second in y = 0");
        }
    }
}

/// 0x0053F6E6-0x0053F820: the weights are the draws times the float reciprocal of their sum; the point is the
/// weighed corners, so within the triangle.
#[test]
fn the_meshs_weights_are_the_draws_over_their_sum() {
    let points = [[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [0.0, 8.0, 0.0]];
    let v = mesh(&points, &[0, 1, 2], false, false, false);
    for seed in [5u32, 55, 0x5050_5050, 0xFFFF_0000] {
        let mut expected = Lcg(seed);
        expected.raw();
        let (w1, w2, w3) = mesh_weights(&mut expected);
        assert!((w1 + w2 + w3 - 1.0).abs() < 1e-5);
        let (p, _) = sample_volume(&v, &mut Lcg(seed));
        let want =
            Vec3::from_array(points[0]) * w1 + Vec3::from_array(points[1]) * w2 + Vec3::from_array(points[2]) * w3;
        assert_close!(p, want);
        assert!(p.x >= 0.0 && p.y >= 0.0 && p.x / 4.0 + p.y / 8.0 <= 1.0 + 1e-5, "{p:?}");
    }
}

/// 0x0053F829-0x0053F8F9: on the surface the normal is the weighed vertex normals (the post-load's, 0x00561E30),
/// not normalised; inverted, negated.
#[test]
fn on_the_mesh_the_normal_is_the_weighed_vertex_normals_unnormalised() {
    // The first triangle's corners: 0 and 1 are shared with the +y face, so their normals are (0, 1, 1) / sqrt 2;
    // 2's is +z.
    let shared = Vec3::new(0.0, std::f32::consts::FRAC_1_SQRT_2, std::f32::consts::FRAC_1_SQRT_2);
    let mut shorter = false;
    // The first start's triangle draw is 0; the others' as they come.
    for start in [rewound(0x0000_5A5A, 1).0, 60, 600, 0x6000_0006, 0x0123_4567] {
        let mut expected = Lcg(start);
        let tri = expected.raw() as usize % 2;
        let (w1, w2, w3) = mesh_weights(&mut expected);
        let normals = if tri == 0 {
            [shared, shared, Vec3::Z]
        } else {
            // The second triangle (0, 3, 1): 3's normal is +y.
            [shared, Vec3::Y, shared]
        };
        let want = normals[0] * w1 + normals[1] * w2 + normals[2] * w3;
        let (_, n) = sample_volume(&mesh(&TENT, &TENT_INDICES, false, true, false), &mut Lcg(start));
        assert!((n - want).length() < 1e-5, "{n:?} against {want:?}");
        shorter |= n.length() < 0.99;
        let (_, m) = sample_volume(&mesh(&TENT, &TENT_INDICES, false, true, true), &mut Lcg(start));
        assert_eq!(m, -n);
    }
    assert!(
        shorter,
        "a blend of unlike unit normals is shorter than 1, and is left so"
    );
}

/// 0x0053F552, 0x0053F823 to 0x0053F905: without NormalsAsDirection the normal is unit z, inverted or not, within
/// or on the surface; the point is the same as with it.
#[test]
fn without_normals_as_direction_the_meshs_normal_is_unit_z() {
    for seed in [7u32, 70, 0x7070_0707] {
        for (within, _, invert) in flag_sets() {
            let (p, n) = sample_volume(&mesh(&TENT, &TENT_INDICES, within, false, invert), &mut Lcg(seed));
            let (q, _) = sample_volume(&mesh(&TENT, &TENT_INDICES, within, true, invert), &mut Lcg(seed));
            assert_eq!(n, Vec3::Z);
            assert_eq!(p, q);
        }
    }
}
