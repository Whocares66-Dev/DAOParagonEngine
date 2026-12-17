//! An area's load on its level: its objects made in the script world, its placeables and creatures spawned.

mod creatures;
mod drawing;
mod objects;
mod placeables;

#[cfg(test)]
mod tests;

use self::creatures::creature_looks_of;
use self::drawing::{AreaDraw, Pen};
use self::objects::{ContentsEnv, keep_area, make_area_contents, make_area_object};
use self::placeables::placeable_models;
use crate::camera::CameraTarget;
use crate::movement::walk::{LevelGrid, install_level_grid};
use crate::render::frame::AreaFrameEffects;
use crate::render::grade::AreaGradeSetting;
use crate::save::savegame::{SaveTree, area_overlay};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::play_rows::LoopingRows;
use crate::scripting::{ScriptCache, with_world_functions};
use crate::world::area::{Area, Fixtures, KeptAreas};
use crate::world::level::loader::AreaRenderCache;
use crate::world::level::module_events::{ModuleLoaded, send_module_events};
use crate::world::level::prepared::{
    ModelChunkFlags, PreparedBatch, PreparedCreaturesBatch, prepare_creatures_batch, prepare_model_batch,
};
use crate::world::level::{AreaToShow, Install, LevelRoot, ShownArea, WarmUp};
use bevy::ecs::system::SystemParam;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::gui::Interface;
use paragon_core::rendering::frame_effects::FrameEffects;
use paragon_core::save::marks::SaveMarks;
use paragon_core::world::objects::trigger::{RetainedTriggerOutline, TriggerOutline};
use paragon_core::world::resources::PendingGameLoad;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::object_table::Objects;
use paragon_core::world::transition::PartyPlacing;
use paragon_core::world::{World as RulesWorld, area as core_area};
use std::sync::Arc;

/// Area creature looks, placeable model names, and prepared model/creature batches built off-thread during
/// `BackgroundPrep` so `spawn_area` avoids blocking the main thread while `load_town` animates.
#[derive(Resource)]
pub(crate) struct PreparsedAreaAssets {
    area_tag: String,
    creature_looks: Vec<Option<paragon_assets::Look>>,
    placeable_models: Vec<Option<String>>,
    placeables_batch: PreparedBatch,
    creatures_batch: PreparedCreaturesBatch,
}

/// Resolve creature looks, placeable model names, and batch-prepare their models, meshes, and materials
/// completely off the main thread.
pub(crate) fn prepare_area_assets_off_thread(
    install: &Index,
    definitions: &paragon_assets::Materials,
    morphs: Option<&crate::creature::character::HeroMorphs>,
    area: &Area,
) -> PreparsedAreaAssets {
    let creature_looks = creature_looks_of(install, area);
    let placeable_models = placeable_models(install, area);
    let placeables_batch = prepare_model_batch(
        install,
        Some(definitions),
        placeable_models
            .iter()
            .flatten()
            .map(|model| (model.clone(), ModelChunkFlags::PLAIN)),
        false,
    );
    let creatures_batch = prepare_creatures_batch(
        install,
        Some(definitions),
        morphs,
        area.creatures
            .iter()
            .zip(&creature_looks)
            .map(|(placed, look)| (placed.template.clone(), look.clone())),
        false,
    );
    PreparsedAreaAssets {
        area_tag: area.tag.clone(),
        creature_looks,
        placeable_models,
        placeables_batch,
        creatures_batch,
    }
}

fn placement_assets(
    world: &mut World,
    install: &Index,
    area: &Area,
) -> (Vec<Option<paragon_assets::Look>>, Vec<Option<String>>) {
    if let Some(pre) = world
        .remove_resource::<PreparsedAreaAssets>()
        .filter(|p| p.area_tag.eq_ignore_ascii_case(&area.tag))
    {
        // Prepared geometry remains usable even when the placement lists have changed.
        if let Some(mut cache) = world.get_resource_mut::<AreaRenderCache>() {
            cache.cache.prepared.ingest_batch(pre.placeables_batch);
            cache.cache.prepared.ingest_creatures_batch(pre.creatures_batch);
        }
        if pre.creature_looks.len() == area.creatures.len() && pre.placeable_models.len() == area.placeables.len() {
            return (pre.creature_looks, pre.placeable_models);
        }
    }
    (creature_looks_of(install, area), placeable_models(install, area))
}

/// The resources needed to load an area. Validate them before any scripts run or objects are made.
#[derive(SystemParam)]
pub struct AreaLoad<'w, 's> {
    install: Res<'w, Install>,
    shown: Res<'w, AreaToShow>,
    kept: Res<'w, KeptAreas>,
    cache: Res<'w, ScriptCache>,
    objects: Res<'w, Objects>,
    grid: ResMut<'w, LevelGrid>,
    warm_up: Option<Res<'w, WarmUp>>,
    _module: Res<'w, ModuleLoaded>,
    shown_area: ResMut<'w, ShownArea>,
    roots: Query<'w, 's, Entity, With<LevelRoot>>,
    base_objects: Query<'w, 's, &'static Object>,
    _save_tree: Res<'w, SaveTree>,
    _fixtures: Res<'w, Fixtures>,
    _looping: Res<'w, LoopingRows>,
    _layout_effects: Res<'w, AreaFrameEffects>,
    _grade: Res<'w, AreaGradeSetting>,
    _camera: Res<'w, Messages<CameraTarget>>,
    _draw: AreaDraw<'w, 's>,
}

/// What the area places, on its level: its placeables by their models and its active creatures
/// assembled from their templates, each where the area puts it and turned as it says, in the
/// level's (the game's) space. A humanoid stands in the humanoid blend tree's "pause", the rest
/// every animation returns to (mh_m.p.ani, from a random phase), and one whose template enables
/// the ambient system plays its pattern's batches (ambient.rs). The overlay tree's head and eyes
/// (mh_o.headmid) are not layered on yet.
///
/// The area is one of an area list (`CSAreaList`, module +0x2CC): a list's load builds every area of it (the swap's
/// step 9, `CSAreaList::LoadAreas` called at 0x006C8D5F; each area made at 0x006FAD72 and loaded at 0x006FAD84, its
/// struct in the save tree found at 0x006FACBB and an area already made found at 0x006FACDF), the one shown drawn and
/// the others made alone.
///
/// The deferred load interleaves core calls with the drawing systems. The area shown is drawn first
/// ([`drawing::draw`]), its objects made after ([`make_area_contents`]), and the drawing then given what they are
/// ([`drawing::attach`]). [`Pen`] holds drawing commands until the whole list has been built.
pub fn spawn_area(load: Option<AreaLoad>, mut commands: Commands) {
    if build_area(load, commands.reborrow()) {
        commands.queue(|world: &mut World| {
            if !world.resource::<ModuleLoaded>().held
                && let Some(area) = world.resource::<ShownArea>().0
            {
                finish_arrival(world, area);
            }
        });
    }
}

/// Build the list and install its grid. Travel must place the party between this and
/// `finish_arrival`, once the destination's waypoints and safe locations can be queried.
pub(crate) fn build_area(load: Option<AreaLoad>, mut commands: Commands) -> bool {
    let Some(mut load) = load else {
        return false;
    };
    let Some(area) = load.shown.0.as_ref() else {
        if load.grid.0.is_some() {
            let mut grid = std::mem::take(&mut *load.grid);
            let install = load.install.0.clone();
            commands.queue(move |world: &mut World| {
                install_level_grid(RulesWorld::from_ecs_mut(world), &mut grid, &install, None);
            });
        }
        return false;
    };
    let Ok(root) = load.roots.single() else {
        return false;
    };
    if let Some(handle) = load.warm_up.as_ref().and_then(|w| w.0.lock().ok()?.take()) {
        let _phase = paragon_assets::profile::phase("waiting for the warm-up");
        let _ = handle.join();
    }
    let kept = load
        .kept
        .find(&load.objects, &area.tag, |e| load.base_objects.get(e).ok())
        .map(|(id, _)| id);
    let install = load.install.0.clone();
    load.shown_area.0 = None;
    let cache = load.cache.clone();
    commands.queue(move |world: &mut World| {
        if let Some(area) = world.resource::<AreaToShow>().0.clone() {
            load_area(RulesWorld::from_ecs_mut(world), root, &area, kept, &install, &cache);
        }
    });
    true
}

/// Run the area-list load at the core boundary, applying each drawing and resource system at the required step.
fn load_area(
    world: &mut RulesWorld,
    root: Entity,
    area: &Area,
    kept: Option<u32>,
    install: &Arc<Index>,
    cache: &ScriptCache,
) {
    let _phase = paragon_assets::profile::phase("spawn_area (self)");
    // The module's load, as the engine raises it (lib-agent-2, 0x00605430), before any area of the list is made (the
    // game load's step 8, ahead of its step 0x11): MODULE_LOAD (20) and, for a new game, MODULE_START (19), to the
    // module (world::area::send_module_events queues them with the module as the target and no script of their own, so
    // the queue's drain runs the target's event script). That script is the campaign's (singleplayer.cif through core's
    // CampaignOf, scripting::world_of_campaign: sp_module), so they reach it. The hero's event script is
    // default_player.utc's, given when the world is made (scripting::world_of_campaign).
    let from_save = world
        .ecs_mut()
        .run_system_cached(prepare_module_events)
        .expect("prepare module load events");
    if let Some(from_save) = from_save {
        let talks = world
            .ecs()
            .get_resource::<crate::conversation::dialogue::talks::Talks>()
            .cloned();
        send_module_events(world, from_save, install, cache, talks.as_ref()); // CALL 0x00605430 at 0x006C7B83
        // The game load's step 0xB, once a load (CALL 0x0069DBB0 at 0x006C7F2B): the hero's module ENTER (and DEATH).
        if !paragon_core::game::party::player::load_from_savegame(world) {
            // `FailLoad(0x23)`, the CALL of 0x006C5A60 in `UpdateGameLoad` (0x006C76F0).
            let failure = world.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER);
            warn!(
                "game load: the party's hero is not made ({})",
                failure.reason.unwrap_or_default()
            );
        }
    }
    // An area in the list already in memory keeps its objects, including its script triggers.
    let mut arrived = kept;
    if let Some(id) = kept {
        world
            .ecs_mut()
            .run_system_cached_with(install_outlines, id)
            .expect("replace area trigger outlines");
        info!("area {}: entered as the list in memory keeps it", area.tag);
    } else {
        // Each creature's looks, a save's where a save keeps it (`character::saved_look`), and its files alongside
        // the area's unique placeable models made ready on the pool; the list's clips made anew: the cache's are let
        // go with the areas whose figures held them (`anim::ClipCache`).
        let (creature_looks, models) = placement_assets(world.ecs_mut(), install, area);
        let Ok(mut pen) = world
            .ecs_mut()
            .run_system_cached_with(Pen::begin, (root, area, creature_looks.as_slice(), models.as_slice()))
        else {
            return;
        };

        // The list's areas, each made and loaded in its entry's turn (`CSAreaList::LoadAreas` 0x006FABB0, the swap's
        // step 9): the one shown drawn, the others' objects made and none drawn; then every area's waiting placeables
        // and creatures entered with their SPAWNs, in the list's order, before the area's load events (step 0xB,
        // `IsAnyObjectLoading` 0x006C6EE0, core's `World::enter_waiting_objects`).
        let to_build = paragon_core::world::transition::areas_to_build(world, &area.tag); // CALL 0x006C8D5F
        let mut built = Vec::with_capacity(to_build.len());
        for tag in to_build {
            if tag.eq_ignore_ascii_case(&area.tag) {
                let area_object = make_area_object(world, area); // CALL 0x006FAD72
                arrived = Some(area_object);
                built.push(area_object);
                // Drawn first, its objects made after, then the drawing given what they are: the drawing reads nothing
                // of the rules but which saved creatures the world holds already, and the objects nothing of the
                // drawing but each creature's appearance as drawn.
                let Ok(drawn) = world.ecs_mut().run_system_cached_with(
                    drawing::draw,
                    (&mut pen, area, models.as_slice(), creature_looks.as_slice()),
                ) else {
                    return;
                };
                let env = ContentsEnv {
                    install,
                    script_cache: cache,
                    area_object,
                };
                let (made, finish) = make_area_contents(world, &env, area, &creature_looks, &models, Some(&drawn));
                let _ = world
                    .ecs_mut()
                    .run_system_cached_with(drawing::attach, (&mut pen, area, (drawn, finish)));
                info!(
                    "area {}: {} placeables and {} creatures placed, {} meshes",
                    area.tag, made.placeables, made.creatures, made.drawn
                );
                // The area's script triggers and their outlines, which a creature's regions are sought among (aoe.rs
                // `regions_at`).
                world
                    .ecs_mut()
                    .run_system_cached_with(keep_area, (area_object, area.clone(), made))
                    .expect("keep the shown area");
                world
                    .ecs_mut()
                    .run_system_cached_with(install_outlines, area_object)
                    .expect("replace area trigger outlines");
            } else if let Some(other_object) = build_unshown_area(world, install, cache, &tag) {
                built.push(other_object);
            }
        }
        let data = InstallData::new(install, None);
        world.enter_waiting_objects(&built, &data); // CALL 0x0067F420 for each area, from 0x006C6EE0
        // The drawing's clips and pictures made on the pool put in the assets.
        let _ = world.ecs_mut().run_system_cached_with(Pen::finish, &mut pen);
        pen.into_commands().apply(world.ecs_mut());
    }
    let Some(area_object) = arrived else {
        warn!("area {}: not built", area.tag);
        return;
    };
    let pending_load = world
        .ecs_mut()
        .run_system_cached_with(show_area, area_object)
        .expect("set shown area");
    // Its area list the current one, which GetObjectByTag searches (World::by_tag); the party enters by its placement.
    core_area::enter_area(world, area_object);
    let mut grid = world
        .ecs_mut()
        .run_system_cached_with(take_arrival_grid, pending_load)
        .expect("take the area's grid");
    install_level_grid(world, &mut grid, install, Some(area_object));
    recover_buried_enemies(world, area_object, &InstallData::new(install, None));
    world
        .ecs_mut()
        .run_system_cached_with(register_area_effects, (area.tag.as_str(), install.as_ref()))
        .expect("register area effects");
}

/// Loading normally preserves the placed z until the first controller step.
/// An idle guard under the entire level (the Wyrmling Lair archer, for
/// example) cannot see a target to take that step. Check once when the
/// shown area's collision and walk grid are both available, including on reload.
fn recover_buried_enemies(world: &mut RulesWorld, area: u32, data: &InstallData<'_>) {
    use paragon_core::world::placement;

    let Some(ground) = crate::movement::ground::Ground::walk_of(world.ecs()) else {
        return;
    };
    let Some(grid) = world.walk_grid(area) else { return };
    let mut buried = Vec::new();
    for (id, _) in world.ecs().resource::<Objects>().iter() {
        let Some(place) = world.place(id).filter(|p| p.area == area && !p.placement.manual) else {
            continue;
        };
        let mut at = place.position;
        let (row, col) = grid.cell_of(at.xy());
        if grid.walkable(row, col)
            && paragon_core::game::combat::hostile_to(world, world.hero(), id)
            && !world.is_dead(id)
            && placement::has_controller(world, data, id)
            && let Some(z) = ground.buried_spawn_floor(at.to_array())
        {
            at.z = z;
            buried.push((id, at));
        }
    }
    for (id, at) in buried {
        let landed = placement::put_with_snap(world, data, id, at);
        info!("area {area}: recovered buried enemy {id} at {landed:?}");
    }
}

/// The arrival of a load that keeps each creature of the party where it stands: a saved game's, a new game's and a
/// standalone area's (the host has put the hero at its start). Travel places the party about its waypoint itself
/// ([`party_arrives`]) before the steps.
pub(crate) fn finish_arrival(world: &mut World, area_object: u32) {
    party_arrives(world, area_object, PartyPlacing::Loaded);
    begin_load_steps(world);
}

/// The party placed in the area arrived in (core's `place_party`, `GameModeLoading::PlaceParty` 0x006C73C0), with what
/// a save's load or a list swap does round it (core's `save::game_load`): a saved game's events taken back first, its
/// selection after. Every creature's placement queues its own events, the controlled creature's ENTER and each
/// trigger's among them, for the area's load steps to deliver. Answers the members to play row 1 on.
pub(crate) fn party_arrives(world: &mut World, area_object: u32, placing: PartyPlacing<'_>) -> Vec<u32> {
    let world = RulesWorld::from_ecs_mut(world);
    let mut played = Vec::new();
    let restored = world.place_party_after_load(area_object, |w| {
        played = paragon_core::world::transition::place_party(w, area_object, placing);
    });
    if restored > 0 {
        info!("load: {restored} events queued again from the save");
    }
    played
}

/// Part of `GameModeLoading::AreaLoadSteps` (0x006C8EF0), the CALL at 0x006C9705: the host begins core's steps
/// (`area_load_steps`): the world map's pins and POSTTRANSITION, the area's SPECIAL run at once on its script, and
/// PRELOADEXIT queued; the frame carries the steps on from there (the drain, one world update, POSTLOADEXIT).
/// Paragon has its rooms in at once. SPECIAL can move the party or issue commands, which the placement before it
/// leaves intact.
pub(crate) fn begin_load_steps(world: &mut World) {
    let world = RulesWorld::from_ecs_mut(world);
    if world.begin_area_load_steps() && world.ecs().contains_resource::<Messages<CameraTarget>>() {
        world.ecs_mut().write_message(CameraTarget::Entered);
    }
    let saved = world.save_marks().loaded_from_save();
    core_area::area_load_steps(world, saved, &mut |w, area, special| {
        crate::scripting::rules::with_scripts(w.ecs_mut(), |w, install, cache, talks| {
            with_world_functions(w, install, cache, talks, |f| {
                f.run_event_script(area, special); // CALL 0x0067F180 at 0x0067F275
            });
        });
    });
}

/// Builds an area of the list that is not shown yet: overlays saved state or selects creatures, makes its contents,
/// and keeps it under `KeptAreas`.
fn build_unshown_area(world: &mut RulesWorld, install: &Arc<Index>, cache: &ScriptCache, tag: &str) -> Option<u32> {
    let other = world
        .ecs_mut()
        .run_system_cached_with(read_unshown_area, tag)
        .expect("read the unshown area")?;
    let other_object = make_area_object(world, &other); // CALL 0x006FAD72
    let looks = creature_looks_of(install, &other);
    let models = placeable_models(install, &other);
    let env = ContentsEnv {
        install,
        script_cache: cache,
        area_object: other_object,
    };
    let (made, _) = make_area_contents(world, &env, &other, &looks, &models, None);
    info!(
        "area list: {} built with {} placeables and {} creatures, not shown",
        other.tag, made.placeables, made.creatures
    );
    world
        .ecs_mut()
        .run_system_cached_with(keep_area, (other_object, other, made))
        .expect("keep the unshown area");
    Some(other_object)
}

fn read_unshown_area(
    InRef(tag): InRef<str>,
    install: Res<Install>,
    saves: Res<SaveTree>,
    interface: Res<Interface>,
) -> Option<Area> {
    let mut area = match Area::read(&install.0, tag) {
        Ok(area) => area,
        Err(e) => {
            warn!("area list: {tag}: {e}");
            return None;
        }
    };
    let detail = interface.graphics_detail_level;
    match saves.area(&area.tag) {
        Some(saved) => {
            area_overlay::overlay_area(&mut area, &saved, detail); // CALL 0x0068B383
            area.saved_file = saves.raw_file().cloned();
        }
        None => area.select_creatures(detail), // CALL 0x00688691
    }
    Some(area)
}

fn prepare_module_events(mut module: ResMut<ModuleLoaded>, marks: Res<SaveMarks>) -> Option<bool> {
    if core_area::module_events_due(module.sent, module.held) {
        module.sent = true;
        Some(marks.loaded_from_save())
    } else {
        None
    }
}

fn show_area(In(area): In<u32>, mut shown: ResMut<ShownArea>, pending: Res<PendingGameLoad>) -> bool {
    shown.0 = Some(area);
    pending.0.is_some()
}

fn take_arrival_grid(
    In(pending_load): In<bool>,
    mut interface: ResMut<Interface>,
    mut grid: ResMut<LevelGrid>,
) -> LevelGrid {
    if pending_load {
        // A saved game's load runs in the mode the controller entered for its request (0x006C65C6).
        interface.loading_lod = true;
    }
    LevelGrid(grid.0.take())
}

/// Register the area's effects before any arrival script can name them.
fn register_area_effects(
    (InRef(tag), InRef(install)): (InRef<str>, InRef<Index>),
    layout_effects: Res<AreaFrameEffects>,
    grade: Res<AreaGradeSetting>,
    mut effects: ResMut<FrameEffects>,
) {
    crate::render::frame::load_area(&mut effects, tag, &layout_effects.0, grade.0.as_ref(), install);
}

/// Replace the walked triggers before the waiting objects enter the area.
fn install_outlines(
    In(area): In<u32>,
    kept: Res<KeptAreas>,
    walked: Query<(Entity, Option<&Place>), With<TriggerOutline>>,
    objects: Res<Objects>,
    mut commands: Commands,
) {
    for (entity, place) in &walked {
        if !place.is_some_and(|p| p.area != area && kept.0.contains_key(&p.area)) {
            commands.entity(entity).remove::<TriggerOutline>();
            continue;
        }
        // Changing the displayed area isn't a crossing for creatures still in this one.
        commands.entity(entity).queue(|mut trigger: EntityWorldMut| {
            if let Some(outline) = trigger.take::<TriggerOutline>() {
                trigger.insert(RetainedTriggerOutline(outline));
            }
        });
    }
    for (id, outline) in &kept.0[&area].outlines {
        if let Some(entity) = objects.entity(*id) {
            commands
                .entity(entity)
                .remove::<RetainedTriggerOutline>()
                .insert(TriggerOutline::new(outline.clone()));
        }
    }
}
