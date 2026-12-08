//! An area's load on its level: its objects made in the script world, its placeables and creatures spawned.

use crate::camera::CameraTarget;
use crate::render::frame::AreaFrameEffects;
use crate::render::grade::AreaGradeSetting;
use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::save::savegame::{SaveTree, SavedObject, area_overlay, saved_objects};
use crate::scripting::install_data::{InstallData, with_install_data};
use crate::scripting::performer::play_rows::LoopingRows;
use crate::scripting::{ScriptCache, rules, with_world_functions};
use crate::vector::ToCore;
use crate::world::area::{Area, Fixtures, KeptArea, KeptAreas, Placed, Trigger, TriggerShape};
use crate::world::level::creature_spawn::Creature;
use crate::world::level::drawing::{DrawAssets, Drawing};
use crate::world::level::lights::LevelLights;
use crate::world::level::loader::Cache;
use crate::world::level::module_events::{ModuleLoaded, send_module_events};
use crate::world::level::{AreaToShow, Install, LevelRoot, MaterialDefinitions, ShownArea, WarmUp};
use bevy::ecs::system::{SystemParam, SystemState};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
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
/// ([`draw_area`]), its objects made after ([`make_area_contents`]), and the drawing then given what they are
/// ([`finish_area`]), the drawing's state carried between its turns ([`Pen`]); the drawing's commands are applied once
/// the list is built.
pub fn spawn_area(
    world: &mut World,
    roots: &mut QueryState<Entity, With<LevelRoot>>,
    draw: &mut SystemState<AreaDraw>,
    load: &mut SystemState<AreaLoad>,
) {
    // The parameters the load needs, without which it is not made.
    if !rules::has_rules(world) || draw.get_mut(world).is_err() || load.get_mut(world).is_err() {
        return;
    }
    let root = roots.single(world).ok();
    // The area to show is held out of the world while its load reads it.
    world.resource_scope(|world, shown: Mut<AreaToShow>| load_area(world, draw, root, shown.0.as_ref()));
}

/// [`spawn_area`]'s body, the area to show (none for a level shown alone) and the level's root held.
fn load_area(world: &mut World, draw: &mut SystemState<AreaDraw>, root: Option<Entity>, shown: Option<&Area>) {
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
        let Some(mut pen) = Pen::begin(world, draw, &install, root, area, &creature_looks) else {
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
                let Some(drawn) = pen.draw(world, draw, &install, |d| {
                    draw_area(d, area, &models, &creature_looks, &skipped)
                }) else {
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
                pen.draw(world, draw, &install, |d| finish_area(d, area, drawn, finish));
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
        pen.finish(world, draw, &install);
    }
    // The drawing's commands applied, as at the end of the load's system.
    draw.apply(world);
    let Some(area_object) = arrived else {
        warn!("area {}: not built", area.tag);
        return;
    };
    world.resource_mut::<ShownArea>().0 = Some(area_object);
    // The hero in it, and its area list the current one, which GetObjectByTag searches (World::by_tag).
    let rules = rules::rules_mut(world);
    core_area::enter_area(rules, area_object);
    if rules.ecs().resource::<PendingGameLoad>().0.is_some() {
        paragon_core::game::party::membership::adopt_party(rules, area_object);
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

/// The layout's walk grid handed to the rules for `area` (none for a level shown alone), the level's grid held out of
/// the world for the call (`walk::install_level_grid`).
fn install_grid(world: &mut World, install: &Arc<Index>, area: Option<u32>) {
    world.resource_scope(|world, mut level_grid: Mut<crate::movement::walk::LevelGrid>| {
        crate::movement::walk::install_level_grid(rules::rules_mut(world), &mut level_grid, install, area);
    });
}

/// What the area's load draws with: the commands, the install's materials, the level's light and the asset stores.
#[derive(SystemParam)]
pub struct AreaDraw<'w, 's> {
    commands: Commands<'w, 's>,
    definitions: Res<'w, MaterialDefinitions>,
    defaults: Res<'w, DefaultTextures>,
    light: Res<'w, AreaLight>,
    look: Res<'w, AreaLook>,
    level_lights: Option<Res<'w, LevelLights>>,
    assets: DrawAssets<'w>,
    bindposes: ResMut<'w, Assets<SkinnedMeshInverseBindposes>>,
    clips: crate::audio::creature_sound::NamedClips<'w>,
    graphs: ResMut<'w, Assets<AnimationGraph>>,
}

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

/// The drawing of the area shown carried between its turns, the rules changed between them: the loader's files read and
/// made ready, its pictures and clips under way on the pool, the level's lamps and probes.
struct Pen {
    root: Entity,
    cache: Cache,
    pending: Vec<crate::world::level::pictures::Pending>,
    made_clips: Vec<(Handle<AnimationClip>, crate::world::pool::Waiting<AnimationClip>)>,
    lamps: Vec<crate::world::level::lights::LevelLamp>,
    probes: Vec<crate::world::level::lights::LevelProbe>,
    fills_from: usize,
}

impl Pen {
    /// The drawing begun: the level's lamps and probes taken, each creature's files made ready on the pool, the list's
    /// clips made anew. None where the drawing's parameters are not there.
    fn begin(
        world: &mut World,
        draw: &mut SystemState<AreaDraw>,
        install: &Arc<Index>,
        root: Entity,
        area: &crate::world::area::Area,
        creature_looks: &[Option<paragon_assets::Look>],
    ) -> Option<Self> {
        let mut params = draw.get_mut(world).ok()?;
        let (lamps, fills_from, probes) = {
            // The list's clips made anew: the cache's are let go with the areas whose figures held them
            // (`anim::ClipCache`).
            params.clips.cache.clear();
            params.level_lights.as_ref().map_or_else(
                || (Vec::new(), 0, Vec::new()),
                |lights| {
                    let (lamps, fills_from) = lights.lamps_and_fills();
                    (lamps, fills_from, lights.probes.clone())
                },
            )
        };
        let mut pen = Self {
            root,
            cache: Cache::default(),
            pending: Vec::new(),
            made_clips: Vec::new(),
            lamps,
            probes,
            fills_from,
        };
        pen.turn(params, install, false, |d| {
            d.loader.prepare_creatures(
                area.creatures
                    .iter()
                    .zip(creature_looks)
                    .map(|(placed, look)| (placed.template.clone(), look.clone())),
            );
        });
        Some(pen)
    }

    /// `call` given the drawing, over the drawing's parameters fetched now, what it made carried on for the next turn.
    fn draw<T>(
        &mut self,
        world: &mut World,
        draw: &mut SystemState<AreaDraw>,
        install: &Arc<Index>,
        call: impl FnOnce(&mut Drawing<'_, '_, '_, '_>) -> T,
    ) -> Option<T> {
        Some(self.turn(draw.get_mut(world).ok()?, install, false, call))
    }

    /// The drawing ended: the pool's clips and pictures waited for and put in the assets.
    fn finish(mut self, world: &mut World, draw: &mut SystemState<AreaDraw>, install: &Arc<Index>) {
        if let Ok(params) = draw.get_mut(world) {
            self.turn(params, install, true, |_| ());
        }
    }

    /// One turn of the drawing; at the `last`, what is under way on the pool is put in the assets as the drawing and
    /// its loader end (their `Drop`s).
    fn turn<T>(
        &mut self,
        params: AreaDraw<'_, '_>,
        install: &Arc<Index>,
        last: bool,
        call: impl FnOnce(&mut Drawing<'_, '_, '_, '_>) -> T,
    ) -> T {
        let AreaDraw {
            mut commands,
            definitions,
            defaults,
            light,
            look,
            level_lights,
            mut assets,
            mut bindposes,
            mut clips,
            mut graphs,
        } = params;
        let (mut loader, _) = assets.loader(install, &definitions.0, &defaults, *look, None);
        loader.lamps = std::mem::take(&mut self.lamps);
        loader.probes = std::mem::take(&mut self.probes);
        loader.cache = std::mem::take(&mut self.cache);
        loader.pending = std::mem::take(&mut self.pending);
        let mut d = Drawing {
            loader: &mut loader,
            commands: &mut commands,
            bindposes: &mut bindposes,
            clips: &mut clips.assets,
            names: &mut clips.names,
            graphs: &mut graphs,
            cache: &mut clips.cache,
            lights: level_lights.as_deref(),
            ambient: light.ambient,
            fills_from: self.fills_from,
            root: self.root,
            made_clips: std::mem::take(&mut self.made_clips),
        };
        let answer = call(&mut d);
        if !last {
            self.made_clips = std::mem::take(&mut d.made_clips);
            drop(d);
            self.cache = std::mem::take(&mut loader.cache);
            self.pending = std::mem::take(&mut loader.pending);
            self.lamps = std::mem::take(&mut loader.lamps);
            self.probes = std::mem::take(&mut loader.probes);
        }
        answer
    }
}

/// Each placeable's model (`placeable_model`), none for one that has none.
fn placeable_models(install: &Index, area: &Area) -> Vec<Option<String>> {
    area.placeables
        .iter()
        .map(|placed| crate::world::area::placeable_model(install, &placed.template))
        .collect()
}

/// Each saved creature whose id the world already holds (a party member), which the area's load does not make again
/// (core's `saved_creature_is_made`, `CCArea::ReadCreatureList` 0x00683820).
fn creatures_made_already(world: &paragon_core::world::World, area: &Area) -> Vec<bool> {
    area.creatures
        .iter()
        .map(|placed| {
            matches!(&placed.saved, Some(SavedObject::Creature(c))
                if !paragon_core::world::area_index::saved_creature_is_made(world, c.id))
        })
        .collect()
}

/// What the drawing of the area shown made before its objects are: each placeable's entity (none for one not placed)
/// and each creature's figure (none for one not made), with the meshes drawn.
struct AreaDrawn {
    placeables: Vec<Option<Entity>>,
    creatures: Vec<Option<(Entity, Creature)>>,
    drawn: usize,
}

/// The area shown drawn, in its load's order: its placeables by their models (one with none that a save kept as an
/// entity with no mesh; one with none the area alone places is not placed), then its creatures not made already.
fn draw_area(
    d: &mut Drawing,
    area: &Area,
    models: &[Option<String>],
    creature_looks: &[Option<paragon_assets::Look>],
    skipped: &[bool],
) -> AreaDrawn {
    let mut drawn = 0;
    let mut placeables = Vec::with_capacity(area.placeables.len());
    for (placed, model) in area.placeables.iter().zip(models) {
        placeables.push(match model {
            Some(model) => {
                let (entity, count) = d.draw_placeable_as(placed, model);
                drawn += count;
                Some(entity)
            }
            None if placed.saved.is_some() => Some(d.place(format!("placeable {}", placed.template), placed)),
            None => None,
        });
    }
    let mut creatures = Vec::with_capacity(area.creatures.len());
    for ((placed, look), &skip) in area.creatures.iter().zip(creature_looks).zip(skipped) {
        creatures.push((!skip).then(|| {
            let (entity, built) = d.draw_creature(placed, look.as_ref());
            drawn += built.drawn;
            (entity, built)
        }));
    }
    AreaDrawn {
        placeables,
        creatures,
        drawn,
    }
}

/// What the drawing of the area shown is given once its objects are made: each drawn object's link to its object, a
/// placeable's hiding and use, a creature's first row, hiding and clips.
enum Finish {
    Placeable {
        entity: Entity,
        object: u32,
        hidden: bool,
        usable: bool,
    },
    Creature {
        /// Its index among the area's creatures.
        index: usize,
        object: u32,
        row: Option<i32>,
    },
}

/// The drawing of the area shown given what its objects are ([`Finish`]), in the order they were made.
fn finish_area(d: &mut Drawing, area: &Area, drawn: AreaDrawn, finish: Vec<Finish>) {
    let mut creatures = drawn.creatures;
    for f in finish {
        match f {
            Finish::Placeable {
                entity,
                object,
                hidden,
                usable,
            } => {
                if hidden {
                    d.commands.entity(entity).insert(Visibility::Hidden);
                }
                d.commands
                    .entity(entity)
                    .queue(crate::scripting::objects::drawing_of(object));
                // One with no model is not drawn as a placeable is: a body bag whose corpse has decayed is drawn by
                // `draw_made` once the save's LootableCreatureAppearanceType (+0x668) names its model
                // (`corpse_model_of`), which it does for an entity that is not `Usable`.
                if usable {
                    d.commands.entity(entity).insert(crate::world::interact::Usable);
                }
            }
            Finish::Creature { index, object, row } => {
                let (Some((entity, built)), Some(placed)) = (creatures[index].take(), area.creatures.get(index)) else {
                    continue;
                };
                if let Some(row) = row {
                    d.commands
                        .entity(entity)
                        .insert(crate::scripting::performer::play_rows::StartRow(row));
                }
                d.commands
                    .entity(entity)
                    .queue(crate::scripting::objects::drawing_of(object));
                if !placed.active {
                    d.commands.entity(entity).insert(Visibility::Hidden);
                }
                d.animate_creature(entity, placed, &built);
            }
        }
    }
}

/// What an area's load made of its objects ([`make_area_contents`]).
struct MadeObjects {
    triggers: std::collections::HashMap<u32, TriggerShape>,
    outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects of the area's own sound list, in its order.
    sounds: Vec<u32>,
    placeables: usize,
    creatures: usize,
    drawn: usize,
    /// Each restored creature's row it was saved looping, by object: kept until it is drawn (`LoopingRows`).
    looping: Vec<(u32, i32)>,
}

/// The area as an object of the script world (`CCArea::CCArea`, made by `CSAreaList::LoadAreas` 0x006FABB0 under the id
/// the save tree's struct holds, else the one its entry of the list holds, else a new one: core's `area_id_asked`): its
/// file's whole VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...), then what the save tree kept of it over those.
fn make_area_object(world: &mut paragon_core::world::World, area: &Area) -> u32 {
    let asked = paragon_core::world::transition::area_id_asked(world, &area.tag, area.saved_id); // 0x006FAC4F, 0x006FACD1
    let id = core_area::add_area_object(
        world,
        asked,
        &area.tag,
        &area.script,
        area.declared_locals(),
        area.name_strref.map(|s| s as i32),
    );
    // Built from a struct of the save tree under its saved id: its triggers and areas of effect raise no ENTER or EXIT
    // until the party is placed (`CCArea::Load` 0x0068B1B0, the word set at 0x0068B36D).
    // The rooms the party had seen in it (field 0x3E92, read by `CCArea::Load` 0x0068B1B0).
    if area.saved_id.is_some() {
        world.save_marks_mut().area_built_from_tree(id);
        world.restore_rooms_ever_seen(id, area.saved_rooms_seen.clone());
    }
    // The area's minimum creature importance (+0x23C), which its save writes (`CCArea::WriteToSave` 0x00683C80).
    if let Some(min) = area.min_importance {
        world.set_min_importance(id, min);
    }
    // What the save tree kept of the area object itself: its variables and effects, over the file's.
    if let Some((vars, effects)) = &area.saved_state {
        area_overlay::apply_area_state(world, id, vars, effects);
    }
    id
}

/// Each creature's looks, a save's where a save keeps it (`character::saved_look`).
fn creature_looks_of(install: &Index, area: &Area) -> Vec<Option<paragon_assets::Look>> {
    area.creatures
        .iter()
        .map(|placed| match &placed.saved {
            Some(SavedObject::Creature(saved)) => {
                crate::creature::character::saved_look(install, &placed.template, saved)
            } // CALL 0x006C1D1D
            _ => None,
        })
        .collect()
}

/// A creature's appearance where it is not drawn: its looks', else its template's (what the drawing's parts answer).
fn creature_appearance(install: &Index, template: &str, look: Option<&paragon_assets::Look>) -> Option<i32> {
    look.map(|l| l.appearance).or_else(|| {
        install
            .read(&format!("{template}.utc"))
            .and_then(|b| paragon_assets::Resolved::resolve(install, &b))
            .ok()
            .map(|r| r.appearance)
    })
}

/// An area's load kept: its triggers' shapes for the saves, its file for its showing and its audio ([`KeptAreas`]), and
/// its restored creatures' saved looping rows until they are drawn.
fn keep_area(
    In((area_object, area, made)): In<(u32, Area, MadeObjects)>,
    mut looping: ResMut<LoopingRows>,
    mut fixtures: ResMut<Fixtures>,
    mut kept: ResMut<KeptAreas>,
) {
    for (object, row) in made.looping {
        looping.0.keep(object, row);
    }
    fixtures.areas.insert(area_object);
    fixtures.triggers.extend(made.triggers);
    kept.0.insert(
        area_object,
        KeptArea {
            area,
            outlines: made.outlines,
            sounds: made.sounds,
        },
    );
}

/// Shared read-only context passed while populating an area's objects.
struct ContentsEnv<'a> {
    install: &'a Arc<Index>,
    script_cache: &'a ScriptCache,
    area_object: u32,
}

/// Applies a saved object's state over `id` inside the install's data context.
fn apply_saved_data(world: &mut paragon_core::world::World, install: &Arc<Index>, id: u32, saved: &SavedObject) {
    with_install_data(world, install, |f| saved_objects::apply_saved(f, id, saved));
}

/// Loads a template's script and declared locals when `file` exists.
fn template_locals(install: &Index, file: &str) -> Option<core_area::TemplateLocals> {
    paragon_data::templates::template_script(install, file).map(|tt| core_area::TemplateLocals {
        script: tt.script,
        locals: tt.locals,
    })
}

/// Registers a waiting placeable or creature in `area_object` with its initial activity.
fn add_placed_waiting(
    world: &mut paragon_core::world::World,
    area_object: u32,
    kind: ObjectType,
    placed: &Placed,
) -> u32 {
    let object = world.add_waiting(
        placed.saved.as_ref().map(SavedObject::id),
        kind,
        &placed.tag,
        &placed.template,
        area_object,
        placed.at.core(),
    );
    if let Some(a) = world.activity_mut(object) {
        a.active = placed.active;
    }
    object
}

/// An area's objects as its load makes them (`CCArea::Load` 0x0068B1B0, `CCArea::ReadFromSave` 0x006882C0), in its
/// order: waypoints, placeables, triggers, creatures, stores, then the areas of effect the save tree kept. `drawn` is
/// the drawing of the area where it is the one shown ([`draw_area`]), which is given what each object is after
/// ([`Finish`]); an area of the list in memory not shown has its objects made alone, as the engine builds every area of
/// a list at its load (`CSAreaList::LoadAreas` 0x006FABB0), and `draw_made` draws them when the party enters it.
/// `models` is each placeable's model ([`placeable_models`]).
fn make_area_contents(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    area: &Area,
    creature_looks: &[Option<paragon_assets::Look>],
    models: &[Option<String>],
    drawn: Option<&AreaDrawn>,
) -> (MadeObjects, Vec<Finish>) {
    let mut made = MadeObjects {
        triggers: Default::default(),
        outlines: Vec::new(),
        sounds: Vec::new(),
        placeables: 0,
        creatures: 0,
        drawn: drawn.map_or(0, |d| d.drawn),
        looping: Vec::new(),
    };
    let mut finish = Vec::new();
    make_waypoints(world, env, &area.waypoints);
    made.placeables = make_placeables(world, env, &area.placeables, models, drawn, &mut finish);
    make_triggers(world, env, &area.triggers, &mut made);
    info!("area {}: {} script triggers", area.tag, made.outlines.len());
    make_creatures(
        world,
        env,
        &area.creatures,
        creature_looks,
        drawn,
        &mut made,
        &mut finish,
    );
    made.sounds = make_sounds(world, env.area_object, &area.sounds);
    make_stores(world, env, &area.tag, &area.stores);
    // The areas of effect the save tree kept (#322): put back under their ids, so the effects that made them still
    // name them; the creatures inside cross into them again (savegame::restore_aoe).
    for saved in &area.saved_aoes {
        with_install_data(world, env.install, |f| {
            area_overlay::restore_aoe(f, env.area_object, saved)
        });
    }
    (made, finish)
}

/// The waypoints, objects the scripts find by tag (a transition's destination, a patrol's).
fn make_waypoints(world: &mut paragon_core::world::World, env: &ContentsEnv<'_>, waypoints: &[Placed]) {
    for wp in waypoints {
        let id = core_area::add_waypoint(
            world,
            env.area_object,
            wp.saved.as_ref().map(SavedObject::id),
            &wp.tag,
            &wp.template,
            wp.at.core(),
            wp.active,
            wp.turn.core(),
        );
        // The rest of CCObject's reader over the instance (`CCWayPoint::Load` 0x007C4520 calls `CCObject::ReadFields`
        // 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction block,
        // GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(id, &wp.instance_reactions());
        // Its map note, which the area map shows while it is enabled (CCWayPoint load, exe 0x007C4522).
        crate::ui::fog::set_map_note(world.waypoint_mut(id), wp.map_note);
        if let Some(saved) = &wp.saved {
            apply_saved_data(world, env.install, id, saved);
        }
    }
}

/// The area's placeables: inactive too, hidden (`show_active`), as creatures are: a script wakes them with
/// `SetObjectActive` (the Fade's exit, `bhm600ip_exit_fade`, by `bhm600pt_harrowing`'s
/// `DEMON_FIGHTS_MOUSE_ENDING`).
fn make_placeables(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    placeables: &[Placed],
    models: &[Option<String>],
    drawn: Option<&AreaDrawn>,
    finish: &mut Vec<Finish>,
) -> usize {
    let install = env.install;
    let mut count = 0;
    for (index, (placed, model)) in placeables.iter().zip(models).enumerate() {
        // A placeable with no model (a body bag: its appearance's ModelName is empty) is an object all the same: one
        // the save kept comes back with what it held and its link to its corpse (the area's struct lists every object
        // of the area, 0x00683C80); an entity with no mesh stands for it, as `draw_made`'s does.
        let bare = model.is_none();
        if bare && placed.saved.is_none() {
            warn!("placeable {}: no model", placed.template);
            continue;
        }
        // Drawn where the area is shown ([`draw_area`]); an area of the list not shown holds its objects alone, which
        // `draw_made` draws when it is.
        let entity = drawn.and_then(|d| d.placeables[index]);
        // As an object of the script world: its template's script and variables, its own ints
        // over them, usable with E.
        let object = add_placed_waiting(world, env.area_object, ObjectType::Placeable, placed);
        if let Some(o) = world.place_mut(object) {
            // Its facing from the area's orientation, as a waypoint's above, before anything reads it (#284). Its
            // shapes go into the physics scene turned by it once, the first frame `ground::placeable_shapes` sees the
            // object (the engine's AddToScene 0x0074F7A0, DAOLib dev/PLACEABLES.md); `places_to_world`, which then gave
            // a placeable its facing from its drawn turn (no longer: the drawing follows the place), ran in that frame
            // in no set order. So Haven's bricked doorway (facing -90, a wall-wide box) could be put in with facing 0,
            // its box laid along the alcove, where it held the hero's walk to the use spot. The walk grid's patch was
            // right: `doors::placeable_patches` stamps again when the facing changes (#80).
            // INFERRED: the engine's load sets the orientation before AddToScene (CCPlaceable's load order not read).
            o.load_rotation(placed.turn.core());
        }
        let utp = format!("{}.utp", placed.template);
        let template = {
            let _phase = paragon_assets::profile::phase("template_script utp");
            paragon_data::templates::template_script(install, &utp)
        };
        // Its Appearance, for its state controller (paragon-core's objects.rs).
        let appearance = template.as_ref().map(|t| t.appearance.unwrap_or(0));
        if let (Some(m), Some(appearance)) = (world.model_state_mut(object), appearance) {
            m.appearance = appearance;
        }
        if let Some(h) = world.placeable_mut(object) {
            // Its state from the area's InitialState, as the engine's load sets it
            // (SetPlaceableState(InitialState, 1): no transition, the state's idle and patch).
            h.load(placed.state.max(0));
            // The rooms it stands between (RoomIDs): a door's registration for the room visibility (rooms.rs).
            h.rooms.room_1 = placed.rooms.0;
            h.rooms.room_2 = placed.rooms.1;
            if bare {
                h.no_model = true;
            }
            // Its BaseType, read at the template's load into the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0): the
            // door test of slot 33's arrival (0x0074D0A0's caller 0x007AA893) and of `HasLosMask` (0x0074D28E) read it.
            if let Some(appearance) = appearance
                && let Some(base) = paragon_data::placeable_types::base_type(install, appearance)
            {
                h.base_type = Some(base);
            }
        }
        if let Some(t) = template {
            if let Some(o) = world.get_mut(object) {
                // sf-creatures: its conversation (the template's Conversation, the object's +0x3D8, in lower case:
                // `CCObject::ReadFields` 0x0069AAD0, `CopyLowered` at 0x0069B21F), which BeginConversation with none
                // named plays and HasConversation asks, which placeable_core asks before BeginConversation (the
                // basement's talking statue).
                paragon_core::world::area::load_template_dialog(o, &t.dialog);
            }
            if let Some(s) = world.script_state_mut(object) {
                s.script = t.script;
                s.locals = t.locals;
                placed.set_vars(&mut s.locals);
            }
        }
        // Its fields as the engine's load reads them (`CCPlaceable::LoadFromAreaInstance` 0x0074EFE0): the template's
        // (slot +0x1C0 at 0x0074F0BE) by its class's reader (`CCPlaceable::ReadFields` 0x00750370, core's
        // `placeable::saved::read_fields`), with the template's items at its end (0x007503A0 calling 0x00761EC0: a
        // restored one's inventory is the save's), then the .are instance's struct by the same reader (slot +0x5C, flag
        // 2, 0x0074F0FA), each field with the current value as the default: a field the instance has replaces the
        // template's and one it lacks leaves it (#275). The Circle tower's second floor's barriers are team 134 in the
        // .are and -1 in cir210ip_barrier.utp; the area script drops them on the blood mages' TEAM_DESTROYED with
        // UT_TeamAppears(134, FALSE, OBJECT_TYPE_PLACEABLE), which finds them by GetTeam (#268). Useable is the
        // engine's interactive flag (+0x42C), which a script reads with GetObjectInteractive (the Fade's portal, fire
        // and weapon racks are 0 in the .are; Eluvian's GetObjectInteractive agrees): the portal's spawn script picks
        // its effect on it (cir000ip_raw_fade_jump: 4045 active, 4046 inactive).
        with_install_data(world, install, |f| {
            f.game.tables().with_template_fields(&utp, &mut |s| {
                paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, object, s);
            });
            if placed.saved.is_none() {
                paragon_core::game::items::give_placeable_items(&mut f.game, object, &placed.template);
            }
            let instance = paragon_data::fields::InstanceFields(&placed.fields);
            paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, object, &instance); // CALL 0x0074F0FA
        });
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the placeable's ReadFields at 0x007503C9)
        // over the template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the
        // listeners, the reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(object, &placed.instance_reactions()); // call 0x007503C9
        // One a save restored: `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) with the save's struct loads the
        // template (slot +0x1C0 at 0x0074F193), then the saved state over it (`LoadFromStruct` 0x0074FE30, slot +0x88
        // at 0x0074F1A3), and only then `FinishLoad` (slot +0x1C4 at 0x0074F1D2): its action labels are those of the
        // state as saved (a chest opened, a lock picked), not the template's.
        // `CCPlaceable::FinishLoad` (0x007528D0, slot +0x1C4 at 0x0074F1D2) ends with `RefreshActionLabels(true)`
        // (0x0075298B).
        with_install_data(world, install, |f| {
            if let Some(saved) = &placed.saved {
                saved_objects::apply_saved(f, object, saved); // CALL 0x0074F1A3
            }
            f.refresh_action_labels(object, true); // CALL 0x0075298B in 0x007528D0
        });
        // One restored gets no SPAWN; the rest get theirs, once, when the area's waiting list is entered (lib-agent-2:
        // placed objects are added from the area's waiting list before the party is placed,
        // `World::enter_waiting_objects`), after its load (0x0074EFE0) is done: an instance whose EnabledEvents
        // switches SPAWN off gets none.
        if placed.saved.is_some() {
            world.mark_spawned(object);
        }
        count += 1;
        let Some(entity) = entity else {
            continue;
        };
        finish.push(Finish::Placeable {
            entity,
            object,
            hidden: !world.activity(object).is_some_and(|o| o.active),
            usable: !bare,
        });
        if !bare {
            // Its model made: `CCPlaceable::OnModelReady` (0x00751FB0), which the model's load calls back.
            with_install_data(world, install, |f| f.on_model_ready(object, false));
        }
    }
    count
}

/// Triggers after waypoints and placeables (`CCArea::ReadFromSave` 0x006882C0: waypoints 0x00688533, placeables
/// 0x0068867F, triggers 0x00688688, creatures 0x00688691, sounds 0x0068869A, stores 0x006886A3, areas of effect
/// 0x006886AC), so that the new ids each trigger takes come in the same order. Every trigger is an object of the area,
/// the reverb and sounds regions (3, 4) too (`CCArea::ReadTriggerList` 0x00687AC0); only those placed from a template
/// and music regions (kind 5) go on `made.outlines` (`CCTrigger::SetLocation` 0x0079B6B0).
fn make_triggers(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    triggers: &[Trigger],
    made: &mut MadeObjects,
) {
    let install = env.install;
    for t in triggers {
        let utt = (t.kind < 0).then(|| format!("{}.utt", t.placed.template));
        let id = core_area::add_trigger(
            world,
            env.area_object,
            core_area::TriggerObject {
                restored: t.placed.saved.is_some(),
                class: t.class,
                tag: &t.placed.tag,
                template: &t.placed.template,
                at: t.placed.at.core(),
                active: t.placed.active,
                template_locals: utt.as_deref().and_then(|u| template_locals(install, u)),
                region_script: &t.script,
                reactions: &t.placed.instance_reactions(),
            },
            |locals| t.placed.set_vars(locals),
            // `CCTrigger::ReadFields` (0x007993C0) over its template, which a scripted trigger has.
            |read| {
                if let Some(u) = &utt {
                    paragon_data::fields::with_template_fields(install, u, read);
                }
            },
        );
        // Its orientation as placed or saved (the common read 0x00698ED0), which a save writes back.
        if let Some(o) = world.place_mut(id) {
            o.load_rotation(t.placed.turn.core());
        }
        if let Some(saved) = &t.placed.saved {
            apply_saved_data(world, install, id, saved);
        }
        if core_area::on_area_trigger_list(t.kind) && t.outline.len() >= 3 {
            made.outlines.push((id, t.outline.iter().map(|p| p.core()).collect()));
        }
        made.triggers.insert(id, t.shape());
    }
}

/// The area's creatures, skipping saved party members the world already holds.
fn make_creatures(
    world: &mut paragon_core::world::World,
    env: &ContentsEnv<'_>,
    creatures: &[Placed],
    creature_looks: &[Option<paragon_assets::Look>],
    drawn: Option<&AreaDrawn>,
    made: &mut MadeObjects,
    finish: &mut Vec<Finish>,
) {
    let (install, script_cache, area_object) = (env.install, env.script_cache, env.area_object);
    for (index, (placed, look)) in creatures.iter().zip(creature_looks).enumerate() {
        // A saved creature whose id the world already holds (a party member) is not made again (core's
        // `saved_creature_is_made`, `CCArea::ReadCreatureList` 0x00683820): the area shown's were found before its
        // drawing ([`creatures_made_already`]), which drew none of them.
        let drawn_as = drawn.map(|d| d.creatures[index].as_ref());
        match drawn_as {
            Some(None) => continue,
            None => {
                if let Some(SavedObject::Creature(c)) = &placed.saved
                    && !paragon_core::world::area_index::saved_creature_is_made(world, c.id)
                {
                    continue;
                }
            }
            Some(Some(_)) => {}
        }
        let drawn_as = drawn_as.flatten();
        debug!("creature {} at {:?}", placed.template, placed.at);
        // Its appearance as drawn, else as its looks or its template give it.
        let appearance = match drawn_as {
            Some((_, built)) => built.appearance,
            None => creature_appearance(install, &placed.template, look.as_ref()),
        };
        made.creatures += 1;
        // Every creature is an object of the script world, drawn or not, active or not (a script
        // wakes the inactive with SetObjectActive: the Fade's demons, Mouse's other shapes).
        let object = add_placed_waiting(world, area_object, ObjectType::Creature, placed);
        // Its script and its template's variables, the instance's ints over them; then the
        // engine's EVENT_TYPE_SPAWN (3), which the creature's script (creature_core) handles.
        let utc = format!("{}.utc", placed.template);
        let mut template = {
            let _phase = paragon_assets::profile::phase("template_script utc");
            paragon_data::templates::template_script(install, &utc)
        };
        // The template load's sound set (0x006C06F0): its default and its set, a save's laid over them below.
        if let Some(t) = &template {
            paragon_core::world::creature::set_sound_set::load_sound_set(world, object, &t.sound_set);
        }
        if let Some(s) = world.script_state_mut(object) {
            if let Some(t) = template.as_mut() {
                s.script = std::mem::take(&mut t.script);
                s.locals = std::mem::take(&mut t.locals);
            }
            placed.set_vars(&mut s.locals);
        }
        if let Some(m) = world.model_state_mut(object) {
            m.appearance = appearance.unwrap_or(0);
        }
        let mut template_abilities = Vec::new();
        let mut template_state = Vec::new();
        let mut instance_state = Vec::new();
        let mut start_row = None;
        if let Some(kind) = world.get(object).map(|o| o.kind) {
            // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9),
            // perception range (`CCCreatureStats::LoadFromTemplate` 0x0071F520), Importance (+0xCF8), and
            // WeaponsDrawn (combat data +0xA, kept for the idle re-check `scripting::idle_twitch`).
            if let Some(c) = world.creature_mut(object) {
                if let Some(t) = &template {
                    c.morph_name = paragon_core::animation::character::set_morph_name(&t.head_morph).to_owned();
                    if let Some(range) = t.perception_range {
                        c.perception.set_range(range);
                    }
                }
                if let Some(importance) = placed.importance {
                    c.profile.importance = importance;
                }
                if placed.weapons_drawn {
                    c.combat.set_keeps_weapons_drawn(true);
                }
            }
            if let Some(t) = template {
                // sf-creatures (#18): kept with the object, as CreateObject keeps a made one's, so that it is drawn
                // with it in another area (draw_made): the camp's recruits in the Wilds, where
                // pre200pt_dying_soldier's UT_Talk(oJory, oPC) found none. With HasConversation's answer, as a
                // placeable's, and in lower case (0x006C0B87).
                if let Some(o) = world.get_mut(object) {
                    paragon_core::world::area::load_template_dialog(o, &t.dialog);
                }
                template_state = t.state;
                template_abilities = t.abilities;
            }
            // Its own TeamId, Rank, TreasureCategory and IsSelectable over its template's, as CCCreature::ReadFields
            // 0x006C06F0 reads the .are instance (area.rs's instance_state; #275): stored with the template's below.
            instance_state = placed.instance_state(kind);
        }
        // CCObject's part of the template's read (`CCObject::ReadFields` 0x0069AAD0, the first call of
        // `CCCreature::ReadFields` 0x006C06F0 at 0x006C0745): GroupId, TeamId into both teams, Plot, Immortal,
        // IsDestroyable, the name (LocName) and InteractRadius, before the instance's.
        paragon_data::fields::with_template_fields(install, &utc, &mut |s| {
            paragon_core::world::state::object::saved::read_fields(world, object, s);
        });
        // The template's state, then the instance's over it, each by its record's path (its standing's or its own):
        // neither names the dialog, the perception range, the importance or the drawn weapons set above.
        for (key, v) in template_state.into_iter().chain(instance_state) {
            world.set_object_field(object, key, paragon_core::world::state::record::Value::Int(v));
        }
        // Its appearance sized with the template's gender (`CAppearance::ReadFromGff3` 0x00748AE0: `SetGender`, then
        // `SizeFromAprBase` 0x00748A40); a save's read below sizes it again for the saved type.
        paragon_core::world::creature::appearance::size_from_apr_base(world, &InstallData::new(install, None), object);
        // Its InteractRadius (+0x3CC, CCObject's part of the reader 0x0069AAD0): the instance's where it has one.
        if let Some(r) = placed.fields.interact_radius
            && let Some(o) = world.place_mut(object)
        {
            o.interaction_radius = r;
        }
        // The template's lists (`LoadTemplateAbilityLists` 0x0071F1F0, from `LoadFromTemplate`), before its items: each
        // ability given with its passive, or, for a creature a save restores, quietly (`CCCreature::Load` 0x006ABDC0
        // holds the loading word across the template's lists and the save's).
        let how = if placed.saved.is_some() {
            paragon_core::game::abilities::giving::Acquisition::FromSave
        } else {
            paragon_core::game::abilities::giving::Acquisition::Live
        };
        with_world_functions(world, install, script_cache, None, |f| {
            paragon_core::game::abilities::lists::give_template_abilities(
                &mut f.game,
                object,
                &template_abilities,
                how,
            );
        });
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the creature's ReadFields at 0x006C0745)
        // over the template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the
        // listeners, the reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(object, &placed.instance_reactions()); // call 0x006C0745
        // Its GroupId, read by `CCCreature::ReadFields` (0x006C0833) through `SetGroupId`: its IsHostile is cached
        // then.
        paragon_core::game::combat::perception::cache_hostility(world, object);
        if let Some(saved) = &placed.saved {
            // Restored from a save: its values as saved over its template's, and no SPAWN, no template items
            // (its equipment and backpack are the save's) and no CREATURE_SPAWN_DEAD.
            world.mark_spawned(object);
            // With the scripts: the restore of its equipment delivers EQUIP at once to its script, as the exe's
            // Equipment loader does (0x00797D10 -> 0x006C16E0), and player_core's handler puts a worn item set's bonus
            // on it (#422).
            with_world_functions(world, install, script_cache, None, |f| {
                saved_objects::apply_saved(f, object, saved);
            });
            // The row it was saved looping (`CCObject::LoadFromStruct` 0x00698ED0, 0x00698F90 to 0x00699045), where the
            // save has one, played again in place of the pause its drawing stood it in: a creature saved sitting sits
            // (#566). The exe asks for an animation base, which every creature has (made with its template's read,
            // 0x006C06F0); here the row is kept until the creature is drawn, now for the area shown, when it is entered
            // for another of the list (`give_kept_rows`, #571).
            if let SavedObject::Creature(c) = saved
                && let Some(row) = c.looping_animation
            {
                made.looping.push((object, row as i32));
            }
        } else {
            // Its first entry (add-to-area 0x006B6BC0: +0xC54 still 0, as an area's placed creatures keep it) queues
            // its SPAWN to itself, the event naming no creator, when the area's waiting list is entered (DAOLib
            // dev/LOAD_EVENTS.md "SPAWN at the first entry"; `World::enter_waiting_objects`).
            {
                let _phase = paragon_assets::profile::phase("give_template_items");
                // With the scripts: an equipped item's property effects (a weapon's -1 Dexterity, its armour
                // penetration) are scripted effects, whose APPLY_EFFECT runs rules_core's handler (the modifier
                // is that script's ApplyEffectModifyProperty), as on any equip. The area load's equip is any equip:
                // the creature's read of its template (`CCCreature::ReadFields` 0x006C06F0, which ends in
                // `LoadEquipItemList` 0x006BCC30 with bReplaceInventory) makes each `Equip_ItemList` item and calls
                // `CCCreature::Equip` (0x006BC7F0), whose add to the equipment runs the on-equip
                // (`CCCreature::OnItemEquipped` 0x006C16E0) for the active set: the item's stats (0x0071B3C0) and its
                // properties' effects (`CCItem::ApplyProperties` 0x00759A40) while the creature's +0xC58 is 0 (it is 1
                // only inside a saved game's `CCCreature::Load` 0x006ABE40, so that a restored creature's stats are
                // not doubled), then EQUIP, delivered at once to the creature's script. Without a script
                // runner the effect was listed and its modifier never made; the later material scaling
                // (`scale_equipped_items`: stats off, stats on) then took off what was never put on, and the native
                // came out at the template's base. Vanilla's native alpha: Dexterity 18 on base 19, armour
                // penetration 0.5 (DAOParagonEngine #22).
                with_world_functions(world, install, script_cache, None, |f| {
                    paragon_core::game::items::inventory::load_items_from_template(
                        &mut f.game,
                        object,
                        &placed.template,
                        true,
                    );
                    // CREATURE_SPAWN_DEAD read inside the instance's read, after its equipment and before its ambient
                    // idle (`CCCreature::ReadFields` 0x006C06F0 with flags 2: `ApplySpawnDead` 0x006BF710 called after
                    // `LoadEquipItemList`), so before `RestoreState` and before its SPAWN is queued.
                    paragon_core::game::effects::death::spawn_dead(&mut f.game, object);
                    // `CCArea::CreateObjectFromTemplate` (0x0068631A) ends in `RestoreState` (0x006A8AC0).
                    paragon_core::world::creature::restore_state::restore_state(f.game.world, object);
                });
            }
            // Its ambient idle (`ChooseAmbientIdle` 0x006A26D0, at the end of the template's read, 0x006C0BB1): the
            // first pose of its AMBIENT_ANIM_PATTERN as its next animation, where its ambient state has ENABLED and
            // SPAWNSTART. It asks `CCObject::IsAnimationLooping` (0x00695390) whether a pose loops, of a base made by
            // the same read (`CreateAnimBase` 0x00694DB0) whose model is not yet built: `AnimBase::IsAnimationLooping`
            // (0x00A5E940) answers by the table's Type bit alone (0x00A5E947).
            let data = InstallData::new(install, None);
            start_row = paragon_core::game::creature_update::ambient_idle_row(
                world,
                &data,
                object,
                &|r| paragon_core::animation::is_animation_looping(&data, r, None),
                &|r| paragon_core::game::performing::row_transition(&data, r),
            );
        }
        // The load's last step (`CCCreature::OnCreated` 0x006C2010), after the equipment, whose equip events sheathe
        // (`refresh_wielded_weapons`): the PHYSICS_DISABLED local's controller count, its model loaded (`OnModelLoaded`
        // 0x006C04C0 in its first mode: a template with WeaponsDrawn raises the draws of both hands at once, with no
        // clip, and the statue byte is given again to SetIsStatue) and a restored body's interactive effect.
        with_world_functions(world, install, script_cache, None, |f| {
            paragon_core::world::creature::model_loaded::on_created(&mut f.game, object);
        });
        if drawn_as.is_some() {
            finish.push(Finish::Creature {
                index,
                object,
                row: start_row,
            });
        }
    }
}

/// The sound objects of the area's own list (`CCArea::ReadSoundList` 0x0067DA40), objects of the area under the ids
/// they were read with, which the scripts' sound commands reach and the audio host follows (`ambience.rs`). A sounds
/// region's objects stay the audio host's: they are never added to the area (0x0079A620).
fn make_sounds(
    world: &mut paragon_core::world::World,
    area_object: u32,
    sounds: &[paragon_assets::AreaSound],
) -> Vec<u32> {
    sounds
        .iter()
        .map(|s| {
            core_area::add_sound(
                world,
                area_object,
                core_area::SoundObject {
                    // An entry without an ObjectId (0) takes a new one, as the exe's -1 does (`CGameObject`'s
                    // constructor).
                    id: (s.id != 0).then_some(s.id),
                    tag: &s.tag,
                    at: paragon_core::math::Vec3::from_array(s.at),
                    turn: paragon_core::math::Quat::from_array(s.turn),
                    active: s.active,
                },
            )
        })
        .collect()
}

/// The stores (#148): objects the merchants' plots find by tag (`store_` and the merchant's), each loaded by core's
/// store load from its template and, for one a save kept (#154), the save. A store reads no ObjectID from a save: it
/// gets a new id at each load (SAVES.md). One whose template does not load is not placed, its id spent (`add_store`,
/// `CCArea::ReadStoreList` 0x0067AC00).
fn make_stores(world: &mut paragon_core::world::World, env: &ContentsEnv<'_>, area_tag: &str, stores: &[Placed]) {
    let (install, area_object) = (env.install, env.area_object);
    for st in stores {
        let utm = format!("{}.utm", st.template);
        let Some(id) = core_area::add_store(
            world,
            area_object,
            &st.tag,
            &st.template,
            st.at.core(),
            st.active,
            template_locals(install, &utm),
            |locals| st.set_vars(locals),
            |read| {
                paragon_data::fields::with_template_fields(install, &utm, read);
            },
        ) else {
            continue;
        };
        // The rest of CCObject's reader over the instance (`Store::ReadFields` 0x007EBDD0, slot +0x5C at 0x007EB94E,
        // calls `CCObject::ReadFields` 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the
        // listeners, the reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.read_instance_reactions(id, &st.instance_reactions());
        if let Some(saved) = &st.saved {
            apply_saved_data(world, install, id, saved);
        } else {
            // DAOLib's area reader gives a store's instance only its placement and variables, so the area's own fields
            // for the store (0x007EB7F0, flags 2) come empty.
            let template = paragon_data::templates::store_template(install, &st.template);
            with_install_data(world, install, |f| {
                paragon_core::game::store::load::load(
                    &mut f.game,
                    id,
                    template.as_ref(),
                    paragon_core::game::store::load::Source::Area(&Default::default()),
                )
            });
        }
    }
    if !stores.is_empty() {
        info!("area {area_tag}: {} stores", stores.len());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use paragon_core::world::state::object::ObjectType;

    /// The estate of #580, whose kitchen door (`genip_door_fer_lrg2`, a `genip_door_fer_lrg` of appearance 7) a
    /// restored game's hero could not walk through once opened.
    const ESTATE: &str = "den211ar_arl_eamon_estate_1";
    const KITCHEN_DOOR: &str = "genip_door_fer_lrg2";
    /// The id the restored kitchen door is saved under in these tests: any id the area's own objects do not take.
    const SAVED_DOOR_ID: u32 = 0x0007_0001;
    /// StateCnt_Door's row 2, Open (BlockVis 0), the state the door is saved in.
    const DOOR_OPEN: i32 = 2;
    /// The door's health as saved: placeable_types' Health of its type (row 7), whole.
    const DOOR_HEALTH: f32 = 100.0;

    #[test]
    fn installing_outlines_replaces_the_walked_triggers_immediately() {
        let mut world = World::new();
        world.init_resource::<Objects>();
        let old = world.spawn(TriggerOutline(Vec::new())).id();
        let new = world
            .spawn(paragon_core::world::state::object_table::ObjectId(400))
            .id();
        let outline = vec![paragon_core::math::Vec2::new(1.0, 2.0)];

        install_outlines(&mut world, vec![(400, outline.clone()), (401, outline.clone())]);

        assert!(world.get::<TriggerOutline>(old).is_none());
        assert_eq!(world.get::<TriggerOutline>(new).unwrap().0, outline);
    }

    /// The ids of `area`'s placeables, made in a world of their own as the area's load makes them
    /// ([`make_area_contents`], none drawn), whose type is a door (`placeable_types` BaseType 1).
    fn doors_made(install: &Arc<Index>, area: &Area) -> (paragon_core::world::World, Vec<u32>) {
        let mut world = paragon_core::world::World::default();
        let area_object = make_area_object(&mut world, area);
        let looks = creature_looks_of(install, area);
        let models = placeable_models(install, area);
        let cache = ScriptCache::default();
        let env = ContentsEnv {
            install,
            script_cache: &cache,
            area_object,
        };
        make_area_contents(&mut world, &env, area, &looks, &models, None);
        let doors = world
            .ids()
            .into_iter()
            .filter(|&id| {
                world.get(id).is_some_and(|o| o.kind == ObjectType::Placeable)
                    && world.model_state(id).is_some_and(|m| {
                        paragon_data::placeable_types::base_type(install, m.appearance)
                            == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE)
                    })
            })
            .collect();
        (world, doors)
    }

    /// `CCPlaceable::ReadFields` (0x00750370) writes the BaseType byte (+0x638) at the template's load, the area's
    /// placeables and a save's restored ones alike (`LoadFromAreaInstance` 0x0074EFE0 loads the template before the
    /// save's struct), so every door of the area answers the door test on the byte alone, with no tables
    /// (`door::is_door` with none, as the walk grid's `ApplyWalkPatch` 0x0074DBA0 asks it). #580: an opened door that
    /// was no door to a test without the tables kept its `.phy` mask and held the walk at its doorway; a byte lost on
    /// the load fails here, not in a play.
    #[test]
    fn an_areas_doors_and_its_restored_doors_hold_their_base_type_byte() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let area = crate::world::area::Area::read(&install, ESTATE).expect("the estate");
        let (world, doors) = doors_made(&install, &area);
        assert!(!doors.is_empty(), "the estate has doors");
        for id in &doors {
            assert!(
                paragon_core::world::objects::door::is_door(&world, None, *id),
                "the area's door {} holds its byte",
                world.get(*id).map_or("?", |o| o.tag.as_str())
            );
        }
        // The kitchen door restored from a save, opened (state 2), as a save's area struct gives it.
        let door = area
            .placeables
            .iter()
            .find(|p| p.tag == KITCHEN_DOOR)
            .expect("the kitchen door");
        let mut restored = area.clone();
        let saved = paragon_assets::save::SavedArea {
            tag: area.tag.clone(),
            placeables: vec![paragon_assets::save::SavedPlaceable {
                id: SAVED_DOOR_ID,
                template: format!("{}.utp", door.template),
                tag: door.tag.clone(),
                position: door.at.to_array(),
                orientation: door.turn.to_array(),
                state: DOOR_OPEN,
                useable: true,
                active: true,
                health: DOOR_HEALTH,
                max_health: DOOR_HEALTH,
                event_script: "placeable_core".to_owned(),
                ..Default::default()
            }],
            ..Default::default()
        };
        crate::save::savegame::area_overlay::overlay_area(&mut restored, &saved, 0);
        let (world, doors) = doors_made(&install, &restored);
        assert_eq!(doors, [SAVED_DOOR_ID], "the restored kitchen door, under its saved id");
        assert!(
            paragon_core::world::objects::door::is_door(&world, None, SAVED_DOOR_ID),
            "the restored kitchen door holds its byte"
        );
    }
}
