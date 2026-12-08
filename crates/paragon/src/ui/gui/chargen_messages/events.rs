use super::CharGenState;
use super::appearance::{Looks, appearance_sliders, make_appearance_head};
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::{AssignAbility, AssignAttribute, Select, SelectStep};
use paragon_core::gui::tree::Tree;
use std::sync::MutexGuard;

/// The creation screen's name (`TempCharName`, +0xE8, filed by `GUICharGen`'s constructor 0x0073B460), which the movie
/// writes before it sends `CharGenSelectName`.
const TEMP_CHAR_NAME: &str = "GUICharGen.TempCharName";

/// The tree's `front_end` once creation is over and the game is under way (tree.rs): what the loading mode creation's
/// end asks for (`SetGameMode(9, ..)` at 0x007FCB35, in `HandleMessage_CharGenEndMessage` 0x007FCA90) leaves the front
/// end in.
const FRONT_END_GAME: u8 = 2;

pub(super) fn select(
    select: Select,
    state: &mut CharGenState,
    shared: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) {
    // CharGenSelectGender/Race/Class/Specialization/Background `<creature> <old> <new> <update appearance>`
    // (0x00736760, 0x00736860, 0x007369F0, 0x00736B80, 0x00736C80): the steps of `Select::handle_message`. The events
    // run at once on the module with the message's creature as object 0. Then, only where the message's update flag is
    // set, the paper creature is rebuilt (the figure follows the hero, stage.rs) and the head's first preset loaded
    // (the sliders go back to it). Creation's screen always has its paperdoll.

    let module = world.module();
    for step in select.handle_message(module, true) {
        match step {
            SelectStep::DeliverNow(event) => {
                let kind = event.kind;
                if let Err(e) =
                    crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                {
                    warn!("character creation: event {kind}: {e}");
                }
            }
            // `RebuildPaperCreature` (0x007356F0, core's `rebuild_paper_creature`): the screen's creature is the
            // tree's `chargen_creature`, and the save's head for the hero is the morph field a save keeps
            // (`HasSavedPlayerMorph` 0x007FEF20 over `hero_morph_bytes`).
            //
            // Left: the figure is made from the hero's look whenever that look changes (stage.rs, `keep_figure`),
            // not at the calls of `GUIPaperdoll::SetCreature` (0x007BC110). So where the exe keeps the paper
            // creature because the save holds a head, the figure here still takes the choice's look.
            SelectStep::RebuildPaperCreature(_) => {
                use crate::creature::character::hero_morph_bytes;
                use paragon_core::game_modes::chargen::gui_char_gen::has_saved_player_morph;
                use paragon_core::game_modes::chargen::gui_char_gen::rebuild_paper_creature;
                let creature = shared.lock().chargen_creature.is_some();
                let saved = || has_saved_player_morph(Some(hero_morph_bytes().as_slice()));
                let rebuilt = rebuild_paper_creature(true, creature, saved);
                if !rebuilt {
                    debug!("character creation: the paper creature is kept (RebuildPaperCreature 0x007356F0)");
                }
            }
            SelectStep::LoadHeadPreset => {
                state.preset_at = 0.0;
                let looks = Looks::of_hero(world);
                appearance_sliders(state, looks, &mut shared.lock(), install, talks);
            }
        }
    }
}

pub(super) fn event_message(
    name: &str,
    tokens: &[&str],
    state: &mut CharGenState,
    shared: &SharedTree,
    tree: MutexGuard<'_, Tree>,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    match name {
        // The screen's other events, each raised at once on the module with the hero as object 0, as the engine raises
        // them (AIMaster::DeliverNow; DAOLib dev/CHARGEN.md, "The events"): sys_chargen applies each to the hero, whose
        // tokens the pages read back (the attribute page shows `Attributes.<n>.Total` as the assignment changed it, the
        // skills' and the talents' lists come from FindAbilityChains over what the hero has learned). `CharGenStart
        // <creature> <mode>` (0x00736680, core's `handle_message_char_gen_start_message`): CHARGEN_START for the
        // message's creature, int 0 the mode. Creation's screen always has its paperdoll; its refresh of the source
        // creature is the figure's own following of the hero here (stage.rs), so that step has nothing to do.
        "GUICharGen.CharGenStart" => {
            use paragon_core::game_modes::chargen::gui_char_gen::CharGenStartStep;

            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let mode = tokens.get(1).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            drop(tree);
            for step in paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_start_message(
                world, creature, mode, true,
            ) {
                if let CharGenStartStep::DeliverNow(event) = step {
                    let module = event.creator;
                    if let Err(e) =
                        crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                    {
                        warn!("character creation: event 44: {e}");
                    }
                }
            }
        }
        // `CharGenAssignAttribute <creature> <attribute> <points>` (0x007FCD90, `AssignAttribute::handle_message`):
        // ASSIGN_ATTRIBUTES at once on the module, one per change, with the message's creature as object 0; the
        // paperdoll keeps the points for the character file (0x007B70C0).
        "GUICharGen.CharGenAssignAttribute" => {
            drop(tree);
            let assign = AssignAttribute::parse(tokens);
            state.picks.assign_attribute(assign.attribute as u32, assign.points);
            let module = world.module();
            let event = assign.handle_message(module);
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
                warn!("character creation: event {kind}: {e}");
            }
        }
        // `CharGenAssignAbility <creature> <ability> <specialization>` (0x007FCE60, `AssignAbility::handle_message`):
        // ASSIGN_ABILITIES at once on the module with the message's creature as object 0, the ability negative where it
        // is taken back; with no module nothing is raised and the message is not handled. The paperdoll keeps the
        // abilities for the character file (0x007B8900).
        "GUICharGen.CharGenAssignAbility" => {
            drop(tree);
            let assign = AssignAbility::parse(tokens);
            state.picks.assign_ability(assign.ability);
            let module = world.module();
            let Some(event) = assign.handle_message(world) else {
                return false;
            };
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
                warn!("character creation: event {kind}: {e}");
            }
        }
        // `CharGenSelectAppearanceAndSoundSet <creature> 0 <sound set>` (0x00736E10,
        // `handle_message_char_gen_select_appearance_and_sound_set`): SELECT_SOUNDSET at once on the module, object 0
        // the message's creature, string 0 the set; then the screen's paperdoll (always there) saves the portrait and
        // commits the head (`CommitHeadMorph` 0x00803000 at 0x00736EDA): the paper creature is the hero's figure
        // (stage.rs) and the paperdoll's hero the world's. The portrait's save (0x007FECF0) writes the save's hero
        // record, which a game made at creation has none of (a new game lets the `LoadedGame` go, savegame.rs), so it
        // writes nothing.
        "GUICharGen.CharGenSelectAppearanceAndSoundSet" => {
            drop(tree);
            let message = paragon_core::game_modes::chargen::gui_char_gen::SelectAppearanceAndSoundSet::parse(tokens);
            let steps = paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_appearance_and_sound_set(
                world, &message, true,
            );
            for step in steps {
                match step {
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::DeliverNow(event) => {
                        let (kind, target) = (event.kind, event.target);
                        if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), target, *event, None) {
                            warn!("character creation: event {kind}: {e}");
                        }
                    }
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar => {}
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::CommitHeadMorph => {
                        let hero = world.hero();
                        let hero = world.get(hero).map(|_| hero);
                        let looks = Looks::of_hero(world);
                        crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                            crate::creature::character::commit_head_morph(
                                f,
                                hero.is_some(),
                                || make_appearance_head(state, looks, &mut shared.lock(), install, talks),
                                hero,
                            );
                        });
                    }
                }
            }
        }
        // `CharGenSelectName <creature>` (0x00736F00, core's `handle_message_char_gen_select_name_message`): the name
        // the screen keeps (`GUICharGen.TempCharName`, which the movie writes first), "Hero" written back where it is
        // empty; SELECT_NAME for the message's creature; that creature made the party's hero.
        "GUICharGen.CharGenSelectName" => {
            use paragon_core::game_modes::chargen::gui_char_gen::SelectNameStep;

            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let temp = tree.written.get(TEMP_CHAR_NAME).cloned().unwrap_or_default();
            drop(tree);
            for step in paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_name_message(
                world, creature, &temp,
            ) {
                match step {
                    SelectNameStep::WriteTempCharName(name) => {
                        shared.lock().written.insert(TEMP_CHAR_NAME.to_owned(), name);
                    }
                    SelectNameStep::DeliverNow(event) => {
                        let module = event.creator;
                        if let Err(e) =
                            crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                        {
                            warn!("character creation: event 49: {e}");
                        }
                    }
                    SelectNameStep::SetHero(hero) => {
                        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
                        paragon_core::game::party::names::set_hero(world, &data, hero);
                    }
                }
            }
        }

        // `CharGenEnd <creature> 0 <exit point>` (CharGenEndMessage, 0x007FCA90): the end of creation, CHARGEN_END in
        // create mode with the movie's exit point (1 Quick Play, 2 every page), the events due drained, and
        // `CharGenCreature` cleared. Creation's screen is up, with its paperdoll.
        "GUICharGen.CharGenEnd" if tree.front_end == 1 => {
            // The message's three words as they are (+4, +8, +0xC), the movie's exit point among them.
            let end = paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEnd::parse(tokens);
            drop(tree);
            // The screen's steps at their turn: the loading mode asked for (`SetGameMode(9, ..)` at 0x007FCB35, only
            // with a module and in mode 0) is the front end left for the game, and the token cleared last (0x007FCD5B).
            // The paperdoll's pictures of the hero (0x007FCD02) are the studio's to write, which has the portrait; the
            // hero's stats file (0x007FCD0D) follows them into the folder they name.
            let mut portrait_due = false;
            let mut stats_due = false;
            let host = |step: &paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep| {
                let mut tree = shared.lock();
                match step {
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::SetGameModeLoading => {
                        tree.front_end = FRONT_END_GAME;
                    }
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::UpdateCharacterPortrait => {
                        portrait_due = true;
                    }
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::WriteHeroStatsXml => {
                        stats_due = true;
                    }
                    paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEndStep::ClearCharGenCreature => {
                        tree.chargen_creature = None;
                    }
                    _ => {}
                }
            };
            // Every choice was run as it was made: only the end is left.
            match crate::scripting::chargen::end_character(world, install, cache, Some(talks), &end, true, host) {
                Ok(_) => {
                    let looks = Looks::of_hero(world);
                    let class = world.property(
                        world.hero(),
                        paragon_core::game::abilities::gate::CURRENT_CLASS,
                        paragon_core::world::properties::PropertyValue::Total,
                    );
                    info!(
                        "front end: the hero made (race {}, class {class}, background {}, exit {})",
                        looks.race, looks.background, end.exit
                    );
                }
                Err(e) => warn!("front end: {e}"),
            }
            state.character_portrait_due |= portrait_due;
            state.hero_stats_due |= stats_due;
        }

        _ => return false,
    }
    true
}
