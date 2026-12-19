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
use crate::world::level::{GameDir, Install};
use bevy::prelude::*;
use paragon_core::gui::Popup;
use paragon_core::gui::load_slot::GuiDialogAction;
use paragon_core::gui::panels::popup::{
    OWNER_ARG, POPUPS_TABLE, PopupData, gui_dialog_result, handle_message_gui_dialog_result_message,
    script_dialog_result, show_popup_buttons, show_popup_layer, shows_pending,
};
use paragon_data::tables::Tables;
use std::collections::{HashSet, VecDeque};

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
    let message_id = p.message;
    let kind = p.kind;
    let data = build_popup_data(p, &install.0, &talks);
    show_popup_layer(&mut t.written, &data);
    info!("gui: popup {message_id} (row {kind}): {:?}", data.message);
    // `ShowDialogBoxMessage` sent to the GUI system (0x0060BB2A): the popup layer shown where it is not, then told to
    // show the box.
    t.handle_message_show_dialog_box_message();
}

/// Resolves a [`Popup`] into the `GUIPopupLayer` text and button arrays.
fn build_popup_data(p: Popup, install: &paragon_assets::Index, talks: &Talks) -> PopupData {
    let text = |id: i32| {
        u32::try_from(id)
            .ok()
            .and_then(|id| talks.string(id))
            .unwrap_or_default()
    };
    let message = p.text(&text(p.message));
    // A script's box has the row's four labels, each column's, and a callback for each, numbered by its column (1 to
    // 4); the layer counts the labels up to the first without text (0x00709280). Engine-built boxes (`PopupData`)
    // carry button 0 in `p.notice` and any extra buttons (slots 1..4) in `p.extra_buttons`.
    let mut data = PopupData {
        message,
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
            for (slot, button) in p.extra_buttons.into_iter().enumerate() {
                if let Some((label, callback)) = data.labels.get_mut(slot + 1).zip(data.callbacks.get_mut(slot + 1)) {
                    *label = text(button.label);
                    *callback = button.callback;
                }
            }
        }
        None => {
            (data.labels, data.callbacks) = show_popup_buttons(p.kind, p.owner, |column| {
                install
                    .worksheet_cell(POPUPS_TABLE, p.kind, column)
                    .ok()
                    .and_then(|c| c.number())
                    .filter(|n| *n > 0.0)
                    .map_or_default(|label| text(label as i32))
            });
        }
    }
    data
}

/// Expands `uids` with any transitive prerequisite `micro_content_id`s from `records`, preserving order without cycles
/// (`AddInsManager::EnableAddIn` 0x005F5F40 with `recurse = true`, `AddInsManager.cpp:1268-1274`).
fn expand_add_in_prereqs(uids: &[String], records: &[paragon_formats::addins::AddInRecord]) -> Vec<String> {
    let mut ordered = Vec::new();
    let mut seen = HashSet::new();
    let mut queue: VecDeque<String> = uids.iter().cloned().collect();
    while let Some(uid) = queue.pop_front() {
        let key = uid.to_ascii_lowercase();
        if !seen.insert(key) {
            continue;
        }
        if let Some(record) = records.iter().find(|r| r.uid.eq_ignore_ascii_case(&uid)) {
            for (_, prereq_uid, _) in &record.prereqs {
                if !prereq_uid.is_empty() {
                    queue.push_back(prereq_uid.clone());
                }
            }
        }
        ordered.push(uid);
    }
    ordered
}

/// Persists enabled state for `disabled_uids` (and any prerequisites) to `<profile>/Settings/AddIns.xml`, updates
/// `tree.content.installed` and `tree.add_ins_dirty`, and refreshes `tree.module_infos` (`0x005DAA30` case 1).
fn enable_disabled_add_ins(cx: &Cx, disabled_uids: &[String]) {
    if disabled_uids.is_empty() {
        return;
    }
    let (ctx_game, ctx_profile, _) = cx.install.add_in_context();
    let game = cx
        .world
        .ecs()
        .get_resource::<GameDir>()
        .map_or_else(|| ctx_game.to_path_buf(), |g| g.0.clone());
    let profile = ctx_profile
        .map(std::path::Path::to_path_buf)
        .or_else(paragon_assets::profile_folder);
    let records = paragon_data::add_ins::records_with_profile(profile.as_deref(), cx.install, &game, |_| None)
        .unwrap_or_default();
    let uids = expand_add_in_prereqs(disabled_uids, &records);

    let mut t = cx.tree.lock();
    t.enable_installed_add_ins(&uids);
    if let Some(profile) = profile.as_deref() {
        for uid in &uids {
            if let Err(e) = paragon_data::add_ins::set_add_in_enabled_in_profile(profile, &game, uid, true) {
                warn!("gui: failed to persist AddIns.xml enabling {uid}: {e}");
            }
        }
    }
    let locale = paragon_assets::language().to_ascii_lowercase();
    crate::ui::content::refresh_module_info_list(&mut t, &game, profile.as_deref(), &locale);
}

/// Re-requests loading `name` after an add-in warning prompt (`0x005DAA30` answers 1 and 3), matching the sync/async
/// dispatch in `ui::saves::jobs::run_world_jobs`.
fn retry_pending_save_load(world: &mut World, name: &str) {
    let sync = crate::settings::Settings::in_world(world).load_sync;
    let has_load_screen = world.contains_resource::<crate::ui::loadscreen::LoadScreen>();
    if !sync && has_load_screen {
        crate::ui::saves::close_screens(world);
        crate::save::savegame::loading::retry_load_by_name(world, name.to_owned());
        info!("gui: retrying async save load for {name}");
    } else {
        let loaded = match crate::save::savegame::open(name) {
            Ok(loaded) => crate::save::savegame::loading::load_opened(world, loaded),
            Err(e) => {
                world.resource_mut::<paragon_core::gui::Interface>().add_in_load.clear();
                if let Some(talks) = world.get_resource::<Talks>().cloned() {
                    world
                        .resource_mut::<paragon_core::gui::Interface>()
                        .load_game_from_slot_unreadable(|id| talks.string(id));
                }
                Err(e)
            }
        };
        match loaded {
            Ok(area) => {
                crate::ui::saves::into_game(world);
                info!("gui: retried load of {name} at {area}");
            }
            Err(e) => error!("gui: retrying load of {name}: {e}"),
        }
    }
}

/// A script box's button: the box is down and the module told at once (EVENT_TYPE_POPUP_RESULT, run on the module as
/// the engine's handler does).
pub(crate) fn message(cx: &mut Cx, message: &str) -> bool {
    if let Some(answer) = gui_dialog_result(message) {
        let action = {
            let mut tree = cx.tree.lock();
            handle_message_gui_dialog_result_message(&mut tree, cx.world, answer, |id| cx.talks.string(id))
        };
        match action {
            GuiDialogAction::Closed | GuiDialogAction::ConfirmForceLoad => {}
            GuiDialogAction::EnableAndLoad { save, disabled_uids } => {
                enable_disabled_add_ins(cx, &disabled_uids);
                retry_pending_save_load(cx.world.ecs_mut(), &save);
            }
            GuiDialogAction::ForceLoad { save } => {
                retry_pending_save_load(cx.world.ecs_mut(), &save);
            }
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

    fn talks_with(entries: &[(u32, &str)]) -> Talks {
        use paragon_formats::{talk_tables, tlk};
        let encoded: Vec<(u32, Option<&str>)> = entries.iter().map(|&(id, text)| (id, Some(text))).collect();
        let mut tables = talk_tables::TalkTables::new();
        tables.push(talk_tables::Entry {
            name: "test".into(),
            file: "test".into(),
            female: false,
            table: std::sync::Arc::new(tlk::Table::parse(tlk::encode(&encoded)).unwrap()),
        });
        Talks::from_tables(tables)
    }

    /// `build_popup_data` + `show_popup_layer`: unauthorized (1 button), missing (2 buttons), disabled (3 buttons),
    /// and force-load confirmation (2 buttons) populate `GUIPopupLayer` text, labels, and callbacks matching vanilla.
    #[test]
    fn add_in_engine_popups_fill_all_buttons_and_appended_names() {
        use paragon_core::gui::load_slot::{
            ADD_IN_DISABLED_TEXT, ADD_IN_ENABLE_AND_LOAD_BUTTON, ADD_IN_FORCE_LOAD_BUTTON,
            ADD_IN_FORCE_LOAD_CONFIRM_TEXT, ADD_IN_MISSING_TEXT, ADD_IN_UNAUTHORIZED_TEXT, MODULE_MISSING_BUTTON,
            add_in_disabled_popup, add_in_force_load_confirm_popup, add_in_missing_popup, add_in_unauthorized_popup,
        };
        use paragon_core::gui::mode_effects::FAIL_POPUP_BUTTON;

        let dir = std::env::temp_dir().join(format!("paragon-popup-addins-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        let talks = talks_with(&[
            (ADD_IN_UNAUTHORIZED_TEXT as u32, "Unauthorized:"),
            (ADD_IN_MISSING_TEXT as u32, "Missing:"),
            (ADD_IN_DISABLED_TEXT as u32, "Disabled:"),
            (ADD_IN_FORCE_LOAD_CONFIRM_TEXT as u32, "Force load confirm?"),
            (ADD_IN_FORCE_LOAD_BUTTON as u32, "Force Load"),
            (ADD_IN_ENABLE_AND_LOAD_BUTTON as u32, "Enable and Load"),
            (FAIL_POPUP_BUTTON, "OK"),
            (MODULE_MISSING_BUTTON as u32, "Cancel"),
        ]);

        let p = add_in_unauthorized_popup(vec!["DLC U".into()]);
        let data = build_popup_data(p, &install, &talks);
        assert_eq!(data.message, "Unauthorized:\nDLC U");
        assert_eq!(data.labels, ["OK", "", "", ""]);
        assert_eq!(data.callbacks, ["GUI.DialogBoxClosed", "", "", ""]);

        let p = add_in_missing_popup(vec!["DLC M1".into(), "DLC M2".into()]);
        let data = build_popup_data(p, &install, &talks);
        assert_eq!(data.message, "Missing:\nDLC M1\nDLC M2");
        assert_eq!(data.labels, ["Force Load", "Cancel", "", ""]);
        assert_eq!(
            data.callbacks,
            [
                "CClientExoApp.GUIDialogResult 2 0",
                "CClientExoApp.GUIDialogResult",
                "",
                "",
            ]
        );

        let p = add_in_disabled_popup(vec!["DLC D".into()]);
        let data = build_popup_data(p, &install, &talks);
        assert_eq!(data.message, "Disabled:\nDLC D");
        assert_eq!(data.labels, ["Force Load", "Enable and Load", "Cancel", ""]);
        assert_eq!(
            data.callbacks,
            [
                "CClientExoApp.GUIDialogResult 2 0",
                "CClientExoApp.GUIDialogResult 1 0",
                "CClientExoApp.GUIDialogResult",
                "",
            ]
        );

        let p = add_in_force_load_confirm_popup();
        let data = build_popup_data(p, &install, &talks);
        assert_eq!(data.message, "Force load confirm?");
        assert_eq!(data.labels, ["Force Load", "Cancel", "", ""]);
        assert_eq!(
            data.callbacks,
            [
                "CClientExoApp.GUIDialogResult 3 0",
                "CClientExoApp.GUIDialogResult",
                "",
                "",
            ]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn expand_add_in_prereqs_follows_transitive_prereqs_without_looping() {
        use paragon_formats::addins::AddInRecord;

        let records = vec![
            AddInRecord {
                uid: "DAO_A".into(),
                prereqs: vec![(1, "DAO_B".into(), "B".into())],
                ..Default::default()
            },
            AddInRecord {
                uid: "DAO_B".into(),
                prereqs: vec![(2, "dao_a".into(), "A".into()), (3, "DAO_C".into(), "C".into())],
                ..Default::default()
            },
            AddInRecord {
                uid: "DAO_C".into(),
                ..Default::default()
            },
        ];
        assert_eq!(
            expand_add_in_prereqs(&["dao_a".into()], &records),
            ["dao_a", "DAO_B", "DAO_C"]
        );
    }

    /// `CClientExoApp.GUIDialogResult 1 0` (Enable and Load) persists `Enabled="1"` into `<profile>/Settings/AddIns.xml`,
    /// sets `tree.add_ins_dirty`, updates `tree.content.installed` and `tree.module_infos`, and queues the retry load.
    #[test]
    fn gui_dialog_result_enable_and_load_persists_profile_xml_and_retries() {
        use paragon_core::gui::load_slot::{ADD_IN_FORCE_LOAD_BUTTON, MODULE_MISSING_BUTTON};
        use paragon_core::gui::mode_effects::FAIL_POPUP_BUTTON;
        use paragon_formats::addins::AddInRecord;

        let root = std::env::temp_dir().join(format!("paragon-popup-enable-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("game");
        let profile = root.join("profile");
        std::fs::create_dir_all(game.join("Addins/dao_prc_lel/module/data")).unwrap();
        std::fs::write(game.join("Addins/dao_prc_lel/module/data/test.gda"), b"gda").unwrap();
        std::fs::create_dir_all(profile.join("Settings")).unwrap();
        std::fs::write(
            profile.join("Settings/AddIns.xml"),
            r#"<?xml version="1.0" encoding="utf-8"?>
<AddInsList>
  <AddInItem UID="DAO_PRC_LEL" Name="LEL" ExtendedModuleUID="" Priority="100" Enabled="0" Format="1" RequiresAuthorization="1">
    <Title DefaultText="Leliana's Song"/>
    <Type>2</Type>
  </AddInItem>
</AddInsList>"#,
        )
        .unwrap();

        let install = paragon_assets::Index::build(&game, Some(&profile), None).unwrap();
        let talks = talks_with(&[
            (ADD_IN_FORCE_LOAD_BUTTON as u32, "Force Load"),
            (MODULE_MISSING_BUTTON as u32, "Cancel"),
            (FAIL_POPUP_BUTTON, "OK"),
        ]);

        let tree = SharedTree::default();
        {
            let mut t = tree.lock();
            t.popup = true;
            t.content.refresh_offline(
                &[AddInRecord {
                    uid: "DAO_PRC_LEL".into(),
                    title: "Leliana's Song".into(),
                    kind: 2,
                    enabled: false,
                    requires_authorization: true,
                    authorized: true,
                    ..Default::default()
                }],
                &[],
            );
        }

        let mut world = World::default();
        world.ecs_mut().insert_resource(GameDir(game));
        world.ecs_mut().insert_resource(crate::settings::Settings::default());
        world
            .ecs_mut()
            .insert_resource(crate::ui::loadscreen::LoadScreen::default());
        world.ecs_mut().insert_resource(tree.clone());
        {
            let ui = world.interface_mut();
            ui.popup_up = true;
            ui.add_in_load.pending_save = Some("own:Hero/Slot_1".into());
            ui.add_in_load.disabled_uids = vec!["DAO_PRC_LEL".into()];
        }

        let mut cache = crate::scripting::ScriptCache::default();
        let mut job = crate::ui::saves::SaveJob::default();
        let mut chargen = crate::ui::gui::chargen_messages::CharGenState::default();
        let mut cx = Cx {
            tree: &tree,
            world: &mut world,
            install: &install,
            cache: &mut cache,
            talks: &talks,
            job: &mut job,
            chargen: &mut chargen,
        };

        assert!(message(&mut cx, "CClientExoApp.GUIDialogResult 1 0"));
        {
            let t = tree.lock();
            assert!(!t.popup);
            assert!(t.add_ins_dirty);
            assert!(t.content.installed[0].status);
            assert!(t.module_infos.iter().any(|m| m.name == "DAO_PRC_LEL"));
        }
        let xml = std::fs::read(profile.join("Settings/AddIns.xml")).unwrap();
        let items = paragon_formats::addins::read(&xml, "en-us").unwrap();
        assert!(items.iter().find(|i| i.uid == "DAO_PRC_LEL").unwrap().enabled);
        assert_eq!(
            world
                .ecs()
                .get_resource::<crate::save::savegame::loading::PendingSaveName>()
                .and_then(|p| p.0.as_deref()),
            Some("own:Hero/Slot_1")
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
