//! Age-map evaluation and colour helpers (`EvaluateAgeMap` 0x005607C0, `PrepareAgeMap` 0x00560620).

use super::super::blueprint::AgeKey;

/// A colour: red, green, blue and alpha, as an age key and a vertex hold it.
pub type Colour = [f32; 4];

/// Two colours' product, channel by channel (the fills' multiplier, 0x0056098A).
pub(crate) fn times(a: Colour, b: Colour) -> Colour {
    std::array::from_fn(|i| a[i] * b[i])
}

/// A colour with each channel held to 0..1, as a vertex's bytes take it.
pub(crate) fn saturated(c: Colour) -> Colour {
    c.map(|x| x.clamp(0.0, 1.0))
}

/// What a colour channel is scaled by into its vertex byte (the float 255.0 at 0x00AF7EE0, `Vector4f::Scaled`
/// 0x0053DEC0).
pub(super) const BYTE_SCALE: f32 = 255.0;

/// A colour as a ribbon's vertex holds it (0x0058534D-0x005853A1, 0x005856B0-0x00585700), back in 0..1: each channel
/// times [`BYTE_SCALE`], cut toward 0 (`CVTTSS2SI`) and its low byte kept (`MOVZX` of red, green and blue; alpha
/// shifted past bit 31), so a channel past 0..1 wraps.
pub(super) fn vertex_bytes(c: Colour) -> Colour {
    c.map(|x| f32::from((x * BYTE_SCALE) as i32 as u8) / BYTE_SCALE)
}

/// `EvaluateAgeMap` (0x005607C0): the age map at a share of life, linear between keys, flat beyond the ends. The first
/// key whose time is past `t` (0x0056081A: `t < key.time`) is the upper one; none past `t` gives the last key
/// (0x00560837), and the first key past `t` gives key 0 (0x0056082D). Between two keys the factor is `(t -
/// lower.time) * upper.inverse_gap` (0x0056088E), unclamped, the inverse gap being the one `PrepareAgeMap` (0x00560620)
/// stores in each key's +4 as `1 / (key.time - previous.time)`, so it is computed here from the two keys, as the
/// loader's own fill is; the file has no such field. The callers apply the multipliers (the 0x005607C0 tail,
/// 0x0056098A) where the keys are drawn.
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
/// half extent by the time the fills read it: the corners P -/+ A -/+ B (0x00550BBB) on unit axes make a sprite's full
/// edge key x multiplier x size x S squared as the file gives the key, a ribbon's full width key y x multiplier x size.
/// Captures of the unmodified game agree (the Fade fire's FireTall 3.46 x 1.73 m and Glow 3.75 x 2.75 m, the tower
/// candle's glow 0.19 x 0.15 m and ribbons 0.035 to 0.025 m). It also stores each key's inverse gap in its +4 (0 for
/// key 0, 0x0056064C; `1 / (key.time - previous.time)` for the rest, 0x00560730-0x00560739), which [`evaluate_age_map`]
/// computes from the two keys where it reads them, so no key holds it. The post-load's second call (0x00561E9F) halves
/// the splat's own age map (+0x250) when its width (+0x210) is above 0; a splat's size is its width and height, its
/// map's scales unread, so that one is not made.
pub fn prepare_age_map(keys: &mut [AgeKey]) {
    for key in keys {
        key.scale_x *= 0.5;
        key.scale_y *= 0.5;
    }
}
