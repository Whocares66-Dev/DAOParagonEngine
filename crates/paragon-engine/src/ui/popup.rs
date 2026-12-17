//! A script's message box (#146): ShowPopup's box shown by the game's popup layer (popuplayer.gfx), and its answer sent
//! to the scripts.
//!
//! What was taken from where:
//! - ShowPopup (0x00663810, DAOLib dev/script_commands/inventory.md) gives the message, a row of `popups` (table 207,
//!   whose Button1 to Button4 are the buttons' labels), the owner and an input field.
//! - The box is the popup layer's own: the engine writes it under `GUIPopupLayer` (DialogBoxText, NumButtons, Label<i>,
//!   Callback<i>, InputBox, InputText) and has the movie run `PopupLayer.ShowDialogBoxFromGame` (DAOLib
//!   src/dao/Gui.cpp, read 2026-10-01 and 2026-10-18; popuplayer's ActionScript, lib-agent-2's FFDec export). A button
//!   sends its callback, which for a script's box is `GUIPopupLayer.ScriptDialogResult <row> <button> <owner>` (seen in
//!   play through the Eluvian server: "1 1 -1" for Yes, "1 2 -1" for No, the owner -1 there), the input field's text
//!   written to `GUIPopupLayer.InputText` first (PopupLayer.ButtonInit).
//! - The answer is EVENT_TYPE_POPUP_RESULT (76) to the module: object 0 the owner, int 0 the row, int 1 the button (1
//!   to 4), string 0 the input's text (module_core.nss and sp_module.nss read it so, and module_core sends row 1's, the
//!   area transition's, on to its owner, whose Placeable_HandlePopupResult takes the party through). The popup layer's
//!   handler (ScriptDialogResultMessage, 0x007098C0, read; the show message's handler
//!   `DragonAgeGUISystem::HandleMessage_ShowDialogBoxMessage` 0x0060BB60 shows the popup scene if it is not, then has
//!   the movie run `PopupLayer.ShowDialogBoxFromGame`) runs the event **at once** on the module (0x0064AD80,
//!   SignalEvent's immediate path), creator the main controlled creature; paragon-core's `screens::popup_result` makes
//!   it, and it is run here with `event_now`.
//! - A script's box holds nothing (the world goes on under it); the game holds one asked for in a conversation until
//!   the conversation ends, and shows no second over one that is up (Gui.cpp, seen in play).
//! - A box whose first button's label does not resolve is not shown (`ShowPopup` 0x00606BD0, decided as it is asked
//!   for, core's `Interface::show_popup`). It fills the layer (`SetPopupData` 0x00709280: `ResetPopup` 0x00708C70
//!   first, so nothing of an earlier box stays), and sets `Filter` (+0x130) to 1 whatever the box (0x00606C2B); here as
//!   it is shown.
//! - The other kinds, the movies': `Popups.as` itself writes the checkbox's text and controlled attribute, the picker's
//!   lists and default and the item split's amount, maximum and stack with `SetValue`, and `PopupLayer.as` reads them
//!   back; the tree keeps what is written, and [`unset`] answers what is not as the reset leaves it.
//!
//! - One box at a time (`ShowPopup` 0x00606BD0): a request is refused while a box waits to be shown (+0x1F9) or is up
//!   (+0x1FA), and the callers drop the answer, so a script that asks twice gets one box. A movie's own box
//!   (`GUI.ShowDialogBox`, 0x0060BB60) is not +0x1FA: a script's box asked over it waits, and is shown over it.
//! - The box waits for a mode that shows it (`ShowPendingDialogBox` 0x0060BA80, called by the pregame, GUI, creation
//!   and dead modes' updates and GameModeExplore::Update at 0x0071327F, which combat inherits): so one asked for in a
//!   conversation or a load waits for its end. Unless the mode is already GUI, pregame, creation or dead, the showing
//!   switches to the GUI mode with PopupLayer as its screen (`SetGameMode(3)`, `GameModeGUI::SetScreen(0x1E)`), which
//!   pauses the game; the box's close ends the mode (`HandleMessage_DialogBoxClosedMessage` 0x0060FB50).
//!
//! The label's test (`ShowPopup` 0x00606BD0 at 0x00606BEB, `LocString::EnsureResolved` on `PopupData` +0x28) answers
//! the byte +0x25, which `LocString::Resolve` sets when the talk table has the id: an id with no entry fails it, an
//! entry whose text is empty does not ([`resolves`]). `GameModeCombat::Update` (0x0076E6C0) is the explore update, so
//! combat runs the same call. The engine sets `Filter` to 1 for every box (0x00606C2B); what the movie makes of it is
//! the movie's.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use crate::ui::gui::dispatch::Cx;
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::panels::popup::{
    OWNER_ARG, POPUPS_TABLE, PopupData, gui_dialog_result, handle_message_gui_dialog_result_message,
    script_dialog_result, show_popup_buttons, show_popup_layer, shows_pending,
};
use paragon_data::tables::Tables;

/// The box waiting, shown in a mode that runs the pending box (`ShowPendingDialogBox` 0x0060BA80, which reads only the
/// waiting byte: a box waits only where none was up when it was asked for): written under `GUIPopupLayer` and shown by
/// the popup movie, which takes the pointer and the keys until a button is pressed.
pub(crate) fn show(
    tree: Res<SharedTree>,
    mut interface: ResMut<paragon_core::gui::Interface>,
    controller: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    install: Res<Install>,
    talks: Res<Talks>,
) {
    let mut t = tree.lock();
    let mode = controller.mode();
    // With none waiting, the interface is not borrowed to write.
    if interface.popup_pending.is_none() || !shows_pending(mode) {
        return;
    }
    let Some(p) = interface.show_pending_dialog_box(&mut t, mode) else {
        return;
    };
    let text = |id: i32| {
        u32::try_from(id)
            .ok()
            .and_then(|id| talks.string(id))
            .unwrap_or_default()
    };
    // A script's box has the row's four labels, each column's, and a callback for each, numbered by its column (1 to
    // 4); the layer counts the labels up to the first without text (0x00709280). A box the engine builds itself
    // (`PopupData`) has its one button's label and callback set (LoadGameFromSlot 0x005DA500).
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
    match p.notice {
        Some(n) => {
            data.labels[0] = text(n.label);
            data.callbacks[0] = n.callback;
        }
        None => {
            (data.labels, data.callbacks) = show_popup_buttons(p.kind, p.owner, |column| {
                install
                    .0
                    .worksheet_cell(POPUPS_TABLE, p.kind, column)
                    .ok()
                    .and_then(|c| c.number())
                    .filter(|n| *n > 0.0)
                    .map_or_default(|label| text(label as i32))
            });
        }
    }
    show_popup_layer(&mut t.written, &data);
    info!("gui: popup {} (row {}): {:?}", p.message, p.kind, text(p.message));
    // `ShowDialogBoxMessage` sent to the GUI system (0x0060BB2A): the popup layer shown where it is not, then told to
    // show the box.
    t.handle_message_show_dialog_box_message();
}

/// A script box's button: the box is down and the module told at once (EVENT_TYPE_POPUP_RESULT, run on the module as
/// the engine's handler does).
pub(crate) fn message(cx: &mut Cx, message: &str) -> bool {
    if let Some(answer) = gui_dialog_result(message) {
        // `HandleMessage_GUIDialogResultMessage` (0x005DAA30): an add-in prompt's answer is one Paragon raises no box
        // for.
        if handle_message_gui_dialog_result_message(&mut cx.tree.lock(), cx.world, answer) {
            warn!("gui: the add-in prompt's answer {answer}: Paragon raises no add-in prompt");
        }
        return true;
    }
    let Some(n) = script_dialog_result(message) else {
        return false;
    };
    let (Some(&kind), Some(&button)) = (n.first(), n.get(1)) else {
        warn!("gui: popup result without its row and button: {message}");
        cx.tree.lock().handle_message_dialog_box_closed_message(cx.world);
        return true;
    };
    handle_message_script_dialog_result_message(
        cx.tree,
        cx.world,
        kind,
        button,
        n.get(OWNER_ARG).copied(),
        |world, module, e| {
            if let Err(err) =
                crate::scripting::event_now_with(world, cx.install, cx.cache, Some(cx.talks), module, e, None)
            {
                warn!("gui: popup result: {err}");
            }
        },
    );
    // The popup layer's message is taken whatever the handler answers: no other handler has it.
    true
}

/// `GUI::GUIPopupLayer::HandleMessage_ScriptDialogResultMessage` (0x007098C0): EVENT_TYPE_POPUP_RESULT made from the
/// message by `paragon_core::game_modes::screens::popup_result` with the layer's input text (+0x108,
/// `GUIPopupLayer.InputText`) and run on the module at once
/// (`AIMaster::DeliverNow` 0x0064AD80 at 0x00709996), then the box closed (`DialogBoxClosedMessage` to the GUI system,
/// 0x007099CA). Without a module (0x007098F8) nothing: no event, the box left up. `deliver_now` runs the event on the
/// module inside the call (the host's `event_now` with the install's scripts and data). The box is still up (+0x1FA)
/// while the event runs, so a box asked for by it is refused as it is asked (`ShowPopup` 0x00606BD0). The handler's
/// answer: true with a module (0x007099E3), false without (0x007099E7).
pub(crate) fn handle_message_script_dialog_result_message(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    kind: i64,
    button: i64,
    owner: Option<i64>,
    deliver_now: impl FnOnce(&mut paragon_core::world::World, u32, paragon_core::scripting::events::EventData),
) -> bool {
    // The callback writes the full 32-bit ObjectId as signed decimal (%d), including -1 for OBJECT_INVALID.
    let owner = owner.map_or(paragon_core::scripting::value::OBJECT_INVALID, |o| o as u32);
    info!("gui: popup row {kind}: button {button} (owner {owner})");
    let result = {
        let tree = tree.lock();
        let input = tree.written.get("GUIPopupLayer.InputText").map_or("", String::as_str);
        paragon_core::game_modes::screens::popup_result(world, owner, kind as i32, button as i32, input)
    };
    let Some((module, e)) = result else {
        warn!("gui: popup result with no module: nothing done");
        return false;
    };
    // The event runs before the close clears the box up (+0x1FA): with it up, a box the event's scripts ask for is
    // refused (`ShowPopup` 0x00606BD0's JNZ at 0x00606BE4).
    deliver_now(world, module, e);
    tree.lock().handle_message_dialog_box_closed_message(world);
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::game_modes::screens::POPUP_RESULT;
    use paragon_core::gui::panels::popup::resolves;
    use paragon_core::scripting::{events::EventData, value::OBJECT_INVALID};
    use paragon_core::world::World;

    /// With no talk table (g_tlkTable 0x00C1D08C null, the JZ at 0x004D1D9A) no id resolves.
    #[test]
    fn with_no_talk_table_no_string_id_resolves() {
        let talks = Talks::default();
        assert!(!resolves(9, |id| talks.string(id)));
        assert!(!resolves(-1, |id| talks.string(id)));
    }

    /// A box up with `input` typed in it, over a world whose controlled creature is `a` (not the hero).
    fn boxed(input: &str) -> (SharedTree, World, u32) {
        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.popup = true;
            t.full_screens
                .show_only(paragon_core::gui::full_screen::Screen::PopupLayer);
            t.written.insert("GUIPopupLayer.InputText".into(), input.into());
        }
        let mut w = World::default();
        w.interface_mut().popup_up = true;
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
    type Delivered = Vec<(u32, EventData, bool)>;

    fn press(tree: &SharedTree, world: &mut World, kind: i64, button: i64, owner: Option<i64>) -> Delivered {
        let mut delivered = Vec::new();
        handle_message_script_dialog_result_message(tree, world, kind, button, owner, |_, to, e| {
            let up = tree.lock().popup;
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
        assert_eq!(
            (d[0].0, d[0].1.kind, d[0].1.target),
            (module, POPUP_RESULT, OBJECT_INVALID)
        );
    }

    /// 0x0070990E..0x00709934: the creator is the controlled creature (CCPlayer+0x5C), not the hero.
    #[test]
    fn the_popup_results_creator_is_the_controlled_creature_not_the_hero() {
        let (tree, mut world, a) = boxed("");
        assert_ne!(a, world.hero());
        let d = press(&tree, &mut world, 1, 2, None);
        assert_eq!(d[0].1.creator, a);
    }

    /// 0x0070994B, 0x0070995F, 0x0070996C, 0x00709981: object 0 the owner, int 0 the row, int 1 the button, string 0
    /// the layer's input text; an owner of -1 is OBJECT_INVALID.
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
        assert_eq!(d[0].1.data.objects(), vec![OBJECT_INVALID]);
    }

    #[test]
    fn script_dialog_callback_preserves_the_owner_high_bit() {
        let (tree, mut world, _) = boxed("");
        let owner = 0x8000_0123;
        let (_, callbacks) = show_popup_buttons(3, owner, |_| String::new());
        let args = script_dialog_result(&callbacks[0]).unwrap();
        let delivery = press(&tree, &mut world, args[0], args[1], Some(args[OWNER_ARG]));
        assert_eq!(delivery[0].1.data.objects(), [owner]);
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
        let t = tree.lock();
        assert!(!t.popup && !t.any_screen());
    }

    /// A talk table that has every string.
    #[expect(
        clippy::unnecessary_wraps,
        reason = "handed as the talk-table lookup, whose type answers an Option for a string the table lacks"
    )]
    fn any_string(_: u32) -> Option<String> {
        Some(String::new())
    }

    /// `ShowPopup` 0x00606BD0 refuses a box while one is up (+0x1FA, JNZ at 0x00606BE4), and the result event runs
    /// before the close clears it (0x00709996, then 0x007099CA): a box the event's scripts ask for is refused, not
    /// shown after the close.
    #[test]
    fn a_box_asked_for_by_the_popup_result_is_refused() {
        let (tree, mut world, _) = boxed("");
        handle_message_script_dialog_result_message(&tree, &mut world, 1, 1, None, |world, _, _| {
            world.interface_mut().load_game_from_slot_unreadable(any_string);
        });
        assert_eq!(world.interface().popup_pending, None);
        assert!(!world.interface().popup_up, "the box closes");
        assert!(!tree.lock().popup, "the box closes");
    }

    /// 0x00606BDE reads the byte +0x1FA itself: a result that comes with no box up refuses nothing for it, so the first
    /// box the event's scripts ask for waits (+0x1F9) and the second is refused (0x00606BDC).
    #[test]
    fn a_box_asked_for_by_a_result_with_no_box_up_waits() {
        let (tree, mut world, _) = boxed("");
        tree.lock().popup = false;
        world.interface_mut().popup_up = false;
        handle_message_script_dialog_result_message(&tree, &mut world, 1, 1, None, |world, _, _| {
            world.interface_mut().load_game_from_slot_unreadable(any_string);
            world.interface_mut().module_missing("m", None, any_string);
        });
        let waiting = world.interface().popup_pending.as_ref().map(|p| p.message);
        assert_eq!(waiting, Some(paragon_core::gui::load_slot::LOAD_FAILED_TEXT));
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
        let t = tree.lock();
        assert!(t.popup && t.up(paragon_core::gui::full_screen::Screen::PopupLayer));
    }

    /// 0x007099E3 and 0x007099E7: true with a module, false (BL, cleared at 0x007098ED) without.
    #[test]
    fn the_handler_answers_true_with_a_module_and_false_without() {
        let (tree, mut world, _) = boxed("");
        let answer =
            |world: &mut World| handle_message_script_dialog_result_message(&tree, world, 1, 1, None, |_, _, _| {});
        assert!(answer(&mut world));
        let module = world.module();
        world.destroy(module);
        assert!(!answer(&mut world));
    }
}
