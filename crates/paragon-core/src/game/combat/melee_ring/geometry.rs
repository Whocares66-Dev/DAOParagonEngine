use crate::game::combat::attack::reach::MELEE_REACH;
use crate::math::{Quat, Vec2, Vec3};
use crate::world::objects::shapes::touches_edge;
use crate::world::state::object::place::Place as ObjectPlace;

/// The places of a ring and the degrees of each (the table at `0x00B230F8`).
pub(super) const PLACES: usize = 40;
const STEP: f32 = 9.0;
/// The places a run has before any other is covered: place 0's own (`WidthInPlaces`' `uVar5 = 1`, 0x007CB9E0).
const RUN_CENTRE: i32 = 1;
/// The places each covered place adds to a run, one to each side (`uVar5 + 2`, 0x007CB9E0's loop).
const RUN_PER_COVERED: i32 = 2;
/// What `MeleeRing::BuildPlaces` (0x007CB400) adds to the clamped radius (0x007CB41B `FADD double [0x00AE7D70]`): the
/// double 0.10000000149011612, the float 0.1 widened, so the sum stored as a float (0x007CB424) is the float sum.
const RADIUS_PAD: f32 = 0.1;

/// The melee ring's slope limit: a place whose middle is more than this many degrees above or below the ring's centre
/// is near-only (`RefreshMeleeRing`, the double at 0x00B03BF8, compared at 0x006AC892: `|Elevation| > 60`), and a stand
/// point that steep does not fit (`MeleeRing::PointFits`, the same double compared at 0x007CB13F).
pub(super) const SLOPE_DEGREES: f32 = 60.0;

/// The least a ring's radius is before the 0.1 `BuildPlaces` adds (`MeleeRing::ClampRadius` 0x007CACE0, the float 1e-6
/// at 0x00B23120): a guard the table's rows never reach (`MeleeRing::ValidateCountIndex` 0x007CAD00 leaves the places'
/// count index at 0, the 40 of 0x00B230F8, whatever it held).
const MIN_RADIUS: f32 = 1e-6;

/// `MeleeRing::ClampRadius` (0x007CACE0): a radius below [`MIN_RADIUS`] is raised to it; one at or above it, or NaN
/// (the x87 compare's unordered result skips the store), is kept as it is.
fn clamp_radius(radius: f32) -> f32 {
    if radius < MIN_RADIUS { MIN_RADIUS } else { radius }
}

/// A ring's stored radius from its space: clamped (`ClampRadius`), then [`RADIUS_PAD`] added (`BuildPlaces` 0x007CB400,
/// 0x007CB40E..0x007CB424).
pub(super) fn ring_radius(space: f32) -> f32 {
    clamp_radius(space + MELEE_REACH) + RADIUS_PAD
}

/// A bearing in degrees clockwise from +Y, in [0, 360), as `MeleeRing::PlaceOfPoint` (0x007CAF60) takes a point's: the
/// difference made unit by `Vector3::Normalized` (0x00451A30; so a point on the centre is (1, 0, 0), a bearing of 90),
/// its `Vector3::SignedAngleBetween` (0x004D4D10) with `Vector3::UnitY`, wrapped by `MeleeRing::WrapAngle` (0x007CAD20,
/// closed at 360, which no bearing reaches: [`place_of_point`]). `PointAtRingHeight` (0x007CAF30), which sets a point's
/// z to the ring's own before the angle is taken, is the 2D difference every caller here takes.
fn bearing(dx: f32, dy: f32) -> f32 {
    wrap_angle(Vec3::new(dx, dy, 0.0).normalized().signed_angle_between(Vec3::Y))
}

/// The unit direction of a ring's vertex at `angle` degrees clockwise from +Y: `MeleeRing::BuildPlaces` (0x007CB400)
/// turns `Vector3::UnitY` by `Quaternion::FromYawPitchRoll` of the angle negated, in degrees as the ring holds its step
/// (360 over the places, +0x14), through `Quaternion::RotateVector`.
fn vertex_direction(angle: f32) -> Vec2 {
    Quat::from_yaw_pitch_roll(-angle, 0.0, 0.0).rotate(Vec3::Y).xy()
}

/// The world-space vertex `index` of a ring at `centre` with `radius`.
pub(super) fn ring_vertex(centre: Vec2, radius: f32, index: usize) -> Vec2 {
    centre + vertex_direction(index as f32 * STEP) * radius
}

/// `MeleeRing::PlaceMiddle` (0x007CB620): the middle of `place`'s chord, in the world. The place's two vertices
/// (`BuildPlaces` 0x007CB400: `place` and the next, the last place's second being vertex 0), each the unit direction
/// times the ring's stored `radius`, are each added to the ring's `centre` (`Math::Vector4f::Add` 0x00A38A20, CALL
/// 0x007CB650 and 0x007CB672), the two summed (`ADDPS` 0x007CB690) and the sum taken through `Vector3::DivideScalar` by
/// 2 (0x007CB699: times the reciprocal).
pub(super) fn place_middle(centre: Vec3, radius: f32, place: usize) -> Vec3 {
    let vertex = |i: usize| ring_vertex(centre.xy(), radius, i).extend(centre.z);
    (vertex(place) + vertex((place + 1) % PLACES)).divide_scalar(2.0)
}

/// `MeleeRing::PlaceDirection` (0x007CB6B0): the unit direction from the ring's `centre` to a place's middle
/// ([`place_middle`] 0x007CB620, with the ring's stored `radius`), the difference (`SUBPS` 0x007CB6D9) made unit by
/// `Vector3::Normalized` (0x007CB6E2).
fn place_direction(centre: Vec3, radius: f32, place: usize) -> Vec2 {
    (place_middle(centre, radius, place) - centre).normalized().xy()
}

/// `MeleeRing::PlaceFacesAway` (0x007CB700): whether `place`'s direction ([`place_direction`] 0x007CB6B0, with the
/// ring's stored `radius`) points away from `point`: the point less the ring's `centre` (`SUBPS` 0x007CB72D) made unit
/// by `Vector3::Normalized` (0x007CB736; (1, 0, 0) within a millimetre of the centre), and the two's dot product below
/// 0. The products are summed on the x87 stack unrounded, y*y' and x*x' first (0x007CB73B to 0x007CB74E), then z*z'
/// (0x007CB750 to 0x007CB758; the decompile lists them in another order), and the sum stored as a float (0x007CB75A),
/// so it is kept in `f64` here: a negative sum stays negative where float products could round it to 0. The place's
/// direction has no z (its middle is at the centre's height, 0x007CB620), so its z product is a zero. The compare
/// (`TEST AH, 0x5` then `JP` at 0x007CB76D) is true on less only; a NaN is false.
fn place_faces_away(centre: Vec3, radius: f32, place: usize, point: Vec3) -> bool {
    let [px, py, pz] = place_direction(centre, radius, place)
        .extend(0.0)
        .to_array()
        .map(f64::from);
    let [tx, ty, tz] = (point - centre).normalized().to_array().map(f64::from);
    let dot = ((py * ty + px * tx) + pz * tz) as f32;
    dot < 0.0
}

/// A full turn in degrees, the `MeleeRing::WrapAngle` range's top (the 360 passed to `Angle::Wrap`, CALL 0x007CAD3D).
pub(super) const FULL_TURN: f32 = 360.0;

/// `MeleeRing::FloorToPlace` (0x007CAE30): the place an angle in degrees falls in, `floor(degrees / 9)` (the ring's
/// degrees per place, +0x14), the quotient a float (0x007CAE3D), floored (`floor` 0x008E6110) and truncated to 64 bits
/// (0x007CAE6B), its low dword returned: 360 is place 40, left for the caller to wrap (`WrapPlaceIndex` 0x007CAFF0);
/// one not a number is the integer indefinite's low dword, 0, as the cast's own 0 is. Every caller (0x007CAFE4,
/// 0x007CB2A4, 0x007CC515) wraps the angle through `WrapAngle` first, so it is in [0, 360] or not a number: a count
/// past 64 bits, where `FISTP` stores the indefinite and the cast saturates, is not reached. The control word set to
/// truncate (0x007CAE55..0x007CAE67) and the float round trip (0x007CAE4D) change nothing of a floored float, a whole
/// number already.
pub(super) fn floor_to_place(degrees: f32) -> u32 {
    (degrees / STEP).floor() as i64 as u32
}

/// `MeleeRing::WrapPlaceIndex` (0x007CAFF0): a place index brought into the ring's 40 (+0x4C, the count of its places).
/// A negative one has the count added once (0x007CAFFB), so -1 is 39 but -41 stays -1, out of range; one past the last
/// is taken modulo the count (`IDIV` 0x007CB008), so 40 is 0 and 85 is 5. Callers bounds-check what comes back
/// (0x007CB2BF), so a still-negative index names no place.
pub(super) fn wrap_place_index(index: i32) -> i32 {
    let count = PLACES as i32;
    if index < 0 {
        index + count
    } else if index > count - 1 {
        index % count
    } else {
        index
    }
}

/// `MeleeRing::CeilToPlace` (0x007CAE80): the places an arc of `degrees` reaches into, `ceil(degrees / 9)` (the ring's
/// degrees per place, +0x14), the quotient a float (0x007CAE8D), ceiled (`ceil` 0x008E51D0) and stored to a float again
/// (0x007CAE9D, a whole number already, so unchanged), then truncated to 64 bits (`FISTP` under the control word set to
/// truncate, 0x007CAEA5..0x007CAEBB) and its low dword returned: a negative count is its two's complement, -1 is
/// 0xFFFFFFFF. A quotient not a number, or one past what 64 bits hold, is the integer indefinite (0x8000000000000000),
/// whose low dword is 0.
pub(super) fn ceil_to_place(degrees: f32) -> u32 {
    /// 2^63, the first magnitude a 64-bit `FISTP` cannot hold.
    const TWO_POW_63: f32 = 9_223_372_036_854_775_808.0;
    let q = (degrees / STEP).ceil();
    if q.is_nan() || q >= TWO_POW_63 || q < -TWO_POW_63 {
        return 0;
    }
    q as i64 as u32
}

/// `MeleeRing::ArcLength` (0x007CAD50): the degrees clockwise from `start` to `end`. Where the end is below the start
/// (0x007CAD64..0x007CAD6B) it is `(360 - start) + end`, summed wider than a float and rounded to one once
/// (0x007CAD6D..0x007CAD75); else, equal ends, an end above, or either not a number (the unordered compare jumps too),
/// it is `end - start` as a float (0x007CAD60), so equal ends are no arc and 0 to 360 is a whole turn.
pub(super) fn arc_length(start: f32, end: f32) -> f32 {
    if end < start {
        ((f64::from(FULL_TURN) - f64::from(start)) + f64::from(end)) as f32
    } else {
        end - start
    }
}

/// `MeleeRing::WrapAngle` (0x007CAD20) over `Angle::Wrap(v, 0, 360)` (CALL 0x007CAD3D): 360 is added while the angle is
/// below 0 and taken off while it is above 360, so the range is closed, [0, 360]: an angle of 360, or a positive
/// multiple of it, stays 360 (not 0), which makes a full arc of 360 degrees a span of 360. Each turn is added or taken
/// off as a float, one at a time, as `Angle::Wrap` stores it (0x004EDD93, 0x004EDDC8); an angle not a number is kept
/// (0x004EDD8B, 0x004EDDBB).
pub(super) fn wrap_angle(angle: f32) -> f32 {
    crate::math::angle::wrap_degrees(angle, 0.0, FULL_TURN)
}

/// The bearing of a creature's facing (clockwise from +Y, like the places), from -180 to 180: `SignedAngleBetween`
/// (0x004D4D10) of its orientation vector (+0x130) and `Vector3::UnitY`, as `RefreshMeleeRing` (0x006AC510, the call at
/// 0x006AC5BF) hands it to `MarkDisabledArc` (0x007CB240) and `GetCreaturesInMeleeRing` (0x006712F0) adds it,
/// unwrapped. Its size is `AngleBetweenUnit` (0x004D4B80), acos of the 3-D dot not normalized, so acos(y): the yaw only
/// for a horizontal unit vector; a tilted or short one is another angle, and (0, 0, 0) is +90 (DAOLib
/// dev/TURN_BASED.md, "The angle's sign"). The places wrap the sum of it and an arc's end once (`WrapAngle`
/// 0x007CAD20); a facing wrapped to 0..360 first would round twice.
pub fn ring_facing(o: &ObjectPlace) -> f32 {
    o.orientation.signed_angle_between(Vec3::Y)
}

/// The stand radius `MeleeRing::Claim` (0x007CC2B0) works from: the ring's stored radius less 0.1 (`FSUB double
/// [0x00AE7D70]` at 0x007CC2FE, the double [`RADIUS_PAD`] widens to), plus the attacker's personal space, plus its ring
/// offset, summed on the x87 stack and stored as a float once (0x007CC313).
pub(super) fn stand_radius(radius: f32, space: f32, offset: f32) -> f32 {
    ((f64::from(radius) - f64::from(RADIUS_PAD)) + f64::from(space) + f64::from(offset)) as f32
}

/// The places each side of the one under a creature of width `space` that its run takes on a ring whose stand radius is
/// `den` ([`stand_radius`]): the m of the run's 1 + 2m (`0x007CB9E0`). The run is free as a whole in `claim_in_ring`
/// (`MeleeRing::RunFree` `0x007CB010`: places c+k and c-k free for k up to half the run, with the place itself).
pub(super) fn run_half(centre: Vec3, radius: f32, space: f32, den: f32) -> i32 {
    // The width `MeleeRing::Claim` passes (0x007CC317..0x007CC320): the ring's radius over the stored stand radius,
    // times the personal space, unrounded on the x87 stack and stored as a float.
    let width = (f64::from(radius) / f64::from(den) * f64::from(space)) as f32;
    // The run is 1 + 2m places (`uVar3 - 1 >> 1` of the claim's marking loop).
    (width_in_places(centre, radius, width) as i32 - RUN_CENTRE) / RUN_PER_COVERED
}

/// `MeleeRing::WidthInPlaces` (0x007CB9E0): a run of places, 1 + 2 per further place whose triangle a circle of `width`
/// about the ring's point on place 0 covers (`PlaceCoveredByCircle` 0x007CB790, called at 0x007CBA65,
/// [`place_covered_by_circle`]), from place 1 up to the first that it does not (0x007CBA6C) or the last (0x007CBA77).
/// The point is the ring's stored `radius` times `PlaceDirection` (0x007CB6B0) of place 0, each product rounded to a
/// float (0x007CBA2B to 0x007CBA3B), added to the ring's `centre` (`ADDPS` 0x007CBA44): the ring where it stands, not
/// at the origin.
fn width_in_places(centre: Vec3, radius: f32, width: f32) -> u32 {
    let point = place_direction(centre, radius, 0) * radius + centre.xy();
    let mut count = RUN_CENTRE as u32;
    for place in 1..PLACES {
        if !place_covered_by_circle(centre.xy(), radius, place, point, width) {
            return count;
        }
        count += RUN_PER_COVERED as u32;
    }
    count
}

/// `MeleeRing::PlaceCoveredByCircle` (0x007CB790): the circle of `width` about `point` meets an edge of the triangle of
/// the ring's centre and the place's two vertices, or the point lies in that triangle. The vertices are the ring's own
/// (`BuildPlaces` 0x007CB400: `place` and the next, the last place's second being vertex 0), each the unit direction
/// times the ring's stored `radius`, added to the `centre` (`Math::Vector4f::Add` 0x00A38A20, CALL 0x007CB7BC and
/// 0x007CB7DE). The edges are tried in turn, centre to the first vertex, the first to the second, the second back to
/// the centre (`Geometry::SegmentMeetsCircle` 0x004EB240, CALL 0x007CB7F4, 0x007CB81C and 0x007CB836,
/// [`touches_edge`]), then the triangle (`Geometry::PointInTriangle` 0x004EB070, CALL 0x007CB84E,
/// [`point_in_triangle`]).
fn place_covered_by_circle(centre: Vec2, radius: f32, place: usize, point: Vec2, width: f32) -> bool {
    let (e0, e1) = (
        ring_vertex(centre, radius, place),
        ring_vertex(centre, radius, (place + 1) % PLACES),
    );
    let (c, q) = (centre.extend(0.0), point.extend(0.0));
    [
        (c, e0.extend(0.0)),
        (e0.extend(0.0), e1.extend(0.0)),
        (e1.extend(0.0), c),
    ]
    .iter()
    .any(|&(a, b)| touches_edge(a, b, q, width))
        || point_in_triangle(point, centre, e0, e1)
}

/// The share of the span from the attacker to the stand radius that `MeleeRing::StandPoint` steps inward by
/// (`s_standPointStepFraction`, the float at `0x00C111D4`, 0x007CBB3C; DAOLib dev/TURN_BASED.md, "Melee ring: bodies,
/// the stand point's retry").
const STAND_POINT_STEP_FRACTION: f32 = 0.1;
/// The least step `MeleeRing::StandPoint` takes inward (`s_standPointMinStep`, the float at `0x00C111D8`, 0x007CBB44),
/// a floor on [`STAND_POINT_STEP_FRACTION`]'s share.
const STAND_POINT_MIN_STEP: f32 = 0.01;

/// `MeleeRing::StandPoint` (0x007CBA90): the point a place of the ring is stood on. It tries the point at `far` along
/// place `place`'s direction from the centre ([`place_direction`], `MeleeRing::PlaceDirection` 0x007CB6B0) with
/// [`point_fits`]; where that does not fit and `near_ok` is set, it steps inward by max([`STAND_POINT_STEP_FRACTION`] *
/// (far - near), [`STAND_POINT_MIN_STEP`]) from far - step, trying each radius while it is over `near` (0x007CBB73 and
/// 0x007CBBD6, `TEST AH, 0x41`: r <= near stops). Answers the first point that fits.
pub(super) fn stand_point(
    centre: Vec3,
    radius: f32,
    place: usize,
    near: f32,
    far: f32,
    near_ok: bool,
    fits: &dyn Fn(Vec2) -> Option<f32>,
) -> Option<Vec3> {
    let direction = place_direction(centre, radius, place);
    let at = |r: f32| point_fits(centre, centre.xy() + direction * r, fits);
    if let Some(point) = at(far) {
        return Some(point);
    }
    if !near_ok {
        return None;
    }
    // The share is taken on the x87 stack, the difference and product unrounded (0x007CBB3A, 0x007CBB42), and compared
    // with the floor before it is stored as a float (0x007CBB4A, 0x007CBB5B): the floor unless it is below the share,
    // so a share that is not a number gives the floor.
    let share = f64::from(STAND_POINT_STEP_FRACTION) * (f64::from(far) - f64::from(near));
    let step = if f64::from(STAND_POINT_MIN_STEP) < share {
        share as f32
    } else {
        STAND_POINT_MIN_STEP
    };
    let mut r = far - step;
    while r > near {
        if let Some(point) = at(r) {
            return Some(point);
        }
        r -= step;
    }
    None
}

/// `MeleeRing::PointFits` (0x007CB0E0) of a point on the ring whose centre is `centre`: the point takes the height of
/// the walk grid's cell under it (`GetCellHeight`, CALL 0x007CB103, stored at 0x007CB10E); it fits where the elevation
/// of `Vector3::Normalized` of the point less the centre (0x004EE5A0, CALL 0x007CB12D) is at most 60 degrees in size
/// (0x007CB13F against the double at 0x00B03BF8, `TEST AH, 0x41` at 0x007CB147) and the grid's circle about it is clear
/// (`CircleClear`, CALL 0x007CB15E). `fits` is the host's cell height where the circle is clear. Answers the point with
/// that height.
fn point_fits(centre: Vec3, p: Vec2, fits: &dyn Fn(Vec2) -> Option<f32>) -> Option<Vec3> {
    let z = fits(p)?;
    let Vec3 { x: cx, y: cy, z: cz } = centre;
    // `Vector3::Normalized` (0x00451A30) gives (1, 0, 0), level, for a vector within a millimetre.
    let slope = Vec3::new(p.x - cx, p.y - cy, z - cz).normalized().elevation();
    (slope.abs() <= SLOPE_DEGREES).then_some(Vec3::new(p.x, p.y, z))
}

/// `Geometry::PointInTriangle` (0x004EB070), in x and y: `u.cross(v) = u.x v.y - u.y v.x` and the point is in when
/// `(p - a).cross(b - a)`, `(p - b).cross(c - b)` and `(p - c).cross(a - c)` are all at least 0 (the edges count as
/// inside; only one winding can hold a point). The ring's places run clockwise from +Y, so centre, vertex, next vertex
/// is the winding that does. Only a product below 0 is outside: a product that is not a number passes each test
/// (0x004EB0A3 `TEST AH, 0x41` and 0x004EB0D1, 0x004EB0F4 `JNP` all take unordered as at least 0). The products stay on
/// the x87 stack unrounded: f64 here. Also `WalkGrid::triangle_clear`'s test (`Pathfinding::Grid::TriangleClear`
/// 0x00A471E0, 0x00A47353).
pub fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d = |x: f32, y: f32| f64::from(x) - f64::from(y);
    let cross = |o: Vec2, u: Vec2, v: Vec2| d(p.x, o.x) * d(v.y, u.y) - d(v.x, u.x) * d(p.y, o.y);
    let holds = |x: f64| x >= 0.0 || x.is_nan();
    holds(cross(a, a, b)) && holds(cross(b, b, c)) && holds(cross(c, c, a))
}

/// `MeleeRing::PlaceOfPoint` (0x007CAF60): the place under a point's [`bearing`] from the ring's centre, the point at
/// the ring's height (every caller levels it first, `PointAtRingHeight` 0x007CAF30), floored to its place
/// (`FloorToPlace` 0x007CAE30). `WrapAngle` is closed at 360, but no bearing gets there: the least angle below 0 that
/// `SignedAngleBetween` gives is acos of the float under 1, about -0.02 degrees, and 360 added to it is a float under
/// 360; so the place is one of the 40. Where the attacker's place starts a claim (`Claim` 0x007CC2B0) and a body's run
/// starts (0x007CC870, 0x007CC730).
pub(super) fn place_of_point(centre: Vec2, at: Vec2) -> u32 {
    floor_to_place(bearing(at.x - centre.x, at.y - centre.y))
}

/// The places a body at `point` covers (`MeleeRing::PlacesCoveredBy` `0x007CC730`), `point` as `MarkPerceivedBody`
/// (0x007CC870, [`Ring::mark_perceived_body`]) hands it, already put on the radius where it lay inside: none unless the
/// point is, in x and y, within the ring's stored radius plus `width` (its PersonalSpace) of the ring's centre, the
/// bound included (`0x004EB340`); else the place under its bearing and the ones up and down from it, each way until a
/// place is turned away by `0x007CB700` (normalize(the place's middle, `0x007CB620`: the mean of its two vertices)
/// against normalize(the point less the ring's centre): a negative dot product) or by `0x007CB790` (not covered: the
/// body's circle, `width` about the point, meets none of the edges of the triangle of the ring's centre and the place's
/// two vertices, `0x004EB240`: an end strictly inside the circle or the nearest point within the segment at most
/// `width` away, and the point is not inside that triangle, `point_in_triangle`). Each way also stops at a near-only
/// place (+9); the place under the bearing is taken whatever it is. The walk has no cap: with every place covered it
/// lists up to 2n - 1 places, repeats and all. The places in the walk's order: the place under the bearing, the up run,
/// then the down run.
pub(super) fn body_places(
    centre: Vec2,
    radius: f32,
    point: Vec2,
    width: f32,
    near: &[bool; PLACES],
    mut mark: impl FnMut(usize),
) -> i32 {
    // `PlacesCoveredBy` tests the point it is given (0x007CC74A), the one `MarkPerceivedBody` has put on the radius or
    // left where it stands (0x007CC9F5), against the ring's stored radius plus the body's width (0x004EB340).
    if !point.within_radius(width, centre, radius) {
        return 0;
    }
    // `PlaceOfPoint` (0x007CAF60) of the point the walk is given.
    let c = place_of_point(centre, point) as i32;
    let n = PLACES as i32;
    // `PlaceFacesAway` (0x007CB700) of the point at the ring's height, then `PlaceCoveredBy` (0x007CB790).
    let turned_away = |p| {
        place_faces_away(centre.extend(0.0), radius, p, point.extend(0.0))
            || !place_covered_by_circle(centre, radius, p, point, width)
    };
    // The place under the bearing, then the up run, then the down run, each appended (`push_back` 0x007CC7B3 and
    // 0x007CC851). `WrapPlaceIndex` (0x007CAFF0): c is in [0, 40], so c ± k (k < 40) is within one wrap of the ring.
    mark(wrap_place_index(c) as usize);
    let mut count = 1;
    for dir in [1, -1] {
        for k in 1..n {
            let p = wrap_place_index(c + dir * k) as usize;
            if near[p] || turned_away(p) {
                break;
            }
            mark(p);
            count += 1;
        }
    }
    count
}
