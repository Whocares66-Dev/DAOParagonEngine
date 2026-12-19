use super::{ActionKeys, Answer, Devices, Pressed};
use crate::tables::{NumberedInput, REGISTRATIONS, Registration};
use crate::word::{Device, InputWord, Modifiers};
use std::collections::HashMap;

/// One binding of a numbered input: one key, or two held together.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    first: InputWord,
    second: Option<InputWord>,
}

impl Binding {
    fn is_down(self, devices: &Devices<'_, impl Pressed>) -> bool {
        !self.first.is_none() && devices.down(self.first) && self.second.is_none_or(|s| devices.down(s))
    }
}

fn modifier_variants<T>(
    first: InputWord,
    any_modifiers: bool,
    exact: T,
    with_modifiers: impl FnMut(Modifiers) -> T,
) -> impl Iterator<Item = T> {
    let expand = any_modifiers && matches!(first.device(), Some(Device::Keyboard | Device::Mouse));
    expand
        .then(Modifiers::every)
        .into_iter()
        .flatten()
        .map(with_modifiers)
        .chain((!expand).then_some(exact))
}

/// `Input::BindWithModifierVariants` (0x00892850): the words a fixed key is bound under, each appended to its input's
/// bindings (`AppendBinding` 0x00892210). Without `any_modifiers`, the key as given, its modifiers to be held exactly.
/// With it, a keyboard or mouse word once under each Shift, Ctrl and Alt combination, so it is down whatever is held;
/// an axis or numbered-input word as given (0x0089287F, 0x00892D64).
///
/// Left: the exe's order of the eight (none, Shift, Alt, Ctrl, ...) is not kept, as nothing reads a single input's
/// bindings in order past the first, the modifier-free one in both. The exe rebuilds each variant from the code alone,
/// and binds nothing for a word of no device; every any-modifier key of [`REGISTRATIONS`] is a plain keyboard or mouse
/// word, so neither is met.
pub fn bind_with_modifier_variants(key: InputWord, any_modifiers: bool) -> Vec<InputWord> {
    modifier_variants(key, any_modifiers, key, |m| key.with(m)).collect()
}

/// `Input::BindPairWithModifierVariants` (0x00892DC0): the chords two fixed keys are bound under, first and second,
/// each appended to its input's bindings (`AppendBindingPair` 0x008922A0) and down while both words are. Without
/// `any_modifiers`, the pair as given. With it and a keyboard or mouse first word, the pair once under each Shift, Ctrl
/// and Alt combination, the same on both words; with an axis or numbered-input first word, as given (0x00892DF0,
/// 0x00893763).
///
/// Left: as [`bind_with_modifier_variants`], the order of the eight (0x00892E0E: none, Shift, Alt, Ctrl, ...; the
/// first, all `AxisPair` 0x00892670 reads, is the modifier-free pair in both) and the code-only rebuild (0x00892E1E).
/// The exe also gives the second word the first's device (one maker for both, 0x00892E3B) and, with the flag, binds
/// nothing for a first word of no device (0x00892E08); both chords of [`REGISTRATIONS`] are two plain mouse buttons, so
/// none of these is met.
pub fn bind_pair_with_modifier_variants(
    first: InputWord,
    second: InputWord,
    any_modifiers: bool,
) -> Vec<(InputWord, InputWord)> {
    modifier_variants(first, any_modifiers, (first, second), |m| {
        (first.with(m), second.with(m))
    })
    .collect()
}

/// Each numbered input's bindings.
#[derive(Clone, Debug, Default)]
pub struct Bindings(HashMap<NumberedInput, Vec<Binding>>);

/// The numbered inputs' answers for a frame ([`Bindings::read`]).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    /// Stick axes through the same groups and bindings as the buttons.
    pub floats: Vec<(NumberedInput, f32)>,
    /// Non-zero integer values from the first binding's first key (`Input::IntValue` 0x008924F0).
    pub ints: Vec<(NumberedInput, i32)>,
    /// The inputs down (`IsDown` 0x00892340).
    pub down: Vec<NumberedInput>,
    /// Each pair-bound input's `AxisPair` (0x00892670).
    pub pairs: Vec<(NumberedInput, (i32, i32))>,
}

impl Bindings {
    pub fn build(keys: &ActionKeys) -> Self {
        let mut b = Self::default();
        for r in REGISTRATIONS {
            match *r {
                Registration::Input { action, input } => {
                    for slot in 0..2 {
                        b.add(input, keys.get(action, slot), None, false);
                    }
                }
                Registration::Bind {
                    key,
                    input,
                    any_modifiers,
                } => b.add(input, key, None, any_modifiers),
                Registration::BindChord {
                    first,
                    second,
                    input,
                    any_modifiers,
                } => b.add(input, first, Some(second), any_modifiers),
                Registration::Binding { key, input } => b.add_binding(input, key),
                Registration::BindingPair { first, second, input } => b.add_binding_pair(input, first, second),
                _ => {}
            }
        }
        b
    }

    /// `Input::AddBinding` (0x008937D0): the word, exactly as given (its modifiers to be held exactly), joins the
    /// input's bindings after those it has, a single key with no second (`AppendBinding` 0x00892210,
    /// `InputBinding(int)` 0x008910A0).
    pub fn add_binding(&mut self, input: NumberedInput, key: InputWord) {
        self.add(input, key, None, false);
    }

    /// `Input::AddBindingPair` (0x008937F0): the two words, exactly as given (no modifier variants), join the input's
    /// bindings after those it has as one chord, first and second, down while both are (`AppendBindingPair`
    /// 0x008922A0, `InputBinding(int,int)` 0x008910C0); an axis pair's first binding is what `AxisPair` (0x00892670)
    /// reads.
    pub fn add_binding_pair(&mut self, input: NumberedInput, first: InputWord, second: InputWord) {
        self.add(input, first, Some(second), false);
    }

    /// Appends a key, or a chord with `second`, to the input's bindings, under every modifier mix with
    /// `any_modifiers` ([`bind_with_modifier_variants`], [`bind_pair_with_modifier_variants`]).
    fn add(&mut self, input: NumberedInput, first: InputWord, second: Option<InputWord>, any_modifiers: bool) {
        let exact = Binding { first, second };
        self.0
            .entry(input)
            .or_default()
            .extend(modifier_variants(first, any_modifiers, exact, |m| Binding {
                first: first.with(m),
                second: second.map(|s| s.with(m)),
            }));
    }

    /// The frame's numbered inputs through the groups' gate (`allows`, `AllowsInput`): `IsDown` (0x00892340) for each,
    /// any binding down and a chord's both; and `Input::AxisPair` (0x00892670) for each whose first binding has both
    /// keys, the two keys' values as ints, each key's state from `DeviceStates::GetInputState` whatever the binding's
    /// chord flag (AxisPair asks only `InputBinding::FirstKey` and `SecondKey`). An input the groups bar answers
    /// neither.
    pub fn read<P: Pressed>(&self, devices: &Devices<'_, P>, allows: impl Fn(NumberedInput) -> bool) -> Frame {
        let mut frame = Frame::default();
        for (input, list) in &self.0 {
            if !allows(*input) {
                continue;
            }
            if list.iter().any(|b| b.is_down(devices)) {
                frame.down.push(*input);
            }
            let Some(&Binding { first, second }) = list.first().filter(|b| !b.first.is_none()) else {
                continue;
            };
            // Input::FloatValue (0x008925B0) reads only the first binding's first key. Stick axes are
            // the only floating-point device values. An unanswered or barred axis reads as zero.
            if first.device() == Some(Device::Gamepad)
                && let Some(Answer::Float(value)) = devices.state(first)
            {
                frame.floats.push((*input, value));
            }
            // Input::IntValue (0x008924F0) reads only the first binding's first key as an integer (`Answer::AsInt`).
            let int_value = devices.value(first);
            if int_value != 0 {
                frame.ints.push((*input, int_value));
            }
            if let Some(second) = second.filter(|s| !s.is_none()) {
                frame
                    .pairs
                    .push((*input, (devices.value(first), devices.value(second))));
            }
        }
        frame
    }
}

#[cfg(test)]
mod tests;
