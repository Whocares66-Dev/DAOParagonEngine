//! The objects in a shape: GetObjectsInShape over the location's area's x list and FilterObjectsInShape over an array,
//! a sphere or a cone measured on the ground with each object's personal space, as `FilterOrGetObjectsInShape`
//! (0x00670EB0) and the geometry it calls (`Geometry::InCone2D` 0x004EB3B0, `SegmentMeetsCircle` 0x004EB240,
//! `FootOnSegment` 0x004EAF10) answer a script.

use super::*;
use crate::scripting::value::OBJECT_INVALID;

/// A cone's apex in these tests.
const APEX: Vec3 = Vec3::ZERO;
/// Along +y: the engine angle 0, north.
const NORTH: Vec3 = Vec3::new(0.0, 1.0, 0.0);
/// The cone most rows ask: 60 degrees wide, 10 long.
const WIDTH: f32 = 60.0;
const LENGTH: f32 = 10.0;

/// The point `metres` from the apex at `degrees` from north, counterclockwise (the engine's angle).
fn bearing_at(degrees: f32, metres: f32) -> Vec3 {
    let (s, c) = degrees.to_radians().sin_cos();
    Vec3::new(-metres * s, metres * c, 0.0)
}

/// What stands at a row's place: a placeable (no personal space), a creature whose appearance has no PerSpace row (the
/// default [`crate::game::combat::attack::reach::APPEARANCE_RADIUS`]), or a creature of that PerSpace.
#[derive(Clone, Copy, Debug)]
enum Body {
    Placeable,
    Unlisted,
    Space(f32),
}

/// One object of a row, put at its place in `area`.
fn put(w: &mut World, area: u32, at: Vec3, body: Body) -> u32 {
    match body {
        Body::Placeable => object(w, area, ObjectType::Placeable, "p", at),
        Body::Unlisted => creature(w, area, "c", at),
        Body::Space(s) => spaced(w, area, at, s),
    }
}

/// When a script asks GetObjectsInShape, the area shall immediately answer, as an object array, the objects in the shape
/// from the location's area's list in its x order, equal x the latest entered first. [`FilterOrGetObjectsInShape`
/// 0x00670EB0: the list +0x690, `GetAreaById` 0x00671040; the x list's insert 0x00682450]
#[test]
fn get_objects_in_shape_walks_the_locations_area_in_x_order() {
    #[derive(Clone, Copy)]
    enum Asked {
        TheArea,
        Another,
        NoArea,
        AnObject,
    }
    struct Case {
        name: &'static str,
        asked: Asked,
        /// Indices into (three at x 3, one at x 1, two at x 2, one later at x 1, away in the other area).
        found: &'static [usize],
    }
    let rows = [
        Case {
            name: "the area's list in x order, equal x the latest first",
            asked: Asked::TheArea,
            found: &[3, 1, 2, 0],
        },
        Case {
            name: "another area: its own objects alone",
            asked: Asked::Another,
            found: &[4],
        },
        Case {
            name: "no area: an empty array",
            asked: Asked::NoArea,
            found: &[],
        },
        Case {
            name: "an object's id for the area: an empty array",
            asked: Asked::AnObject,
            found: &[],
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let other = area(&mut w, "other");
        let os = [
            object(&mut w, here, ObjectType::Placeable, "three", Vec3::new(3.0, 0.0, 0.0)),
            object(&mut w, here, ObjectType::Placeable, "one", Vec3::new(1.0, 0.0, 0.0)),
            object(&mut w, here, ObjectType::Placeable, "two", Vec3::new(2.0, 0.0, 0.0)),
            object(
                &mut w,
                here,
                ObjectType::Placeable,
                "one later",
                Vec3::new(1.0, 1.0, 0.0),
            ),
            object(&mut w, other, ObjectType::Placeable, "away", Vec3::ZERO),
        ];
        let at = match row.asked {
            Asked::TheArea => here,
            Asked::Another => other,
            Asked::NoArea => OBJECT_INVALID,
            Asked::AnObject => os[0],
        };
        let want: Vec<u32> = row.found.iter().map(|&i| os[i]).collect();
        assert_eq!(
            in_shape_asked(&mut w, None, &sphere(at, Vec3::ZERO, 10.0)),
            want,
            "{}",
            row.name
        );
    }
}

/// When a script asks FilterObjectsInShape, the area shall immediately answer the array's objects in the shape in the
/// array's order with its repeats, whatever area each is in, an id of nothing left out. [`FilterOrGetObjectsInShape`
/// 0x00670EB0: the array walked, `GetObjectById` 0x006710B5, the location's area not asked]
#[test]
fn filter_objects_in_shape_keeps_the_arrays_order_and_repeats() {
    #[derive(Clone, Copy)]
    enum Among {
        Here,
        Elsewhere,
        Nothing,
    }
    struct Case {
        name: &'static str,
        among: &'static [Among],
        found: &'static [Among],
    }
    use Among::{Elsewhere, Here, Nothing};
    let rows = [
        Case {
            name: "two areas, the array's order and repeats",
            among: &[Elsewhere, Here, Elsewhere],
            found: &[Elsewhere, Here, Elsewhere],
        },
        Case {
            name: "an id of nothing left out",
            among: &[Here, Nothing, Here],
            found: &[Here, Here],
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let other = area(&mut w, "other");
        let a = object(&mut w, here, ObjectType::Placeable, "a", Vec3::new(1.0, 0.0, 0.0));
        let b = object(&mut w, other, ObjectType::Placeable, "b", Vec3::new(-1.0, 0.0, 0.0));
        let nothing = gone(&mut w, here);
        let id = |m: &Among| match m {
            Here => a,
            Elsewhere => b,
            Nothing => nothing,
        };
        let among: Vec<u32> = row.among.iter().map(id).collect();
        let want: Vec<u32> = row.found.iter().map(id).collect();
        let shape = sphere(OBJECT_INVALID, Vec3::ZERO, 10.0);
        assert_eq!(in_shape_asked(&mut w, Some(&among), &shape), want, "{}", row.name);
    }
}

/// The area shall never keep in a shape an object that is not active, or active with its deactivation pending, of the
/// location's area or of an array. [`FilterOrGetObjectsInShape` 0x00670EB0: slot 0x6C at 0x006710CD,
/// `CCObject::IsActive` 0x00699FA0]
#[test]
fn a_shape_never_keeps_an_inactive_object() {
    struct Case {
        name: &'static str,
        from_an_array: bool,
    }
    let rows = [
        Case {
            name: "the area's list",
            from_an_array: false,
        },
        Case {
            name: "an array",
            from_an_array: true,
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let on = object(&mut w, here, ObjectType::Placeable, "on", Vec3::ZERO);
        let off = object(&mut w, here, ObjectType::Placeable, "off", Vec3::new(1.0, 0.0, 0.0));
        let going = object(&mut w, here, ObjectType::Placeable, "going", Vec3::new(2.0, 0.0, 0.0));
        active_byte(&mut w, off, false);
        deactivation_pending(&mut w, going);
        let all = [on, off, going];
        let among = row.from_an_array.then_some(&all[..]);
        assert_eq!(
            in_shape_asked(&mut w, among, &sphere(here, Vec3::ZERO, 10.0)),
            [on],
            "{}",
            row.name
        );
    }
}

/// When a shape is asked with a type mask, the area shall immediately keep only the objects whose type's bit is in the
/// mask. [`FilterOrGetObjectsInShape` 0x00670EB0: `IsOfTypeMask` 0x006710DE]
#[test]
fn a_shape_keeps_the_types_of_its_mask() {
    struct Case {
        name: &'static str,
        mask: i32,
        /// Indices into (a placeable at x 0, a creature at x 1).
        found: &'static [usize],
    }
    let rows = [
        Case {
            name: "placeables",
            mask: PLACEABLE_BIT,
            found: &[0],
        },
        Case {
            name: "creatures",
            mask: CREATURE_BIT,
            found: &[1],
        },
        Case {
            name: "both, in x order",
            mask: PLACEABLE_BIT | CREATURE_BIT,
            found: &[0, 1],
        },
        Case {
            name: "items: none here",
            mask: ITEM_BIT,
            found: &[],
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let os = [
            object(&mut w, here, ObjectType::Placeable, "p", Vec3::ZERO),
            creature(&mut w, here, "c", Vec3::new(1.0, 0.0, 0.0)),
        ];
        let shape = Shape {
            mask: row.mask,
            ..sphere(here, Vec3::ZERO, 10.0)
        };
        let want: Vec<u32> = row.found.iter().map(|&i| os[i]).collect();
        assert_eq!(in_shape_asked(&mut w, None, &shape), want, "{}", row.name);
    }
}

/// If bExcludeDead is not 0, then the area shall immediately leave out of a shape every object at or below 0 health: a
/// dead creature, a placeable with no health, an item. [`FilterOrGetObjectsInShape` 0x00670EB0; `ForScript_IsDead`
/// 0x00695300]
#[test]
fn excluding_the_dead_leaves_out_whatever_has_no_health() {
    struct Case {
        name: &'static str,
        exclude_dead: bool,
        /// Indices into (a dead creature, a living one, a placeable of no health, one of 5, an item), in x order.
        found: &'static [usize],
    }
    let rows = [
        Case {
            name: "excluded: the living alone",
            exclude_dead: true,
            found: &[1, 3],
        },
        Case {
            name: "kept: every one",
            exclude_dead: false,
            found: &[0, 1, 2, 3, 4],
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let os = [
            creature(&mut w, here, "dead", Vec3::ZERO),
            creature(&mut w, here, "living", Vec3::new(1.0, 0.0, 0.0)),
            object(&mut w, here, ObjectType::Placeable, "broken", Vec3::new(2.0, 0.0, 0.0)),
            object(&mut w, here, ObjectType::Placeable, "whole", Vec3::new(3.0, 0.0, 0.0)),
            object(&mut w, here, ObjectType::Item, "item", Vec3::new(4.0, 0.0, 0.0)),
        ];
        dead_or_alive(&mut w, os[0], true);
        dead_or_alive(&mut w, os[1], false);
        placeable_health(&mut w, os[3], 5);
        let shape = Shape {
            exclude_dead: row.exclude_dead,
            ..sphere(here, Vec3::ZERO, 10.0)
        };
        let want: Vec<u32> = row.found.iter().map(|&i| os[i]).collect();
        assert_eq!(in_shape_asked(&mut w, None, &shape), want, "{}", row.name);
    }
}

/// When a sphere is asked, the area shall immediately keep each object whose personal space's circle comes within fA of
/// the location's position, measured in x and y alone, the bound kept. [`Vec2::WithinRadius` 0x004EB340 at 0x00671101; the space slot 0x9C at 0x006711AC, `CCCreature::PersonalSpace` 0x006A21A0]
#[test]
fn a_sphere_keeps_what_its_radius_and_the_objects_space_reach() {
    struct Case {
        name: &'static str,
        at: Vec3,
        body: Body,
        kept: bool,
    }
    let rows = [
        Case {
            name: "a placeable on the bound",
            at: Vec3::new(5.0, 0.0, 0.0),
            body: Body::Placeable,
            kept: true,
        },
        Case {
            name: "a placeable just past it",
            at: Vec3::new(5.1, 0.0, 0.0),
            body: Body::Placeable,
            kept: false,
        },
        Case {
            name: "a placeable high above",
            at: Vec3::new(0.0, 3.0, 40.0),
            body: Body::Placeable,
            kept: true,
        },
        Case {
            name: "a creature past it by less than the default space",
            at: Vec3::new(0.0, 5.3, 0.0),
            body: Body::Unlisted,
            kept: true,
        },
        Case {
            name: "a space of 0.35 reaching it",
            at: Vec3::new(0.0, 5.3, 0.0),
            body: Body::Space(0.35),
            kept: true,
        },
        Case {
            name: "a space of 0.35 short of it",
            at: Vec3::new(0.0, 5.4, 0.0),
            body: Body::Space(0.35),
            kept: false,
        },
        Case {
            name: "a creature high above, by its space",
            at: Vec3::new(0.0, 5.0, 40.0),
            body: Body::Space(0.1),
            kept: true,
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let o = put(&mut w, here, row.at, row.body);
        let want = if row.kept { vec![o] } else { vec![] };
        assert_eq!(
            in_shape_asked(&mut w, None, &sphere(here, Vec3::ZERO, 5.0)),
            want,
            "{}",
            row.name
        );
    }
}

/// If a cone's width fA is below 0, above 180 or NaN, then the area shall immediately keep nothing in it; a width of 0
/// or 180 holds. [`Geometry::InCone2D` 0x004EB3B0: 0x004EB3C9, 0x004EB3DD; the widest, the float at 0x00AF14D0]
#[test]
fn a_cone_of_a_width_outside_0_to_180_keeps_nothing() {
    struct Case {
        name: &'static str,
        width: f32,
        kept: bool,
    }
    let rows = [
        Case {
            name: "below 0",
            width: -1.0,
            kept: false,
        },
        Case {
            name: "above 180",
            width: 181.0,
            kept: false,
        },
        Case {
            name: "wider still",
            width: 200.0,
            kept: false,
        },
        Case {
            name: "NaN",
            width: f32::NAN,
            kept: false,
        },
        Case {
            name: "0",
            width: 0.0,
            kept: true,
        },
        Case {
            name: "180",
            width: 180.0,
            kept: true,
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let ahead = put(&mut w, here, Vec3::new(0.0, 5.0, 0.0), Body::Placeable);
        let want = if row.kept { vec![ahead] } else { vec![] };
        let shape = cone(here, APEX, Along::Vector(NORTH), row.width, LENGTH);
        assert_eq!(in_shape_asked(&mut w, None, &shape), want, "{}", row.name);
    }
}

/// When a cone is asked, the area shall immediately keep no object whose personal space's circle is not within fB of the
/// apex on the ground, the bound kept. [`Geometry::InCone2D` 0x004EB3B0: the reach at 0x004EB3F9]
#[test]
fn a_cone_reaches_its_length_and_the_objects_space() {
    struct Case {
        name: &'static str,
        at: Vec3,
        body: Body,
        width: f32,
        length: f32,
        kept: bool,
    }
    let rows = [
        Case {
            name: "the length and the space, the bound kept",
            at: Vec3::new(0.0, 10.5, 0.0),
            body: Body::Space(0.5),
            width: WIDTH,
            length: LENGTH,
            kept: true,
        },
        Case {
            name: "past them",
            at: Vec3::new(0.0, 10.6, 0.0),
            body: Body::Space(0.5),
            width: WIDTH,
            length: LENGTH,
            kept: false,
        },
        Case {
            name: "far ahead of a short cone",
            at: Vec3::new(0.0, 11.0, 0.0),
            body: Body::Placeable,
            width: 10.0,
            length: LENGTH,
            kept: false,
        },
        Case {
            name: "far ahead of a long narrow cone",
            at: Vec3::new(0.0, 11.0, 0.0),
            body: Body::Placeable,
            width: 10.0,
            length: 60.0,
            kept: true,
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let o = put(&mut w, here, row.at, row.body);
        let want = if row.kept { vec![o] } else { vec![] };
        let shape = cone(here, APEX, Along::Vector(NORTH), row.width, row.length);
        assert_eq!(in_shape_asked(&mut w, None, &shape), want, "{}", row.name);
    }
}

/// When a cone is asked, the area shall immediately keep an object whose centre lies strictly between the edges at fA/2
/// either side of the bearing of the location's vector. [`Geometry::InCone2D` 0x004EB3B0: `ToAngle` at 0x004EB40A, the
/// cross products 0x004EB4B6..0x004EB517; a location's vector from its facing, `FromAngle` 0x004EAE30]
#[test]
fn a_cone_keeps_a_centre_between_its_edges_along_the_locations_bearing() {
    struct Case {
        name: &'static str,
        along: Along,
        width: f32,
        at: Vec3,
        kept: bool,
    }
    let north = Along::Vector(NORTH);
    let rows = [
        Case {
            name: "straight ahead",
            along: north,
            width: WIDTH,
            at: bearing_at(0.0, 5.0),
            kept: true,
        },
        Case {
            name: "20 to the left",
            along: north,
            width: WIDTH,
            at: bearing_at(20.0, 5.0),
            kept: true,
        },
        Case {
            name: "20 to the right",
            along: north,
            width: WIDTH,
            at: bearing_at(-20.0, 5.0),
            kept: true,
        },
        Case {
            name: "40 to the left",
            along: north,
            width: WIDTH,
            at: bearing_at(40.0, 5.0),
            kept: false,
        },
        Case {
            name: "40 to the right",
            along: north,
            width: WIDTH,
            at: bearing_at(-40.0, 5.0),
            kept: false,
        },
        Case {
            name: "a vector along +x: ahead",
            along: Along::Vector(Vec3::new(1.0, 0.0, 0.0)),
            width: WIDTH,
            at: Vec3::new(5.0, 0.0, 0.0),
            kept: true,
        },
        Case {
            name: "a vector along +x: north is aside",
            along: Along::Vector(Vec3::new(1.0, 0.0, 0.0)),
            width: WIDTH,
            at: Vec3::new(0.0, 5.0, 0.0),
            kept: false,
        },
        Case {
            name: "a long vector bears as a unit one",
            along: Along::Vector(Vec3::new(3.0, 0.0, 0.0)),
            width: WIDTH,
            at: Vec3::new(5.0, 0.0, 0.0),
            kept: true,
        },
        Case {
            name: "a tilted vector bears by its ground part",
            along: Along::Vector(Vec3::new(0.0, 7.0, 2.0)),
            width: WIDTH,
            at: Vec3::new(0.0, 5.0, 0.0),
            kept: true,
        },
        Case {
            name: "a zero vector bears north",
            along: Along::Vector(Vec3::ZERO),
            width: WIDTH,
            at: Vec3::new(0.0, 5.0, 0.0),
            kept: true,
        },
        Case {
            name: "a zero vector: south is behind",
            along: Along::Vector(Vec3::ZERO),
            width: WIDTH,
            at: Vec3::new(0.0, -5.0, 0.0),
            kept: false,
        },
        Case {
            name: "a vector along -y bears south",
            along: Along::Vector(Vec3::new(0.0, -2.0, 0.0)),
            width: WIDTH,
            at: Vec3::new(0.0, -5.0, 0.0),
            kept: true,
        },
        Case {
            name: "facing 90 bears west",
            along: Along::Facing(90.0),
            width: WIDTH,
            at: Vec3::new(-5.0, 0.0, 0.0),
            kept: true,
        },
        Case {
            name: "facing 90: east is behind",
            along: Along::Facing(90.0),
            width: WIDTH,
            at: Vec3::new(5.0, 0.0, 0.0),
            kept: false,
        },
        Case {
            name: "facing 180 bears south",
            along: Along::Facing(180.0),
            width: WIDTH,
            at: Vec3::new(0.0, -4.0, 0.0),
            kept: true,
        },
        Case {
            name: "the widest: ahead on the right",
            along: north,
            width: 180.0,
            at: Vec3::new(9.0, 1.0, 0.0),
            kept: true,
        },
        Case {
            name: "the widest: ahead on the left",
            along: north,
            width: 180.0,
            at: Vec3::new(-9.0, 1.0, 0.0),
            kept: true,
        },
        Case {
            name: "the widest: just behind",
            along: north,
            width: 180.0,
            at: Vec3::new(9.0, -1.0, 0.0),
            kept: false,
        },
        Case {
            name: "the widest: straight behind",
            along: north,
            width: 180.0,
            at: Vec3::new(0.0, -5.0, 0.0),
            kept: false,
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let o = put(&mut w, here, row.at, Body::Placeable);
        let want = if row.kept { vec![o] } else { vec![] };
        let shape = cone(here, APEX, row.along, row.width, LENGTH);
        assert_eq!(in_shape_asked(&mut w, None, &shape), want, "{}", row.name);
    }
}

/// If an object's centre is not strictly between a cone's edges, then the area shall immediately keep it only if its
/// circle holds an edge's end strictly inside or meets the edge within its radius. [`InCone2D` 0x004EB3B0 at 0x004EB531,
/// 0x004EB54B; `SegmentMeetsCircle` 0x004EB240: `<` at 0x004EB2C1, 0x004EB2D4, the foot 0x004EB30A; `FootOnSegment`
/// 0x004EAF10]
#[test]
fn a_cone_keeps_an_object_outside_its_edges_only_by_its_space_meeting_one() {
    struct Case {
        name: &'static str,
        width: f32,
        at: Vec3,
        body: Body,
        kept: bool,
    }
    let beside = bearing_at(32.0, 5.0);
    let rows = [
        Case {
            name: "2 degrees outside, a space of 0.2 meets the edge",
            width: WIDTH,
            at: beside,
            body: Body::Space(0.2),
            kept: true,
        },
        Case {
            name: "2 degrees outside, a space of 0.1 falls short",
            width: WIDTH,
            at: beside,
            body: Body::Space(0.1),
            kept: false,
        },
        Case {
            name: "2 degrees outside, no space",
            width: WIDTH,
            at: beside,
            body: Body::Placeable,
            kept: false,
        },
        Case {
            name: "on a line of no width, no space",
            width: 0.0,
            at: Vec3::new(0.0, 5.0, 0.0),
            body: Body::Placeable,
            kept: true,
        },
        Case {
            name: "on its far end, no space",
            width: 0.0,
            at: Vec3::new(0.0, 10.0, 0.0),
            body: Body::Placeable,
            kept: true,
        },
        Case {
            name: "1 beside the line, no space",
            width: 0.0,
            at: Vec3::new(1.0, 5.0, 0.0),
            body: Body::Placeable,
            kept: false,
        },
        Case {
            name: "1 beside the line, a space of 0.5",
            width: 0.0,
            at: Vec3::new(1.0, 5.0, 0.0),
            body: Body::Space(0.5),
            kept: false,
        },
        Case {
            name: "1 beside the line, a space of 1: a tangent meets",
            width: 0.0,
            at: Vec3::new(1.0, 5.0, 0.0),
            body: Body::Space(1.0),
            kept: true,
        },
        Case {
            name: "behind the apex, the apex inside the space",
            width: WIDTH,
            at: Vec3::new(0.0, -0.3, 0.0),
            body: Body::Space(0.35),
            kept: true,
        },
        Case {
            name: "behind the apex, the apex on the circle",
            width: WIDTH,
            at: Vec3::new(0.0, -0.35, 0.0),
            body: Body::Space(0.35),
            kept: false,
        },
        Case {
            name: "behind the apex, past the space",
            width: WIDTH,
            at: Vec3::new(0.0, -0.5, 0.0),
            body: Body::Space(0.35),
            kept: false,
        },
        Case {
            name: "at the apex, no space",
            width: WIDTH,
            at: APEX,
            body: Body::Placeable,
            kept: true,
        },
        Case {
            name: "2 degrees outside, a NaN space",
            width: WIDTH,
            at: beside,
            body: Body::Space(f32::NAN),
            kept: false,
        },
        Case {
            name: "a NaN place",
            width: WIDTH,
            at: Vec3::new(f32::NAN, 5.0, 0.0),
            body: Body::Space(0.5),
            kept: false,
        },
    ];
    for row in rows {
        let (mut w, here) = empty_area();
        let o = put(&mut w, here, row.at, row.body);
        let want = if row.kept { vec![o] } else { vec![] };
        let shape = cone(here, APEX, Along::Vector(NORTH), row.width, LENGTH);
        assert_eq!(in_shape_asked(&mut w, None, &shape), want, "{}", row.name);
    }
}

/// When a cone is asked, the area shall immediately leave an object's height out of it unless the height is infinite,
/// when only a centre between the edges keeps the object. [`InCone2D` 0x004EB3B0; the edges at the apex's height, the
/// dot product's z in `FootOnSegment` 0x004EAF10 at 0x004EAF7F]
#[test]
fn a_cone_reads_an_objects_height_only_when_infinite() {
    struct Case {
        name: &'static str,
        at: Vec3,
        body: Body,
        kept: bool,
    }
    let beside = bearing_at(32.0, 5.0);
    let rows = [
        Case {
            name: "beside an edge, 40 up, by its space",
            at: Vec3::new(beside.x, beside.y, 40.0),
            body: Body::Space(0.35),
            kept: true,
        },
        Case {
            name: "beside an edge, infinitely high",
            at: Vec3::new(beside.x, beside.y, f32::INFINITY),
            body: Body::Space(0.35),
            kept: false,
        },
        Case {
            name: "between the edges, infinitely high",
            at: Vec3::new(0.0, 5.0, f32::INFINITY),
            body: Body::Placeable,
            kept: true,
        },
    ];
    for apex_z in [0.0, -3.0] {
        for row in &rows {
            let (mut w, here) = empty_area();
            let o = put(&mut w, here, row.at, row.body);
            let want = if row.kept { vec![o] } else { vec![] };
            let shape = cone(here, Vec3::new(0.0, 0.0, apex_z), Along::Vector(NORTH), WIDTH, LENGTH);
            assert_eq!(
                in_shape_asked(&mut w, None, &shape),
                want,
                "{} (apex at {apex_z})",
                row.name
            );
        }
    }
}

/// If the shape asked is neither a sphere nor a cone, then the area shall immediately keep nothing. [`FilterOrGetObjectsInShape`
/// 0x00670EB0, the shape's test at 0x00671101]
#[test]
fn a_shape_neither_sphere_nor_cone_keeps_nothing() {
    for shape in [0, 3] {
        let (mut w, here) = empty_area();
        put(&mut w, here, Vec3::ZERO, Body::Placeable);
        let asked = Shape {
            shape,
            a: 10.0,
            b: 10.0,
            c: 10.0,
            ..sphere(here, Vec3::ZERO, 10.0)
        };
        assert_eq!(in_shape_asked(&mut w, None, &asked), [], "shape {shape}");
    }
}

/// The area shall never read a shape's fC: a sphere or a cone keeps the same objects whatever fC is.
/// [`FilterOrGetObjectsInShape` 0x00670EB0: fC popped and handed to neither test]
#[test]
fn a_shapes_fc_is_never_read() {
    for c in [0.0, -1.0, 1000.0] {
        let (mut w, here) = empty_area();
        let west = put(&mut w, here, Vec3::new(-3.0, 0.0, 0.0), Body::Placeable);
        let ball = Shape {
            c,
            ..sphere(here, Vec3::ZERO, WIDTH)
        };
        let fan = Shape {
            c,
            ..cone(here, APEX, Along::Facing(90.0), WIDTH, LENGTH)
        };
        assert_eq!(in_shape_asked(&mut w, None, &ball), [west], "sphere, fC {c}");
        assert_eq!(in_shape_asked(&mut w, None, &fan), [west], "cone, fC {c}");
    }
}
