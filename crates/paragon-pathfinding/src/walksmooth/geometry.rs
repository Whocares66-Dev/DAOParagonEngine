use paragon_math::math::Vec3;

/// The octile run's tolerance in metres (the double at 0x00AE7FE8).
pub const TOLERANCE: f32 = 0.25;

/// `Pathfinding::Distance2D` (0x00A4BF00): the length from `a` to `b` in x and y. Legs equal within
/// [`paragon_math::math::TOLERANCE`] (the double at 0x00AE09B0, added to and taken off a leg at 0x00A4BF6F) give the
/// diagonal `dx * sqrt(2)` (sqrt of the double 2.0 at 0x00AE7108, kept as a float); a leg within it of nothing gives
/// the other leg; otherwise the float square root of the squares, each leg widened to a double and the sum `y² + x²`
/// stored as a float.
pub fn distance_2d(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
    // `lo - tol <= hi <= lo + tol`, false for a NaN as the exe's unordered compares fall through
    // (0x00A4BF82-0x00A4BFE9).
    let near = |lo: f32, hi: f32| {
        let (lo, hi) = (f64::from(lo), f64::from(hi));
        hi <= lo + paragon_math::math::TOLERANCE && lo - paragon_math::math::TOLERANCE <= hi
    };
    if near(dx, dy) {
        dx * std::f32::consts::SQRT_2
    } else if near(dx, 0.0) {
        dy
    } else if near(dy, 0.0) {
        dx
    } else {
        let (x, y) = (f64::from(dx), f64::from(dy));
        ((y * y + x * x) as f32).sqrt()
    }
}

/// `Pathfinding::OctileDistance2D` (0x00A4C090): the longer leg and the shorter one at sqrt(2).
pub fn octile(a: Vec3, b: Vec3) -> f32 {
    let (dx, dy) = ((a.x - b.x).abs(), (a.y - b.y).abs());
    dx.max(dy) - dx.min(dy) + dx.min(dy) * std::f32::consts::SQRT_2
}

/// `Pathfinding::IsFartherThan2D` (0x00A4C020): the points more than `tolerance` apart in x and y.
pub fn far(a: Vec3, b: Vec3, tolerance: f32) -> bool {
    a.xy().distance_squared(b.xy()) > tolerance * tolerance
}

/// `Pathfinding::IsObtuseTurn` (0x00A4BB00): the turn at `b` is obtuse, the squares of the sides a-b and b-c together
/// strictly under the square of a-c, in x and y.
pub(super) fn is_obtuse_turn(a: Vec3, b: Vec3, c: Vec3) -> bool {
    let sq = |p: Vec3, q: Vec3| p.xy().distance_squared(q.xy());
    sq(a, b) + sq(b, c) < sq(a, c)
}
