//! Random points inside or on the surface of a physics shape.

use paragon_math::math::Vec3;
/// A shape as PhysX's world getters give the samplers: a sphere's centre and radius (`getWorldSphere`, slot +0xa4), a
/// box's centre and half extents, axis-aligned (`getGlobalPosition` +0x44, `getDimensions` +0xa0), with the columns of
/// its turn (`getGlobalOrientation` +0x48: its local x, y and z in the world), which only the surface sampler's normals
/// read, a capsule's segment ends and radius (`getWorldCapsule`, +0xb0); any other shape (a convex, a mesh) is `Other`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldShape {
    Sphere { centre: Vec3, radius: f32 },
    Box { centre: Vec3, half: Vec3, axes: [Vec3; 3] },
    Capsule { p0: Vec3, p1: Vec3, radius: f32 },
    Other,
}

/// What the box's draws are centred by (`FLD1` at 0x0081CF74).
const BOX_SIGNED_SHIFT: f64 = 1.0;
/// Where the surface sampler's capsule clamps the point's place along its segment from above (the double at 0x00ADE218,
/// `FCOMP` at 0x0081D842).
const SEGMENT_PLACE_MAX: f64 = 1.0;
/// The surface sampler's last box face: its jump table's bound (`CMP ECX, 0x5` at 0x0081D3D0), so six faces.
const BOX_LAST_FACE: u32 = 5;

/// A draw as the unit floats the samplers scale a radius by: `r * 1/32767` rounded to a float.
fn unit_draw(r: u32) -> f32 {
    (f64::from(r) * paragon_math::random::UNIT_SCALE) as f32
}

/// A draw as the boxes' signed floats: `r * 2/32767 - 1` rounded to a float.
fn signed_draw(r: u32) -> f32 {
    (f64::from(r) * paragon_math::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32
}

/// `Physics::GetRandomPointInShape` (0x0081CE60): a point inside a shape, in world space. `draw` gives the next 15 bits
/// of the generator (MSVC's `rand`): the exe draws the box from its own `s_randomSeed` (0x00C398A0) and the sphere and
/// capsule from `RandomUnitFloat`'s (0x0053DEF0, 0x00C31994); `direction` is a vertex of the geodesic sphere
/// (`GeodesicSphere::GetRandomVertex` 0x00A3C9E0), drawn only by the sphere and the capsule. Which of the two globals a
/// draw steps (`MOV EAX, [0x00c398a0]` at 0x0081CF15 against 0x0053DEF1) is left to the caller's one `draw`: the
/// emitters draw every one of the exe's MSVC streams from their single shared generator, the surface sampler's
/// `s_randomSeed` draws among them, so the points' distribution is the exe's and their sequence is not, with one stream
/// or two.
/// - A box (0x0081CF15-0x0081CFC7): three draws, the last for x and the first for z, each `r * 2/32767 - 1` rounded to
///   a float, times the half extent, plus the centre.
/// - A capsule (0x0081D020-0x0081D0C7): u, then h = a second draw times the radius; `p0 * u + p1 * (1 - u)` plus the
///   direction times h.
/// - A sphere (0x0081D109-0x0081D164): the centre plus the direction times a draw times the radius.
/// - Any other shape, and no shape (0x0081CE75, 0x0081D16F): the origin.
pub fn get_random_point_in_shape(
    shape: &WorldShape,
    mut draw: impl FnMut() -> u32,
    direction: impl FnOnce() -> Vec3,
) -> Vec3 {
    match *shape {
        WorldShape::Box { centre, half, .. } => {
            let (first, second, third) = (draw(), draw(), draw());
            let place = |s: f32, half: f32, centre: f32| (f64::from(s) * f64::from(half) + f64::from(centre)) as f32;
            Vec3::new(
                place(signed_draw(third), half.x, centre.x),
                place(signed_draw(second), half.y, centre.y),
                place(signed_draw(first), half.z, centre.z),
            )
        }
        WorldShape::Capsule { p0, p1, radius } => {
            let u = unit_draw(draw());
            let h = unit_draw(draw()) * radius;
            p0 * u + p1 * (1.0 - u) + direction() * h
        }
        WorldShape::Sphere { centre, radius } => {
            let h = unit_draw(draw()) * radius;
            centre + direction() * h
        }
        WorldShape::Other => Vec3::ZERO,
    }
}

/// `Physics::GetRandomPointAndNormalInShape` (0x0081D190): a point on a shape's surface and the surface's normal there,
/// in world space. `draw` and `direction` are as [`get_random_point_in_shape`]'s (the exe draws both the box and the
/// capsule from `s_randomSeed`, 0x00C398A0, inline); only the capsule and the sphere ask for a direction.
/// - A box (0x0081D34F-0x0081D5F7): three draws; the first modulo 6 picks the face, the second and third are signed as
///   the inside sampler's are (`r * 2/32767 - 1`, rounded to a float). The face's axis (x for faces 0 and 1, y for 2
///   and 3, z for 4 and 5) is the centre's less the half extent on an even face and plus it on an odd one; the other
///   two axes, in order, are their half extents times the second and the third draw, plus the centre. The point is
///   axis-aligned, but the normal is the box's own turned axis (`getGlobalOrientation`'s column), normalised, and
///   negated on an even face.
/// - A capsule (0x0081D60D-0x0081D9AB): u, then h = a second unit draw times the radius, then a direction; x = `p0 *
///   u + p1 * (1 - u)` plus the direction times h. With a segment of no length (its float length `<= 0`, or NaN) x is
///   the point and the normal is x less p0, normalised. Otherwise the closest place k on the segment to x (its
///   parameter clamped to 0 and 1) gives the normal n, x less k normalised; x is pushed out to `k + n * radius` where
///   it is nearer k than the radius, and kept where it is at the radius or farther.
/// - A sphere (0x0081D9BF-0x0081DA62): the centre plus the direction times the radius; the normal is that point less
///   the centre, normalised.
/// - Any other shape (0x0081DA65): the origin, with the normal unit z, and no draw. (A null shape writes the same at
///   0x0081D1D7 and 0x0081D205, then reads through it at 0x0081D21A.)
///
/// Each normalisation is `Vector3::Normalized` (0x00451A30, [`Vec3::normalized`]): (1, 0, 0) for one too short.
pub fn get_random_point_and_normal_in_shape(
    shape: &WorldShape,
    mut draw: impl FnMut() -> u32,
    direction: impl FnOnce() -> Vec3,
) -> (Vec3, Vec3) {
    // The squared length summed x, y, z on the x87 stack and rounded to a float, then `_CIsqrt` rounded to a float
    // (0x0081D67D-0x0081D69A, 0x0081D8CE-0x0081D8F0).
    let float_length = |v: Vec3| -> f32 {
        let [x, y, z] = v.to_array().map(f64::from);
        let squared = (x * x + y * y + z * z) as f32;
        f64::from(squared).sqrt() as f32
    };
    match *shape {
        WorldShape::Box { centre, half, axes } => {
            let first = draw();
            let s = f64::from(signed_draw(draw()));
            let t = f64::from(signed_draw(draw()));
            // The remainder by the jump table's case count (the multiply by 0xAAAAAAAB at 0x0081D3B1); each axis has
            // two faces, the minus one first.
            let face = first % (BOX_LAST_FACE + 1);
            let axis = (face >> 1) as usize;
            let even = face & 1 == 0;
            let [c, h] = [centre, half].map(|v| v.to_array().map(f64::from));
            let mut point = [0.0f32; 3];
            point[axis] = if even { c[axis] - h[axis] } else { c[axis] + h[axis] } as f32;
            let others = (0..3).filter(|&i| i != axis);
            for (i, k) in others.zip([s, t]) {
                point[i] = (h[i] * k + c[i]) as f32;
            }
            let n = axes[axis].normalized();
            (Vec3::from_array(point), if even { -n } else { n })
        }
        WorldShape::Capsule { p0: a, p1: b, radius } => {
            let segment = float_length(b - a); // the SUBPS at 0x0081D666
            let u = unit_draw(draw());
            let h = unit_draw(draw()) * radius;
            let w = 1.0 - u;
            let d = direction(); // CALL 0x00A3C9E0 at 0x0081D767
            let x = (a * u + b * w) + d * h;
            // `TEST AH, 0x41` at 0x0081D7BB: only a length above 0 goes on; 0, less, and a NaN take the short way.
            let has_length = segment > 0.0;
            if !has_length {
                return (x, (x - a).normalized());
            }
            // The segment and x's offsets on the x87 stack, unrounded (0x0081D7C4-0x0081D813); the place is their dot
            // over the float length squared, rounded to a float (0x0081D81D).
            let [a64, b64, x64] = [a, b, x].map(|v| v.to_array().map(f64::from));
            let span: [f64; 3] = std::array::from_fn(|i| b64[i] - a64[i]);
            let dot = (0..3).fold(0.0, |sum, i| sum + (x64[i] - a64[i]) * span[i]);
            let length = f64::from(segment);
            let place = f64::from((dot / (length * length)) as f32);
            let place = if place > SEGMENT_PLACE_MAX {
                SEGMENT_PLACE_MAX
            } else if place > 0.0 {
                place
            } else {
                0.0
            };
            let k = Vec3::from_array(std::array::from_fn(|i| (a64[i] + span[i] * place) as f32));
            let off = x - k;
            let n = off.normalized(); // CALL 0x00451A30 at 0x0081D8B7
            if radius > float_length(off) {
                (n * radius + k, n)
            } else {
                (x, n)
            }
        }
        WorldShape::Sphere { centre, radius } => {
            let d = direction(); // CALL 0x00A3C9E0 at 0x0081DA05
            let point = centre + d * radius;
            (point, (point - centre).normalized())
        }
        WorldShape::Other => (Vec3::ZERO, Vec3::Z),
    }
}

#[cfg(test)]
mod tests;
