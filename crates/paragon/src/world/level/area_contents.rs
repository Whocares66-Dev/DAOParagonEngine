//! An area's load on its level: its objects made in the script world, its placeables and creatures spawned.

mod creatures;
mod drawing;
mod objects;
mod placeables;

#[cfg(test)]
mod tests;

pub use drawing::AreaDraw;

use self::creatures::creature_looks_of;
use self::drawing::{Pen, creatures_made_already};
use self::objects::{ContentsEnv, keep_area, make_area_contents, make_area_object};
use self::placeables::placeable_models;
use crate::camera::CameraTarget;
use crate::render::frame::AreaFrameEffects;
use crate::render::grade::AreaGradeSetting;
use crate::save::savegame::{SaveTree, area_overlay};
use crate::scripting::install_data::InstallData;
use crate::scripting::performer::play_rows::LoopingRows;
use crate::scripting::{ScriptCache, rules, with_world_functions};
use crate::world::area::{Area, Fixtures, KeptAreas};
use crate::world::level::module_events::{ModuleLoaded, send_module_events};
use crate::world::level::{AreaToShow, Install, LevelRoot, ShownArea, WarmUp};
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface, mode_effects::LoadKind};
use paragon_core::rendering::frame_effects::FrameEffects;
use paragon_core::save::marks::SaveMarks;
use paragon_core::world::area as core_area;
use paragon_core::world::objects::trigger::TriggerOutline;
use paragon_core::world::resources::PendingGameLoad;
use paragon_core::world::state::object::{Object, ObjectType};
use paragon_core::world::state::object_table::Objects;
use std::sync::Arc;

/// The app's resources the area's load reads and writes beside the rules, each reached from the world where it is used:
/// without one the load is not made.
pub type AreaLoad<'w> = (
    Res<'w, Install>,
    Res<'w, AreaToShow>,
    Res<'w, AreaFrameEffects>,
    Res<'w, AreaGradeSetting>,
    Res<'w, ModuleLoaded>,
    Res<'w, ShownArea>,
    Res<'w, ScriptCache>,
    Res<'w, Fixtures>,
    Res<'w, KeptAreas>,
    Res<'w, SaveTree>,
    Res<'w, Messages<CameraTarget>>,
    Res<'w, crate::movement::walk::LevelGrid>,
    Res<'w, LoopingRows>,
);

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
/// Exclusive: the load makes the rules' objects between the app's writes. The area shown is drawn first
/// ([`drawing::draw`]), its objects made after ([`make_area_contents`]), and the drawing then given what they are
/// ([`drawing::attach`]), the drawing's state carried between its turns ([`Pen`]); the drawing's commands are applied once
/// the list is built.
pub fn spawn_area(world: &mut World, roots: &mut QueryState<Entity, With<LevelRoot>>) {
    fn ready(_: AreaLoad, _: AreaDraw) {}

    // Validate the resources before running any load scripts or making objects.
    if !rules::has_rules(world) || world.run_system_cached(ready).is_err() {
        return;
    }
    let root = roots.single(world).ok();
    // The area to show is held out of the world while its load reads it.
    world.resource_scope(|world, shown: Mut<AreaToShow>| load_area(world, root, shown.0.as_ref()));
}

/// [`spawn_area`]'s body, the area to show (none for a level shown alone) and the level's root held.
fn load_area(world: &mut World, root: Option<Entity>, shown: Option<&Area>) {
    let install = world.resource::<Install>().0.clone();
    let (Some(area), Some(root)) = (shown, root) else {
        // A level shown with no area: its grid under none.
        if shown.is_none() {
            install_grid(world, &install, None);
        }
        return;
    };
    if let Some(handle) = world.get_resource::<WarmUp>().and_then(|w| w.0.lock().ok()?.take()) {
        let _phase = paragon_assets::profile::phase("waiting for the warm-up");
        let _ = handle.join();
    }
    let _phase = paragon_assets::profile::phase("spawn_area (self)");
    // An area of the list in memory is entered as it is: every area of a list is built at the list's load
    // (`CSAreaList::LoadAreas` 0x006FABB0) and kept until the list is dropped (0x006FBEE0), so a transition within the
    // list finds its objects made (`draw_made` draws them). Another list's area is built from the save tree's struct
    // (transition.rs), as a first visit is from its file, under the ids the tree kept.
    let kept_area = world
        .resource::<Objects>()
        .iter()
        .find(|&(_, entity)| {
            world
                .get::<Object>(entity)
                .is_some_and(|object| object.kind == ObjectType::Area && object.tag.eq_ignore_ascii_case(&area.tag))
        })
        .map(|(id, _)| id)
        .filter(|id| world.resource::<KeptAreas>().0.contains_key(id));
    // The module's load, as the engine raises it (lib-agent-2, 0x00605430), before any area of the list is made (the
    // game load's step 8, ahead of its step 0x11): MODULE_LOAD (20) and, for a new game, MODULE_START (19), to the
    // module (world::area::send_module_events queues them with the module as the target and no script of their own, so
    // the queue's drain runs the target's event script). That script is the campaign's (singleplayer.cif through core's
    // CampaignOf, scripting::world_of_campaign: sp_module), so they reach it. The hero's event script is
    // default_player.utc's, given when the world is made (scripting::world_of_campaign).
    let module_loaded = world.resource::<ModuleLoaded>();
    let held = module_loaded.held;
    if core_area::module_events_due(module_loaded.sent, held) {
        world.resource_mut::<ModuleLoaded>().sent = true;
        // A clone of the cache shares its scripts: what the calls read is kept.
        let cache = world.resource::<ScriptCache>().clone();
        let from_save = world.resource::<SaveMarks>().loaded_from_save();
        let w = rules::rules_mut(world);
        send_module_events(w, from_save, &install, &cache, None); // CALL 0x00605430 at 0x006C7B83
        // The game load's step 0xB, once a load (CALL 0x0069DBB0 at 0x006C7F2B): the hero's module ENTER (and DEATH).
        if !paragon_core::game::party::player::load_from_savegame(w) {
            // `FailLoad(0x23)`, the CALL of 0x006C5A60 in `UpdateGameLoad` (0x006C76F0).
            let failure = w.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER);
            warn!(
                "game load: the party's hero is not made ({})",
                failure.reason.unwrap_or_default()
            );
        }
    }
    // The area arrived in: kept with the list in memory, else made in its entry's turn of the list's load.
    let mut arrived = kept_area;
    let kept_outlines = kept_area.and_then(|id| world.resource::<KeptAreas>().0.get(&id).map(|k| k.outlines.clone()));
    if let Some(outlines) = kept_outlines {
        // Its script triggers' outlines, the regions a creature is sought in while it is shown (aoe.rs `regions_at`).
        install_outlines(world, outlines);
        info!("area {}: entered as the list in memory keeps it", area.tag);
    } else {
        // Each creature's looks, a save's where a save keeps it (`character::saved_look`), and its files made ready on
        // the pool while the placeables are drawn; the list's clips made anew: the cache's are let go with the areas
        // whose figures held them (`anim::ClipCache`).
        let creature_looks = creature_looks_of(&install, area);
        let Ok(mut pen) = world.run_system_cached_with(Pen::begin, (root, area, creature_looks.as_slice())) else {
            return;
        };

        // The list's areas, each made and loaded in its entry's turn (`CSAreaList::LoadAreas` 0x006FABB0, the swap's
        // step 9): the one shown drawn, the others' objects made and none drawn; then every area's waiting placeables
        // and creatures entered with their SPAWNs, in the list's order, before the area's load events (step 0xB,
        // `IsAnyObjectLoading` 0x006C6EE0, core's `World::enter_waiting_objects`).
        let detail = world.resource::<Interface>().graphics_detail_level;
        let to_build = paragon_core::world::transition::areas_to_build(rules::rules(world), &area.tag); // CALL 0x006C8D5F
        let mut built = Vec::new();
        let cache = world.resource::<ScriptCache>().clone();
        for tag in to_build {
            if tag.eq_ignore_ascii_case(&area.tag) {
                let area_object = make_area_object(rules::rules_mut(world), area); // CALL 0x006FAD72
                arrived = Some(area_object);
                built.push(area_object);
                // Drawn first, its objects made after, then the drawing given what they are: the drawing reads nothing
                // of the rules but which saved creatures the world holds already, and the objects nothing of the
                // drawing but each creature's appearance as drawn.
                let models = placeable_models(&install, area);
                let skipped = creatures_made_already(rules::rules(world), area);
                let Ok(drawn) = world.run_system_cached_with(
                    drawing::draw,
                    (
                        &mut pen,
                        area,
                        models.as_slice(),
                        creature_looks.as_slice(),
                        skipped.as_slice(),
                    ),
                ) else {
                    return;
                };
                let env = ContentsEnv {
                    install: &install,
                    script_cache: &cache,
                    area_object,
                };
                let (made, finish) = make_area_contents(
                    rules::rules_mut(world),
                    &env,
                    area,
                    &creature_looks,
                    &models,
                    Some(&drawn),
                );
                let _ = world.run_system_cached_with(drawing::attach, (&mut pen, area, (drawn, finish)));
                info!(
                    "area {}: {} placeables and {} creatures placed, {} meshes",
                    area.tag, made.placeables, made.creatures, made.drawn
                );
                // The area's script triggers and their outlines, which a creature's regions are sought among (aoe.rs
                // `regions_at`).
                install_outlines(world, made.outlines.clone());
                world
                    .run_system_cached_with(keep_area, (area_object, area.clone(), made))
                    .expect("keep the shown area");
            } else if let Some(other_object) = build_unshown_area(world, &install, &cache, &tag, detail) {
                built.push(other_object);
            }
        }
        let data = InstallData::new(&install, None);
        rules::rules_mut(world).enter_waiting_objects(&built, &data); // CALL 0x0067F420 for each area, from 0x006C6EE0
        // The drawing's clips and pictures made on the pool put in the assets.
        let _ = world.run_system_cached_with(Pen::finish, &mut pen);
        pen.apply(world);
    }
    let Some(area_object) = arrived else {
        warn!("area {}: not built", area.tag);
        return;
    };
    world.resource_mut::<ShownArea>().0 = Some(area_object);
    // The hero in it, and its area list the current one, which GetObjectByTag searches (World::by_tag).
    core_area::enter_area(rules::rules_mut(world), area_object);
    if world.resource::<PendingGameLoad>().0.is_some() {
        paragon_core::game::party::membership::adopt_party(rules::rules_mut(world), area_object);
        // The load's worker leaves the loading mode's LOD gate set (0x006C65C6): the saved game's load runs in the mode
        // the controller entered for its request.
        world.resource_mut::<Interface>().loading_lod = true;
    }
    // After the creatures' SPAWNs: the hero ENTERs the area, then the area's load steps follow.
    // The module's ENTER is the game load's (`CCPlayer::LoadFromSavegame` 0x0069DBB0, with the module's events above),
    // not an area's.
    // The load's routine is over and the area's load steps follow: the kind 6 set (`SetLoadKind` 0x006C63F0 from the
    // routine's end), whose `BeginFade` (0x006C60F0) re-targets the explore camera at the controlled creature, sets its
    // reset and lands it with one long step: `Camera::begin_fade`, which waits in the camera for the creature to be
    // followed (spawned after the area in a transition). `SetTarget` 0x007EE840 is called at 0x006C610B,
    // `CameraRig::Update` 0x006C4C60 at 0x006C613D. The layout's walk grid the area's, its objects stamped on it,
    // before the load steps' scripts run.
    install_grid(world, &install, Some(area_object));
    world
        .run_system_cached_with(begin_arrival, (area.tag.as_str(), install.as_ref()))
        .expect("begin area arrival");
    // The start menu's stage: no module is loaded under the pregame mode, so its area hears nothing until New Game's
    // load (savegame::loading::new_game_routine) places the party and runs its load steps.
    if world.resource::<ModuleLoaded>().held {
        return;
    }
    // The party placed (`PlaceParty` 0x006C73C0): the controlled creature's ENTER queued (`CCArea::AddObject`
    // 0x0068BF90), after the SPAWNs, with what a save's load or a list swap does round it (core's `save::game_load`): a
    // saved game's events taken back first, its selection after.
    let cache = world.resource::<ScriptCache>().clone();
    let w = rules::rules_mut(world);
    let restored = w.place_party_after_load(area_object, |w| {
        core_area::arrive(w, area_object);
    });
    if restored > 0 {
        info!("load: {restored} events queued again from the save");
    }
    // The area's load steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, the CALL at 0x006C9705): the world map's pins
    // and POSTTRANSITION, then the area's SPECIAL, PRELOADEXIT and POSTLOADEXIT (40, 38 and 39; 41, 42 and 43 after a
    // saved game's load). Paragon has its rooms in at once.
    // Step 3's AREALOAD_SPECIAL runs at once on the area's script, before the drain that delivers ENTER and
    // PRELOADEXIT.
    let saved = w.save_marks().loaded_from_save();
    core_area::area_load_steps(w, saved, &mut |w, area, special| {
        with_world_functions(w, &install, &cache, None, |f| {
            f.run_event_script(area, special); // CALL 0x0067F180 at 0x0067F275
        });
    });
}

/// Builds an area of the list that is not shown yet: overlays saved state or selects creatures, makes its contents,
/// and keeps it under `KeptAreas`.
fn build_unshown_area(
    world: &mut World,
    install: &Arc<Index>,
    cache: &ScriptCache,
    tag: &str,
    detail: i32,
) -> Option<u32> {
    let mut other = match Area::read(install, tag) {
        Ok(other) => other,
        Err(e) => {
            warn!("area list: {tag}: {e}");
            return None;
        }
    };
    match world.resource::<SaveTree>().area(&other.tag) {
        Some(saved) => area_overlay::overlay_area(&mut other, &saved, detail), // CALL 0x0068B383
        None => other.select_creatures(detail),                                // CALL 0x00688691
    }
    let rules = rules::rules_mut(world);
    let other_object = make_area_object(rules, &other); // CALL 0x006FAD72
    let looks = creature_looks_of(install, &other);
    let models = placeable_models(install, &other);
    let env = ContentsEnv {
        install,
        script_cache: cache,
        area_object: other_object,
    };
    let (made, _) = make_area_contents(rules, &env, &other, &looks, &models, None);
    info!(
        "area list: {} built with {} placeables and {} creatures, not shown",
        other.tag, made.placeables, made.creatures
    );
    world
        .run_system_cached_with(keep_area, (other_object, other, made))
        .expect("keep the unshown area");
    Some(other_object)
}

/// Begin the loading mode's arrival and register the area's effects before its arrival scripts can name them.
fn begin_arrival(
    (InRef(tag), InRef(install)): (InRef<str>, InRef<Index>),
    mut modes: ResMut<GameModeController>,
    mut interface: ResMut<Interface>,
    mut camera: MessageWriter<CameraTarget>,
    layout_effects: Res<AreaFrameEffects>,
    grade: Res<AreaGradeSetting>,
    mut effects: ResMut<FrameEffects>,
) {
    if modes.mode() == GameMode::Loading {
        // AreaLoadSteps is the load kind that begins a fade (World::begin_area_load_steps).
        interface.loading_kind = LoadKind::AreaLoadSteps as i32;
        if modes.set_game_mode(GameMode::Explore, true, None) {
            interface.saving_flag = false;
        }
        camera.write(CameraTarget::Entered);
    }
    crate::render::frame::load_area(&mut effects, tag, &layout_effects.0, grade.0.as_ref(), install);
}

/// Replace the walked triggers before the waiting objects enter the area.
fn install_outlines(world: &mut World, outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>) {
    fn replace(
        In(outlines): In<Vec<(u32, Vec<paragon_core::math::Vec2>)>>,
        walked: Query<Entity, With<TriggerOutline>>,
        objects: Res<Objects>,
        mut commands: Commands,
    ) {
        for entity in &walked {
            commands.entity(entity).remove::<TriggerOutline>();
        }
        for (id, outline) in outlines {
            if let Some(entity) = objects.entity(id) {
                commands.entity(entity).insert(TriggerOutline(outline));
            }
        }
    }
    world
        .run_system_cached_with(replace, outlines)
        .expect("replace area trigger outlines");
}

/// Hand the layout's grid to the rules for this area (none for a level shown alone).
fn install_grid(world: &mut World, install: &Arc<Index>, area: Option<u32>) {
    let mut level_grid = std::mem::take(&mut *world.resource_mut::<crate::movement::walk::LevelGrid>());
    crate::movement::walk::install_level_grid(rules::rules_mut(world), &mut level_grid, install, area);
}
