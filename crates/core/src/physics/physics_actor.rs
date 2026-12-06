//! How a model node finds the physics actor that follows it (`Physics::PhysicsObject::FindActorByLooseName`, 0x008398F0,
//! which `AttachPhysicsActors` calls with the node's own name, `ObjectNode` +0x64, as it is, no case folded), and the random
//! point inside one of an actor's shapes, or on its surface with the normal there, the emitters are born at
//! (`Physics::GetRandomPointInShape`, 0x0081CE60; `Physics::GetRandomPointAndNormalInShape`, 0x0081D190).

use crate::math::Vec3;
/// A shape as PhysX's world getters give the samplers: a sphere's centre and radius (`getWorldSphere`, slot +0xa4), a box's
/// centre and half extents, axis-aligned (`getGlobalPosition` +0x44, `getDimensions` +0xa0), with the columns of its turn
/// (`getGlobalOrientation` +0x48: its local x, y and z in the world), which only the surface sampler's normals read, a
/// capsule's segment ends and radius (`getWorldCapsule`, +0xb0); any other shape (a convex, a mesh) is `Other`.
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

/// `Physics::GetRandomPointInShape` (0x0081CE60): a point inside a shape, in world space. `draw` gives the next 15 bits of
/// the generator (MSVC's `rand`): the exe draws the box from its own `s_randomSeed` (0x00C398A0) and the sphere and capsule
/// from `RandomUnitFloat`'s (0x0053DEF0, 0x00C31994); `direction` is a vertex of the geodesic sphere
/// (`GeodesicSphere::GetRandomVertex` 0x00A3C9E0), drawn only by the sphere and the capsule. Which of the two globals a
/// draw steps (`MOV EAX, [0x00c398a0]` at 0x0081CF15 against 0x0053DEF1) is left to the caller's one `draw`: the emitters
/// draw every one of the exe's MSVC streams from their single shared generator, the surface sampler's `s_randomSeed`
/// draws among them, so the points' distribution is the exe's and their sequence is not, with one stream or two.
/// - A box (0x0081CF15-0x0081CFC7): three draws, the last for x and the first for z, each `r * 2/32767 - 1` rounded to a
///   float, times the half extent, plus the centre.
/// - A capsule (0x0081D020-0x0081D0C7): u, then h = a second draw times the radius; `p0 * u + p1 * (1 - u)` plus the
///   direction times h.
/// - A sphere (0x0081D109-0x0081D164): the centre plus the direction times a draw times the radius.
/// - Any other shape, and no shape (0x0081CE75, 0x0081D16F): the origin.
pub fn get_random_point_in_shape(
    shape: &WorldShape,
    mut draw: impl FnMut() -> u32,
    direction: impl FnOnce() -> Vec3,
) -> Vec3 {
    let unit = |r: u32| (f64::from(r) * crate::random::UNIT_SCALE) as f32;
    match *shape {
        WorldShape::Box { centre, half, .. } => {
            let (first, second, third) = (draw(), draw(), draw());
            let signed = |r: u32| (f64::from(r) * crate::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32;
            let place = |s: f32, half: f32, centre: f32| (f64::from(s) * f64::from(half) + f64::from(centre)) as f32;
            Vec3::new(
                place(signed(third), half.x, centre.x),
                place(signed(second), half.y, centre.y),
                place(signed(first), half.z, centre.z),
            )
        }
        WorldShape::Capsule { p0, p1, radius } => {
            let u = unit(draw());
            let h = unit(draw()) * radius;
            let w = 1.0 - u;
            let d = direction();
            p0 * u + p1 * w + d * h
        }
        WorldShape::Sphere { centre, radius } => {
            let h = unit(draw()) * radius;
            let d = direction();
            centre + d * h
        }
        WorldShape::Other => Vec3::ZERO,
    }
}

/// `Physics::GetRandomPointAndNormalInShape` (0x0081D190): a point on a shape's surface and the surface's normal there, in
/// world space. `draw` and `direction` are as [`get_random_point_in_shape`]'s (the exe draws both the box and the capsule
/// from `s_randomSeed`, 0x00C398A0, inline); only the capsule and the sphere ask for a direction.
/// - A box (0x0081D34F-0x0081D5F7): three draws; the first modulo 6 picks the face, the second and third are signed as the
///   inside sampler's are (`r * 2/32767 - 1`, rounded to a float). The face's axis (x for faces 0 and 1, y for 2 and 3, z
///   for 4 and 5) is the centre's less the half extent on an even face and plus it on an odd one; the other two axes, in
///   order, are their half extents times the second and the third draw, plus the centre. The point is axis-aligned, but the
///   normal is the box's own turned axis (`getGlobalOrientation`'s column), normalised, and negated on an even face.
/// - A capsule (0x0081D60D-0x0081D9AB): u, then h = a second unit draw times the radius, then a direction;
///   x = `p0 * u + p1 * (1 - u)` plus the direction times h. With a segment of no length (its float length `<= 0`, or NaN)
///   x is the point and the normal is x less p0, normalised. Otherwise the closest place k on the segment to x (its
///   parameter clamped to 0 and 1) gives the normal n, x less k normalised; x is pushed out to `k + n * radius` where it is
///   nearer k than the radius, and kept where it is at the radius or farther.
/// - A sphere (0x0081D9BF-0x0081DA62): the centre plus the direction times the radius; the normal is that point less the
///   centre, normalised.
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
            let signed =
                |r: u32| f64::from((f64::from(r) * crate::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32);
            let s = signed(draw());
            let t = signed(draw());
            // The remainder by the jump table's case count (the multiply by 0xAAAAAAAB at 0x0081D3B1); each axis has two
            // faces, the minus one first.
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
            let unit = |r: u32| (f64::from(r) * crate::random::UNIT_SCALE) as f32;
            let u = unit(draw());
            let h = unit(draw()) * radius;
            let w = 1.0 - u;
            let d = direction(); // CALL 0x00A3C9E0 at 0x0081D767
            let x = (a * u + b * w) + d * h;
            // `TEST AH, 0x41` at 0x0081D7BB: only a length above 0 goes on; 0, less, and a NaN take the short way.
            let has_length = segment > 0.0;
            if !has_length {
                return (x, (x - a).normalized());
            }
            // The segment and x's offsets on the x87 stack, unrounded (0x0081D7C4-0x0081D813); the place is their dot over
            // the float length squared, rounded to a float (0x0081D81D).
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

/// Whether the actor named `actor` answers to the node named `wanted` (0x008398F0): the names have the same length, which is
/// not 0 (0x00839955, 0x0083995D), and agree character by character, as 16-bit characters and so case-sensitively
/// (0x008399B1, 0x008399B4). A mismatch at a place that is not the last (0x008399BF) is let pass where both names have a '.' next
/// (0x008399E8, 0x00839A16) and both characters there are digits (0x00839A46, 0x00839A77): "leaf1.0" answers to
/// "leaf2.0" (0x008399BA). The comparison goes on after such a pass (0x00839A86).
pub fn loose_name_match(wanted: &str, actor: &str) -> bool {
    let wanted: Vec<u16> = wanted.encode_utf16().collect();
    let actor: Vec<u16> = actor.encode_utf16().collect();
    if wanted.is_empty() || wanted.len() != actor.len() {
        return false;
    }
    let dot = u16::from(b'.');
    let digit = |c: u16| u8::try_from(c).is_ok_and(|b| b.is_ascii_digit());
    (0..wanted.len()).all(|i| {
        wanted[i] == actor[i]
            || (i + 1 < wanted.len()
                && wanted[i + 1] == dot
                && actor[i + 1] == dot
                && digit(actor[i])
                && digit(wanted[i]))
    })
}

/// `Physics::PhysicsActor::SetGroupsMask` (0x0081E5F0) as a shape holds it after: one groups mask, `{mask, 0, 0, 0}`,
/// written over every shape of each of the actor's NxActors (`getNbShapes` and `getShapes`, then `setGroupsMask` on each).
/// That takes in the trigger twins, which `PhysicsActor::CreateTriggerShapes` (0x00820120) makes on their box's own
/// NxActor (`getActor().createShape`), each with a copy of its box's mask (`desc->groupsMask = getGroupsMask()`). A shape
/// over which nothing has been written keeps its own: its `.phy`'s bits0, or for a twin the copy of its box's.
pub fn shape_groups_mask(own: u32, written: Option<u32>) -> u32 {
    written.unwrap_or(own)
}

/// `Physics::MakeTriggerBoxShapeDesc` (0x0081C9B0, 0x0081CAE8-0x0081CB07): a box's trigger twin is the box at the box's
/// own local pose with each of its three half extents grown by `margin`, and no more.
pub fn trigger_twin_half_extents(half: Vec3, margin: f32) -> Vec3 {
    Vec3::new(half.x + margin, half.y + margin, half.z + margin)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `PhysicsActor::SetGroupsMask` 0x0081E5F0: the mask written stands for every shape's own, whatever that was; with
    /// none written each shape keeps its own.
    #[test]
    fn set_groups_mask_0x0081e5f0_writes_over_every_shapes_own() {
        assert_eq!(shape_groups_mask(0x8100_0004, Some(0x1)), 0x1);
        assert_eq!(shape_groups_mask(0x1, Some(0x8100_0004)), 0x8100_0004);
        assert_eq!(shape_groups_mask(0x8100_0004, Some(0)), 0);
        assert_eq!(shape_groups_mask(0x8100_0004, None), 0x8100_0004);
    }

    /// `MakeTriggerBoxShapeDesc` 0x0081C9B0: each half extent grows by the margin passed, the 0.2 of `AddToScene` or any
    /// other.
    #[test]
    fn make_trigger_box_shape_desc_0x0081c9b0_grows_each_half_extent_by_the_margin() {
        let half = Vec3::new(1.0, 2.0, 3.0);
        assert_eq!(trigger_twin_half_extents(half, 0.5), Vec3::new(1.5, 2.5, 3.5));
        assert_eq!(trigger_twin_half_extents(half, 0.0), half);
    }

    /// PhysicsObject::FindActorByLooseName 0x008398F0: the names are compared as the characters they are (0x008399B1, 0x008399B4:
    /// the raw 16-bit characters), so a node and an actor that differ in letter case are not bound.
    #[test]
    fn find_actor_by_loose_name_0x008398f0_compares_case_sensitively() {
        assert!(loose_name_match("door_leaf", "door_leaf"));
        assert!(!loose_name_match("door_leaf", "Door_Leaf"));
    }

    /// 0x008398F0: a different length (0x00839955) or an empty wanted name (0x0083995D) matches nothing.
    #[test]
    fn find_actor_by_loose_name_0x008398f0_wants_the_same_nonzero_length() {
        assert!(!loose_name_match("leaf", "leaves"));
        assert!(!loose_name_match("", ""));
    }

    /// 0x008398F0: a mismatched digit just before a '.' is let pass (0x008399BA, 0x008399E8, 0x00839A16, 0x00839A46, 0x00839A77) and the
    /// comparison goes on (0x00839A86); a mismatch of any other kind, or one in the last place (0x008399BF), is not.
    #[test]
    fn find_actor_by_loose_name_0x008398f0_lets_a_digit_before_a_dot_differ() {
        assert!(loose_name_match("leaf1.0", "leaf2.0"));
        assert!(loose_name_match("a1.b2.c", "a9.b3.c"));
        assert!(!loose_name_match("leaf1.0", "leaf2.1"));
        assert!(!loose_name_match("leaf1x0", "leaf2x0"));
        assert!(!loose_name_match("leafa.0", "leafb.0"));
        assert!(!loose_name_match("leaf1", "leaf2"));
    }
    use std::cell::Cell;

    /// Runs the sampler on `draws` given in order, with a fixed `dir`: the point, how many draws it took and how many
    /// directions it asked for.
    fn sample(shape: WorldShape, draws: &[u32], dir: Vec3) -> (Vec3, usize, usize) {
        let taken = Cell::new(0);
        let asked = Cell::new(0);
        let p = get_random_point_in_shape(
            &shape,
            || {
                let r = draws[taken.get()];
                taken.set(taken.get() + 1);
                r
            },
            || {
                asked.set(asked.get() + 1);
                dir
            },
        );
        (p, taken.get(), asked.get())
    }

    fn signed(r: u32) -> f32 {
        (f64::from(r) * crate::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32
    }

    fn unit(r: u32) -> f32 {
        (f64::from(r) * crate::random::UNIT_SCALE) as f32
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() <= 1e-4 && d.y.abs() <= 1e-4 && d.z.abs() <= 1e-4
    }

    /// A box is its centre plus its half extents times the draws, axis-aligned: the highest draws reach the + corner, the
    /// lowest the - corner, with nothing turned.
    #[test]
    fn a_box_is_its_centre_plus_its_half_extents_axis_aligned() {
        let shape = WorldShape::Box {
            centre: Vec3::new(10.0, 20.0, 30.0),
            half: Vec3::new(1.0, 2.0, 3.0),
            axes: [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
        };
        let (high, _, _) = sample(shape, &[32767; 3], Vec3::ZERO);
        assert!(near(high, Vec3::new(11.0, 22.0, 33.0)), "{high:?}");
        let (low, _, _) = sample(shape, &[0; 3], Vec3::ZERO);
        assert_eq!(low, Vec3::new(9.0, 18.0, 27.0));
    }

    /// The box draws three times: the third draw is x's, the second y's, the first z's.
    #[test]
    fn a_boxs_third_draw_is_x_and_its_first_is_z() {
        let shape = WorldShape::Box {
            centre: Vec3::ZERO,
            half: Vec3::new(1.0, 1.0, 1.0),
            axes: [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
        };
        let (p, taken, _) = sample(shape, &[0, 8192, 32767], Vec3::ZERO);
        assert_eq!(taken, 3);
        assert_eq!(p, Vec3::new(signed(32767), signed(8192), signed(0)));
        assert_eq!(p.z, -1.0);
        assert!(p.x > 0.99);
    }

    /// Each signed draw is r * 2/32767 - 1 rounded to a float before the half extent scales it: -1 at 0, +1 at 32767.
    #[test]
    fn a_boxs_signed_draw_is_r_times_two_over_32767_less_one() {
        let shape = WorldShape::Box {
            centre: Vec3::ZERO,
            half: Vec3::new(4.0, 4.0, 4.0),
            axes: [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
        };
        let (p, _, _) = sample(shape, &[1, 16384, 32767], Vec3::ZERO);
        assert_eq!(p, Vec3::new(signed(32767) * 4.0, signed(16384) * 4.0, signed(1) * 4.0));
        assert_eq!(signed(0), -1.0);
        assert!((signed(32767) - 1.0).abs() <= 1e-6);
        assert!((signed(16384) - 1.0 / 32767.0).abs() <= 1e-6);
    }

    /// A box asks for no geodesic direction.
    #[test]
    fn a_box_draws_no_direction() {
        let shape = WorldShape::Box {
            centre: Vec3::ZERO,
            half: Vec3::new(1.0, 1.0, 1.0),
            axes: [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
        };
        let (_, _, asked) = sample(shape, &[5, 6, 7], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(asked, 0);
    }

    /// A capsule's first draw u weighs p0 and 1 - u weighs p1; its second, times the radius, goes along one direction.
    #[test]
    fn a_capsule_is_p0_times_u_plus_p1_times_one_less_u_plus_the_direction() {
        let shape = WorldShape::Capsule {
            p0: Vec3::new(0.0, 0.0, 0.0),
            p1: Vec3::new(0.0, 10.0, 0.0),
            radius: 2.0,
        };
        let dir = Vec3::new(1.0, 0.0, 0.0);
        let (at_p1, taken, asked) = sample(shape, &[0, 32767], dir);
        assert_eq!((taken, asked), (2, 1));
        assert!(near(at_p1, Vec3::new(2.0, 10.0, 0.0)), "{at_p1:?}");
        let (at_p0, _, _) = sample(shape, &[32767, 0], dir);
        assert!(near(at_p0, Vec3::new(0.0, 0.0, 0.0)), "{at_p0:?}");
        let (p, _, _) = sample(shape, &[8192, 16384], dir);
        let u = unit(8192);
        let h = unit(16384) * 2.0;
        assert_eq!(p, Vec3::new(h, 10.0 * (1.0 - u), 0.0));
    }

    /// A sphere draws one unit and one direction: centre plus the direction times the unit times the radius.
    #[test]
    fn a_sphere_is_its_centre_plus_the_direction_times_a_draw_times_the_radius() {
        let shape = WorldShape::Sphere {
            centre: Vec3::new(1.0, 2.0, 3.0),
            radius: 4.0,
        };
        let (p, taken, asked) = sample(shape, &[16384], Vec3::new(0.0, 0.0, 1.0));
        assert_eq!((taken, asked), (1, 1));
        assert_eq!(p, Vec3::new(1.0, 2.0, 3.0 + unit(16384) * 4.0));
    }

    /// The unit draw is r times 1/32767: 0 at the centre, the whole radius at 32767.
    #[test]
    fn a_unit_draw_runs_from_zero_to_one_inclusive() {
        let shape = WorldShape::Sphere {
            centre: Vec3::ZERO,
            radius: 1.0,
        };
        let (zero, _, _) = sample(shape, &[0], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(zero, Vec3::ZERO);
        let (one, _, _) = sample(shape, &[32767], Vec3::new(1.0, 0.0, 0.0));
        assert!((one.x - 1.0).abs() <= 1e-6);
        assert_eq!(unit(1), (1.0f64 * crate::random::UNIT_SCALE) as f32);
        assert!((unit(1) - 1.0 / 32767.0).abs() <= 1e-9);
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
        let shape = WorldShape::Sphere {
            centre: Vec3::new(100.0, 200.0, 300.0),
            radius: 1.0,
        };
        for r in [0, 100, 20000, 32767] {
            let (p, _, _) = sample(shape, &[r], Vec3::new(0.0, 1.0, 0.0));
            assert!(near(Vec3::new(p.x, p.y, p.z), Vec3::new(100.0, p.y, 300.0)) && (199.0..=201.0).contains(&p.y));
        }
        let shape = WorldShape::Box {
            centre: Vec3::new(-50.0, 0.0, 50.0),
            half: Vec3::new(1.0, 1.0, 1.0),
            axes: [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
        };
        let (p, _, _) = sample(shape, &[0, 0, 0], Vec3::ZERO);
        assert_eq!(p, Vec3::new(-51.0, -1.0, 49.0));
    }

    /// With the geodesic sphere's own vertices as the direction (0x00A3C9E0), a sphere's point lies at the unit draw times
    /// the radius from the centre, and its generator moves once a point; a box leaves it where it was.
    #[test]
    fn the_geodesic_vertex_sets_the_spheres_distance_and_moves_once_a_point() {
        let table = crate::rendering::geodesic::get_geodesic_sphere();
        let mut seed = 0u32;
        let shape = WorldShape::Sphere {
            centre: Vec3::new(5.0, 5.0, 5.0),
            radius: 3.0,
        };
        for r in [1000, 16384, 32767] {
            let before = seed;
            let p = get_random_point_in_shape(&shape, || r, || table.random_vertex(&mut seed));
            assert_ne!(seed, before);
            let d = ((p.x - 5.0).powi(2) + (p.y - 5.0).powi(2) + (p.z - 5.0).powi(2)).sqrt();
            assert!((d - unit(r) * 3.0).abs() <= 1e-4, "{d}");
        }
        let before = seed;
        let boxed = WorldShape::Box {
            centre: Vec3::ZERO,
            half: Vec3::new(1.0, 1.0, 1.0),
            axes: [
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
                Vec3::new(0.0, 0.0, 1.0),
            ],
        };
        get_random_point_in_shape(&boxed, || 7, || table.random_vertex(&mut seed));
        assert_eq!(seed, before);
    }

    const IDENTITY: [Vec3; 3] = [
        Vec3::new(1.0, 0.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 1.0),
    ];

    /// Runs the surface sampler on `draws` given in order, with a fixed `dir`: the point, the normal, how many draws it took
    /// and how many directions it asked for.
    fn surface(shape: WorldShape, draws: &[u32], dir: Vec3) -> (Vec3, Vec3, usize, usize) {
        let taken = Cell::new(0);
        let asked = Cell::new(0);
        let (p, n) = get_random_point_and_normal_in_shape(
            &shape,
            || {
                let r = draws[taken.get()];
                taken.set(taken.get() + 1);
                r
            },
            || {
                asked.set(asked.get() + 1);
                dir
            },
        );
        (p, n, taken.get(), asked.get())
    }

    /// half * signed(r) + centre, worked wide and rounded once, as the x87 does.
    fn spread(half: f32, r: u32, centre: f32) -> f32 {
        (f64::from(half) * f64::from(signed(r)) + f64::from(centre)) as f32
    }

    fn a_box(axes: [Vec3; 3]) -> WorldShape {
        WorldShape::Box {
            centre: Vec3::new(10.0, 20.0, 30.0),
            half: Vec3::new(1.0, 2.0, 3.0),
            axes,
        }
    }

    /// The first draw modulo 6 is the face (-x, +x, -y, +y, -z, +z); the box takes exactly three draws, the second and the
    /// third signed as r * 2/32767 - 1.
    #[test]
    fn a_boxs_first_draw_modulo_six_picks_the_face_and_the_others_are_signed() {
        let faces = [
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        let shape = WorldShape::Box {
            centre: Vec3::ZERO,
            half: Vec3::new(1.0, 2.0, 3.0),
            axes: IDENTITY,
        };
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
            signed(16384),
            (16384.0 * crate::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32
        );
    }

    /// Faces 0 and 1: x at the centre less and plus half.x; y by the second draw, z by the third.
    #[test]
    fn a_boxs_x_faces_put_x_at_the_half_extent_and_spread_y_and_z() {
        let shape = a_box(IDENTITY);
        let (p, _, _, _) = surface(shape, &[0, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, Vec3::new(9.0, spread(2.0, 8192, 20.0), spread(3.0, 16384, 30.0)));
        let (p, _, _, _) = surface(shape, &[1, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, Vec3::new(11.0, spread(2.0, 8192, 20.0), spread(3.0, 16384, 30.0)));
    }

    /// Faces 2 and 3: y at the centre less and plus half.y; x by the second draw, z by the third.
    #[test]
    fn a_boxs_y_faces_put_y_at_the_half_extent_and_spread_x_and_z() {
        let shape = a_box(IDENTITY);
        let (p, _, _, _) = surface(shape, &[2, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, Vec3::new(spread(1.0, 8192, 10.0), 18.0, spread(3.0, 16384, 30.0)));
        let (p, _, _, _) = surface(shape, &[3, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, Vec3::new(spread(1.0, 8192, 10.0), 22.0, spread(3.0, 16384, 30.0)));
    }

    /// Faces 4 and 5: z at the centre less and plus half.z; x by the second draw, y by the third.
    #[test]
    fn a_boxs_z_faces_put_z_at_the_half_extent_and_spread_x_and_y() {
        let shape = a_box(IDENTITY);
        let (p, _, _, _) = surface(shape, &[4, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, Vec3::new(spread(1.0, 8192, 10.0), spread(2.0, 16384, 20.0), 27.0));
        let (p, _, _, _) = surface(shape, &[5, 8192, 16384], Vec3::ZERO);
        assert_eq!(p, Vec3::new(spread(1.0, 8192, 10.0), spread(2.0, 16384, 20.0), 33.0));
    }

    /// A turned box's point is the same as an unturned one's: the turn never moves it.
    #[test]
    fn a_boxs_surface_point_is_axis_aligned() {
        let turned = [
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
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
        let turned = [
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(-2.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, 2.0),
        ];
        let expected = [
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(-1.0, 0.0, 0.0),
            Vec3::new(0.0, 0.0, -1.0),
            Vec3::new(0.0, 0.0, 1.0),
        ];
        for face in 0..6u32 {
            let (_, n, _, _) = surface(a_box(turned), &[face, 0, 0], Vec3::ZERO);
            assert_eq!(n, expected[face as usize], "face {face}");
        }
    }

    /// The second and the third draw are each r * 2/32767 - 1 rounded to a float: 0 is -1, the highest draw 1 to a float's
    /// rounding, and a draw between them is the float of that sum, on a unit box about the origin the coordinate itself.
    #[test]
    fn a_boxs_second_and_third_draws_are_signed_to_a_float() {
        let shape = WorldShape::Box {
            centre: Vec3::ZERO,
            half: Vec3::new(1.0, 1.0, 1.0),
            axes: IDENTITY,
        };
        let (p, _, _, _) = surface(shape, &[1, 0, 32767], Vec3::ZERO);
        assert_eq!(p.y, -1.0);
        assert!((p.z - 1.0).abs() <= 1e-6, "{p:?}");
        let (p, _, _, _) = surface(shape, &[1, 12345, 23456], Vec3::ZERO);
        let second = (12345.0 * crate::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32;
        let third = (23456.0 * crate::random::SIGNED_UNIT_SCALE - BOX_SIGNED_SHIFT) as f32;
        assert_eq!(p, Vec3::new(1.0, second, third));
        // Not the unit draw's scale: half the way up is about 0, not about a half less 1.
        let (p, _, _, _) = surface(shape, &[1, 16384, 16384], Vec3::ZERO);
        assert!(p.y.abs() <= 1e-4 && p.z.abs() <= 1e-4, "{p:?}");
    }

    /// A box asks for no geodesic direction.
    #[test]
    fn a_boxs_surface_draws_no_direction() {
        let (_, _, _, asked) = surface(a_box(IDENTITY), &[3, 4, 5], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(asked, 0);
    }

    /// A capsule draws u, then v, then one direction: x = p0 * u + p1 * (1 - u) + dir * (v * radius). With p0 = p1 the
    /// point is x itself, so v's place shows; along a real segment, u sets where x lies.
    #[test]
    fn a_capsule_draws_u_then_v_then_a_direction() {
        let c = Vec3::new(1.0, 2.0, 3.0);
        let degenerate = WorldShape::Capsule {
            p0: c,
            p1: c,
            radius: 2.0,
        };
        let dir = Vec3::new(0.0, 0.0, 1.0);
        let (p, _, taken, asked) = surface(degenerate, &[8192, 16384], dir);
        assert_eq!((taken, asked), (2, 1));
        let (u, h) = (unit(8192), unit(16384) * 2.0);
        let x = (c * u + c * (1.0 - u)) + dir * h;
        assert_eq!(p, x);
        let shape = WorldShape::Capsule {
            p0: Vec3::ZERO,
            p1: Vec3::new(0.0, 0.0, 10.0),
            radius: 1.0,
        };
        let (p, n, _, _) = surface(shape, &[8192, 16384], Vec3::new(1.0, 0.0, 0.0));
        assert!(near(p, Vec3::new(1.0, 0.0, 10.0 * (1.0 - unit(8192)))), "{p:?}");
        assert!(near(n, Vec3::new(1.0, 0.0, 0.0)), "{n:?}");
    }

    /// A segment of no length: the point is x, the normal x less p0 normalised.
    #[test]
    fn a_capsule_of_no_length_gives_x_and_its_way_from_p0() {
        let c = Vec3::new(1.0, 2.0, 3.0);
        let shape = WorldShape::Capsule {
            p0: c,
            p1: c,
            radius: 2.0,
        };
        let (p, n, _, _) = surface(shape, &[0, 16384], Vec3::new(0.0, 0.6, 0.8));
        assert!(
            near(
                p,
                Vec3::new(1.0, 2.0 + 0.6 * unit(16384) * 2.0, 3.0 + 0.8 * unit(16384) * 2.0)
            ),
            "{p:?}"
        );
        assert!(near(n, Vec3::new(0.0, 0.6, 0.8)), "{n:?}");
    }

    /// The closest place on the segment is clamped to its ends: a draw past p1 is pushed out from p1 itself, one past p0
    /// from p0; the normal is x less that place, normalised.
    #[test]
    fn a_capsules_closest_place_is_clamped_to_its_ends() {
        let shape = WorldShape::Capsule {
            p0: Vec3::ZERO,
            p1: Vec3::new(0.0, 0.0, 10.0),
            radius: 1.0,
        };
        // u = 0: x is p1 plus the direction times h, past the end.
        let (p, n, _, _) = surface(shape, &[0, 16384], Vec3::new(0.0, 0.0, 1.0));
        let end = (10.0 * SEGMENT_PLACE_MAX) as f32;
        assert!(near(n, Vec3::new(0.0, 0.0, 1.0)), "{n:?}");
        assert!(near(p, Vec3::new(0.0, 0.0, end + 1.0)), "{p:?}");
        // u = 1: x is p0 less the direction times h, before the start.
        let (p, n, _, _) = surface(shape, &[32767, 16384], Vec3::new(0.0, 0.0, -1.0));
        assert!(near(n, Vec3::new(0.0, 0.0, -1.0)), "{n:?}");
        assert!(near(p, Vec3::new(0.0, 0.0, -1.0)), "{p:?}");
        // Past the end and off to the side: the normal leans from p1, not straight out from the axis.
        let (_, n, _, _) = surface(shape, &[0, 32767], Vec3::new(0.6, 0.0, 0.8));
        assert!(near(n, Vec3::new(0.6, 0.0, 0.8)), "{n:?}");
    }

    /// Nearer the segment than the radius, x is pushed out to the radius; at the radius or farther (a capsule of no radius
    /// puts x on its segment, 0 from it) x stays where it is.
    #[test]
    fn a_capsules_point_is_pushed_out_only_when_inside_the_radius() {
        let shape = WorldShape::Capsule {
            p0: Vec3::ZERO,
            p1: Vec3::new(0.0, 0.0, 10.0),
            radius: 2.0,
        };
        for v in [8192, 16384, 32000] {
            let (p, n, _, _) = surface(shape, &[16384, v], Vec3::new(0.0, 1.0, 0.0));
            assert!(near(p, Vec3::new(0.0, 2.0, 10.0 * (1.0 - unit(16384)))), "{p:?}");
            assert!(near(n, Vec3::new(0.0, 1.0, 0.0)), "{n:?}");
        }
        let thin = WorldShape::Capsule {
            p0: Vec3::ZERO,
            p1: Vec3::new(0.0, 0.0, 10.0),
            radius: 0.0,
        };
        let (p, n, _, _) = surface(thin, &[16384, 32767], Vec3::new(0.0, 1.0, 0.0));
        let u = unit(16384);
        assert_eq!(p, Vec3::new(0.0, 0.0, 10.0 * (1.0 - u)));
        assert_eq!(n, Vec3::new(1.0, 0.0, 0.0));
    }

    /// A sphere: one direction, no draw; the point is centre + dir * radius, the normal that point less the centre,
    /// normalised: a negative radius turns it inward.
    #[test]
    fn a_spheres_surface_point_is_its_centre_plus_the_direction_times_the_radius() {
        let shape = WorldShape::Sphere {
            centre: Vec3::new(1.0, 2.0, 3.0),
            radius: 2.0,
        };
        let (p, n, taken, asked) = surface(shape, &[], Vec3::new(0.0, 0.0, 1.0));
        assert_eq!((taken, asked), (0, 1));
        assert_eq!(p, Vec3::new(1.0, 2.0, 5.0));
        assert_eq!(n, Vec3::new(0.0, 0.0, 1.0));
        let inward = WorldShape::Sphere {
            centre: Vec3::new(1.0, 2.0, 3.0),
            radius: -2.0,
        };
        let (p, n, _, _) = surface(inward, &[], Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(p, Vec3::new(1.0, 2.0, 1.0));
        assert_eq!(n, Vec3::new(0.0, 0.0, -1.0));
    }

    /// Any other shape is the origin with the normal unit z, and draws nothing.
    #[test]
    fn another_shapes_surface_is_the_origin_facing_unit_z() {
        let (p, n, taken, asked) = surface(WorldShape::Other, &[], Vec3::new(1.0, 1.0, 1.0));
        assert_eq!((p, n, taken, asked), (Vec3::ZERO, Vec3::Z, 0, 0));
        assert_eq!(n, Vec3::new(0.0, 0.0, 1.0));
    }

    /// Every normal is `Vector3::Normalized`'s: one whose squared length is at most 1e-6 is (1, 0, 0), as a sphere of no
    /// radius and a box whose turn is too short give.
    #[test]
    fn a_too_short_normal_is_unit_x() {
        let shape = WorldShape::Sphere {
            centre: Vec3::new(4.0, 5.0, 6.0),
            radius: 0.0,
        };
        let (p, n, _, _) = surface(shape, &[], Vec3::new(0.0, 1.0, 0.0));
        assert_eq!((p, n), (Vec3::new(4.0, 5.0, 6.0), Vec3::new(1.0, 0.0, 0.0)));
        let short = crate::math::NO_DIRECTION_SQUARED.sqrt() * 0.5;
        let tiny = [
            Vec3::new(0.0, short, 0.0),
            Vec3::new(0.0, 0.0, short),
            Vec3::new(short, 0.0, 0.0),
        ];
        let (_, n, _, _) = surface(a_box(tiny), &[1, 0, 0], Vec3::ZERO);
        assert_eq!(n, Vec3::new(1.0, 0.0, 0.0));
        let (_, n, _, _) = surface(a_box(tiny), &[0, 0, 0], Vec3::ZERO);
        assert_eq!(n, Vec3::new(-1.0, 0.0, 0.0));
    }

    /// The points are in the shape's world space: about a far-off centre or segment, never at the origin.
    #[test]
    fn the_surface_point_is_in_the_shapes_world_space() {
        let sphere = WorldShape::Sphere {
            centre: Vec3::new(100.0, 200.0, 300.0),
            radius: 1.0,
        };
        let (p, _, _, _) = surface(sphere, &[], Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(p, Vec3::new(101.0, 200.0, 300.0));
        let boxed = WorldShape::Box {
            centre: Vec3::new(-50.0, 0.0, 50.0),
            half: Vec3::new(1.0, 1.0, 1.0),
            axes: IDENTITY,
        };
        let (p, _, _, _) = surface(boxed, &[5, 0, 0], Vec3::ZERO);
        assert_eq!(p, Vec3::new(-51.0, -1.0, 51.0));
        let capsule = WorldShape::Capsule {
            p0: Vec3::new(100.0, 0.0, 0.0),
            p1: Vec3::new(100.0, 0.0, 10.0),
            radius: 1.0,
        };
        let (p, _, _, _) = surface(capsule, &[16384, 100], Vec3::new(0.0, -1.0, 0.0));
        assert!(near(p, Vec3::new(100.0, -1.0, 10.0 * (1.0 - unit(16384)))), "{p:?}");
    }

    /// With the geodesic sphere's own vertices (0x00A3C9E0), a sphere's surface point is a radius from the centre with
    /// the vertex as its normal, and the vertex generator moves once a point for spheres and capsules; a box and another
    /// shape leave it where it was.
    #[test]
    fn the_geodesic_vertex_moves_once_for_spheres_and_capsules_only() {
        let table = crate::rendering::geodesic::get_geodesic_sphere();
        let mut seed = 0u32;
        let sphere = WorldShape::Sphere {
            centre: Vec3::new(5.0, 5.0, 5.0),
            radius: 3.0,
        };
        for _ in 0..8 {
            let before = seed;
            let (p, n) = get_random_point_and_normal_in_shape(&sphere, || 0, || table.random_vertex(&mut seed));
            assert_eq!(seed, before.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3));
            let d = p - Vec3::new(5.0, 5.0, 5.0);
            let r = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
            assert!((r - 3.0).abs() <= 1e-4, "{r}");
            assert!(near(n, Vec3::new(d.x / 3.0, d.y / 3.0, d.z / 3.0)), "{n:?}");
        }
        let capsule = WorldShape::Capsule {
            p0: Vec3::ZERO,
            p1: Vec3::new(0.0, 0.0, 1.0),
            radius: 0.5,
        };
        let before = seed;
        get_random_point_and_normal_in_shape(&capsule, || 100, || table.random_vertex(&mut seed));
        assert_eq!(seed, before.wrapping_mul(0x343FD).wrapping_add(0x0026_9EC3));
        let before = seed;
        get_random_point_and_normal_in_shape(&a_box(IDENTITY), || 7, || table.random_vertex(&mut seed));
        get_random_point_and_normal_in_shape(&WorldShape::Other, || 7, || table.random_vertex(&mut seed));
        assert_eq!(seed, before);
    }
}
