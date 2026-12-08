//! Tests for age-map evaluation and post-load preparation (`EvaluateAgeMap`, `PrepareAgeMap`).

use super::super::blueprint::AgeKey;
use super::test_support::{age_key, holding, sized};
use super::{evaluate_age_map, prepare_age_map, sprite_quads};
use paragon_math::math::Vec3;

/// `EvaluateAgeMap` 0x005607C0 on a three-key map: linear between the keys, and flat past the last.
#[test]
fn the_age_map_is_linear_and_flat_past_its_ends() {
    let key = |t: f32, s: f32, a: f32| AgeKey {
        life_elapsed: t,
        scale_x: s,
        scale_y: s,
        colour: [1.0, 1.0, 1.0, a],
    };
    // The wisp's glow: transparent at birth, opaque at a tenth, gone at its death.
    let keys = [key(0.0, 0.6, 0.0), key(0.1, 0.56, 1.0), key(1.0, 0.2, 0.0)];
    assert_eq!(evaluate_age_map(&keys, 0.0).0[3], 0.0);
    assert!((evaluate_age_map(&keys, 0.05).0[3] - 0.5).abs() < 1e-5);
    assert!((evaluate_age_map(&keys, 0.55).1 - 0.38).abs() < 1e-5);
    assert_eq!(evaluate_age_map(&keys, 2.0).1, 0.2);
}

/// `EvaluateAgeMap` 0x005607C0: the first key past `t` is the upper one (0x0056081A, `t < key.time`) and the factor
/// is `(t - lower.time)` over the gap (0x0056088E), so keys at one time are passed over and the value at a key's
/// own time is that key's.
#[test]
fn evaluate_age_map_takes_the_first_key_past_t() {
    let key = |t: f32, s: f32| age_key(t, s, s, [1.0; 4]);
    let keys = [key(0.2, 1.0), key(0.5, 2.0), key(0.5, 4.0), key(1.0, 6.0)];
    // Before the first key: key 0 (0x0056082D).
    assert_eq!(evaluate_age_map(&keys, 0.1).1, 1.0);
    // At a duplicated time: the segment after both, from the second at 0.5 (s = 0).
    assert_eq!(evaluate_age_map(&keys, 0.5).1, 4.0);
    assert_eq!(evaluate_age_map(&keys, 0.75).1, 5.0);
    // Past the last: the last key (0x00560837).
    assert_eq!(evaluate_age_map(&keys, 1.0).1, 6.0);
}

/// `PrepareAgeMap` 0x00560620 halves every key's ScaleX and ScaleY (0.5 at 0x00AE70F8): key 0's
/// (0x00560673-0x005606B3) and each later key's to the map's end (the loop at 0x0056075C-0x0056079B), each scale by
/// itself.
#[test]
fn prepare_age_map_halves_every_keys_scales() {
    let key = |x: f32, y: f32| age_key(0.0, x, y, [0.0; 4]);
    let mut keys = [key(2.0, 6.0), key(3.0, -1.0), key(0.5, 8.0), key(0.0, 5.0)];
    prepare_age_map(&mut keys);
    let scales: Vec<_> = keys.iter().map(|k| (k.scale_x, k.scale_y)).collect();
    assert_eq!(scales, [(1.0, 3.0), (1.5, -0.5), (0.25, 4.0), (0.0, 2.5)]);
    let mut one = [key(7.0, 9.0)];
    prepare_age_map(&mut one);
    assert_eq!((one[0].scale_x, one[0].scale_y), (3.5, 4.5), "a map of key 0 alone");
}

/// `PrepareAgeMap` writes a key's +0x4, +0x18 and +0x1C only (0x0056064C, 0x00560739; 0x0056067C, 0x00560765;
/// 0x005606B3, 0x0056079B): its time and its colour stay as the file gave them, in key 0 and the rest.
#[test]
fn prepare_age_map_leaves_each_keys_time_and_colour() {
    let key = |t: f32, c: [f32; 4]| age_key(t, 2.0, 2.0, c);
    let mut keys = [
        key(0.5, [0.1, 0.2, 0.3, 0.4]),
        key(0.75, [2.0, 4.0, 6.0, 8.0]),
        key(1.0, [1.0; 4]),
    ];
    prepare_age_map(&mut keys);
    assert_eq!(keys.map(|k| k.life_elapsed), [0.5, 0.75, 1.0]);
    assert_eq!(
        keys.map(|k| k.colour),
        [[0.1, 0.2, 0.3, 0.4], [2.0, 4.0, 6.0, 8.0], [1.0; 4]]
    );
}

/// An empty map makes no key (the size test at 0x005606BD): its writes land on the all-zero default key
/// (0x00560645, s_default 0x00C31BC4), a 0 gap and halved zeros, so it still reads as the zero key.
#[test]
fn prepare_age_map_leaves_an_empty_map_the_zero_key() {
    let mut keys: Vec<AgeKey> = Vec::new();
    prepare_age_map(&mut keys);
    assert!(keys.is_empty());
    assert_eq!(evaluate_age_map(&keys, 0.5), ([0.0; 4], 0.0, 0.0));
}

/// The gap `PrepareAgeMap` stores in each later key (1 / (time - previous time), 0x00560730-0x00560739) is what
/// EvaluateAgeMap scales `t - lower.time` by: between keys of unequal gaps the prepared map is linear in each.
#[test]
fn a_prepared_age_map_is_linear_across_each_keys_own_gap() {
    let key = |t: f32, s: f32| age_key(t, s, s, [s; 4]);
    let mut keys = [key(0.0, 0.0), key(0.25, 2.0), key(1.0, 8.0)];
    prepare_age_map(&mut keys);
    assert_eq!(evaluate_age_map(&keys, 0.125).1, 0.5);
    assert_eq!(evaluate_age_map(&keys, 0.625).1, 2.5);
    assert_eq!(evaluate_age_map(&keys, 0.625).0, [5.0; 4], "the colour is not halved");
}

/// The blueprint's post-load (0x00561E30) prepares its age map once, so a fill reads half the file's scales: a key
/// of ScaleX 2 and ScaleY 4 makes corners 1 and 2 from the particle.
#[test]
fn a_prepared_age_maps_fill_reads_half_the_files_scales() {
    let mut emitter = sized(2.0, 4.0);
    prepare_age_map(&mut emitter.age_map);
    let mut sim = holding(&emitter, &[Vec3::ZERO]);
    sim.live.scale_x = 1.0;
    sim.live.scale_y = 1.0;
    let q = sprite_quads(&sim, &emitter, 1.0, 1.0, false)[0];
    assert_eq!(q.corners[2].at, Vec3::new(1.0, 2.0, 0.0));
}

/// `EvaluateAgeMap` 0x005607C0: a `t` before the first key (the upper index 0, 0x0056082D) reads key 0 flat
/// (0x0056093A), however far before it.
#[test]
fn evaluate_age_map_reads_key_0_flat_before_the_first_key() {
    let key = |t: f32, s: f32| age_key(t, s, -s, [s; 4]);
    let keys = [key(0.3, 2.0), key(0.6, 5.0)];
    for t in [0.29, 0.0, -4.0, f32::NEG_INFINITY] {
        assert_eq!(evaluate_age_map(&keys, t), ([2.0; 4], 2.0, -2.0), "t {t}");
    }
}

/// `EvaluateAgeMap` 0x005607C0: with no key past `t` (0x00560837) the last key is read flat (0x00560937), at its
/// own time and past it; a NaN `t` is unordered with every key's time, passes them all and reads the last too.
#[test]
fn evaluate_age_map_reads_the_last_key_at_or_past_it_and_for_a_nan() {
    let key = |t: f32, s: f32| age_key(t, s, s + 1.0, [s, 0.0, 0.0, s]);
    let keys = [key(0.0, 1.0), key(0.5, 3.0), key(0.8, 7.0)];
    for t in [0.8, 0.9, 50.0, f32::NAN] {
        assert_eq!(evaluate_age_map(&keys, t), ([7.0, 0.0, 0.0, 7.0], 7.0, 8.0), "t {t}");
    }
    assert_eq!(
        evaluate_age_map(&[key(0.5, 4.0)], 0.7),
        ([4.0, 0.0, 0.0, 4.0], 4.0, 5.0)
    );
}

/// `EvaluateAgeMap` 0x005607C0 (0x00560880-0x0056092C): between two keys each of the six channels is
/// lower * (1 - s) + upper * s, s = (t - lower.time) / (upper.time - lower.time), each channel its own.
#[test]
fn evaluate_age_map_blends_every_channel_by_the_share_of_the_gap() {
    let lower = age_key(0.5, 4.0, 0.0, [0.0, 1.0, 0.5, 2.0]);
    let upper = age_key(1.0, 0.0, 8.0, [1.0, 0.0, 0.5, 6.0]);
    // s = (0.625 - 0.5) / 0.5 = 0.25.
    assert_eq!(
        evaluate_age_map(&[lower, upper], 0.625),
        ([0.25, 0.75, 0.5, 3.0], 3.0, 2.0)
    );
    assert_eq!(
        evaluate_age_map(&[lower, upper], 0.5),
        (lower.colour, 4.0, 0.0),
        "at the lower key, s = 0"
    );
}

/// An emitter with no age keys reads the game's all-zero default key (EvaluateAgeMap 0x005607C0): clear, no size.
#[test]
fn an_empty_age_map_is_the_zero_key() {
    assert_eq!(evaluate_age_map(&[], 0.5), ([0.0; 4], 0.0, 0.0));
}
