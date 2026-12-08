use crate::math::{Vec2, Vec3};
pub use paragon_math::polygon::contains_point;

/// Whether a point is inside a polygon by the angles it subtends (`Geometry::PointInPolygon2D` 0x004EB100): the angles
/// between the vectors from the point to each pair of successive vertices (the last to the first) are summed, and the
/// point is inside when the sum reaches pi or is NaN (an unordered compare). The angles are unsigned (acos), so the sum
/// is the angle round the point for a point inside a convex polygon (2 pi) and twice the polygon's width as seen from
/// outside it (below pi only for a point far enough away: one close outside is taken for inside). Under three vertices:
/// outside. Its only caller is `CCPlaceable::Covers` 0x0074DC40 (0x0074DF66); a trigger's outline is tested by the
/// crossing rule, [`contains_point`].
pub fn point_in_polygon_2d(point: Vec2, polygon: &[Vec2]) -> bool {
    if polygon.len() < 3 {
        return false;
    }
    let sum: f32 = polygon
        .iter()
        .zip(polygon.iter().cycle().skip(1))
        .map(|(a, b)| {
            Vec3::new(a.x - point.x, a.y - point.y, 0.0).angle_between_radians(Vec3::new(
                b.x - point.x,
                b.y - point.y,
                0.0,
            ))
        })
        .sum();
    // FCOMP of the float |sum| with the double at 0x00AF14C8, then TEST AH, 0x5 / JNP (0x004EB218 to 0x004EB223): only
    // a sum below it is outside, so a NaN sum (unordered) is inside.
    f64::from(sum.abs()).partial_cmp(&POINT_IN_POLYGON_HALF_TURN) != Some(std::cmp::Ordering::Less)
}

/// The double holding pi's float (0x00AF14C8) that [`point_in_polygon_2d`] compares the summed angles with
/// (0x004EB218).
pub(super) const POINT_IN_POLYGON_HALF_TURN: f64 = 3.141_592_741_012_573_2;
