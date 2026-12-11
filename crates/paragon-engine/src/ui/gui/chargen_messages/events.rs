use super::CharGenState;
use super::appearance::{Looks, appearance_sliders, make_appearance_head};
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::{
    AssignAbility, AssignAttribute, CharGenEndStep, Select, SelectStep,
};
use paragon_core::gui::tree::Tree;
use std::sync::MutexGuard;

/// The creation screen's name (`TempCharName`, +0xE8, filed by `GUICharGen`'s constructor 0x0073B460), which the movie
/// writes before it sends `CharGenSelectName`.
const TEMP_CHAR_NAME: &str = "GUICharGen.TempCharName";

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
                use crate::creature::character::HeroMorphs;
                use paragon_core::game_modes::chargen::gui_char_gen::has_saved_player_morph;
                use paragon_core::game_modes::chargen::gui_char_gen::rebuild_paper_creature;
                let creature = shared.lock().chargen_creature.is_some();
                let saved = || {
                    let bytes = world
                        .ecs()
                        .get_resource::<HeroMorphs>()
                        .map_or(&[][..], HeroMorphs::hero_morph_bytes);
                    has_saved_player_morph(Some(bytes))
                };
                let rebuilt = rebuild_paper_creature(true, creature, saved);
                if !rebuilt {
                    debug!("character creation: the paper creature is kept (RebuildPaperCreature 0x007356F0)");
                }
            }
            SelectStep::LoadHeadPreset => {
                load_head_preset(state, world, &mut shared.lock(), install, talks);
            }
        }
    }
}

fn load_head_preset(
    state: &mut CharGenState,
    world: &paragon_core::world::World,
    tree: &mut Tree,
    install: &paragon_assets::Index,
    talks: &Talks,
) {
    state.preset_at = 0.0;
    let looks = Looks::of_hero(world);
    let has_head = world
        .ecs()
        .get_resource::<crate::creature::character::HeroMorphs>()
        .is_some_and(|m| m.made_head().is_some());
    let no_slider_writes = !tree
        .written
        .keys()
        .any(|path| path.starts_with("GUICharGen.AppearanceSliders."));
    let same_head = state
        .head_made
        .as_ref()
        .is_some_and(|(l, p, m)| *l == looks && *p == 0.0 && m.is_empty());
    if has_head
        && !tree.appearance.sliders.is_empty()
        && no_slider_writes
        && state.sliders_for == Some((looks, 0.0))
        && same_head
    {
        return;
    }
    appearance_sliders(state, looks, tree, install, talks);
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
                        let mut morphs = world
                            .ecs_mut()
                            .remove_resource::<crate::creature::character::HeroMorphs>()
                            .unwrap_or_default();
                        crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                            morphs.commit_head_morph(
                                f,
                                hero.is_some(),
                                |morphs| make_appearance_head(state, looks, &mut shared.lock(), install, talks, morphs),
                                hero,
                            );
                        });
                        world.ecs_mut().insert_resource(morphs);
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
        // `CharGenCreature` cleared. The closing movie sends this from FinishScene only when the player chose to
        // finish creation (CharGen.bUserExit), even if the mode has already closed scene 1.
        "GUICharGen.CharGenEnd" => {
            // The message's three words as they are (+4, +8, +0xC), the movie's exit point among them.
            let end = paragon_core::game_modes::chargen::gui_char_gen_base::CharGenEnd::parse(tokens);
            drop(tree);
            // The screen's steps at their turn: the loading mode asked for (`SetGameMode(9, ..)` at 0x007FCB35, only
            // with a module and in mode 0) is the front end left for the game, and the token cleared last (0x007FCD5B).
            // The paperdoll's pictures of the hero (0x007FCD02) are the studio's to write, which has the portrait; the
            // hero's stats file (0x007FCD0D) follows them into the folder they name.
            let mut portrait_due = false;
            let mut stats_due = false;
            let host = |step: &CharGenEndStep| match step {
                CharGenEndStep::SetGameModeLoading => {
                    shared.lock().close_creation();
                }
                CharGenEndStep::UpdateCharacterPortrait => portrait_due = true,
                CharGenEndStep::WriteHeroStatsXml => stats_due = true,
                CharGenEndStep::ClearCharGenCreature => shared.lock().chargen_creature = None,
                _ => {}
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

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::gui::panels::appearance::Slider;

    #[test]
    fn load_head_preset_skips_noop_and_rebuilds_on_slider_write_or_look_change() {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_load_preset_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        let talks = Talks::default();

        let mut world = paragon_core::world::World::default();
        let hero = paragon_core::game::party::player::create_hero(&mut world, |_, _| true).expect("hero");
        world.creature_mut(hero).unwrap().identity.race = 3;
        world.creature_mut(hero).unwrap().identity.gender = 1;
        let looks = Looks::of_hero(&world);

        let mut morphs = crate::creature::character::HeroMorphs::default();
        morphs.make_head(Some((
            paragon_assets::Morph {
                parts: vec!["face".to_owned()],
                tints: Vec::new(),
                meshes: Vec::new(),
                bones: Vec::new(),
                parameters: Vec::new(),
            },
            vec![1, 2, 3],
        )));
        let head_name = morphs.made_head().expect("made head");
        world.ecs_mut().insert_resource(morphs);

        let mut tree = Tree {
            front_end: 1,
            ..Tree::default()
        };
        tree.appearance.sliders.push(Slider {
            id: 0x05,
            group: 1,
            name: "Sentinel".to_owned(),
            stored: 0.0,
            value: 0.0,
            min: -1.0,
            max: 1.0,
            integral: false,
        });
        let mut state = CharGenState {
            morph_config: Some(paragon_assets::MorphConfig::load(b"<morph_config/>")),
            sliders_for: Some((looks, 0.0)),
            head_made: Some((looks, 0.0, Vec::new())),
            ..CharGenState::default()
        };

        // 1. No-op LoadHeadPreset (e.g. Previous -> CharGenSelectGender 3 1 1 1): keeps sliders & head_made intact.
        load_head_preset(&mut state, &world, &mut tree, &install, &talks);
        assert_eq!(state.head_made, Some((looks, 0.0, Vec::new())));
        assert_eq!(tree.appearance.sliders.len(), 1);
        assert_eq!(tree.appearance.sliders[0].name, "Sentinel");
        assert_eq!(
            world
                .ecs()
                .resource::<crate::creature::character::HeroMorphs>()
                .made_head()
                .as_deref(),
            Some(head_name.as_str())
        );

        // 2. If a slider write exists, LoadHeadPreset MUST rebuild sliders and clear head_made.
        tree.written
            .insert("GUICharGen.AppearanceSliders.0.Value".to_owned(), "0.5".to_owned());
        load_head_preset(&mut state, &world, &mut tree, &install, &talks);
        assert_eq!(state.head_made, None);
        assert_eq!(state.sliders_for, Some((looks, 0.0)));
        assert!(tree.written.is_empty());

        // 3. If gender changes, LoadHeadPreset MUST rebuild for the new looks.
        state.head_made = Some((looks, 0.0, Vec::new()));
        world.creature_mut(hero).unwrap().identity.gender = 2;
        let new_looks = Looks::of_hero(&world);
        load_head_preset(&mut state, &world, &mut tree, &install, &talks);
        assert_eq!(state.head_made, None);
        assert_eq!(state.sliders_for, Some((new_looks, 0.0)));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
