//! The message dispatch: a movie's message answered by the handler that has it, and what the movies asked the
//! engine to do.

use crate::conversation::dialogue::talks::Talks;
use crate::scripting::ScriptWorld;
use crate::ui::gui::chargen_messages::{CharGenState, chargen_message};
use crate::ui::gui::item_views::flash_if_full;
use crate::ui::gui::scene_host::book_message;
use crate::ui::gui::screen_messages::{make_chains, screen_message};
use crate::ui::gui::{Messages, SharedTree};
use crate::world::level::Install;
use bevy::prelude::*;
use paragon_core::gui::system::changes_hero;

/// What the handlers of a message reach: the interface's data, the script world and its scripts, the talk table, and the two
/// pieces of state the save screens and character creation keep.
pub(crate) struct Cx<'a> {
    pub(crate) tree: &'a SharedTree,
    pub(crate) world: &'a mut ScriptWorld,
    pub(crate) install: &'a daolib_sys::Index,
    pub(crate) cache: &'a mut crate::scripting::ScriptCache,
    pub(crate) talks: &'a Talks,
    pub(crate) job: &'a mut crate::ui::saves::SaveJob,
    pub(crate) chargen: &'a mut CharGenState,
}

/// A message a movie sent (`<path>.<name> <arguments>`) answered by the handler that has it, True where one did. Run as the movie
/// sends it (a hook, [`Lend`]) or, for one sent where nothing was lent, with the frame's messages (`actions`). What needs the
/// Bevy side (the paperdoll's stage, the aim, the dialogue's input) is not here and is queued.
/// The external drag's messages, as `DragonAgeGUISystem` registers them: `StartDraggingMessage` to its handler 0x0060F3D0
/// (`RegisterHandler_StartDraggingMessage` 0x0060F9A0) and `StopDraggingMessage` to 0x0060F5E0. `GUI.Dragging` is set or
/// cleared; the movies' side (Tooltips told, the front movie recorded and told) is done in the movie loop, where the pointer
/// is. True where the message was one of them.
pub(crate) fn drag_message(message: &str, tree: &SharedTree) -> bool {
    tree.0.lock().unwrap().drag_message(message)
}

pub(super) fn dispatch(cx: &mut Cx, message: &str) -> bool {
    let Cx {
        tree,
        world,
        install,
        cache,
        talks,
        job,
        chargen,
    } = cx;
    // The paperdoll's, which `actions` takes with the stage.
    if message.starts_with("Paperdoll.") {
        return false;
    }
    if crate::ui::options_menu::message(message, tree)
        || crate::ui::map::message(message, tree, world, install, cache, talks)
        || crate::ui::popup::message(message, tree, world, install, cache, talks)
        || crate::ui::store::message(message, tree, world, install, cache, talks)
        || crate::ui::party::message(message, tree, world)
        || crate::ui::party::fade_message(message, tree)
        || crate::ui::credits::message(message, tree, install, talks) // the text message built and sent, 0x004D20C0
        || crate::ui::chanters::message(message, tree, world, install, cache, talks)
        || crate::ui::tactics::message(message, tree, world, install, cache, talks)
        || crate::ui::crafting::message(message, tree, world, install, cache, talks)
        || crate::ui::upgrade::message(message, tree, world, install, cache, talks)
        || crate::ui::army::message(message, world, install, cache, talks)
        || crate::ui::death::message(message, world)
        || book_message(message, tree, world)
        || crate::ui::journal::message(message, world)
        || crate::ui::saves::message(message, tree, world, install, talks, job)
        || screen_message(message, tree, world, install, cache, talks)
    {
        return true;
    }
    // `GUI.UpdateFloatyLayerStageSize <width> <height>`, the floaty movie's own message (0x00606840).
    if message.starts_with("GUI.UpdateFloatyLayerStageSize ") {
        paragon_core::gui::floaty::stage_size(&mut tree.0.lock().unwrap(), message);
        return true;
    }
    // `SetCursorMessage` (`GUISystem::HandleMessage_SetCursorMessage` 0x00523940): the name to `SetCursor`, the frame's cursor.
    if let Some(name) = paragon_core::gui::panels::messages::set_cursor_name(message) {
        tree.0.lock().unwrap().cursor_asks.push(name);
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
        if changes_hero(message) && tree.0.lock().unwrap().front_end == 1 {
            let hero = world.0.hero();
            // FindAbilityChains' types (3 skills, 1 talents, 2 spells) in DISPLAYMODE_CHARGEN (1).
            for kind in [3, 1, 2] {
                make_chains(tree, world, install, cache, talks, hero, kind, 1);
            }
        }
        return true;
    }
    if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.AcquireAllItems ")
        .or_else(|| message.strip_prefix("SelectedChar.AcquireAllItems "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        // The loot panel's Take All: everything the container holds into the selected creature's backpack.
        let to = tree
            .0
            .lock()
            .unwrap()
            .selected_char
            .unwrap_or_else(|| paragon_core::game::party::selection::controlled(&world.0));
        let loot = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
            paragon_core::game::items::loot::acquire_all_items(f, to, id)
        });
        flash_if_full(tree, loot.failed);
    } else if let Some(id) = message
        .strip_prefix("GUI.SelectedChar.AcquireItem ")
        .or_else(|| message.strip_prefix("SelectedChar.AcquireItem "))
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        let to = tree
            .0
            .lock()
            .unwrap()
            .selected_char
            .unwrap_or_else(|| paragon_core::game::party::selection::controlled(&world.0));
        let loot = crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
            paragon_core::game::items::loot::acquire_item(f, to, id)
        });
        tree.0.lock().unwrap().gui_sounds.extend(loot.sound_row);
        flash_if_full(tree, loot.failed);
    } else if let Some(id) = message
        .strip_prefix("Container.AcquireItem ")
        .and_then(|n| n.trim().parse::<u32>().ok())
    {
        if let Some(container) = world.0.interface.open_container {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::loot::container_acquire_item(f, container, id)
            });
        }
    } else if message == "Container.InventoryClosedMessage" || message == "GUI.HideFullScreenGUI" {
        // The panel closed runs the container's emptied check (an empty body bag is no more interactive).
        if let Some(container) = world.0.interface.open_container.take() {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::game::items::loot::close_container(f, container)
            });
        }
        let mut tree = tree.0.lock().unwrap();
        // The hide's handler (`HideFullScreenGUIMessage` 0x0060B2E0, core's `handle_message_hide_full_screen_gui_message`)
        // finishes character creation's mode, the level-up's (the hero's folder stands made, as the save writer makes it as
        // it first saves, savewrite.rs), then pops every full-screen screen; the GUI mode's finish is the screens' going
        // (`screen_pause`). The top is told it is closing (its `FinishScene`, where a level-up sends its end) before it is
        // taken away.
        if message == "GUI.HideFullScreenGUI" {
            tree.handle_message_hide_full_screen_gui_message(&mut world.0.interface, true);
        } else if tree.any_screen() {
            tree.closing = true;
        }
    } else if let Some(args) = message.strip_prefix("GUI.SelectedChar.SetQuickslot ") {
        // "<creature> <slot> <ability> [<item tag> <template>]" (QuickBarIconSlot.as's SetQuickslot): the explore mode's
        // SetQuickslotMessage (0x0070BE30), to the creature's handler (0x006A74B0) where the id is a creature.
        let mut p = args.split_whitespace();
        let creature = p.next().and_then(|a| a.parse::<u32>().ok());
        let slot = p.next().and_then(|a| a.parse::<i32>().ok());
        let ability = p.next().and_then(|a| a.parse::<i32>().ok());
        let tag = p.next().unwrap_or_default();
        let template = p.next().unwrap_or_default();
        if let (Some(creature), Some(slot), Some(ability)) = (creature, slot, ability) {
            crate::scripting::with_functions(world, install, cache, Some(talks), |f| {
                paragon_core::gui::quickbar::game_mode_explore_handle_message_set_quickslot_message(
                    f, creature, slot, ability, tag, template,
                );
            });
        }
    } else {
        return false;
    }
    true
}

/// What the movies asked the engine to do. A click on a quickbar slot is `GameModeController.PerformAbility <ability>
/// <creature> <item>`: aim.rs `perform_ability`, as the engine's `PerformAbilityMessage` handler (0x00711B50).
pub(super) fn actions(
    messages: Res<Messages>,
    install: Res<Install>,
    (casts, mut targeting, selected): (
        Query<(&crate::scripting::ScriptObject, &crate::scripting::abilities::Casting)>,
        ResMut<crate::input::aim::AbilityTargeting>,
        Res<crate::input::target_cycle::SelectedTarget>,
    ),
    mut world: ResMut<ScriptWorld>,
    mut input: ResMut<crate::conversation::dialogue::DialogueInput>,
    mut cache: ResMut<crate::scripting::ScriptCache>,
    talks: Res<Talks>,
    tree: Res<SharedTree>,
    mut chargen: ResMut<CharGenState>,
    mut stage: ResMut<crate::ui::stage::Stage>,
    // The buttons' turn reads the graphics' frame time (+0x48, `RotatePaperdollLeftMessage` 0x007B2310), which a pause does not
    // stop, as the interface's own (`drive`): character creation's mode turns the figure over the paused world.
    time: Res<Time<Real>>,
    mut job: ResMut<crate::ui::saves::SaveJob>,
    mut camera: MessageWriter<crate::camera::CameraTarget>,
    mut logged: Local<std::collections::HashSet<String>>,
    inputs: Res<crate::input::Inputs>,
) {
    let was_finished = tree.0.lock().unwrap().finished;
    // `MessageRegistry::DeliverPosted` 0x004D8380: the oldest first, and what is posted while one is delivered is delivered in the
    // same pass.
    while let Some(message) = paragon_gui::pointer::next_posted(&messages.0) {
        if stage.message(&message, time.delta_secs() * paragon_core::ai::ai_slice::MS_PER_SECOND) {
            continue;
        }
        let handled = dispatch(
            &mut Cx {
                tree: &tree,
                world: &mut world,
                install: &install.0,
                cache: &mut cache,
                talks: &talks,
                job: &mut job,
                chargen: &mut chargen,
            },
            &message,
        );
        if handled {
            continue;
        }
        if let Some(args) = message.strip_prefix("GameModeController.PerformAbility ")
            && let Some(ability) = args.split_whitespace().next().and_then(|a| a.parse::<i32>().ok())
        {
            // `PerformAbilityMessage` (ability, caster, item: the slot's SourceItem.ID, -1 or 0 for none), aim.rs.
            let word = |n: usize| args.split_whitespace().nth(n).and_then(|a| a.parse::<i64>().ok());
            let caster = word(1)
                .map(|c| c as u32)
                .filter(|c| world.0.get(*c).is_some())
                .unwrap_or_else(|| paragon_core::game::party::selection::controlled(&world.0));
            let item = word(2)
                .map(|i| i as u32)
                .filter(|i| world.0.get(*i).is_some_and(|o| o.item.is_some()))
                .unwrap_or(paragon_core::scripting::value::OBJECT_INVALID);
            let conjuring = crate::scripting::abilities::conjuring_of(&casts, caster);
            crate::input::aim::perform_ability(
                &mut world,
                &install.0,
                &mut cache,
                Some(&talks),
                &mut targeting,
                ability,
                caster,
                item,
                conjuring,
                inputs.is_down(paragon_core::input::tables::NumberedInput::ForceSelfTarget),
                selected.0,
            );
            // In the GUI mode the order has gone to the base mode (above); core's `handle_message_perform_ability_message_gui`
            // (0x00718110) asks that mode's `IsInTargetingMode` (slot 0x64 of the explore mode's vtable 0x00B16374,
            // 0x00B163D8 → 0x0070B4E0) and, where it aims, selects the screens' character and has the screens hidden.
            if world.0.interface.game_mode == paragon_core::gui::GameMode::Gui {
                let selected_char = tree.0.lock().unwrap().selected_char;
                let hide = paragon_core::gui::explore_targeting::handle_message_perform_ability_message_gui(
                    &mut paragon_core::scripting::commands::Functions::new(&mut world.0),
                    targeting.is_in_targeting_mode(),
                    selected_char,
                );
                if hide {
                    messages.0.lock().unwrap().push("GUI.HideFullScreenGUI".into());
                }
            }
        } else if let Some(args) = message.strip_prefix("GameModeController.PerformUseObject ") {
            // `PerformUseObjectMessage` (0x0070BC60): `Orders::UseObject(user, object, action)` as sent (the loot panel's Close
            // sends action 2), the core's `perform_use_object`.
            let word = |n: usize| args.split_whitespace().nth(n).and_then(|a| a.parse::<i64>().ok());
            if let (Some(user), Some(object), Some(action)) = (word(0), word(1), word(2)) {
                let (user, object) = (user as u32, object as u32);
                // The handler forwards the message unchecked (0x0070BC83 `CALL Orders::UseObject`, its result ignored): an object
                // that is not in the world is `UseObject`'s own to refuse (-1) or to order on, the user's creature test being its.
                crate::input::controls::order_functions(&mut world, &install.0, &mut cache, Some(&talks), |f| {
                    paragon_core::gui::explore_actions::perform_use_object(f, user, object, action as i32)
                });
            }
        } else if let Some(id) = message
            .strip_prefix("GameModeController.PerformAbilityOnPlayer ")
            .and_then(|a| a.split_whitespace().next())
            .and_then(|a| a.parse::<i64>().ok())
        {
            // `PerformAbilityOnPlayerMessage` (0x00711940): the aim picks the party member (a portrait's click).
            crate::input::aim::perform_on_object(
                &mut world,
                &install.0,
                &mut cache,
                Some(&talks),
                &mut targeting,
                id as u32,
            );
        } else if let Some(id) = message
            .strip_prefix("GameModeController.CenterOnObject ")
            .and_then(|a| a.split_whitespace().next())
            .and_then(|a| a.parse::<i64>().ok())
        {
            // `CenterOnObjectMessage` (0x0070C140): the object selected, the camera snapped to the controlled creature.
            crate::ui::hud::center_on_object(&mut world.0, id as u32, &mut camera);
        } else if message.trim() == "GameModeController.SkipDialogMessage" {
            // The slideshow's click, Enter or Space (Slideshow.as's listener): `SkipDialogMessage`, the message the Space binding
            // sends (input_actions R140, 0x00892820), whose handler is `GameModeDialog::HandleMessage_SkipDialogMessage`
            // 0x0068DC10 (DAOLib dev/AUDIO.md): the line skipped, as Space skips one.
            input.0 = Some(0);
        } else if let Some(n) = message
            .strip_prefix("Conversation.SelectResponse ")
            .and_then(|n| n.trim().parse::<usize>().ok())
        {
            // A reply by its index; the movie's continue is the first of a line that has no reply (the vector's -1), which the mode's
            // `SelectResponseMessage` handler ignores unless the line shows "(Continue.)" (dialogue.rs `choose`).
            input.0 = Some(n + 1);
        } else {
            // As the exe a message it has no class or receiver for comes to nothing; the log says which, once each.
            let name = paragon_core::gui::panels::messages::name_of(&message).to_owned();
            if logged.insert(name.clone()) {
                match paragon_core::gui::panels::messages::find(&name) {
                    Some(known) => info!("gui: {name} ({}): no handler in Paragon: {message}", known.name),
                    None => info!("gui: unknown message {message}"),
                }
            }
        }
    }
    // The screen told it is closing has had its messages taken: it is gone.
    // (Not if a message taken above has switched screens meanwhile: that cleared `finished`, and the pop would take the new one.)
    if was_finished && tree.0.lock().unwrap().finished {
        let mut tree = tree.0.lock().unwrap();
        // The top one goes; what is under it (the Escape menu under the save screen) shows again.
        tree.pop_full_screen();
        tree.closing = false;
        tree.finished = false;
    }
}
