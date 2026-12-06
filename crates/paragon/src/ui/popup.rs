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

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::panels::popup::{
    OWNER_ARG, PopupData, gui_dialog_result, handle_message_gui_dialog_result_message, script_dialog_result,
    show_popup, show_popup_buttons, show_popup_layer,
};
use paragon_data::tables::Tables;

/// The `popups` table (m2da_base's ID).
const POPUPS: i32 = 207;

use paragon_core::gui::panels::popup::{PendingShown, gate, show_pending_dialog_box, shows_pending};

/// The script box waiting, shown when no box is up and the mode runs the pending box: written under `GUIPopupLayer` and shown
/// by the popup movie, which takes the pointer and the keys until a button is pressed.
pub(crate) fn show(
    tree: Res<SharedTree>,
    mut interface: ResMut<paragon_core::gui::Interface>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    install: Res<Install>,
    talks: Res<Talks>,
) {
    let mut t = tree.0.lock().unwrap();
    // ShowPopup (0x00606BD0) over the boxes asked for: a box with no text, or asked for over one waiting or up, is refused.
    // The gate works on the boxes asked for alone: with none, the interface is not borrowed to write.
    let dropped = if interface.popups.is_empty() {
        0
    } else {
        show_popup(&mut interface.popups, t.popup, |id| talks.string(id))
    };
    if dropped > 0 {
        debug!("gui: {dropped} popups refused: no text, or one is up or waiting");
    }
    let mode = controller.mode();
    if interface.popups.is_empty() || t.popup || t.front_end != 2 || !shows_pending(mode) {
        return;
    }
    let Some(PendingShown {
        shown: p,
        switch_to_gui,
    }) = show_pending_dialog_box(&mut interface.popups, &mut t.popup, mode)
    else {
        return;
    };
    let text = |id: i32| {
        u32::try_from(id)
            .ok()
            .and_then(|id| talks.string(id))
            .unwrap_or_default()
    };
    // The GUI mode's screen the popup layer, shown alone (`GameModeGUI::SetScreen(0x1E)` at 0x0060BAD9).
    if switch_to_gui {
        t.show_popup_layer_alone();
    }
    // A script's box has the row's four labels, each column's, and a callback for each, numbered by its column (1 to 4);
    // the layer counts the labels up to the first without text (0x00709280). A box the engine builds itself (`PopupData`)
    // has its one button's label and callback set (LoadGameFromSlot 0x005DA500).
    let mut data = PopupData {
        // A box the engine words itself has its string's `%ls` filled (`LoadModule`'s missing module, 0x005DA3CF).
        message: p.text(&text(p.message)),
        input: p.input,
        input_text: if p.default_input > 0 {
            text(p.default_input)
        } else {
            String::new()
        },
        ..PopupData::default()
    };
    match &p.notice {
        Some(n) => {
            data.labels[0] = text(n.label);
            data.callbacks[0] = n.callback.clone();
        }
        None => {
            (data.labels, data.callbacks) = show_popup_buttons(p.kind, p.owner, |column| {
                install
                    .0
                    .worksheet_cell(POPUPS, p.kind, column)
                    .ok()
                    .and_then(|c| c.number())
                    .filter(|n| *n > 0.0)
                    .map(|label| text(label as i32))
                    .unwrap_or_default()
            });
        }
    }
    show_popup_layer(&mut t.written, &data);
    info!("gui: popup {} (row {}): {:?}", p.message, p.kind, text(p.message));
    t.invokes.push(paragon_core::gui::tree::Invoke::new(
        "popuplayer",
        "PopupLayer",
        "ShowDialogBoxFromGame",
    ));
}

/// A script box's button: the box is down and the module told at once (EVENT_TYPE_POPUP_RESULT, run on the module as the
/// engine's handler does).
pub(crate) fn message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    if let Some(answer) = gui_dialog_result(message) {
        // `HandleMessage_GUIDialogResultMessage` (0x005DAA30): an add-in prompt's answer is one Paragon raises no box for.
        if handle_message_gui_dialog_result_message(&mut tree.0.lock().unwrap(), world, answer) {
            warn!("gui: the add-in prompt's answer {answer}: Paragon raises no add-in prompt");
        }
        return true;
    }
    let Some(n) = script_dialog_result(message) else {
        return false;
    };
    let (Some(&kind), Some(&button)) = (n.first(), n.get(1)) else {
        warn!("gui: popup result without its row and button: {message}");
        tree.0.lock().unwrap().handle_message_dialog_box_closed_message(world);
        return true;
    };
    handle_message_script_dialog_result_message(
        tree,
        world,
        kind,
        button,
        n.get(OWNER_ARG).copied(),
        |world, module, e| {
            if let Err(err) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, e, None) {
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
/// `event_now` with the install's scripts and data). The box is still up (+0x1FA) while the event runs, so a box asked
/// for by it, or by anything since the last frame's gate, is refused (`ShowPopup` 0x00606BD0). The handler's answer: true
/// with a module (0x007099E3), false without (0x007099E7).
pub(crate) fn handle_message_script_dialog_result_message(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    kind: i64,
    button: i64,
    owner: Option<i64>,
    deliver_now: impl FnOnce(&mut paragon_core::world::World, u32, paragon_core::scripting::events::EventData),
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
        .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
    info!("gui: popup row {kind}: button {button} (owner {owner})");
    let Some(e) = paragon_core::game_modes::screens::popup_result(world, owner, kind as i32, button as i32, &input)
    else {
        warn!("gui: popup result with no module: nothing done");
        return false;
    };
    let module = world.module();
    deliver_now(world, module, e);
    // The event runs before the close clears the box up (+0x1FA): with it up, a box the event's scripts ask for is
    // refused (`ShowPopup` 0x00606BD0's JNZ at 0x00606BE4), as is any asked while this one was up. The byte is read, as
    // the exe reads it: with no box up the first asked waits.
    let up = tree.0.lock().unwrap().popup;
    let refused = gate(&mut world.interface_mut().popups, up);
    if refused > 0 {
        debug!("gui: {refused} popups asked over the box up: refused");
    }
    tree.0.lock().unwrap().handle_message_dialog_box_closed_message(world);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::panels::popup::resolves;

    /// With no talk table (g_tlkTable 0x00C1D08C null, the JZ at 0x004D1D9A) no id resolves.
    #[test]
    fn with_no_talk_table_no_string_id_resolves() {
        let talks = Talks::default();
        assert!(!resolves(9, |id| talks.string(id)));
        assert!(!resolves(-1, |id| talks.string(id)));
    }

    use paragon_core::game_modes::screens::POPUP_RESULT;

    /// A box up with `input` typed in it, over a world whose controlled creature is `a` (not the hero).
    fn boxed(input: &str) -> (SharedTree, paragon_core::world::World, u32) {
        let tree = SharedTree::default();
        {
            let mut t = tree.0.lock().unwrap();
            t.popup = true;
            t.show_popup_layer_alone();
            t.written.insert("GUIPopupLayer.InputText".into(), input.into());
        }
        let mut w = paragon_core::world::World::default();
        let hero = w.hero();
        let here = w.place(hero).unwrap().area;
        let a = w.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "a",
            "",
            here,
            paragon_core::math::Vec3::ZERO,
        );
        assert!(paragon_core::game::party::selection::set_selection(&mut w, a, false));
        (tree, w, a)
    }

    /// What the delivery was given: the receiver, the event, and whether the box was still up then.
    type Delivered = Vec<(u32, paragon_core::scripting::events::EventData, bool)>;

    fn press(
        tree: &SharedTree,
        world: &mut paragon_core::world::World,
        kind: i64,
        button: i64,
        owner: Option<i64>,
    ) -> Delivered {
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
        let module = world.module();
        let d = press(&tree, &mut world, 1, 1, Some(-1));
        assert_eq!(d.len(), 1);
        assert_eq!((d[0].0, d[0].1.kind, d[0].1.target), (module, POPUP_RESULT, module));
    }

    /// 0x0070990E..0x00709934: the creator is the controlled creature (CCPlayer+0x5C), not the hero.
    #[test]
    fn the_popup_results_creator_is_the_controlled_creature_not_the_hero() {
        let (tree, mut world, a) = boxed("");
        assert_ne!(a, world.hero());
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
            (
                e.data.objects().to_vec(),
                e.data.ints().to_vec(),
                e.data.strings().to_vec()
            ),
            (vec![a], vec![3, 2], vec!["Barkspawn".to_owned()])
        );
        let d = press(&tree, &mut world, 1, 1, Some(-1));
        assert_eq!(
            d[0].1.data.objects(),
            vec![paragon_core::scripting::value::OBJECT_INVALID]
        );
    }

    /// 0x00709996: the event is delivered inside the handler (DeliverNow), once.
    #[test]
    fn the_popup_result_is_delivered_within_the_handler() {
        let (tree, mut world, _) = boxed("");
        let queued = world.queue_len();
        let d = press(&tree, &mut world, 1, 1, None);
        assert_eq!(d.len(), 1, "delivered before the handler returns");
        assert_eq!(world.queue_len(), queued, "nothing queued");
    }

    /// 0x007099CA after 0x00709996: the box is still up while the module's script runs, and closed after.
    #[test]
    fn the_box_closes_after_the_module_is_told() {
        let (tree, mut world, _) = boxed("");
        let d = press(&tree, &mut world, 1, 1, None);
        assert!(d[0].2, "up during the delivery");
        let t = tree.0.lock().unwrap();
        assert!(!t.popup && !t.any_screen());
    }

    /// `ShowPopup` 0x00606BD0 refuses a box while one is up (+0x1FA, JNZ at 0x00606BE4), and the result event runs before the
    /// close clears it (0x00709996, then 0x007099CA): a box the event's scripts ask for is refused, not shown after the close.
    #[test]
    fn a_box_asked_for_by_the_popup_result_is_refused() {
        let (tree, mut world, _) = boxed("");
        handle_message_script_dialog_result_message(&tree, &mut world, 1, 1, None, |world, _, _| {
            world
                .interface_mut()
                .popups
                .push(paragon_core::gui::load_slot::failed_popup());
        });
        assert!(world.interface().popups.is_empty());
        assert!(!tree.0.lock().unwrap().popup, "the box closes");
    }

    /// 0x00606BDE reads the byte +0x1FA itself: a result that comes with no box up refuses nothing for it, so the first box
    /// the event's scripts ask for waits (+0x1F9) and the second is refused (0x00606BDC).
    #[test]
    fn a_box_asked_for_by_a_result_with_no_box_up_waits() {
        let (tree, mut world, _) = boxed("");
        tree.0.lock().unwrap().popup = false;
        handle_message_script_dialog_result_message(&tree, &mut world, 1, 1, None, |world, _, _| {
            world
                .interface_mut()
                .popups
                .push(paragon_core::gui::load_slot::failed_popup());
            world
                .interface_mut()
                .popups
                .push(paragon_core::gui::load_slot::failed_popup());
        });
        assert_eq!(world.interface().popups.len(), 1);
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
            seen = e.data.strings().first().cloned();
        });
        assert_eq!(seen.as_deref(), Some("first"));
    }

    /// 0x007098F8: without a module nothing is done, no event and the box left up.
    #[test]
    fn without_a_module_nothing_is_raised_and_the_box_stays_up() {
        let (tree, mut world, _) = boxed("");
        let module = world.module();
        world.destroy(module);
        let d = press(&tree, &mut world, 1, 1, None);
        assert!(d.is_empty());
        let t = tree.0.lock().unwrap();
        assert!(t.popup && t.up(paragon_core::gui::full_screen::Screen::PopupLayer));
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
        let module = world.module();
        world.destroy(module);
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
