use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::{AssignAbility, AssignAttribute};
use paragon_core::gui::{full_screen::Screen, system::levelup_target};

pub(super) fn levelup_message(
    name: &str,
    args: &str,
    n: &[i32],
    tree: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    // The message's words as they are (+4, +8, +0xC); a missing number is 0.
    let words: Vec<&str> = args.split_whitespace().collect();
    match name {
        // Spending the points (`GoToLevelUp <creature> <flag>`: the record's button 0, a level-up alert's 1). The
        // handler (0x0060C700) opens nothing: it runs PLAYERLEVELUP (0x18) at once on the module with object 0 the
        // creature, whose sys_chargen asks StartCharGen(creature, 1) out of combat in explore or the GUI (DAOLib
        // dev/CHARGEN.md; `front_end` answers). The creature is the controlled one where the flag is set and it may
        // level up by its +0xB84, else the message's where CCCreature::CanLevelUp (0x006ACBC0) says so, else nobody.
        "GoToLevelUp" => {
            let controlled = paragon_core::game::party::selection::controlled(world.party_state());
            let asked = n.first().and_then(|c| u32::try_from(*c).ok());
            let flagged = n.get(1).is_some_and(|f| *f != 0);
            let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
            let can =
                |c: u32| world.creature(c).is_some() && paragon_core::world::properties::can_level_up(world, &data, c);
            let target = levelup_target(
                controlled,
                world.interface().can_level_up.contains(&controlled),
                flagged,
                asked,
                can,
            );
            if let Some(creature) = target {
                run_chargen(world, install, cache, talks, creature, 24);
            }
        }

        // The level-up screen's events, as the engine raises them from its messages (DAOLib dev/CHARGEN.md): each is
        // run at once on the module with the creature as object 0, and sys_chargen applies it.
        // `GUILevelUp::HandleMessage_CharGenStartMessage` 0x00733D10 raises event 0x2C with the message's creature (+4)
        // as object 0 and its int (+8) as int 0, and `HandleMessage_CharGenSelectLevelupClassMessage` 0x00733DD0 event
        // 0x34 the same way, both through `AIMaster::DeliverNow`. `CharGenEnd <creature> <mode> <exit point>`
        // (`GUICharGenBase::HandleMessage_CharGenEndMessage` 0x007FCA90): a level-up's end, CHARGEN_END with the
        // message's mode and exit point, and `CharGenCreature` cleared; the creation screen is not up, so no paperdoll.
        "GUILevelUp.CharGenEnd" => {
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
                // The base's handler, as creation's (0x007FCE60): with no module nothing is raised and the message is
                // not handled.
                "GUILevelUp.CharGenAssignAbility" => {
                    let Some(e) = AssignAbility::parse(&words).handle_message(world) else {
                        return false;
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
        // The base's handlers inherited by GUILevelUp (0x007FC540, 0x007FCD90, 0x007FCE60, 0x007FCF60): accept both
        // GUILevelUp.* and (while LevelUp is open) GUICharGen.* prefixes.
        "GUILevelUp.CharGenAssignAttribute" => {
            let event = AssignAttribute::parse(&words).handle_message(world.module());
            run_event(world, install, cache, talks, event);
        }
        "GUICharGen.CharGenAssignAttribute" if tree.lock().up(Screen::LevelUp) => {
            let event = AssignAttribute::parse(&words).handle_message(world.module());
            run_event(world, install, cache, talks, event);
        }
        "GUICharGen.CharGenAssignAbility" if tree.lock().up(Screen::LevelUp) => {
            let Some(event) = AssignAbility::parse(&words).handle_message(world) else {
                return false;
            };
            run_event(world, install, cache, talks, event);
        }
        "GUICharGen.AutoLevelUp" if tree.lock().up(Screen::LevelUp) => {
            let Some(&creature) = n.first() else { return true };
            let event = paragon_core::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(
                world.module(),
                creature as u32,
            );
            run_event(world, install, cache, talks, event);
        }
        "GUILevelUp.Reset" => {
            reset_save_game(world);
        }
        "GUICharGen.Reset" if tree.lock().up(Screen::LevelUp) => {
            reset_save_game(world);
        }

        _ => return false,
    }
    true
}

/// Resets the current save-game state for `GUICharGenBase::HandleMessage(ResetMessage)` (0x007FC540 -> `NewSaveGame`).
pub(in crate::ui::gui) fn reset_save_game(world: &mut paragon_core::world::World) {
    let ecs = world.ecs_mut();
    ecs.remove_resource::<crate::save::savegame::LoadedGame>();
    ecs.insert_resource(crate::save::savewrite::HeroFolder::default());
    ecs.insert_resource(crate::save::savegame::SaveTree::default());
}

/// One of the level-up screen's events on the module, its errors logged.
fn run_chargen(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    creature: u32,
    kind: i32,
) {
    match crate::scripting::chargen::chargen_event_on(
        world,
        install,
        cache,
        Some(talks),
        creature,
        kind,
        Vec::new(),
        Vec::new(),
    ) {
        Ok(_) => info!("level-up: event {kind} [] for {creature}"),
        Err(e) => warn!("level-up: event {kind}: {e}"),
    }
}

/// A screen's event a core rule made, run at once on its module, its errors logged.
pub(super) fn run_event(
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
    event: paragon_core::scripting::events::EventData,
) {
    let (kind, module) = (event.kind, event.creator);
    let ints = bevy::log::tracing::enabled!(bevy::log::Level::INFO).then(|| event.data.ints().to_vec());
    match crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
        Ok(_) => {
            if let Some(ints) = ints {
                info!("level-up: event {kind} {ints:?}");
            }
        }
        Err(e) => warn!("level-up: event {kind}: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With no module the base's ability handler raises nothing and does not handle the message, whichever screen's
    /// name it comes by. [CharGenAssignAbility 0x007FCE60: the jump at 0x007FCE99, `XOR AL,AL` at 0x007FCF44]
    #[test]
    fn an_ability_assigned_with_no_module_is_not_handled() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let tree = SharedTree::default();
        tree.lock().full_screens.show_only(Screen::LevelUp);
        let mut world = paragon_core::world::World::default();
        let module = world.module();
        world.destroy(module);
        let cache = crate::scripting::ScriptCache::default();
        for name in ["GUICharGen.CharGenAssignAbility", "GUILevelUp.CharGenAssignAbility"] {
            let handled = levelup_message(
                name,
                "3 12 0",
                &[3, 12, 0],
                &tree,
                &mut world,
                &install,
                &cache,
                &Talks::default(),
            );
            assert!(!handled, "{name}");
        }
    }

    #[test]
    fn inherited_levelup_assign_attribute_auto_level_up_and_reset_are_handled() {
        let dir = std::env::temp_dir().join(format!("paragon-levelup-base-{}", std::process::id()));
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        let tree = SharedTree::default();
        tree.lock().full_screens.show_only(Screen::LevelUp);
        let mut world = paragon_core::world::World::default();
        world
            .ecs_mut()
            .insert_resource(crate::save::savewrite::HeroFolder(Some("PriorHero".into())));
        let cache = crate::scripting::ScriptCache::default();
        let talks = Talks::default();

        assert!(levelup_message(
            "GUILevelUp.CharGenAssignAttribute",
            "3 1 2",
            &[3, 1, 2],
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        assert!(levelup_message(
            "GUICharGen.AutoLevelUp",
            "3",
            &[3],
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        assert!(levelup_message(
            "GUILevelUp.Reset",
            "",
            &[],
            &tree,
            &mut world,
            &install,
            &cache,
            &talks,
        ));
        assert_eq!(world.ecs().resource::<crate::save::savewrite::HeroFolder>().0, None);
    }
}
