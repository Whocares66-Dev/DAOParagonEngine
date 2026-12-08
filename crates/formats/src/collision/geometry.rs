//! Geometric primitives for capsule overlap and sweep queries.

use super::{Capsule, Point, SweepHit, Triangle};

pub(super) fn minus(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn plus(a: Point, b: Point) -> Point {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn times(a: Point, s: f32) -> Point {
    [a[0] * s, a[1] * s, a[2] * s]
}

pub(super) fn dot(a: Point, b: Point) -> f32 {
    (a[0] * b[0]) + (a[1] * b[1]) + (a[2] * b[2])
}

fn cross(a: Point, b: Point) -> Point {
    [
        (a[1] * b[2]) - (a[2] * b[1]),
        (a[2] * b[0]) - (a[0] * b[2]),
        (a[0] * b[1]) - (a[1] * b[0]),
    ]
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn squared_distance(a: Point, b: Point) -> f32 {
    let d = minus(a, b);
    dot(d, d)
}

#[derive(Clone, Copy)]
struct Closest {
    squared: f32,
    on_shape: Point,
    on_segment: Point,
}

fn between(on_segment: Point, on_shape: Point) -> Closest {
    Closest {
        squared: squared_distance(on_segment, on_shape),
        on_shape,
        on_segment,
    }
}

fn nearer(one: Closest, other: Closest) -> Closest {
    if other.squared < one.squared { other } else { one }
}

fn ray_meets_triangle(t: Triangle, origin: Point, direction: Point, least: f32, most: f32) -> Option<f32> {
    let e1 = minus(t.b, t.a);
    let e2 = minus(t.c, t.a);
    let p = cross(direction, e2);
    let det = dot(e1, p);
    if det.abs() < 1e-12 {
        return None;
    }
    let inv = 1.0 / det;
    let from = minus(origin, t.a);
    let u = dot(from, p) * inv;
    if !(0.0..=1.0).contains(&u) {
        return None;
    }
    let q = cross(from, e1);
    let v = dot(direction, q) * inv;
    if v < 0.0 || u + v > 1.0 {
        return None;
    }
    let distance = dot(e2, q) * inv;
    if distance <= least || distance >= most {
        return None;
    }
    Some(distance)
}

fn segments_closest(p1: Point, q1: Point, p2: Point, q2: Point) -> Closest {
    const NONE: f32 = 1e-12;
    let d1 = minus(q1, p1);
    let d2 = minus(q2, p2);
    let r = minus(p1, p2);
    let a = dot(d1, d1);
    let e = dot(d2, d2);
    let f = dot(d2, r);
    let mut s = 0.0f32;
    let mut t = 0.0f32;
    if a <= NONE && e > NONE {
        t = clamp01(f / e);
    } else if a > NONE {
        let c = dot(d1, r);
        if e <= NONE {
            s = clamp01(-c / a);
        } else {
            let b = dot(d1, d2);
            let denominator = (a * e) - (b * b);
            s = if denominator > 0.0 {
                clamp01(((b * f) - (c * e)) / denominator)
            } else {
                0.0
            };
            t = ((b * s) + f) / e;
            if t < 0.0 {
                t = 0.0;
                s = clamp01(-c / a);
            } else if t > 1.0 {
                t = 1.0;
                s = clamp01((b - c) / a);
            }
        }
    }
    between(plus(p1, times(d1, s)), plus(p2, times(d2, t)))
}

fn nearest_on_triangle(p: Point, t: Triangle) -> Point {
    let ab = minus(t.b, t.a);
    let ac = minus(t.c, t.a);
    let ap = minus(p, t.a);
    let d1 = dot(ab, ap);
    let d2 = dot(ac, ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return t.a;
    }
    let bp = minus(p, t.b);
    let d3 = dot(ab, bp);
    let d4 = dot(ac, bp);
    if d3 >= 0.0 && d4 <= d3 {
        return t.b;
    }
    let vc = (d1 * d4) - (d3 * d2);
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        return plus(t.a, times(ab, d1 / (d1 - d3)));
    }
    let cp = minus(p, t.c);
    let d5 = dot(ab, cp);
    let d6 = dot(ac, cp);
    if d6 >= 0.0 && d5 <= d6 {
        return t.c;
    }
    let vb = (d5 * d2) - (d1 * d6);
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        return plus(t.a, times(ac, d2 / (d2 - d6)));
    }
    let va = (d3 * d6) - (d5 * d4);
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        return plus(t.b, times(minus(t.c, t.b), (d4 - d3) / ((d4 - d3) + (d5 - d6))));
    }
    let denominator = 1.0 / (va + vb + vc);
    plus(t.a, plus(times(ab, vb * denominator), times(ac, vc * denominator)))
}

fn segment_enters_box(p0: Point, p1: Point, low: Point, high: Point) -> Option<f32> {
    let d = minus(p1, p0);
    let mut enter = 0.0f32;
    let mut leave = 1.0f32;
    for axis in 0..3 {
        if d[axis].abs() < 1e-12 {
            if p0[axis] < low[axis] || p0[axis] > high[axis] {
                return None;
            }
            continue;
        }
        let mut near = (low[axis] - p0[axis]) / d[axis];
        let mut far = (high[axis] - p0[axis]) / d[axis];
        if near > far {
            std::mem::swap(&mut near, &mut far);
        }
        enter = enter.max(near);
        leave = leave.min(far);
        if enter > leave {
            return None;
        }
    }
    Some(enter)
}

fn clamp_to_box(p: Point, low: Point, high: Point) -> Point {
    [
        p[0].clamp(low[0], high[0]),
        p[1].clamp(low[1], high[1]),
        p[2].clamp(low[2], high[2]),
    ]
}

fn segment_to_triangle(p0: Point, p1: Point, triangle: Triangle) -> Closest {
    let direction = minus(p1, p0);
    if let Some(distance) = ray_meets_triangle(triangle, p0, direction, 0.0, 1.0) {
        let at = plus(p0, times(direction, distance));
        return Closest {
            squared: 0.0,
            on_shape: at,
            on_segment: at,
        };
    }
    let mut best = between(p0, nearest_on_triangle(p0, triangle));
    best = nearer(best, between(p1, nearest_on_triangle(p1, triangle)));
    best = nearer(best, segments_closest(p0, p1, triangle.a, triangle.b));
    best = nearer(best, segments_closest(p0, p1, triangle.b, triangle.c));
    nearer(best, segments_closest(p0, p1, triangle.c, triangle.a))
}

fn segment_to_box(p0: Point, p1: Point, high: Point) -> Closest {
    let low = [-high[0], -high[1], -high[2]];
    if let Some(entry) = segment_enters_box(p0, p1, low, high) {
        let at = plus(p0, times(minus(p1, p0), entry));
        return Closest {
            squared: 0.0,
            on_shape: at,
            on_segment: at,
        };
    }
    let mut best = between(p0, clamp_to_box(p0, low, high));
    best = nearer(best, between(p1, clamp_to_box(p1, low, high)));
    let corner = |i: usize| -> Point {
        [
            if i & 1 != 0 { high[0] } else { low[0] },
            if i & 2 != 0 { high[1] } else { low[1] },
            if i & 4 != 0 { high[2] } else { low[2] },
        ]
    };
    for i in 0..8 {
        for bit in [1usize, 2, 4] {
            if i & bit == 0 {
                best = nearer(best, segments_closest(p0, p1, corner(i), corner(i | bit)));
            }
        }
    }
    best
}

pub(super) fn overlaps_capsule_triangle(capsule: Capsule, triangle: Triangle) -> bool {
    segment_to_triangle(capsule.p0, capsule.p1, triangle).squared <= capsule.radius * capsule.radius
}

pub(super) fn overlaps_capsule_capsule(capsule: Capsule, other: Capsule) -> bool {
    let reach = capsule.radius + other.radius;
    segments_closest(capsule.p0, capsule.p1, other.p0, other.p1).squared <= reach * reach
}

pub(super) fn overlaps_capsule_box(capsule: Capsule, half_extents: Point) -> bool {
    segment_to_box(capsule.p0, capsule.p1, half_extents).squared <= capsule.radius * capsule.radius
}

/// Separating axis test of a triangle and an axis-aligned box (Akenine-Moller). Touching counts as meeting.
pub(super) fn overlaps_triangle_box(triangle: Triangle, centre: Point, half_extents: Point) -> bool {
    if half_extents[0] < 0.0 || half_extents[1] < 0.0 || half_extents[2] < 0.0 {
        return false;
    }
    let v = [
        minus(triangle.a, centre),
        minus(triangle.b, centre),
        minus(triangle.c, centre),
    ];
    let parts = |axis: Point| -> bool {
        let p0 = dot(v[0], axis);
        let p1 = dot(v[1], axis);
        let p2 = dot(v[2], axis);
        let reach =
            (half_extents[0] * axis[0].abs()) + (half_extents[1] * axis[1].abs()) + (half_extents[2] * axis[2].abs());
        p0.min(p1).min(p2) > reach || p0.max(p1).max(p2) < -reach
    };
    let box_axes = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let edges = [minus(v[1], v[0]), minus(v[2], v[1]), minus(v[0], v[2])];
    if box_axes.iter().copied().any(parts) || parts(cross(edges[0], edges[1])) {
        return false;
    }
    for axis in box_axes {
        for edge in edges {
            if parts(cross(axis, edge)) {
                return false;
            }
        }
    }
    true
}

fn normal_against(motion: Point) -> Point {
    let length = dot(motion, motion).sqrt();
    if length < 1e-6 {
        return [0.0, 0.0, 1.0];
    }
    times(motion, -1.0 / length)
}

fn hit_at(t: f32, starts_inside: bool, closest: Closest, shape_radius: f32, motion: Point) -> SweepHit {
    let away = minus(closest.on_segment, closest.on_shape);
    let length = dot(away, away).sqrt();
    let normal = if length > 1e-6 {
        times(away, 1.0 / length)
    } else {
        normal_against(motion)
    };
    SweepHit {
        t,
        point: plus(closest.on_shape, times(normal, shape_radius)),
        normal,
        starts_inside,
    }
}

fn sweep_against(
    capsule: Capsule,
    motion: Point,
    shape_radius: f32,
    nearest: impl Fn(Point, Point) -> Closest,
) -> Option<SweepHit> {
    const SEARCH_STEPS: usize = 60;
    const GOLDEN: f32 = 0.618_034;

    let reach = capsule.radius + shape_radius;
    let most = reach * reach;
    let at = |t: f32| -> Closest {
        let step = times(motion, t);
        nearest(plus(capsule.p0, step), plus(capsule.p1, step))
    };
    let start = at(0.0);
    if start.squared <= most {
        return Some(hit_at(0.0, true, start, shape_radius, motion));
    }
    let mut low = 0.0f32;
    let mut high = 1.0f32;
    let mut x1 = high - (GOLDEN * (high - low));
    let mut x2 = low + (GOLDEN * (high - low));
    let mut f1 = at(x1).squared;
    let mut f2 = at(x2).squared;
    for _ in 0..SEARCH_STEPS {
        if f1 < f2 {
            high = x2;
            x2 = x1;
            f2 = f1;
            x1 = high - (GOLDEN * (high - low));
            f1 = at(x1).squared;
        } else {
            low = x1;
            x1 = x2;
            f1 = f2;
            x2 = low + (GOLDEN * (high - low));
            f2 = at(x2).squared;
        }
    }
    let mut t_least = (low + high) * 0.5;
    let mut least_squared = at(t_least).squared;
    let at_end = at(1.0).squared;
    if at_end <= least_squared {
        t_least = 1.0;
        least_squared = at_end;
    }
    if least_squared > most {
        return None;
    }
    low = 0.0;
    high = t_least;
    for _ in 0..SEARCH_STEPS {
        let middle = (low + high) * 0.5;
        if at(middle).squared <= most {
            high = middle;
        } else {
            low = middle;
        }
    }
    Some(hit_at(high, false, at(high), shape_radius, motion))
}

pub(super) fn sweep_capsule_triangle(capsule: Capsule, motion: Point, triangle: Triangle) -> Option<SweepHit> {
    // Cheap bounds rejection first.
    for axis in 0..3 {
        let end0 = capsule.p0[axis] + motion[axis];
        let end1 = capsule.p1[axis] + motion[axis];
        let sweep_low = capsule.p0[axis].min(capsule.p1[axis]).min(end0).min(end1) - capsule.radius;
        let sweep_high = capsule.p0[axis].max(capsule.p1[axis]).max(end0).max(end1) + capsule.radius;
        let tri_low = triangle.a[axis].min(triangle.b[axis]).min(triangle.c[axis]);
        let tri_high = triangle.a[axis].max(triangle.b[axis]).max(triangle.c[axis]);
        if sweep_low > tri_high || sweep_high < tri_low {
            return None;
        }
    }
    sweep_against(capsule, motion, 0.0, |p0, p1| segment_to_triangle(p0, p1, triangle))
}

pub(super) fn sweep_capsule_capsule(capsule: Capsule, motion: Point, other: Capsule) -> Option<SweepHit> {
    sweep_against(capsule, motion, other.radius, |p0, p1| {
        segments_closest(p0, p1, other.p0, other.p1)
    })
}

pub(super) fn sweep_capsule_box(capsule: Capsule, motion: Point, half_extents: Point) -> Option<SweepHit> {
    sweep_against(capsule, motion, 0.0, |p0, p1| segment_to_box(p0, p1, half_extents))
}
