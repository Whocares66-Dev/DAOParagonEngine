//! A level as its files lay it out: its layout (`<level>.arl`, [`layout`]), its rooms' definitions
//! (`<level>_<room>.rml`, [`room`]) and its rooms' lights (`<level>_<room>_ll.mmh` and `_lc.mmh`, [`lights`]), each a
//! GFF4 ([`crate::gff4`]). The walk grid the layout holds is [`crate::walk_grid`]'s, the wind it names
//! [`crate::wind`]'s.
//!
//! Sources: the game's files; DAOLib's reading (`src/dao/core/Level.cpp`, `Level.h` at daa5266, read over every layout,
//! room and light layout the game takes: DAOLib #152, #154, #182, #186, #212, #241, #243, #262), whose fields and
//! defaults this follows; and the exe's loaders it cites, named where a rule comes from them.
//!
//! # Places and turns
//!
//! A place is three floats (x, y, z) and a turn a quaternion (x, y, z, w), each read from a field made of floats
//! ([`gff4::Struct::floats`]: a Vector3, a Vector4, a Quaternion, or a generic field holding one). A field that is not
//! there, or holds fewer floats than a place or a turn needs, is the origin or no turn ([`NO_TURN`]), as DAOLib reads
//! it; every file of the install has them whole.

use crate::gff4;

pub mod layout;
pub mod lights;
pub mod room;

#[cfg(test)]
pub(crate) mod test_file;

/// A place: x, y, z.
pub type Point = [f32; 3];
/// A turn: a quaternion of length 1, x, y, z, w.
pub type Quaternion = [f32; 4];

/// The turn that turns nothing.
pub const NO_TURN: Quaternion = [0.0, 0.0, 0.0, 1.0];

/// Position, the place of a room, a placed model, a placed tree or a local wind.
pub(crate) const POSITION: u32 = 4;
/// Orientation, the turn of a room, a placed model or a placed tree.
pub(crate) const ORIENTATION: u32 = 5;

/// A field's first three floats as a place; the origin where the field has fewer.
pub(crate) fn point(s: &gff4::Struct<'_>, label: u32) -> Point {
    match s.floats(label).as_deref() {
        Some([x, y, z, ..]) => [*x, *y, *z],
        _ => [0.0; 3],
    }
}

/// A field's first four floats as a turn; [`NO_TURN`] where the field has fewer.
pub(crate) fn quaternion(s: &gff4::Struct<'_>, label: u32) -> Quaternion {
    four(s, label).unwrap_or(NO_TURN)
}

/// A field's first four floats; none where the field has fewer.
pub(crate) fn four(s: &gff4::Struct<'_>, label: u32) -> Option<[f32; 4]> {
    match s.floats(label).as_deref() {
        Some([x, y, z, w, ..]) => Some([*x, *y, *z, *w]),
        _ => None,
    }
}

/// A field of exactly `N` floats; none where it holds another count (a lightmap's offset and scale, a user parameter's
/// value and a probe's irradiance are taken only whole, as DAOLib takes them).
pub(crate) fn exactly<const N: usize>(s: &gff4::Struct<'_>, label: u32) -> Option<[f32; N]> {
    s.floats(label).and_then(|f| <[f32; N]>::try_from(&f[..]).ok())
}

/// A point turned by a quaternion of length 1: `point + 2 u x (u x point + w point)`, `u` the quaternion's vector
/// part, in DAOLib's order of operations (`level::Turned`), so that a place comes out as DAOLib's to the bit.
pub(crate) fn turned(turn: Quaternion, point: Point) -> Point {
    let [ux, uy, uz, w] = turn;
    let inner = [
        (uy * point[2]) - (uz * point[1]) + (w * point[0]),
        (uz * point[0]) - (ux * point[2]) + (w * point[1]),
        (ux * point[1]) - (uy * point[0]) + (w * point[2]),
    ];
    [
        point[0] + (2.0 * ((uy * inner[2]) - (uz * inner[1]))),
        point[1] + (2.0 * ((uz * inner[0]) - (ux * inner[2]))),
        point[2] + (2.0 * ((ux * inner[1]) - (uy * inner[0]))),
    ]
}

/// The turn that is `inner` and then `outer`: `outer * inner`, in DAOLib's order of operations (`level::Then`).
pub(crate) fn then(inner: Quaternion, outer: Quaternion) -> Quaternion {
    let [ix, iy, iz, iw] = inner;
    let [ox, oy, oz, ow] = outer;
    [
        (ow * ix) + (ox * iw) + (oy * iz) - (oz * iy),
        (ow * iy) - (ox * iz) + (oy * iw) + (oz * ix),
        (ow * iz) + (ox * iy) - (oy * ix) + (oz * iw),
        (ow * iw) - (ox * ix) - (oy * iy) - (oz * iz),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A quarter turn about z: +x goes to +y.
    const QUARTER_ABOUT_Z: Quaternion = [
        0.0,
        0.0,
        std::f32::consts::FRAC_1_SQRT_2,
        std::f32::consts::FRAC_1_SQRT_2,
    ];

    fn near(a: Point, b: Point) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-5)
    }

    /// A point turned by no turn shall stay where it is, and turned a quarter about z shall go from +x to +y.
    #[test]
    fn a_turn_moves_a_point_about_the_origin() {
        assert_eq!(turned(NO_TURN, [1.0, 2.0, 3.0]), [1.0, 2.0, 3.0]);
        assert!(near(turned(QUARTER_ABOUT_Z, [1.0, 0.0, 0.0]), [0.0, 1.0, 0.0]));
    }

    /// Two quarter turns about z, one then the other, shall be a half turn: +x goes to -x.
    #[test]
    fn turns_follow_one_another() {
        let half = then(QUARTER_ABOUT_Z, QUARTER_ABOUT_Z);
        assert!(near(turned(half, [1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0]));
        assert_eq!(then(NO_TURN, QUARTER_ABOUT_Z), QUARTER_ABOUT_Z);
    }
}
