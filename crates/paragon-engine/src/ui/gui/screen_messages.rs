//! The book screens' messages and keys: the inventory, the character record, the level-up and its chains.

use crate::conversation::dialogue::talks::Talks;

use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::gui::full_screen::{Screen, Toggled};
use paragon_core::gui::tree::Invoke;

mod chains;
mod inventory;
mod keys;
mod levelup;
mod navigation;

pub(super) use chains::{levelup_chains, make_chains};
pub(super) use keys::screen_keys;
pub(crate) use levelup::character_record_show;
pub(super) use navigation::script_screen_asks;

use chains::abilities_chains;
use levelup::run_event;
pub(crate) use navigation::full_screen_shown;

/// The book screens' messages (the inventory, the character record, the level-up): which is up, and what the
/// inventory's equip, unequip, drop, tabs, sort and character arrows do. True where it was one.
pub(super) fn screen_message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GUI.").unwrap_or(name);
    screen_message_parts(name, args, tree, world, install, cache, talks)
}

pub(super) fn screen_message_parts(
    name: &str,
    args: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    // These handlers use at most three numbers; keep the parser's skipping of non-numeric words.
    let mut numbers = args.split_whitespace().filter_map(|a| a.parse::<i32>().ok());
    let parsed = [numbers.next(), numbers.next(), numbers.next()];
    let count = parsed.iter().take_while(|n| n.is_some()).count();
    let values = parsed.map(|n| n.unwrap_or(0));
    let n = &values[..count];

    match name {
        // The full-screen stack's messages, core's handlers (`paragon_core::gui::full_screen`): `ToggleFullScreenGUI`
        // (0x0060F2A0), `SetFullScreenGUI` (0x0060B260), the Tab cycles (0x006117B0, 0x00611890) and
        // `DisplayLastFullScreenGUIMessage` (0x00611780), each answering the scene it showed, whose show hooks run
        // here. No screen is set outside the game.
        "ToggleFullScreenGUI"
        | "ToggleFullScreenGUIMessage"
        | "SetFullScreenGUIMessage"
        | "SetFullScreenGUI"
        | "DisplayLastFullScreenGUIMessage"
        | "CycleFullScreenGUIRightMessage"
        | "CycleFullScreenGUILeftMessage" => {
            let (shown, inventory_was_up) = {
                let mut t = tree.lock();
                if t.front_end != 2 {
                    return true;
                }
                // What the show pops (`ShowOnlyFullScreen` 0x00611740): the inventory up is the loot panel closed.
                let inventory_was_up = t.up(Screen::Inventory);
                let status = world.world_map().gui_status();
                let mode = world.game_mode_controller().mode();
                let shown = match name {
                    "SetFullScreenGUIMessage" | "SetFullScreenGUI" => {
                        t.handle_message_set_full_screen_gui_message(args, status, mode)
                    }
                    "DisplayLastFullScreenGUIMessage" => Some(t.handle_message_display_last_full_screen_gui_message()),
                    "CycleFullScreenGUIRightMessage" | "CycleFullScreenGUILeftMessage" => {
                        t.handle_message_cycle_full_screen_gui_message(name.contains("Right"))
                    }
                    _ => match t.handle_message_toggle_full_screen_gui_message(world, args, status) {
                        Toggled::Shown(screen) => Some(screen),
                        Toggled::NotHandled => return false,
                        Toggled::Hidden | Toggled::Refused => None,
                    },
                };
                (shown, inventory_was_up)
            };
            if let Some(screen) = shown {
                if world.interface().open_container.is_some()
                    && paragon_core::gui::tree::Tree::shown_alone_lets_container_go(screen, inventory_was_up)
                {
                    world.interface_mut().open_container = None;
                }
                full_screen_shown(tree, world, install, cache, talks, screen);
            }
        }
        // A screen over the one up (the Escape menu's Save Game and Load Game): `PushGUIScreenMessage` (0x00610D20).
        "GameModeController.PushGUIScreen" | "PushGUIScreenMessage" => {
            let mut tree = tree.lock();
            if !tree.handle_message_push_gui_screen_message(args) {
                // A screen Paragon has not (e.g. online community features): the start menu, which hid its buttons for
                // it, has them back as if it had been closed at once.
                if tree.front_end == 0 {
                    debug!("gui: no screen {args}: the start menu's buttons back");
                    tree.invokes
                        .push(Invoke::new("startmenu2", "StartMenu", "ShowContents"));
                } else {
                    warn!("gui: no screen {args} to push");
                }
            }
        }
        // A hide of one screen by its name (the item examined's Close sends `GUI.HideGUIScreen ItemExamine`):
        // `HideGUIScreenMessage` (0x0060FAF0); Escape's `PopGUIScreenMessage` (0x0060F270) pops the top.
        "GameModeController.HideGUIScreen" | "HideGuiScene" | "HideGUIScreen" => {
            tree.lock().handle_message_hide_gui_screen_message(world, args);
        }
        "PopGUIScreenMessage" => tree.lock().handle_message_pop_gui_screen_message(world),
        // The message box (`Popups.ShowDialogBox` has set its text and buttons under GUIPopupLayer), in the game, at
        // the start menu and in creation alike: core's `HandleMessage_ShowDialogBoxMessage` (0x0060BB60). Inventory,
        // store, the main menu, the save screen, options, the start menu and creation send it (`Popups.ShowDialogBox`
        // in their movies).
        "ShowDialogBox" => {
            tree.lock().handle_message_show_dialog_box_message();
        }
        // `<movie> <function path> <argument>`: a button's callback (`_root.DialogBoxCallback0` of the movie that
        // asked) or a movie's own call, made as HandleMessage_InvokeCallbackMessage (0x0060ED40) makes it
        // (`Invoke::invoke_callback`).
        "InvokeCallback" | "GameModeController.InvokeCallbackMessage" | "InvokeCallbackMessage" => {
            let mut tree = tree.lock();
            if let Some(call) = Invoke::invoke_callback(args) {
                tree.invokes.push(call);
            }
        }
        // The Escape menu's Quit (MainMenu.as:170): back to the start menu, the game let go (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenuMessage" | "GameModeController.ShutDownToStartMenuMessage" => {
            tree.lock().to_start_menu = true;
        }

        // `GoToItem <item>` (handler 0x00606A70): the Inventory full screen: the handler (decompiled) builds
        // `SetFullScreenGUIMessage "Inventory"` and sends it, and reads nothing of the message, the item included.
        "GoToItem" => return screen_message_parts("SetFullScreenGUI", "Inventory", tree, world, install, cache, talks),
        // `GoToGuiWithFollowerMessage <screen> <follower>` (handler 0x0060B430): a follower of the party's pool only
        // (`CCParty::IsInPartyPool`), then its screen full screen; the next GUI mode opens on it (0x00606C60,
        // `GameModeGUI::Enter`).
        "GoToGuiWithFollower" | "GoToGuiWithFollowerMessage" => {
            let pool = world.party_state().membership.pool();
            let Some((screen, follower)) = paragon_core::gui::system::go_to_gui_with_follower(args, pool) else {
                return true;
            };
            tree.lock().gui_follower = Some(follower);
            return screen_message_parts("SetFullScreenGUI", screen, tree, world, install, cache, talks);
        }
        // Every dialog result's (0x0060FB50).
        "DialogBoxClosed" | "DialogBoxClosedMessage" => tree.lock().handle_message_dialog_box_closed_message(world),

        // The portraits' select-all toggle (Portraits.as SelectAllToggle_mc: both buttons send it), as `=` does
        // (follow.rs): ToggleFullPartySelectMessage (0x00636E40).
        "Party.ToggleFullPartySelectMessage" | "ToggleFullPartySelectMessage" => {
            paragon_core::game::party::selection::select_all(world);
        }
        // `HideMainInterface` (V, Alt+Z; keymap.rs): the HUD's scenes down, or back (0x00606720 flips +0x1F8).
        "ToggleMainInterfaceMessage" => {
            tree.lock().toggle_main_interface();
        }
        // The portraits' HoldPositionToggle_mc writes HoldPositions, as H does (0x0062F1F0).
        "Party.HoldPositions" => {
            let hold = matches!(args.trim(), "true" | "1");
            if world.party_state().hold != hold {
                world.party_state_mut().hold = hold;
            }
        }
        // The quickbar movie's lock and expansion (Quickbar.as: SetValue after a click on the lock, after a drag of the
        // handle): the party's attributes, which the save keeps (`CCParty::WriteToSave` 0x006343A0).
        "Party.QuickbarLocked" => {
            let locked = matches!(args.trim(), "true" | "1");
            if world.party_state().quickbar_locked != locked {
                world.party_state_mut().quickbar_locked = locked;
            }
        }
        "Party.QuickbarExpandValue" => {
            let expand: f32 = args.trim().parse().unwrap_or(0.0);
            if world.party_state().quickbar_expand.to_bits() != expand.to_bits() {
                world.party_state_mut().quickbar_expand = expand;
            }
        }
        // The map movie's zoom and legend (Map.as: SetValue as the map closes): the player's attributes, which the save
        // keeps with the player (16295, 16296).
        "Player.MapZoom" => {
            if let Ok(zoom) = args.trim().parse::<f32>()
                && world.interface().map_zoom.to_bits() != zoom.to_bits()
            {
                world.interface_mut().map_zoom = zoom;
            }
        }
        "Player.LegendVisible" => {
            let visible = matches!(args.trim(), "true" | "1");
            if world.interface().legend_visible != visible {
                world.interface_mut().legend_visible = visible;
            }
        }
        // The appearance page's Background slider set (`GUIPaperdoll::SetPortraitBackground` 0x007FF450): the party
        // hero's record takes the value the paper creature's took.
        paragon_core::gui::portrait::BACKGROUND_SET => {
            if let Ok(value) = args.trim().parse() {
                paragon_core::game_modes::chargen::gui_paperdoll::set_portrait_background(world, value);
            }
        }
        // `SelectAdjacentCharacter` (0x0060EE60; next 0x0060F3B0, previous 0x0060F3C0): the screens' creature steps
        // from the one selected (`paragon_core::gui::adjacent_character::select_adjacent_character`), and the
        // controlled creature stays who it is (`SetSelectedChar` 0x0060C830). With the record up the module is told at
        // once (`char_record_opened`).
        "SelectNextCharacterMessage"
        | "SelectPreviousCharacterMessage"
        | "SelectNextCharacter"
        | "SelectPreviousCharacter" => {
            let controlled = paragon_core::game::party::selection::controlled(world.party_state());
            let (in_camp, who) = {
                let tree = tree.lock();
                (tree.in_camp, tree.selected_char.unwrap_or(controlled))
            };
            // The call at 0x0060F3B2 (the next one's handler).
            let next = paragon_core::gui::adjacent_character::select_adjacent_character(
                world,
                in_camp,
                who,
                name.starts_with("SelectNext"),
            ); // 0x0060F3B2
            if let Some(next) = next {
                let record_up = {
                    let mut t = tree.lock();
                    t.set_selected_char(Some(next));
                    t.up(Screen::CharacterRecord)
                };
                if let Some(event) = paragon_core::gui::adjacent_character::char_record_opened(world, record_up, next) {
                    run_event(world, install, cache, talks, event);
                }
                // The skills' and the spells' screen reads the new creature's list as soon as it is told of it.
                abilities_chains(tree, world, install, cache, talks, next);
            }
        }

        // `FindAbilityChains <creature> <type> <mode>`: the level-up's list of that type for the creature, made by
        // paragon-core's `ability_chains` (the one rule of what it has and can learn) and served under
        // `CharGenCreature.Stats`.
        "GameModeController.FindAbilityChains" => {
            let (Some(&c), Some(&kind), Some(&mode)) = (n.first(), n.get(1), n.get(2)) else {
                return true;
            };
            make_chains(tree, world, install, cache, talks, c as u32, kind, mode);
        }

        // An alert faded out or clicked (notifications.gfx's `Alert.Hide`).
        "Party.HideAlert" => {
            if let Some(&kind) = n.first() {
                tree.lock().alerts.hide(kind);
            }
        }
        // A banner played to its end (UberNotificationArea's `ClearHeadAlert`): CCParty's HideUberAlertMessage
        // (0x0062F240).
        "Party.HideUberAlert" => crate::ui::approval::hide_uber(&mut tree.lock().alerts, world),
        // A quest alert's click (Alert.as `OnButtonAction`): `GoToQuest <resref> <completed>` (GoToQuestMessage,
        // handler 0x00606860): the Journal's NotificationQuest and NotificationQuestIsCompleted set (0x00707DB0), then
        // `SetFullScreenGUIMessage("Journal")` (0x00605DB0, sent at 0x006068A7). The completed flag comes as the movie
        // read `.QuestCompleted`, "0" or "1" here (the engine's message takes a byte from a Boolean, gui-09: Paragon's
        // tree answers the member as a number).
        "GoToQuest" => {
            let mut words = args.split_whitespace();
            let quest = words.next().unwrap_or_default().to_owned();
            let completed = words
                .next()
                .is_some_and(|c| c == "true" || c.parse::<f64>().is_ok_and(|v| v != 0.0));
            info!("gui: go to quest {quest} (completed {completed})");
            tree.lock().journal_scene.go_to_quest(quest, completed);
            return screen_message_parts("SetFullScreenGUI", "Journal", tree, world, install, cache, talks);
        }
        // `GoToCodex <entry>` (handler 0x00606910): 0x00707E30 points the journal at it, then the Journal full screen.
        "GoToCodex" => {
            let entry = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.lock().journal_scene.go_to_codex(entry);
            return screen_message_parts("SetFullScreenGUI", "Journal", tree, world, install, cache, talks);
        }
        // `GoToJournalPRCTab [<content>]` (handler 0x006069C0): 0x00707EA0 opens on the content tab, then the Journal.
        "GoToJournalPRCTab" => {
            let content = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.lock().journal_scene.go_to_journal_prc_tab(content);
            return screen_message_parts("SetFullScreenGUI", "Journal", tree, world, install, cache, talks);
        }
        // The tutorial box's Next or Close (popuplayer's `Tutorials.ConsumeTutorial`, 0 the head, else all).
        "Tutorials.ConsumeTutorial" => crate::ui::tutorials::consume(world, n.first().copied().unwrap_or(0)),

        _ => {
            return levelup::levelup_message(name, args, n, tree, world, install, cache, talks)
                || inventory::inventory_message(name, args, n, tree, world, install, cache, talks);
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A callback by either spelling only calls the movie's function: a box up stays up, on the stack and in the
    /// interface's byte. The popup layer's buttons send their callbacks as `GUI.InvokeCallback <movie> <function>`.
    /// [InvokeCallbackMessage 0x0060ED40: FindMovie and Invoke alone; DialogBoxClosedMessage 0x0060FB50 takes the box
    /// down]
    #[test]
    fn a_callback_closes_no_box() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let tree = SharedTree::default();
        let mut world = paragon_core::world::World::default();
        world.interface_mut().popup_up = true;
        tree.lock().full_screens.show_and_push(Screen::PopupLayer);
        for name in ["InvokeCallbackMessage", "InvokeCallback"] {
            let message = format!("{name} Quickbar Quickbar.ActivateQuickslot 1");
            let cache = crate::scripting::ScriptCache::default();
            assert!(
                screen_message(&message, &tree, &mut world, &install, &cache, &Talks::default()),
                "{name}"
            );
            assert!(world.interface().popup_up, "{name}");
            assert!(tree.lock().up(Screen::PopupLayer), "{name}");
        }
        assert_eq!(tree.lock().invokes.len(), 2);
    }
}
