use super::{DeviceState, DeviceValue, SamplerType, SamplerValue};
use crate::{crt, tags};

/// The fallback of `0x004F98B0` and `0x004F9F10` for a text that is no name: `WideToLong` (`wcstoul` base 0,
/// `0x004C0990`), and if that is 0 then a float's bits (`0x004F9DA6` to `0x004F9DCD`).
fn number_bits(text: &str) -> u32 {
    let whole = crt::wcstoul(text, 0);
    if whole != 0 {
        return whole;
    }
    let s = text.trim_start_matches([' ', '\t', '\n', '\x0B', '\x0C', '\r']);
    let s = s.strip_prefix('+').unwrap_or(s);
    if let Some((real, _)) = tags::from_chars(s)
        && real != 0.0
    {
        return real.to_bits();
    }
    0
}

/// Returns an attribute's value with its name matched in any case: the engine compares attribute names with `__wcsicmp`
/// Returns the state a name (`"DS_CULLMODE"`) gives, matched whole and with case; `None` where the engine gives `-1`
/// and drops the entry.
pub fn parse_device_state(name: &str) -> Option<DeviceState> {
    DeviceState::from_name(name)
}

/// Returns the type a name (`"SAMP_ADDRESSU"`) gives. `SAMP_MAXANISOTROPY` gives `None`.
pub fn parse_sampler_type(name: &str) -> Option<SamplerType> {
    SamplerType::from_name(name)
}

/// Returns a `DeviceState`'s value as the engine takes it: a name (`"CULL_CW"`, `"TRUE"`, `"FALSE"`) matched whole
/// and with case; else the text as an integer (`wcstoul`, base 0, so `"1.0"` is `1` and `"0x10"` is `16`); if that is
/// `0`, as a float whose bits are returned. Text that parses to nothing is `0`.
pub fn parse_device_value(text: &str) -> u32 {
    if let Some(code) = DeviceValue::from_name(text) {
        return code as u32;
    }
    if text == "TRUE" {
        return 1;
    }
    if text == "FALSE" {
        return 0;
    }
    number_bits(text)
}

/// Returns a `SamplerState`'s value the same way, over the sampler names.
pub fn parse_sampler_value(text: &str) -> u32 {
    if let Some(code) = SamplerValue::from_name(text) {
        return code as u32;
    }
    number_bits(text)
}
