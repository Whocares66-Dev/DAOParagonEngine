//! Contract of `String::FromFloat` (0x00458520), through core's public API.

use paragon_core::views::number;

/// 0x00458520 writes through the Visual C++ 2008 CRT: three-digit exponents, and `1.#INF`-style non-finite text.
#[test]
fn from_float_0x00458520_writes_the_crt_text() {
    assert_eq!(number(1_000_000.0), "1e+006");
    assert_eq!(number(0.00001), "1e-005");
    assert_eq!(number(f32::INFINITY), "1.#INF");
    assert_eq!(number(f32::NEG_INFINITY), "-1.#INF");
    assert_eq!(number(f32::from_bits(0xFFC0_0000)), "-1.#IND");
    assert_eq!(number(f32::from_bits(0x7FC0_0000)), "1.#QNAN");
    assert_eq!(number(33.333332), "33.3333");
}
