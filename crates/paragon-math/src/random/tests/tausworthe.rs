//! Combined Tausworthe (`RandomGenerator::Next`, `Seed`, construction, and `Random(n)`) tests.

use super::super::Randoms;

/// RANDOM (0x0064EAB0) skips the draw for zero. It uses an unsigned divisor
/// even when the range is negative, then negates the remainder.
#[test]
fn random_covers_its_range_and_skips_a_zero_bound() {
    let mut r = Randoms::default();
    assert_eq!(r.below(0), 0);
    // The first word is 0xD33115B8, smaller than 0xFFFFFFFA (-6).
    assert_eq!(r.below(-6), 0x2CCE_EA48);
    let mut seen = [false; 6];
    for _ in 0..2000 {
        let n = r.below(6);
        assert!((0..6).contains(&n));
        seen[n as usize] = true;
    }
    assert!(seen.iter().all(|&s| s));
}

/// RandomGenerator::Next (0x004E7050), starting with the four fixed words
/// and shifts at 0x004E7510. The first XOR uses the four updated words.
#[test]
fn next_word_advances_the_launch_sequence() {
    let mut r = Randoms::default();
    for word in [0xD331_15B8, 0x7B19_D0BD, 0x8036_B0CA, 0x2A03_1E3D] {
        assert_eq!(r.next_word(), word);
    }
}

/// Seed (0x004E70F0) rejects each word independently at or below its
/// unsigned minimum, then discards a draw. These are the next two outputs
/// of 0x004E7050, including mixed acceptance and distinct seed order.
#[test]
fn seed_checks_each_minimum_and_discards_one_draw() {
    let unchanged = [0x7B19_D0BD, 0x8036_B0CA];
    for (seeds, expected) in [
        ([0; 4], unchanged),
        ([1; 4], unchanged),
        ([2047, 131_071, 2_097_151, 1023], unchanged),
        ([2048, 131_072, 2_097_152, 1024], unchanged),
        ([2049, 131_073, 2_097_153, 1025], [0x0414_D082, 0x4520_4A20]),
        ([4096; 4], [0x2939_8EE8, 0x335F_5206]),
        ([0, 0x7777_7777, 0, 0x5555_5555], [0x2523_4DCA, 0x316A_491E]),
        (
            [0xDEAD_BEEF, 0x8000_0000, u32::MAX, 0x1234_5678],
            [0x0D2A_21E0, 0x3BA9_D3DB],
        ),
        (
            [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444],
            [0x8FFE_C156, 0x2955_5F9A],
        ),
        (
            [0x0BAD_F00D, 0xCAFE_BABE, 0x0F0F_0F0F, 0xFEDC_BA98],
            [0xD800_B6F4, 0x3C91_27E8],
        ),
    ] {
        let mut r = Randoms::default();
        r.seed(seeds);
        assert_eq!([r.next_word(), r.next_word()], expected, "{seeds:x?}");
    }
}

/// The seeds are fresh entropy at each construction (0x004E75DB, 0x004E75E9): two launches' streams differ, and
/// neither is the stream of the fixed words, seeded or not.
#[test]
fn construction_seeds_from_fresh_entropy_each_launch() {
    let draws = |mut r: Randoms| -> Vec<u32> { (0..4).map(|_| r.next_word()).collect() };
    let (a, b) = (draws(Randoms::from_entropy()), draws(Randoms::from_entropy()));
    assert_ne!(a, b);
    let mut refused = Randoms::default();
    refused.seed([0; 4]);
    for fixed in [draws(Randoms::default()), draws(refused)] {
        assert_ne!(a, fixed);
        assert_ne!(b, fixed);
    }
}
