use super::BUTTONS;

/// What an accepted box writes to the layer's `Filter` (+0x130): 1, whatever the box (`PUSH EBX` with BL 1,
/// 0x00606C2A).
const POPUP_FILTER: &str = "1";

/// ShowPopup's fill of the layer for the box it takes: `SetPopupData` (0x00606C16), then `Filter` set
/// to 1 (`POPUP_FILTER`, 0x00606C2B).
pub fn show_popup_layer(layer: &mut PopupLayer, data: &PopupData) {
    write_popup_layer(layer, Some(data), POPUP_FILTER);
}

/// Reset all `GUIPopupLayer.*` attributes to their `ResetPopup` (0x00708C70) defaults so stale
/// dialog state never leaks across screen teardown, save loads, or campaign switches.
pub fn reset_popup_layer(layer: &mut PopupLayer) {
    write_popup_layer(layer, None, "0");
}

macro_rules! layer_attributes {
    ($(($name:literal, $value:literal)),+ $(,)?) => {
        /// The attributes `ResetPopup` (0x00708C70) sets, each with the value it gives.
        pub const ATTRIBUTES: [(&str, &str); 23] = [$(($name, $value)),+];
    };
}

layer_attributes!(
    ("DialogBoxText", ""),
    ("NumButtons", "0"),
    ("InputBox", "0"),
    ("InputText", ""),
    ("Filter", "0"),
    ("Checkbox", "0"),
    ("CheckboxText", ""),
    ("CheckboxControlledAttribute", ""),
    ("PickerList", ""),
    ("PickerDescriptions", ""),
    ("PickerDefault", "0"),
    ("PickerResult", "0"),
    ("Label0", ""),
    ("Callback0", ""),
    ("Label1", ""),
    ("Callback1", ""),
    ("Label2", ""),
    ("Callback2", ""),
    ("Label3", ""),
    ("Callback3", ""),
    ("ItemSplitAmount", "0"),
    ("ItemSplitMax", "0"),
    // The id's -1, as an unsigned attribute reads it (`Attribute<unsigned int, ObjectIDMemberLookup>`, its text and
    // GetNumber).
    ("ItemStack", "4294967295"),
);

/// Typed storage for `GUIPopupLayer`'s 23 dialog/split attributes (`GUI::GUIPopupLayer` 0x00709C30).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PopupLayer {
    values: [String; ATTRIBUTES.len()],
}

impl Default for PopupLayer {
    fn default() -> Self {
        Self {
            values: ATTRIBUTES.map(|(_, default)| default.to_owned()),
        }
    }
}

impl PopupLayer {
    pub fn get(&self, name: &str) -> Option<String> {
        let idx = ATTRIBUTES.iter().position(|(n, _)| *n == name)?;
        Some(self.values[idx].clone())
    }

    pub fn set(&mut self, name: &str, value: &str) -> bool {
        let Some(idx) = ATTRIBUTES.iter().position(|(n, _)| *n == name) else {
            return false;
        };
        value.clone_into(&mut self.values[idx]);
        true
    }

    pub fn input_text(&self) -> &str {
        &self.values[3]
    }

    pub fn set_input_text(&mut self, value: &str) {
        value.clone_into(&mut self.values[3]);
    }

    pub fn item_stack(&self) -> &str {
        &self.values[22]
    }
}

/// What a box fills the layer with (`PopupData`, its texts resolved): the message (+0x0), the buttons' labels (+0x28
/// on, 0x28 apart) and callbacks (+0xC8 on, 0x1C apart), whether it has an input field (+0x138) and the field's text
/// (+0x13C).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PopupData {
    pub message: String,
    pub labels: [String; BUTTONS],
    pub callbacks: [String; BUTTONS],
    pub input: bool,
    pub input_text: String,
}

/// `GUI::GUIPopupLayer::SetPopupData` (0x00709280): `NumButtons` counts labels before the first empty one. The
/// message, all four labels and callbacks (past the count too), and both input fields come from the box. The
/// remaining attributes use their `ResetPopup` defaults, with `ShowPopup` overriding `Filter`.
fn write_popup_layer(layer: &mut PopupLayer, data: Option<&PopupData>, filter: &str) {
    let buttons = data.map_or(0, |data| {
        data.labels.iter().take_while(|label| !label.is_empty()).count()
    });
    for ((name, default), slot) in ATTRIBUTES.into_iter().zip(&mut layer.values) {
        let value = match (name, data) {
            ("Filter", _) => filter,
            ("NumButtons", Some(_)) => ["0", "1", "2", "3", "4"][buttons],
            ("DialogBoxText", Some(data)) => &data.message,
            ("InputBox", Some(data)) if data.input => "1",
            ("InputText", Some(data)) => &data.input_text,
            ("Label0", Some(data)) => &data.labels[0],
            ("Label1", Some(data)) => &data.labels[1],
            ("Label2", Some(data)) => &data.labels[2],
            ("Label3", Some(data)) => &data.labels[3],
            ("Callback0", Some(data)) => &data.callbacks[0],
            ("Callback1", Some(data)) => &data.callbacks[1],
            ("Callback2", Some(data)) => &data.callbacks[2],
            ("Callback3", Some(data)) => &data.callbacks[3],
            _ => default,
        };
        if slot != value {
            slot.clear();
            slot.push_str(value);
        }
    }
}

/// What an attribute of the layer answers before anything writes it (the constructor 0x00709C30: strings empty, numbers
/// 0, the stack's id -1); none for a name it does not have.
pub fn unset(name: &str) -> Option<String> {
    ATTRIBUTES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, value)| (*value).to_owned())
}

#[cfg(test)]
mod tests;
