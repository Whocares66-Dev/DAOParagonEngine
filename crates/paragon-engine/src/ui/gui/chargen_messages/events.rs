use super::CharGenState;
use super::appearance::{Looks, appearance_sliders, make_appearance_head};
use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use paragon_core::game_modes::chargen::gui_char_gen_base::{
    AssignAbility, AssignAttribute, CharGenEndStep, Select, SelectStep,
};
use paragon_core::game_modes::chargen::gui_paperdoll::PortraitRecord;
use paragon_core::game_modes::chargen::sound_set_messages;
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
                    state.report_error(format!("event {kind}: {e}"));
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
                if rebuilt {
                    sound_set_messages::refresh_paper_voice(world, &mut state.paper_voice);
                } else {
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
        && !state.seeded_head
        && !tree.appearance.sliders.is_empty()
        && no_slider_writes
        && state.sliders_for == Some((looks, 0.0))
        && same_head
    {
        return;
    }
    appearance_sliders(state, looks, tree, install, talks);
}

/// The appearance page's portrait sliders by id, as `CharGenStartAppearanceScene` (0x00739D20) adds them to group 8 (50
/// to 57): Look Up / Down, Turn Left / Right, Camera Distance, Move Left / Right, Move Up / Down, Background and
/// Expression, each over one float of the paper creature's portrait record.
const LOOK_UP_DOWN: u8 = 0x32;
const TURN_LEFT_RIGHT: u8 = 0x33;
const CAMERA_DISTANCE: u8 = 0x34;
const MOVE_LEFT_RIGHT: u8 = 0x35;
const MOVE_UP_DOWN: u8 = 0x36;
const BACKGROUND: u8 = 0x38;
const EXPRESSION: u8 = 0x39;

/// The paper creature's portrait record (its +0x598) as the appearance page stands: the Default row's values the
/// scene's start copied into it (0x00739D20, `paper_default`) under each portrait slider the movie has moved since
/// (the setters 0x007FF310 to 0x007FF4E0, `paper_moves`), which is the pose the studio draws its portrait by. Each
/// float is the one its slider's getter reads back (0x007FE900 to 0x007FE9C0, `Pose::slider_value`); the backdrop is
/// the float the Background slider was set to (`SetPortraitBackground` 0x007FF450 stores its argument), which the pose
/// holds rounded.
fn paper_creature_record(install: &paragon_assets::Index, tree: &Tree) -> PortraitRecord {
    let moves = paragon_core::gui::portrait::paper_moves(tree);
    let mut pose = crate::ui::portrait::paper_default(install);
    pose.apply_moves(&moves);
    let held = |slider: u8| pose.slider_value(slider).unwrap_or_default();
    PortraitRecord {
        pitch: held(LOOK_UP_DOWN),
        yaw: held(TURN_LEFT_RIGHT),
        distance: held(CAMERA_DISTANCE),
        move_h: held(MOVE_LEFT_RIGHT),
        move_v: held(MOVE_UP_DOWN),
        background: moves
            .iter()
            .find(|(slider, _)| *slider == BACKGROUND)
            .map_or_else(|| held(BACKGROUND), |&(_, set)| set),
        expression: held(EXPRESSION),
    }
}

/// Part of `GUIPaperdoll::SavePortraitSettingsToPlayerChar` (0x007FECF0): the paper creature's record, all seven
/// floats, written for the player. The exe writes them into the player's struct of the client's save game (each under
/// `HasField`, and the struct has all seven), from where each of the hero's portrait updates copies them onto the hero
/// (`CCCreature::ApplySavedPortraitSettings` 0x006ADA50); the hero's record is the one kept here, so it takes them at
/// once. The backdrop is among them: the paper creature's replaces whatever an earlier Background set left the hero
/// (`SetPortraitBackground` 0x007FF450), as after the appearance scene is begun over, which resets the paper creature's
/// record alone (0x00739D20). With no hero creature nothing is written.
fn save_paper_portrait(world: &mut paragon_core::world::World, install: &paragon_assets::Index, tree: &Tree) -> bool {
    let hero = world.hero();
    world.set_portrait_record(hero, paper_creature_record(install, tree))
}

/// Apply the character chosen by OtherImportScene (0x007BB3A0). Reopen the listed file
/// once for both the selections and the embedded head, then release the tree before running scripts.
pub(super) fn update_seeded(
    index: u32,
    folder: Option<&std::path::Path>,
    state: &mut CharGenState,
    shared: &SharedTree,
    world: &mut paragon_core::world::World,
    install: &paragon_assets::Index,
    cache: &crate::scripting::ScriptCache,
    talks: &Talks,
) -> bool {
    use paragon_core::game_modes::chargen::gui_paperdoll as paper;
    use paragon_data::seeded_characters;
    let hero = world.hero();
    let mut character = (Vec::new(), String::new());
    let update = {
        let tree = shared.lock();
        let creature = (tree.front_end == 1 && world.creature(hero).is_some()).then_some(hero);
        paper::handle_message_update_paper_doll_from_seeded_character(&tree.paperdoll.seeded, index, creature, |name| {
            let bytes = seeded_characters::bytes(folder, name)?;
            let (fields, preset) = seeded_characters::read(&bytes, name)?;
            character = (bytes, preset);
            Some(fields)
        })
    };
    let Some(update) = update else { return false };
    for choice in update.selects {
        select(choice, state, shared, world, install, cache, talks);
    }
    let looks = Looks::of_hero(world);
    let mut tree = shared.lock();
    super::appearance::build_sliders(state, looks, &mut tree, install, talks, Some(character));
    if let Some(portrait) = update.portrait {
        // The seven setters (0x007BB68B to 0x007BB7BD), the Background's writing the hero's backdrop as it goes
        // (`SetPortraitBackground` 0x007FF450 at 0x007BB78A), then the paper creature's record saved for the player
        // (`SavePortraitSettingsToPlayerChar` 0x007FECF0 at 0x007BB7C4), which the hero takes: all seven are the
        // hero's, the backdrop among them.
        tree.set_seeded_portrait(portrait);
        world.set_portrait_record(hero, portrait);
    }
    let mut morphs = world
        .ecs_mut()
        .get_resource_or_init::<crate::creature::character::HeroMorphs>();
    make_appearance_head(state, looks, &mut tree, install, talks, &mut morphs);
    true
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
        // message's creature, int 0 the mode. The stage follows the hero's look, while the preview
        // keeps its own copy of the voice.
        "GUICharGen.CharGenStart" => {
            use paragon_core::game_modes::chargen::gui_char_gen::CharGenStartStep;

            let creature = tokens.first().and_then(|t| t.parse::<u32>().ok()).unwrap_or(0);
            let mode = tokens.get(1).and_then(|t| t.parse::<i32>().ok()).unwrap_or(0);
            drop(tree);
            state.movie_started |= mode == 0;
            for step in paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_start_message(
                world, creature, mode, true,
            ) {
                match step {
                    CharGenStartStep::RefreshSourceCreature => {
                        sound_set_messages::refresh_paper_voice(world, &mut state.paper_voice);
                    }
                    CharGenStartStep::DeliverNow(event) => {
                        let module = event.creator;
                        if let Err(e) =
                            crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None)
                        {
                            state.report_error(format!("event 44: {e}"));
                        }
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
                state.report_error(format!("event {kind}: {e}"));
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
                state.report_error(format!("event {kind}: {e}"));
            }
        }
        // `CharGenSelectAppearanceAndSoundSet <creature> 0 <sound set>` (0x00736E10,
        // `handle_message_char_gen_select_appearance_and_sound_set`): SELECT_SOUNDSET at once on the module, object 0
        // the message's creature, string 0 the set; then the screen's paperdoll (always there) saves the portrait and
        // commits the head (`CommitHeadMorph` 0x00803000 at 0x00736EDA): the paper creature is the hero's figure
        // (stage.rs) and the paperdoll's hero the world's. The portrait's save (0x007FECF0 at 0x00736ECF) writes the
        // player's struct of the save game the client holds from the new game's start, which the hero's portrait then
        // takes: here the hero's own record ([`save_paper_portrait`]).
        "GUICharGen.CharGenSelectAppearanceAndSoundSet" => {
            drop(tree);
            let message = paragon_core::game_modes::chargen::gui_char_gen::SelectAppearanceAndSoundSet::parse(tokens);
            let steps = paragon_core::game_modes::chargen::gui_char_gen::handle_message_char_gen_select_appearance_and_sound_set(
                world, &message, true,
            );
            for step in steps {
                match step {
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::DeliverNow(event) => {
                        let (kind, module) = (event.kind, event.creator);
                        if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, *event, None) {
                            state.report_error(format!("event {kind}: {e}"));
                        }
                    }
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::SavePortraitSettingsToPlayerChar => {
                        save_paper_portrait(world, install, &shared.lock());
                    }
                    paragon_core::game_modes::chargen::gui_char_gen::AppearanceAndSoundSetStep::CommitHeadMorph => {
                        let hero = world.hero();
                        let hero = world.get(hero).map(|_| hero);
                        let looks = Looks::of_hero(world);
                        let mut morphs = world
                            .ecs_mut()
                            .remove_resource::<crate::creature::character::HeroMorphs>()
                            .unwrap_or_default();
                        crate::scripting::with_world_functions(world, install, cache, Some(talks), |f| {
                            let mut saved = Vec::new();
                            if paragon_core::game_modes::chargen::gui_paperdoll::commit_head_morph(
                                &mut f.game,
                                hero.is_some(),
                                || {
                                    make_appearance_head(state, looks, &mut shared.lock(), install, talks, &mut morphs);
                                    state.head_for_commit(&morphs)
                                },
                                Some(&mut saved),
                                hero,
                            ) {
                                morphs.set_saved_morph(saved);
                            } else {
                                state.report_error("could not commit the selected head".to_owned());
                            }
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
                            state.report_error(format!("event 49: {e}"));
                        }
                    }
                    SelectNameStep::SetHero(hero) => {
                        let data = crate::scripting::install_data::InstallData::new(install, Some(talks));
                        paragon_core::game::party::names::set_hero(world, &data, hero);
                    }
                }
            }
        }

        // `AutoLevelUp <creature>` (`GUICharGenBase::HandleMessage(AutoLevelUpMessage)`, 0x007FCF60):
        // delivers `EVENT_TYPE_CHARGEN_AUTOLEVEL` (56) synchronously on the module.
        "GUICharGen.AutoLevelUp" => {
            drop(tree);
            let Some(creature) = tokens.first().and_then(|t| t.parse::<u32>().ok()) else {
                return true;
            };
            let module = world.module();
            let event = paragon_core::game_modes::chargen::gui_char_gen_base::handle_message_auto_level_up_message(
                module, creature,
            );
            let kind = event.kind;
            if let Err(e) = crate::scripting::event_now_with(world, install, cache, Some(talks), module, event, None) {
                state.report_error(format!("event {kind}: {e}"));
            }
        }
        // `Reset` (`GUICharGenBase::HandleMessage(ResetMessage)`, 0x007FC540): resets the current save game state.
        "GUICharGen.Reset" => {
            drop(tree);
            crate::ui::gui::screen_messages::reset_save_game(world);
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
            if let Err(e) =
                crate::scripting::chargen::end_character(world, install, cache, Some(talks), &end, true, host)
            {
                state.report_error(format!("end: {e}"));
            }
            sound_set_messages::release_paper_voice(world, &mut state.paper_voice);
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
    fn seeded_character_runs_the_campaign_selects_and_keeps_the_embedded_head_and_portrait() {
        use crate::creature::character::HeroMorphs;
        use crate::scripting::{ScriptCache, chargen, refresh_script_host_now, world_of_campaign};
        use paragon_core::world::properties::PropertyValue;
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec as F, Writer};

        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = world_of_campaign(&crate::test_support::game().unwrap(), &install);
        let cache = ScriptCache::default();
        world
            .ecs_mut()
            .insert_resource(crate::world::level::Install(install.clone()));
        world.ecs_mut().insert_resource(cache.clone());
        refresh_script_host_now(world.ecs_mut());
        let talks = Talks::default();
        let mut state = CharGenState::default();
        let shared = SharedTree::default();
        shared.lock().front_end = 1;
        let hero = world.hero();
        chargen::chargen_event(
            &mut world,
            &install,
            &cache,
            Some(&talks),
            paragon_core::game_modes::chargen::CHARGEN_START,
            vec![0],
            vec![],
        )
        .unwrap();

        let mut w = Writer::new("CHAR", "V0.1");
        let head = w.add_template("MOP ", &[F::typed(23000, Type::String, LIST)]);
        let appearance = w.add_template(
            "APPR",
            &[
                F::scalar(0x3D0F6, Type::U8),
                F::scalar(0x3D0F7, Type::S32),
                F::scalar(0x3D0F8, Type::S32),
                F::scalar(0x3D0F9, Type::S32),
                F::typed(0x3D100, Type::F32, LIST),
            ],
        );
        let top = w.root(
            "TOP ",
            &[F::of_struct(0x3D0F4, head, 0), F::of_struct(0x3D0F5, appearance, 0)],
        );
        let app = w.child(top, 0x3D0F5);
        w.u8(app, 0x3D0F6, 2);
        w.i32(app, 0x3D0F7, 2);
        w.i32(app, 0x3D0F8, 2);
        w.i32(app, 0x3D0F9, 4);
        w.floats(app, 0x3D100, &[-2.0, 8.0, 0.55, -0.01, 0.04, 3.0, 0.1]);
        w.strings(w.child(top, 0x3D0F4), 23000, &["custom_face"]);
        let dir = std::env::temp_dir().join(format!("paragon-seeded-select-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hero.chr"), w.save()).unwrap();
        paragon_data::seeded_characters::load(&mut shared.lock(), Some(&dir));
        assert!(update_seeded(
            0,
            Some(&dir),
            &mut state,
            &shared,
            &mut world,
            &install,
            &cache,
            &talks
        ));
        std::fs::remove_dir_all(dir).unwrap();
        let hero_data = world.creature(hero).unwrap();
        assert_eq!((hero_data.identity.gender, hero_data.identity.race), (2, 2));
        assert_eq!(world.property(hero, 27, PropertyValue::Base), 2.0);
        assert_eq!(world.property(hero, 37, PropertyValue::Base), 4.0);
        assert_eq!(hero_data.portrait_background, Some(3.0));
        // The listed record, all seven, is the hero's (`SavePortraitSettingsToPlayerChar` 0x007FECF0 at 0x007BB7C4).
        assert_eq!(
            world.portrait_record(hero),
            Some(PortraitRecord {
                pitch: -2.0,
                yaw: 8.0,
                distance: 0.55,
                move_h: -0.01,
                move_v: 0.04,
                background: 3.0,
                expression: 0.1,
            })
        );
        let morphs = world.ecs().resource::<HeroMorphs>();
        let head = morphs.made_head_morph(&morphs.made_head().unwrap()).unwrap();
        assert_eq!(head.parts[0], "custom_face");
        assert!(super::super::chargen_message(
            "GUICharGen.CharGenStartAppearanceScene 1 1",
            &mut state,
            &shared,
            &mut world,
            &install,
            &cache,
            &talks
        ));
        assert!(state.seeded_head);
        assert!(world.ecs().resource::<HeroMorphs>().made_head().is_some());
        assert!(paragon_core::gui::portrait::paper_moves(&shared.lock()).contains(&(0x35, -0.01)));
    }

    /// Fixture: an install with no file, so the portraits table has no row and the Default row's values are the
    /// shipped ones ([`Pose::DEFAULT`](paragon_core::gui::portrait::Pose::DEFAULT)), with its folder to remove.
    fn empty_install(test: &str) -> (paragon_assets::Index, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("paragon_chargen_{test}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).expect("empty index");
        (install, dir)
    }

    /// Fixture: the paper creature's record as the appearance scene's start copies it from the Default row.
    const BEGUN: PortraitRecord = {
        let row = paragon_core::gui::portrait::Pose::DEFAULT;
        PortraitRecord {
            pitch: row.pitch,
            yaw: row.rotation,
            distance: row.distance,
            move_h: row.x,
            move_v: row.z,
            background: row.tint as f32,
            expression: row.expression,
        }
    };

    /// Fixture: a record whose seven floats all differ from the Default row's, the backdrop with a fraction.
    const CHOSEN: PortraitRecord = PortraitRecord {
        pitch: -3.5,
        yaw: 15.0,
        distance: 0.65,
        move_h: 0.01,
        move_v: 0.04,
        background: 2.75,
        expression: 0.25,
    };

    /// A tree whose appearance page holds the seven portrait sliders as the scene's start makes them.
    fn portrait_page(install: &paragon_assets::Index) -> Tree {
        let begun = crate::ui::portrait::paper_default(install);
        let mut tree = Tree {
            front_end: 1,
            ..Tree::default()
        };
        for id in [
            LOOK_UP_DOWN,
            TURN_LEFT_RIGHT,
            CAMERA_DISTANCE,
            MOVE_LEFT_RIGHT,
            MOVE_UP_DOWN,
            BACKGROUND,
            EXPRESSION,
        ] {
            let value = begun.slider_value(id).expect("a portrait slider");
            tree.appearance.sliders.push(Slider {
                id,
                group: 8,
                name: String::new(),
                stored: value,
                value,
                min: -100.0,
                max: 100.0,
                integral: false,
            });
        }
        tree
    }

    /// The movie's sets of the seven portrait sliders of [`portrait_page`] to `record`.
    fn move_sliders(tree: &mut Tree, record: PortraitRecord) {
        for (at, value) in record.to_list().into_iter().enumerate() {
            tree.written
                .insert(format!("GUICharGen.AppearanceSliders.{at}.Value"), value.to_string());
        }
    }

    /// The paper creature's portrait record shall be the Default row's values while no portrait slider is moved, and
    /// each moved slider's value after, the backdrop unrounded. [`CharGenStartAppearanceScene` 0x00739D20 copies the
    /// row into the record; the setters 0x007FF310 to 0x007FF4E0 store their argument]
    #[test]
    fn the_paper_creatures_record_is_the_default_rows_under_the_sliders_moved() {
        let (install, dir) = empty_install("paper_record");
        let mut tree = portrait_page(&install);
        assert_eq!(paper_creature_record(&install, &tree), BEGUN);
        move_sliders(&mut tree, CHOSEN);
        assert_eq!(paper_creature_record(&install, &tree), CHOSEN);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// When the appearance page is left, the hero shall hold the paper creature's portrait record, all seven floats,
    /// and its next save shall write them, with no save loaded; a backdrop an earlier Background set left the hero
    /// shall give way to the paper creature's. [`SavePortraitSettingsToPlayerChar` 0x007FECF0 at 0x00736ECF writes
    /// all seven; `ApplySavedPortraitSettings` 0x006ADA50 copies them onto the hero; `SetPortraitBackground`
    /// 0x007FF450 writes the hero's backdrop alone; 0x00739D20 resets the paper creature's record alone]
    #[test]
    fn leaving_the_appearance_page_gives_the_hero_the_paper_creatures_record() {
        use paragon_core::game_modes::chargen::gui_paperdoll::set_portrait_background;
        use paragon_core::world::creature::portrait::saved_portrait;
        use paragon_formats::save::SavedPortrait;

        let (install, dir) = empty_install("paper_save");
        let mut world = paragon_core::world::World::default();
        let hero = world.hero();
        assert!(
            world
                .ecs()
                .get_resource::<crate::save::savegame::LoadedGame>()
                .is_none(),
            "fixture: a new game holds no loaded save"
        );

        // A Background set, then the scene begun over: the page's sliders stand on the Default row again.
        assert!(set_portrait_background(&mut world, 5.0));
        let mut tree = portrait_page(&install);
        assert!(save_paper_portrait(&mut world, &install, &tree));
        assert_eq!(world.portrait_record(hero), Some(BEGUN));

        move_sliders(&mut tree, CHOSEN);
        assert!(save_paper_portrait(&mut world, &install, &tree));
        assert_eq!(world.portrait_record(hero), Some(CHOSEN));
        assert_eq!(
            saved_portrait(&world, hero),
            Some(SavedPortrait {
                pitch: Some(CHOSEN.pitch),
                yaw: Some(CHOSEN.yaw),
                tint: Some(CHOSEN.background),
                expression: Some(CHOSEN.expression),
                distance: Some(CHOSEN.distance),
                position_h: Some(CHOSEN.move_h),
                position_v: Some(CHOSEN.move_v),
            })
        );
        let _ = std::fs::remove_dir_all(dir);
    }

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
