//! How a model node finds the physics actor that follows it (`Physics::PhysicsObject::FindActorByLooseName`, 0x008398F0,
//! which `AttachPhysicsActors` calls with the node's own name, `ObjectNode` +0x64, as it is, no case folded), and the random
//! point inside one of an actor's shapes the emitters are born at (`Physics::GetRandomPointInShape`, 0x0081CE60).

/// A shape as PhysX's world getters give the samplers: a sphere's centre and radius (`getWorldSphere`, slot +0xa4), a box's
/// centre and half extents, axis-aligned (`getGlobalPosition` +0x44, `getDimensions` +0xa0: the box's turn is not read), a
/// capsule's segment ends and radius (`getWorldCapsule`, +0xb0); any other shape (a convex, a mesh) is `Other`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WorldShape {
    Sphere { centre: [f32; 3], radius: f32 },
    Box { centre: [f32; 3], half: [f32; 3] },
    Capsule { p0: [f32; 3], p1: [f32; 3], radius: f32 },
    Other,
}

/// The box's draw's scale to [0, 2] (the double at 0x00AF7EB8, `FLD` at 0x0081CF64): 2/32767 as a float, widened.
const BOX_SIGNED_SCALE: f64 = 6.103_701_889_514_923e-5;
/// What the box's draws are centred by (`FLD1` at 0x0081CF74).
const BOX_SIGNED_SHIFT: f64 = 1.0;
/// `RandomUnitFloat`'s scale to [0, 1] (the double at 0x00AF7EB0, `FMUL` at 0x0053DF14): 1/32767 as a float, widened.
const UNIT_SCALE: f64 = 3.051_850_944_757_461_5e-5;

/// `Physics::GetRandomPointInShape` (0x0081CE60): a point inside a shape, in world space. `draw` gives the next 15 bits of
/// the generator (MSVC's `rand`): the exe draws the box from its own `s_randomSeed` (0x00C398A0) and the sphere and capsule
/// from `RandomUnitFloat`'s (0x0053DEF0, 0x00C31994); `direction` is a vertex of the geodesic sphere
/// (`GeodesicSphere::GetRandomVertex` 0x00A3C9E0), drawn only by the sphere and the capsule.
/// - A box (0x0081CF15-0x0081CFC7): three draws, the last for x and the first for z, each `r * 2/32767 - 1` rounded to a
///   float, times the half extent, plus the centre.
/// - A capsule (0x0081D020-0x0081D0C7): u, then h = a second draw times the radius; `p0 * u + p1 * (1 - u)` plus the
///   direction times h.
/// - A sphere (0x0081D109-0x0081D164): the centre plus the direction times a draw times the radius.
/// - Any other shape, and no shape (0x0081CE75, 0x0081D16F): the origin.
pub fn get_random_point_in_shape(
    shape: &WorldShape,
    mut draw: impl FnMut() -> u32,
    direction: impl FnOnce() -> [f32; 3],
) -> [f32; 3] {
    let unit = |r: u32| (f64::from(r) * UNIT_SCALE) as f32;
    match *shape {
        WorldShape::Box { centre, half } => {
            let (first, second, third) = (draw(), draw(), draw());
            let signed = |r: u32| (f64::from(r) * BOX_SIGNED_SCALE - BOX_SIGNED_SHIFT) as f32;
            let s = [signed(third), signed(second), signed(first)];
            std::array::from_fn(|i| (f64::from(s[i]) * f64::from(half[i]) + f64::from(centre[i])) as f32)
        }
        WorldShape::Capsule { p0, p1, radius } => {
            let u = unit(draw());
            let h = unit(draw()) * radius;
            let w = 1.0 - u;
            let d = direction();
            std::array::from_fn(|i| p0[i] * u + p1[i] * w + d[i] * h)
        }
        WorldShape::Sphere { centre, radius } => {
            let h = unit(draw()) * radius;
            let d = direction();
            std::array::from_fn(|i| centre[i] + d[i] * h)
        }
        WorldShape::Other => [0.0; 3],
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

#[cfg(test)]
mod tests {
    use super::*;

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
    fn sample(shape: WorldShape, draws: &[u32], dir: [f32; 3]) -> ([f32; 3], usize, usize) {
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
        (f64::from(r) * BOX_SIGNED_SCALE - BOX_SIGNED_SHIFT) as f32
    }

    fn unit(r: u32) -> f32 {
        (f64::from(r) * UNIT_SCALE) as f32
    }

    fn near(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1e-4)
    }

    /// A box is its centre plus its half extents times the draws, axis-aligned: the highest draws reach the + corner, the
    /// lowest the - corner, with nothing turned.
    #[test]
    fn a_box_is_its_centre_plus_its_half_extents_axis_aligned() {
        let shape = WorldShape::Box {
            centre: [10.0, 20.0, 30.0],
            half: [1.0, 2.0, 3.0],
        };
        let (high, _, _) = sample(shape, &[32767; 3], [0.0; 3]);
        assert!(near(high, [11.0, 22.0, 33.0]), "{high:?}");
        let (low, _, _) = sample(shape, &[0; 3], [0.0; 3]);
        assert_eq!(low, [9.0, 18.0, 27.0]);
    }

    /// The box draws three times: the third draw is x's, the second y's, the first z's.
    #[test]
    fn a_boxs_third_draw_is_x_and_its_first_is_z() {
        let shape = WorldShape::Box {
            centre: [0.0; 3],
            half: [1.0; 3],
        };
        let (p, taken, _) = sample(shape, &[0, 8192, 32767], [0.0; 3]);
        assert_eq!(taken, 3);
        assert_eq!(p, [signed(32767), signed(8192), signed(0)]);
        assert_eq!(p[2], -1.0);
        assert!(p[0] > 0.99);
    }

    /// Each signed draw is r * 2/32767 - 1 rounded to a float before the half extent scales it: -1 at 0, +1 at 32767.
    #[test]
    fn a_boxs_signed_draw_is_r_times_two_over_32767_less_one() {
        let shape = WorldShape::Box {
            centre: [0.0; 3],
            half: [4.0, 4.0, 4.0],
        };
        let (p, _, _) = sample(shape, &[1, 16384, 32767], [0.0; 3]);
        assert_eq!(p, [signed(32767) * 4.0, signed(16384) * 4.0, signed(1) * 4.0]);
        assert_eq!(signed(0), -1.0);
        assert!((signed(32767) - 1.0).abs() <= 1e-6);
        assert!((signed(16384) - 1.0 / 32767.0).abs() <= 1e-6);
    }

    /// A box asks for no geodesic direction.
    #[test]
    fn a_box_draws_no_direction() {
        let shape = WorldShape::Box {
            centre: [0.0; 3],
            half: [1.0; 3],
        };
        let (_, _, asked) = sample(shape, &[5, 6, 7], [1.0, 0.0, 0.0]);
        assert_eq!(asked, 0);
    }

    /// A capsule's first draw u weighs p0 and 1 - u weighs p1; its second, times the radius, goes along one direction.
    #[test]
    fn a_capsule_is_p0_times_u_plus_p1_times_one_less_u_plus_the_direction() {
        let shape = WorldShape::Capsule {
            p0: [0.0, 0.0, 0.0],
            p1: [0.0, 10.0, 0.0],
            radius: 2.0,
        };
        let dir = [1.0, 0.0, 0.0];
        let (at_p1, taken, asked) = sample(shape, &[0, 32767], dir);
        assert_eq!((taken, asked), (2, 1));
        assert!(near(at_p1, [2.0, 10.0, 0.0]), "{at_p1:?}");
        let (at_p0, _, _) = sample(shape, &[32767, 0], dir);
        assert!(near(at_p0, [0.0, 0.0, 0.0]), "{at_p0:?}");
        let (p, _, _) = sample(shape, &[8192, 16384], dir);
        let u = unit(8192);
        let h = unit(16384) * 2.0;
        assert_eq!(p, [h, 10.0 * (1.0 - u), 0.0]);
    }

    /// A sphere draws one unit and one direction: centre plus the direction times the unit times the radius.
    #[test]
    fn a_sphere_is_its_centre_plus_the_direction_times_a_draw_times_the_radius() {
        let shape = WorldShape::Sphere {
            centre: [1.0, 2.0, 3.0],
            radius: 4.0,
        };
        let (p, taken, asked) = sample(shape, &[16384], [0.0, 0.0, 1.0]);
        assert_eq!((taken, asked), (1, 1));
        assert_eq!(p, [1.0, 2.0, 3.0 + unit(16384) * 4.0]);
    }

    /// The unit draw is r times 1/32767: 0 at the centre, the whole radius at 32767.
    #[test]
    fn a_unit_draw_runs_from_zero_to_one_inclusive() {
        let shape = WorldShape::Sphere {
            centre: [0.0; 3],
            radius: 1.0,
        };
        let (zero, _, _) = sample(shape, &[0], [1.0, 0.0, 0.0]);
        assert_eq!(zero, [0.0; 3]);
        let (one, _, _) = sample(shape, &[32767], [1.0, 0.0, 0.0]);
        assert!((one[0] - 1.0).abs() <= 1e-6);
        assert_eq!(unit(1), (1.0f64 * UNIT_SCALE) as f32);
        assert!((unit(1) - 1.0 / 32767.0).abs() <= 1e-9);
    }

    /// Any other shape, and no shape, is the origin, with no draw and no direction.
    #[test]
    fn another_shape_is_the_origin_and_draws_nothing() {
        let (p, taken, asked) = sample(WorldShape::Other, &[], [1.0, 1.0, 1.0]);
        assert_eq!((p, taken, asked), ([0.0; 3], 0, 0));
    }

    /// The point is in the shape's world space: about a far-off centre, never at the origin.
    #[test]
    fn the_point_is_in_the_shapes_world_space() {
        let shape = WorldShape::Sphere {
            centre: [100.0, 200.0, 300.0],
            radius: 1.0,
        };
        for r in [0, 100, 20000, 32767] {
            let (p, _, _) = sample(shape, &[r], [0.0, 1.0, 0.0]);
            assert!(near([p[0], p[1], p[2]], [100.0, p[1], 300.0]) && (199.0..=201.0).contains(&p[1]));
        }
        let shape = WorldShape::Box {
            centre: [-50.0, 0.0, 50.0],
            half: [1.0; 3],
        };
        let (p, _, _) = sample(shape, &[0, 0, 0], [0.0; 3]);
        assert_eq!(p, [-51.0, -1.0, 49.0]);
    }

    /// With the geodesic sphere's own vertices as the direction (0x00A3C9E0), a sphere's point lies at the unit draw times
    /// the radius from the centre, and its generator moves once a point; a box leaves it where it was.
    #[test]
    fn the_geodesic_vertex_sets_the_spheres_distance_and_moves_once_a_point() {
        let table = crate::geodesic::get_geodesic_sphere();
        let mut seed = 0u32;
        let shape = WorldShape::Sphere {
            centre: [5.0, 5.0, 5.0],
            radius: 3.0,
        };
        for r in [1000, 16384, 32767] {
            let before = seed;
            let p = get_random_point_in_shape(&shape, || r, || table.random_vertex(&mut seed));
            assert_ne!(seed, before);
            let d = ((p[0] - 5.0).powi(2) + (p[1] - 5.0).powi(2) + (p[2] - 5.0).powi(2)).sqrt();
            assert!((d - unit(r) * 3.0).abs() <= 1e-4, "{d}");
        }
        let before = seed;
        let boxed = WorldShape::Box {
            centre: [0.0; 3],
            half: [1.0; 3],
        };
        get_random_point_in_shape(&boxed, || 7, || table.random_vertex(&mut seed));
        assert_eq!(seed, before);
    }
}
