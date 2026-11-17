//! An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age map, its corners by its
//! axes, and the particle pools' budget (`ParticleVertexPool`) the quads are asked of. The app writes the quads into its
//! mesh.

use super::blueprint::{AgeKey, Emitter, NodeKind};
use super::particle::{Particle, life_share};
use super::sim::EmitterSim;
use crate::math::Vec3;

/// A particle pool's numbers (`ParticleVertexPool`, constructed at 0x0054FF1B and 0x0054FF59): the 32-byte vertices' quads
/// and the 68-byte's.
pub const POOL_QUADS: [u32; 2] = [0x3FFF, 5000];

/// The most quads one emitter asks of a pool (+0x40; a shared index buffer's 256).
pub const MOST_QUADS_A_DRAW: u32 = 0x100;

/// The particle pools' budget, each frame (`ParticleVertexPool` 0x00562500, 0x00562560, 0x00562570).
pub struct QuadBudget {
    /// This frame's share, from what the last frame asked.
    pub percentage: [u32; 2],
    pub requested: [u32; 2],
    pub used: [u32; 2],
}

impl Default for QuadBudget {
    fn default() -> Self {
        Self {
            percentage: [100; 2],
            requested: [0; 2],
            used: [0; 2],
        }
    }
}

impl QuadBudget {
    /// `Allocate`: an emitter's quads as granted, every ask counted, none past the pool's end or over the most a draw.
    pub fn allocate(&mut self, pool: usize, quads: u32) -> Option<u32> {
        if quads > MOST_QUADS_A_DRAW {
            return None;
        }
        self.requested[pool] += quads;
        let granted = (quads * self.percentage[pool] / 100).max(1);
        if self.used[pool] + granted > POOL_QUADS[pool] {
            return None;
        }
        self.used[pool] += granted;
        Some(granted)
    }

    /// `Unlock` and `Reset`: the next frame's share, a frame late, and the counts begun again.
    pub fn next_frame(&mut self) {
        for (pool, &capacity) in POOL_QUADS.iter().enumerate() {
            self.percentage[pool] = if self.requested[pool] > capacity {
                capacity * 100 / self.requested[pool]
            } else {
                100
            };
            self.requested[pool] = 0;
            self.used[pool] = 0;
        }
    }
}

/// A colour: red, green, blue and alpha, as an age key and a vertex hold it.
pub type Colour = [f32; 4];

/// Two colours' product, channel by channel (the fills' multiplier, 0x0056098A).
pub(super) fn times(a: Colour, b: Colour) -> Colour {
    std::array::from_fn(|i| a[i] * b[i])
}

/// A colour with each channel held to 0..1, as a vertex's bytes take it.
pub(super) fn saturated(c: Colour) -> Colour {
    c.map(|x| x.clamp(0.0, 1.0))
}

/// What a colour channel is scaled by into its vertex byte (the float 255.0 at 0x00AF7EE0, `Vector4f::Scaled` 0x0053DEC0).
const BYTE_SCALE: f32 = 255.0;

/// A colour as a ribbon's vertex holds it (0x0058534D-0x005853A1, 0x005856B0-0x00585700), back in 0..1: each channel
/// times [`BYTE_SCALE`], cut toward 0 (`CVTTSS2SI`) and its low byte kept (`MOVZX` of red, green and blue; alpha shifted
/// past bit 31), so a channel past 0..1 wraps.
fn vertex_bytes(c: Colour) -> Colour {
    c.map(|x| f32::from((x * BYTE_SCALE) as i32 as u8) / BYTE_SCALE)
}

/// `EvaluateAgeMap` (0x005607C0): the age map at a share of life, linear between keys, flat beyond the ends. The first key
/// whose time is past `t` (0x0056081A: `t < key.time`) is the upper one; none past `t` gives the last key (0x00560837),
/// and the first key past `t` gives key 0 (0x0056082D). Between two keys the factor is `(t - lower.time) * upper.inverse_gap`
/// (0x0056088E), unclamped, the inverse gap being the one `PrepareAgeMap` (0x00560620) stores in each key's +4 as
/// `1 / (key.time - previous.time)`, so it is computed here from the two keys, as the loader's own fill is; the file has no such field.
/// The callers apply the multipliers (the 0x005607C0 tail, 0x0056098A) where the keys are drawn.
pub fn evaluate_age_map(keys: &[AgeKey], t: f32) -> (Colour, f32, f32) {
    let value = |k: &AgeKey| (k.colour, k.scale_x, k.scale_y);
    let Some(first) = keys.first() else {
        // An empty map reads the game's all-zero default key (0x00560930, s_default 0x00C31BC4): clear and no size.
        return ([0.0; 4], 0.0, 0.0);
    };
    match keys.iter().position(|k| t < k.life_elapsed) {
        Some(0) => value(first),
        Some(upper) => {
            let (a, b) = (&keys[upper - 1], &keys[upper]);
            let inverse_gap = 1.0 / (b.life_elapsed - a.life_elapsed);
            let s = (t - a.life_elapsed) * inverse_gap;
            let (ca, xa, ya) = value(a);
            let (cb, xb, yb) = value(b);
            (
                std::array::from_fn(|i| cb[i] * s + ca[i] * (1.0 - s)),
                xb * s + xa * (1.0 - s),
                yb * s + ya * (1.0 - s),
            )
        }
        None => value(&keys[keys.len() - 1]),
    }
}

/// `GraphicsStructures::PrepareAgeMap` (0x00560620), called by the emitter blueprint's post-load
/// (`ObjectNodeEmitterBlueprint::FinishLoading` 0x00561E30) on its age map: every key's ScaleX and ScaleY halved (the
/// double 0.5 at 0x00AE70F8; 0x00560676, 0x005606A8 for key 0 and 0x0056075F, 0x00560790 for the rest), so a key is a
/// half extent by the time the fills read it: the corners P -/+ A -/+ B (0x00550BBB) on unit axes make a sprite's full edge
/// key x multiplier x size x S squared as the file gives the key, a ribbon's full width key y x multiplier x size. Captures
/// of the unmodified game agree (the Fade fire's FireTall 3.46 x 1.73 m and Glow 3.75 x 2.75 m, the tower candle's glow
/// 0.19 x 0.15 m and ribbons 0.035 to 0.025 m). It also stores each key's inverse gap in its +4 (0 for key 0, 0x0056064C;
/// `1 / (key.time - previous.time)` for the rest, 0x00560730-0x00560739), which [`evaluate_age_map`] computes from the
/// two keys where it reads them, so no key holds it. The post-load's second call (0x00561E9F) halves the splat's own age
/// map (+0x250) when its width (+0x210) is above 0; a splat's size is its width and height, its map's scales unread, so
/// that one is not made.
pub fn prepare_age_map(keys: &mut [AgeKey]) {
    for key in keys {
        key.scale_x *= 0.5;
        key.scale_y *= 0.5;
    }
}

/// A particle's axes A and B (+0x40, +0x50) and their normal (+0x60), as its birth and its steps left them
/// (`InitOrientation` 0x0057C520, `UpdateOrientation` 0x0057C7B0).
fn axes_of(p: &Particle) -> (Vec3, Vec3, Vec3) {
    (p.axes.a, p.axes.b, p.axes.normal)
}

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

/// An emitter's quads (the fill, 0x00550860): each particle's colour and two scales from the age map times the live
/// multipliers and its size, its axes by the emitter's facing, corners P -/+ A -/+ B; a ribbon's by its own fill
/// (`emitter_at` its newest end). The pool's grant (0x00562570) is taken here: the first so many particles; a refusal
/// (none) draws nothing this frame. A ribbon's are the 32-byte pool's whatever its material (0x00585234).
///
/// A ribbon's fill (`ObjectNodeEmitterSpriteLinked::Fill` 0x005850E0) is gated first: nothing is filled, so nothing
/// drawn (its filled byte +0x50C stays 0), while the emitter's own opacity (+0x4E0) is 0 or less (`FCOMP` of 0 against
/// it, `TEST AH, 0x1` at 0x00585125: C0 alone, which a NaN sets too, so a NaN is let through) or its object was not
/// seen (flag 0x20 of slot 0xA4, 0x00585141), whether or not it is updated only when seen. Granted, the ribbon's frame (+0x52C) moves on before its quads take it (0x005853F8): by the
/// object's frame delta times the flipbook's frames a second over its rows times its columns, the bytes' product as it
/// is (0x005851E6, unclamped), only with a flipbook type (0x005851AC); a refused fill leaves it.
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
    let granted = budget.allocate(pool, sim.particles.len() as u32)?;
    if ribbon
        && emitter.flipbook_type != 0
        && let Some(r) = sim.ribbon.as_mut()
    {
        r.frame += linked.frame_delta * emitter.flipbook_frames_per_second
            / emitter.flipbook_rows.wrapping_mul(emitter.flipbook_columns) as f32;
    }
    let mut quads = if ribbon {
        ribbon_quads(sim, emitter, emitter_at, opacity)
    } else {
        sprite_quads(sim, emitter, scale, opacity, tangents)
    };
    quads.truncate(granted as usize);
    Some(quads)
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

/// The least a sprite fill pads its box by: each of the four starts the largest half-size at 0.05 (0x00550860, 0x00550D80,
/// 0x00551450, 0x00551990).
pub const LEAST_BOX_PAD: f32 = 0.05;

/// The box a sprite fill leaves its emitter (+0x2C0, +0x2D0) and the flag that it has one (+0x4EC), written after its
/// quads whether or not the pool granted any (0x00550D34-0x00550D65 in the 32-byte fill 0x00550860; the same in the
/// 68-byte 0x00550D80 and the physics emitters' 0x00551450 and 0x00551990): the splats' box (+0x2F0, +0x300) grown by
/// the place of each particle the pool granted (`granted`, 0 when it refused), then padded on every side by the largest
/// of those particles' age-map half-sizes (the larger of its two, times the object's scale once in the 32-byte fills and
/// not at all in the 68-byte ones), at least [`LEAST_BOX_PAD`]. With no particles a fill does nothing (its count, vtable
/// +0x9C, is 0), and a ribbon's fill (`ObjectNodeEmitterSpriteLinked::FillQuads` 0x005850E0) leaves no box.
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
        // The larger half-size, A kept only when B is under it, and the pad raised to it when it is not under the pad,
        // as each fill compares them (`TEST AH, 0x5` / `JNP` at 0x00550CBC: an unordered NaN is not under it and is taken).
        let larger = if sb < sa { sa } else { sb };
        if larger.partial_cmp(&pad) != Some(std::cmp::Ordering::Less) {
            pad = larger;
        }
        bounds = bounds.grown(p.position);
    }
    sim.bounds.bounds = bounds.padded(pad);
    sim.bounds.boxed = true;
}

/// A sprite emitter's quads (0x00550860).
///
/// A material with tangents takes the 68-byte fill (0x00550D80): no object's scale, TEXCOORD0.w 1.0 (0x00550EEE), and each
/// vertex the particle's raw axes (`SetParticleVertexTangent` 0x005506B0): TANGENT axis A (+0x40), BINORMAL axis B
/// (+0x50), NORMAL the particle's normal (+0x60), as stored, neither made unit nor made from the others.
pub fn sprite_quads(sim: &EmitterSim, emitter: &Emitter, scale: f32, opacity: f32, tangents: bool) -> Vec<Quad> {
    let live = &sim.live;
    sim.particles
        .iter()
        .map(|p| {
            // The call at 0x00550A9F (0x00550FD9 for the tangent fill).
            let (colour, sa, sb) = evaluate_age_map(&emitter.age_map, life_share(p));
            let [r, g, b, a] = times(colour, live.colour);
            let colour = saturated([r, g, b, a * opacity]);
            // The object's scale twice, as read (0x00550B0A), for the 32-byte fill alone.
            let object = if tangents { 1.0 } else { scale * scale };
            let (sa, sb) = (sa * live.scale_x * p.size * object, sb * live.scale_y * p.size * object);
            let (axis_a, axis_b, normal) = axes_of(p);
            let (a, b) = (axis_a * sa, axis_b * sb);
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
                across: axis_a,
                along: axis_b,
                normal: Some(normal),
            }
        })
        .collect()
}

/// What `ObjectNodeEmitterSpriteLinked::FillQuads` (0x005850E0) divides two joints' summed axes by (`Vector3::DivideScalar`
/// 0x004D47E0) before it makes the mean unit.
const JOINT_AXES: f32 = 2.0;

/// A ribbon's quads (0x005850E0): one between each pair of joints, oldest first, and one from the
/// newest to the emitter; the half-width each joint's axis B (two joints' halved by `Vector3::DivideScalar` 0x004D47E0 and made
/// unit by `Vector3::Normalized` 0x00451A30, the call at 0x005855E4) times the older's age-map ScaleY; u across (1 on +W), v along, 0 to 1 over the ribbon
/// or repeating every UvDistributionSize joints with the particles. As read, only the oldest's
/// colour is faded by the emitter and held to 0..1 (`Vector4f::Saturate` 0x0053DD70); the later ones are not, so a
/// channel past 0..1 wraps in its byte ([`vertex_bytes`]). The object's scale isn't applied.
pub fn ribbon_quads(sim: &EmitterSim, emitter: &Emitter, emitter_at: Vec3, opacity: f32) -> Vec<Quad> {
    let live = &sim.live;
    let count = sim.particles.len();
    let Some(ribbon) = sim.ribbon else {
        return Vec::new();
    };
    let n = i64::from(emitter.uv_distribution_size);
    let (d, mut k) = if n == 0 {
        (count as i64, 0)
    } else {
        (n, (ribbon.uv_count - (count as i64 % n) + n + 1).rem_euclid(n))
    };
    let sample = |p: &Particle| {
        // The linked fill's calls, 0x005852C4 and 0x00585675.
        let (colour, _, sy) = evaluate_age_map(&emitter.age_map, life_share(p));
        (vertex_bytes(times(colour, live.colour)), sy * live.scale_y * p.size)
    };
    let axis_b = |p: &Particle| axes_of(p).1;
    let first = &sim.particles[0];
    let (_, mut sy) = sample(first);
    let (raw, _, _) = evaluate_age_map(&emitter.age_map, life_share(first));
    let [r, g, b, a] = times(raw, live.colour);
    let mut colour = vertex_bytes(saturated([r, g, b, a * opacity]));
    let mut w = axis_b(first) * sy;
    let mut at = first.position;
    let mut u_prev = 0.0;
    let mut quads = Vec::with_capacity(count);
    for i in 0..count {
        let c = &sim.particles[i];
        let u0 = if n > 0 { k as f32 / d as f32 } else { u_prev };
        let u1 = (k + 1) as f32 / d as f32;
        u_prev = u1;
        let across = w;
        let corner = |at: Vec3, u: f32, v: f32, colour: Colour| Corner {
            at,
            texcoord: [u, v, ribbon.frame, 1.0],
            colour,
        };
        let v0 = corner(at + w, 1.0, u0, colour);
        let v1 = corner(at - w, 0.0, u0, colour);
        if let Some(next) = sim.particles.get(i + 1) {
            w = (axis_b(c) + axis_b(next)).divide_scalar(JOINT_AXES).normalized() * sy;
            at = next.position;
            (colour, sy) = sample(next);
        } else {
            w = axis_b(c) * sy;
            at = emitter_at;
        }
        quads.push(Quad {
            corners: [v0, v1, corner(at - w, 0.0, u1, colour), corner(at + w, 1.0, u1, colour)],
            across,
            along: c.velocity,
            normal: None,
        });
        k = (k + 1) % d.max(1);
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;
    #[allow(unused_imports)]
    use crate::math::{Quat, Vec2, Vec3};
    #[allow(unused_imports)]
    use crate::rendering::emitter::blueprint::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::particle::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::sim::*;
    #[allow(unused_imports)]
    use crate::rendering::emitter::test_frames::*;

    /// A ribbon's fill let through: its emitter's opacity 1, its object seen, no time passed.
    const SHOWN: LinkedFill = LinkedFill {
        emitter_opacity: 1.0,
        seen: true,
        frame_delta: 0.0,
    };

    #[test]
    fn the_age_map_is_linear_and_flat_past_its_ends() {
        let key = |t: f32, s: f32, a: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [1.0, 1.0, 1.0, a],
        };
        // The wisp's glow: transparent at birth, opaque at a tenth, gone at its death.
        let keys = [key(0.0, 0.6, 0.0), key(0.1, 0.56, 1.0), key(1.0, 0.2, 0.0)];
        assert_eq!(evaluate_age_map(&keys, 0.0).0[3], 0.0);
        assert!((evaluate_age_map(&keys, 0.05).0[3] - 0.5).abs() < 1e-5);
        assert!((evaluate_age_map(&keys, 0.55).1 - 0.38).abs() < 1e-5);
        assert_eq!(evaluate_age_map(&keys, 2.0).1, 0.2);
    }

    /// `EvaluateAgeMap` 0x005607C0: the first key past `t` is the upper one (0x0056081A, `t < key.time`) and the factor is
    /// `(t - lower.time)` over the gap (0x0056088E), so keys at one time are passed over and the value at a key's own time
    /// is that key's.
    #[test]
    fn evaluate_age_map_takes_the_first_key_past_t() {
        let key = |t: f32, s: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [1.0; 4],
        };
        let keys = [key(0.2, 1.0), key(0.5, 2.0), key(0.5, 4.0), key(1.0, 6.0)];
        // Before the first key: key 0 (0x0056082D).
        assert_eq!(evaluate_age_map(&keys, 0.1).1, 1.0);
        // At a duplicated time: the segment after both, from the second at 0.5 (s = 0).
        assert_eq!(evaluate_age_map(&keys, 0.5).1, 4.0);
        assert_eq!(evaluate_age_map(&keys, 0.75).1, 5.0);
        // Past the last: the last key (0x00560837).
        assert_eq!(evaluate_age_map(&keys, 1.0).1, 6.0);
    }

    /// `PrepareAgeMap` 0x00560620 halves every key's ScaleX and ScaleY (0.5 at 0x00AE70F8): key 0's (0x00560673-0x005606B3)
    /// and each later key's to the map's end (the loop at 0x0056075C-0x0056079B), each scale by itself.
    #[test]
    fn prepare_age_map_halves_every_keys_scales() {
        let key = |x: f32, y: f32| AgeKey {
            scale_x: x,
            scale_y: y,
            ..Default::default()
        };
        let mut keys = [key(2.0, 6.0), key(3.0, -1.0), key(0.5, 8.0), key(0.0, 5.0)];
        prepare_age_map(&mut keys);
        let scales: Vec<_> = keys.iter().map(|k| (k.scale_x, k.scale_y)).collect();
        assert_eq!(scales, [(1.0, 3.0), (1.5, -0.5), (0.25, 4.0), (0.0, 2.5)]);
        let mut one = [key(7.0, 9.0)];
        prepare_age_map(&mut one);
        assert_eq!((one[0].scale_x, one[0].scale_y), (3.5, 4.5), "a map of key 0 alone");
    }

    /// `PrepareAgeMap` writes a key's +0x4, +0x18 and +0x1C only (0x0056064C, 0x00560739; 0x0056067C, 0x00560765;
    /// 0x005606B3, 0x0056079B): its time and its colour stay as the file gave them, in key 0 and the rest.
    #[test]
    fn prepare_age_map_leaves_each_keys_time_and_colour() {
        let key = |t: f32, c: [f32; 4]| AgeKey {
            life_elapsed: t,
            scale_x: 2.0,
            scale_y: 2.0,
            colour: c,
        };
        let mut keys = [
            key(0.5, [0.1, 0.2, 0.3, 0.4]),
            key(0.75, [2.0, 4.0, 6.0, 8.0]),
            key(1.0, [1.0; 4]),
        ];
        prepare_age_map(&mut keys);
        assert_eq!(keys.map(|k| k.life_elapsed), [0.5, 0.75, 1.0]);
        assert_eq!(
            keys.map(|k| k.colour),
            [[0.1, 0.2, 0.3, 0.4], [2.0, 4.0, 6.0, 8.0], [1.0; 4]]
        );
    }

    /// An empty map makes no key (the size test at 0x005606BD): its writes land on the all-zero default key (0x00560645,
    /// s_default 0x00C31BC4), a 0 gap and halved zeros, so it still reads as the zero key.
    #[test]
    fn prepare_age_map_leaves_an_empty_map_the_zero_key() {
        let mut keys: Vec<AgeKey> = Vec::new();
        prepare_age_map(&mut keys);
        assert!(keys.is_empty());
        assert_eq!(evaluate_age_map(&keys, 0.5), ([0.0; 4], 0.0, 0.0));
    }

    /// The gap `PrepareAgeMap` stores in each later key (1 / (time - previous time), 0x00560730-0x00560739) is what
    /// EvaluateAgeMap scales `t - lower.time` by: between keys of unequal gaps the prepared map is linear in each.
    #[test]
    fn a_prepared_age_map_is_linear_across_each_keys_own_gap() {
        let key = |t: f32, s: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [s; 4],
        };
        let mut keys = [key(0.0, 0.0), key(0.25, 2.0), key(1.0, 8.0)];
        prepare_age_map(&mut keys);
        assert_eq!(evaluate_age_map(&keys, 0.125).1, 0.5);
        assert_eq!(evaluate_age_map(&keys, 0.625).1, 2.5);
        assert_eq!(evaluate_age_map(&keys, 0.625).0, [5.0; 4], "the colour is not halved");
    }

    /// The blueprint's post-load (0x00561E30) prepares its age map once, so a fill reads half the file's scales: a key of
    /// ScaleX 2 and ScaleY 4 makes corners 1 and 2 from the particle.
    #[test]
    fn a_prepared_age_maps_fill_reads_half_the_files_scales() {
        let mut emitter = sized(2.0, 4.0);
        prepare_age_map(&mut emitter.age_map);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        sim.live.scale_x = 1.0;
        sim.live.scale_y = 1.0;
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, false)[0];
        assert_eq!(q.corners[2].at, Vec3::new(1.0, 2.0, 0.0));
    }

    /// `EvaluateAgeMap` 0x005607C0: a `t` before the first key (the upper index 0, 0x0056082D) reads key 0 flat
    /// (0x0056093A), however far before it.
    #[test]
    fn evaluate_age_map_reads_key_0_flat_before_the_first_key() {
        let key = |t: f32, s: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: -s,
            colour: [s; 4],
        };
        let keys = [key(0.3, 2.0), key(0.6, 5.0)];
        for t in [0.29, 0.0, -4.0, f32::NEG_INFINITY] {
            assert_eq!(evaluate_age_map(&keys, t), ([2.0; 4], 2.0, -2.0), "t {t}");
        }
    }

    /// `EvaluateAgeMap` 0x005607C0: with no key past `t` (0x00560837) the last key is read flat (0x00560937), at its own
    /// time and past it; a NaN `t` is unordered with every key's time, passes them all and reads the last too.
    #[test]
    fn evaluate_age_map_reads_the_last_key_at_or_past_it_and_for_a_nan() {
        let key = |t: f32, s: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s + 1.0,
            colour: [s, 0.0, 0.0, s],
        };
        let keys = [key(0.0, 1.0), key(0.5, 3.0), key(0.8, 7.0)];
        for t in [0.8, 0.9, 50.0, f32::NAN] {
            assert_eq!(evaluate_age_map(&keys, t), ([7.0, 0.0, 0.0, 7.0], 7.0, 8.0), "t {t}");
        }
        assert_eq!(
            evaluate_age_map(&[key(0.5, 4.0)], 0.7),
            ([4.0, 0.0, 0.0, 4.0], 4.0, 5.0)
        );
    }

    /// `EvaluateAgeMap` 0x005607C0 (0x00560880-0x0056092C): between two keys each of the six channels is
    /// lower * (1 - s) + upper * s, s = (t - lower.time) / (upper.time - lower.time), each channel its own.
    #[test]
    fn evaluate_age_map_blends_every_channel_by_the_share_of_the_gap() {
        let lower = AgeKey {
            life_elapsed: 0.5,
            scale_x: 4.0,
            scale_y: 0.0,
            colour: [0.0, 1.0, 0.5, 2.0],
        };
        let upper = AgeKey {
            life_elapsed: 1.0,
            scale_x: 0.0,
            scale_y: 8.0,
            colour: [1.0, 0.0, 0.5, 6.0],
        };
        // s = (0.625 - 0.5) / 0.5 = 0.25.
        assert_eq!(
            evaluate_age_map(&[lower, upper], 0.625),
            ([0.25, 0.75, 0.5, 3.0], 3.0, 2.0)
        );
        assert_eq!(
            evaluate_age_map(&[lower, upper], 0.5),
            (lower.colour, 4.0, 0.0),
            "at the lower key, s = 0"
        );
    }

    /// An emitter with no age keys reads the game's all-zero default key (EvaluateAgeMap 0x005607C0): clear, no size.
    #[test]
    fn an_empty_age_map_is_the_zero_key() {
        assert_eq!(evaluate_age_map(&[], 0.5), ([0.0; 4], 0.0, 0.0));
    }

    /// The budget: over the pool, the next frame's share falls, at least a quad each; a refusal past its end.
    #[test]
    fn the_quad_budget_thins_a_frame_late() {
        let mut budget = QuadBudget::default();
        assert_eq!(budget.allocate(1, 257), None);
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        assert_eq!(budget.allocate(1, 256), None, "past the 5000 quads");
        budget.next_frame();
        assert_eq!(budget.percentage[1], 5000 * 100 / (256 * 20));
        assert_eq!(budget.allocate(1, 256), Some(256 * 97 / 100));
        assert_eq!(budget.allocate(1, 1), Some(1));
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
    }

    /// `Unlock` 0x00562500: asked past the pool (`JA` at 0x00562536), the share is size * 100 / asked, rounded down
    /// (0x00562543-0x00562548).
    #[test]
    fn unlock_over_the_pool_shares_its_size_over_the_asks_rounded_down() {
        let mut budget = QuadBudget::default();
        for _ in 0..65 {
            budget.allocate(0, 256);
        }
        budget.next_frame();
        assert_eq!(budget.percentage[0], POOL_QUADS[0] * 100 / (65 * 256));
        assert_eq!(budget.percentage[0], 98);
    }

    /// `Unlock` 0x00562538: asks up to the pool's size, exactly its size, or none at all, give the whole share.
    #[test]
    fn unlock_at_or_under_the_pool_gives_the_whole_share() {
        let mut budget = QuadBudget::default();
        for _ in 0..19 {
            budget.allocate(1, 256);
        }
        budget.allocate(1, POOL_QUADS[1] - 19 * 256);
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100, "exactly the pool");
        for _ in 0..20 {
            budget.allocate(1, 256);
        }
        budget.next_frame();
        assert!(budget.percentage[1] < 100);
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100, "a frame of no asks");
    }

    /// `Unlock` reads the whole frame's asks (+0x34), refused ones too, before `Reset` 0x00562560 clears them; the next
    /// frame's grants take the share, and its own asks alone make the share after it.
    #[test]
    fn unlock_counts_the_frames_refused_asks_and_reset_begins_them_again() {
        let mut budget = QuadBudget::default();
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        // Refused past the pool's end, but asked (Allocate adds the ask at 0x00562570 before its end test).
        assert_eq!(budget.allocate(1, 256), None);
        assert_eq!(budget.allocate(1, 256), None);
        // Over the most a draw: refused before it is counted.
        assert_eq!(budget.allocate(1, MOST_QUADS_A_DRAW + 1), None);
        assert_eq!(
            budget.percentage[1], 100,
            "this frame's grants keep the last frame's share"
        );
        budget.next_frame();
        assert_eq!(budget.percentage[1], POOL_QUADS[1] * 100 / (21 * 256));
        assert_eq!(budget.allocate(1, 100), Some(100 * budget.percentage[1] / 100));
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100, "the last frame's asks were begun again");
    }

    /// `Allocate` 0x00562570: an ask over the most a draw (+0x40) is refused before it is counted (`JA` at 0x005625A0);
    /// an ask of exactly the most goes on.
    #[test]
    fn allocate_refuses_an_ask_over_the_most_a_draw_uncounted() {
        let mut budget = QuadBudget::default();
        assert_eq!(budget.allocate(0, MOST_QUADS_A_DRAW + 1), None);
        assert_eq!((budget.requested[0], budget.used[0]), (0, 0));
        assert_eq!(budget.allocate(0, MOST_QUADS_A_DRAW), Some(MOST_QUADS_A_DRAW));
        assert_eq!(budget.requested[0], MOST_QUADS_A_DRAW);
    }

    /// `Allocate` adds every ask within the most a draw to the frame's asks (+0x34, 0x005625B3), the ones it then refuses
    /// past the pool's end as well, the asked count and not the grant.
    #[test]
    fn allocate_counts_every_ask_granted_or_refused() {
        let mut budget = QuadBudget::default();
        budget.percentage[0] = 50;
        assert_eq!(budget.allocate(0, 10), Some(5));
        assert_eq!(budget.requested[0], 10, "the ask, not the grant");
        budget.used[0] = POOL_QUADS[0];
        assert_eq!(budget.allocate(0, 7), None);
        assert_eq!(budget.requested[0], 17);
    }

    /// `Allocate`'s grant is ask * share / 100 rounded down (0x005625B6-0x005625C3), at least 1 (0x005625C6-0x005625D2).
    #[test]
    fn allocate_grants_the_share_rounded_down_and_at_least_one() {
        let mut budget = QuadBudget::default();
        budget.percentage[0] = 33;
        assert_eq!(budget.allocate(0, 10), Some(3));
        assert_eq!(budget.allocate(0, 2), Some(1), "0.66 is 0, raised to 1");
        budget.percentage[0] = 0;
        assert_eq!(budget.allocate(0, 200), Some(1));
        budget.percentage[0] = 100;
        assert_eq!(budget.allocate(0, 37), Some(37));
    }

    /// `Allocate` refuses a grant that would pass the pool's size (+0x3C, `JBE` at 0x005625DA), its used count left; a
    /// grant that fills the pool exactly goes through.
    #[test]
    fn allocate_refuses_past_the_pools_end_and_grants_up_to_it() {
        let mut budget = QuadBudget::default();
        budget.used[1] = POOL_QUADS[1] - 10;
        assert_eq!(budget.allocate(1, 11), None);
        assert_eq!(budget.used[1], POOL_QUADS[1] - 10, "used is left");
        assert_eq!(budget.allocate(1, 10), Some(10));
        assert_eq!(budget.used[1], POOL_QUADS[1]);
        assert_eq!(
            budget.allocate(1, 1),
            None,
            "a grant of at least 1 cannot fit a full pool"
        );
    }

    /// `Allocate` adds a grant to the used quads (+0x44, 0x0056261C), the grant and not the ask.
    #[test]
    fn allocate_adds_the_grant_to_the_used_quads() {
        let mut budget = QuadBudget::default();
        budget.percentage[0] = 50;
        assert_eq!(budget.allocate(0, 100), Some(50));
        assert_eq!(budget.allocate(0, 1), Some(1));
        assert_eq!(budget.used[0], 51);
    }

    /// The 32-byte pool (0x00C31A74) and the 68-byte tangent pool (0x00C31A70) each keep their own asks, share and used
    /// count: one spent leaves the other granting.
    #[test]
    fn each_pool_allocates_from_its_own_counts() {
        let mut budget = QuadBudget::default();
        budget.used[1] = POOL_QUADS[1];
        budget.percentage[0] = 50;
        assert_eq!(budget.allocate(1, 4), None);
        assert_eq!(budget.allocate(0, 4), Some(2));
        assert_eq!(budget.requested, [4, 4]);
        assert_eq!(budget.used, [2, POOL_QUADS[1]]);
    }

    /// Each pool's share comes from its own size and asks.
    #[test]
    fn unlock_shares_each_pool_by_its_own_asks() {
        let mut budget = QuadBudget::default();
        for _ in 0..21 {
            budget.allocate(1, 256);
            budget.allocate(0, 256);
        }
        budget.next_frame();
        assert_eq!(budget.percentage[0], 100, "21 * 256 is within 0x3FFF");
        assert_eq!(budget.percentage[1], POOL_QUADS[1] * 100 / (21 * 256));
    }

    /// `Reset` 0x00562560 zeroes the used quads (+0x44, 0x00562562): a pool spent to its end grants from its start again.
    /// The pool is spent by its used count, not by a refused ask: `Allocate` (0x00562570) counts every ask before it tests
    /// the pool's end, so a refused one would lower the next frame's share.
    #[test]
    fn reset_lets_a_spent_pool_grant_its_whole_size_again() {
        let mut budget = QuadBudget::default();
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        let rest = POOL_QUADS[1] - 19 * 256;
        assert_eq!(budget.allocate(1, rest), Some(rest));
        assert_eq!(budget.used[1], POOL_QUADS[1], "the pool is spent");
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
        for _ in 0..19 {
            assert_eq!(budget.allocate(1, 256), Some(256));
        }
        assert_eq!(budget.allocate(1, rest), Some(rest));
        assert_eq!(budget.allocate(1, 1), None);
    }

    /// `Reset` zeroes the asked quads (+0x34, 0x00562565): the share after the next frame is from that frame's asks alone.
    #[test]
    fn reset_makes_the_next_share_from_the_next_frames_asks_alone() {
        let mut budget = QuadBudget::default();
        for _ in 0..20 {
            budget.allocate(1, 256);
        }
        budget.next_frame();
        assert!(budget.percentage[1] < 100);
        // 4000 asked: within the pool alone, past it were the last frame's 5120 still counted.
        for _ in 0..40 {
            budget.allocate(1, 100);
        }
        budget.next_frame();
        assert_eq!(budget.percentage[1], 100);
    }

    /// `Reset` leaves the share (+0x38): the grants after it take the share `Unlock` set.
    #[test]
    fn reset_keeps_the_share_unlock_set() {
        let mut budget = QuadBudget::default();
        for _ in 0..20 {
            budget.allocate(1, 256);
        }
        budget.next_frame();
        let share = POOL_QUADS[1] * 100 / (20 * 256);
        assert_eq!(budget.percentage[1], share);
        assert_eq!(budget.allocate(1, 100), Some(100 * share / 100));
        assert_eq!(budget.allocate(1, 200), Some(200 * share / 100));
    }

    /// A newborn particle at `at`, moving with `velocity`, its angle `angle` and its node's turned unit x and y `axes`
    /// (their cross the node's z), held in its A and B until InitOrientation sets them.
    fn newborn(at: Vec3, velocity: Vec3, angle: f32, axes: (Vec3, Vec3)) -> Particle {
        Particle {
            position: at,
            velocity,
            body: velocity,
            age: 0.0,
            inv_life: 1.0,
            size: 1.0,
            spin: 0.0,
            angle,
            frame: 0.0,
            axes: crate::rendering::emitter::orientation::Axes {
                a: axes.0,
                b: axes.1,
                normal: axes.0.cross(axes.1),
            },
        }
    }

    /// The camera in the level's space: its place, forward, up and right.
    struct Eye {
        at: Vec3,
        forward: Vec3,
        up: Vec3,
        right: Vec3,
    }

    /// The A and B InitOrientation (0x0057C520) gives the newborn `p` by the emitter's facing.
    fn axes_of(emitter: &Emitter, p: &Particle, eye: &Eye) -> (Vec3, Vec3) {
        let eye = crate::rendering::emitter::orientation::Eye {
            at: eye.at,
            forward: eye.forward,
            up: eye.up,
            right: eye.right,
        };
        let node = [p.axes.a, p.axes.b, p.axes.normal];
        let mut axes = p.axes;
        crate::rendering::emitter::orientation::sprite_particle_init_orientation(
            emitter.orientation_behavior,
            &eye,
            p.position,
            p.velocity,
            node,
            p.angle,
            &mut axes,
        );
        (axes.a, axes.b)
    }

    fn facing(orientation_behavior: u32) -> Emitter {
        Emitter {
            life: 1.0,
            orientation_behavior,
            ..Default::default()
        }
    }

    /// An eye at (1, -5, 2) looking along +y, up +z, right +x.
    fn birth_eye() -> Eye {
        Eye {
            at: Vec3::new(1.0, -5.0, 2.0),
            forward: Vec3::Y,
            up: Vec3::Z,
            right: Vec3::X,
        }
    }

    /// `Vector3::RotateAboutAxis` (0x0053DFA0), as InitOrientation turns A and B (0x0057C761, 0x0057C77F).
    fn turned(v: Vec3, axis: Vec3, angle: f32) -> Vec3 {
        v.rotate_about_axis(axis, angle)
    }

    /// `Vector3::NormalizedPair` (0x0057BDF0): each of the two scaled to unit length.
    fn pair(a: Vec3, b: Vec3) -> (Vec3, Vec3) {
        (a.normalized(), b.normalized())
    }

    fn assert_near(got: Vec3, want: Vec3, what: &str) {
        assert!((got - want).length() < 1e-3, "{what}: {got:?} against {want:?}");
    }

    /// InitOrientation (0x0057C58E-0x0057C5DA), facing 0: A = -up (+0x20), B = right (+0x30), N = -forward (+0x10), A and
    /// B turned about N by the angle.
    #[test]
    fn a_screen_facing_newborn_is_minus_up_and_right_turned_about_minus_forward() {
        let e = birth_eye();
        let p = newborn(Vec3::new(3.0, 4.0, 5.0), Vec3::X, 0.7, (Vec3::ZERO, Vec3::ZERO));
        let (a, b) = axes_of(&facing(0), &p, &e);
        assert_near(a, turned(-e.up, -e.forward, 0.7), "A");
        assert_near(b, turned(e.right, -e.forward, 0.7), "B");
    }

    /// Facing 1 (0x0057C5DF-0x0057C61A): A, B and N the node's orientation's x, y and z axes, A and B turned about N.
    #[test]
    fn an_emitter_z_facing_newborn_takes_the_nodes_axes_turned_about_its_z() {
        // A node turned a quarter about +x: its x is +x, its y +z, its z -y.
        let (x, y, z) = (Vec3::X, Vec3::Z, (-Vec3::Y));
        let p = newborn(Vec3::ZERO, Vec3::X, 0.4, (x, y));
        let (a, b) = axes_of(&facing(1), &p, &birth_eye());
        assert_near(a, turned(x, z, 0.4), "A");
        assert_near(b, turned(y, z, 0.4), "B");
    }

    /// Facing 2 (0x0057C61F-0x0057C63C): the world's unit x and y, turned about its unit z.
    #[test]
    fn a_world_z_facing_newborn_is_the_worlds_x_and_y_turned_about_z() {
        let p = newborn(Vec3::ZERO, Vec3::X, -1.1, (Vec3::Y, Vec3::Z));
        let (a, b) = axes_of(&facing(2), &p, &birth_eye());
        assert_near(a, turned(Vec3::X, Vec3::Z, -1.1), "A");
        assert_near(b, turned(Vec3::Y, Vec3::Z, -1.1), "B");
    }

    /// Facing 3 (0x0057C641-0x0057C737): (A, B) = NormalizedPair(-v, (-v) x forward (+0x10)), N = A x B, A and B turned
    /// about N by the angle.
    #[test]
    fn a_velocity_facing_newborn_crosses_minus_its_velocity_with_the_forward() {
        let e = birth_eye();
        let v = Vec3::new(0.0, 0.0, 3.0);
        // Off the eye's line: the forward, not the way to the eye, is what is crossed.
        let p = newborn(Vec3::new(4.0, 2.0, 2.0), v, 0.6, (Vec3::ZERO, Vec3::ZERO));
        let (a0, b0) = pair(-v, (-v).cross(e.forward));
        let n = a0.cross(b0);
        let (a, b) = axes_of(&facing(3), &p, &e);
        assert_near(a, turned(a0, n, 0.6), "A");
        assert_near(b, turned(b0, n, 0.6), "B");
    }

    /// Facing 4 (0x0057C6B2-0x0057C737): (A, B) = NormalizedPair(-Z, (-Z) x (P - eye)), N = A x B, A and B turned about N.
    #[test]
    fn a_world_z_axis_newborn_crosses_minus_z_with_the_way_from_the_eye() {
        let e = birth_eye();
        let at = Vec3::new(4.0, 2.0, 2.0);
        let p = newborn(at, Vec3::X, 0.9, (Vec3::ZERO, Vec3::ZERO));
        let (a0, b0) = pair(-Vec3::Z, (-Vec3::Z).cross(at - e.at));
        let n = a0.cross(b0);
        let (a, b) = axes_of(&facing(4), &p, &e);
        assert_near(a, turned(a0, n, 0.9), "A");
        assert_near(b, turned(b0, n, 0.9), "B");
    }

    /// The turn is skipped only for an angle of exactly 0 (`TEST AH, 0x44` / `JNP` at 0x0057C748): a NaN turns, and
    /// RotateAboutAxis by a NaN is NaN.
    #[test]
    fn a_nan_angle_turns_the_axes() {
        let p = newborn(Vec3::ZERO, Vec3::X, f32::NAN, (Vec3::X, Vec3::Y));
        let (a, b) = axes_of(&facing(2), &p, &birth_eye());
        assert!(Vec3::X.rotate_about_axis(Vec3::Z, f32::NAN).is_nan());
        assert!(a.is_nan() && b.is_nan(), "{a:?} {b:?}");
    }

    /// An angle of exactly 0 leaves the facing's A and B (0x0057C74B).
    #[test]
    fn a_zero_angle_leaves_the_facings_axes() {
        let e = birth_eye();
        let p = newborn(Vec3::ZERO, Vec3::X, 0.0, (Vec3::X, Vec3::Z));
        assert_eq!(axes_of(&facing(2), &p, &e), (Vec3::X, Vec3::Y));
        assert_eq!(axes_of(&facing(1), &p, &e), (Vec3::X, Vec3::Z));
        assert_eq!(axes_of(&facing(0), &p, &e), (-e.up, e.right));
    }

    /// A sprite emitter whose age map holds the half-sizes `sx` and `sy` all its life, its multipliers 1.
    fn sized(sx: f32, sy: f32) -> Emitter {
        Emitter {
            life: 1.0,
            age_map_scale_x_multiplier: 1.0,
            age_map_scale_y_multiplier: 1.0,
            age_map: vec![AgeKey {
                life_elapsed: 0.0,
                scale_x: sx,
                scale_y: sy,
                colour: [1.0; 4],
            }],
            ..Default::default()
        }
    }

    /// The sim of `emitter` holding newborn particles at `places`.
    fn holding(emitter: &Emitter, places: &[Vec3]) -> EmitterSim {
        let mut sim = EmitterSim::bare(emitter);
        sim.particles = places
            .iter()
            .map(|&at| newborn(at, Vec3::ZERO, 0.0, (Vec3::X, Vec3::Y)))
            .collect();
        sim
    }

    /// A box from its least corner to its greatest.
    fn box_of(min: [f32; 3], max: [f32; 3]) -> crate::rendering::emitter::fade::EmitterBox {
        crate::rendering::emitter::fade::EmitterBox {
            min: Vec3::from_array(min),
            max: Vec3::from_array(max),
        }
    }

    /// The 32-byte fill 0x00550860 (0x00550D34-0x00550D65): the particles' places boxed, padded by the larger of a
    /// particle's two half-sizes times the object's scale once, and the emitter boxed; the 68-byte fill 0x00550D80 pads
    /// without the object's scale.
    #[test]
    fn a_fill_boxes_its_particles_padded_by_their_larger_half_size() {
        let emitter = sized(0.5, 2.0);
        let places = [Vec3::new(0.0, 0.0, 0.0), Vec3::new(4.0, 1.0, 0.0)];
        let mut sim = holding(&emitter, &places);
        fill_bounds(&mut sim, &emitter, 3.0, false, 2);
        assert!(sim.bounds.boxed);
        assert_eq!(sim.bounds.bounds, box_of([-6.0, -6.0, -6.0], [10.0, 7.0, 6.0]));
        let mut sim = holding(&emitter, &places);
        fill_bounds(&mut sim, &emitter, 3.0, true, 2);
        assert_eq!(sim.bounds.bounds, box_of([-2.0, -2.0, -2.0], [6.0, 3.0, 2.0]));
    }

    /// Each fill starts its largest half-size at 0.05 ([`LEAST_BOX_PAD`]): particles smaller than that pad by it.
    #[test]
    fn a_fill_pads_its_box_by_at_least_the_least_pad() {
        let emitter = sized(0.01, 0.01);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 1);
        let pad = LEAST_BOX_PAD;
        assert_eq!(sim.bounds.bounds, box_of([-pad, -pad, -pad], [pad, pad, pad]));
    }

    /// The fill boxes only the particles the pool granted (its count, set by `ParticleVertexPool::Allocate`); refused
    /// (none granted), it still writes the splats' box padded by the least pad, and the emitter is boxed.
    #[test]
    fn a_fill_boxes_the_granted_particles_from_the_splats_box() {
        let emitter = sized(0.5, 0.5);
        let mut sim = holding(&emitter, &[Vec3::ZERO, Vec3::new(8.0, 0.0, 0.0)]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 1);
        assert_eq!(sim.bounds.bounds, box_of([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]));

        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        sim.bounds
            .splat_spawned([Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0)]);
        let splats = sim.bounds.splats;
        fill_bounds(&mut sim, &emitter, 1.0, false, 0);
        assert!(sim.bounds.boxed);
        assert_eq!(sim.bounds.bounds, splats.padded(LEAST_BOX_PAD));
        fill_bounds(&mut sim, &emitter, 1.0, false, 1);
        assert_eq!(sim.bounds.bounds, box_of([-2.5, -2.5, -0.5], [2.5, 2.5, 0.5]));
    }

    /// A NaN half-size: the larger of the two is A only when B is under it (0x00550C9B), so a NaN A gives B, and a NaN B
    /// is taken; the pad takes the larger unless it is under the pad (0x00550CB6-0x00550CC1), so a NaN becomes the pad.
    #[test]
    fn a_nan_half_size_b_becomes_the_pad_and_a_nan_a_is_passed_over() {
        let emitter = sized(f32::NAN, 0.5);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 1);
        assert_eq!(sim.bounds.bounds, box_of([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]));

        let emitter = sized(0.5, f32::NAN);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 1);
        assert!(sim.bounds.boxed);
        assert!(
            sim.bounds.bounds.min.is_nan() && sim.bounds.bounds.max.is_nan(),
            "{:?}",
            sim.bounds.bounds
        );
    }

    /// A sprite emitter of one particle at `at`, its axes +x and +y.
    fn one_at(emitter: &Emitter, at: Vec3) -> EmitterSim {
        let mut sim = holding(emitter, &[at]);
        sim.live.colour = [1.0; 4];
        sim.live.scale_x = 1.0;
        sim.live.scale_y = 1.0;
        sim
    }

    /// With no particles (the count, vtable +0x9C, is 0: `JBE` at 0x0055087F) the fill asks the pool for nothing, draws
    /// nothing and leaves no box.
    #[test]
    fn a_fill_with_no_particles_asks_draws_and_boxes_nothing() {
        let emitter = sized(1.0, 1.0);
        let mut sim = holding(&emitter, &[]);
        let mut budget = QuadBudget::default();
        assert_eq!(
            quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, false, SHOWN, &mut budget),
            None
        );
        assert_eq!(budget.requested, [0, 0]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 0);
        assert!(!sim.bounds.boxed);
    }

    /// The fill asks the 32-byte pool (`Allocate` 0x00562570) for its particles' quads and fills only the first so many it
    /// grants; a refusal (null, 0x00550914) fills none.
    #[test]
    fn a_fill_takes_the_first_quads_the_pool_grants_and_none_when_refused() {
        let emitter = sized(1.0, 1.0);
        let places: Vec<Vec3> = (0..4).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let mut sim = holding(&emitter, &places);
        let mut budget = QuadBudget::default();
        budget.percentage[0] = 50;
        let got = quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, false, SHOWN, &mut budget).expect("granted");
        assert_eq!(budget.requested, [4, 0], "the 32-byte pool is asked");
        assert_eq!(got, sprite_quads(&sim, &emitter, 1.0, 1.0, false)[..2].to_vec());

        let mut budget = QuadBudget::default();
        budget.used[0] = POOL_QUADS[0];
        assert_eq!(
            quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, false, SHOWN, &mut budget),
            None
        );
    }

    /// The age map at each particle's share of life (0x00550A10-0x00550A54: 0 for an inverse life of exactly -1, 1 for an
    /// age below 0, the age's share held at 1), times the live colour (+0x39C), the live scale multipliers (+0x3AC,
    /// +0x3B0) and the particle's size (+0x28), as EvaluateAgeMap (0x005607C0) is handed them.
    #[test]
    fn a_particles_colour_and_size_are_its_age_maps_times_the_multipliers_and_its_size() {
        let key = |t: f32, s: f32, r: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [r, 0.5, 0.5, 0.5],
        };
        let emitter = Emitter {
            life: 1.0,
            age_map: vec![key(0.0, 1.0, 0.0), key(1.0, 3.0, 0.5)],
            ..Default::default()
        };
        // Half-size X and the red at a share of life: the corner P - A - B at the origin is (-sx, -sy, 0).
        let at = |age: f32, inv_life: f32| {
            let mut sim = one_at(&emitter, Vec3::ZERO);
            sim.particles[0].age = age;
            sim.particles[0].inv_life = inv_life;
            let q = sprite_quads(&sim, &emitter, 1.0, 1.0, false)[0];
            (-q.corners[0].at.x, q.corners[0].colour[0])
        };
        assert_eq!(at(0.5, 1.0), (2.0, 0.25), "half its life");
        assert_eq!(at(0.5, -1.0), (1.0, 0.0), "an inverse life of -1 is never aged");
        assert_eq!(at(-0.5, 1.0), (3.0, 0.5), "an age below 0 is the end of life");
        assert_eq!(at(4.0, 1.0), (3.0, 0.5), "past its life, held at 1");

        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].age = 0.5;
        sim.particles[0].size = 2.0;
        sim.live.scale_x = 3.0;
        sim.live.scale_y = 0.5;
        sim.live.colour = [2.0, 1.0, 1.0, 1.0];
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, false)[0];
        assert_eq!(q.corners[0].at, Vec3::new(-12.0, -2.0, 0.0));
        assert_eq!(q.corners[0].colour[0], 0.5);
    }

    /// The alpha is multiplied by the opacity (+0x4F4 * +0x4E0, 0x00550AA4) before the colour is held to 0..1
    /// (`Vector4f::Saturate` 0x0053DD70).
    #[test]
    fn the_opacity_fades_the_alpha_before_it_is_saturated() {
        let mut emitter = sized(1.0, 1.0);
        emitter.age_map[0].colour = [0.5, 0.25, 1.0, 0.8];
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.live.colour = [2.0, 2.0, 0.5, 2.0];
        let q = sprite_quads(&sim, &emitter, 1.0, 0.5, false)[0];
        assert_eq!(q.corners[0].colour, [1.0, 0.5, 0.5, 0.8]);
        let q = sprite_quads(&sim, &emitter, 1.0, -1.0, false)[0];
        assert_eq!(q.corners[0].colour[3], 0.0, "a negative alpha is held at 0");
    }

    /// The corners' offsets are axis A (+0x40) times half-size X and axis B (+0x50) times half-size Y, each times the
    /// object's scale twice (0x00550B0A-0x00550BA2), where the box's pad takes it once.
    #[test]
    fn the_corners_take_the_objects_scale_twice() {
        let emitter = sized(1.0, 0.5);
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].axes.a = Vec3::Y;
        sim.particles[0].axes.b = Vec3::Z;
        let q = sprite_quads(&sim, &emitter, 2.0, 1.0, false)[0];
        assert_eq!(q.corners[2].at, Vec3::new(0.0, 4.0, 2.0));
        fill_bounds(&mut sim, &emitter, 2.0, false, 1);
        assert_eq!(sim.bounds.bounds, box_of([-2.0, -2.0, -2.0], [2.0, 2.0, 2.0]));
    }

    /// A quad's corners, in order (0x00550BCC-0x00550C90): P-A-B (0, 0), P+A-B (0, 1), P+A+B (1, 1), P-A+B (1, 0), each
    /// with the particle's frame (+0x30), a w of 0, and the one colour.
    #[test]
    fn a_quads_corners_run_minus_a_minus_b_round_to_minus_a_plus_b() {
        let mut emitter = sized(1.0, 2.0);
        emitter.age_map[0].colour = [0.25, 0.5, 0.75, 1.0];
        let mut sim = one_at(&emitter, Vec3::new(1.0, 2.0, 3.0));
        sim.particles[0].frame = 5.0;
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, false)[0];
        let want = [
            (Vec3::new(0.0, 0.0, 3.0), [0.0, 0.0]),
            (Vec3::new(2.0, 0.0, 3.0), [0.0, 1.0]),
            (Vec3::new(2.0, 4.0, 3.0), [1.0, 1.0]),
            (Vec3::new(0.0, 4.0, 3.0), [1.0, 0.0]),
        ];
        for (corner, (at, [u, v])) in q.corners.iter().zip(want) {
            assert_eq!(corner.at, at);
            assert_eq!(corner.texcoord, [u, v, 5.0, 0.0]);
            assert_eq!(corner.colour, [0.25, 0.5, 0.75, 1.0]);
        }
    }

    /// The box grows by each granted particle's place: on each component the box's own where it is past the place, else
    /// the place's (`MAXPS`, `MINPS` at 0x00550CDD, 0x00550CFD), so a place inside the splats' box leaves it.
    #[test]
    fn a_fill_grows_the_splats_box_by_the_places_past_it() {
        let emitter = sized(0.01, 0.01);
        let mut sim = holding(&emitter, &[Vec3::new(1.0, 5.0, 0.0), Vec3::new(-4.0, 0.0, 0.0)]);
        sim.bounds
            .splat_spawned([Vec3::new(-2.0, -2.0, -2.0), Vec3::new(2.0, 2.0, 2.0)]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 2);
        let pad = LEAST_BOX_PAD;
        assert_eq!(
            sim.bounds.bounds,
            box_of([-4.0 - pad, -2.0 - pad, -2.0 - pad], [2.0 + pad, 5.0 + pad, 2.0 + pad])
        );
    }

    /// FillQuadsTangentVertex 0x00550D80: with no particles (`JBE` at 0x00550D9F) nothing is asked of either pool, no quad
    /// drawn and no box left.
    #[test]
    fn a_tangent_fill_with_no_particles_asks_draws_and_boxes_nothing() {
        let emitter = sized(1.0, 1.0);
        let mut sim = holding(&emitter, &[]);
        let mut budget = QuadBudget::default();
        assert_eq!(
            quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, true, SHOWN, &mut budget),
            None
        );
        assert_eq!(budget.requested, [0, 0]);
        fill_bounds(&mut sim, &emitter, 1.0, true, 0);
        assert!(!sim.bounds.boxed);
    }

    /// 0x00550D80 asks the 68-byte tangent pool (0x00C31A70, `Allocate` 0x00562570), not the 32-byte one: the first quads
    /// it grants are filled, and when it is spent the fill is refused (0x00550E5C) whatever the 32-byte pool holds.
    #[test]
    fn a_tangent_fill_takes_the_tangent_pools_grant() {
        let emitter = sized(1.0, 1.0);
        let places: Vec<Vec3> = (0..4).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let mut sim = holding(&emitter, &places);
        let mut budget = QuadBudget::default();
        budget.percentage[1] = 50;
        let got = quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, true, SHOWN, &mut budget).expect("granted");
        assert_eq!(budget.requested, [0, 4], "the tangent pool is asked");
        assert_eq!(got, sprite_quads(&sim, &emitter, 1.0, 1.0, true)[..2].to_vec());

        let mut budget = QuadBudget::default();
        budget.used[1] = POOL_QUADS[1];
        assert_eq!(
            quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, true, SHOWN, &mut budget),
            None
        );
        let mut budget = QuadBudget::default();
        budget.used[0] = POOL_QUADS[0];
        assert!(quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, true, SHOWN, &mut budget).is_some());
    }

    /// 0x00550D80 reads the age map at the share of life (0x00550F48-0x00550F8C: 0 for an inverse life of -1, 1 for an
    /// age below 0, held at 1), times the live colour (+0x39C), scale multipliers (+0x3AC, +0x3B0) and size (+0x28).
    #[test]
    fn a_tangent_fills_colour_and_size_are_its_age_maps_times_the_multipliers_and_its_size() {
        let key = |t: f32, s: f32, r: f32| AgeKey {
            life_elapsed: t,
            scale_x: s,
            scale_y: s,
            colour: [r, 0.5, 0.5, 0.5],
        };
        let emitter = Emitter {
            life: 1.0,
            age_map: vec![key(0.0, 1.0, 0.0), key(1.0, 3.0, 0.5)],
            ..Default::default()
        };
        let at = |age: f32, inv_life: f32| {
            let mut sim = one_at(&emitter, Vec3::ZERO);
            sim.particles[0].age = age;
            sim.particles[0].inv_life = inv_life;
            let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
            (-q.corners[0].at.x, q.corners[0].colour[0])
        };
        assert_eq!(at(0.5, 1.0), (2.0, 0.25), "half its life");
        assert_eq!(at(0.5, -1.0), (1.0, 0.0), "an inverse life of -1 is never aged");
        assert_eq!(at(-0.5, 1.0), (3.0, 0.5), "an age below 0 is the end of life");
        assert_eq!(at(4.0, 1.0), (3.0, 0.5), "past its life, held at 1");

        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].age = 0.5;
        sim.particles[0].size = 2.0;
        sim.live.scale_x = 3.0;
        sim.live.scale_y = 0.5;
        sim.live.colour = [2.0, 1.0, 1.0, 1.0];
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
        assert_eq!(q.corners[0].at, Vec3::new(-12.0, -2.0, 0.0));
        assert_eq!(q.corners[0].colour[0], 0.5);
    }

    /// 0x00550D80: the alpha is multiplied by the opacity (+0x4F4 * +0x4E0, 0x00550FDE) before Saturate (0x0053DD70).
    #[test]
    fn a_tangent_fills_opacity_fades_the_alpha_before_it_is_saturated() {
        let mut emitter = sized(1.0, 1.0);
        emitter.age_map[0].colour = [0.5, 0.25, 1.0, 0.8];
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.live.colour = [2.0, 2.0, 0.5, 2.0];
        let q = sprite_quads(&sim, &emitter, 1.0, 0.5, true)[0];
        assert_eq!(q.corners[0].colour, [1.0, 0.5, 0.5, 0.8]);
        let q = sprite_quads(&sim, &emitter, 1.0, -1.0, true)[0];
        assert_eq!(q.corners[0].colour[3], 0.0, "a negative alpha is held at 0");
    }

    /// 0x00550D80 takes no object's scale (no +0x154 call; 0x00551064-0x005510DA): the corners are A times half-size X
    /// and B times half-size Y alone, and the pad the larger half-size alone.
    #[test]
    fn a_tangent_fill_takes_no_objects_scale() {
        let emitter = sized(1.0, 0.5);
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].axes.a = Vec3::Y;
        sim.particles[0].axes.b = Vec3::Z;
        let q = sprite_quads(&sim, &emitter, 2.0, 1.0, true)[0];
        assert_eq!(q.corners[2].at, Vec3::new(0.0, 1.0, 0.5));
        fill_bounds(&mut sim, &emitter, 2.0, true, 1);
        assert_eq!(sim.bounds.bounds, box_of([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]));
    }

    /// 0x00550D80's corners, in order: P-A-B (0, 0), P+A-B (0, 1), P+A+B (1, 1), P-A+B (1, 0), each with the frame (+0x30)
    /// and a w of 1 (0x00550EDE-0x00550F2F), and the one colour.
    #[test]
    fn a_tangent_quads_corners_run_round_with_a_w_of_one() {
        let mut emitter = sized(1.0, 2.0);
        emitter.age_map[0].colour = [0.25, 0.5, 0.75, 1.0];
        let mut sim = one_at(&emitter, Vec3::new(1.0, 2.0, 3.0));
        sim.particles[0].frame = 5.0;
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
        let want = [
            (Vec3::new(0.0, 0.0, 3.0), [0.0, 0.0]),
            (Vec3::new(2.0, 0.0, 3.0), [0.0, 1.0]),
            (Vec3::new(2.0, 4.0, 3.0), [1.0, 1.0]),
            (Vec3::new(0.0, 4.0, 3.0), [1.0, 0.0]),
        ];
        for (corner, (at, [u, v])) in q.corners.iter().zip(want) {
            assert_eq!(corner.at, at);
            assert_eq!(corner.texcoord, [u, v, 5.0, 1.0]);
            assert_eq!(corner.colour, [0.25, 0.5, 0.75, 1.0]);
        }
    }

    /// A tangent quad of one particle at the origin, its half-sizes 3 and 4, with axes A and B as given (neither unit
    /// nor square to the other).
    fn skewed_quad() -> Quad {
        let emitter = sized(3.0, 4.0);
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].axes.a = Vec3::new(0.0, 2.0, 0.0);
        sim.particles[0].axes.b = Vec3::new(1.0, 0.0, 3.0);
        sprite_quads(&sim, &emitter, 2.0, 1.0, true)[0]
    }

    /// SetParticleVertexTangent 0x005506B0 (0x00550759-0x00550777): the TANGENT is the particle's axis A (+0x40) as
    /// 0x00550D80 hands it, as stored: not made unit, not scaled by the half-size the corners take.
    #[test]
    fn a_tangent_quad_carries_axis_a_as_its_tangent() {
        assert_eq!(skewed_quad().across, Vec3::new(0.0, 2.0, 0.0));
    }

    /// SetParticleVertexTangent 0x005506B0 (0x00550734-0x00550756): the BINORMAL is the particle's axis B (+0x50) as
    /// 0x00550D80 hands it, as stored: not made unit, not scaled by the half-size, not squared to the tangent.
    #[test]
    fn a_tangent_quad_carries_axis_b_as_its_binormal() {
        assert_eq!(skewed_quad().along, Vec3::new(1.0, 0.0, 3.0));
    }

    /// SetParticleVertexTangent 0x005506B0 (0x005506B5-0x0055070C): each vertex's place and TEXCOORD0 are the corner's
    /// own as the fill made them, whatever the axes the vertex also carries: the places are A and B times the half-sizes
    /// about the particle, the stored normal moving none.
    #[test]
    fn a_tangent_quads_places_and_texcoords_are_its_corners_own() {
        let emitter = sized(3.0, 4.0);
        let mut sim = one_at(&emitter, Vec3::new(1.0, 1.0, 1.0));
        sim.particles[0].axes.normal = Vec3::new(9.0, 9.0, 9.0);
        sim.particles[0].frame = 2.0;
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
        let want = [
            (Vec3::new(-2.0, -3.0, 1.0), [0.0, 0.0, 2.0, 1.0]),
            (Vec3::new(4.0, -3.0, 1.0), [0.0, 1.0, 2.0, 1.0]),
            (Vec3::new(4.0, 5.0, 1.0), [1.0, 1.0, 2.0, 1.0]),
            (Vec3::new(-2.0, 5.0, 1.0), [1.0, 0.0, 2.0, 1.0]),
        ];
        for (corner, (at, texcoord)) in q.corners.iter().zip(want) {
            assert_eq!((corner.at, corner.texcoord), (at, texcoord));
        }
    }

    /// SetParticleVertexTangent 0x005506B0 (0x005506F4): each vertex's colour is the one the fill hands all four calls
    /// (EDI at 0x0055115C, 0x005511A9, 0x005511F7, 0x00551248).
    #[test]
    fn a_tangent_quads_four_vertices_carry_the_one_colour() {
        let mut emitter = sized(1.0, 1.0);
        emitter.age_map[0].colour = [0.25, 0.5, 0.75, 1.0];
        let sim = one_at(&emitter, Vec3::ZERO);
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
        assert_eq!(q.corners.map(|c| c.colour), [[0.25, 0.5, 0.75, 1.0]; 4]);
    }

    /// 0x00550D80 hands each vertex the particle's normal (+0x60) as its NORMAL, as stored (SetParticleVertexTangent
    /// 0x005506B0, 0x0055070F-0x00550731): not made unit, not A x B, and a zero one stays zero.
    #[test]
    fn a_tangent_quad_carries_the_particles_stored_normal() {
        let emitter = sized(1.0, 1.0);
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles[0].axes.a = Vec3::X;
        sim.particles[0].axes.b = Vec3::Y;
        sim.particles[0].axes.normal = Vec3::new(0.0, 0.0, -5.0);
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
        assert_eq!(q.normal, Some(Vec3::new(0.0, 0.0, -5.0)));
        sim.particles[0].axes.normal = Vec3::ZERO;
        let q = sprite_quads(&sim, &emitter, 1.0, 1.0, true)[0];
        assert_eq!(q.normal, Some(Vec3::ZERO));
    }

    /// 0x00550D80's box: the splats' box grown by each granted place (`MAXPS`, `MINPS` at 0x005512B6, 0x005512D6), padded
    /// by the larger half-size from 0.05 (0x0055126C-0x0055129A): A only when B is under it, taken unless under the pad, so
    /// a NaN B becomes the pad.
    #[test]
    fn a_tangent_fill_grows_the_splats_box_and_pads_it_by_the_larger_half_size() {
        let emitter = sized(0.5, 2.0);
        let mut sim = holding(&emitter, &[Vec3::new(1.0, 5.0, 0.0), Vec3::new(-4.0, 0.0, 0.0)]);
        sim.bounds
            .splat_spawned([Vec3::new(-2.0, -2.0, -2.0), Vec3::new(2.0, 2.0, 2.0)]);
        fill_bounds(&mut sim, &emitter, 3.0, true, 2);
        assert_eq!(sim.bounds.bounds, box_of([-6.0, -4.0, -4.0], [4.0, 7.0, 4.0]));

        let emitter = sized(0.01, 0.01);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &emitter, 1.0, true, 1);
        let pad = LEAST_BOX_PAD;
        assert_eq!(sim.bounds.bounds, box_of([-pad, -pad, -pad], [pad, pad, pad]));

        let emitter = sized(f32::NAN, 0.5);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &emitter, 1.0, true, 1);
        assert_eq!(sim.bounds.bounds, box_of([-0.5, -0.5, -0.5], [0.5, 0.5, 0.5]));
        let emitter = sized(0.5, f32::NAN);
        let mut sim = holding(&emitter, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &emitter, 1.0, true, 1);
        assert!(sim.bounds.bounds.min.is_nan() && sim.bounds.bounds.max.is_nan());
    }

    /// 0x00550D80 refused by the pool (0x0055130F) still writes the splats' box padded by the least pad, and boxes the
    /// emitter (0x00551354).
    #[test]
    fn a_refused_tangent_fill_boxes_the_splats_padded_by_the_least_pad() {
        let emitter = sized(0.5, 0.5);
        let mut sim = holding(&emitter, &[Vec3::new(9.0, 0.0, 0.0)]);
        sim.bounds
            .splat_spawned([Vec3::new(-2.0, -2.0, 0.0), Vec3::new(2.0, 2.0, 0.0)]);
        let splats = sim.bounds.splats;
        fill_bounds(&mut sim, &emitter, 1.0, true, 0);
        assert!(sim.bounds.boxed);
        assert_eq!(sim.bounds.bounds, splats.padded(LEAST_BOX_PAD));
    }

    /// A fill with no particles does nothing (its count is 0), and a ribbon's fill (0x005850E0) leaves no box: neither
    /// boxes the emitter.
    #[test]
    fn no_particles_and_a_ribbon_leave_the_emitter_unboxed() {
        let emitter = sized(1.0, 1.0);
        let mut sim = holding(&emitter, &[]);
        fill_bounds(&mut sim, &emitter, 1.0, false, 0);
        assert!(!sim.bounds.boxed);
        let ribbon = Emitter {
            link_particles_together: true,
            ..sized(1.0, 1.0)
        };
        let mut sim = holding(&ribbon, &[Vec3::ZERO]);
        fill_bounds(&mut sim, &ribbon, 1.0, false, 1);
        assert!(!sim.bounds.boxed);
        assert_eq!(sim.bounds, crate::rendering::emitter::fade::EmitterBounds::default());
    }

    /// A ribbon (linked) whose age map holds the half-sizes 1 and `sy` and the colour `colour` all its life, its live
    /// multipliers 1, its frame 0 and its UV counter `uv_count`, with joints at `places` (axes +x and +y).
    fn ribbon_of(places: &[Vec3], sy: f32, colour: Colour, uv_count: i64) -> (Emitter, EmitterSim) {
        let mut emitter = Emitter {
            link_particles_together: true,
            ..sized(1.0, sy)
        };
        emitter.age_map[0].colour = colour;
        let mut sim = one_at(&emitter, Vec3::ZERO);
        sim.particles = holding(&emitter, places).particles;
        sim.ribbon = Some(Ribbon { frame: 0.0, uv_count });
        (emitter, sim)
    }

    fn linked_fill(emitter_opacity: f32, seen: bool, frame_delta: f32) -> LinkedFill {
        LinkedFill {
            emitter_opacity,
            seen,
            frame_delta,
        }
    }

    /// A flipbook of 2 by 2 cells at 8 frames a second.
    fn flipbook(emitter: Emitter) -> Emitter {
        Emitter {
            flipbook_type: 1,
            flipbook_frames_per_second: 8.0,
            flipbook_rows: 2,
            flipbook_columns: 2,
            ..emitter
        }
    }

    fn close(a: Vec3, b: Vec3) -> bool {
        (a - b).length() < 1e-5
    }

    /// 0x00585116-0x00585128: an emitter opacity (+0x4E0) of 0 or below fills nothing: no pool asked, the frame unmoved.
    /// The gate is the emitter's own opacity, not the faded one the alpha takes: a fade of 0 still fills. A NaN, which
    /// sets the C0 that `TEST AH, 0x1` reads, is let through.
    #[test]
    fn a_ribbon_at_no_opacity_fills_nothing_and_keeps_its_frame() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
        let emitter = flipbook(emitter);
        for gate in [0.0, -1.0] {
            let mut budget = QuadBudget::default();
            let got = quads(
                &mut sim,
                &emitter,
                Vec3::ZERO,
                1.0,
                1.0,
                false,
                linked_fill(gate, true, 1.0),
                &mut budget,
            );
            assert_eq!(got, None, "{gate}");
            assert_eq!(budget.requested, [0, 0]);
            assert_eq!(sim.ribbon.unwrap().frame, 0.0);
        }
        let mut budget = QuadBudget::default();
        let got = quads(
            &mut sim,
            &emitter,
            Vec3::ZERO,
            1.0,
            0.0,
            false,
            linked_fill(1.0, true, 0.0),
            &mut budget,
        );
        assert_eq!(got.expect("filled").len(), 2);
        let mut budget = QuadBudget::default();
        let got = quads(
            &mut sim,
            &emitter,
            Vec3::ZERO,
            1.0,
            1.0,
            false,
            linked_fill(f32::NAN, true, 0.0),
            &mut budget,
        );
        assert_eq!(got.expect("a NaN is not 0 or less").len(), 2);
    }

    /// 0x00585141: an object not seen (flag 0x20 clear) fills nothing, even for an emitter not updated only when seen.
    #[test]
    fn an_unseen_ribbon_fills_nothing_even_one_updated_unseen() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO], 1.0, [1.0; 4], -1);
        let emitter = Emitter {
            update_only_when_visible: false,
            ..flipbook(emitter)
        };
        let mut budget = QuadBudget::default();
        let got = quads(
            &mut sim,
            &emitter,
            Vec3::ZERO,
            1.0,
            1.0,
            false,
            linked_fill(1.0, false, 1.0),
            &mut budget,
        );
        assert_eq!(got, None);
        assert_eq!(budget.requested, [0, 0]);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0);
    }

    /// 0x0058516F: a ribbon of no joints asks nothing, draws nothing and keeps its frame.
    #[test]
    fn a_ribbon_without_joints_asks_and_draws_nothing() {
        let (emitter, mut sim) = ribbon_of(&[], 1.0, [1.0; 4], -1);
        let emitter = flipbook(emitter);
        let mut budget = QuadBudget::default();
        let shown = linked_fill(1.0, true, 1.0);
        assert_eq!(
            quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, false, shown, &mut budget),
            None
        );
        assert_eq!(budget.requested, [0, 0]);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0);
    }

    /// 0x00585234: the 32-byte pool is asked for a quad a joint, even for a material with tangents; the granted quads are
    /// the oldest; a refusal (0x0058523F) draws nothing and leaves the frame.
    #[test]
    fn a_ribbon_asks_the_32_byte_pool_and_draws_its_oldest_granted_quads() {
        let places: Vec<Vec3> = (0..4).map(|i| Vec3::new(i as f32, 0.0, 0.0)).collect();
        let (emitter, mut sim) = ribbon_of(&places, 1.0, [1.0; 4], -1);
        let mut budget = QuadBudget::default();
        budget.percentage[0] = 50;
        let got = quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, true, SHOWN, &mut budget).expect("granted");
        assert_eq!(budget.requested, [4, 0], "the 32-byte pool is asked");
        assert_eq!(got, ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0)[..2].to_vec());

        let emitter = flipbook(emitter);
        let mut budget = QuadBudget::default();
        budget.used[0] = POOL_QUADS[0];
        let got = quads(
            &mut sim,
            &emitter,
            Vec3::ZERO,
            1.0,
            1.0,
            true,
            linked_fill(1.0, true, 1.0),
            &mut budget,
        );
        assert_eq!(got, None);
        assert_eq!(sim.ribbon.unwrap().frame, 0.0, "a refused fill leaves the frame");
    }

    /// 0x005851BF-0x00585203, 0x005853F8: granted, the frame moves by the frame delta times the frames a second over
    /// the rows times the columns, before the vertices take it; with no flipbook type it stays; the product is not
    /// clamped, so a sheet of no rows makes it infinite.
    #[test]
    fn a_granted_ribbon_moves_its_frame_before_its_vertices_take_it() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
        let animated = flipbook(emitter.clone());
        let mut budget = QuadBudget::default();
        let got = quads(
            &mut sim,
            &animated,
            Vec3::ZERO,
            1.0,
            1.0,
            false,
            linked_fill(1.0, true, 0.5),
            &mut budget,
        )
        .expect("granted");
        assert_eq!(sim.ribbon.unwrap().frame, 1.0);
        assert!(got.iter().flat_map(|q| q.corners).all(|c| c.texcoord[2] == 1.0));

        let mut budget = QuadBudget::default();
        quads(
            &mut sim,
            &emitter,
            Vec3::ZERO,
            1.0,
            1.0,
            false,
            linked_fill(1.0, true, 0.5),
            &mut budget,
        );
        assert_eq!(sim.ribbon.unwrap().frame, 1.0, "no flipbook type: unmoved");

        let rowless = Emitter {
            flipbook_rows: 0,
            ..animated
        };
        let mut budget = QuadBudget::default();
        quads(
            &mut sim,
            &rowless,
            Vec3::ZERO,
            1.0,
            1.0,
            false,
            linked_fill(1.0, true, 0.5),
            &mut budget,
        );
        assert_eq!(sim.ribbon.unwrap().frame, f32::INFINITY);
    }

    /// A quad a joint, oldest first: joint to joint, the last from the newest joint to the emitter (slot 0x74,
    /// 0x0058574E); corners at+w (u 1), at-w (u 0), then far at-w (u 0), at+w (u 1).
    #[test]
    fn a_ribbon_runs_joint_to_joint_and_the_newest_to_the_emitter() {
        let (emitter, sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 0.5, [1.0; 4], -1);
        let to = Vec3::new(3.0, 0.0, 0.0);
        let q = ribbon_quads(&sim, &emitter, to, 1.0);
        assert_eq!(q.len(), 2);
        let w = Vec3::Y * 0.5;
        let at = |q: &Quad| q.corners.map(|c| c.at);
        let u = |q: &Quad| q.corners.map(|c| c.texcoord[0]);
        assert_eq!(at(&q[0]), [w, -w, Vec3::X - w, Vec3::X + w]);
        assert_eq!(at(&q[1]), [Vec3::X + w, Vec3::X - w, to - w, to + w]);
        assert_eq!(u(&q[0]), [1.0, 0.0, 0.0, 1.0]);
        assert_eq!(u(&q[1]), [1.0, 0.0, 0.0, 1.0]);
    }

    /// The half-width: the oldest joint's axis B times its ScaleY; between two joints their axes B summed, halved
    /// (`DivideScalar` 0x004D47E0) and made unit (`Normalized` 0x00451A30) times the older's ScaleY; at the emitter the
    /// newest's own axis B, not made unit, times its ScaleY (0x00585704-0x00585737).
    #[test]
    fn a_ribbons_half_width_is_the_older_joints_scale_on_the_joints_mean_axis() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
        sim.particles[1].axes.b = Vec3::Z * 3.0;
        sim.particles[1].size = 2.0;
        let q = ribbon_quads(&sim, &emitter, Vec3::new(3.0, 0.0, 0.0), 1.0);
        let mean = (Vec3::Y + Vec3::Z * 3.0) * (1.0 / 10f32.sqrt());
        assert!(close(q[0].corners[0].at, Vec3::Y));
        assert!(close(q[0].corners[3].at, Vec3::X + mean));
        assert!(close(q[1].corners[0].at, Vec3::X + mean));
        assert!(close(q[1].corners[3].at, Vec3::new(3.0, 0.0, 0.0) + Vec3::Z * 6.0));
    }

    /// v runs k/d to (k+1)/d by quad. With UvDistributionSize n it repeats every n, starting from the UV counter at
    /// (counter - count mod n + n + 1) mod n; with none, d is the joints' count and each quad starts at the last one's end.
    /// TEXCOORD0.w is 1.
    #[test]
    fn a_ribbons_v_runs_over_it_or_repeats_with_the_uv_distribution_size() {
        let places = [Vec3::ZERO, Vec3::X, Vec3::Y];
        let v = |q: &[Quad]| {
            q.iter()
                .map(|q| [q.corners[0].texcoord[1], q.corners[3].texcoord[1]])
                .collect::<Vec<_>>()
        };
        let (emitter, sim) = ribbon_of(&places, 1.0, [1.0; 4], 5);
        let q = ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0);
        assert_eq!(v(&q), [[0.0, 1.0 / 3.0], [1.0 / 3.0, 2.0 / 3.0], [2.0 / 3.0, 1.0]]);
        assert!(q.iter().flat_map(|q| q.corners).all(|c| c.texcoord[3] == 1.0));

        let (emitter, sim) = ribbon_of(&places, 1.0, [1.0; 4], 0);
        let emitter = Emitter {
            uv_distribution_size: 2,
            ..emitter
        };
        // (0 - 3 mod 2 + 2 + 1) mod 2 = 0.
        assert_eq!(
            v(&ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0)),
            [[0.0, 0.5], [0.5, 1.0], [0.0, 0.5]]
        );
        let (_, sim) = ribbon_of(&places, 1.0, [1.0; 4], -1);
        let emitter = Emitter {
            uv_distribution_size: 4,
            ..emitter
        };
        // (-1 - 3 + 4 + 1) mod 4 = 1.
        assert_eq!(
            v(&ribbon_quads(&sim, &emitter, Vec3::ZERO, 1.0)),
            [[0.25, 0.5], [0.5, 0.75], [0.75, 1.0]]
        );
    }

    /// The oldest joint's colour: the age map's times the live multiplier, its alpha faded by the opacity, held to 0..1
    /// (`Saturate` 0x0053DD70) and cut to bytes of 255 (0x0058534D-0x005853A1).
    #[test]
    fn a_ribbons_oldest_colour_is_faded_held_and_cut_to_bytes() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO], 1.0, [0.5, 0.5, 0.5, 1.0], -1);
        sim.live.colour = [4.0, -1.0, 1.0, 1.0];
        let q = ribbon_quads(&sim, &emitter, Vec3::ZERO, 0.5);
        let byte = |b: f32| b / BYTE_SCALE;
        assert_eq!(q[0].corners[0].colour, [1.0, 0.0, byte(127.0), byte(127.0)]);
        assert_eq!(q[0].corners[1].colour, q[0].corners[0].colour);
    }

    /// A later joint's colour (0x0058567A-0x00585700) is not faded or held: each channel times 255, cut toward 0 and its
    /// low byte kept, so 2.0 is 254 and -0.5 is 129. It colours the quads' far ends and the next quad's near ones.
    #[test]
    fn a_ribbons_later_colours_wrap_in_their_bytes() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [0.5, 0.5, 0.5, 1.0], -1);
        sim.live.colour = [4.0, -1.0, 1.0, 1.0];
        let q = ribbon_quads(&sim, &emitter, Vec3::ZERO, 0.5);
        let byte = |b: f32| b / BYTE_SCALE;
        let later = [byte(254.0), byte(129.0), byte(127.0), 1.0];
        assert_eq!(q[0].corners[2].colour, later);
        assert_eq!(q[0].corners[3].colour, later);
        assert_eq!(q[1].corners.map(|c| c.colour), [later; 4]);
    }

    /// A ribbon's fill leaves the emitter's box as it was.
    #[test]
    fn a_ribbons_fill_leaves_the_emitters_box() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 1.0, [1.0; 4], -1);
        let before = sim.bounds;
        let mut budget = QuadBudget::default();
        assert!(quads(&mut sim, &emitter, Vec3::ZERO, 1.0, 1.0, false, SHOWN, &mut budget).is_some());
        assert_eq!(sim.bounds, before);
    }

    /// The fill reads no object scale: a ribbon of a scaled object has the places and widths of an unscaled one.
    #[test]
    fn a_ribbon_takes_no_object_scale() {
        let (emitter, mut sim) = ribbon_of(&[Vec3::ZERO, Vec3::X], 0.5, [1.0; 4], -1);
        let mut budget = QuadBudget::default();
        let got = quads(&mut sim, &emitter, Vec3::ZERO, 3.0, 1.0, false, SHOWN, &mut budget).expect("granted");
        assert_eq!(got[0].corners[0].at, Vec3::Y * 0.5);
        assert_eq!(got[0].corners[3].at, Vec3::X + Vec3::Y * 0.5);
    }
}
