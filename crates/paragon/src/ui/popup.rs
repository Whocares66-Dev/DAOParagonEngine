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
/// empty text included. `LocString::EnsureResolved` (0x004D1E90) answers that byte, resolving the string first unless
/// it already resolved (its byte +0, set with +0x25 and cleared with it, so a string that failed is looked up again:
/// the answer is a fresh lookup's). `string` is the talk table's lookup (`Talks::string`): `CTlkTable::GetString`
/// (0x004E4990) is handed the id as it is, unsigned, -1 like any other (0x004D1DB2), and no table means no string
/// (0x004D1D9A).
///
/// Left: the gender flag Resolve copies to the table before the lookup (0x004D1DA8) chooses the text's variant, not
/// whether the id is found; `Talks` orders its tables by the hero's gender instead.
fn resolves(id: i32, string: impl Fn(u32) -> Option<String>) -> bool {
    string(id as u32).is_some()
}

/// The script box waiting, shown when no box is up and the mode runs the pending box: written under `GUIPopupLayer` and shown
/// by the popup movie, which takes the pointer and the keys until a button is pressed.
pub(crate) fn show(tree: Res<SharedTree>, mut world: ResMut<ScriptWorld>, install: Res<Install>, talks: Res<Talks>) {
    let mut t = tree.0.lock().unwrap();
    // A box whose text does not resolve is refused as it is asked for (0x00606BD0), before the one-box gate: it never waits.
    world.0.interface.popups.retain(|p| {
        let ok = resolves(p.message, |id| talks.string(id));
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

/// The message's first number (the box's row): read at +0x4 (`MOV ECX, [EDI + 0x4]` at 0x00709957).
const FIRST_FIELD: usize = 0x4;
/// The message's owner: read at +0xC as the event's object 0 (`MOV EAX, [EDI + 0xc]` at 0x0070993B).
const OWNER_FIELD: usize = 0xC;
/// The owner's place among the callback's numbers (`<row> <button> <owner>`, ShowPopup 0x00663810): its field's distance
/// from the row's, in the message's 4-byte fields.
const OWNER_ARG: usize = (OWNER_FIELD - FIRST_FIELD) / size_of::<i32>();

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
    let (Some(&kind), Some(&button)) = (n.first(), n.get(1)) else {
        warn!("gui: popup result without its row and button: {message}");
        tree.0.lock().unwrap().handle_message_dialog_box_closed_message();
        return true;
    };
    handle_message_script_dialog_result_message(
        tree,
        world,
        kind,
        button,
        n.get(OWNER_ARG).copied(),
        |world, module, e| {
            if let Err(err) = crate::scripting::event_now(world, install, cache, Some(talks), module, e) {
                warn!("gui: popup result: {err}");
            }
        },
    );
    // The popup layer's message is taken whatever the handler answers: no other handler has it.
    true
}

/// `GUI::GUIPopupLayer::HandleMessage_ScriptDialogResultMessage` (0x007098C0): EVENT_TYPE_POPUP_RESULT made from the message
/// and the layer's input text (+0x108, `GUIPopupLayer.InputText`) and run on the module at once (`AIMaster::DeliverNow`
/// 0x0064AD80 at 0x00709996), then the box closed (`DialogBoxClosedMessage` to the GUI system, 0x007099CA). Without a module
/// (0x007098F8) nothing: no event, the box left up. `deliver_now` runs the event on the module inside the call (the host's
/// `event_now` with the install's scripts and data). The handler's answer: true with a module (0x007099E3), false without
/// (0x007099E7).
pub(crate) fn handle_message_script_dialog_result_message(
    tree: &SharedTree,
    world: &mut ScriptWorld,
    kind: i64,
    button: i64,
    owner: Option<i64>,
    deliver_now: impl FnOnce(&mut ScriptWorld, u32, paragon_core::EventData),
) -> bool {
    let input = tree
        .0
        .lock()
        .unwrap()
        .written
        .get("GUIPopupLayer.InputText")
        .cloned()
        .unwrap_or_default();
    let owner = owner
        .and_then(|o| u32::try_from(o).ok())
        .unwrap_or(paragon_core::OBJECT_INVALID);
    info!("gui: popup row {kind}: button {button} (owner {owner})");
    let Some(e) = paragon_core::screens::popup_result(&world.0, owner, kind as i32, button as i32, &input) else {
        warn!("gui: popup result with no module: nothing done");
        return false;
    };
    let module = world.0.module();
    deliver_now(world, module, e);
    tree.0.lock().unwrap().handle_message_dialog_box_closed_message();
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A talk table with string 9 "Find the bandits.", string 8 an empty text and string 0x80000005 "High.", and no other.
    fn table(id: u32) -> Option<String> {
        match id {
            9 => Some("Find the bandits.".into()),
            8 => Some(String::new()),
            0x8000_0005 => Some("High.".into()),
            _ => None,
        }
    }

    /// `LocString::EnsureResolved` (0x004D1E90) answers byte +0x25, which `LocString::Resolve` 0x004D1D50 sets (0x004D1E3B)
    /// when `CTlkTable::GetString` finds the id.
    #[test]
    fn a_string_id_the_talk_table_has_resolves() {
        assert!(resolves(9, table));
    }

    /// Resolve sets +0x25 on the lookup alone (0x004D1DBA): an entry whose text is empty resolves (its length is
    /// `LocString::HasText`'s test, 0x004D1EE3, not this one).
    #[test]
    fn a_string_id_whose_text_is_empty_resolves() {
        assert!(resolves(8, table));
    }

    /// GetString fails (0x004D1DBA) and Resolve clears +0x25 (0x004D1E51): an id the talk table lacks does not resolve.
    #[test]
    fn a_string_id_the_talk_table_lacks_does_not_resolve() {
        assert!(!resolves(7, table));
    }

    /// The id goes to GetString as it is, unsigned (0x004D1DA3, 0x004D1DB2): -1 is looked up as 0xFFFFFFFF, which resolves
    /// only where a table has it, and an id with the high bit set that the table has resolves.
    #[test]
    fn the_string_id_is_looked_up_unsigned() {
        assert!(!resolves(-1, table));
        assert!(resolves(-1, |id| (id == u32::MAX).then(String::new)));
        assert!(resolves(0x8000_0005_u32 as i32, table));
    }

    /// With no talk table (g_tlkTable 0x00C1D08C null, the JZ at 0x004D1D9A) no id resolves.
    #[test]
    fn with_no_talk_table_no_string_id_resolves() {
        let talks = Talks::default();
        assert!(!resolves(9, |id| talks.string(id)));
        assert!(!resolves(-1, |id| talks.string(id)));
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

    use paragon_core::screens::POPUP_RESULT;

    /// A box up with `input` typed in it, over a world whose controlled creature is `a` (not the hero).
    fn boxed(input: &str) -> (SharedTree, ScriptWorld, u32) {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.popup = true;
            t.popup_gui = true;
            t.written.insert("GUIPopupLayer.InputText".into(), input.into());
        }
        let mut w = paragon_core::World::default();
        let hero = w.hero();
        let here = w.get(hero).unwrap().area;
        let a = w.add(paragon_core::ObjectType::Creature, "a", "", here, [0.0; 3]);
        assert!(paragon_core::set_selection(&mut w, a, false));
        (tree, ScriptWorld(w), a)
    }

    /// What the delivery was given: the receiver, the event, and whether the box was still up then.
    type Delivered = Vec<(u32, paragon_core::EventData, bool)>;

    fn press(tree: &SharedTree, world: &mut ScriptWorld, kind: i64, button: i64, owner: Option<i64>) -> Delivered {
        let mut delivered = Vec::new();
        handle_message_script_dialog_result_message(tree, world, kind, button, owner, |_, to, e| {
            let up = tree.0.lock().unwrap().popup;
            delivered.push((to, e, up));
        });
        delivered
    }

    /// 0x00709950 and 0x00709994: EVENT_TYPE_POPUP_RESULT (76) to the module.
    #[test]
    fn a_button_raises_popup_result_to_the_module() {
        let (tree, mut world, _) = boxed("");
        let module = world.0.module();
        let d = press(&tree, &mut world, 1, 1, Some(-1));
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].0, d[0].1.kind, d[0].1.target), (module, POPUP_RESULT, module));
    }

    /// 0x0070990E..0x00709934: the creator is the controlled creature (CCPlayer+0x5C), not the hero.
    #[test]
    fn the_popup_results_creator_is_the_controlled_creature_not_the_hero() {
        let (tree, mut world, a) = boxed("");
        assert_ne!(a, world.0.hero());
        let d = press(&tree, &mut world, 1, 2, None);
        assert_eq!(d[0].1.creator, a);
    }

    /// 0x0070994B, 0x0070995F, 0x0070996C, 0x00709981: object 0 the owner, int 0 the row, int 1 the button, string 0 the
    /// layer's input text; an owner of -1 is OBJECT_INVALID.
    #[test]
    fn the_popup_result_carries_owner_row_button_and_input() {
        let (tree, mut world, a) = boxed("Barkspawn");
        let d = press(&tree, &mut world, 3, 2, Some(a as i64));
        let e = &d[0].1;
        assert_eq!(
            (e.objects.clone(), e.ints.clone(), e.strings.clone()),
            (vec![a], vec![3, 2], vec!["Barkspawn".to_owned()])
        );
        let d = press(&tree, &mut world, 1, 1, Some(-1));
        assert_eq!(d[0].1.objects, vec![paragon_core::OBJECT_INVALID]);
    }

    /// 0x00709996: the event is delivered inside the handler (DeliverNow), once.
    #[test]
    fn the_popup_result_is_delivered_within_the_handler() {
        let (tree, mut world, _) = boxed("");
        let queued = world.0.queue_len();
        let d = press(&tree, &mut world, 1, 1, None);
        assert_eq!(d.len(), 1, "delivered before the handler returns");
        assert_eq!(world.0.queue_len(), queued, "nothing queued");
    }

    /// 0x007099CA after 0x00709996: the box is still up while the module's script runs, and closed after.
    #[test]
    fn the_box_closes_after_the_module_is_told() {
        let (tree, mut world, _) = boxed("");
        let d = press(&tree, &mut world, 1, 1, None);
        assert!(d[0].2, "up during the delivery");
        let t = tree.0.lock().unwrap();
        assert!(!t.popup && !t.popup_gui);
    }

    /// 0x00709977: the input text is the layer's at the press, read before the delivery.
    #[test]
    fn the_input_text_is_read_before_the_delivery() {
        let (tree, mut world, _) = boxed("first");
        let mut seen = None;
        handle_message_script_dialog_result_message(&tree, &mut world, 1, 1, None, |_, _, e| {
            tree.0
                .lock()
                .unwrap()
                .written
                .insert("GUIPopupLayer.InputText".into(), "second".into());
            seen = e.strings.first().cloned();
        });
        assert_eq!(seen.as_deref(), Some("first"));
    }

    /// 0x007098F8: without a module nothing is done, no event and the box left up.
    #[test]
    fn without_a_module_nothing_is_raised_and_the_box_stays_up() {
        let (tree, mut world, _) = boxed("");
        let module = world.0.module();
        world.0.destroy(module);
        let d = press(&tree, &mut world, 1, 1, None);
        assert!(d.is_empty());
        let t = tree.0.lock().unwrap();
        assert!(t.popup && t.popup_gui);
    }

    /// 0x007099E3 and 0x007099E7: true with a module, false (BL, cleared at 0x007098ED) without.
    #[test]
    fn the_handler_answers_true_with_a_module_and_false_without() {
        let (tree, mut world, _) = boxed("");
        assert!(handle_message_script_dialog_result_message(
            &tree,
            &mut world,
            1,
            1,
            None,
            |_, _, _| {}
        ));
        let module = world.0.module();
        world.0.destroy(module);
        assert!(!handle_message_script_dialog_result_message(
            &tree,
            &mut world,
            1,
            1,
            None,
            |_, _, _| {}
        ));
    }
}
