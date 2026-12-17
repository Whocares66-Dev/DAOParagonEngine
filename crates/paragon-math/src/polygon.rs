//! 2D polygon point-in-polygon tests shared by world triggers, audio reverb regions, and music triggers, and the
//! triangle test of the melee ring and the walk grid.

use crate::math::Vec2;

/// Whether a point is inside a trigger's outline (`CCTrigger::ContainsPoint` 0x00799130): the count of the outline's
/// edges above the point, a ray along +y at the point's x, is odd. A trigger's height is not looked at. Each edge runs
/// from vertex i to the next (the last to the first). The arithmetic is single precision, as the exe stores each
/// intermediate (`FSTP float`).
pub fn contains_point(p: Vec2, outline: &[Vec2]) -> bool {
    let mut count = 0u32;
    for (&cur, &next) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        // A vertical edge is passed over (0x0079918E, FUCOMPP of the two x with JNP to 0x007992DD).
        if cur.x != next.x {
            // The edge's y at the point's x (0x007991A6 to 0x007991BA).
            let slope = (next.y - cur.y) / (next.x - cur.x);
            let y_at_px = cur.y - slope * (cur.x - p.x);
            // Only an edge the point lies below counts (0x007991D3: JP past it for py >= yint).
            if p.y < y_at_px {
                let dx = (next.x - cur.x).abs();
                let dy = (next.y - cur.y).abs();
                if dx >= dy {
                    // The x range, half open at the end the edge runs to (0x00799299, 0x007992A5, 0x007992BD,
                    // 0x007992CD).
                    if cur.x < next.x {
                        if cur.x <= p.x && next.x > p.x {
                            count += 1;
                        }
                    } else if next.x < cur.x && next.x < p.x && cur.x >= p.x {
                        count += 1;
                    }
                } else if cur.y < next.y {
                    // The y range of a steep edge running up (0x00799236, 0x00799240 to 0x007992A5).
                    if cur.y <= y_at_px && next.y > y_at_px {
                        count += 1;
                    }
                } else if next.y < cur.y && next.y < y_at_px && cur.y >= y_at_px {
                    // Running down (0x00799253, 0x00799264, 0x00799271).
                    count += 1;
                }
            }
        }
        // The extra count when the point is level with the next vertex's x (0x007992EA, 0x007992FA, 0x0079930A).
        if p.x == next.x && (p.y < next.y || p.y <= cur.y) {
            count += 1;
        }
    }
    count & 1 == 1
}

/// `Geometry::PointInTriangle` (0x004EB070), in x and y: `u.cross(v) = u.x v.y - u.y v.x` and the point is in when
/// `(p - a).cross(b - a)`, `(p - b).cross(c - b)` and `(p - c).cross(a - c)` are all at least 0 (the edges count as
/// inside; only one winding can hold a point). The melee ring's places run clockwise from +Y, so centre, vertex, next
/// vertex is the winding that does. Only a product below 0 is outside: a product that is not a number passes each test
/// (0x004EB0A3 `TEST AH, 0x41` and 0x004EB0D1, 0x004EB0F4 `JNP` all take unordered as at least 0). The products stay on
/// the x87 stack unrounded: f64 here. Also the walk grid's `TriangleClear` test (`Pathfinding::Grid::TriangleClear`
/// 0x00A471E0, 0x00A47353).
pub fn point_in_triangle(p: Vec2, a: Vec2, b: Vec2, c: Vec2) -> bool {
    let d = |x: f32, y: f32| f64::from(x) - f64::from(y);
    let cross = |o: Vec2, u: Vec2, v: Vec2| d(p.x, o.x) * d(v.y, u.y) - d(v.x, u.x) * d(p.y, o.y);
    let holds = |x: f64| x >= 0.0 || x.is_nan();
    holds(cross(a, a, b)) && holds(cross(b, b, c)) && holds(cross(c, c, a))
}
