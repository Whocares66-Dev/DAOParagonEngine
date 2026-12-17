//! Framing and record linkage for a level's NXU static physics.

mod binary;
mod xml;

#[cfg(test)]
mod tests;

use super::{Actor, ActorRecord, ShapeRecord, StaticPhysics};
use crate::{bytes, tags};

const ACTOR_RECORD_SIZE: usize = 16;
const SHAPE_RECORD_SIZE: usize = 12;

fn trimmed_bytes(mut bytes: &[u8]) -> &[u8] {
    while let Some(&first) = bytes.first() {
        if tags::space(first) {
            bytes = &bytes[1..];
        } else {
            break;
        }
    }
    while let Some(&last) = bytes.last() {
        if tags::space(last) {
            bytes = &bytes[..bytes.len() - 1];
        } else {
            break;
        }
    }
    bytes
}

fn parse_i32(word: &str) -> Option<i32> {
    if word.starts_with('+') {
        return None;
    }
    word.parse::<i32>().ok()
}

fn xml_space(c: char) -> bool {
    c.is_ascii() && tags::space(c as u8)
}

/// Gives an actor and its shapes their record indices, and the actor its room, as `NXU_notifyActor` (`0x0082A6F0`)
/// points their `userData` at the records: a token not -1 takes the next record of its kind, `next`'s count.
fn link_actor(actor: &mut Actor, records: &[ActorRecord], user_properties: &str, next: &mut [i32; 2]) {
    let mut tokens = user_properties
        .split(|c| c == ',' || xml_space(c))
        .filter_map(parse_i32);
    let mut take = |kind: usize, token: i32| (token != -1).then(|| (next[kind] += 1, next[kind] - 1).1);
    let Some(token) = tokens.next() else {
        return;
    };
    actor.record = take(0, token).unwrap_or(-1);
    if let Ok(idx) = usize::try_from(actor.record)
        && let Some(rec) = records.get(idx)
    {
        actor.room = rec.room;
    }
    for (shape, token) in actor.shapes.iter_mut().zip(tokens) {
        shape.record = take(1, token).unwrap_or(-1);
    }
}

fn read_records(bytes: &[u8], mut at: usize, out: &mut StaticPhysics) -> bool {
    let Ok(actors) = bytes::u32_at(bytes, at, "actor record count") else {
        return false;
    };
    let actors = actors as usize;
    if actors > (bytes.len() - at - 4) / ACTOR_RECORD_SIZE {
        return false;
    }
    at += 4;
    out.actor_records.reserve(actors);
    for _ in 0..actors {
        out.actor_records.push(ActorRecord {
            first: bytes::i32_at(bytes, at, "actor record first").unwrap_or(-1),
            second: bytes::i32_at(bytes, at + 4, "actor record second").unwrap_or(0),
            room: bytes::i32_at(bytes, at + 8, "actor record room").unwrap_or(-1),
            sound: bytes::i32_at(bytes, at + 12, "actor record sound").unwrap_or(0),
        });
        at += ACTOR_RECORD_SIZE;
    }
    let Ok(shapes) = bytes::u32_at(bytes, at, "shape record count") else {
        return false;
    };
    let shapes = shapes as usize;
    if shapes > (bytes.len() - at - 4) / SHAPE_RECORD_SIZE {
        return false;
    }
    at += 4;
    out.shape_records.reserve(shapes);
    for _ in 0..shapes {
        out.shape_records.push(ShapeRecord {
            words: [
                bytes::u32_at(bytes, at, "shape record 0").unwrap_or(0),
                bytes::u32_at(bytes, at + 4, "shape record 1").unwrap_or(0),
                bytes::u32_at(bytes, at + 8, "shape record 2").unwrap_or(0),
            ],
        });
        at += SHAPE_RECORD_SIZE;
    }
    at == bytes.len()
}

/// Returns a level's static physics from an `.opf`'s bytes or `EnvStatPhysData`'s; `None` if they are not so framed.
/// A binary stream of a version without known block numbers, or that is damaged, gives the records alone.
pub fn static_physics_of(bytes: &[u8]) -> Option<StaticPhysics> {
    let total = bytes::u32_at(bytes, 0, "opf total length").ok()? as usize;
    let length = bytes::u32_at(bytes, 4, "opf stream length").ok()? as usize;
    if total != bytes.len() || length > bytes.len() - 8 {
        return None;
    }
    let mut out = StaticPhysics::default();
    if !read_records(bytes, 8 + length, &mut out) {
        return None;
    }
    let stream_bytes = &bytes[8..8 + length];
    out.xml = trimmed_bytes(stream_bytes).starts_with(b"<NXUSTREAM2>");
    if out.xml {
        let text = String::from_utf8_lossy(stream_bytes);
        xml::read_xml(&text, &mut out);
    } else {
        binary::read_binary(stream_bytes, &mut out);
    }
    Some(out)
}
