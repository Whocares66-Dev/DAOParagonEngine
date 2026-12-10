//! script.ldf's `EVENT_TYPE_DIALOGUE`: a creature reached its conversation target and begins speaking.

use crate::scripting::events::EventData;

/// Its type number (0x12).
pub const KIND: i32 = 18;

/// `CSSubActionHandler::Talk` (0x007A3700, 0x007A37C0..0x007A37DA): target the conversation target, creator the
/// speaker, copying the start-conversation command's ints, floats, objects, and strings.
pub fn talk(
    speaker: u32,
    target: u32,
    ints: Vec<i32>,
    floats: Vec<f32>,
    objects: Vec<u32>,
    strings: Vec<String>,
) -> EventData {
    let mut e = EventData::new(KIND);
    e.target = target;
    e.creator = speaker;
    e.data.set_ints(ints);
    e.data.set_floats(floats);
    e.data.set_objects(objects);
    e.data.set_strings(strings);
    e
}
