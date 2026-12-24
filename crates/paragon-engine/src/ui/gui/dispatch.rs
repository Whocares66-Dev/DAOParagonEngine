//! The message dispatch: a movie's message answered by the handler that has it, and what the movies asked the
//! engine to do.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::rules;
use crate::ui::gui::chargen_messages::{CharGenState, chargen_message};
use crate::ui::gui::item_views::flash_if_full;
use crate::ui::gui::scene_host::book_message;
use crate::ui::gui::screen_messages::{make_chains, screen_message};
use crate::ui::gui::{Messages, SharedTree};
use bevy::ecs::system::InRef;
use bevy::prelude::*;
use paragon_core::gui::system::changes_hero;

/// What the handlers of a message reach: the interface's data, the rules' world and its scripts, the talk table, and
/// the two pieces of state the save screens and character creation keep.
pub(crate) struct Cx<'a> {
    pub(crate) tree: &'a SharedTree,
    pub(crate) world: &'a mut paragon_core::world::World,
    pub(crate) install: &'a paragon_assets::Index,
    pub(crate) cache: &'a mut crate::scripting::ScriptCache,
    pub(crate) talks: &'a Talks,
    pub(crate) job: &'a mut crate::ui::saves::SaveJob,
    pub(crate) chargen: &'a mut CharGenState,
}

/// The external drag's messages, as `DragonAgeGUISystem` registers them: `StartDraggingMessage` to its handler
/// 0x0060F3D0 (`RegisterHandler_StartDraggingMessage` 0x0060F9A0) and `StopDraggingMessage` to 0x0060F5E0.
/// `GUI.Dragging` is set or cleared; the movies' side (Tooltips told, the front movie recorded and told) is done in the
/// movie loop, where the pointer is. True where the message was one of them.
pub(crate) fn drag_message(message: &str, tree: &SharedTree) -> bool {
    tree.lock().drag_message(message)
}

/// Movie arguments skip non-numeric words, including integers outside i64.
pub(crate) fn numeric_args(args: &str) -> impl Iterator<Item = i64> {
    args.split_whitespace().filter_map(|s| s.parse().ok())
}

/// A message a movie sent (`<path>.<name> <arguments>`) answered by the handler that has it, True where one did. Run as
/// the movie sends it (a hook, [`Lend`]) or, for one sent where nothing was lent, with the frame's messages
/// (`actions`). What needs the Bevy side (the paperdoll's stage, the dialogue's input) is not here and is
/// queued.
pub(super) fn dispatch(cx: &mut Cx, message: &str) -> bool {
    // The movie counts the seeded characters on the very next line. Only the stage's
    // paperdoll messages need to wait for `actions`.
    if message.starts_with("Paperdoll.")
        && !message.starts_with("Paperdoll.LoadSeededCharacters")
        && !message.starts_with("Paperdoll.UpdatePaperDollFromSeededCharacter")
    {
        return false;
    }
    // A selection's change an earlier message made has set the screens' creature before this one is handled
    // (`CCParty::OnSelectionChanged` 0x00637220 calls `SetSelectedChar` 0x0060C830 inside that message).
    cx.tree.lock().take_selection_changes(cx.world);
    let options_file = crate::settings::Settings::in_world(cx.world.ecs()).options_file.clone();
    let game_dir = cx
        .world
        .ecs()
        .get_resource::<crate::world::level::GameDir>()
        .map(|g| g.0.clone());
    if crate::ui::options_menu::message_with_options(message, cx.tree, Some(cx.world), options_file.as_deref())
        || crate::ui::profile::message(message, cx)
        || crate::ui::content::message(message, cx.tree, game_dir.as_deref())
        || crate::ui::map::message(message, cx.tree, cx.world, cx.install, cx.cache, cx.talks)
        || crate::ui::popup::message(cx, message)
        || crate::ui::store::message(cx, message)
        || crate::ui::party::message(message, cx.tree, cx.world)
        || crate::ui::party::fade_message(message, cx.tree)
        || crate::ui::credits::message(message, cx.tree, cx.install, cx.talks) // the text message built and sent, 0x004D20C0
        || crate::ui::chanters::message(cx, message)
        || crate::ui::tactics::message(cx, message)
        || crate::ui::crafting::message(cx, message)
        || crate::ui::upgrade::message(cx, message)
        || crate::ui::army::message(message, cx.world, cx.install, cx.cache, cx.talks)
        || crate::ui::death::message(message, cx.world)
        || book_message(message, cx.tree, cx.world)
        || crate::ui::journal::message(message, &mut cx.world.plots_mut().journal)
        || crate::ui::saves::message(message, cx.tree, cx.world, cx.install, cx.talks, cx.job)
        || screen_message(message, cx.tree, cx.world, cx.install, cx.cache, cx.talks)
    {
        return true;
    }
    let Cx {
        tree,
        world,
        install,
        cache,
        talks,
        chargen,
        ..
    } = cx;
    // `GUI.UpdateFloatyLayerStageSize <width> <height>`, the floaty movie's own message (0x00606840).
    if message.starts_with("GUI.UpdateFloatyLayerStageSize ") {
        paragon_core::gui::floaty::stage_size(&mut tree.lock(), message);
        return true;
    }
    // `SetCursorMessage` (`GUISystem::HandleMessage_SetCursorMessage` 0x00523940): the name to `SetCursor`, the frame's
    // cursor.
    if let Some(name) = paragon_core::gui::panels::messages::set_cursor_name(message) {
        tree.lock().cursor_asks.push(name);
        return true;
    }
    if drag_message(message, tree) {
        return true;
    }
    if chargen_message(message, chargen, tree, world, install, cache, talks) {
        // The pages read the hero's lists in the same call that asks for them (SkillsScene's list, and
        // AlmightyContainer.LoadAbilityContainers, read `CharGenCreature.Stats.*Chains` straight after their
        // FindAbilityChains), which the engine answers at once: the lists are made again as each of the screen's events
        // changes the hero.
        if changes_hero(message) && tree.lock().front_end == 1 {
            let hero = world.hero();
            // FindAbilityChains' types (3 skills, 1 talents, 2 spells) in DISPLAYMODE_CHARGEN (1).
            for kind in [3, 1, 2] {
                make_chains(tree, world, install, cache, talks, hero, kind, 1);
            }
        }
        return true;
    }
    if let Some(args) = message.strip_prefix("GameModeController.PerformAbility ")
        && let Some(ability) = args.split_whitespace().next().and_then(|a| a.parse::<i32>().ok())
    {
        let controller = world.game_mode_controller();
        if !paragon_core::gui::explore_targeting::perform_ability_handled_in(
            controller.mode(),
            controller.base_request_mode(),
        ) {
            return false;
        }
        // `PerformAbilityMessage` (ability, caster, item: the slot's SourceItem.ID, -1 or 0 for none), aim.rs.
        let word = |n: usize| args.split_whitespace().nth(n).and_then(|a| a.parse::<i64>().ok());
        let force_self = world
            .ecs()
            .get_resource::<crate::input::Inputs>()
            .is_some_and(|inputs| inputs.is_down(paragon_core::input::tables::NumberedInput::ForceSelfTarget));
        let caster = word(1)
            .map(|c| c as u32)
            .filter(|c| world.get(*c).is_some())
            .unwrap_or_else(|| paragon_core::game::party::selection::controlled(world.party_state()));
        let item = word(2)
            .map(|i| i as u32)
            .filter(|i| world.item(*i).is_some())
            .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
        let selected = world.input().explore.selected_target;
        crate::input::aim::perform_ability(
            world,
            install,
            cache,
            Some(talks),
            ability,
            caster,
            item,
            force_self,
            selected,
        );
        // In the GUI mode the order has gone to the base mode (above); core's
        // `handle_message_perform_ability_message_gui` (0x00718110) asks that mode's `IsInTargetingMode` (slot
        // 0x64 of the explore mode's vtable 0x00B16374, 0x00B163D8 → 0x0070B4E0) and, where it aims, selects
        // the screens' character and hides the screens synchronously.
        if world.game_mode_controller().mode() == paragon_core::gui::GameMode::Gui {
            let selected_char = tree.lock().selected_char;
            let aiming = world.input().aim.is_in_targeting_mode();
            let hide = paragon_core::gui::explore_targeting::handle_message_perform_ability_message_gui(
                &mut paragon_core::scripting::delivery::functions(world).game,
                aiming,
                selected_char,
            );
            if hide {
                tree.lock().handle_message_hide_full_screen_gui_message(world, true);
            }
        }
    } else if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.AcquireAllItems ")
        .or_else(|| message.strip_prefix("SelectedChar.AcquireAllItems "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        // The loot panel's Take All: everything the container holds into the selected creature's backpack.
        let to = tree
            .lock()
            .selected_char
            .unwrap_or_else(|| paragon_core::game::party::selection::controlled(world.party_state()));
        let loot = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
            paragon_core::game::items::loot::acquire_all_items(&mut f.game, to, id)
        });
        tree.lock().refresh_inventory_counts(world, None);
        flash_if_full(tree, loot.failed);
    } else if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.AcquireItem ")
        .or_else(|| message.strip_prefix("SelectedChar.AcquireItem "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        let to = tree
            .lock()
            .selected_char
            .unwrap_or_else(|| paragon_core::game::party::selection::controlled(world.party_state()));
        let loot = crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
            paragon_core::game::items::loot::acquire_item(&mut f.game, to, id)
        });
        {
            let mut t = tree.lock();
            t.refresh_inventory_counts(world, None);
            t.gui_sounds.extend(loot.sound_row);
        }
        flash_if_full(tree, loot.failed);
    } else if let Some(id) = message
        .strip_prefix("Container.AcquireItem ")
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        if let Some(container) = world.interface().open_container {
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::loot::container_acquire_item(&mut f.game, container, id)
            });
            tree.lock().refresh_inventory_counts(world, None);
        }
    } else if message == "Container.InventoryClosedMessage" {
        // The inventory movie's Container.Close sends this to the placeable (0x0074E8D0)
        // before PerformUseObject 2 and HideFullScreenGUI. GUIInventory::Close (0x007315E0)
        // releases the token separately. Popping the screen alone sends no container message.
        if let Some(container) = world.interface().open_container {
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::loot::close_container(&mut f.game, container);
            });
        }
    } else if matches!(message, "GUIPopupLayer.ClearExamine" | "ClearExamine") {
        tree.lock().clear_examine_popup();
    } else if let Some(args) = message.strip_prefix("GUIPopupLayer.ShowItemExamine ") {
        let mut parts = args.split_whitespace();
        if let Some(id) = parts.next().and_then(|s| s.parse::<u32>().ok()) {
            let compare = parts.next().is_some_and(|s| s == "1" || s.eq_ignore_ascii_case("true"));
            let value = parts.next().and_then(|s| s.parse::<i32>().ok()).unwrap_or(0);
            tree.lock().show_item_examine(id, compare, value);
        }
    } else if message == "GUI.HideFullScreenGUI" {
        tree.lock().handle_message_hide_full_screen_gui_message(world, true);
    } else if message == "GUI.NextRadialPageMessage" {
        tree.lock().controller.next_page();
    } else if message == "GUI.PrevRadialPageMessage" {
        tree.lock().controller.prev_page();
    } else if let Some(args) = message.strip_prefix("GUI.SetBattleMenuOnTopMessage") {
        let on_top = args.trim().is_empty() || matches!(args.trim(), "1" | "true");
        tree.lock().controller.battle_menu_on_top = on_top;
    } else if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.JunkItem ")
        .or_else(|| message.strip_prefix("SelectedChar.JunkItem "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        tree.lock().controller.junk_item(id);
    } else if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.UnJunkItem ")
        .or_else(|| message.strip_prefix("SelectedChar.UnJunkItem "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        tree.lock().controller.unjunk_item(id);
    } else if let Some(args) = message
        .strip_prefix("GUI.AssignToBattleMenuMessage ")
        .or_else(|| message.strip_prefix("GUI.AssignToBattleMenu "))
    {
        if let Some((slot, ability, tag, template)) =
            paragon_core::gui::panels::messages::parse_assign_battle_menu_args(args)
            && (0..paragon_core::gui::controller::BATTLE_MENU_SLOTS as i32).contains(&slot)
        {
            let creature = tree
                .lock()
                .selected_char
                .unwrap_or_else(|| paragon_core::game::party::selection::controlled(world.party_state()));
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::quickbar::game_mode_explore_handle_message_set_quickslot_message(
                    &mut f.game,
                    creature,
                    slot,
                    ability,
                    tag,
                    template,
                );
            });
        }
    } else if message == "Party.ToggleHoldPartyMessage" {
        paragon_core::game::party::options::handle_message_toggle_hold_party_message(world.party_state_mut());
        tree.lock().hold = world.party_state().hold;
    } else if matches!(
        message,
        "GameModeExplore.ShowPartyPickerMessage" | "GameModeController.ShowPartyPicker"
    ) {
        world.set_game_mode(paragon_core::gui::GameMode::PartyPicker, false);
    } else if message == "GameModeExplore.RadialDefaultMessage" {
        if let Some(target) = world.input().explore.selected_target {
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::explore_actions::perform_primary_action(&mut f.game, target);
            });
        }
    } else if message == "GameModeExplore.UseBestHealthPotionMessage" {
        use paragon_core::gui::controller::{health_poultice_tier, select_best_health_poultice};
        use paragon_core::world::properties::PropertyValue;
        use paragon_data::tables::{Cell, Tables};

        let caster = paragon_core::game::party::selection::controlled(world.party_state());
        let cur_hp = world.property(caster, paragon_core::game::combat::HEALTH, PropertyValue::Current);
        let max_hp = world.property(caster, paragon_core::game::combat::HEALTH, PropertyValue::Total);
        let missing_hp = (max_hp - cur_hp).max(0.0);
        let use_most_appropriate = tree.lock().options.number("GameOptions.PotionOption") != 0.0;
        let candidates: Vec<(u32, i32, u8, i32)> = world
            .party_backpack()
            .into_iter()
            .filter_map(|item_id| {
                let item = world.item(item_id)?;
                if item.ability <= 0 {
                    return None;
                }
                let label = if (200_010..=200_013).contains(&item.ability) {
                    String::new()
                } else {
                    install
                        .worksheet_cell(1, item.ability, "Label")
                        .ok()
                        .and_then(|c| match c {
                            Cell::Text(t) => Some(t),
                            Cell::Number(_) => None,
                        })
                        .unwrap_or_default()
                };
                let tier = health_poultice_tier(item.ability, item.base_item, &label)?;
                Some((item_id, item.ability, tier, item.value))
            })
            .collect();
        if let Some((item_id, ability_id)) =
            select_best_health_poultice(&candidates, missing_hp, max_hp, use_most_appropriate)
        {
            crate::input::aim::perform_ability(
                world,
                install,
                cache,
                Some(talks),
                ability_id,
                caster,
                item_id,
                true,
                Some(caster),
            );
        }
    } else if let Some(args) = message.strip_prefix("GUI.RMUpdateAbilitiesMessage") {
        let category = numeric_args(args)
            .next()
            .map_or(paragon_core::gui::controller::radial_page::INNER, |n| n as i32);
        let selected = {
            let t = tree.lock();
            t.selected_char
                .unwrap_or_else(|| paragon_core::game::party::selection::controlled(world.party_state()))
        };
        let slots = crate::ui::gui::tree_refresh::quickbar::build_radial_subwheel_slots(
            world, install, cache, talks, selected, category,
        );
        let mut t = tree.lock();
        t.controller.radial_category = category;
        t.controller.radial_subpage = 0;
        t.controller.radial_slots = slots;
    } else if message == "GUI.ConsoleEnterStringMessage" {
        let mut t = tree.lock();
        let default_str = t
            .written
            .get("GUI.ConsoleDefaultString")
            .cloned()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Warden".into());
        t.written.insert("GUI.KeyboardCanceled".into(), "0".into());
        t.written.insert("GUI.ConsoleString".into(), default_str);
    } else if message == "GameModeExplore.ToggleRadialTargetingMessage" {
        // Sent by `radialquickbar.gfx` (`DidAction`) after activating a radial action.
        // Close the radial wheel only in Toggle mode (`GameOptions.RadialToggle != 0`) or when the
        // action entered AoE ground targeting; in Hold-LT mode, instant/targeted abilities keep the
        // wheel open and the world paused until the player releases Left Trigger.
        let mut t = tree.lock();
        let radial_toggle = t.options.number("GameOptions.RadialToggle") != 0.0;
        if radial_toggle || world.input().aim.is_in_targeting_mode() {
            t.controller.radial_open = false;
        }
    } else if message.starts_with("GUI.StartRumbleMessage") {
        // Console haptic helper message: no-op gracefully.
    } else if let Some(args) = message.strip_prefix("GUI.SelectedChar.SetQuickslot ") {
        // "<creature> <slot> <ability> [<item tag> <template>]" (QuickBarIconSlot.as's SetQuickslot): the explore
        // mode's SetQuickslotMessage (0x0070BE30), to the creature's handler (0x006A74B0) where the id is a creature.
        if let Some((creature, slot, ability, tag, template)) =
            paragon_core::gui::panels::messages::parse_set_quickslot_args(args)
        {
            crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::quickbar::game_mode_explore_handle_message_set_quickslot_message(
                    &mut f.game,
                    creature,
                    slot,
                    ability,
                    tag,
                    template,
                );
            });
        }
    } else {
        return false;
    }
    true
}

/// Runs a synchronous GUI handler with the state its legacy API takes alongside the script world.
pub(crate) fn with_cx<T>(world: &mut World, tree: &SharedTree, call: impl FnOnce(&mut Cx) -> T) -> Option<T> {
    use crate::ui::saves::SaveJob;

    if !rules::ScriptResources::available(world) || !world.contains_resource::<CharGenState>() {
        return None;
    }
    let mut job = std::mem::take(world.get_resource_mut::<SaveJob>()?.bypass_change_detection());
    let mut chargen = std::mem::take(world.resource_mut::<CharGenState>().bypass_change_detection());
    let answer = rules::with_scripts(world, |rules, install, cache, talks| {
        call(&mut Cx {
            tree,
            world: rules,
            install,
            cache,
            talks: talks.expect("GUI scripts require talk tables"),
            job: &mut job,
            chargen: &mut chargen,
        })
    });
    *world.resource_mut::<SaveJob>() = job;
    *world.resource_mut::<CharGenState>() = chargen;
    answer
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct HookResources<'w> {
    _scripts: rules::ScriptResources<'w>,
    _job: Res<'w, crate::ui::saves::SaveJob>,
    _chargen: Res<'w, CharGenState>,
}

#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct DispatchReady<'w> {
    _hooks: HookResources<'w>,
    _tree: Res<'w, SharedTree>,
    _dialogue: Res<'w, crate::conversation::dialogue::DialogueInput>,
    _stage: Res<'w, crate::ui::stage::Stage>,
    _clock: Res<'w, Time<Real>>,
    _camera: Res<'w, bevy::prelude::Messages<crate::camera::CameraTarget>>,
    _inputs: Res<'w, crate::input::Inputs>,
}

/// Posted messages can run scripts that post more work. Drain them in order at this schedule's deferred edge.
pub(super) fn actions(messages: Option<Res<Messages>>, ready: Option<DispatchReady>, mut commands: Commands) {
    if ready.is_some() && messages.is_some_and(|messages| !messages.0.lock().unwrap().is_empty()) {
        commands.run_system_cached(deliver_actions);
    }
}

/// The posted messages delivered now, by the frame's own drain ([`actions`]' system): for the remote control's
/// creation, which posts the creation movie's messages and needs each handled before it posts the next
/// (`remote_hooks::create_hero`).
#[cfg(any(feature = "remote", test))]
pub(super) fn deliver_posted(world: &mut World) -> Result<(), String> {
    world
        .run_system_cached(deliver_actions)
        .map_err(|e| format!("gui: posted messages not delivered: {e}"))?;
    if let Some(error) = world.resource_mut::<CharGenState>().dispatch_error.take() {
        return Err(error);
    }
    Ok(())
}

fn deliver_actions(world: &mut World, mut logged: Local<std::collections::HashSet<String>>) {
    let messages = world.resource::<Messages>();
    if messages.0.lock().unwrap().is_empty() {
        return;
    }
    let messages = messages.clone();
    let tree = world.resource::<SharedTree>().clone();
    // `MessageRegistry::DeliverPosted` 0x004D8380: the oldest first, and what is posted while one is delivered is
    // delivered in the same pass.
    while let Some(message) = paragon_core::gui::pointer::next_posted(&messages.0) {
        if message.starts_with("Paperdoll.")
            && world
                .run_system_cached_with(paperdoll_message, message.as_str())
                .unwrap_or(false)
        {
            continue;
        }
        let handled = with_cx(world, &tree, |cx| dispatch(cx, &message)).unwrap_or(false);
        if handled {
            continue;
        }
        if let Some(args) = message.strip_prefix("GameModeController.PerformUseObject ") {
            // `PerformUseObjectMessage` (0x0070BC60): `Orders::UseObject(user, object, action)` as sent (the loot
            // panel's Close sends action 2), the core's `perform_use_object`.
            let word = |n: usize| args.split_whitespace().nth(n).and_then(|a| a.parse::<i64>().ok());
            if let (Some(user), Some(object), Some(action)) = (word(0), word(1), word(2)) {
                let (user, object) = (user as u32, object as u32);
                // The handler forwards the message unchecked (0x0070BC83 `CALL Orders::UseObject`, its result ignored):
                // an object that is not in the world is `UseObject`'s own to refuse (-1) or to order on, the user's
                // creature test being its.
                rules::with_scripts(world, |world, install, cache, talks| {
                    crate::scripting::with_world_functions(world, install, cache, talks, |f| {
                        paragon_core::gui::explore_actions::perform_use_object(
                            &mut f.game,
                            user,
                            object,
                            action as i32,
                        );
                    });
                });
            }
        } else if let Some(id) = message
            .strip_prefix("GameModeController.PerformAbilityOnPlayer ")
            .and_then(|a| a.split_whitespace().next())
            .and_then(|a| a.parse::<i64>().ok())
        {
            // `PerformAbilityOnPlayerMessage` (0x00711940): the aim picks the party member (a portrait's click).
            rules::with_scripts(world, |world, install, cache, talks| {
                crate::input::aim::perform_on_object(world, install, cache, talks, id as u32);
            });
        } else if let Some(id) = message
            .strip_prefix("GameModeController.CenterOnObject ")
            .and_then(|a| a.split_whitespace().next())
            .and_then(|a| a.parse::<i64>().ok())
        {
            // `CenterOnObjectMessage` (0x0070C140): the object selected, the camera snapped to the controlled creature.
            let target = rules::with_scripts(world, |world, _, _, _| {
                crate::ui::hud::center_on_object(world, id as u32)
            })
            .expect("GUI dispatch resources");
            world.write_message(target);
        } else if message.trim() == "GameModeController.SkipDialogMessage" {
            // The slideshow's click, Enter or Space (Slideshow.as's listener): `SkipDialogMessage`, the message the
            // Space binding sends (input_actions R140, 0x00892820), whose handler is
            // `GameModeDialog::HandleMessage_SkipDialogMessage` 0x0068DC10 (DAOLib dev/AUDIO.md): the line skipped, as
            // Space skips one.
            world
                .run_system_cached_with(dialogue_response, 0)
                .expect("dialogue input resource");
        } else if let Some(n) = message
            .strip_prefix("Conversation.SelectResponse ")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            // A reply by its index; the movie's continue is the first of a line that has no reply (the vector's -1),
            // which the mode's `SelectResponseMessage` handler ignores unless the line shows "(Continue.)" (dialogue.rs
            // `choose`).
            world
                .run_system_cached_with(dialogue_response, n + 1)
                .expect("dialogue input resource");
        } else {
            // As the exe a message it has no class or receiver for comes to nothing; the log says which, once each.
            let name = paragon_core::gui::panels::messages::name_of(&message);
            if !logged.contains(name) {
                logged.insert(name.to_owned());
                if let Some(known) = paragon_core::gui::panels::messages::find(name) {
                    info!("gui: {name} ({}): no handler in Paragon: {message}", known.name);
                } else {
                    info!("gui: unknown message {message}");
                }
            }
        }
    }
}

// The turn uses the graphics clock, which runs through a pause (0x007B2310).
fn paperdoll_message(
    InRef(message): InRef<str>,
    mut stage: ResMut<crate::ui::stage::Stage>,
    time: Res<Time<Real>>,
) -> bool {
    stage.message(message, time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND)
}

fn dialogue_response(
    In(response): In<usize>,
    dialogue: Option<Res<crate::conversation::dialogue::Dialogue>>,
    mut input: ResMut<crate::conversation::dialogue::DialogueInput>,
) {
    if dialogue.is_some_and(|d| !d.is_playing()) {
        if input.0.is_some() {
            input.0 = None;
        }
        return;
    }
    input.0 = Some(response);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggle_radial_targeting_keeps_wheel_open_in_hold_lt_mode_unless_aiming() {
        let install =
            paragon_assets::Index::build(&std::env::temp_dir().join("paragon-radial-toggle-msg"), None, None).unwrap();
        let talks = Talks::from_tables(default());
        let mut cache = crate::scripting::ScriptCache::default();
        let tree = SharedTree::default();
        let mut w = paragon_core::world::World::default();
        let mut job = crate::ui::saves::SaveJob::default();
        let mut chargen = CharGenState::default();

        // Hold-LT mode (`RadialToggle = 0`) + non-aimed instant talent (War Cry): must stay open & paused.
        tree.lock().controller.radial_open = true;
        {
            let mut cx = Cx {
                tree: &tree,
                world: &mut w,
                install: &install,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            };
            assert!(dispatch(&mut cx, "GameModeExplore.ToggleRadialTargetingMessage"));
        }
        assert!(
            tree.lock().controller.radial_open,
            "Hold-LT instant ability must keep radial open until LT is released"
        );

        // Toggle mode (`RadialToggle = 1`): closes radial wheel immediately on action.
        {
            let mut t = tree.lock();
            t.options.set("GameOptions.RadialToggle", "1");
            t.controller.radial_open = true;
        }
        {
            let mut cx = Cx {
                tree: &tree,
                world: &mut w,
                install: &install,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            };
            assert!(dispatch(&mut cx, "GameModeExplore.ToggleRadialTargetingMessage"));
        }
        assert!(
            !tree.lock().controller.radial_open,
            "Toggle mode must close radial wheel on ToggleRadialTargetingMessage"
        );
    }
}
