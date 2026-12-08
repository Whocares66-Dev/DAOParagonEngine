//! 2D polygon point-in-polygon tests shared by world triggers, audio reverb regions, and music triggers.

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
