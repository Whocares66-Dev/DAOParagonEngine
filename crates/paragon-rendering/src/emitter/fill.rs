//! An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age map, its corners by
//! its axes, and the particle pools' budget (`ParticleVertexPool`) the quads are asked of. The app writes the quads
//! into its mesh.

mod age_map;
mod budget;
mod ribbon;
mod sprite;

#[cfg(test)]
mod age_map_tests;
#[cfg(test)]
mod budget_tests;
#[cfg(test)]
mod ribbon_tests;
#[cfg(test)]
mod sprite_tests;
#[cfg(test)]
mod test_support;

use super::blueprint::{Emitter, NodeKind};
use super::sim::EmitterSim;
use paragon_math::math::Vec3;

pub use age_map::{Colour, evaluate_age_map, prepare_age_map};
pub(super) use age_map::{saturated, times};
pub use budget::{MOST_QUADS_A_DRAW, POOL_QUADS, QuadBudget};
pub use ribbon::ribbon_quads;
pub(super) use ribbon::ribbon_quads_capped;
pub(super) use sprite::sprite_quads_and_bounds;
pub use sprite::{LEAST_BOX_PAD, fill_bounds, sprite_quads};

/// A vertex of the engine's 32-byte particle vertex: place, TEXCOORD0 (u, v, frame, alternate), colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub at: Vec3,
    pub texcoord: [f32; 4],
    pub colour: Colour,
}

/// A quad of the fill: its four corners, and its axes. A sprite's are the particle's own, as the 68-byte fill
/// (0x00550D80, 0x00551990) hands them to `SetParticleVertexTangent` (0x005506B0), which copies them raw into each of
/// the four vertices: `across` axis A (+0x40) the TANGENT (+0x38), `along` axis B (+0x50) the BINORMAL (+0x2C), and
/// `normal` the particle's normal (+0x60) the NORMAL (+0x20). A ribbon's (the 32-byte vertex alone, 0x00585234, which
/// carries none) are its half-width and its joint's velocity, and no normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub corners: [Corner; 4],
    pub across: Vec3,
    pub along: Vec3,
    pub normal: Option<Vec3>,
}

/// What a ribbon's fill (`ObjectNodeEmitterSpriteLinked::Fill` 0x005850E0) reads of its frame beyond a sprite's.
#[derive(Clone, Copy, Debug)]
pub struct LinkedFill {
    /// The emitter's own opacity (+0x4E0), without the distance fade (+0x4F4).
    pub emitter_opacity: f32,
    /// Whether the emitter's object was seen this frame (its flag 0x20, 0x0058513F).
    pub seen: bool,
    /// The object's frame delta (`Object::GetFrameDelta` 0x005502D0, called at 0x005851E1).
    pub frame_delta: f32,
}

/// Runs the fill gate, pool allocation, and ribbon flipbook advance, returning the number of granted quads.
pub(super) fn grant_quads(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    tangents: bool,
    linked: LinkedFill,
    budget: &mut QuadBudget,
) -> Option<usize> {
    let ribbon = sim.kind == NodeKind::Ribbon;
    // 0 against the opacity, `FCOMP`'s C0 tested alone: 0 or less leaves, and an unordered NaN (C0 set) goes on.
    let no_opacity = linked.emitter_opacity <= 0.0;
    if ribbon && (no_opacity || !linked.seen) {
        return None;
    }
    if sim.particles.is_empty() {
        return None;
    }
    let pool = usize::from(tangents && !ribbon);
    let granted = budget.allocate(pool, sim.particles.len() as u32)? as usize;
    if ribbon
        && emitter.flipbook_type != 0
        && let Some(r) = sim.ribbon.as_mut()
    {
        r.frame += linked.frame_delta * emitter.flipbook_frames_per_second
            / emitter.flipbook_rows.wrapping_mul(emitter.flipbook_columns) as f32;
    }
    Some(granted)
}

/// An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age map times the live
/// multipliers and its size, its axes by the emitter's facing, corners P -/+ A -/+ B; a ribbon's by its own fill
/// (`emitter_at` its newest end). The pool's grant (0x00562570) is taken here: the first so many particles; a refusal
/// (none) draws nothing this frame. A ribbon's are the 32-byte pool's whatever its material (0x00585234).
///
/// A ribbon's fill (`ObjectNodeEmitterSpriteLinked::Fill` 0x005850E0) is gated first: nothing is filled, so nothing
/// drawn (its filled byte +0x50C stays 0), while the emitter's own opacity (+0x4E0) is 0 or less (`FCOMP` of 0 against
/// it, `TEST AH, 0x1` at 0x00585125: C0 alone, which a NaN sets too, so a NaN is let through) or its object was not
/// seen (flag 0x20 of slot 0xA4, 0x00585141), whether or not it is updated only when seen. Granted, the ribbon's frame
/// (+0x52C) moves on before its quads take it (0x005853F8): by the object's frame delta times the flipbook's frames a
/// second over its rows times its columns, the bytes' product as it is (0x005851E6, unclamped), only with a flipbook
/// type (0x005851AC); a refused fill leaves it.
pub fn quads(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    emitter_at: Vec3,
    scale: f32,
    opacity: f32,
    tangents: bool,
    linked: LinkedFill,
    budget: &mut QuadBudget,
) -> Option<Vec<Quad>> {
    let granted = grant_quads(sim, emitter, tangents, linked, budget)?;
    let quads = if sim.kind == NodeKind::Ribbon {
        ribbon::ribbon_quads_capped(sim, emitter, emitter_at, opacity, granted)
    } else {
        sprite::sprite_quads_capped(sim, emitter, scale, opacity, tangents, granted)
    };
    Some(quads)
}
