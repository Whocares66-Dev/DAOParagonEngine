use super::*;
use crate::gui::panels::popup::show_popup_buttons;

const TEXTS: [&str; 14] = [
    "DialogBoxText",
    "InputText",
    "CheckboxText",
    "CheckboxControlledAttribute",
    "PickerList",
    "PickerDescriptions",
    "Label0",
    "Callback0",
    "Label1",
    "Callback1",
    "Label2",
    "Callback2",
    "Label3",
    "Callback3",
];
const NUMBERS: [&str; 8] = [
    "NumButtons",
    "InputBox",
    "Checkbox",
    "PickerDefault",
    "PickerResult",
    "ItemSplitAmount",
    "ItemSplitMax",
    "Filter",
];

/// A layer an earlier box filled: every attribute written with something.
fn filled() -> HashMap<String, String> {
    TEXTS
        .iter()
        .chain(NUMBERS.iter())
        .chain(["ItemStack"].iter())
        .map(|n| (format!("GUIPopupLayer.{n}"), "5".to_owned()))
        .collect()
}

/// `ResetPopup` 0x00708C70: every text attribute is emptied whatever the earlier box left (0x00708C97 on), every
/// number but ItemStack is 0 (0x00708CE2 and the like, Filter last at 0x0070905E), ItemStack is -1, read as an
/// unsigned id (0x0070904C); the layer's 23 attributes and no others are written, nothing else made or touched.
#[test]
fn the_reset_writes_the_layers_attributes_to_their_first_values() {
    let mut written = filled();
    write_popup_layer(&mut written, None, "0");
    for name in TEXTS {
        assert_eq!(written[&format!("GUIPopupLayer.{name}")], "", "{name}");
    }
    for name in NUMBERS {
        assert_eq!(written[&format!("GUIPopupLayer.{name}")], "0", "{name}");
    }
    assert_eq!(written["GUIPopupLayer.ItemStack"], u32::MAX.to_string());

    let mut written = HashMap::new();
    written.insert("GUI.Other".to_owned(), "1".to_owned());
    write_popup_layer(&mut written, None, "0");
    assert_eq!(written.len(), 24);
    assert_eq!(written["GUI.Other"], "1");
    assert!(!written.contains_key("GUIPopupLayer.NoSuch"));
}

/// The layer's constructor (0x00709C30; the texts 0x00709CDD-0x00709FA6, the numbers 0x00709D06-0x00709FDC,
/// ItemStack -1 as an unsigned id at 0x00709FEC): every text attribute is empty, every number but ItemStack 0, and
/// the 23 names (0x0070A070-0x0070A957) and no others are the layer's. An unwritten attribute reads what a reset
/// one holds.
#[test]
fn a_new_layers_attributes_are_those_the_reset_gives() {
    for name in TEXTS {
        assert_eq!(unset(name).as_deref(), Some(""), "{name}");
    }
    for name in NUMBERS {
        assert_eq!(unset(name).as_deref(), Some("0"), "{name}");
    }
    assert_eq!(unset("ItemStack"), Some(u32::MAX.to_string()));
    assert_eq!(ATTRIBUTES.len(), 23);
    for name in ["NoSuch", "PopupLayer", "ScriptDialogResult", "dialogboxtext", ""] {
        assert_eq!(unset(name), None, "{name}");
    }
    let mut written = filled();
    write_popup_layer(&mut written, None, "0");
    for (name, _) in ATTRIBUTES {
        assert_eq!(
            unset(name).as_deref(),
            Some(written[&format!("GUIPopupLayer.{name}")].as_str()),
            "{name}"
        );
    }
}

/// A box with the given labels, its callbacks named after their place.
fn boxed(labels: [&str; BUTTONS]) -> PopupData {
    PopupData {
        message: "Leave?".into(),
        labels: labels.map(String::from),
        callbacks: ["c0", "c1", "c2", "c3"].map(String::from),
        input: false,
        input_text: String::new(),
    }
}

fn get<'a>(written: &'a HashMap<String, String>, name: &str) -> &'a str {
    &written[&format!("GUIPopupLayer.{name}")]
}

/// `SetPopupData` 0x00709280 resets first (0x00709286), so what the box does not set is back to its reset value;
/// the button count ends at the first label without text (0x0070929F, before the first increment: an empty first
/// label counts none) and stops at four (0x007092A7); DialogBoxText is the box's message (0x007092D9); all four
/// labels (0x007092F7-0x00709354) and callbacks (0x0070936C-0x007093B4) are written whatever the count; InputBox is
/// the box's flag, 0 or 1 (0x007093B6), and InputText its input text (0x007093EA).
#[test]
fn set_popup_data_0x00709280_resets_then_writes_the_box() {
    let mut written = filled();
    write_popup_layer(&mut written, Some(&boxed(["Yes", "", "", ""])), "0");
    for (name, value) in ATTRIBUTES {
        if ["DialogBoxText", "NumButtons", "InputBox", "InputText"].contains(&name)
            || name.starts_with("Label")
            || name.starts_with("Callback")
        {
            continue;
        }
        assert_eq!(get(&written, name), value, "{name}");
    }
    assert_eq!(get(&written, "DialogBoxText"), "Leave?");
    for i in 0..BUTTONS {
        assert_eq!(get(&written, &format!("Callback{i}")), format!("c{i}"));
    }

    for (labels, count) in [
        (["Yes", "No", "", "Maybe"], "2"),
        (["a", "b", "c", "d"], "4"),
        (["", "No", "Maybe", "Later"], "0"),
    ] {
        let mut written = filled();
        write_popup_layer(&mut written, Some(&boxed(labels)), "0");
        assert_eq!(get(&written, "NumButtons"), count, "{labels:?}");
        for (i, label) in labels.iter().enumerate() {
            assert_eq!(get(&written, &format!("Label{i}")), *label, "{labels:?}");
        }
    }

    let mut written = HashMap::new();
    let mut data = boxed(["Yes", "", "", ""]);
    data.input = true;
    data.input_text = "Alistair".into();
    write_popup_layer(&mut written, Some(&data), "0");
    assert_eq!(get(&written, "InputBox"), "1");
    assert_eq!(get(&written, "InputText"), "Alistair");
    data.input = false;
    write_popup_layer(&mut written, Some(&data), "0");
    assert_eq!(get(&written, "InputBox"), "0");
}

/// 0x00606C16: the box taken fills the layer through SetPopupData, reset first, so nothing of an earlier box stays;
/// Filter (+0x130) is then set to 1 (0x00606C2A-0x00606C2B), whatever the box, though the reset zeroes it.
#[test]
fn show_popup_0x00606bd0_fills_the_layer_reset_first_and_sets_the_filter() {
    let mut written = filled();
    let mut data = boxed(["Yes", "No", "", ""]);
    data.input = true;
    data.input_text = "Alistair".into();
    show_popup_layer(&mut written, &data);
    assert_eq!(get(&written, "DialogBoxText"), "Leave?");
    assert_eq!(get(&written, "NumButtons"), "2");
    assert_eq!(get(&written, "Label1"), "No");
    assert_eq!(get(&written, "Callback3"), "c3");
    assert_eq!(get(&written, "InputBox"), "1");
    assert_eq!(get(&written, "InputText"), "Alistair");
    for name in [
        "Checkbox",
        "CheckboxText",
        "PickerList",
        "PickerDefault",
        "ItemSplitAmount",
        "ItemSplitMax",
    ] {
        assert_eq!(Some(get(&written, name).to_owned()), unset(name), "{name}");
    }
    assert_eq!(get(&written, "ItemStack"), u32::MAX.to_string());

    for labels in [["Yes", "", "", ""], ["", "", "", ""], ["a", "b", "c", "d"]] {
        for input in [false, true] {
            let mut written = filled();
            let mut data = boxed(labels);
            data.input = input;
            show_popup_layer(&mut written, &data);
            assert_eq!(get(&written, "Filter"), POPUP_FILTER, "{labels:?} {input}");
        }
    }
    assert_eq!(POPUP_FILTER, "1");
}

/// The box as the layer takes it (`SetPopupData` 0x00709280): a row with two labels has two buttons, though all
/// four callbacks are written (the loop at 0x00663A03 runs four times whatever the labels).
#[test]
fn show_popup_0x00663810_a_row_with_two_labels_gives_the_layer_two_buttons() {
    let (labels, callbacks) = show_popup_buttons(1, 5, |column| match column {
        "Button1" => "Yes".to_owned(),
        "Button2" => "No".to_owned(),
        _ => String::new(),
    });
    let data = PopupData {
        labels,
        callbacks,
        ..PopupData::default()
    };
    let mut written = HashMap::new();
    write_popup_layer(&mut written, Some(&data), "0");
    assert_eq!(written["GUIPopupLayer.NumButtons"], "2");
    assert_eq!(written["GUIPopupLayer.Label1"], "No");
    assert_eq!(
        written["GUIPopupLayer.Callback3"],
        "GUIPopupLayer.ScriptDialogResult 1 4 5"
    );
}
