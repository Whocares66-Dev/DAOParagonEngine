//! A saved game loaded into the running game: the load asked for, then its routine in the loading mode (the game started
//! over from the save, its area built); the game started over for the start menu; the areas a list swap leaves.

use crate::save::savegame::area_overlay::overlay_area;
use crate::save::savegame::saved_objects::hero_turn;
use crate::save::savegame::world_restore::world_from_save;
use crate::save::savegame::{LoadedGame, SaveTree, open};
use crate::world::area::Area;
use bevy::prelude::*;
use daolib_sys::save::Save;
use paragon_core::world::state::object::ObjectType;
use std::collections::HashMap;
use std::sync::Arc;

/// A saved game loaded into the running game (the remote control's `paragon/load`): the save opened and its load asked
/// for ([`load_opened`]); the loading mode's routine ([`load_routine`]) makes the rest.
#[cfg_attr(not(feature = "remote"), allow(dead_code))]
pub fn load_game(world: &mut bevy::ecs::world::World, name: &str) -> Result<String, String> {
    let save = open(name)?;
    load_opened(world, name, save)
}

/// The module's teardown (`CClientExoApp::UnloadModule` 0x005D6A50, in the load's UnloadModule phase) is core's
/// `World::unload_module`, given the script world made again from the save: the AI events, the group hostility and the
/// GUI's highlights are the old world's and go with it, the random streams and the achievements go on. The app's
/// `SaveGame` (+0x14C), which the unload keeps while a saved game is loading (the loading data's byte +0x68, 0x005D6AE0),
/// is the [`LoadedGame`] below; the start-over, which unloads with no save loading, removes it.
/// [`load_game`] with the save already opened (`SaveGame::LoadFromSlot` first, then the module's load, whose
/// failure `LoadGameFromSlot` 0x005DA500 tells from the save's own): `CClientExoApp::LoadModule` (0x005D95C0), which
/// tests the save's module and asks for the loading mode with a saved game's request (`SetGameMode(9, 1, data)` at
/// 0x005D9A5F). The save is kept for the routine, as the exe's `SaveGame` (+0x14C) holds the tree it read. Answers the
/// area the load arrives in.
pub fn load_opened(world: &mut bevy::ecs::world::World, name: &str, save: Arc<Save>) -> Result<String, String> {
    let game = world.resource::<crate::world::level::GameDir>().0.clone();
    // `LoadModule` (0x005D95C0) with the save's campaign: a module whose file cannot be opened asks for the missing module
    // box, named from the save's add-ins (`SaveGame::LoadAddInNames` 0x00647280 in the options' language), and loads
    // nothing; the world shown stays. Paragon's own saves made with no base save name no campaign (capture.rs) and are of
    // the module Paragon plays.
    let module = &save.campaign.resource;
    if !module.is_empty() && !crate::scripting::module_file_opens(&game, module) {
        let add_ins = paragon_core::gui::load_slot::load_add_in_names(
            save.add_ins.iter().map(|a| (a.uid.as_str(), a.names.as_slice())),
            &daolib_sys::language(),
        );
        world
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .interface
            .module_missing(module, Some(&add_ins));
        return Err(format!("save {name}: its module {module} cannot be opened"));
    }
    let area = save.campaign.entry_area.clone();
    world.insert_resource(PendingLoad(Some(LoadedGame {
        name: name.to_owned(),
        save,
    })));
    world.resource_mut::<crate::scripting::ScriptWorld>().0.ask_game_load();
    Ok(area)
}

/// The saved game read and waiting for the loading mode's routine ([`load_routine`]).
#[derive(Resource, Default)]
pub struct PendingLoad(pub Option<LoadedGame>);

/// The saved game's load (`GameModeLoading::UpdateGameLoad` 0x006C76F0, kind 2), in the loading mode the controller
/// entered for the request: what is shown let go, the world made again from the save with the controller and the loading
/// mode kept (step 3's `UnloadModule` at 0x006C78CB, steps 5 to 0x10), and its area built as the first was (its level,
/// walk grid, objects and the hero: steps 0x11 to 0x17, which end in the area's load steps). A load that cannot be made
/// fails to the front end (`FailLoad` 0x006C5A60).
pub fn load_routine(world: &mut bevy::ecs::world::World) {
    let kind = world
        .resource::<crate::scripting::ScriptWorld>()
        .0
        .interface
        .loading_kind;
    if kind == paragon_core::gui::mode_effects::LoadKind::NewGame as i32 {
        new_game_routine(world);
        return;
    }
    let Some(loaded) = world.get_resource_mut::<PendingLoad>().and_then(|mut p| p.0.take()) else {
        let w = &mut world.resource_mut::<crate::scripting::ScriptWorld>().0;
        let failure = w.fail_load(paragon_core::gui::mode_effects::FAIL_BAD_SAVE);
        error!("load: no save read for the loading mode ({:?})", failure.reason);
        return;
    };
    #[cfg(feature = "remote")]
    let gate = crate::remote::status::LoadGate::open(world);
    let name = loaded.name.clone();
    if let Err(e) = start_from_save(world, loaded) {
        let failure = world
            .resource_mut::<crate::scripting::ScriptWorld>()
            .0
            .fail_load(paragon_core::gui::mode_effects::FAIL_LOAD_AREA);
        error!("load {name}: {e} ({:?})", failure.reason);
    } else {
        info!("loaded {name}");
    }
    #[cfg(feature = "remote")]
    if let Some(gate) = gate {
        gate.close(world);
    }
}

/// A new game's module load (`UpdateGameLoad` 0x006C76F0 for kind 8, the save's steps passed by), from the start menu's
/// New Game, whose stage (char_stage, the module's first area) the start-over already built with nothing told to it: the
/// play time reset (step 1, `ResetPlayTime` at 0x006C7892), the module's load events, MODULE_START among them (step 8,
/// `CCModule::Load` 0x00605430), the hero's ENTER to the module (step 0xB, `CCPlayer::LoadFromSavegame` 0x0069DBB0), the
/// party placed in the area (step 0x15, `PlaceParty` 0x006C73C0), then the area's load steps asked for (step 0x17), which
/// end the load. A hero not made fails the load (`FailLoad(0x23)`).
fn new_game_routine(world: &mut bevy::ecs::world::World) {
    use crate::world::level::module_events::{ModuleLoaded, send_module_events};
    let install = world.resource::<crate::world::level::Install>().0.clone();
    let talks = world.resource::<crate::conversation::dialogue::talks::Talks>().clone();
    let area = world.resource::<crate::world::level::ShownArea>().0;
    {
        let mut module = world.resource_mut::<ModuleLoaded>();
        module.held = false;
        module.sent = true;
    }
    let entered = world.resource_scope(|world, mut script: Mut<crate::scripting::ScriptWorld>| {
        let mut cache = world.resource_mut::<crate::scripting::ScriptCache>();
        let w = &mut script.0;
        w.reset_play_time(); // step 1, CALL at 0x006C7892
        send_module_events(w, false, &install, &mut cache, Some(&talks)); // step 8, CALL 0x00605430 at 0x006C7B83
        if !paragon_core::game::party::player::load_from_savegame(w) {
            // step 0xB, CALL 0x0069DBB0 at 0x006C7F2B
            let failure = w.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER);
            warn!(
                "new game: the party's hero is not made ({})",
                failure.reason.unwrap_or_default()
            );
            return false;
        }
        let Some(area) = area else {
            let failure = w.fail_load(paragon_core::gui::mode_effects::FAIL_LOAD_AREA);
            warn!("new game: no area to arrive in ({:?})", failure.reason);
            return false;
        };
        let fade = w.begin_area_load_steps(); // step 0x17
        w.place_party_after_load(area, |w| {
            paragon_core::world::area::arrive(w, area);
        }); // step 0x15
        paragon_core::world::area::area_load_steps(w, false, &mut |w, area, special| {
            crate::scripting::with_world_functions(w, &install, &mut cache, Some(&talks), |f| {
                f.run_event_script(area, special); // CALL 0x0067F180 at 0x0067F275
            });
        });
        fade
    });
    if entered {
        world.write_message(crate::camera::CameraTarget::Entered);
    }
    info!("new game: the module loaded");
}

/// The routine's work: the game started over from `loaded` and its area built.
fn start_from_save(world: &mut bevy::ecs::world::World, loaded: LoadedGame) -> Result<(), String> {
    use crate::world::level::{
        AreaToShow, GameDir, Install, LevelBounds, LevelName, LevelRoot, ModuleLoaded, Player, StartAt,
    };
    let install = world.resource::<Install>().0.clone();
    let game = world.resource::<GameDir>().0.clone();
    let LoadedGame { name, save } = loaded;
    let mut area = Area::read(&install, &save.campaign.entry_area)?;
    // The creatures the graphics detail chooses (CCArea::ReadCreatureList 0x00683820, ClientOptions +0x4F0; #438).
    let detail = world
        .resource::<crate::scripting::ScriptWorld>()
        .0
        .interface
        .graphics_detail_level;
    if let Some(saved) = crate::save::savegame::read_area(&save, &area.tag) {
        overlay_area(&mut area, &saved, detail);
    } else {
        area.select_creatures(detail);
    }
    // The conversations asked and waiting go with the world (#245: Jowan's wake-up, asked in the mage origin's tower
    // behind its opening cutscene, was taken in Flemeth's hut once the save was loaded, its owner's id another object's
    // there); the conversation and the cut that were playing were left by their modes' leaves before the loading mode was
    // entered (`GameModeController::SwitchMode` 0x00641D30), so a line's cut is all that can remain.
    crate::conversation::dialogue::open_conversation::let_go_requests(world);
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("load: the line's cut: {e}");
    }
    let roots: Vec<Entity> = world.query_filtered::<Entity, With<LevelRoot>>().iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let heroes: Vec<Entity> = world.query_filtered::<Entity, With<Player>>().iter(world).collect();
    for hero in heroes {
        world.despawn(hero);
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    let frame_clock = world.resource::<Time<crate::frame::Frame>>().elapsed_secs_f64();
    let talks = world.resource::<crate::conversation::dialogue::talks::Talks>().clone();
    let script = world_from_save(&game, &install, &talks, &save, now, Some(frame_clock));
    // The random streams and the achievements are the process's, not the save's: the unload carries them over.
    world
        .resource_mut::<crate::scripting::ScriptWorld>()
        .0
        .unload_module(script); // CALL 0x005D6A50 at 0x006C78CB
    // The HUD's selection is not the save's, and a load does not clear it: the engine's target (`g_selectedTarget`) is written
    // by `GameModeExplore::SelectTarget` 0x0070D030 alone, so it lives on across a load and is looked up afresh
    // (`GetObjectById`), as `drop_stale_selection` (hud.rs) does.
    world.insert_resource(crate::world::level::ShownArea::default());
    world.insert_resource(ModuleLoaded {
        sent: false,
        held: false,
    });
    let h = &save.hero;
    let turn = hero_turn(h.orientation);
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(StartAt(Some(Vec2::new(h.position[0], h.position[1])), Some(turn)));
    // The game loaded is played through its explore camera, behind the hero (#180): a load into the level viewer's
    // free camera left it where the viewer had it, over the level's middle.
    world.resource_mut::<crate::camera::GameCamera>().set_on(true);
    world.insert_resource(AreaToShow(Some(area)));
    world.insert_resource(SaveTree::of(save.clone()));
    // The rows the hero and the pool were saved looping, played when each is drawn (#571); the last game's go with it.
    world.insert_resource(crate::scripting::performer::play_rows::LoopingRows::of_party(&save));
    // The list in memory goes with the game it was built for.
    world.insert_resource(crate::world::area::KeptAreas::default());
    world.insert_resource(crate::world::area::Fixtures::default());
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // the save's own folder is the game's (0x006460E0)
    world.insert_resource(LoadedGame { name, save });
    type Step = (&'static str, fn(&mut bevy::ecs::world::World) -> Result<(), String>);
    let steps: [Step; 4] = [
        ("level", |w| {
            w.run_system_cached(crate::world::level::spawn_level)
                .map_err(|e| e.to_string())
        }),
        ("walk grid", |w| {
            w.run_system_cached(crate::movement::walk::grid_overlay::read_grid)
                .map_err(|e| e.to_string())
        }),
        ("area", |w| {
            w.run_system_cached(crate::world::level::spawn_area)
                .map_err(|e| e.to_string())
        }),
        ("character", |w| {
            if std::env::var_os("PARAGON_NO_CHARACTER").is_some() {
                return Ok(());
            }
            w.run_system_cached(crate::world::level::spawn_character)
                .map_err(|e| e.to_string())
        }),
    ];
    for (what, step) in steps {
        step(world).map_err(|e| format!("load: {what}: {e}"))?;
    }
    Ok(())
}

/// Back to the start menu (the Escape menu's Quit, `ExitToStartMenuMessage`; creation's own exit): the game let go as a
/// load lets it go, the script world made again as a new game's (the campaign's, the hero default_player's), and the stage
/// the menu and creation are over built again, its module's events held until New Game (the engine unloads the module and
/// goes to the pregame mode, which shows the start menu; DAOLib dev/GUI.md).
#[cfg(feature = "gui")]
pub fn start_over(world: &mut bevy::ecs::world::World) -> Result<(), String> {
    use crate::world::level::{
        AreaToShow, GameDir, Install, LevelBounds, LevelName, LevelRoot, ModuleLoaded, Paperdoll, Player, StartAt,
    };
    let install = world.resource::<Install>().0.clone();
    let game = world.resource::<GameDir>().0.clone();
    let area = Area::read(&install, "char_stage")?;
    world.resource_scope(
        |world, mut dialogue: Mut<crate::conversation::dialogue::open_conversation::Dialogue>| {
            dialogue.stop(world);
        },
    );
    crate::conversation::dialogue::open_conversation::let_go_requests(world);
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("start menu: the line's cut: {e}");
    }
    world.resource_mut::<crate::conversation::cutscene::Cutscenes>().playing = None;
    let gone: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<LevelRoot>, With<Player>, With<Paperdoll>)>>()
        .iter(world)
        .collect();
    for entity in gone {
        // A figure may be under a root let go before it.
        if let Ok(e) = world.get_entity_mut(entity) {
            e.despawn();
        }
    }
    let fresh = crate::scripting::world_of_campaign(&game, &install);
    // A new game goes on with the process's random streams and the profile's achievements: the unload carries them over.
    world
        .resource_mut::<crate::scripting::ScriptWorld>()
        .0
        .unload_module(fresh); // CALL 0x005D6A50 at 0x0064CB9F (the pregame mode's enter) and 0x006C5B2D (a failed load)
    // The old hero's head goes with it: the morph a loaded save held and the one creation made belong to the hero the
    // teardown lets go, not to the new game's default_player (else creation's paperdoll after New Game wore the old hero's
    // face, #301).
    crate::creature::character::embed_morph(Vec::new());
    world.insert_resource(crate::world::level::ShownArea::default());
    world.insert_resource(ModuleLoaded {
        held: true,
        ..Default::default()
    });
    world.remove_resource::<LoadedGame>();
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // a new game has no hero folder (0x006460E0)
    world.insert_resource(SaveTree::default());
    world.insert_resource(crate::scripting::performer::play_rows::LoopingRows::default());
    // The list in memory goes with the game it was built for.
    world.insert_resource(crate::world::area::KeptAreas::default());
    world.insert_resource(crate::world::area::Fixtures::default());
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(StartAt::default());
    world.insert_resource(AreaToShow(Some(area)));
    type Step = (&'static str, fn(&mut bevy::ecs::world::World) -> Result<(), String>);
    let steps: [Step; 4] = [
        ("level", |w| {
            w.run_system_cached(crate::world::level::spawn_level)
                .map_err(|e| e.to_string())
        }),
        ("walk grid", |w| {
            w.run_system_cached(crate::movement::walk::grid_overlay::read_grid)
                .map_err(|e| e.to_string())
        }),
        ("area", |w| {
            w.run_system_cached(crate::world::level::spawn_area)
                .map_err(|e| e.to_string())
        }),
        ("character", |w| {
            w.run_system_cached(crate::world::level::spawn_character)
                .map_err(|e| e.to_string())
        }),
    ];
    for (what, step) in steps {
        step(world).map_err(|e| format!("start menu: {what}: {e}"))?;
    }
    Ok(())
}

/// Areas written into the save tree and let go, as a swap to another list does to every area of the list it leaves
/// (`UpdateAreaListSwap` 0x006C8800: step 3 `CSAreaList::PrepareSaveStructs`, step 4 `WriteNextAreaToSave` one area a frame,
/// each `CCArea::WriteToSave` 0x00683C80; then step 5 `CCModule::DropAreaList`, whose `CSAreaList::~CSAreaList` 0x006FBEE0
/// destroys each area with its contents: core's `drop_area_list`). The area shown gives its audio from the audio host, another
/// area of the list its load's audio; the rooms seen are each area's own. Answers the tags written.
pub fn leave_areas(world: &mut bevy::ecs::world::World, areas: &[u32]) -> Vec<String> {
    // The shown area's audio is taken while the areas kept still name its sound objects.
    let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
    let shown_audio = crate::save::capture::audio_state::AudioNow::of(world);
    // Each creature's looping animation, its body's next row, as `CCArea::WriteToSave` writes it with the creature
    // (`CCObject::SaveToStruct` 0x00697EE0, 0x00697FB2): a creature seated in an area left sits when it comes back
    // (#571).
    let looping = crate::save::capture::object_records::LoopingNow::of(world);
    let mut fixtures = world
        .remove_resource::<crate::world::area::Fixtures>()
        .unwrap_or_default();
    let mut kept = world
        .remove_resource::<crate::world::area::KeptAreas>()
        .unwrap_or_default();
    let kept_audio: HashMap<u32, crate::save::capture::audio_state::AudioNow> = kept
        .0
        .iter()
        .filter(|(id, _)| Some(**id) != shown && areas.contains(id))
        .map(|(id, k)| (*id, crate::save::capture::audio_state::AudioNow::of_kept(world, k)))
        .collect();
    let mut tree = world.remove_resource::<SaveTree>().unwrap_or_default();
    let mut left = Vec::new();
    let gone = {
        let mut script = world.resource_mut::<crate::scripting::ScriptWorld>();
        let w = &mut script.0;
        for &area in areas {
            let Some(tag) = w
                .get(area)
                .filter(|a| a.kind == ObjectType::Area)
                .map(|a| a.tag.clone())
            else {
                continue;
            };
            let Some(mut saved) = crate::save::capture::area_record::area_of(w, area, &fixtures, &|_, _| None) else {
                continue;
            };
            if !saved.whole
                && let Some(before) = tree.area(&tag)
            {
                crate::save::capture::audio_state::keep_audio(&mut saved, &before);
            }
            let audio = if Some(area) == shown {
                shown_audio.as_ref()
            } else {
                kept_audio.get(&area)
            };
            if let Some(audio) = audio {
                audio.apply(&mut saved);
            }
            looping.apply_area(&mut saved);
            let (created, placeables) = (saved.creatures.len(), saved.placeables.len());
            tree.write(saved);
            info!("area {tag} left: {created} creatures and {placeables} placeables written to the save tree");
            left.push(tag);
        }
        // Then the list dropped, every area of it destroyed with its objects (core's `drop_area_list`, step 5); its
        // triggers' shapes and what was kept of it go with them.
        let gone = paragon_core::world::transition::drop_area_list(w, areas);
        info!("area list left: {} objects let go", gone.len());
        for id in &gone {
            fixtures.triggers.remove(id);
        }
        for area in areas {
            fixtures.areas.remove(area);
            kept.0.remove(area);
        }
        gone
    };
    // Nor is a row kept for a creature let go: its struct in the tree holds it.
    if let Some(mut rows) = world.get_resource_mut::<crate::scripting::performer::play_rows::LoopingRows>() {
        for id in &gone {
            rows.0.forget(*id);
        }
    }
    world.insert_resource(tree);
    world.insert_resource(fixtures);
    world.insert_resource(kept);
    left
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vector::ToCore;

    /// A new game's first transition leaves no area (the hero is in none): the save tree must still be there for the
    /// area entered to read.
    #[test]
    fn leaving_no_area_keeps_the_save_tree() {
        let mut world = bevy::ecs::world::World::new();
        world.init_resource::<crate::scripting::ScriptWorld>();
        world.init_resource::<SaveTree>();
        assert!(leave_areas(&mut world, &[]).is_empty());
        assert!(world.get_resource::<SaveTree>().is_some());
    }

    /// An area's store is let go when the area is left: it is saved once and made again from that one on each return, not
    /// kept beside it (stores doubled with each visit).
    #[test]
    fn a_store_does_not_double_when_an_area_is_left_again() {
        let mut bevy_world = bevy::ecs::world::World::new();
        bevy_world.init_resource::<crate::scripting::ScriptWorld>();
        bevy_world.init_resource::<SaveTree>();
        let area_id;
        {
            let w = &mut bevy_world.resource_mut::<crate::scripting::ScriptWorld>().0;
            let area = w.add(
                ObjectType::Area,
                "tst_area",
                "tst_area",
                0,
                paragon_core::math::Vec3::ZERO,
            );
            area_id = area;
            let hero = w.hero();
            w.put_in_area(hero, area);
            w.add(
                ObjectType::Store,
                "store_tst",
                "store_tst",
                area,
                Vec3::new(4.0, 5.0, 0.0).core(),
            );
        }
        assert_eq!(leave_areas(&mut bevy_world, &[area_id]), ["tst_area"]);
        let tree = bevy_world.resource::<SaveTree>();
        assert_eq!(tree.area("tst_area").expect("written").stores.len(), 1);
        let w = &bevy_world.resource::<crate::scripting::ScriptWorld>().0;
        assert!(
            w.ids()
                .into_iter()
                .all(|id| w.get(id).is_none_or(|o| o.kind != ObjectType::Store)),
            "the store is let go with its area {area_id}"
        );
    }

    /// Fixture: the entry area of a save that no install has.
    const NO_SUCH_AREA: &str = "paragon_no_such_area";

    /// When a saved game's load is refused because its entry area cannot be read (`GameModeLoading::UpdateGameLoad`
    /// 0x006C76F0 failing, `FailLoad` 0x006C5A60), the world shall be the one the load found: the same objects under the
    /// same ids, the same hero, the level shown still standing; only the failure is recorded.
    #[test]
    fn a_refused_load_leaves_the_world_it_found() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut world = bevy::ecs::world::World::new();
        world.insert_resource(crate::world::level::Install(install));
        world.insert_resource(crate::world::level::GameDir(std::env::temp_dir()));
        world.init_resource::<crate::scripting::ScriptWorld>();
        let (ids, hero) = {
            let w = &world.resource::<crate::scripting::ScriptWorld>().0;
            (w.ids(), w.hero())
        };
        let level = world.spawn(crate::world::level::LevelRoot).id();
        let save = Save::from_parts(
            daolib_sys::save::SavedCampaign {
                entry_area: NO_SUCH_AREA.into(),
                ..Default::default()
            },
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        world.insert_resource(PendingLoad(Some(LoadedGame {
            name: "refused".into(),
            save: Arc::new(save),
        })));
        load_routine(&mut world);
        let w = &world.resource::<crate::scripting::ScriptWorld>().0;
        assert_eq!(w.ids(), ids);
        assert_eq!(w.hero(), hero);
        assert!(world.get_entity(level).is_ok(), "the level shown stands");
        assert_eq!(
            w.interface.loading_error,
            paragon_core::gui::mode_effects::FAIL_LOAD_AREA
        );
    }
}
