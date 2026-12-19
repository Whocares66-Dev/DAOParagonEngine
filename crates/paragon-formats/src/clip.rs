//! An animation clip (`.ani`): its length, how it plays against what else plays, and its channels, each a node's
//! controller and its keys, the rotations decoded from their packed forms; and a clip's events (`.evt`, a file of its
//! own beside it).
//!
//! Sources: the game's files (DAOLib's reading of all 4,518 clips the game takes, 2026-10-17, and of the 1,070 effects'
//! event files, 2026-10-18); DAOLib's reading (`src/dao/core/Clip.cpp`, `Clip.h` at daa5266), which this follows and
//! which is its oracle; and the exe's loader, `Animation::ModelAnimation::Load` (0x00815FB0, DAODecomp
//! `src/Animation/ModelAnimation.cpp`), and its three rotation decoders (0x00811370, 0x00811500, 0x00811660,
//! `src/Animation/Animation.cpp`), which this follows where they differ from DAOLib, as said below.
//!
//! # The clip
//!
//! GFF4 ([`crate::gff4`]) of type `"ANI "`. Its top struct holds its name (4006), its length in seconds (4009, an
//! F32), whether it adds to what plays (AnimationIsAdditive, 4011, a byte) or overrides it (AnimationIsOverride, 4012)
//! and the override's priority (4013, a U32), whether its translations are played unscaled by the figure's animation
//! scale (AnimationIgnoreScale, 4040, a byte), and its channels (4005). A channel is a name (4000), `"<node>_<what>"`
//! (`"head_rotation"`, `"root_translation"`: a node's name in lower case, or a node's export's), a target byte (4001)
//! saying what its keys are, and a generic field (4004) holding a struct whose list of the same label holds the keys.
//! A key is a 16-bit time (4035), 0 to 65535 over the clip's length (every channel's last key is at 65535), and its
//! data (4036 to 4039) by the target:
//!
//! | Target | Data | What |
//! |---|---|---|
//! | 1 | 4036 to 4039: F32 each (or Quaternion at 4036) | an uncompressed rotation in four floats |
//! | 2 | 4036: U32 | a rotation in 32 bits ([`rotation32`]) |
//! | 3 | 4036 to 4038: U16 each | a rotation in three 16-bit numbers ([`rotation48`]) |
//! | 4 | 4036: U64 | a rotation in 64 bits ([`rotation64`]) |
//! | 6 | 4036 to 4038: F32 each | three floats: a translation, an emitter's bounds |
//! | 7 | 4036 to 4039: F32 each (or Vector4 at 4036) | four floats: a vector |
//! | 8 | 4036: F32 | a float: an emitter's value |
//! | 9 | 4036: F32 | a float: a 4-byte scalar track (stride 6) |
//! | 10 | 4036 to 4039: F32 each (or Color at 4036) | four floats: a colour |
//!
//! A rotation is x, y, z, w, as a model's `rota` nodes are, packed as its three smaller parts and the place of the
//! largest, which is made of what they leave of 1. A translation key is an offset added to the node's rest
//! translation; a rotation key replaces the rest rotation.
//!
//! # The events
//!
//! GFF4 of type `"EVT "`: a list (4020) of events, each its time in seconds (4016, an F64), an id (4017, a row of
//! `events.gda`), a target (4018, 1 in every event the game has) and a string (4019: an effect's event, id 16, names
//! the emitter it fires). A file's events are not in time order.
//!
//! # Where this follows the exe and not DAOLib
//!
//! The decoders' step is worked out as the exe works it, in doubles and then rounded (`2.0 / (sqrt(2.0) * max)`), and
//! their three parts squared and summed in the exe's order, where DAOLib works in floats in an order of its own: the
//! two may differ in a float's last place. The largest part is the square root of what is left, exactly, as DAOLib
//! takes it: the exe multiplies by the processor's reciprocal square root estimate (`rsqrtss`), whose bits are the
//! processor's own and not reproducible.

use crate::bytes::ReadError;
use crate::gff4;

const NODE_NAME: u32 = 4000;
const TARGET: u32 = 4001;
/// AnimationNodeData: a channel's generic field holding its keys' struct, and that struct's list of keys.
const NODE_DATA: u32 = 4004;
const NODE_LIST: u32 = 4005;
const NAME: u32 = 4006;
const LENGTH: u32 = 4009;
const ADDITIVE: u32 = 4011;
const OVERRIDE: u32 = 4012;
const OVERRIDE_PRIORITY: u32 = 4013;
const EVENT_TIME: u32 = 4016;
const EVENT_ID: u32 = 4017;
const EVENT_TARGET: u32 = 4018;
const EVENT_TEXT: u32 = 4019;
const EVENT_LIST: u32 = 4020;
const KEY_TIME: u32 = 4035;
/// AnimationKeyData0; Data1 to Data3 follow it.
const KEY_DATA: u32 = 4036;
const IGNORE_SCALE: u32 = 4040;

/// The steps of a key's time over the clip's length.
const TIME_STEPS: f32 = 65535.0;

/// A target: an uncompressed rotation in four floats (`stride == 0x12` in `KeyTrack::SampleRotation`).
pub const ROTATION_128: u8 = 1;
/// A target: a rotation in 32 bits.
pub const ROTATION_32: u8 = 2;
/// A target: a rotation in three 16-bit numbers.
pub const ROTATION_48: u8 = 3;
/// A target: a rotation in 64 bits.
pub const ROTATION_64: u8 = 4;
/// A target: three floats.
pub const VECTOR: u8 = 6;
/// A target: four floats (`stride == 0x12` in `g_keySizeByTarget`).
pub const VECTOR4: u8 = 7;
/// A target: a float.
pub const FLOAT: u8 = 8;
/// A target: a 4-byte scalar (`stride == 0x06` in `g_keySizeByTarget`, sampled by `KeyTrack::SampleFloatTrack`).
pub const SCALAR: u8 = 9;
/// A target: four floats, a colour.
pub const COLOUR: u8 = 10;

/// Where the largest part goes, by the place a key gives (the exe's `g_rotationOrder`): the largest first in the parts,
/// then the three in order.
const ORDER: [[usize; 4]; 4] = [[0, 1, 2, 3], [1, 0, 2, 3], [1, 2, 0, 3], [1, 2, 3, 0]];

/// What a step of `max` steps is worth, `2 / (sqrt 2 * max)`, worked out in doubles as the exe works it.
const fn step(max: f64) -> f32 {
    (2.0 / (std::f64::consts::SQRT_2 * max)) as f32
}

/// The 10-bit parts' step and centre (0x00811370).
const STEP_10: f32 = step(1023.0);
const CENTRE_10: f32 = 511.5;
/// The 16-bit parts' (0x00811500).
const STEP_16: f32 = step(65535.0);
const CENTRE_16: f32 = 32767.5;
/// The 21-bit parts' and the 20-bit part's (0x00811660).
const STEP_21: f32 = step(2_097_151.0);
const CENTRE_21: f32 = 1_048_575.5;
const STEP_20: f32 = step(1_048_575.0);
const CENTRE_20: f32 = 524_287.5;

/// A rotation from its largest part's square (what the three leave of 1) and the three, put in place.
fn finish(left: f32, parts: [f32; 3], place: u32) -> [f32; 4] {
    let all = [if left > 0.0 { left.sqrt() } else { 0.0 }, parts[0], parts[1], parts[2]];
    ORDER[(place & 3) as usize].map(|i| all[i])
}

/// A rotation key of 32 bits (`Animation::DecodeRotation32` 0x00811370): three 10-bit parts at bits 22, 12 and 2,
/// each `(v - 511.5) * step`, and the largest's place in the low two bits.
pub fn rotation32(packed: u32) -> [f32; 4] {
    let part = |v: u32| (v as f32 - CENTRE_10) * STEP_10;
    let (a, b, c) = (
        part(packed >> 22),
        part((packed >> 12) & 0x3FF),
        part((packed >> 2) & 0x3FF),
    );
    finish(1.0 - (b * b + a * a + c * c), [a, b, c], packed & 3)
}

/// A rotation key of three 16-bit numbers (`Animation::DecodeRotation48` 0x00811500): the first two's low bits the
/// largest's place, the first's high, and each number less its low bit `(v - 32767.5) * step`, the third whole.
pub fn rotation48(first: u16, second: u16, third: u16) -> [f32; 4] {
    let part = |v: u16| (f32::from(v) - CENTRE_16) * STEP_16;
    let (a, b, c) = (part(first & 0xFFFE), part(second & 0xFFFE), part(third));
    let place = (u32::from(first & 1) << 1) | u32::from(second & 1);
    finish(1.0 - ((a * a + b * b) + c * c), [a, b, c], place)
}

/// A rotation key of 64 bits (`Animation::DecodeRotation64` 0x00811660): two 21-bit parts at bits 43 and 22, a
/// 20-bit part at bit 2, and the largest's place in the low two bits.
pub fn rotation64(packed: u64) -> [f32; 4] {
    let wide = |v: u64| (v as f32 - CENTRE_21) * STEP_21;
    let (a, b) = (wide(packed >> 43), wide((packed >> 22) & 0x1F_FFFF));
    let c = (((packed >> 2) & 0xF_FFFF) as f32 - CENTRE_20) * STEP_20;
    finish(1.0 - (a * a + b * b + c * c), [a, b, c], (packed & 3) as u32)
}

/// A key: its time and its value.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Key {
    /// Seconds into the clip.
    pub time: f32,
    /// A rotation's x, y, z, w; three floats and 0; a float and three 0; or four floats (a vector or colour).
    pub value: [f32; 4],
}

/// A channel: what it drives, and its keys.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Channel {
    /// As written: `"head_rotation"`.
    pub name: String,
    /// The name before its last `_`: `"head"`; the whole name where it has none.
    pub node: String,
    /// The name after its last `_`: `"rotation"`, `"translation"`, `"birthrate"`; empty where it has none.
    pub what: String,
    /// What its keys are: [`ROTATION_32`] and the others.
    pub target: u8,
    /// In the file's order; none for a target of no kind above, or a channel without keys.
    pub keys: Vec<Key>,
}

impl Channel {
    /// Whether its keys are rotations.
    pub fn is_rotation(&self) -> bool {
        matches!(self.target, ROTATION_128 | ROTATION_32 | ROTATION_48 | ROTATION_64)
    }
}

/// An animation clip.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub name: String,
    /// Seconds; 0 where absent.
    pub length: f32,
    /// AnimationIsAdditive: it adds to what plays.
    pub additive: bool,
    /// AnimationIsOverride: it overrides what plays.
    pub is_override: bool,
    pub override_priority: u32,
    /// AnimationIgnoreScale: its translation keys are played unscaled by the figure's animation scale.
    pub ignore_scale: bool,
    /// In the file's order.
    pub channels: Vec<Channel>,
}

/// Four floats from a key: a four-float field at `KEY_DATA` (`Quaternion`/`Vector4`/`Color`), or four `F32` fields
/// `KEY_DATA..=KEY_DATA + 3` (0 where absent).
fn four_floats(key: &gff4::Struct<'_>) -> [f32; 4] {
    if let Some(f) = key.floats(KEY_DATA)
        && f.len() == 4
    {
        return [f[0], f[1], f[2], f[3]];
    }
    let float = |i: u32| key.f32(KEY_DATA + i).unwrap_or(0.0);
    [float(0), float(1), float(2), float(3)]
}

/// A key's value by its channel's target; none for a target of no kind this knows. A data field the key lacks is 0.
fn value_of(key: &gff4::Struct<'_>, target: u8) -> Option<[f32; 4]> {
    let float = |i: u32| key.f32(KEY_DATA + i).unwrap_or(0.0);
    Some(match target {
        ROTATION_128 | VECTOR4 | COLOUR => four_floats(key),
        ROTATION_32 => rotation32(key.u32(KEY_DATA).unwrap_or(0)),
        ROTATION_48 => {
            let half = |i: u32| key.u16(KEY_DATA + i).unwrap_or(0);
            rotation48(half(0), half(1), half(2))
        }
        ROTATION_64 => rotation64(key.u64(KEY_DATA).unwrap_or(0)),
        VECTOR => [float(0), float(1), float(2), 0.0],
        FLOAT | SCALAR => [float(0), 0.0, 0.0, 0.0],
        _ => return None,
    })
}

/// A channel's struct read: its name split at its last `_`, its target and its keys. A key of a target of no known
/// kind ends the keys.
fn channel_of(s: &gff4::Struct<'_>, length: f32) -> Channel {
    let name = s.string(NODE_NAME).unwrap_or_default();
    let (node, what) = match name.rsplit_once('_') {
        Some((node, what)) => (node.to_owned(), what.to_owned()),
        None => (name.clone(), String::new()),
    };
    let target = s.u8(TARGET).unwrap_or(0);
    let keys = s.child(NODE_DATA).map_or_default(|list| {
        list.structs(NODE_DATA)
            .iter()
            .map_while(|key| {
                let value = value_of(key, target)?;
                let time = f32::from(key.u16(KEY_TIME).unwrap_or(0)) / TIME_STEPS * length;
                Some(Key { time, value })
            })
            .collect()
    });
    Channel {
        name,
        node,
        what,
        target,
        keys,
    }
}

/// Reads an animation clip as `Animation::ModelAnimation::Load` (0x00815FB0) does: from any valid GFF4 image, whatever
/// its file type (`Gff4::ImageView::IsValid` checks the header's size, magic and version alone). Refuses bytes that
/// are no GFF4, where the exe reads every field as its default.
pub fn read(bytes: &[u8]) -> Result<Clip, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().ok_or(ReadError {
        at: 0,
        what: "an animation clip: a GFF4 with a root struct",
    })?;
    let length = root.f32(LENGTH).unwrap_or(0.0);
    let flag = |label| root.u8(label).unwrap_or(0) != 0;
    Ok(Clip {
        name: root.string(NAME).unwrap_or_default(),
        length,
        additive: flag(ADDITIVE),
        is_override: flag(OVERRIDE),
        override_priority: root.u32(OVERRIDE_PRIORITY).unwrap_or(0),
        ignore_scale: flag(IGNORE_SCALE),
        channels: root.structs(NODE_LIST).iter().map(|c| channel_of(c, length)).collect(),
    })
}

/// An event a clip raises as it plays.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Event {
    /// Seconds into the clip (AnimationEventTime, a double).
    pub time: f64,
    /// AnimationEventID: the `events.gda` row naming what happens.
    pub id: u32,
    /// AnimationEventTarget: 1 in every event the game has.
    pub target: u32,
    /// AnimationEventString: the event's argument; an effect's names the emitter it fires. Empty for none.
    pub text: String,
}

/// Reads a clip's events (`<clip>.evt`), in the file's order. Refuses bytes that are no GFF4 or not of type
/// `"EVT "`.
pub fn events(bytes: &[u8]) -> Result<Vec<Event>, ReadError> {
    let file = gff4::File::parse(bytes)?;
    let root = file.root().filter(|_| file.file_type() == "EVT").ok_or(ReadError {
        at: 0,
        what: "a clip's events: a GFF4 of type EVT",
    })?;
    Ok(root
        .structs(EVENT_LIST)
        .iter()
        .map(|e| Event {
            time: e.f64(EVENT_TIME).unwrap_or(0.0),
            id: e.u32(EVENT_ID).unwrap_or(0),
            target: e.u32(EVENT_TARGET).unwrap_or(0),
            text: e.string(EVENT_TEXT).unwrap_or_default(),
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gff4::test_file::{
        At, F32, F64, GENERIC_REFS, Gff4, QUATERNION, STRING, STRUCT_REFS, U8, U16, U32, U64,
    };
    use crate::gff4::{GENERIC, REFERENCE};

    #[test]
    fn proof_animation_load_uses_the_image_and_fields() {
        // ModelAnimation::Load (0x00815FB0) checks ImageView::IsValid (GFF V4.0)
        // and reads AnimationAnimLength without comparing the file type at offset 12.
        let mut g = Gff4::new(*b"TEST", *b"V0.1");
        let top = g.template(*b"ani ", &[(LENGTH, F32, 0)]);
        let root = g.add(top);
        g.floats(root, LENGTH, &[1.25]);
        assert_eq!(read(&g.bytes()).ok().map(|clip| clip.length), Some(1.25));
    }

    /// Whether two rotations are within a float's last places of each other.
    fn near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    /// A 32-bit key's three parts shall each be (v - 511.5) times the step, the largest made of what they leave of 1,
    /// and the low two bits shall say where it goes: first for place 0, last (w) for place 3.
    #[test]
    fn a_32_bit_rotation_puts_its_largest_part_where_its_place_says() {
        let middle = (511 << 22) | (511 << 12) | (511 << 2);
        // DecodeRotation32 (0x00811370), all three 10-bit codes half a step below zero.
        let small = -0.000_691_209_f32;
        let w = 0.999_999_3;
        for (place, expected) in [
            (0, [w, small, small, small]),
            (1, [small, w, small, small]),
            (2, [small, small, w, small]),
            (3, [small, small, small, w]),
        ] {
            assert!(near(rotation32(middle | place), expected), "place {place}");
        }
        // The step is 2 / (sqrt 2 * 1023): the greatest part, 1023, is 1 / sqrt 2.
        assert!((rotation32(1023 << 22)[1] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
    }

    /// A 48-bit key's place shall be the first two numbers' low bits, and a 64-bit key's parts shall be read from bits
    /// 43, 22 and 2, each of length one in all.
    #[test]
    fn the_wider_rotations_decode_their_parts() {
        let q = rotation48(0x8000, 0x8001, 0x8000);
        assert!(q[1] > 0.99, "{q:?}");
        let middle = (1_048_575u64 << 43) | (1_048_575 << 22) | (524_287 << 2);
        let q = rotation64(middle | 2);
        assert!(q[2] > 0.99, "{q:?}");
        assert!((q.iter().map(|v| v * v).sum::<f32>() - 1.0).abs() < 1e-5);
    }

    /// The templates of a clip file: (top, channel, key list, key).
    fn clip_templates(g: &mut Gff4, key_fields: &[(u32, u16, u16)]) -> (u16, u16, u16, u16) {
        let top = g.template(
            *b"ani ",
            &[
                (NAME, STRING, 0),
                (LENGTH, F32, 0),
                (ADDITIVE, U8, 0),
                (OVERRIDE_PRIORITY, U32, 0),
                (IGNORE_SCALE, U8, 0),
                (NODE_LIST, GENERIC, GENERIC_REFS),
            ],
        );
        let channel = g.template(
            *b"node",
            &[(NODE_NAME, STRING, 0), (TARGET, U8, 0), (NODE_DATA, GENERIC, REFERENCE)],
        );
        let key = g.template(*b"key ", key_fields);
        let keys = g.template(*b"keys", &[(NODE_DATA, key, STRUCT_REFS)]);
        (top, channel, keys, key)
    }

    /// A channel of a target whose keys are given.
    fn channel(g: &mut Gff4, t: (u16, u16, u16, u16), name: &str, target: u8, keys: &[At]) -> At {
        let c = g.add(t.1);
        g.string(c, NODE_NAME, name);
        g.put(c, TARGET, &[target]);
        let list = g.add(t.2);
        g.structs(list, NODE_DATA, keys);
        g.generic(c, NODE_DATA, list);
        c
    }

    /// A clip shall give its name, length, flags and channels; a channel's name split at its last `_`; a key's time
    /// its 16-bit step over the length; a vector key its three floats and 0; and a target of no known kind no keys.
    #[test]
    fn a_clip_reads_its_channels_and_keys() {
        let mut g = Gff4::new(*b"ANI ", *b"V0.1");
        let t = clip_templates(
            &mut g,
            &[
                (KEY_TIME, U16, 0),
                (KEY_DATA, F32, 0),
                (KEY_DATA + 1, F32, 0),
                (KEY_DATA + 2, F32, 0),
            ],
        );
        let top = g.add(t.0);
        g.string(top, NAME, "walk");
        g.floats(top, LENGTH, &[2.0]);
        g.put(top, IGNORE_SCALE, &[1]);
        let key = |g: &mut Gff4, time: u16, v: [f32; 3]| {
            let k = g.add(t.3);
            g.put(k, KEY_TIME, &time.to_le_bytes());
            g.floats(k, KEY_DATA, &v[..1]);
            g.floats(k, KEY_DATA + 1, &v[1..2]);
            g.floats(k, KEY_DATA + 2, &v[2..]);
            k
        };
        let first = key(&mut g, 0, [1.0, 2.0, 3.0]);
        let last = key(&mut g, 65535, [4.0, 5.0, 6.0]);
        let moving = channel(&mut g, t, "root_trans_translation", VECTOR, &[first, last]);
        let odd = channel(&mut g, t, "nounderscore", 99, &[first]);
        g.generic_structs(top, NODE_LIST, &[moving, odd]);
        let clip = read(&g.bytes()).unwrap();
        assert_eq!((clip.name.as_str(), clip.length), ("walk", 2.0));
        assert_eq!(
            (clip.additive, clip.is_override, clip.ignore_scale),
            (false, false, true)
        );
        let [moving, odd] = clip.channels.as_slice() else {
            panic!("two channels")
        };
        assert_eq!(
            (moving.node.as_str(), moving.what.as_str()),
            ("root_trans", "translation")
        );
        assert!(!moving.is_rotation());
        assert_eq!(
            moving.keys,
            vec![
                Key {
                    time: 0.0,
                    value: [1.0, 2.0, 3.0, 0.0]
                },
                Key {
                    time: 2.0,
                    value: [4.0, 5.0, 6.0, 0.0]
                }
            ]
        );
        assert_eq!(
            (odd.node.as_str(), odd.what.as_str(), odd.keys.len()),
            ("nounderscore", "", 0)
        );
    }

    /// A rotation channel's keys shall be decoded by its target: a 64-bit key from its U64.
    #[test]
    fn a_rotation_channel_decodes_its_keys() {
        let mut g = Gff4::new(*b"ANI ", *b"V0.1");
        let t = clip_templates(&mut g, &[(KEY_TIME, U16, 0), (KEY_DATA, U64, 0)]);
        let top = g.add(t.0);
        // DecodeRotation64 (0x00811660), different values in the two 21-bit and one 20-bit slots.
        let packed = (1_572_864u64 << 43) | (524_288 << 22) | (655_360 << 2) | 3;
        let k = g.add(t.3);
        g.put(k, KEY_DATA, &packed.to_le_bytes());
        let c = channel(&mut g, t, "head_rotation", 4, &[k]);
        g.generic_structs(top, NODE_LIST, &[c]);
        let clip = read(&g.bytes()).unwrap();
        assert!(clip.channels[0].is_rotation());
        let rotation = clip.channels[0].keys[0].value;
        assert!(
            near(rotation, [0.353_554, -0.353_553, 0.176_777_54, 0.847_790_8]),
            "{rotation:?}"
        );
    }

    /// A clip's events shall be read in the file's order with their time, id, target and text; the clip reader takes
    /// any GFF4 as `ModelAnimation::Load` (0x00815FB0) does, an events file giving a clip of no channels; a file cut
    /// short shall be refused.
    #[test]
    fn events_read_in_order_and_a_cut_file_is_refused() {
        let mut h = Gff4::new(*b"EVT ", *b"V0.1");
        // The top struct is the first template's, and its list names the second, the events'.
        let top = h.template(*b"evt ", &[(EVENT_LIST, 1, STRUCT_REFS)]);
        let event = h.template(
            *b"evnt",
            &[
                (EVENT_TIME, F64, 0),
                (EVENT_ID, U32, 0),
                (EVENT_TARGET, U32, 0),
                (EVENT_TEXT, STRING, 0),
            ],
        );
        let root = h.add(top);
        let late = h.add(event);
        h.put(late, EVENT_TIME, &1.5f64.to_le_bytes());
        h.u32(late, EVENT_ID, 16);
        h.u32(late, EVENT_TARGET, 1);
        h.string(late, EVENT_TEXT, "sparks");
        let early = h.add(event);
        h.put(early, EVENT_TIME, &0.25f64.to_le_bytes());
        h.string(early, EVENT_TEXT, "");
        h.structs(root, EVENT_LIST, &[late, early]);
        let bytes = h.bytes();
        let read_events = events(&bytes).unwrap();
        assert_eq!(
            read_events
                .iter()
                .map(|e| (e.time, e.id, e.text.as_str()))
                .collect::<Vec<_>>(),
            vec![(1.5, 16, "sparks"), (0.25, 0, "")]
        );
        assert!(read(&bytes).unwrap().channels.is_empty());
        assert!(events(&bytes[..30]).is_err());
    }

    /// Targets 1 (uncompressed rotation), 7 (four-float vector), and 9 (four-byte scalar) from
    /// `Animation::g_keySizeByTarget` shall be decoded rather than dropped, with target 1 marked as rotation.
    #[test]
    fn uncompressed_rotation_vector4_and_scalar_targets_are_read() {
        let mut g = Gff4::new(*b"ANI ", *b"V0.1");
        let top = g.template(*b"ani ", &[(LENGTH, F32, 0), (NODE_LIST, GENERIC, GENERIC_REFS)]);
        let chan = g.template(
            *b"node",
            &[(NODE_NAME, STRING, 0), (TARGET, U8, 0), (NODE_DATA, GENERIC, REFERENCE)],
        );
        let quat_key = g.template(*b"qk  ", &[(KEY_TIME, U16, 0), (KEY_DATA, QUATERNION, 0)]);
        let quat_keys = g.template(*b"qks ", &[(NODE_DATA, quat_key, STRUCT_REFS)]);
        let f4_key = g.template(
            *b"f4k ",
            &[
                (KEY_TIME, U16, 0),
                (KEY_DATA, F32, 0),
                (KEY_DATA + 1, F32, 0),
                (KEY_DATA + 2, F32, 0),
                (KEY_DATA + 3, F32, 0),
            ],
        );
        let f4_keys = g.template(*b"f4ks", &[(NODE_DATA, f4_key, STRUCT_REFS)]);
        let f1_key = g.template(*b"f1k ", &[(KEY_TIME, U16, 0), (KEY_DATA, F32, 0)]);
        let f1_keys = g.template(*b"f1ks", &[(NODE_DATA, f1_key, STRUCT_REFS)]);

        let root = g.add(top);
        g.floats(root, LENGTH, &[1.0]);

        let qk = g.add(quat_key);
        g.put(qk, KEY_TIME, &0u16.to_le_bytes());
        g.floats(qk, KEY_DATA, &[0.0, 0.5, 0.0, 0.866_025_4]);
        let rot = channel(
            &mut g,
            (top, chan, quat_keys, quat_key),
            "spine_rotation",
            ROTATION_128,
            &[qk],
        );

        let vk = g.add(f4_key);
        g.put(vk, KEY_TIME, &65535u16.to_le_bytes());
        g.floats(vk, KEY_DATA, &[0.25]);
        g.floats(vk, KEY_DATA + 1, &[0.5]);
        g.floats(vk, KEY_DATA + 2, &[0.75]);
        g.floats(vk, KEY_DATA + 3, &[1.0]);
        let vec4 = channel(&mut g, (top, chan, f4_keys, f4_key), "fx_tint", VECTOR4, &[vk]);

        let sk = g.add(f1_key);
        g.put(sk, KEY_TIME, &65535u16.to_le_bytes());
        g.floats(sk, KEY_DATA, &[42.5]);
        let scalar = channel(&mut g, (top, chan, f1_keys, f1_key), "fx_rate", SCALAR, &[sk]);

        g.generic_structs(root, NODE_LIST, &[rot, vec4, scalar]);
        let clip = read(&g.bytes()).unwrap();
        let [rot, vec4, scalar] = clip.channels.as_slice() else {
            panic!("three channels")
        };
        assert!(rot.is_rotation());
        assert_eq!(
            rot.keys,
            vec![Key {
                time: 0.0,
                value: [0.0, 0.5, 0.0, 0.866_025_4]
            }]
        );
        assert!(!vec4.is_rotation());
        assert_eq!(
            vec4.keys,
            vec![Key {
                time: 1.0,
                value: [0.25, 0.5, 0.75, 1.0]
            }]
        );
        assert!(!scalar.is_rotation());
        assert_eq!(
            scalar.keys,
            vec![Key {
                time: 1.0,
                value: [42.5, 0.0, 0.0, 0.0]
            }]
        );
    }
}
