//! The book screens' messages and keys: the inventory, the character record, the level-up and its chains, a
//! portrait's talk.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::dispatch::Cx;
use crate::ui::gui::item_views::flash_if_full;
use crate::ui::gui::scene_host::QuickSaveKey;
use crate::ui::gui::{Messages, SharedTree};
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::AssignAbility;
use paragon_core::gui::GameMode;
use paragon_core::gui::screens::world_map_refused;
use paragon_core::gui::system::levelup_target;
use paragon_core::gui::tree::{Invoke, Screen};

/// The party member a right click on a portrait is for: the portrait's rollover made it the cursor's target
/// (`GameModeExplore.GUITargetedPlayer`), and the engine's primary action on another member of the party is to talk to it
/// (0x0070CAD0's kind 3, lib-agent-2's reading of 0x00712830; DAOLib dev/GUI.md).
#[derive(Resource, Default)]
pub(super) struct TalkAsked(pub(super) Option<u32>);

pub(super) fn portrait_talk(
    mut asked: ResMut<TalkAsked>,
    world: Res<ScriptWorld>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
    mut starts: MessageWriter<crate::conversation::dialogue::StartConversation>,
) {
    let Some(member) = asked.0.take() else { return };
    // Another member than the one controlled, the controlled creature having no order (the engine's rule), and no
    // conversation playing.
    if dialogue.is_playing()
        || member == paragon_core::game::party::selection::controlled(&world.0)
        || !world.0.idle(paragon_core::game::party::selection::controlled(&world.0))
        || !paragon_core::game::party::membership::members(&world.0).contains(&member)
    {
        return;
    }
    if let Some(dialog) = paragon_core::conversation::conversation_resref(&world.0, member) {
        let tag = world.0.get(member).map_or_else(String::new, |o| o.tag.clone());
        info!("portrait right click: talk to {tag}");
        starts.write(crate::conversation::dialogue::StartConversation {
            owner: member,
            other: paragon_core::scripting::value::OBJECT_INVALID,
            tag,
            file: dialog.to_owned(),
            forced: false,
        });
    }
}

/// The book screens' messages (the inventory, the character record, the level-up): which is up, and what the inventory's
/// equip, unequip, drop, tabs, sort and character arrows do. True where it was one.
pub(super) fn screen_message(
    message: &str,
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GUI.").unwrap_or(name);
    let n: Vec<i32> = args.split_whitespace().filter_map(|a| a.parse().ok()).collect();
    // The creature a `GUI.SelectedChar` message goes to.
    let controlled = paragon_core::game::party::selection::controlled(&world.0);
    let who = tree.0.lock().unwrap().selected_char.unwrap_or(controlled);
    match name {
        // `ToggleFullScreenGUI <scene>` (HandleMessage_ToggleFullScreenGUIMessage 0x0060F2A0): the scene's id from its name
        // (an unknown name is not handled); hides the full-screen stack (`HideFullScreenGUIMessage`'s handler 0x0060B2E0:
        // `FinishFullScreenGUIForMode` 0x0060B200, then the pop of every id) if the scene is the top of it, else shows it
        // as `SetFullScreenGUIMessage` does (any other full-screen GUI is hidden first).
        "ToggleFullScreenGUI" | "ToggleFullScreenGUIMessage" | "SetFullScreenGUIMessage" | "SetFullScreenGUI" => {
            let shared = tree;
            let mut tree = shared.0.lock().unwrap();
            // Not in a conversation or a cutscene (the key is not bound there, and the navbar is not shown). A script's
            // `SetFullScreenGUI` there is the exe's `SetGameMode(3)` request (0x0060B260 → 0x005D5E90), which the controller keeps
            // until the mode is over (`World::mode_request_waits`); it is shown then ([`screen_keys`] sends it again). The last
            // one asked wins: the handler calls `GameModeGUI::SetScreen` (0x0060B2B7) at each request, though the mode request
            // waits, and it only overwrites the mode's screen field (+0x14, 0x007183C0).
            let asked = Screen::named(args);
            // The toggle hides the scene on top of the stack without getting to the show (0x0060F2A0).
            let hides = !name.starts_with("SetFullScreenGUI") && asked.is_some_and(|screen| tree.top() == screen);
            // The key N and a script's open alike, after the toggle's hide (0x0060B260, `world_map_refused`): the refusal
            // comes before the mode's request and the mode's screen (`JZ` at 0x0060B299 over 0x0060B2A7 and 0x0060B2C2), so
            // a refused map asked under a conversation is not kept, and the screen kept before it stays.
            if !hides && world_map_refused(asked, world.0.interface.world_map.gui_status) {
                debug!("gui: the world map's GUI status is 0: no world map");
                return true;
            }
            let status = world.0.interface.world_map.gui_status;
            if name.starts_with("SetFullScreenGUI") && tree.keep_full_screen_request(args, status) {
                return true;
            }
            if tree.game_mode.is_dialog_or_cutscene() || tree.front_end != 2 {
                return true;
            }
            match asked {
                // The full-screen stack hidden by the hide's own handler (0x0060B2E0): the mode finished, every screen
                // popped, the top told first (its `FinishScene`).
                Some(_) if hides => {
                    tree.handle_message_hide_full_screen_gui_message(&mut world.0.interface, true);
                }
                Some(screen) => {
                    tree.show_screen(screen);
                    world.0.interface.open_container = None;
                    // The skills' and the spells' list is there before the movie's first read of it.
                    let selected = tree.members.get(tree.selected).map(|m| m.id);
                    drop(tree);
                    if let Some(creature) = selected {
                        abilities_chains(shared, world, install, cache, talks, creature);
                    }
                    // The journal's show fills its groups (0x00708280) before the movie reads them.
                    if screen == Screen::Journal {
                        crate::ui::journal::on_show(shared, world, talks);
                    }
                }
                None => debug!("gui: no screen {args} yet"),
            }
        }
        // Tab and Shift+Tab in a menu: the next or previous of the ring, only while exactly one full-screen GUI is up (the
        // stack +0x1E8..+0x1EC holds one id, 0x006118AC), shown as SetFullScreenGUI shows it (ShowOnlyFullScreen
        // 0x00611740); a screen not in the ring does not cycle.
        // `DisplayLastFullScreenGUIMessage` (0x00611780): the game into the GUI mode (`SetGameMode(3, 0, 0)`), and the last menu
        // of the ring shown again by `ShowOnlyFullScreen` (0x00611740), the inventory before any was.
        "DisplayLastFullScreenGUIMessage" => {
            let last = tree.0.lock().unwrap().last_ring();
            return screen_message(
                &format!("SetFullScreenGUI {}", last.name()),
                tree,
                world,
                install,
                cache,
                talks,
            );
        }
        "CycleFullScreenGUIRightMessage" | "CycleFullScreenGUILeftMessage" => {
            let next = tree.0.lock().unwrap().cycle_full_screen_gui(name.contains("Right"));
            if let Some(next) = next {
                return screen_message(
                    &format!("SetFullScreenGUI {}", next.name()),
                    tree,
                    world,
                    install,
                    cache,
                    talks,
                );
            }
        }
        // A screen over the one up (the Escape menu's Save Game and Load Game), and a hide of one by its name.
        "GameModeController.PushGUIScreen" | "PushGUIScreenMessage" => {
            let mut tree = tree.0.lock().unwrap();
            match Screen::named(args) {
                Some(screen) => tree.handle_message_push_gui_screen_message(screen),
                // A screen Paragon has not (the start menu's downloadable content and player profile): the menu, which hid
                // its buttons for it, has them back, as if it had been closed at once.
                None if tree.front_end == 0 => {
                    debug!("gui: no screen {args}: the start menu's buttons back");
                    tree.invokes
                        .push(Invoke::new("startmenu2", "StartMenu", "ShowContents"));
                }
                None => warn!("gui: no screen {args} to push"),
            }
        }
        // (The item examined's Close sends `GUI.HideGUIScreen ItemExamine`, ItemExamine.as.) A hide of one screen by its name is
        // `HideAndUnstack` (0x0060FAC0): the scene closed by id and taken off the full-screen stack; `PopGUIScreenMessage`
        // (0x0060F270) is the stack's top popped, and the mode finished (`FinishFullScreenGUIForMode`) when the stack is empty
        // (screen_keys' Escape).
        "GameModeController.HideGUIScreen" | "HideGuiScene" | "HideGUIScreen" => {
            tree.0.lock().unwrap().handle_message_hide_gui_screen_message(args);
        }
        // The message box (`Popups.ShowDialogBox` has set its text and buttons under GUIPopupLayer): the popup movie is told to
        // show it, and takes the pointer and the keys until a button is pressed (`HandleMessage_ShowDialogBoxMessage` 0x0060BB60:
        // the popup layer made sure of, then `PopupLayer.ShowDialogBoxFromGame` if its movie is found).
        "ShowDialogBox" => {
            let mut tree = tree.0.lock().unwrap();
            tree.popup = true;
            tree.invokes
                .push(Invoke::new("popuplayer", "PopupLayer", "ShowDialogBoxFromGame"));
        }
        // `<movie> <function path> <argument>`: a button's callback (`_root.DialogBoxCallback0` of the movie that asked) or
        // a movie's own call, made as HandleMessage_InvokeCallbackMessage (0x0060ED40) makes it (`Invoke::invoke_callback`).
        "InvokeCallback" | "GameModeController.InvokeCallbackMessage" | "InvokeCallbackMessage" => {
            let mut tree = tree.0.lock().unwrap();
            if let Some(call) = Invoke::invoke_callback(args) {
                tree.invokes.push(call);
            }
            if name == "InvokeCallback" {
                tree.handle_message_dialog_box_closed_message();
            }
        }
        // The Escape menu's Quit (MainMenu.as:170): back to the start menu, the game let go (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenuMessage" | "GameModeController.ShutDownToStartMenuMessage" => {
            tree.0.lock().unwrap().to_start_menu = true;
        }
        // Spending the points (`GoToLevelUp <creature> <flag>`: the record's button 0, a level-up alert's 1). The handler
        // (0x0060C700) opens nothing: it runs PLAYERLEVELUP (0x18) at once on the module with object 0 the creature, whose
        // sys_chargen asks StartCharGen(creature, 1) out of combat in explore or the GUI (DAOLib dev/CHARGEN.md; `front_end`
        // answers). The creature is the controlled one where the flag is set and it may level up by its +0xB84, else the
        // message's where CCCreature::CanLevelUp (0x006ACBC0) says so, else nobody.
        "GoToLevelUp" => {
            let asked = n.first().and_then(|c| u32::try_from(*c).ok());
            let flagged = n.get(1).is_some_and(|f| *f != 0);
            let can = |c: u32| {
                tree.0
                    .lock()
                    .unwrap()
                    .members
                    .iter()
                    .any(|m| m.id == c && m.can_level_up)
            };
            let target = levelup_target(
                controlled,
                world.0.interface.can_level_up.contains(&controlled),
                flagged,
                asked,
                can,
            );
            if let Some(creature) = target {
                run_chargen(world, install, cache, talks, creature, 24, vec![]);
            }
        }
        // `GoToItem <item>` (handler 0x00606A70): the Inventory full screen: the handler (decompiled) builds `SetFullScreenGUIMessage "Inventory"` and sends it, and reads nothing
        // of the message, the item included.
        "GoToItem" => return screen_message("SetFullScreenGUI Inventory", tree, world, install, cache, talks),
        // `GoToGuiWithFollowerMessage <screen> <follower>` (handler 0x0060B430): a follower of the party's pool only
        // (`CCParty::IsInPartyPool`), then its screen full screen; the next GUI mode opens on it (0x00606C60, `screen_pause`).
        "GoToGuiWithFollower" | "GoToGuiWithFollowerMessage" => {
            let pool = paragon_core::game::party::membership::pool(&world.0);
            let Some((screen, follower)) = paragon_core::gui::system::go_to_gui_with_follower(args, &pool) else {
                return true;
            };
            tree.0.lock().unwrap().gui_follower = Some(follower);
            return screen_message(
                &format!("SetFullScreenGUI {screen}"),
                tree,
                world,
                install,
                cache,
                talks,
            );
        }
        // Every dialog result's (0x0060FB50).
        "DialogBoxClosed" | "DialogBoxClosedMessage" => {
            tree.0.lock().unwrap().handle_message_dialog_box_closed_message()
        }
        // The level-up screen's events, as the engine raises them from its messages (DAOLib dev/CHARGEN.md): each is run at once
        // on the module with the creature as object 0, and sys_chargen applies it. `GUILevelUp::HandleMessage_CharGenStartMessage`
        // 0x00733D10 raises event 0x2C with the message's creature (+4) as object 0 and its int (+8) as int 0, and
        // `HandleMessage_CharGenSelectLevelupClassMessage` 0x00733DD0 event 0x34 the same way, both through `AIMaster::DeliverNow`.
        // `CharGenEnd <creature> <mode> <exit point>` (`GUICharGenBase::HandleMessage_CharGenEndMessage` 0x007FCA90): a
        // level-up's end, CHARGEN_END with the message's mode and exit point, and `CharGenCreature` cleared; the creation
        // screen is not up, so no paperdoll.
        "GUILevelUp.CharGenEnd" => {
            // The message's three words as they are (+4, +8, +0xC).
            let words: Vec<&str> = args.split_whitespace().collect();
            let end = paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEnd::parse(&words);
            let paperdoll = tree.0.lock().unwrap().front_end == 1;
            // The token cleared at its turn, last (0x007FCD5B). The level-up movie ends in its own mode, never creation's 0,
            // so no loading mode is asked for from here.
            let host = |step: &paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep| {
                if *step == paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::ClearCharGenCreature {
                    tree.0.lock().unwrap().chargen_creature = None;
                }
            };
            match crate::scripting::chargen::char_gen_end(
                world,
                install,
                cache,
                Some(talks),
                &end,
                paperdoll,
                |_| {},
                host,
            ) {
                Ok(_) => info!("level-up: the end {end:?}"),
                Err(e) => warn!("level-up: {e}"),
            }
        }
        "GUILevelUp.CharGenStart"
        | "GUILevelUp.AutoLevelUp"
        | "GUILevelUp.CharGenAssignAbility"
        | "GUILevelUp.CharGenSelectLevelupClass" => {
            let Some(&creature) = n.first() else { return true };
            let creature = creature as u32;
            let module = world.0.module();
            // A message's field the movie left out keeps its default, 0 (ui/messages.rs).
            let int = |i: usize| n.get(i).copied().unwrap_or(0);
            let event = match name {
                // 0x00733D10.
                "GUILevelUp.CharGenStart" => {
                    paragon_core::game_modes::chargen::gui_level_up::level_up_handle_message_char_gen_start_message(
                        module,
                        creature,
                        int(1),
                    )
                }
                // 0x007FCF60.
                "GUILevelUp.AutoLevelUp" => {
                    paragon_core::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(module, creature)
                }
                // The base's handler, as creation's (0x007FCE60): with no module nothing is raised.
                "GUILevelUp.CharGenAssignAbility" => {
                    let tokens: Vec<&str> = args.split_whitespace().collect();
                    let Some(e) = AssignAbility::parse(&tokens).handle_message(&world.0) else {
                        return true;
                    };
                    e
                }
                // 0x00733DD0.
                _ => paragon_core::game_modes::chargen::gui_level_up::level_up_handle_message_char_gen_select_levelup_class_message(
                    module,
                    creature,
                    int(1),
                ),
            };
            run_event(world, install, cache, talks, event);
        }
        "GUICharGen.CharGenAssignAttribute" | "GUICharGen.CharGenAssignAbility"
            if tree.0.lock().unwrap().screen == Screen::LevelUp =>
        {
            let (Some(&creature), Some(&a), Some(&b)) = (n.first(), n.get(1), n.get(2)) else {
                return true;
            };
            let kind = if name == "GUICharGen.CharGenAssignAttribute" {
                paragon_core::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES
            } else {
                paragon_core::gui::levelup::CHARGEN_ASSIGN_ABILITIES
            };
            let module = world.0.module();
            let mut event = paragon_core::scripting::events::EventData::new(kind);
            event.creator = module;
            event.target = module;
            event.objects = vec![creature as u32];
            event.ints = vec![a, b];
            run_event(world, install, cache, talks, event);
        }
        // The portraits' select-all toggle (Portraits.as SelectAllToggle_mc: both buttons send it), as `=` does
        // (follow.rs): ToggleFullPartySelectMessage (0x00636E40).
        "Party.ToggleFullPartySelectMessage" | "ToggleFullPartySelectMessage" => {
            paragon_core::game::party::selection::select_all(&mut world.0);
        }
        // The portraits' hold toggle writes the party's HoldPositions (Portraits.as HoldPositionToggle_mc: SetValue
        // Party.HoldPositions true, the second button false; party +0xA4, as H toggles it, 0x0062F1F0).
        // `HideMainInterface` (V, Alt+Z; keymap.rs): the HUD's scenes down, or back (0x00606720 flips +0x1F8).
        "ToggleMainInterfaceMessage" => {
            tree.0.lock().unwrap().toggle_main_interface();
        }
        "Party.HoldPositions" => {
            world.0.party_state.hold = matches!(args.trim(), "true" | "1");
        }
        // The quickbar movie's lock and expansion (Quickbar.as: SetValue after a click on the lock, after a drag of the
        // handle): the party's attributes, which the save keeps (`CCParty::WriteToSave` 0x006343A0).
        "Party.QuickbarLocked" => {
            world.0.party_state.quickbar_locked = matches!(args.trim(), "true" | "1");
        }
        "Party.QuickbarExpandValue" => {
            world.0.party_state.quickbar_expand = args.trim().parse().unwrap_or(0.0);
        }
        // The map movie's zoom and legend (Map.as: SetValue as the map closes): the player's attributes, which the save
        // keeps with the player (16295, 16296).
        "Player.MapZoom" => {
            if let Ok(zoom) = args.trim().parse() {
                world.0.map_zoom = zoom;
            }
        }
        "Player.LegendVisible" => {
            world.0.legend_visible = matches!(args.trim(), "true" | "1");
        }
        // The appearance page's Background slider set (`GUIPaperdoll::SetPortraitBackground` 0x007FF450): the party hero's
        // record takes the value the paper creature's took.
        paragon_core::gui::portrait::BACKGROUND_SET => {
            if let Ok(value) = args.trim().parse() {
                paragon_core::game_modes::chargen::gui_paperdoll::set_portrait_background(&mut world.0, value);
            }
        }
        // `SelectAdjacentCharacter` (0x0060EE60; next 0x0060F3B0, previous 0x0060F3C0): the screens' creature steps from the
        // one selected (`paragon_core::gui::adjacent_character::select_adjacent_character`), and the controlled creature stays who it is
        // (`SetSelectedChar` 0x0060C830). With the record up the module is told at once (`char_record_opened`).
        "SelectNextCharacterMessage"
        | "SelectPreviousCharacterMessage"
        | "SelectNextCharacter"
        | "SelectPreviousCharacter" => {
            let in_camp = tree.0.lock().unwrap().in_camp;
            // The call at 0x0060F3B2 (the next one's handler).
            let next = paragon_core::gui::adjacent_character::select_adjacent_character(
                &world.0,
                in_camp,
                who,
                name.starts_with("SelectNext"),
            ); // 0x0060F3B2
            if let Some(next) = next {
                let record_up = {
                    let mut t = tree.0.lock().unwrap();
                    t.set_selected_char(Some(next));
                    t.up(Screen::CharacterRecord)
                };
                if let Some(event) =
                    paragon_core::gui::adjacent_character::char_record_opened(&world.0, record_up, next)
                {
                    run_event(world, install, cache, talks, event);
                }
                // The skills' and the spells' screen reads the new creature's list as soon as it is told of it.
                abilities_chains(tree, world, install, cache, talks, next);
            }
        }
        // `RepairItemMessage` (CCItem's handler 0x00752CD0): the click (`PlayGUISound` row 0x4D, "Click") and the item's
        // slot 0x54 called with 0. A text reaches it through the text registry (`RegisterText` 0x006130A0), as a movie's
        // `SendMessage` does; no code of the exe sends it (the handler has no callers, DAOLib's dev notes), so no
        // shipped movie is known to (ledger_notes.csv).
        "RepairItem" | "RepairItemMessage" => {
            let Some(&item) = n.first() else { return true };
            let moved = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::repair_item_gui(f, item as u32)
            });
            tree.0.lock().unwrap().gui_sounds.extend(moved.sound_row);
        }
        "SelectedChar.EquipItem" | "SelectedChar.UnequipItem" | "SelectedChar.DropItem" => {
            let Some(&item) = n.first() else { return true };
            let item = item as u32;
            let slot = n.get(1).copied().unwrap_or(255);
            // EquipItemMessage (0x006BE330) and UnequipItemMessage (0x006BC050): the click by the item's type, and
            // the inventory's full overlay for an unequip the backpack refused.
            let moved = crate::scripting::with_functions(world, install, cache, Some(talks), |f| match name {
                "SelectedChar.EquipItem" => paragon_core::game::items::equip_item_gui(f, who, item, slot),
                "SelectedChar.UnequipItem" => paragon_core::game::items::unequip_item_gui(f, who, item),
                _ => paragon_core::game::items::drop_item_gui(f, who, item),
            });
            {
                let mut t = tree.0.lock().unwrap();
                t.gui_sounds.extend(moved.sound_row);
            }
            flash_if_full(tree, moved.flash_full);
            info!("gui: {name} {item} {slot}: {}", moved.done);
        }
        // The quickbar's swap button (EffectBar.as `OnButtonAction`) and the swap key through it (keymap.rs
        // `SwapWeaponSets` → `Quickbar.SwitchWeaponSet` → the button's push): the creature's SwitchWeaponSetMessage, to its
        // handler (0x006AB380). The movie's `GUI.SelectedChar.SwitchWeaponSet` reaches that handler as `SetQuickslot` does (DAOLib dev/GUI.md): `BuildSendMessage`
        // (0x00524E30) cuts the text at its last dot, finds the object `GUI.SelectedChar` in the data tree and sends the message
        // to its receiver (slot +0x4C, the creature the attribute holds).
        "SelectedChar.SwitchWeaponSet" => {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::quickbar::handle_message_switch_weapon_set_message(f, who);
            });
        }
        "SelectedChar.SwitchWeaponSetNow" => {
            if let Some(&set) = n.first() {
                crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                    paragon_core::game::items::switch_weapon_set(f, who, set);
                });
            }
        }
        // `FindAbilityChains <creature> <type> <mode>`: the level-up's list of that type for the creature, made by
        // paragon-core's `ability_chains` (the one rule of what it has and can learn) and served under `CharGenCreature.Stats`.
        "GameModeController.FindAbilityChains" => {
            let (Some(&c), Some(&kind), Some(&mode)) = (n.first(), n.get(1), n.get(2)) else {
                return true;
            };
            make_chains(tree, world, install, cache, talks, c as u32, kind, mode);
        }
        // The inventory's gift (its radial menu's Gift, or a gift dropped on the paperdoll): `GiftItem <follower> <item>`, the
        // follower the one selected in the party bar (gui_approval.rs).
        "GameModeController.GiftItem" => {
            let (Some(&follower), Some(&item)) = (n.first(), n.get(1)) else {
                return true;
            };
            info!("gui: gift {item} to {follower}");
            // The gift screen's GiftItemMessage handler (0x00718210, run by the message, no CALL of it); its DeliverNow CALL is 0x007182A6.
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::gift::gift_item(f, follower as u32, item as u32) // the handler's work, 0x007182A6
            });
        }
        // An alert faded out or clicked (notifications.gfx's `Alert.Hide`).
        "Party.HideAlert" => {
            if let Some(&kind) = n.first() {
                tree.0.lock().unwrap().alerts.hide(kind);
            }
        }
        // A banner played to its end (UberNotificationArea's `ClearHeadAlert`): CCParty's HideUberAlertMessage (0x0062F240).
        "Party.HideUberAlert" => crate::ui::approval::hide_uber(&mut tree.0.lock().unwrap().alerts, &world.0),
        // A quest alert's click (Alert.as `OnButtonAction`): `GoToQuest <resref> <completed>` (GoToQuestMessage, handler
        // 0x00606860): the Journal's NotificationQuest and NotificationQuestIsCompleted set (0x00707DB0), then
        // `SetFullScreenGUIMessage("Journal")`
        // (0x00605DB0, sent at 0x006068A7). The completed flag comes as the movie read `.QuestCompleted`, "0" or "1" here
        // (the engine's message takes a byte from a Boolean, gui-09: Paragon's tree answers the member as a number).
        "GoToQuest" => {
            let mut words = args.split_whitespace();
            let quest = words.next().unwrap_or_default().to_owned();
            let completed = words
                .next()
                .is_some_and(|c| c == "true" || c.parse::<f64>().is_ok_and(|v| v != 0.0));
            info!("gui: go to quest {quest} (completed {completed})");
            tree.0.lock().unwrap().journal_scene.go_to_quest(quest, completed);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // `GoToCodex <entry>` (handler 0x00606910): 0x00707E30 points the journal at it, then the Journal full screen.
        "GoToCodex" => {
            let entry = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.0.lock().unwrap().journal_scene.go_to_codex(entry);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // `GoToJournalPRCTab [<content>]` (handler 0x006069C0): 0x00707EA0 opens on the content tab, then the Journal.
        "GoToJournalPRCTab" => {
            let content = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.0.lock().unwrap().journal_scene.go_to_journal_prc_tab(content);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // The tutorial box's Next or Close (popuplayer's `Tutorials.ConsumeTutorial`, 0 the head, else all).
        "Tutorials.ConsumeTutorial" => crate::ui::tutorials::consume(world, n.first().copied().unwrap_or(0)),
        "GUIItemExamine.ShowItemExamine" => paragon_core::gui::panels::examine::show(&mut tree.0.lock().unwrap(), args),
        // `SetItemListFilterMessage` (GUIInventory's handler 0x00731B10): the backpack view's filter by the tab's key
        // (`FilteredGroupedItemView::SetFilterByKey`), and the screen keeps the tab (+0x1F4).
        "GUIInventory.SetItemListFilter" => tree.0.lock().unwrap().category = n.first().copied().unwrap_or(0),
        // `SetBackpackSortMessage` (GUIInventory's handler 0x00731D60): `CCParty::SetBackpackSort` (0x00630380) sets the
        // backpack location's sort, the party's (saved as 16299), then the views are refreshed.
        "GUIInventory.SetBackpackSort" => {
            let sort = n.first().copied().unwrap_or(0);
            world.0.party_state.backpack_sort = sort;
            tree.0.lock().unwrap().sort = sort;
        }
        "GUIInventory.ClearNewlyAcquiredFlag" => {
            if let Some(&id) = n.first() {
                paragon_core::game::items::clear_newly_acquired(&mut world.0, id as u32);
            }
        }
        _ => return false,
    }
    true
}

/// The level-up's list of a type for a creature, made by paragon-core's `ability_chains` (the one rule of what it has and can
/// learn) and served under `CharGenCreature.Stats`. The handlers' `GetCreatureById` (0x005D58C0) is called at 0x007180A0
/// (`GameModeGUI::HandleMessage_FindAbilityChainsMessage` 0x00718090) and at 0x0071945F (`GameModeCharGen`'s 0x00719450).
pub(super) fn make_chains(
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
    mode: i32,
) {
    // 0x007180A9 / 0x00719466: an id that is no creature makes no list and leaves the served ones.
    let Some(entries) = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
        paragon_core::gui::chains::handle_message_find_ability_chains_message(f, creature, kind, mode)
    }) else {
        return;
    };
    let views = entries
        .into_iter()
        .map(|entry| {
            let cell = |column: &str| {
                install
                    .worksheet_cell(1, entry.id, column)
                    .ok()
                    .and_then(|c| c.number())
                    .map(|n| n as f32)
            };
            let mut columns = std::collections::HashMap::new();
            for (name, column) in [
                ("AbilityType", "AbilityType"),
                ("Conditions", "Conditions"),
                ("ConditionMode", "Condition_Mode"),
                ("Cooldown", "Cooldown"),
                ("Cost", "Cost"),
                ("CostUpkeep", "CostUpkeep"),
                ("PrereqLevel", "PrereqLevel"),
                ("PrereqAttributeID", "PrereqAttribute"),
                ("PrereqAttributeValue", "PrereqAttValue"),
                ("Speed", "Speed"),
                ("NameStrRef", "NameStrRef"),
                ("DescStrRef", "DescStrRef"),
                ("TooltipStrRef", "ToolTipStrRef"),
            ] {
                if let Some(v) = cell(column) {
                    columns.insert(name, v);
                }
            }
            let name = install
                .worksheet_cell(1, entry.id, "Label")
                .ok()
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default();
            paragon_core::gui::tree::ChainView { entry, name, columns }
        })
        .collect::<Vec<_>>();
    debug!(
        "level-up: {} abilities of type {kind} listed for {creature} (mode {mode})",
        views.len()
    );
    let mut t = tree.0.lock().unwrap();
    t.chains.insert(kind, views);
    t.chains_made = t.chains_made.wrapping_add(1);
}

/// The skills' or the spells' list for a creature, made now where that screen is up (gui_abilities.rs).
fn abilities_chains(
    tree: &SharedTree,
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
) {
    let kind = {
        let t = tree.0.lock().unwrap();
        match t.screen {
            Screen::Skills => 3,
            Screen::SpellsTalents => match t.members.iter().find(|m| m.id == creature) {
                Some(m) if m.class_has_mana => 2,
                Some(_) => 1,
                None => return,
            },
            _ => return,
        }
    };
    make_chains(
        tree,
        world,
        install,
        cache,
        talks,
        creature,
        kind,
        paragon_core::gui::panels::abilities::SPELLBOOK,
    );
}

/// While the level-up screen is up its three lists are kept for the creature (the engine answers `FindAbilityChains` as the
/// message is sent, before the movie's next statement reads the list, which a message taken a frame later cannot do): made again
/// when the creature's abilities, level or attributes change. The skills' and the spells' screen likewise, for the creature
/// selected, in the book's mode (gui_abilities.rs).
pub(super) fn levelup_chains(
    tree: Res<SharedTree>,
    mut world: ResMut<ScriptWorld>,
    install: Res<Install>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
    mut last: Local<Option<(u32, u64)>>,
) {
    let (creature, mode, kinds) = {
        let tree = tree.0.lock().unwrap();
        if tree.screen == Screen::LevelUp {
            (tree.levelup, 2, vec![1, 2, 3])
        } else if let Some((id, kind)) = paragon_core::gui::panels::abilities::kind_of_selected(&tree) {
            (id, paragon_core::gui::panels::abilities::SPELLBOOK, vec![kind])
        } else {
            *last = None;
            return;
        }
    };
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    if let Some(o) = world.0.get(creature) {
        let mut abilities: Vec<i32> = o.abilities.iter().copied().collect();
        abilities.sort_unstable();
        abilities.hash(&mut h);
        for p in 1..=6 {
            paragon_core::world::properties::property(&world.0, creature, p, 1)
                .to_bits()
                .hash(&mut h);
        }
        paragon_core::world::properties::property(&world.0, creature, 15, 1)
            .to_bits()
            .hash(&mut h);
    }
    mode.hash(&mut h);
    kinds.hash(&mut h);
    let now = (creature, h.finish());
    if *last == Some(now) {
        return;
    }
    *last = Some(now);
    for kind in kinds {
        make_chains(&tree, &mut world, &install.0, &mut cache, &talks, creature, kind, mode);
    }
}

/// One of the level-up screen's events on the module, its errors logged.
fn run_chargen(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
    ints: Vec<i32>,
) {
    match crate::scripting::chargen::chargen_event_on(
        world,
        install,
        cache,
        Some(talks),
        creature,
        kind,
        ints.clone(),
        Vec::new(),
    ) {
        Ok(_) => info!("level-up: event {kind} {ints:?} for {creature}"),
        Err(e) => warn!("level-up: event {kind}: {e}"),
    }
}

/// `GUICharacterRecord::OnShow` (0x0073C1D0), the record's scene hook: the module told at once of the record's creature, the
/// screens' selected one (+0x15C: the tree's, else the controlled creature), by `paragon_core::gui::adjacent_character::gui_character_record_on_show`.
/// The paperdoll it makes anew is the paperdoll system's (ui/paperdoll.rs).
pub(crate) fn character_record_show(cx: &mut Cx) {
    let selected = cx.tree.0.lock().unwrap().selected_char;
    let event = paragon_core::gui::adjacent_character::gui_character_record_on_show(&cx.world.0, selected);
    run_event(cx.world, cx.install, cx.cache, cx.talks, event);
}

/// A screen's event a core rule made, run at once on its module, its errors logged.
fn run_event(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
    event: paragon_core::scripting::events::EventData,
) {
    let (kind, ints, module) = (event.kind, event.ints.clone(), event.creator);
    match crate::scripting::event_now(world, install, cache, Some(talks), module, event) {
        Ok(_) => info!("level-up: event {kind} {ints:?}"),
        Err(e) => warn!("level-up: event {kind}: {e}"),
    }
}

/// The keys' messages of the screens and of the explore and combat modes (input.rs; `Input::RegisterActions`
/// 0x006E30D0), each let through only by the groups on (`RegisterInputMessages` 0x006DC900): a `Toggle<Screen>`
/// action's `ToggleFullScreenGUIMessage <Screen>`, `ToggleMainMenu`'s `ToggleFullScreenGUIMessage MainMenu` (Escape,
/// barred while an ability is aimed), Escape's fixed `PopGUIScreenMessage` (the screen and death modes'),
/// `QuickLoad`'s `LoadGameMessage -1 2`, `SwapWeaponSets`' `InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet`
/// and `HideMainInterface`'s `ToggleMainInterfaceMessage`.
///
/// INFERRED (#169), until the interface pushes its own contexts (`PushContext` 0x005205A0): a popup, a pushed screen, the
/// Escape menu and the world map's travel keep the screens' keys from opening another, as the movies' contexts would.
/// (A movie's `PushContext` fscommand, 0x005205A0, pushes its context on the input stack, 0x00890CA0: which messages
/// a pushed context lets through is the movie's own `EnableGameMessage` and `BlockGameMessage` calls.)
pub(super) fn screen_keys(
    mut keys: MessageReader<crate::input::KeyMessage>,
    tree: Res<SharedTree>,
    messages: Res<Messages>,
    world: Res<ScriptWorld>,
    mut quicksave: ResMut<QuickSaveKey>,
) {
    use crate::input::KeyMessage;
    let mut tree = tree.0.lock().unwrap();
    // A screen asked for during a conversation or a cutscene is shown when the mode that held its request is over.
    if tree.front_end == 2
        && !tree.game_mode.is_dialog_or_cutscene()
        && let Some(screen) = tree.pending_screen.take()
    {
        messages
            .0
            .lock()
            .unwrap()
            .push(format!("GUI.SetFullScreenGUI {screen}"));
    }
    // The creation screen's key for going back a page (`CharGenGoBackMessage`, GameModeCharGen's group): the mode's handler
    // (0x007192A0) invokes `CharGen.GoBack` on the creation movie.
    if tree.front_end == 1 {
        let mut out = messages.0.lock().unwrap();
        for m in keys.read() {
            if let KeyMessage::Other(text) = m
                && text.split(' ').next() == Some("CharGenGoBackMessage")
            {
                out.push("GameModeCharGen.CharGenGoBack".into());
            }
        }
        return;
    }
    if tree.front_end != 2 {
        return;
    }
    let mut out = messages.0.lock().unwrap();
    let playing = world.0.interface.game_mode.is_explore_or_combat()
        && !tree.popup
        && !tree.any_screen()
        && tree.container.is_none();
    let mut escape = false;
    let mut menu = false;
    for m in keys.read() {
        match *m {
            KeyMessage::PopGUIScreen => escape = true,
            KeyMessage::ToggleScreen("MainMenu") => menu = true,
            // No navbar button for the world map: the navbar's are CharacterRecord to MainMenu, Map the area's.
            KeyMessage::ToggleScreen(scene) => {
                if !tree.popup && tree.screen != Screen::MainMenu && tree.pushed.is_empty() {
                    out.push(format!("GUI.ToggleFullScreenGUI {scene}"));
                }
            }
            KeyMessage::CycleScreen(right) => out.push(
                if right {
                    "CycleFullScreenGUIRightMessage"
                } else {
                    "CycleFullScreenGUILeftMessage"
                }
                .into(),
            ),
            KeyMessage::ToggleMainInterface => out.push("ToggleMainInterfaceMessage".into()),
            KeyMessage::QuickLoad if playing => out.push("LoadGameMessage -1 2".into()),
            KeyMessage::QuickSave if playing => quicksave.0 = true,
            KeyMessage::SwitchWeaponSet if playing => {
                out.push("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet".into())
            }
            // The one GUI message a binding may make (0x00611A20); the groups have let its text through.
            KeyMessage::Other(text) if text.starts_with("InvokeCallbackMessage ") => out.push(text.into()),
            KeyMessage::Other(text) if !paragon_core::gui::panels::messages::bindable(text) => {
                debug!("gui: a binding may not make {text}");
            }
            _ => {}
        }
    }
    // Dead, the one binding is PopGUIScreenMessage: Escape closes the load screen pushed over the death screen.
    if tree.game_mode == GameMode::Dead {
        if escape && let Some(top) = tree.pushed.last() {
            out.push(format!("GameModeController.HideGUIScreen {}", top.class()));
        }
        return;
    }
    // (Nor while the world map animates a travel: its movie has pushed the DisableAll context.)
    if (escape || menu)
        && !tree.closing
        && !tree.popup
        && tree.screen != Screen::PartyPicker
        && tree.map_leg == paragon_core::gui::panels::map::Leg::None
    {
        if let Some(top) = tree.pushed.last() {
            out.push(format!("GameModeController.HideGUIScreen {}", top.class()));
        } else if tree.screen == Screen::MainMenu {
            out.push("GameModeController.HideGUIScreen MainMenu".into());
        } else if tree.screen != Screen::None || tree.container.is_some() {
            out.push("GUI.HideFullScreenGUI".into());
        } else if menu {
            // The explore context's own binding: the Escape menu.
            out.push("GUI.ToggleFullScreenGUI MainMenu".into());
        }
    }
}

/// Whether a specialisation is open to the creature (0x006ACBC0's second branch, DAOLib dev/GUI.md): a row of the classes
/// table (3, `cla_`) whose BaseClass is the creature's class (property 27, 0x0071B010), whose StartingAbility1 the
/// creature lacks (0x0071BEC0) and whose Achievement is unlocked (0x0047A610, the OnlineFeatures list's +0x10C, filled
/// from the profile and by `UnlockAchievement`; Paragon's is the script world's `achievement_names`). A base class's
/// Achievement is empty, so it never counts. The set is seeded from the
/// player's profile at the world's start (scripting.rs `seed_achievements`).
pub(super) fn specialisation_open(
    w: &paragon_core::world::World,
    data: &crate::scripting::install_data::InstallData,
    id: u32,
) -> bool {
    use paragon_core::world::game::Data;
    const TABLE_CLASSES: i32 = 3;
    let Some(o) = w.get(id) else { return false };
    let class = paragon_core::world::properties::property(w, id, 27, 1) as i32;
    let rows = data.m2da_rows(TABLE_CLASSES, "").unwrap_or(0);
    (0..rows)
        .filter_map(|i| data.m2da_row_id(TABLE_CLASSES, i, ""))
        .any(|row| {
            data.m2da_int(TABLE_CLASSES, "BaseClass", row, "") == Some(class)
                && data
                    .m2da_string(TABLE_CLASSES, "Achievement", row, "")
                    .is_some_and(|a| !a.is_empty() && w.interface.has_achievement_by_name(Some(data), &a)) // 0x0047A610
                && data
                    .m2da_int(TABLE_CLASSES, "StartingAbility1", row, "")
                    .is_some_and(|a| !o.abilities.contains(&a))
        })
}
