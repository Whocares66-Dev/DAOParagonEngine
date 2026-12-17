//! Tests for box and mesh spawn volume sampling (`SpawnVolumeBox::Sample`, `SpawnVolumeMesh::Sample`).

use super::super::blueprint::SpawnVolume;
use super::super::sim::Lcg;
use super::super::test_frames::{Components, assert_close};
use super::test_support::{TENT, TENT_INDICES, flag_sets, rewound};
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

/// 0x0053E799-0x0053E83A, 0x0053E9B4: five draws, whatever the flags.
#[test]
fn the_box_always_draws_five_times() {
    for (seed, end) in [
        (0x0000_0001, 0xCAE1_DF84),
        (0x0000_0141, 0x2819_AFC4),
        (0xFEED_BEEF, 0xA263_3B9A),
    ] {
        for (within, as_direction, invert) in flag_sets() {
            let mut random = Lcg(seed);
            sample_volume(&boxed(within, as_direction, invert), &mut random);
            assert_eq!(
                random.0, end,
                "within {within}, as direction {as_direction}, invert {invert}"
            );
        }
    }
}

/// 0x0053E7CF-0x0053E866: each coordinate is min + (max - min) * u of its own draw, x first; 0 is min, 32767 max.
#[test]
fn the_boxs_three_draws_place_the_point_between_its_corners() {
    let v = boxed(true, true, false);
    for (seed, want) in [
        (0x0000_0002, Vec3::new(-0.99725336, 3.3497725, 1.4309213)),
        (0x0000_0FA0, Vec3::new(-0.20041507, -0.21851254, -1.0011597)),
        (0x0ACE_0FBA, Vec3::new(0.17331457, 3.7601247, -2.7542648)),
    ] {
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
        let (inside, _) = sample_volume(&boxed(true, true, false), &mut Lcg(drawn.0));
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
    for (draw, inside) in [
        (0, Vec3::new(-0.2584002, 3.642201, 2.599353)),
        (1, Vec3::new(0.14670253, -0.56624043, -1.0883206)),
        (2, Vec3::new(0.55180514, 1.2255012, 1.2241888)),
        (3, Vec3::new(0.95690787, 3.017243, -2.4634845)),
        (4, Vec3::new(-0.63805044, -1.1911985, -0.15097511)),
        (5, Vec3::new(-0.23294777, 0.60054326, 2.1615343)),
    ] {
        let (p, _) = sample_volume(&v, &mut rewound((draw << 16) | 0x4321, 4));
        assert_close!(p, inside, "face draw {draw}");
    }
}

/// 0x0053E9E5-0x0053EAED: within, the fifth draw % 3 is the axis, and the normal its unit toward the nearer face: +
/// when max - p <= p - min (a tie, or an unordered NaN, is +).
#[test]
fn within_the_box_the_fifth_draw_picks_the_axis_toward_the_nearer_face() {
    let v = boxed(true, true, false);
    for (draw, normals) in [
        (0, [-Vec3::X, Vec3::X, -Vec3::X]),
        (1, [-Vec3::Y, -Vec3::Y, Vec3::Y]),
        (2, [Vec3::Z, Vec3::Z, -Vec3::Z]),
        (3, [-Vec3::X, Vec3::X, -Vec3::X]),
        (4, [Vec3::Y, Vec3::Y, -Vec3::Y]),
        (5, [Vec3::Z, Vec3::Z, -Vec3::Z]),
        (32767, [Vec3::Y, Vec3::Y, -Vec3::Y]),
    ] {
        for (low, want) in [0, 0xabcd, 0xffff].into_iter().zip(normals) {
            let (_, n) = sample_volume(&v, &mut rewound((draw << 16) | low, 5));
            assert_eq!(n, want, "draw {draw}, low {low}");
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

/// 0x0053F466 and 0x0053F558 choose two of the first three points and
/// interpolate on their segment. The normal points from the first to the second.
#[test]
fn mesh_interior_uses_three_draws_and_excludes_the_last_vertex() {
    let v = mesh(&SPREAD, &[], true, true, false);
    let inverted = mesh(&SPREAD, &[], true, true, true);
    for (seed, point, normal, end) in [
        (0x0000_0001, Vec3::new(0.0, 10.0, 0.0), Vec3::X, 0x18BE_873A),
        (
            0x0000_000D,
            Vec3::new(0.0, 2.6462603, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            0x5E20_95F6,
        ),
        (0x0000_0309, Vec3::new(10.0, 0.0, 0.0), Vec3::X, 0x9F83_9562),
        (
            0xABCD_0123,
            Vec3::new(4.7749257, 5.2250743, 0.0),
            Vec3::new(0.70710677, -0.70710677, 0.0),
            0x42E1_40A4,
        ),
        (
            0x7FFF_FFFF,
            Vec3::new(0.0, 1.0296946, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            0x0D2E_2F70,
        ),
        (
            0x0000_0002,
            Vec3::new(0.0, 2.6151311, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            0x5E86_B31F,
        ),
        (
            0x0000_0016,
            Vec3::new(0.0, 6.4192634, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            0xD22A_2103,
        ),
        (0x1111_2222, Vec3::new(0.0, 10.0, 0.0), Vec3::X, 0xCC95_99BF),
        (
            0x0F00_000F,
            Vec3::new(0.0, 6.616413, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            0x54B0_EDC0,
        ),
        (
            0xA9C1_2AD6,
            Vec3::new(4.6766562, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            0x4423_9EC3,
        ),
    ] {
        let mut rng = Lcg(seed);
        let (p, n) = sample_volume(&v, &mut rng);
        assert_eq!(rng.0, end);
        assert!((p - point).length() < 1e-5, "{seed:x} {p:?}");
        assert!(p.max_element() <= 10.0);
        assert!((n - normal).length() < 1e-6, "{seed:x} {n:?}");
        assert_eq!(sample_volume(&inverted, &mut Lcg(seed)), (p, -n));
    }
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
    for (draw, want, end) in [
        (0, Vec3::new(0.5920421, 0.14504574, 0.0), 0x951E_DC16),
        (1, Vec3::new(0.27841347, 0.0, 0.26650274), 0xC103_DC16),
        (2, Vec3::new(0.19783105, 0.56303895, 0.0), 0xECE8_DC16),
        (3, Vec3::new(0.16173324, 0.0, 0.09325963), 0x18CD_DC16),
        (32767, Vec3::new(0.33545455, 0.0, 0.3511955), 0xE939_DC16),
    ] {
        let mut drawn = rewound((draw << 16) | 0x0bad, 1);
        let (p, _) = sample_volume(&v, &mut drawn);
        assert_eq!(drawn.0, end);
        assert!((p - want).length() < 1e-6, "draw {draw}: {p:?}");
        let tri = draw % 2;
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
    for (seed, want) in [
        (0x0000_0005, Vec3::new(0.7495757, 2.9908407, 0.0)),
        (0x0000_0037, Vec3::new(1.8430963, 2.7030656, 0.0)),
        (0x5050_5050, Vec3::new(1.8356371, 0.856522, 0.0)),
        (0xFFFF_0000, Vec3::new(1.039092, 3.042988, 0.0)),
    ] {
        let (p, _) = sample_volume(&v, &mut Lcg(seed));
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
    let mut shorter = false;
    for (start, want) in [
        (0xE9C8_3023, Vec3::new(0.0, 0.38101658, 0.84217775)),
        (0x0000_003C, Vec3::new(0.0, 0.6391316, 0.735263)),
        (0x0000_0258, Vec3::new(0.0, 0.8554617, 0.34894627)),
        (0x6000_0006, Vec3::new(0.0, 0.6191623, 0.74353456)),
        (0x0123_4567, Vec3::new(0.0, 0.77863526, 0.5344217)),
    ] {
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
