//! Sprite quad generation and sprite bounding-box update (`FillQuadsStandardVertex` 0x00550860,
//! `FillQuadsTangentVertex` 0x00550D80).

use super::super::blueprint::{Emitter, NodeKind};
use super::super::particle::{Particle, life_share};
use super::super::sim::{EmitterSim, Live};
use super::age_map::{Colour, evaluate_age_map, saturated, times};
use super::{Corner, Quad};
use paragon_math::math::Vec3;

/// The least a sprite fill pads its box by: each of the four starts the largest half-size at 0.05 (0x00550860,
/// 0x00550D80, 0x00551450, 0x00551990).
pub const LEAST_BOX_PAD: f32 = 0.05;

/// Updates the running box pad for one particle's half-sizes (`sa`, `sb`), keeping A only when B is under it and
/// raising `pad` unless `larger` is strictly under it (`TEST AH, 0x5` / `JNP` at 0x00550CBC: an unordered NaN is not
/// under it and is taken).
#[inline]
fn raise_pad(pad: &mut f32, sa: f32, sb: f32) {
    let larger = if sb < sa { sa } else { sb };
    if larger.partial_cmp(pad) != Some(std::cmp::Ordering::Less) {
        *pad = larger;
    }
}

/// Builds a single sprite [`Quad`] from an already-evaluated age-map sample.
#[inline]
fn build_sprite_quad(
    p: &Particle,
    live: &Live,
    colour: Colour,
    sa: f32,
    sb: f32,
    object: f32,
    opacity: f32,
    tangents: bool,
) -> Quad {
    let [r, g, b, a] = times(colour, live.colour);
    let colour = saturated([r, g, b, a * opacity]);
    let (sa, sb) = (sa * live.scale_x * p.size * object, sb * live.scale_y * p.size * object);
    // The particle's axes as its birth and steps left them (`InitOrientation` 0x0057C520, `UpdateOrientation`
    // 0x0057C7B0).
    let (a, b) = (p.axes.a * sa, p.axes.b * sb);
    let pc = p.position;
    let alternate = if tangents { 1.0 } else { 0.0 };
    let corner = |at: Vec3, u: f32, v: f32| Corner {
        at,
        texcoord: [u, v, p.frame, alternate],
        colour,
    };
    Quad {
        corners: [
            corner(pc - a - b, 0.0, 0.0),
            corner(pc + a - b, 0.0, 1.0),
            corner(pc + a + b, 1.0, 1.0),
            corner(pc - a + b, 1.0, 0.0),
        ],
        across: p.axes.a,
        along: p.axes.b,
        normal: Some(p.axes.normal),
    }
}

/// The box a sprite fill leaves its emitter (+0x2C0, +0x2D0) and the flag that it has one (+0x4EC), written after its
/// quads whether or not the pool granted any (0x00550D34-0x00550D65 in the 32-byte fill 0x00550860; the same in the
/// 68-byte 0x00550D80 and the physics emitters' 0x00551450 and 0x00551990): the splats' box (+0x2F0, +0x300) grown by
/// the place of each particle the pool granted (`granted`, 0 when it refused), then padded on every side by the largest
/// of those particles' age-map half-sizes (the larger of its two, times the object's scale once in the 32-byte fills
/// and not at all in the 68-byte ones), at least [`LEAST_BOX_PAD`]. With no particles a fill does nothing (its count,
/// vtable +0x9C, is 0), and a ribbon's fill (`ObjectNodeEmitterSpriteLinked::FillQuads` 0x005850E0) leaves no box.
pub fn fill_bounds(sim: &mut EmitterSim, emitter: &Emitter, scale: f32, tangents: bool, granted: usize) {
    if sim.particles.is_empty() || sim.kind == NodeKind::Ribbon {
        return;
    }
    let live = &sim.live;
    let object = if tangents { 1.0 } else { scale };
    let mut pad = LEAST_BOX_PAD;
    let mut bounds = sim.bounds.splats;
    for p in sim.particles.iter().take(granted) {
        let (_, sa, sb) = evaluate_age_map(&emitter.age_map, life_share(p));
        let (sa, sb) = (sa * live.scale_x * p.size * object, sb * live.scale_y * p.size * object);
        raise_pad(&mut pad, sa, sb);
        bounds = bounds.grown(p.position);
    }
    sim.bounds.bounds = bounds.padded(pad);
    sim.bounds.boxed = true;
}

/// A sprite emitter's quads (0x00550860).
///
/// A material with tangents takes the 68-byte fill (0x00550D80): no object's scale, TEXCOORD0.w 1.0 (0x00550EEE), and
/// each vertex the particle's raw axes (`SetParticleVertexTangent` 0x005506B0): TANGENT axis A (+0x40), BINORMAL axis B
/// (+0x50), NORMAL the particle's normal (+0x60), as stored, neither made unit nor made from the others.
pub fn sprite_quads(sim: &EmitterSim, emitter: &Emitter, scale: f32, opacity: f32, tangents: bool) -> Vec<Quad> {
    sprite_quads_capped(sim, emitter, scale, opacity, tangents, sim.particles.len())
}

/// Builds at most `limit` sprite quads without allocating or evaluating age maps for truncated particles.
pub(super) fn sprite_quads_capped(
    sim: &EmitterSim,
    emitter: &Emitter,
    scale: f32,
    opacity: f32,
    tangents: bool,
    limit: usize,
) -> Vec<Quad> {
    let live = &sim.live;
    // The object's scale twice, as read (0x00550B0A), for the 32-byte fill alone.
    let object = if tangents { 1.0 } else { scale * scale };
    let count = limit.min(sim.particles.len());
    let mut quads = Vec::with_capacity(count);
    for p in &sim.particles[..count] {
        // The call at 0x00550A9F (0x00550FD9 for the tangent fill).
        let (colour, sa, sb) = evaluate_age_map(&emitter.age_map, life_share(p));
        quads.push(build_sprite_quad(p, live, colour, sa, sb, object, opacity, tangents));
    }
    quads
}

/// Single-pass sprite quad generation and bounds update for [`EmitterSim::fill`], evaluating each granted particle's age
/// map once instead of twice while keeping the exact per-operation floating-point order of [`sprite_quads`] and
/// [`fill_bounds`].
pub(crate) fn sprite_quads_and_bounds(
    sim: &mut EmitterSim,
    emitter: &Emitter,
    scale: f32,
    opacity: f32,
    tangents: bool,
    limit: usize,
) -> Vec<Quad> {
    let live = &sim.live;
    let object_box = if tangents { 1.0 } else { scale };
    let object_quad = if tangents { 1.0 } else { scale * scale };
    let count = limit.min(sim.particles.len());
    let mut pad = LEAST_BOX_PAD;
    let mut bounds = sim.bounds.splats;
    let mut quads = Vec::with_capacity(count);
    for p in &sim.particles[..count] {
        let (colour, sa, sb) = evaluate_age_map(&emitter.age_map, life_share(p));
        let (sa_box, sb_box) = (
            sa * live.scale_x * p.size * object_box,
            sb * live.scale_y * p.size * object_box,
        );
        raise_pad(&mut pad, sa_box, sb_box);
        bounds = bounds.grown(p.position);
        quads.push(build_sprite_quad(
            p,
            live,
            colour,
            sa,
            sb,
            object_quad,
            opacity,
            tangents,
        ));
    }
    sim.bounds.bounds = bounds.padded(pad);
    sim.bounds.boxed = true;
    quads
}
