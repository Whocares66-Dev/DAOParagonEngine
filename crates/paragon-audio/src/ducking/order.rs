//! `#duck:` order parsing (`SoundEventInstance::ParseEventParameters` 0x005B9750).

use crate::event_properties::decibels_to_gain;
use crate::mixer::DUCK_PREFIX;
use crate::mixer::order_rest;
use crate::mixer::past_comma;
use crate::mixer::without_spaces;

/// One `#duck:` order.
#[derive(Clone, Debug, PartialEq)]
pub struct DuckOrder {
    pub category: String,
    pub attack: f32,
    pub hold: f32,
    pub release: f32,
    pub gain: f32,
    /// The duck's pitch (+0x20), the raw units the event's pitch is set in (`ApplyVolumeAndPitch` 0x005C3D10), 0 where
    /// the order has no sixth field.
    pub pitch: f32,
}

/// The float 0.001 the parse multiplies a duck's attack, hold and release by, milliseconds to seconds: the exe's is the
/// double at 0x00AE7118 (`FMUL` at 0x005B997B, 0x005B99E1 and 0x005B9A47; the music delay's at 0x005B9FD9), which holds
/// this float widened, and the product of two floats is exact in a double, so the float product rounds to the same
/// float.
pub(crate) const MS_TO_SECONDS: f32 = 0.001;

/// A `#duck:` order of an event's parameter name (`SoundEventInstance::ParseEventParameters` 0x005B9750). The order's
/// rest ([`order_rest`]) before its first comma, its spaces removed (0x005B98BB, 0x005B9922), is the category (the
/// whole rest where it has no comma: `Left` with `Find`'s -1, which `ECString::Left` 0x004C30F0 clamps to the length).
/// Each of the attack, hold and release (+0x24, +0x28, +0x2C) is then the number the rest past the next comma starts
/// with (`ForScript_StringToFloat` 0x004C09D0, [`paragon_math::parse::wcstod_f32`]) times 0.001 to seconds, and
/// the dB after them (+0x1C) a gain by `Audio::DecibelsToGain` (0x005B6110, [`decibels_to_gain`]); where a comma is
/// missing the rest is kept and read again (`past_comma`), so the last number present stands for those after it. An
/// order with a negative release, hold or attack, or a gain outside 0 to 1, is dropped, not kept on the instance (the
/// tests at 0x005B9B24..0x005B9B50, the record deleted and the project's name logged instead of the `push_back` into
/// +0x78).
///
/// The optional sixth field, past a comma after the dB (0x005B9A9B: read only where one follows), is the duck's pitch
/// (+0x20), which `SoundDuck::Update` 0x005B6270 ramps and `SetCategory` 0x005C3A80 keeps the largest of
/// (`audio_categories/CustomDucking/TestDuck` has one).
pub fn parse_duck_order(name: &str) -> Option<DuckOrder> {
    let rest = order_rest(name, DUCK_PREFIX)?;
    let attack_field = past_comma(rest);
    let hold_field = past_comma(attack_field);
    let release_field = past_comma(hold_field);
    let db_field = past_comma(release_field);
    let attack = paragon_math::parse::wcstod_f32(attack_field) * MS_TO_SECONDS;
    let hold = paragon_math::parse::wcstod_f32(hold_field) * MS_TO_SECONDS;
    let release = paragon_math::parse::wcstod_f32(release_field) * MS_TO_SECONDS;
    let gain = decibels_to_gain(paragon_math::parse::wcstod_f32(db_field));
    let pitch = db_field
        .find(',')
        .map_or(0.0, |_| paragon_math::parse::wcstod_f32(past_comma(db_field)));
    let refused = release < 0.0 || hold < 0.0 || attack < 0.0 || gain > 1.0 || gain < 0.0;
    if refused {
        return None;
    }
    let mut category = without_spaces(rest.find(',').map_or(rest, |cut| &rest[..cut]));
    category.make_ascii_lowercase(); // empty: every category (0x005C3A90)
    Some(DuckOrder {
        category,
        attack,
        hold,
        release,
        gain,
        pitch,
    })
}
