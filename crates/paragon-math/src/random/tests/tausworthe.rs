//! Combined Tausworthe (`RandomGenerator::Next`, `Seed`, construction, and `Random(n)`) tests.

use super::super::tausworthe::COMPONENTS;
use super::super::{Randoms, WORDS_LAUNCH};

/// `Random(n)` stays within 0 to n-1 and covers it, whatever the seed (a launch seeds from entropy).
#[test]
fn random_covers_its_range() {
    let mut r = Randoms::from_entropy();
    let mut seen = [false; 6];
    for _ in 0..2000 {
        let n = r.below(6);
        assert!((0..6).contains(&n));
        seen[n as usize] = true;
    }
    assert!(seen.iter().all(|&s| s));
    assert_eq!(r.below(0), 0);
}

/// One component's step as `RandomGenerator::Next` (0x004E7050) takes it, from its own word alone: the left shift q
/// (+0x40), the right shift k - s (+0x20) and the mask `0xFFFFFFFF << (32 - k)` (+0x10), shifted left by s (+0x50).
fn component_step(z: u32, (k, q, s): (u32, u32, u32)) -> u32 {
    (((z << q) ^ z) >> (k - s)) ^ ((z & (0xFFFF_FFFF << (32 - k))) << s)
}

/// Each word steps on its own component, as the constructor (0x004E7510) sets the degrees 31/29/28/25, the left
/// shifts 6/2/13/3 and the shifts 20/12/7/15: from the launch words the four words step to 0x12D8C633, 0x248EDB6D,
/// 0x99997AAB and 0x7CFE724D, and the first value is their XOR.
#[test]
fn each_word_steps_by_its_own_component() {
    assert_eq!(COMPONENTS, [(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)]);
    let stepped: Vec<u32> = WORDS_LAUNCH
        .iter()
        .zip(COMPONENTS)
        .map(|(&z, c)| component_step(z, c))
        .collect();
    assert_eq!(stepped, [0x12D8_C633, 0x248E_DB6D, 0x9999_7AAB, 0x7CFE_724D]);
    assert_eq!(
        Randoms::default().next_word(),
        0x12D8_C633 ^ 0x248E_DB6D ^ 0x9999_7AAB ^ 0x7CFE_724D
    );
}

/// The value returned is the XOR of the four new words (0x004E70D4 to 0x004E70DC), not of the words it began from.
#[test]
fn the_value_is_the_xor_of_the_new_words() {
    let first = Randoms::default().next_word();
    assert_eq!(first, 0xD331_15B8);
    assert_ne!(first, WORDS_LAUNCH.iter().fold(0, |x, w| x ^ w));
}

/// A word's next value comes from that word alone: over many calls the stream is the XOR of four streams each
/// stepped apart from the others.
#[test]
fn the_words_step_apart_from_one_another() {
    let mut r = Randoms::default();
    let mut words = WORDS_LAUNCH;
    for _ in 0..1000 {
        for (z, &c) in words.iter_mut().zip(&COMPONENTS) {
            *z = component_step(*z, c);
        }
        assert_eq!(r.next_word(), words[0] ^ words[1] ^ words[2] ^ words[3]);
    }
}

/// The new words are written back (0x004E7088, 0x004E70A4, 0x004E70BF, 0x004E70D4): the next call goes on from
/// them, so it gives the sequence's second value, and two generators in the same state give the same sequence.
#[test]
fn the_state_carries_to_the_next_call() {
    let mut r = Randoms::default();
    let first = r.next_word();
    let second = r.next_word();
    let twice: Vec<u32> = WORDS_LAUNCH
        .iter()
        .zip(COMPONENTS)
        .map(|(&z, c)| component_step(component_step(z, c), c))
        .collect();
    assert_eq!(second, twice[0] ^ twice[1] ^ twice[2] ^ twice[3]);
    assert_ne!(second, first);
    let mut a = Randoms::default();
    let mut b = Randoms::default();
    assert!((0..100).all(|_| a.next_word() == b.next_word()));
}

/// Each component's minimum seed, `1 << (k - s)` (`RandomGenerator::Seed` 0x004E7162 to 0x004E71AD).
fn minimums() -> [u32; 4] {
    COMPONENTS.map(|(k, _, s)| 1 << (k - s))
}

/// The first value drawn after `Seed` left these words: Seed's own step (0x004E71BC), then the draw's.
fn first_after_seed(words: [u32; 4]) -> u32 {
    let twice: Vec<u32> = words
        .iter()
        .zip(COMPONENTS)
        .map(|(&z, c)| component_step(component_step(z, c), c))
        .collect();
    twice[0] ^ twice[1] ^ twice[2] ^ twice[3]
}

/// A seed above its component's minimum (2^11, 2^17, 2^21, 2^10) takes its word's place.
#[test]
fn a_seed_above_its_minimum_replaces_its_word() {
    assert_eq!(minimums(), [1 << 11, 1 << 17, 1 << 21, 1 << 10]);
    let seeds = minimums().map(|m| m + 1);
    let mut r = Randoms::default();
    r.seed(seeds);
    assert_eq!(r.next_word(), first_after_seed(seeds));
    let seeds = [0xDEAD_BEEF, 0x8000_0000, 0xFFFF_FFFF, 0x1234_5678];
    let mut r = Randoms::default();
    r.seed(seeds);
    assert_eq!(r.next_word(), first_after_seed(seeds));
}

/// A seed at or below its minimum, the minimum itself or 0 among them, leaves its word as it was (the unsigned
/// `JBE` at 0x004E7175, 0x004E7188, 0x004E71A0 and 0x004E71B5).
#[test]
fn a_seed_at_or_below_its_minimum_keeps_the_word() {
    for seeds in [minimums(), [0; 4], minimums().map(|m| m - 1), [1; 4]] {
        let mut r = Randoms::default();
        r.seed(seeds);
        assert_eq!(r.next_word(), first_after_seed(WORDS_LAUNCH), "seeds {seeds:x?}");
    }
}

/// Each seed is judged against its own component's minimum: a seed of 2^12 is above word 0's minimum (2^11) and
/// word 3's (2^10) but not word 1's (2^17) or word 2's (2^21), and one refused seed leaves the others kept.
#[test]
fn each_seed_is_judged_by_its_own_component() {
    let mut r = Randoms::default();
    r.seed([1 << 12; 4]);
    assert_eq!(
        r.next_word(),
        first_after_seed([1 << 12, WORDS_LAUNCH[1], WORDS_LAUNCH[2], 1 << 12])
    );
    let mut r = Randoms::default();
    r.seed([0, 0x7777_7777, 0, 0x5555_5555]);
    assert_eq!(
        r.next_word(),
        first_after_seed([WORDS_LAUNCH[0], 0x7777_7777, WORDS_LAUNCH[2], 0x5555_5555])
    );
}

/// Seed steps the generator once and drops the value (0x004E71BC): with every seed refused, the first draw after it
/// is the launch words' second value, not their first.
#[test]
fn seeding_steps_the_generator_once() {
    let mut stream = Randoms::default();
    let first = stream.next_word();
    let second = stream.next_word();
    let mut seeded = Randoms::default();
    seeded.seed([0; 4]);
    let drawn = seeded.next_word();
    assert_eq!(drawn, second);
    assert_ne!(drawn, first);
}

/// Seed sets the parameters Next steps by, the mask all ones << (32 - k) and the right shift k - s: the stream
/// after seeding goes on by them, draw after draw.
#[test]
fn the_stream_after_seeding_steps_by_the_seeded_masks_and_shifts() {
    let seeds = [0x0BAD_F00D, 0xCAFE_BABE, 0x0F0F_0F0F, 0xFEDC_BA98];
    let mut r = Randoms::default();
    r.seed(seeds);
    let mut words = seeds;
    for (z, &c) in words.iter_mut().zip(&COMPONENTS) {
        *z = component_step(*z, c);
    }
    for _ in 0..1000 {
        for (z, &c) in words.iter_mut().zip(&COMPONENTS) {
            *z = component_step(*z, c);
        }
        assert_eq!(r.next_word(), words[0] ^ words[1] ^ words[2] ^ words[3]);
    }
}

/// The constructor's fixed words before any seed (0x004E755B to 0x004E756F): the state a default generator holds,
/// whose first value is the XOR of their first steps.
#[test]
fn construction_begins_from_the_fixed_words() {
    assert_eq!(WORDS_LAUNCH, [0x1745_D12D, 0x2492_48ED, 0x3333_32F9, 0x383E_F9FA]);
    let stepped: Vec<u32> = WORDS_LAUNCH
        .iter()
        .zip([(31, 6, 20), (29, 2, 12), (28, 13, 7), (25, 3, 15)])
        .map(|(&z, c)| component_step(z, c))
        .collect();
    assert_eq!(
        Randoms::default().next_word(),
        stepped[0] ^ stepped[1] ^ stepped[2] ^ stepped[3]
    );
}

/// The constructor's components (0x004E7576 to 0x004E75C3): degrees 31/29/28/25 at +0x30, left shifts 6/2/13/3 at
/// +0x40 and shifts 20/12/7/15 at +0x50, in word order.
#[test]
fn construction_fixes_the_four_components() {
    assert_eq!(COMPONENTS.map(|(k, _, _)| k), [31, 29, 28, 25]);
    assert_eq!(COMPONENTS.map(|(_, q, _)| q), [6, 2, 13, 3]);
    assert_eq!(COMPONENTS.map(|(_, _, s)| s), [20, 12, 7, 15]);
}

/// The four seed words go to `Seed` in word order (the pushes at 0x004E76BD to 0x004E76C0, the first piece's word
/// last): each lands on its own word, and the generator is left one step past them, so the first draw after
/// construction is the second step. Swapping two seeds gives another stream.
#[test]
fn construction_seeds_the_words_in_order_and_is_left_one_step_past_them() {
    let seeds = [0x1111_1111, 0x2222_2222, 0x3333_3333, 0x4444_4444];
    let mut r = Randoms::default();
    r.seed(seeds);
    let drawn = r.next_word();
    assert_eq!(drawn, first_after_seed(seeds));
    assert_ne!(drawn, first_after_seed([seeds[3], seeds[2], seeds[1], seeds[0]]));
    let once: Vec<u32> = seeds
        .iter()
        .zip(COMPONENTS)
        .map(|(&z, c)| component_step(z, c))
        .collect();
    assert_ne!(drawn, once[0] ^ once[1] ^ once[2] ^ once[3]);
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
