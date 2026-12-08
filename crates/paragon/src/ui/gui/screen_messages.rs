//! The book screens' messages and keys: the inventory, the character record, the level-up and its chains, a
//! portrait's talk.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::dispatch::Cx;
use crate::ui::gui::item_views::flash_if_full;
use crate::ui::gui::scene_host::QuickSaveKey;
use crate::ui::gui::{Messages, SharedTree};
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::AssignAbility;
use paragon_core::gui::GameMode;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::full_screen::Toggled;
use paragon_core::gui::system::levelup_target;
use paragon_core::gui::tree::Invoke;
use paragon_data::tables::Tables;

/// The party member a right click on a portrait is for: the portrait's rollover made it the cursor's target
/// (`GameModeExplore.GUITargetedPlayer`), and the engine's primary action on another member of the party is to talk to
/// it (0x0070CAD0's kind 3, lib-agent-2's reading of 0x00712830; DAOLib dev/GUI.md).
#[derive(Resource, Default)]
pub(super) struct TalkAsked(pub(super) Option<u32>);

/// The conversation a portrait's right click asks for, read from the rules; [`talk_to`] takes the ask and starts it, in
/// the same system (piped: the read and the writes run as one, in this frame).
pub(super) fn portrait_talk(
    world: rules::Rules,
    objects: Res<paragon_core::world::state::object_table::Objects>,
    orders: Query<&paragon_core::game::commands::queue::Orders>,
    asked: Res<TalkAsked>,
    dialogue: Res<crate::conversation::dialogue::open_conversation::Dialogue>,
) -> Option<crate::conversation::dialogue::StartConversation> {
    let member = asked.0?;
    let controlled = paragon_core::game::party::selection::controlled(world.party_state());
    // Another member than the one controlled, the controlled creature having no order (the engine's rule), and no
    // conversation playing.
    if dialogue.is_playing()
        || member == controlled
        || !objects
            .entity(controlled)
            .and_then(|e| orders.get(e).ok())
            .is_some_and(|o| o.current.is_none() && o.commands.is_empty())
        || !world.party_state().membership.active().contains(&member)
    {
        return None;
    }
    let object = world.get(member)?;
    if !object.dialog.is_set() {
        return None;
    }
    let dialog = &object.dialog.conversation;
    let tag = object.tag.clone();
    info!("portrait right click: talk to {tag}");
    Some(crate::conversation::dialogue::StartConversation {
        owner: member,
        other: paragon_core::scripting::value::OBJECT_INVALID,
        tag,
        file: dialog.to_owned(),
        forced: false,
    })
}

/// [`portrait_talk`]'s writes: the ask taken, whether or not it starts a conversation, and the conversation started.
pub(super) fn talk_to(
    In(start): In<Option<crate::conversation::dialogue::StartConversation>>,
    mut asked: ResMut<TalkAsked>,
    mut starts: MessageWriter<crate::conversation::dialogue::StartConversation>,
) {
    if asked.0.take().is_none() {
        return;
    }
    if let Some(start) = start {
        starts.write(start);
    }
}

/// The book screens' messages (the inventory, the character record, the level-up): which is up, and what the
/// inventory's equip, unequip, drop, tabs, sort and character arrows do. True where it was one.
pub(super) fn screen_message(
    message: &str,
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &mut crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    let (name, args) = message.split_once(' ').unwrap_or((message, ""));
    let name = name.strip_prefix("GUI.").unwrap_or(name);
    // These handlers use at most three numbers; keep the parser's skipping of non-numeric words.
    let mut numbers = args.split_whitespace().filter_map(|a| a.parse::<i32>().ok());
    let parsed = [numbers.next(), numbers.next(), numbers.next()];
    let count = parsed.iter().take_while(|n| n.is_some()).count();
    let values = parsed.map(|n| n.unwrap_or(0));
    let n = &values[..count];
    // The creature a `GUI.SelectedChar` message goes to.
    let controlled = paragon_core::game::party::selection::controlled(world.party_state());
    let who = tree.lock().selected_char.unwrap_or(controlled);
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
            let shown = {
                let mut t = tree.lock();
                if t.front_end != 2 {
                    return true;
                }
                let status = world.world_map().gui_status();
                let mode = world.game_mode_controller().mode();
                match name {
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
                }
            };
            if let Some(screen) = shown {
                full_screen_shown(tree, world, install, cache, talks, screen);
            }
        }
        // A screen over the one up (the Escape menu's Save Game and Load Game): `PushGUIScreenMessage` (0x00610D20).
        "GameModeController.PushGUIScreen" | "PushGUIScreenMessage" => {
            let mut tree = tree.lock();
            if !tree.handle_message_push_gui_screen_message(args) {
                // A screen Paragon has not (the start menu's downloadable content and player profile): the menu, which
                // hid its buttons for it, has them back, as if it had been closed at once.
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
            if name == "InvokeCallback" {
                tree.handle_message_dialog_box_closed_message(world);
            }
        }
        // The Escape menu's Quit (MainMenu.as:170): back to the start menu, the game let go (gui_saves::run_jobs).
        "GameModeController.ExitToStartMenuMessage" | "GameModeController.ShutDownToStartMenuMessage" => {
            tree.lock().to_start_menu = true;
        }
        // Spending the points (`GoToLevelUp <creature> <flag>`: the record's button 0, a level-up alert's 1). The
        // handler (0x0060C700) opens nothing: it runs PLAYERLEVELUP (0x18) at once on the module with object 0 the
        // creature, whose sys_chargen asks StartCharGen(creature, 1) out of combat in explore or the GUI (DAOLib
        // dev/CHARGEN.md; `front_end` answers). The creature is the controlled one where the flag is set and it may
        // level up by its +0xB84, else the message's where CCCreature::CanLevelUp (0x006ACBC0) says so, else nobody.
        "GoToLevelUp" => {
            let asked = n.first().and_then(|c| u32::try_from(*c).ok());
            let flagged = n.get(1).is_some_and(|f| *f != 0);
            let can = |c: u32| tree.lock().creature(c).is_some_and(|m| m.can_level_up);
            let target = levelup_target(
                controlled,
                world.interface().can_level_up.contains(&controlled),
                flagged,
                asked,
                can,
            );
            if let Some(creature) = target {
                run_chargen(world, install, cache, talks, creature, 24, vec![]);
            }
        }
        // `GoToItem <item>` (handler 0x00606A70): the Inventory full screen: the handler (decompiled) builds
        // `SetFullScreenGUIMessage "Inventory"` and sends it, and reads nothing of the message, the item included.
        "GoToItem" => return screen_message("SetFullScreenGUI Inventory", tree, world, install, cache, talks),
        // `GoToGuiWithFollowerMessage <screen> <follower>` (handler 0x0060B430): a follower of the party's pool only
        // (`CCParty::IsInPartyPool`), then its screen full screen; the next GUI mode opens on it (0x00606C60,
        // `screen_pause`).
        "GoToGuiWithFollower" | "GoToGuiWithFollowerMessage" => {
            let pool = world.party_state().membership.pool();
            let Some((screen, follower)) = paragon_core::gui::system::go_to_gui_with_follower(args, pool) else {
                return true;
            };
            tree.lock().gui_follower = Some(follower);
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
        "DialogBoxClosed" | "DialogBoxClosedMessage" => tree.lock().handle_message_dialog_box_closed_message(world),
        // The level-up screen's events, as the engine raises them from its messages (DAOLib dev/CHARGEN.md): each is
        // run at once on the module with the creature as object 0, and sys_chargen applies it.
        // `GUILevelUp::HandleMessage_CharGenStartMessage` 0x00733D10 raises event 0x2C with the message's creature (+4)
        // as object 0 and its int (+8) as int 0, and `HandleMessage_CharGenSelectLevelupClassMessage` 0x00733DD0 event
        // 0x34 the same way, both through `AIMaster::DeliverNow`. `CharGenEnd <creature> <mode> <exit point>`
        // (`GUICharGenBase::HandleMessage_CharGenEndMessage` 0x007FCA90): a level-up's end, CHARGEN_END with the
        // message's mode and exit point, and `CharGenCreature` cleared; the creation screen is not up, so no paperdoll.
        "GUILevelUp.CharGenEnd" => {
            // The message's three words as they are (+4, +8, +0xC).
            let mut words = args.split_whitespace();
            let words = std::array::from_fn::<_, 3, _>(|_| words.next().unwrap_or_default());
            let end = paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEnd::parse(&words);
            let paperdoll = tree.lock().front_end == 1;
            // The token cleared at its turn, last (0x007FCD5B). The level-up movie ends in its own mode, never
            // creation's 0, so no loading mode is asked for from here.
            let host = |step: &paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep| {
                if *step == paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::ClearCharGenCreature {
                    tree.lock().chargen_creature = None;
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
            let module = world.module();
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
                    let mut tokens = args.split_whitespace();
                    let tokens = std::array::from_fn::<_, 3, _>(|_| tokens.next().unwrap_or_default());
                    let Some(e) = AssignAbility::parse(&tokens).handle_message(world) else {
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
        "GUICharGen.CharGenAssignAttribute" | "GUICharGen.CharGenAssignAbility" if tree.lock().up(Screen::LevelUp) => {
            let (Some(&creature), Some(&a), Some(&b)) = (n.first(), n.get(1), n.get(2)) else {
                return true;
            };
            let kind = if name == "GUICharGen.CharGenAssignAttribute" {
                paragon_core::gui::levelup::CHARGEN_ASSIGN_ATTRIBUTES
            } else {
                paragon_core::gui::levelup::CHARGEN_ASSIGN_ABILITIES
            };
            let module = world.module();
            let mut event = paragon_core::scripting::events::EventData::new(kind);
            event.creator = module;
            event.target = module;
            event.data.set_objects(vec![creature as u32]);
            event.data.set_ints(vec![a, b]);
            run_event(world, install, cache, talks, event);
        }
        // The portraits' select-all toggle (Portraits.as SelectAllToggle_mc: both buttons send it), as `=` does
        // (follow.rs): ToggleFullPartySelectMessage (0x00636E40).
        "Party.ToggleFullPartySelectMessage" | "ToggleFullPartySelectMessage" => {
            paragon_core::game::party::selection::select_all(world);
        }
        // The portraits' hold toggle writes the party's HoldPositions (Portraits.as HoldPositionToggle_mc: SetValue
        // Party.HoldPositions true, the second button false; party +0xA4, as H toggles it, 0x0062F1F0).
        // `HideMainInterface` (V, Alt+Z; keymap.rs): the HUD's scenes down, or back (0x00606720 flips +0x1F8).
        "ToggleMainInterfaceMessage" => {
            tree.lock().toggle_main_interface();
        }
        "Party.HoldPositions" => {
            world.party_state_mut().hold = matches!(args.trim(), "true" | "1");
        }
        // The quickbar movie's lock and expansion (Quickbar.as: SetValue after a click on the lock, after a drag of the
        // handle): the party's attributes, which the save keeps (`CCParty::WriteToSave` 0x006343A0).
        "Party.QuickbarLocked" => {
            world.party_state_mut().quickbar_locked = matches!(args.trim(), "true" | "1");
        }
        "Party.QuickbarExpandValue" => {
            world.party_state_mut().quickbar_expand = args.trim().parse().unwrap_or(0.0);
        }
        // The map movie's zoom and legend (Map.as: SetValue as the map closes): the player's attributes, which the save
        // keeps with the player (16295, 16296).
        "Player.MapZoom" => {
            if let Ok(zoom) = args.trim().parse() {
                world.interface_mut().map_zoom = zoom;
            }
        }
        "Player.LegendVisible" => {
            world.interface_mut().legend_visible = matches!(args.trim(), "true" | "1");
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
            let in_camp = tree.lock().in_camp;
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
        // `RepairItemMessage` (CCItem's handler 0x00752CD0): the click (`PlayGUISound` row 0x4D, "Click") and the
        // item's slot 0x54 called with 0. A text reaches it through the text registry (`RegisterText` 0x006130A0), as a
        // movie's `SendMessage` does; no code of the exe sends it (the handler has no callers, DAOLib's dev notes), so
        // no shipped movie is known to (ledger_notes.csv).
        "RepairItem" | "RepairItemMessage" => {
            let Some(&item) = n.first() else { return true };
            let moved = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::repair_item_gui(f.game.world, item as u32)
            });
            tree.lock().gui_sounds.extend(moved.sound_row);
        }
        "SelectedChar.EquipItem" | "SelectedChar.UnequipItem" | "SelectedChar.DropItem" => {
            let Some(&item) = n.first() else { return true };
            let item = item as u32;
            let slot = n.get(1).copied().unwrap_or(255);
            // EquipItemMessage (0x006BE330) and UnequipItemMessage (0x006BC050): the click by the item's type, and
            // the inventory's full overlay for an unequip the backpack refused.
            let moved = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| match name {
                "SelectedChar.EquipItem" => paragon_core::game::items::equip_item_gui(&mut f.game, who, item, slot),
                "SelectedChar.UnequipItem" => paragon_core::game::items::unequip_item_gui(&mut f.game, who, item),
                _ => paragon_core::game::items::drop_item_gui(&mut f.game, who, item),
            });
            {
                let mut t = tree.lock();
                t.gui_sounds.extend(moved.sound_row);
            }
            flash_if_full(tree, moved.flash_full);
            info!("gui: {name} {item} {slot}: {}", moved.done);
        }
        // The quickbar's swap button (EffectBar.as `OnButtonAction`) and the swap key through it (keymap.rs
        // `SwapWeaponSets` → `Quickbar.SwitchWeaponSet` → the button's push): the creature's SwitchWeaponSetMessage, to
        // its handler (0x006AB380). The movie's `GUI.SelectedChar.SwitchWeaponSet` reaches that handler as
        // `SetQuickslot` does (DAOLib dev/GUI.md): `BuildSendMessage` (0x00524E30) cuts the text at its last dot, finds
        // the object `GUI.SelectedChar` in the data tree and sends the message to its receiver (slot +0x4C, the
        // creature the attribute holds).
        "SelectedChar.SwitchWeaponSet" => {
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::quickbar::handle_message_switch_weapon_set_message(f, who);
            });
        }
        "SelectedChar.SwitchWeaponSetNow" => {
            if let Some(&set) = n.first() {
                crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                    paragon_core::game::items::switch_weapon_set(&mut f.game, who, set);
                });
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
        // The inventory's gift (its radial menu's Gift, or a gift dropped on the paperdoll): `GiftItem <follower>
        // <item>`, the follower the one selected in the party bar (gui_approval.rs).
        "GameModeController.GiftItem" => {
            let (Some(&follower), Some(&item)) = (n.first(), n.get(1)) else {
                return true;
            };
            info!("gui: gift {item} to {follower}");
            // The gift screen's GiftItemMessage handler (0x00718210, run by the message, no CALL of it); its DeliverNow
            // CALL is 0x007182A6.
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::gift::gift_item(f, follower as u32, item as u32); // the handler's work, 0x007182A6
            });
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
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // `GoToCodex <entry>` (handler 0x00606910): 0x00707E30 points the journal at it, then the Journal full screen.
        "GoToCodex" => {
            let entry = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.lock().journal_scene.go_to_codex(entry);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // `GoToJournalPRCTab [<content>]` (handler 0x006069C0): 0x00707EA0 opens on the content tab, then the Journal.
        "GoToJournalPRCTab" => {
            let content = args.split_whitespace().next().unwrap_or_default().to_owned();
            tree.lock().journal_scene.go_to_journal_prc_tab(content);
            return screen_message("SetFullScreenGUI Journal", tree, world, install, cache, talks);
        }
        // The tutorial box's Next or Close (popuplayer's `Tutorials.ConsumeTutorial`, 0 the head, else all).
        "Tutorials.ConsumeTutorial" => crate::ui::tutorials::consume(world, n.first().copied().unwrap_or(0)),
        "GUIItemExamine.ShowItemExamine" => paragon_core::gui::panels::examine::show(&mut tree.lock(), args),
        // `SetItemListFilterMessage` (GUIInventory's handler 0x00731B10): the backpack view's filter by the tab's key
        // (`FilteredGroupedItemView::SetFilterByKey`), and the screen keeps the tab (+0x1F4).
        "GUIInventory.SetItemListFilter" => tree.lock().category = n.first().copied().unwrap_or(0),
        // `SetBackpackSortMessage` (GUIInventory's handler 0x00731D60): `CCParty::SetBackpackSort` (0x00630380) sets
        // the backpack location's sort, the party's (saved as 16299), then the views are refreshed.
        "GUIInventory.SetBackpackSort" => {
            let sort = n.first().copied().unwrap_or(0);
            world.party_state_mut().backpack_sort = sort;
            tree.lock().sort = sort;
        }
        "GUIInventory.ClearNewlyAcquiredFlag" => {
            if let Some(&id) = n.first() {
                paragon_core::game::items::clear_newly_acquired(world, id as u32);
            }
        }
        _ => return false,
    }
    true
}

/// The panels' messages the scripts sent since the last frame (core's panels/openers.rs: OpenStore, ShowChantersGUI,
/// ShowCraftingGUI, OpenItemUpgradeGUI, OpenFadeMap), each handed to the GUI system once, in order, as each command's
/// `Messages::Send` does in its call; a scene shown runs what a message's show runs. Kept until the game is up.
///
/// Showing a scene can run scripts synchronously, so defer only when there are requests to open.
pub(super) fn script_screen_asks(
    tree: Option<Res<SharedTree>>,
    interface: Option<Res<paragon_core::gui::Interface>>,
    mut commands: Commands,
) {
    if interface.is_some_and(|interface| !interface.screen_asks.is_empty())
        && tree.is_some_and(|tree| tree.lock().front_end == 2)
    {
        commands.run_system_cached(deliver_screen_asks);
    }
}

fn deliver_screen_asks(world: &mut World, mut asks: Local<Vec<paragon_core::gui::panels::openers::ScreenAsk>>) {
    let Some(tree) = world.get_resource::<SharedTree>() else {
        return;
    };
    if !super::scripts_ready(world) || tree.lock().front_end != 2 {
        return;
    }
    // Drained every frame, nearly always empty.
    if world.resource::<paragon_core::gui::Interface>().screen_asks.is_empty() {
        return;
    }
    let tree = tree.clone();
    std::mem::swap(
        &mut *asks,
        &mut world.resource_mut::<paragon_core::gui::Interface>().screen_asks,
    );
    for ask in asks.drain(..) {
        let shown = tree
            .lock()
            .handle_screen_ask(paragon_core::world::World::from_ecs_mut(world), ask);
        info!("gui: {ask:?}: {shown:?}");
        // The container's own inventory is its view: shown, it keeps the container the others let go.
        if let Some(screen) = shown.filter(|_| ask != paragon_core::gui::panels::openers::ScreenAsk::Container) {
            rules::with_scripts(world, |world, install, cache, talks| {
                if let Some(talks) = talks {
                    full_screen_shown(&tree, world, install, cache, talks, screen);
                }
            });
        }
    }
}

/// A full-screen scene a message has shown: what its show does that needs the install and the scripts. Any loot panel
/// is let go; the skills' and the spells' list is made before the movie's first read of it; the journal's show fills
/// its groups (0x00708280) before the movie reads them.
fn full_screen_shown(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    screen: Screen,
) {
    world.interface_mut().open_container = None;
    let selected = {
        let t = tree.lock();
        t.members.get(t.selected).map(|m| m.id)
    };
    if let Some(creature) = selected {
        abilities_chains(tree, world, install, cache, talks, creature);
    }
    if screen == Screen::Journal {
        crate::ui::journal::on_show(tree, &world.plots().journal, talks);
    }
}

/// The level-up's list of a type for a creature, made by paragon-core's `ability_chains` (the one rule of what it has
/// and can learn) and served under `CharGenCreature.Stats`. The handlers' `GetCreatureById` (0x005D58C0) is called at
/// 0x007180A0 (`GameModeGUI::HandleMessage_FindAbilityChainsMessage` 0x00718090) and at 0x0071945F (`GameModeCharGen`'s
/// 0x00719450).
pub(super) fn make_chains(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
    mode: i32,
) {
    // 0x007180A9 / 0x00719466: an id that is no creature makes no list and leaves the served ones.
    let Some(entries) = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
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
    tree.lock().chains_found(kind, views);
}

/// The skills' or the spells' list for a creature, made now where that screen is up (gui_abilities.rs).
fn abilities_chains(
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
) {
    let kind = {
        let t = tree.lock();
        match t.full_screens.base() {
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

/// While the level-up screen is up its three lists are kept for the creature (the engine answers `FindAbilityChains` as
/// the message is sent, before the movie's next statement reads the list, which a message taken a frame later cannot
/// do): made again when the creature's abilities, level or attributes change. The skills' and the spells' screen
/// likewise, for the creature selected, in the book's mode (gui_abilities.rs).
pub(super) fn levelup_chains(tree: Option<Res<SharedTree>>, mut was_open: Local<bool>, mut commands: Commands) {
    let Some(tree) = tree else { return };
    let tree = tree.lock();
    let selected = if tree.up(Screen::LevelUp) {
        Some((tree.levelup, None))
    } else {
        paragon_core::gui::panels::abilities::kind_of_selected(&tree).map(|(creature, kind)| (creature, Some(kind)))
    };
    let reopened = selected.is_some() && !*was_open;
    *was_open = selected.is_some();
    if let Some((creature, kind)) = selected {
        commands.run_system_cached_with(update_chains, (creature, kind, reopened));
    }
}

fn update_chains(
    In((creature, kind, reopened)): In<(u32, Option<i32>, bool)>,
    world: &mut World,
    mut last: Local<Option<(u32, u64)>>,
    mut abilities: Local<Vec<i32>>,
) {
    use std::hash::{Hash, Hasher};

    if reopened {
        *last = None;
    }
    if !super::scripts_ready(world) {
        return;
    }
    let (mode, kinds) = if kind.is_some() {
        (paragon_core::gui::panels::abilities::SPELLBOOK, kind.as_slice())
    } else {
        (2, &[1, 2, 3][..])
    };
    let mut h = std::collections::hash_map::DefaultHasher::new();
    let w = rules::rules(world);
    if let Some(o) = w.abilities(creature) {
        abilities.clear();
        abilities.extend(o.iter().copied());
        abilities.sort_unstable();
        abilities.hash(&mut h);
        for p in 1..=6 {
            w.property(creature, p, paragon_core::world::properties::PropertyValue::Total)
                .to_bits()
                .hash(&mut h);
        }
        w.property(creature, 15, paragon_core::world::properties::PropertyValue::Total)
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
    let Some(tree) = world.get_resource::<SharedTree>().cloned() else {
        return;
    };
    rules::with_scripts(world, |world, install, cache, talks| {
        let Some(talks) = talks else { return };
        for &kind in kinds {
            make_chains(&tree, world, install, cache, talks, creature, kind, mode);
        }
    });
}

/// One of the level-up screen's events on the module, its errors logged.
fn run_chargen(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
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

/// `GUICharacterRecord::OnShow` (0x0073C1D0), the record's scene hook: the module told at once of the record's
/// creature, the screens' selected one (+0x15C: the tree's, else the controlled creature), by
/// `paragon_core::gui::adjacent_character::gui_character_record_on_show`. The paperdoll it makes anew is the paperdoll
/// system's (ui/paperdoll.rs).
pub(crate) fn character_record_show(cx: &mut Cx) {
    let selected = cx.tree.lock().selected_char;
    let event = paragon_core::gui::adjacent_character::gui_character_record_on_show(cx.world, selected);
    run_event(cx.world, cx.install, cx.cache, cx.talks, event);
}

/// A screen's event a core rule made, run at once on its module, its errors logged.
fn run_event(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    event: paragon_core::scripting::events::EventData,
) {
    let (kind, ints, module) = (event.kind, event.data.ints().to_vec(), event.creator);
    match crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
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
/// INFERRED (#169), until the interface pushes its own contexts (`PushContext` 0x005205A0): a popup, a pushed screen,
/// the Escape menu and the world map's travel keep the screens' keys from opening another, as the movies' contexts
/// would. (A movie's `PushContext` fscommand, 0x005205A0, pushes its context on the input stack, 0x00890CA0: which
/// messages a pushed context lets through is the movie's own `EnableGameMessage` and `BlockGameMessage` calls.)
pub(super) fn screen_keys(
    mut keys: MessageReader<crate::input::KeyMessage>,
    tree: Res<SharedTree>,
    messages: Res<Messages>,
    mode: Res<State<paragon_core::gui::GameMode>>,
    mut quicksave: ResMut<QuickSaveKey>,
) {
    use crate::input::KeyMessage;
    let mut tree = tree.lock();
    // A screen asked for during a conversation or a cutscene is shown when the mode that held its request is over.
    if tree.front_end == 2
        && !tree.game_mode.is_dialog_or_cutscene()
        && let Some(screen) = tree.full_screens.take_waiting()
    {
        messages
            .0
            .lock()
            .unwrap()
            .push(format!("GUI.SetFullScreenGUI {}", screen.name()));
    }
    // The creation screen's key for going back a page (`CharGenGoBackMessage`, GameModeCharGen's group): the mode's
    // handler (0x007192A0) invokes `CharGen.GoBack` on the creation movie.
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
    let playing = mode.get().is_explore_or_combat() && !tree.popup && !tree.any_screen() && tree.container.is_none();
    let mut escape = false;
    let mut menu = false;
    for m in keys.read() {
        match *m {
            KeyMessage::PopGUIScreen => escape = true,
            KeyMessage::ToggleScreen("MainMenu") => menu = true,
            // No navbar button for the world map: the navbar's are CharacterRecord to MainMenu, Map the area's.
            KeyMessage::ToggleScreen(scene) => {
                if !tree.popup && !tree.up(Screen::MainMenu) && tree.full_screens.ids().len() <= 1 {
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
                out.push("InvokeCallbackMessage Quickbar Quickbar.SwitchWeaponSet".into());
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
        if escape && tree.any_screen() {
            let top = tree.top();
            out.push(format!("GameModeController.HideGUIScreen {}", top.class()));
        }
        return;
    }
    // (Nor while the world map animates a travel: its movie has pushed the DisableAll context.)
    if (escape || menu)
        && !tree.popup
        && !tree.up(Screen::PartyPicker)
        && tree.map_leg == paragon_core::gui::panels::world_map::Leg::None
    {
        if tree.full_screens.ids().len() > 1 {
            out.push(format!("GameModeController.HideGUIScreen {}", tree.top().class()));
        } else if tree.up(Screen::MainMenu) {
            out.push("GameModeController.HideGUIScreen MainMenu".into());
        } else if tree.any_screen() || tree.container.is_some() {
            out.push("GUI.HideFullScreenGUI".into());
        } else if menu {
            // The explore context's own binding: the Escape menu.
            out.push("GUI.ToggleFullScreenGUI MainMenu".into());
        }
    }
}
