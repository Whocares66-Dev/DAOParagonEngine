use super::{list_structs, slot_float};
use crate::gff4;
use crate::plot::slot_byte;

pub(super) const CURVE_BASE: u32 = 5350;
pub(super) const CURVE_VERTICES: u32 = 5351;
pub(super) const CURVE_TRANSITIONS: u32 = 5352;
pub(super) const VERTEX_TIME: u32 = 5370;
pub(super) const VERTEX_VALUE: u32 = 5371;
pub(super) const TRANSITION_KIND: u32 = 5380;
pub(super) const TRANSITION_CONTROL1: u32 = 5381;
pub(super) const TRANSITION_CONTROL2: u32 = 5382;

/// A transition's kinds as `Curve::ValueAt` (0x007D2440) reads them: a cubic Bezier whose two controls are absolute
/// (time, value) points, a straight line, and the first vertex's value held to the next. Any other is the curve's base.
pub const BEZIER: u8 = 0;
pub const LINEAR: u8 = 1;
pub const STEP: u8 = 2;

/// A value an action moves over time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Curve {
    /// 5350: the value with no vertices.
    pub base: f32,
    /// 5351: its keys, on the cutscene's clock.
    pub vertices: Vec<Vertex>,
    /// 5352: how it goes from each vertex to the next, the i-th from vertex i.
    pub transitions: Vec<Transition>,
}

/// A curve's key, or a transition's control: a time and a value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vertex {
    /// 5370 (`Curve::GetVertexTime` 0x007D02C0); 0 where it names none.
    pub time: f32,
    /// 5371 (`GetVertexValue` 0x007D0310).
    pub value: f32,
}

/// How a curve goes from one vertex to the next.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Transition {
    /// 5380: [`BEZIER`], [`LINEAR`] or [`STEP`]; [`BEZIER`] where it names none.
    pub kind: u8,
    /// 5381, 5382: a Bezier's controls.
    pub control1: Vertex,
    pub control2: Vertex,
}

impl Curve {
    /// A curve as `Curve::Curve` (0x007D2350) and its readers read it.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Self {
        Self {
            base: slot_float(bytes, s, CURVE_BASE).unwrap_or(0.0),
            vertices: list_structs(s.list(CURVE_VERTICES).as_ref())
                .map(|v| Vertex::of(bytes, &v))
                .collect(),
            transitions: list_structs(s.list(CURVE_TRANSITIONS).as_ref())
                .map(|t| Transition {
                    kind: slot_byte(bytes, &t, TRANSITION_KIND).unwrap_or(BEZIER),
                    control1: t.child(TRANSITION_CONTROL1).map_or_default(|c| Vertex::of(bytes, &c)),
                    control2: t.child(TRANSITION_CONTROL2).map_or_default(|c| Vertex::of(bytes, &c)),
                })
                .collect(),
        }
    }
}

impl Vertex {
    /// A vertex as `GetVertexTime` and `GetVertexValue` read one.
    fn of(bytes: &[u8], s: &gff4::Struct<'_>) -> Self {
        Self {
            time: slot_float(bytes, s, VERTEX_TIME).unwrap_or(0.0),
            value: slot_float(bytes, s, VERTEX_VALUE).unwrap_or(0.0),
        }
    }
}

/// A list of curves.
pub(super) fn curves(bytes: &[u8], s: &gff4::Struct<'_>, label: u32) -> Vec<Curve> {
    list_structs(s.list(label).as_ref())
        .map(|c| Curve::of(bytes, &c))
        .collect()
}
