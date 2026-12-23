use super::registry::{Field, find};

/// A value a movie hands over, as far as a message's fields read it (the app's side turns Ruffle's into this).
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    String(String),
    Bool(bool),
    Number(f64),
    /// Undefined, null, an object or a list: no field reads them.
    Other,
}

/// What `CVTTSD2SI` gives for a number with no `i32` cut toward zero (NaN, an infinity, or out of range): the integer
/// indefinite, 0x80000000 (`_ftol2_sse` 0x008E34F0, at 0x008E3505).
pub const INT_INDEFINITE: i32 = i32::MIN;

/// A number as an int field reads it (`Messages::GFxValueDataStream::ReadInt32` 0x005271E0): the value's double cut
/// toward zero by `_ftol2_sse` 0x008E34F0 (`CVTTSD2SI`), [`INT_INDEFINITE`] where the cut is no `i32`.
pub fn int(v: f64) -> i32 {
    // The cut fits exactly when the double is above i32::MIN - 1 and below -i32::MIN (2^31); NaN fails both.
    let low = f64::from(i32::MIN);
    if v > low - 1.0 && v < -low {
        v as i32
    } else {
        INT_INDEFINITE
    }
}

/// What `FISTP qword` stores for a number with no `i64` cut toward zero (NaN, an infinity, or out of range): the
/// integer indefinite, 0x8000000000000000 (`ReadUInt32` 0x00527210, at 0x0052723F; the invalid operation masked).
pub const QWORD_INDEFINITE: i64 = i64::MIN;

/// A number as an unsigned field reads it (`Messages::GFxValueDataStream::ReadUInt32` 0x00527210): the value's double
/// cut toward zero into 64 bits (`FISTP qword` under round-toward-zero, 0x00527232-0x0052723F), [`QWORD_INDEFINITE`]
/// where the cut is no `i64`, and the low word of those kept (0x00527243): so -1 is 0xFFFFFFFF, and 2^32 is 0.
pub fn unsigned(v: f64) -> u32 {
    // The cut fits exactly from i64::MIN (-2^63, a double) up to below 2^63 (no double lies between -2^63 - 1 and
    // -2^63); NaN is in neither.
    let low = i64::MIN as f64;
    let whole = if (low..-low).contains(&v) {
        v as i64
    } else {
        QWORD_INDEFINITE
    };
    whole as u32
}

fn write_field(field: Field, value: &Value, out: &mut String) {
    use std::fmt::Write;
    match (field, value) {
        (Field::Text, Value::String(s)) => out.push_str(s),
        (Field::Bool, Value::Bool(b)) => out.push(if *b { '1' } else { '0' }),
        // `ReadBool` (0x005270F0) copies the byte at the value's payload (+8) whatever the value is: a number's is the
        // low byte of its 64 bits. A string's payload is a pointer and a number's is read as a pointer by
        // `ReadWString`: addresses, which are not reproducible; they read as 0 and empty.
        (Field::Bool, Value::Number(n)) => {
            let _ = write!(out, "{}", n.to_bits() as u8);
        }
        (Field::Bool, _) => out.push('0'),
        (Field::Int, Value::Number(n)) => {
            let _ = write!(out, "{}", int(*n));
        }
        (Field::Unsigned, Value::Number(n)) => {
            let _ = write!(out, "{}", unsigned(*n));
        }
        (Field::Float, Value::Number(n)) => {
            let _ = write!(out, "{}", *n as f32);
        }
        (Field::Text, _) => {}
        (Field::Int | Field::Unsigned | Field::Float, _) => out.push('0'),
    }
}

/// The field's text from a movie's value.
#[cfg(test)]
pub(super) fn field_text(field: Field, value: &Value) -> String {
    let mut out = String::new();
    write_field(field, value, &mut out);
    out
}

/// The messages of other systems whose handlers read a string of their text as the exe's text stream reads one
/// ([`InputStringStream::read_string`]), each by its class's name without `Message`: `SetQuickslotMessage` (its `Read`
/// 0x0070AEA0 takes three unsigned ints, then the item's tag and its template as strings;
/// [`parse_set_quickslot_args`]) and `ShowItemExamineMessage` (its `Read` 0x0071FF60 takes the item's token as a
/// string, then two bools; `crate::gui::panels::examine::show`). Every other handler of a message without listed
/// fields that takes a string cuts its text at spaces and takes a word, or the rest of the line, as it stands.
const READ_BY_STREAM: [&str; 2] = ["SetQuickslot", "ShowItemExamine"];

/// Whether the message a movie names (`<path>.<name>`, with or without the class's `Message`) is one of
/// [`READ_BY_STREAM`].
fn read_by_stream(name: &str) -> bool {
    let class = name.rsplit('.').next().unwrap_or(name);
    READ_BY_STREAM.contains(&class.strip_suffix("Message").unwrap_or(class))
}

/// A value of a message whose fields Paragon does not list (another system's, read by its own handler as text), written
/// the way that handler reads it. In the exe a `SendMessage` call's values never pass through text: `FromGFxValues`
/// (0x00524D40) has the message read them from the values themselves, a string field taking its value whole
/// (`GFxValueDataStream::ReadString` 0x005270A0), empty or with spaces in it. Here the line of text stands between the
/// call and the handler, so a string is written to come out of the handler's own reading whole:
/// - `quoted` (a handler that reads by [`InputStringStream`], [`read_by_stream`]): between double quotes where it is
///   empty or holds whitespace, which is what [`InputStringStream::read_string`] needs to give it back as one field and
///   keep the fields after it in their places;
/// - else as it is: a handler that cuts at spaces takes a quote as part of the value, and one that takes the rest of
///   the line has a string with spaces whole already.
fn write_plain(value: &Value, quoted: bool, out: &mut String) {
    use std::fmt::Write;
    match value {
        Value::String(s) if quoted && (s.is_empty() || s.chars().any(char::is_whitespace)) => {
            out.push('"');
            out.push_str(s);
            out.push('"');
        }
        Value::String(s) => out.push_str(s),
        Value::Bool(b) => out.push(if *b { '1' } else { '0' }),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        _ => {}
    }
}

/// `std::wistream::operator>>(bool &)` (0x004887C0, without `boolalpha`): skips leading whitespace and parses a
/// base-10 signed integer prefix (stopping at the first non-digit). `0` yields `Some(false)`, `1` yields `Some(true)`,
/// and any other number, non-numeric text (such as `"false"` or `"true"`), or overflow returns `None`.
pub fn parse_istream_bool(rest: &mut &str) -> Option<bool> {
    let mut cursor = *rest;
    let value = crate::game::combat::read_int(&mut cursor)?;
    match value {
        0 => {
            *rest = cursor;
            Some(false)
        }
        1 => {
            *rest = cursor;
            Some(true)
        }
        _ => None,
    }
}

/// Reader over text message arguments matching `Messages::InputStringDataStream` (`InputStringDataStream.cpp`): tracks
/// a `failed` flag so a failed extraction suppresses subsequent reads on the same stream, as `std::wstringstream` does.
#[derive(Clone, Debug)]
pub struct InputStringStream<'a> {
    rest: &'a str,
    failed: bool,
}

impl<'a> InputStringStream<'a> {
    pub const fn new(text: &'a str) -> Self {
        Self {
            rest: text,
            failed: false,
        }
    }

    pub const fn is_failed(&self) -> bool {
        self.failed
    }

    /// `InputStringDataStream::ReadString` (0x004EAB70): skips leading whitespace; if the next character is `'"'`,
    /// reads up to the matching closing `'"'` (at most 255 UTF-16 code units, matching `wchar_t buf[256]`);
    /// otherwise reads the next whitespace-delimited token.
    pub fn read_string(&mut self) -> Option<&'a str> {
        if self.failed {
            return None;
        }
        let s = self.rest.trim_start();
        if s.is_empty() {
            self.rest = s;
            self.failed = true;
            return None;
        }
        if let Some(after_open) = s.strip_prefix('"') {
            const MAX_UNITS: usize = 255;
            let mut units = 0;
            let mut end_byte = after_open.len();
            let mut closed = false;
            let mut overflowed = false;
            for (idx, ch) in after_open.char_indices() {
                if ch == '"' {
                    end_byte = idx;
                    closed = true;
                    break;
                }
                let next_units = units + ch.len_utf16();
                if next_units > MAX_UNITS {
                    end_byte = idx;
                    overflowed = true;
                    break;
                }
                units = next_units;
            }
            let token = &after_open[..end_byte];
            if closed {
                self.rest = &after_open[end_byte + 1..];
            } else {
                self.rest = &after_open[end_byte..];
                if overflowed {
                    self.failed = true;
                }
            }
            Some(token)
        } else {
            let end = s.find(char::is_whitespace).unwrap_or(s.len());
            self.rest = &s[end..];
            Some(&s[..end])
        }
    }

    /// `InputStringDataStream::ReadBool` (0x004EAC00): extracts a boolean via [`parse_istream_bool`], setting the
    /// stream's failed state on parse failure so subsequent reads also fail.
    pub fn read_bool(&mut self) -> Option<bool> {
        if self.failed {
            return None;
        }
        let Some(value) = parse_istream_bool(&mut self.rest) else {
            self.failed = true;
            return None;
        };
        Some(value)
    }

    /// `InputStringDataStream::ReadInt32` (0x004EAC30): extracts a signed 32-bit decimal integer, setting the
    /// stream's failed state on failure.
    pub fn read_i32(&mut self) -> Option<i32> {
        if self.failed {
            return None;
        }
        let Some(value) = crate::game::combat::read_int(&mut self.rest) else {
            self.failed = true;
            return None;
        };
        Some(value)
    }

    /// `InputStringDataStream::ReadUInt32` (0x004EAC40): extracts an unsigned 32-bit decimal integer, setting the
    /// stream's failed state on failure.
    pub fn read_u32(&mut self) -> Option<u32> {
        if self.failed {
            return None;
        }
        let Some(value) = crate::game::combat::read_unsigned(&mut self.rest) else {
            self.failed = true;
            return None;
        };
        Some(value)
    }
}

/// Parses the arguments of `GUI.SelectedChar.SetQuickslot <creature> <slot> <ability> [<itemTag> <template>]` using
/// [`InputStringStream`], preserving quoted empty or whitespace-containing tags and templates.
pub fn parse_set_quickslot_args(args: &str) -> Option<(u32, i32, i32, &str, &str)> {
    let mut stream = InputStringStream::new(args);
    let creature = stream.read_u32()?;
    let slot = stream.read_i32()?;
    let ability = stream.read_i32()?;
    let tag = stream.read_string().unwrap_or_default();
    let template = stream.read_string().unwrap_or_default();
    Some((creature, slot, ability, tag, template))
}

/// Parses console `GUI.AssignToBattleMenuMessage <slot> <ability> [<item tag> <template>]` arguments.
pub fn parse_assign_battle_menu_args(args: &str) -> Option<(i32, i32, &str, &str)> {
    let mut stream = InputStringStream::new(args);
    let slot = stream.read_i32()?;
    let ability = stream.read_i32()?;
    let tag = stream.read_string().unwrap_or_default();
    let template = stream.read_string().unwrap_or_default();
    Some((slot, ability, tag, template))
}

/// `ExternalInterface.call("SendMessage", "<path>.<name>", values...)` (0x0051C83B: the count not 0 and the first value
/// a string, else nothing) as the text the handlers take. The handlers take no value past a message's fields.
pub fn from_values(values: &[Value]) -> Option<String> {
    let (Value::String(name), rest) = values.split_first()? else {
        return None;
    };
    let fields = find(name).and_then(|m| m.fields);
    let mut out = name.clone();
    if let Some(fields) = fields {
        for (field, value) in fields.iter().zip(rest) {
            out.push(' ');
            write_field(*field, value, &mut out);
        }
    } else {
        let quoted = read_by_stream(name);
        for value in rest {
            out.push(' ');
            write_plain(value, quoted, &mut out);
        }
    }
    Some(out)
}

/// A `SetCursorMessage` as the movies' text has it, its cursor name (`GUISystem::HandleMessage_SetCursorMessage`
/// 0x00523940 hands the message's string, +4, to `GUISystem::SetCursor` 0x00523960): empty when the message carries
/// none, which is the interface's own cursor. None for any other message, and for one not sent to the GUI system: the
/// movie's `SendMessage` finds its receiver by the path before the last dot (`FromCallbackText` 0x00524BE0,
/// `BuildSendMessage` 0x00524E30: `TokenManager::Find`, no message without a token), and the GUI system's token is
/// `GUI` (`GUISystem::Initialize` 0x00523DD0 registers `s_name`), the one receiver with the handler
/// (`GameModeController` forwards only `GUIMessage`s, 0x006400E0, which this is not).
pub fn set_cursor_name(message: &str) -> Option<String> {
    let (head, rest) = message.split_once(char::is_whitespace).unwrap_or((message, ""));
    let (receiver, name) = head.rsplit_once('.')?;
    (receiver == "GUI" && find(name)?.name == "SetCursorMessage").then(|| rest.trim().to_owned())
}
