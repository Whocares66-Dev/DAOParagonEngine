//! A script's message box (#146): ShowPopup's box shown by the game's popup layer (popuplayer.gfx), and its answer sent to
//! the scripts.
//!
//! What was taken from where:
//! - ShowPopup (0x00663810, DAOLib dev/script_commands/inventory.md) gives the message, a row of `popups` (table 207,
//!   whose Button1 to Button4 are the buttons' labels), the owner and an input field.
//! - The box is the popup layer's own: the engine writes it under `GUIPopupLayer` (DialogBoxText, NumButtons, Label<i>,
//!   Callback<i>, InputBox, InputText) and has the movie run `PopupLayer.ShowDialogBoxFromGame` (DAOLib src/dao/Gui.cpp,
//!   read 2026-10-01 and 2026-10-18; popuplayer's ActionScript, lib-agent-2's FFDec export). A button sends its callback,
//!   which for a script's box is `GUIPopupLayer.ScriptDialogResult <row> <button> <owner>` (seen in play through the
//!   Eluvian server: "1 1 -1" for Yes, "1 2 -1" for No, the owner -1 there), the input field's text written to
//!   `GUIPopupLayer.InputText` first (PopupLayer.ButtonInit).
//! - The answer is EVENT_TYPE_POPUP_RESULT (76) to the module: object 0 the owner, int 0 the row, int 1 the button (1 to 4),
//!   string 0 the input's text (module_core.nss and sp_module.nss read it so, and module_core sends row 1's, the area
//!   transition's, on to its owner, whose Placeable_HandlePopupResult takes the party through). The popup layer's handler
//!   (ScriptDialogResultMessage, 0x007098C0, read) runs the event **at once** on the module (0x0064AD80, SignalEvent's
//!   immediate path), creator the main controlled creature; paragon-script's `screens::popup_result` makes it, and it is
//!   run here with `event_now`.
//! - A script's box holds nothing (the world goes on under it); the game holds one asked for in a conversation until the
//!   conversation ends, and shows no second over one that is up (Gui.cpp, seen in play).
//! - A box whose text does not resolve is not shown (`ShowPopup` 0x00606BD0). It fills the layer at once (`SetPopupData` 0x00709280:
//!   `ResetPopup` 0x00708C70 first, so nothing of an earlier box stays), and sets `Filter` (+0x130) to 1 whatever the box
//!   (0x00606C2B).
//! - The other kinds, the movies': `Popups.as` itself writes the checkbox's text and controlled attribute, the picker's lists and
//!   default and the item split's amount, maximum and stack with `SetValue`, and `PopupLayer.as` reads them back; the tree keeps
//!   what is written, and [`unset`] answers what is not as the reset leaves it.
//!
//! Inferred: that a string id with no text is what fails the text's test (0x004D1E90 answers its +0x25 byte).

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;

/// The `popups` table (m2da_base's ID).
const POPUPS: i32 = 207;

/// The next script box, when none is up and no conversation or cutscene is: written under `GUIPopupLayer` and shown by the
/// popup movie, which takes the pointer and the keys until a button is pressed.
pub(crate) fn show(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, install: Res<Install>, talks: Res<Talks>) {
    let mut t = tree.0.lock().unwrap();
    if world.0.interface.popups.is_empty() || t.popup || t.front_end != 2 || t.game_mode.is_dialog_or_cutscene() {
        return;
    }
    let p = world.0.interface.popups.remove(0);
    let text = |id: i32| {
        u32::try_from(id)
            .ok()
            .and_then(|id| talks.string(id))
            .unwrap_or_default()
    };
    if text(p.message).is_empty() {
        info!("gui: popup {} has no text: not shown", p.message);
        return;
    }
    // The row's labels up to the first without text (0x00709280 stops counting there), numbered by their column (1 to 4).
    let buttons: Vec<(i32, String)> = (1..=4)
        .map_while(|i| {
            let label = install
                .0
                .worksheet_cell(POPUPS, p.kind, &format!("Button{i}"))
                .ok()
                .and_then(|c| c.number())
                .filter(|n| *n > 0.0)?;
            Some((i, text(label as i32))).filter(|(_, label)| !label.is_empty())
        })
        .collect();
    let owner = if p.owner == paragon_script::OBJECT_INVALID {
        -1
    } else {
        i64::from(p.owner)
    };
    let w = &mut t.written;
    reset(w);
    let mut set = |path: &str, value: String| {
        w.insert(format!("GUIPopupLayer.{path}"), value);
    };
    set("DialogBoxText", text(p.message));
    set("InputBox", u8::from(p.input).to_string());
    set(
        "InputText",
        if p.default_input > 0 {
            text(p.default_input)
        } else {
            String::new()
        },
    );
    set("Filter", "1".into());
    set("NumButtons", buttons.len().to_string());
    for (i, (column, label)) in buttons.iter().enumerate() {
        set(&format!("Label{i}"), label.clone());
        set(
            &format!("Callback{i}"),
            format!("GUIPopupLayer.ScriptDialogResult {} {column} {owner}", p.kind),
        );
    }
    info!("gui: popup {} (row {}): {:?}", p.message, p.kind, text(p.message));
    t.popup = true;
    t.invokes.push(crate::ui::tree::Invoke::new(
        "popuplayer",
        "PopupLayer",
        "ShowDialogBoxFromGame",
    ));
}

/// The attributes `ResetPopup` (0x00708C70) sets, each with the value it gives.
const ATTRIBUTES: [(&str, &str); 23] = [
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
    // The id's -1, as an unsigned attribute reads it (`Attribute<unsigned int, ObjectIDMemberLookup>`, its text and GetNumber).
    ("ItemStack", "4294967295"),
];

/// `ResetPopup` (0x00708C70): every attribute back to its first value.
fn reset(written: &mut std::collections::HashMap<String, String>) {
    for (name, value) in ATTRIBUTES {
        written.insert(format!("GUIPopupLayer.{name}"), value.to_owned());
    }
}

/// What an attribute of the layer answers before anything writes it (the constructor 0x00709C30: strings empty, numbers 0, the
/// stack's id -1); none for a name it does not have.
pub(crate) fn unset(name: &str) -> Option<String> {
    ATTRIBUTES
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, value)| (*value).to_owned())
}

/// A script box's button: the box is down and the module told at once (EVENT_TYPE_POPUP_RESULT, run on the module as the
/// engine's handler does).
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let Some(args) = message.strip_prefix("GUIPopupLayer.ScriptDialogResult") else {
        return false;
    };
    let n: Vec<i64> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    let input = {
        let mut t = tree.0.lock().unwrap();
        t.popup = false;
        t.written.get("GUIPopupLayer.InputText").cloned().unwrap_or_default()
    };
    let (Some(&kind), Some(&button)) = (n.first(), n.get(1)) else {
        warn!("gui: popup result without its row and button: {message}");
        return true;
    };
    let owner = n
        .get(2)
        .and_then(|o| u32::try_from(*o).ok())
        .unwrap_or(paragon_script::OBJECT_INVALID);
    info!("gui: popup row {kind}: button {button} (owner {owner})");
    let e = paragon_script::screens::popup_result(&world.0, owner, kind as i32, button as i32, &input);
    let module = world.0.module();
    if let Err(err) = crate::scripting::event_now(world, install, cache, Some(talks), module, e) {
        warn!("gui: popup result: {err}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The reset leaves nothing of an earlier box (0x00708C70), and the unwritten answers as it does.
    #[test]
    fn the_reset_clears_every_part_of_an_earlier_box() {
        let mut written = std::collections::HashMap::new();
        written.insert("GUIPopupLayer.CheckboxText".to_owned(), "Don't ask again".to_owned());
        written.insert("GUIPopupLayer.Checkbox".to_owned(), "1".to_owned());
        written.insert("GUIPopupLayer.ItemStack".to_owned(), "77".to_owned());
        reset(&mut written);
        assert_eq!(written["GUIPopupLayer.CheckboxText"], "");
        assert_eq!(written["GUIPopupLayer.Checkbox"], "0");
        assert_eq!(written["GUIPopupLayer.ItemStack"], "4294967295");
        assert_eq!(unset("PickerDefault").as_deref(), Some("0"));
        assert_eq!(unset("CheckboxControlledAttribute").as_deref(), Some(""));
        assert_eq!(unset("NoSuch"), None);
    }
}
