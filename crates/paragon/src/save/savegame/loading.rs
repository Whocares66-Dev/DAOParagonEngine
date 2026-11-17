//! A saved game loaded into the running game: the load begun, the game started over, the areas left, the loading ended.

use crate::save::savegame::area_overlay::overlay_area;
use crate::save::savegame::saved_objects::hero_turn;
use crate::save::savegame::world_restore::world_from_save;
use crate::save::savegame::{LoadedGame, SaveTree, open};
use crate::world::area::Area;
use bevy::prelude::*;
use daolib_sys::save::Save;
use paragon_core::gui::GameMode;
use paragon_core::world::state::object::ObjectType;
use std::collections::HashMap;
use std::sync::Arc;

/// A saved game loaded into the running game (the remote control's `paragon/load`): what is shown is
/// let go, the script world made again from the save, and its area built as the first was (its level,
/// walk grid, objects and the hero), as an area transition builds one.
/// The engine's load unloads the module in `GameModeLoading::UpdateGameLoad` (0x006C76F0, its CALL of `UnloadModule` at
/// 0x006C78CB), which [`load_opened`] does by making the world again.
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
/// failure `LoadGameFromSlot` 0x005DA500 tells from the save's own).
pub fn load_opened(world: &mut bevy::ecs::world::World, name: &str, save: Arc<Save>) -> Result<String, String> {
    use crate::world::level::{
        AreaToShow, GameDir, Install, LevelBounds, LevelName, LevelRoot, ModuleLoaded, Player, StartAt,
    };
    let install = world.resource::<Install>().0.clone();
    let game = world.resource::<GameDir>().0.clone();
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
    let mut area = Area::read(&install, &save.campaign.entry_area)?;
    // The creatures the graphics detail chooses (CCArea::ReadCreatureList 0x00683820, ClientOptions +0x4F0; #438).
    let detail = world
        .resource::<crate::scripting::ScriptWorld>()
        .0
        .interface
        .graphics_detail_level;
    if let Some(saved) = save.area(&area.tag) {
        overlay_area(&mut area, &saved, detail);
    } else {
        area.select_creatures(detail);
    }
    // The conversation under way and its line's cut let go, with the world they belong to.
    world.resource_scope(
        |world, mut dialogue: Mut<crate::conversation::dialogue::open_conversation::Dialogue>| {
            dialogue.stop(world);
        },
    );
    // And the conversations asked and waiting (#245: Jowan's wake-up, asked in the mage origin's tower behind its opening
    // cutscene, was taken in Flemeth's hut once the save was loaded, its owner's id another object's there).
    crate::conversation::dialogue::open_conversation::let_go_requests(world);
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("load: the line's cut: {e}");
    }
    // A script's cutscene under way goes with the world it plays in, as the start menu lets it go (#195; the engine's
    // load ends it: `GameModeController::SwitchMode` 0x00641D30 calls the current mode's Leave, `GameModeCutscene::Leave`
    // 0x00692450 tears the player down and runs its end script, before `UnloadModule` 0x005D6A50). Its movie ends
    // with it (video.rs: a cutscene's movie is cut once no cutscene plays).
    world.resource_mut::<crate::conversation::cutscene::Cutscenes>().playing = None;
    let roots: Vec<Entity> = world.query_filtered::<Entity, With<LevelRoot>>().iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let heroes: Vec<Entity> = world.query_filtered::<Entity, With<Player>>().iter(world).collect();
    for hero in heroes {
        world.despawn(hero);
    }
    let now = world.resource::<Time>().elapsed_secs_f64();
    let talks = world.resource::<crate::conversation::dialogue::talks::Talks>().clone();
    let script = world_from_save(&game, &install, &talks, &save, now);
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
    let tag = area.tag.clone();
    world.insert_resource(AreaToShow(Some(area)));
    world.insert_resource(SaveTree::of(save.clone()));
    // The list in memory goes with the game it was built for.
    world.insert_resource(crate::world::area::KeptAreas::default());
    world.insert_resource(crate::world::area::Fixtures::default());
    world.insert_resource(crate::save::savewrite::HeroFolder::default()); // the save's own folder is the game's (0x006460E0)
    world.insert_resource(LoadedGame {
        name: name.to_owned(),
        save,
    });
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
    Ok(tag)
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

/// A load or a transition that has run its area events (AREALOAD_SPECIAL, PRELOADEXIT and POSTLOADEXIT, 40 to 43)
/// finishes the loading mode (the engine's loading state ends when the area's POSTLOADEXIT has been handled), with the
/// base request Explore, forced (`AreaLoadSteps` 0x006C8EF0: `SetGameMode(0, 1, 0)` at 0x006C8F91); the controller's next
/// update leaves it for what was queued meanwhile, else Explore. The game is in that mode from the load's start until
/// then, and `SetPosition` keeps a position as given in it (0x006B5EF0 skips the snap).
pub fn end_loading(mut world: ResMut<crate::scripting::ScriptWorld>) {
    let w = &mut world.0;
    // (A save's loading mode, kind 3, is left by the save itself: saving.rs.)
    if w.game_mode_controller.mode() == GameMode::Loading
        && !w.mode_finished()
        && w.interface.loading_kind != 3
        && !(38..=43).any(|kind| w.has_queued(kind))
    {
        // `AreaLoadSteps` state 6, once the load events of states 3 to 5 have run, sets the loading mode's LOD gate (0x006C9199).
        w.set_loading_lod();
        w.set_game_mode(GameMode::Explore, true);
        w.mark_loading_finished();
        info!("load: the area's load events have run, game mode 9 finished");
    }
}

/// Areas written into the save tree and let go, as a swap to another list does to every area of the list it leaves
/// (`UpdateAreaListSwap` 0x006C8800: step 3 `CSAreaList::PrepareSaveStructs`, step 4 `WriteNextAreaToSave` one area a frame,
/// each `CCArea::WriteToSave` 0x00683C80; step 5 `CCModule::DropAreaList`, whose `CSAreaList::~CSAreaList` 0x006FBEE0 destroys
/// each area with its contents). The area shown gives its audio and rooms seen from the hosts, another area of the list its
/// load's audio and the rooms seen when it was last shown. Answers the tags written.
pub fn leave_areas(world: &mut bevy::ecs::world::World, areas: &[u32]) -> Vec<String> {
    // The shown area's audio is taken while the areas kept still name its sound objects.
    let shown = world.get_resource::<crate::world::level::ShownArea>().and_then(|s| s.0);
    let shown_audio = crate::save::capture::audio_state::AudioNow::of(world);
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
    {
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
            // The rooms seen: the area shown keeps them (rooms.rs), another of the list those of its last showing, else the
            // tree's.
            let before = tree.area(&tag).map(|b| b.rooms_viewed).unwrap_or_default();
            let kept_rooms = kept.0.get(&area).map(|k| k.rooms_viewed.clone()).unwrap_or_default();
            saved.rooms_viewed = if Some(area) == shown {
                crate::world::rooms::viewed_now(before)
            } else if !kept_rooms.is_empty() {
                kept_rooms
            } else {
                before
            };
            let (created, placeables) = (saved.creatures.len(), saved.placeables.len());
            tree.write(saved);
            // The area destroyed goes with its frame effects (`~CCArea` 0x0068A7E0).
            w.frame_effects.destroy_area(&tag);
            // Let go: everything the area holds that is not the party's.
            let travelling = paragon_core::game::party::membership::travelling(w);
            let mut gone: Vec<u32> = w
                .ids()
                .into_iter()
                .filter(|id| {
                    w.get(*id).is_some_and(|o| {
                        o.area == area
                            && matches!(
                                o.kind,
                                ObjectType::Creature
                                    | ObjectType::Placeable
                                    | ObjectType::Trigger
                                    | ObjectType::Store
                                    | ObjectType::Waypoint
                                    | ObjectType::AreaOfEffect
                                    | ObjectType::Sound
                            )
                            && !travelling.contains(id)
                    })
                })
                .collect();
            gone.sort_unstable();
            let count = gone.len();
            // Its triggers' shapes go with them.
            for id in &gone {
                fixtures.triggers.remove(id);
            }
            fixtures.areas.remove(&area);
            kept.0.remove(&area);
            gone.push(area);
            w.unload(&gone);
            info!(
                "area {tag} left: {created} creatures and {placeables} placeables written to the save tree, {} objects let go",
                count
            );
            left.push(tag);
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
            w.get_mut(hero).unwrap().area = area;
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
}
