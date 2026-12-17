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

/// A value of a message whose fields Paragon does not list (another system's, read by its own handler as text): as the
/// fscommand's route would write it.
fn write_plain(value: &Value, out: &mut String) {
    use std::fmt::Write;
    match value {
        Value::String(s) => out.push_str(s),
        Value::Bool(b) => out.push(if *b { '1' } else { '0' }),
        Value::Number(n) => {
            let _ = write!(out, "{n}");
        }
        _ => {}
    }
}

/// `ExternalInterface.call("SendMessage", "<path>.<name>", values...)` (0x0051C83B: the count not 0 and the first value
/// a string, else nothing) as the text the handlers take. The handlers take no value past a message's fields.
pub fn from_values(values: &[Value]) -> Option<String> {
    let (Value::String(name), rest) = values.split_first()? else {
        return None;
    };
    let fields = find(name).and_then(|m| m.fields);
    let mut out = name.clone();
    match fields {
        Some(fields) => {
            for (field, value) in fields.iter().zip(rest) {
                out.push(' ');
                write_field(*field, value, &mut out);
            }
        }
        None => {
            for value in rest {
                out.push(' ');
                write_plain(value, &mut out);
            }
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
