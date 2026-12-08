use super::codes::strtol;
use super::{
    DeviceEntry, SamplerEntry, State, parse_device_state, parse_device_value, parse_sampler_type, parse_sampler_value,
};
use crate::tags;

/// Returns an attribute's value with its name matched in any case: the engine compares attribute names with `__wcsicmp`
/// (`ReadAttributes` `0x0050DDE0`), and 8 shipped files write `value=`.
fn attr(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let wanted = name.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower.get(from..).and_then(|rest| rest.find(&wanted)) {
        let at = from + found;
        if at > 0
            && tags::space(tag.as_bytes()[at - 1])
            && let Some(value) = tags::attribute(&tag[at - 1..], &tag[at..at + wanted.len()])
        {
            return Some(value);
        }
        from = at + 1;
    }
    None
}

/// `wcstol(s, 0, 10)` (`0x008E642D`): the stage of a `SamplerState`, `-1` where it gives none.
fn stage_of(text: Option<&str>) -> i32 {
    text.map_or(-1, |s| strtol(s, 10) as i32)
}
#[derive(Default)]
struct Reader {
    out: State,
    seen: bool,
}

impl Reader {
    fn take(&mut self, tag: &str) {
        if tag.starts_with('/') {
            return;
        }
        let element = tags::element_of(tag);
        if element.eq_ignore_ascii_case("materialstate") {
            // The first one makes the state, a later one is ignored (0x0050EF0F-0x0050EF21);
            // its name is Name, or ID (0x0050E175).
            if !self.seen {
                self.seen = true;
                self.out.name = attr(tag, "Name").or_else(|| attr(tag, "ID")).unwrap_or_default();
            }
        } else if element == "DeviceState" && self.seen {
            self.device(tag);
        } else if element == "SamplerState" && self.seen {
            self.sampler(tag);
        }
    }

    fn device(&mut self, tag: &str) {
        let state_name = attr(tag, "State").unwrap_or_default();
        let Some(state) = parse_device_state(&state_name) else {
            self.out.dropped += 1;
            return;
        };
        let value_text = attr(tag, "Value").unwrap_or_default();
        self.out.device.push(DeviceEntry {
            state,
            value: parse_device_value(&value_text),
        });
    }

    fn sampler(&mut self, tag: &str) {
        let type_name = attr(tag, "State").unwrap_or_default();
        let Some(sampler_type) = parse_sampler_type(&type_name) else {
            self.out.dropped += 1;
            return;
        };
        let texture = attr(tag, "SamplerName").unwrap_or_default();
        let stage = if texture.is_empty() {
            stage_of(attr(tag, "Stage").as_deref())
        } else {
            0
        };
        if stage == -1 {
            self.out.dropped += 1;
            return;
        }
        let value_text = attr(tag, "Value").unwrap_or_default();
        self.out.samplers.push(SamplerEntry {
            stage,
            texture,
            sampler_type,
            value: parse_sampler_value(&value_text),
        });
    }

    fn done(self) -> Option<State> {
        self.seen.then_some(self.out)
    }
}

/// Reads a state file's bytes (a BOM and comments are fine); `None` where the text has no `MaterialState` element.
pub fn read(bytes: &[u8]) -> Option<State> {
    read_str(&String::from_utf8_lossy(bytes))
}

/// Reads a state file's text (a BOM and comments are fine); `None` where the text has no `MaterialState` element.
pub fn read_str(text: &str) -> Option<State> {
    let mut reader = Reader::default();
    for tag in tags::tags(text) {
        reader.take(tag);
    }
    reader.done()
}
