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
//!   (ScriptDialogResultMessage, 0x007098C0, read; the show message's handler `DragonAgeGUISystem::HandleMessage_ShowDialogBoxMessage`
//!   0x0060BB60 shows the popup scene if it is not, then has the movie run `PopupLayer.ShowDialogBoxFromGame`) runs the event **at once** on the module (0x0064AD80, SignalEvent's
//!   immediate path), creator the main controlled creature; paragon-core's `screens::popup_result` makes it, and it is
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
//! - One box at a time (`ShowPopup` 0x00606BD0): a request is refused while a box waits to be shown (+0x1F9) or is up (+0x1FA),
//!   and the callers drop the answer, so a script that asks twice gets one box.
//! - The box waits for a mode that shows it (`ShowPendingDialogBox` 0x0060BA80, called by the pregame, GUI, creation and dead
//!   modes' updates and GameModeExplore::Update at 0x0071327F, which combat inherits): so one asked for in a conversation
//!   or a load waits for its end. Unless the mode is already GUI, pregame, creation or dead, the showing switches to the GUI
//!   mode with PopupLayer as its screen (`SetGameMode(3)`, `GameModeGUI::SetScreen(0x1E)`), which pauses the game; the
//!   box's close ends the mode (`HandleMessage_DialogBoxClosedMessage` 0x0060FB50).
//!
//! The text's test (`ShowPopup` 0x00606BD0 at 0x00606BEB, `LocString::EnsureResolved`) answers the byte +0x25, which
//! `LocString::Resolve` sets when the talk table has the id: an id with no entry fails it, an entry whose text is
//! empty does not ([`resolves`]). `GameModeCombat::Update` (0x0076E6C0) is the explore update, so combat runs the same call.
//! The engine sets `Filter` to 1 for every box (0x00606C2B); what the movie makes of it is the movie's. `world.interface.popups` is the script side's queue: the gate is applied here, as it's taken, which
//! keeps the first asked and drops the rest as 0x00606BD0 would have.

use crate::conversation::dialogue::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;

/// A box's button columns in its popups row, in order.
const BUTTON_COLUMNS: [&str; 4] = ["Button1", "Button2", "Button3", "Button4"];

/// The `popups` table (m2da_base's ID).
const POPUPS: i32 = 207;

pub(crate) use paragon_core::panels::popup::{
    PendingShown, gate, reset_popup, show_pending_dialog_box, shows_pending, unset,
};
/// Whether the box's text resolves: the talk table has its string id (`LocString::Resolve` sets +0x25 only then), an
/// empty text included.
fn resolves(id: i32, talks: &Talks) -> bool {
    u32::try_from(id).is_ok_and(|id| talks.string(id).is_some())
}

/// The script box waiting, shown when no box is up and the mode runs the pending box: written under `GUIPopupLayer` and shown
/// by the popup movie, which takes the pointer and the keys until a button is pressed.
pub(crate) fn show(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, install: Res<Install>, talks: Res<Talks>) {
    let mut t = tree.0.lock().unwrap();
    // A box whose text does not resolve is refused as it is asked for (0x00606BD0), before the one-box gate: it never waits.
    world.0.interface.popups.retain(|p| {
        let ok = resolves(p.message, &talks);
        if !ok {
            info!("gui: popup {} has no text: not shown", p.message);
        }
        ok
    });
    let dropped = gate(&mut world.0.interface.popups, t.popup);
    if dropped > 0 {
        debug!("gui: {dropped} popups dropped: one is up or waiting");
    }
    let mode = world.0.interface.game_mode;
    if world.0.interface.popups.is_empty() || t.popup || t.front_end != 2 || !shows_pending(mode) {
        return;
    }
    let Some(PendingShown {
        shown: p,
        switch_to_gui,
    }) = show_pending_dialog_box(&mut world.0.interface.popups, &mut t.popup, mode)
    else {
        return;
    };
    let text = |id: i32| {
        u32::try_from(id)
            .ok()
            .and_then(|id| talks.string(id))
            .unwrap_or_default()
    };
    t.popup_gui = switch_to_gui;
    // The row's labels up to the first without text (0x00709280 stops counting there), numbered by their column (1 to 4).
    // A box the engine builds itself (`PopupData`) has its one button's label and callback set (LoadGameFromSlot 0x005DA500).
    let buttons: Vec<(i32, String)> = match &p.notice {
        Some(n) => vec![(1, text(n.label))],
        None => (1..)
            .zip(BUTTON_COLUMNS)
            .map_while(|(i, column)| {
                let label = install
                    .0
                    .worksheet_cell(POPUPS, p.kind, column)
                    .ok()
                    .and_then(|c| c.number())
                    .filter(|n| *n > 0.0)?;
                Some((i, text(label as i32))).filter(|(_, label)| !label.is_empty())
            })
            .collect(),
    };
    let owner = if p.owner == paragon_core::OBJECT_INVALID {
        -1
    } else {
        i64::from(p.owner)
    };
    let w = &mut t.written;
    reset_popup(w);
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
            match &p.notice {
                Some(n) => n.callback.clone(),
                None => format!("{SCRIPT_DIALOG_RESULT} {} {column} {owner}", p.kind),
            },
        );
    }
    info!("gui: popup {} (row {}): {:?}", p.message, p.kind, text(p.message));
    t.invokes.push(crate::ui::tree::Invoke::new(
        "popuplayer",
        "PopupLayer",
        "ShowDialogBoxFromGame",
    ));
}

/// The message text the layer registers (`RegisterText<ScriptDialogResultMessage>` at 0x0070A988, under the layer's
/// GUIPopupLayer token), as the movie's buttons send it.
pub(crate) const SCRIPT_DIALOG_RESULT: &str = "GUIPopupLayer.ScriptDialogResult";

/// A ScriptDialogResult text's numbers (row, button, owner); none for any other text, which is not the layer's.
pub(crate) fn script_dialog_result(message: &str) -> Option<Vec<i64>> {
    let args = message.strip_prefix(SCRIPT_DIALOG_RESULT)?;
    Some(args.split_whitespace().filter_map(|a| a.parse().ok()).collect())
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
    let Some(n) = script_dialog_result(message) else {
        return false;
    };
    let input = {
        let mut t = tree.0.lock().unwrap();
        // The handler (0x007098C0) sends DialogBoxClosedMessage.
        t.handle_message_dialog_box_closed_message();
        t.written.get("GUIPopupLayer.InputText").cloned().unwrap_or_default()
    };
    let (Some(&kind), Some(&button)) = (n.first(), n.get(1)) else {
        warn!("gui: popup result without its row and button: {message}");
        return true;
    };
    let owner = n
        .get(2)
        .and_then(|o| u32::try_from(*o).ok())
        .unwrap_or(paragon_core::OBJECT_INVALID);
    info!("gui: popup row {kind}: button {button} (owner {owner})");
    let e = paragon_core::screens::popup_result(&world.0, owner, kind as i32, button as i32, &input);
    let module = world.0.module();
    if let Err(err) = crate::scripting::event_now(world, install, cache, Some(talks), module, e) {
        warn!("gui: popup result: {err}");
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ShowPopup` 0x00606BD0 shows a box only when `LocString::EnsureResolved` (0x004D1E90) answers: an id the talk table does not have
    /// (-1, or any with no tables) fails.
    #[test]
    fn a_string_id_with_no_entry_fails_the_text_test() {
        let talks = Talks::default();
        assert!(!resolves(-1, &talks));
        assert!(!resolves(1, &talks));
    }

    /// 0x0070A988: the layer registers ScriptDialogResultMessage, so the button's text reaches its handler with its numbers;
    /// any other text is not the layer's.
    #[test]
    fn the_layer_takes_its_script_dialog_result_text() {
        let text = format!("{SCRIPT_DIALOG_RESULT} 1 2 -1");
        assert_eq!(script_dialog_result(&text), Some(vec![1, 2, -1]));
        assert_eq!(script_dialog_result("GUIPopupLayer.Other 1 2 -1"), None);
        assert_eq!(script_dialog_result("PopupLayer.ShowDialogBoxFromGame"), None);
    }
}
