//! An area's load on its level: its objects made in the script world, its placeables and creatures spawned.

use crate::render::material::DefaultTextures;
use crate::render::render_path::{AreaLight, AreaLook};
use crate::vector::ToCore;
use crate::world::level::drawing::{DrawAssets, Drawing};
use crate::world::level::lights::LevelLights;
use crate::world::level::loader::{Cache, Loader};
use crate::world::level::module_events::{ModuleLoaded, send_module_events};
use crate::world::level::{AreaToShow, Install, LevelRoot, MaterialDefinitions, ShownArea, WarmUp};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::prelude::*;
use daolib_sys::Index;
use paragon_data::tables::Tables;

/// What the area places, on its level: its placeables by their models and its active creatures
/// assembled from their templates, each where the area puts it and turned as it says, in the
/// level's (the game's) space. A humanoid stands in the humanoid blend tree's "pause", the rest
/// every animation returns to (mh_m.p.ani, from a random phase), and one whose template enables
/// the ambient system plays its pattern's batches (ambient.rs). The overlay tree's head and eyes
/// (mh_o.headmid) are not layered on yet.
///
/// The area is one of an area list (`CSAreaList`, module +0x2CC): a list's load builds every area of it (the swap's step 9,
/// `CSAreaList::LoadAreas` called at 0x006C8D5F; each area made at 0x006FAD72 and loaded at 0x006FAD84, its struct in the save
/// tree found at 0x006FACBB and an area already made found at 0x006FACDF), the one shown drawn and the others made alone.
pub fn spawn_area(
    mut commands: Commands,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    defaults: Res<DefaultTextures>,
    light: Res<AreaLight>,
    look: Res<AreaLook>,
    shown: Res<AreaToShow>,
    level_lights: Option<Res<LevelLights>>,
    roots: Query<Entity, With<LevelRoot>>,
    mut assets: DrawAssets,
    mut bindposes: ResMut<Assets<SkinnedMeshInverseBindposes>>,
    mut clips: crate::audio::creature_sound::NamedClips,
    mut graphs: ResMut<Assets<AnimationGraph>>,
    mut world: ResMut<crate::scripting::ScriptWorld>,
    (layout_effects, grade): (
        Res<crate::render::frame::AreaFrameEffects>,
        Res<crate::render::grade::AreaGradeSetting>,
    ),
    (
        mut module_loaded,
        mut shown_area,
        warm,
        mut script_cache,
        mut fixtures,
        mut kept,
        tree,
        mut camera,
        mut level_grid,
        mut looping,
    ): (
        ResMut<ModuleLoaded>,
        ResMut<ShownArea>,
        Option<Res<WarmUp>>,
        ResMut<crate::scripting::ScriptCache>,
        ResMut<crate::world::area::Fixtures>,
        ResMut<crate::world::area::KeptAreas>,
        Res<crate::save::savegame::SaveTree>,
        MessageWriter<crate::camera::CameraTarget>,
        ResMut<crate::movement::walk::LevelGrid>,
        ResMut<crate::scripting::performer::play_rows::LoopingRows>,
    ),
) {
    let (Some(area), Ok(root)) = (&shown.0, roots.single()) else {
        // A level shown with no area: its grid under none.
        if shown.0.is_none() {
            crate::movement::walk::install_level_grid(&mut world.0, &mut level_grid, &install.0, None);
        }
        return;
    };
    if let Some(handle) = warm.and_then(|w| w.0.lock().ok()?.take()) {
        let _phase = daolib_sys::profile::phase("waiting for the warm-up");
        let _ = handle.join();
    }
    let _phase = daolib_sys::profile::phase("spawn_area (self)");
    // An area of the list in memory is entered as it is: every area of a list is built at the list's load
    // (`CSAreaList::LoadAreas` 0x006FABB0) and kept until the list is dropped (0x006FBEE0), so a transition within the list
    // finds its objects made (`draw_made` draws them). Another list's area is built from the save tree's struct
    // (transition.rs), as a first visit is from its file, under the ids the tree kept.
    let kept_area =
        paragon_core::world::transition::area_named(&world.0, &area.tag).filter(|id| kept.0.contains_key(id));
    // The module's load, as the engine raises it (lib-agent-2, 0x00605430), before any area of the list is made (the game
    // load's step 8, ahead of its step 0x11): MODULE_LOAD (20) and, for a new game, MODULE_START (19), to the module
    // (world::area::send_module_events queues them with the module as the target and no script of their own, so the
    // queue's drain runs the target's event script). That script is the campaign's (singleplayer.cif through core's
    // CampaignOf, scripting::world_of_campaign: sp_module), so they reach it. The hero's event script is
    // default_player.utc's, given when the world is made (scripting::world_of_campaign).
    if paragon_core::world::area::module_events_due(module_loaded.sent, module_loaded.held) {
        module_loaded.sent = true;
        let (from_save, cache) = (world.0.save_marks.loaded_from_save(), &mut *script_cache);
        send_module_events(&mut world.0, from_save, &install.0, cache, None); // CALL 0x00605430 at 0x006C7B83
        // The game load's step 0xB, once a load (CALL 0x0069DBB0 at 0x006C7F2B): the hero's module ENTER (and DEATH).
        if !paragon_core::game::party::player::load_from_savegame(&mut world.0) {
            // `FailLoad(0x23)`, the CALL of 0x006C5A60 in `UpdateGameLoad` (0x006C76F0).
            let failure = world.0.fail_load(paragon_core::gui::mode_effects::FAIL_CHARACTER);
            warn!(
                "game load: the party's hero is not made ({})",
                failure.reason.unwrap_or_default()
            );
        }
    }
    // The area arrived in: kept with the list in memory, else made in its entry's turn of the list's load.
    let mut arrived = kept_area;
    if let Some(kept_area) = kept_area.and_then(|id| kept.0.get(&id)) {
        // Its script triggers' outlines, the regions a creature is sought in while it is shown (aoe.rs `regions_at`).
        world.0.triggers = kept_area.outlines.clone();
        info!("area {}: entered as the list in memory keeps it", area.tag);
    } else {
        let (lamps, fills_from) = level_lights
            .as_ref()
            .map_or((Vec::new(), 0), |lights| lights.lamps_and_fills());
        let mut loader = Loader {
            install: &install.0,
            shared: install.0.clone(),
            definitions: &definitions.0,
            meshes: &mut assets.meshes,
            standard: &mut assets.standard,
            statics: &mut assets.statics,
            instances: &mut assets.instances,
            terrains: &mut assets.terrains,
            skies: &mut assets.skies,
            clouds: &mut assets.clouds,
            vistas: &mut assets.vistas,
            distortions: &mut assets.distortions,
            waters: &mut assets.waters,
            flows: &mut assets.flows,
            lavas: &mut assets.lavas,
            characters: &mut assets.characters,
            images: &mut assets.images,
            defaults: &defaults,
            lamps,
            probes: level_lights.as_ref().map(|l| l.probes.clone()).unwrap_or_default(),
            look: *look,
            cache: Cache::default(),
            pending: Vec::new(),
        };
        // Each creature's looks, a save's where a save keeps it (`character::saved_look`), and its files made ready on the
        // pool while the placeables are drawn.
        let creature_looks = creature_looks_of(&install.0, area);
        loader.prepare_creatures(
            area.creatures
                .iter()
                .zip(&creature_looks)
                .map(|(placed, look)| (placed.template.clone(), look.clone())),
        );
        // The list's clips made anew: the cache's are let go with the areas whose figures held them (`anim::ClipCache`).
        clips.cache.clear();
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
            fills_from,
            root,
            made_clips: Vec::new(),
        };

        // The list's areas, each made and loaded in its entry's turn (`CSAreaList::LoadAreas` 0x006FABB0, the swap's step
        // 9): the one shown drawn, the others' objects made and none drawn; then every area's waiting placeables and
        // creatures entered with their SPAWNs, in the list's order, before the area's load events (step 0xB,
        // `IsAnyObjectLoading` 0x006C6EE0, core's `World::enter_waiting_objects`).
        let detail = world.0.interface.graphics_detail_level;
        let to_build = paragon_core::world::transition::areas_to_build(&world.0, &area.tag); // CALL 0x006C8D5F
        let mut built = Vec::new();
        for tag in to_build {
            if tag.eq_ignore_ascii_case(&area.tag) {
                let area_object = make_area_object(&mut world.0, area); // CALL 0x006FAD72
                arrived = Some(area_object);
                built.push(area_object);
                let made = make_area_contents(
                    &mut world,
                    &install,
                    &mut script_cache,
                    area,
                    area_object,
                    &creature_looks,
                    Some(&mut d),
                );
                info!(
                    "area {}: {} placeables and {} creatures placed, {} meshes",
                    area.tag, made.placeables, made.creatures, made.drawn
                );
                // The area's script triggers and their outlines, which a creature's regions are sought among (aoe.rs
                // `regions_at`).
                world.0.triggers = made.outlines.clone();
                keep_area(
                    &mut fixtures,
                    &mut kept,
                    &mut looping.0,
                    area_object,
                    area.clone(),
                    made,
                );
                continue;
            }
            let mut other = match crate::world::area::Area::read(&install.0, &tag) {
                Ok(other) => other,
                Err(e) => {
                    warn!("area list: {tag}: {e}");
                    continue;
                }
            };
            match tree.area(&other.tag) {
                Some(saved) => crate::save::savegame::area_overlay::overlay_area(&mut other, &saved, detail), // CALL 0x0068B383
                None => other.select_creatures(detail), // CALL 0x00688691
            }
            let other_object = make_area_object(&mut world.0, &other); // CALL 0x006FAD72
            built.push(other_object);
            let looks = creature_looks_of(&install.0, &other);
            let made = make_area_contents(
                &mut world,
                &install,
                &mut script_cache,
                &other,
                other_object,
                &looks,
                None,
            );
            info!(
                "area list: {} built with {} placeables and {} creatures, not shown",
                other.tag, made.placeables, made.creatures
            );
            keep_area(&mut fixtures, &mut kept, &mut looping.0, other_object, other, made);
        }
        let data = crate::scripting::install_data::InstallData::new(&install.0, None);
        world.0.enter_waiting_objects(&built, &data); // CALL 0x0067F420 for each area, from 0x006C6EE0
    }
    let Some(area_object) = arrived else {
        warn!("area {}: not built", area.tag);
        return;
    };
    shown_area.0 = Some(area_object);
    // The hero in it, and its area list the current one, which GetObjectByTag searches (World::by_tag).
    paragon_core::world::area::enter_area(&mut world.0, area_object);
    if world.0.game_load_held() {
        paragon_core::game::party::membership::adopt_party(&mut world.0, area_object);
        // The load's worker leaves the loading mode's LOD gate set (0x006C65C6): the saved game's load runs in the mode the
        // controller entered for its request.
        world.0.set_loading_lod();
    }
    // After the creatures' SPAWNs: the hero ENTERs the area, then the area's load steps follow.
    // The module's ENTER is the game load's (`CCPlayer::LoadFromSavegame` 0x0069DBB0, with the module's events above), not
    // an area's.
    // The load's routine is over and the area's load steps follow: the kind 6 set (`SetLoadKind` 0x006C63F0 from the routine's
    // end), whose `BeginFade` (0x006C60F0) re-targets the explore camera at the controlled creature, sets its reset and lands it
    // with one long step: `Camera::begin_fade`, which waits in the camera for the creature to be followed (spawned after the
    // area in a transition). `SetTarget` 0x007EE840 is called at 0x006C610B, `CameraRig::Update` 0x006C4C60 at 0x006C613D.
    // The layout's walk grid the area's, its objects stamped on it, before the load steps' scripts run.
    crate::movement::walk::install_level_grid(&mut world.0, &mut level_grid, &install.0, Some(area_object));
    if world.0.begin_area_load_steps() {
        camera.write(crate::camera::CameraTarget::Entered);
    }
    // The area's frame effects, made once at its first showing (`CCArea::ApplyAreaDataGrade` 0x0067AFD0): before the
    // arrival selects them and its scripts can name them.
    crate::render::frame::load_area(
        &mut world.0.frame_effects,
        &area.tag,
        &layout_effects.0,
        grade.0.as_ref(),
        &install.0,
    );
    // The start menu's stage: no module is loaded under the pregame mode, so its area hears nothing until New Game's load
    // (savegame::loading::new_game_routine) places the party and runs its load steps.
    if module_loaded.held {
        return;
    }
    // The party placed (`PlaceParty` 0x006C73C0): the controlled creature's ENTER queued (`CCArea::AddObject` 0x0068BF90),
    // after the SPAWNs, with what a save's load or a list swap does round it (core's `save::game_load`): a saved game's
    // events taken back first, its selection after.
    let restored = world.0.place_party_after_load(area_object, |w| {
        paragon_core::world::area::arrive(w, area_object);
    });
    if restored > 0 {
        info!("load: {restored} events queued again from the save");
    }
    // The area's load steps (`GameModeLoading::AreaLoadSteps` 0x006C8EF0, the CALL at 0x006C9705): the world map's pins
    // and POSTTRANSITION, then the area's SPECIAL, PRELOADEXIT and POSTLOADEXIT (40, 38 and 39; 41, 42 and 43 after a saved
    // game's load). Paragon has its rooms in at once.
    // Step 3's AREALOAD_SPECIAL runs at once on the area's script, before the drain that delivers ENTER and PRELOADEXIT.
    let saved = world.0.save_marks.loaded_from_save();
    paragon_core::world::area::area_load_steps(&mut world.0, saved, &mut |w, area, special| {
        crate::scripting::with_world_functions(w, &install.0, &mut script_cache, None, |f| {
            f.run_event_script(area, special); // CALL 0x0067F180 at 0x0067F275
        });
    });
}

/// What an area's load made of its objects ([`make_area_contents`]).
struct MadeObjects {
    triggers: std::collections::HashMap<u32, crate::world::area::TriggerShape>,
    outlines: Vec<(u32, Vec<paragon_core::math::Vec2>)>,
    /// The objects of the area's own sound list, in its order.
    sounds: Vec<u32>,
    placeables: usize,
    creatures: usize,
    drawn: usize,
    /// Each restored creature's row it was saved looping, by object: kept until it is drawn (`LoopingRows`).
    looping: Vec<(u32, i32)>,
}

/// The area as an object of the script world (`CCArea::CCArea`, made by `CSAreaList::LoadAreas` 0x006FABB0 under the id the save
/// tree's struct holds, else the one its entry of the list holds, else a new one: core's `area_id_asked`): its file's whole
/// VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...), then what the save tree kept of it over those.
fn make_area_object(world: &mut paragon_core::world::World, area: &crate::world::area::Area) -> u32 {
    let asked = paragon_core::world::transition::area_id_asked(world, &area.tag, area.saved_id); // 0x006FAC4F, 0x006FACD1
    let id = paragon_core::world::area::add_area_object(
        world,
        asked,
        &area.tag,
        &area.script,
        area.declared_locals(),
        area.name_strref.map(|s| s as i32),
    );
    // Built from a struct of the save tree under its saved id: its triggers and areas of effect raise no ENTER or EXIT
    // until the party is placed (`CCArea::Load` 0x0068B1B0, the word set at 0x0068B36D).
    if area.saved_id.is_some() {
        world.save_marks.area_built_from_tree(id);
    }
    // The area's minimum creature importance (+0x23C), which its save writes (`CCArea::WriteToSave` 0x00683C80).
    if let Some(min) = area.min_importance {
        world.set_min_importance(id, min);
    }
    // The rooms the party had seen in it (field 0x3E92, read by `CCArea::Load` 0x0068B1B0).
    if area.saved_id.is_some() {
        world.restore_rooms_ever_seen(id, area.saved_rooms_seen.clone());
    }
    // What the save tree kept of the area object itself: its variables and effects, over the file's.
    if let Some((vars, effects)) = &area.saved_state
        && let Some(a) = world.get_mut(id)
    {
        crate::save::savegame::area_overlay::apply_area_state(a, vars, effects);
    }
    id
}

/// Each creature's looks, a save's where a save keeps it (`character::saved_look`).
fn creature_looks_of(install: &Index, area: &crate::world::area::Area) -> Vec<Option<daolib_sys::Look>> {
    area.creatures
        .iter()
        .map(|placed| match &placed.saved {
            Some(crate::save::savegame::SavedObject::Creature(saved)) => {
                crate::creature::character::saved_look(install, &placed.template, saved) // CALL 0x006C1D1D
            }
            _ => None,
        })
        .collect()
}

/// A creature's appearance where it is not drawn: its looks', else its template's (what the drawing's parts answer).
fn creature_appearance(install: &Index, template: &str, look: Option<&daolib_sys::Look>) -> Option<i32> {
    look.map(|l| l.appearance).or_else(|| {
        install
            .read(&format!("{template}.utc"))
            .and_then(|b| daolib_sys::Resolved::resolve(install, &b))
            .ok()
            .map(|r| r.appearance)
    })
}

/// An area's load kept: its triggers' shapes for the saves, its file for its showing and its audio ([`KeptAreas`]), and
/// its restored creatures' saved looping rows until they are drawn.
fn keep_area(
    fixtures: &mut crate::world::area::Fixtures,
    kept: &mut crate::world::area::KeptAreas,
    looping: &mut paragon_core::animation::playing::KeptRows,
    area_object: u32,
    area: crate::world::area::Area,
    made: MadeObjects,
) {
    for &(object, row) in &made.looping {
        looping.keep(object, row);
    }
    fixtures.areas.insert(area_object);
    fixtures.triggers.extend(made.triggers);
    kept.0.insert(
        area_object,
        crate::world::area::KeptArea {
            area,
            outlines: made.outlines,
            sounds: made.sounds,
        },
    );
}

/// An area's objects as its load makes them (`CCArea::Load` 0x0068B1B0, `CCArea::ReadFromSave` 0x006882C0), in its order:
/// waypoints, placeables, triggers, creatures, stores, then the areas of effect the save tree kept. Drawn with `d` where the area
/// is the one shown; an area of the list in memory not shown has its objects made alone, as the engine builds every area of a
/// list at its load (`CSAreaList::LoadAreas` 0x006FABB0), and `draw_made` draws them when the party enters it.
fn make_area_contents(
    world: &mut crate::scripting::ScriptWorld,
    install: &Install,
    script_cache: &mut crate::scripting::ScriptCache,
    area: &crate::world::area::Area,
    area_object: u32,
    creature_looks: &[Option<daolib_sys::Look>],
    mut d: Option<&mut Drawing<'_, '_, '_, '_>>,
) -> MadeObjects {
    let mut made = MadeObjects {
        triggers: Default::default(),
        outlines: Vec::new(),
        sounds: Vec::new(),
        placeables: 0,
        creatures: 0,
        drawn: 0,
        looping: Vec::new(),
    };
    // The waypoints, objects the scripts find by tag (a transition's destination, a patrol's).
    for wp in &area.waypoints {
        let id = paragon_core::world::area::add_waypoint(
            &mut world.0,
            area_object,
            wp.saved.as_ref().map(|s| s.id()),
            &wp.tag,
            &wp.template,
            wp.at.core(),
            wp.active,
            wp.turn.core(),
        );
        // The rest of CCObject's reader over the instance (`CCWayPoint::Load` 0x007C4520 calls `CCObject::ReadFields`
        // 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction block, GroupId,
        // AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(id, &wp.instance_reactions());
        // Its map note, which the area map shows while it is enabled (CCWayPoint load, exe 0x007C4522).
        if let Some(o) = world.0.get_mut(id) {
            crate::ui::fog::set_map_note(o, wp.map_note);
        }
        if let Some(saved) = &wp.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::saved_objects::apply_saved(f, id, saved)
            });
        }
    }
    // sf-objects: the inactive too, hidden (show_active), as creatures are: a script wakes them with
    // SetObjectActive (the Fade's exit, bhm600ip_exit_fade, by bhm600pt_harrowing's
    // DEMON_FIGHTS_MOUSE_ENDING).
    for placed in &area.placeables {
        // A placeable with no model (a body bag: its appearance's ModelName is empty) is an object all the same: one
        // the save kept comes back with what it held and its link to its corpse (the area's struct lists every object
        // of the area, 0x00683C80); an entity with no mesh stands for it, as `draw_made`'s does.
        let mut bare = false;
        let model = crate::world::area::placeable_model(&install.0, &placed.template);
        if model.is_none() {
            if placed.saved.is_none() {
                warn!("placeable {}: no model", placed.template);
                continue;
            }
            bare = true;
        }
        // Drawn where the area is shown; an area of the list not shown holds its objects alone, which `draw_made` draws
        // when it is.
        let entity = d.as_deref_mut().map(|d| match &model {
            Some(model) => {
                let (entity, count) = d.draw_placeable_as(placed, model);
                made.drawn += count;
                entity
            }
            None => d.place(format!("placeable {}", placed.template), placed),
        });
        // As an object of the script world: its template's script and variables, its own ints
        // over them, usable with E.
        let object = world.0.add_waiting(
            placed.saved.as_ref().map(|s| s.id()),
            paragon_core::world::state::object::ObjectType::Placeable,
            &placed.tag,
            &placed.template,
            area_object,
            placed.at.core(),
        );
        if let Some(o) = world.0.get_mut(object) {
            o.active = placed.active;
            // Its facing from the area's orientation, as a waypoint's above, before anything reads it (#284). Its shapes
            // go into the physics scene turned by it once, the first frame `ground::placeable_shapes` sees the object (the
            // engine's AddToScene 0x0074F7A0, DAOLib dev/PLACEABLES.md); `places_to_world`, which until now gave a
            // placeable its facing from its drawn turn, runs in that frame in no set order. So Haven's bricked doorway
            // (facing -90, a wall-wide box) could be put in with facing 0, its box laid along the alcove, where it held
            // the hero's walk to the use spot. The walk grid's patch was right: `doors::placeable_patches` stamps again
            // when the facing changes (#80). INFERRED: that the engine's load sets the orientation before AddToScene
            // (the order inside CCPlaceable's load is not read).
            o.load_rotation(placed.turn.core());
            // Its state from the area's InitialState, as the engine's load sets it
            // (SetPlaceableState(InitialState, 1): no transition, the state's idle and patch).
            if let Some(placeable) = o.placeable.as_mut() {
                placeable.load(placed.state.max(0));
            }
            // The rooms it stands between (RoomIDs): a door's registration for the room visibility (rooms.rs).
            if let Some(h) = o.placeable.as_mut() {
                h.rooms.room_1 = placed.rooms.0;
            }
            if let Some(h) = o.placeable.as_mut() {
                h.rooms.room_2 = placed.rooms.1;
            }
            if bare && let Some(h) = o.placeable.as_mut() {
                h.no_model = true;
            }
        }
        let template = {
            let _phase = daolib_sys::profile::phase("template_script utp");
            paragon_data::templates::template_script(&install.0, &format!("{}.utp", placed.template))
        };
        if let (Some(o), Some(t)) = (world.0.get_mut(object), template) {
            // sf-creatures: its conversation (the template's Conversation, the object's +0x3D8, in lower case:
            // `CCObject::ReadFields` 0x0069AAD0, `CopyLowered` at 0x0069B21F), which BeginConversation with none named plays
            // and HasConversation asks, which placeable_core asks before BeginConversation (the basement's talking statue).
            paragon_core::world::area::load_template_dialog(o, &t.dialog);
            o.script = t.script;
            o.locals = t.locals;
            // Its Appearance, for its state controller (paragon-core's objects.rs).
            o.appearance = t.appearance.unwrap_or(0);
            // Its BaseType, read at the template's load into the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0): the door test of
            // slot 33's arrival (0x0074D0A0's caller 0x007AA893) and of `HasLosMask` (0x0074D28E) read it.
            if let Some(base) = paragon_data::placeable_types::base_type(&install.0, o.appearance)
                && let Some(h) = o.placeable.as_mut()
            {
                h.base_type = Some(base);
            }
            placed.set_vars(&mut o.locals);
        }
        // Its fields as the engine's load reads them (`CCPlaceable::LoadFromAreaInstance` 0x0074EFE0): the template's
        // (slot +0x1C0 at 0x0074F0BE) by its class's reader (`CCPlaceable::ReadFields` 0x00750370, core's
        // `placeable::saved::read_fields`), with the template's items at its end (0x007503A0 calling 0x00761EC0: a restored
        // one's inventory is the save's), then the .are instance's struct by the same reader (slot +0x5C, flag 2, 0x0074F0FA),
        // each field with the current value as the default: a field the instance has replaces the template's and one it
        // lacks leaves it (#275). The Circle tower's second floor's barriers are team 134 in the .are and -1 in
        // cir210ip_barrier.utp; the area script drops them on the blood mages' TEAM_DESTROYED with UT_TeamAppears(134,
        // FALSE, OBJECT_TYPE_PLACEABLE), which finds them by GetTeam (#268). Useable is the engine's interactive flag
        // (+0x42C), which a script reads with GetObjectInteractive (the Fade's portal, fire and weapon racks are 0 in the
        // .are; Eluvian's GetObjectInteractive agrees): the portal's spawn script picks its effect on it
        // (cir000ip_raw_fade_jump: 4045 active, 4046 inactive).
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            let utp = format!("{}.utp", placed.template);
            let d = f.game.tables();
            d.with_template_fields(&utp, &mut |s| {
                paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, object, s)
            });
            if placed.saved.is_none() {
                paragon_core::game::items::give_placeable_items(&mut f.game, object, &placed.template);
            }
            let instance = paragon_data::fields::InstanceFields(&placed.fields);
            paragon_core::world::objects::placeable::saved::read_fields(&mut f.game, object, &instance); // CALL 0x0074F0FA
        });
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the placeable's ReadFields at 0x007503C9) over the
        // template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction
        // block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(object, &placed.instance_reactions()); // call 0x007503C9
        // One a save restored: `CCPlaceable::LoadFromAreaInstance` (0x0074EFE0) with the save's struct loads the template
        // (slot +0x1C0 at 0x0074F193), then the saved state over it (`LoadFromStruct` 0x0074FE30, slot +0x88 at 0x0074F1A3),
        // and only then `FinishLoad` (slot +0x1C4 at 0x0074F1D2): its action labels are those of the state as saved (a chest
        // opened, a lock picked), not the template's.
        if let Some(saved) = &placed.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::saved_objects::apply_saved(f, object, saved) // CALL 0x0074F1A3
            });
        }
        // `CCPlaceable::FinishLoad` (0x007528D0, slot +0x1C4 at 0x0074F1D2) ends with `RefreshActionLabels(true)` (0x0075298B).
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            f.refresh_action_labels(object, true) // CALL 0x0075298B in 0x007528D0
        });
        // One restored gets no SPAWN; the rest get theirs, once, when the area's waiting list is entered (lib-agent-2: placed
        // objects are added from the area's waiting list before the party is placed, `World::enter_waiting_objects`), after
        // its load (0x0074EFE0) is done: an instance whose EnabledEvents switches SPAWN off gets none.
        if placed.saved.is_some() {
            world.0.mark_spawned(object);
        }
        let (Some(d), Some(entity)) = (d.as_deref_mut(), entity) else {
            made.placeables += 1;
            continue;
        };
        if !world.0.get(object).is_some_and(|o| o.active) {
            d.commands.entity(entity).insert(Visibility::Hidden);
        }
        d.commands.entity(entity).insert(crate::scripting::ScriptObject(object));
        // One with no model is not drawn as a placeable is: a body bag whose corpse has decayed is drawn by `draw_made`
        // once the save's LootableCreatureAppearanceType (+0x668) names its model (`corpse_model_of`), which it does
        // for an entity that is not `Usable`.
        if !bare {
            d.commands.entity(entity).insert(crate::world::interact::Usable);
            // Its model made: `CCPlaceable::OnModelReady` (0x00751FB0), which the model's load calls back.
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                f.on_model_ready(object, false)
            });
        }
        made.placeables += 1;
    }
    // After the waypoints and placeables, as the area's load reads them (`CCArea::ReadFromSave` 0x006882C0 calls waypoints at
    // 0x00688533, placeables 0x0068867F, triggers 0x00688688, creatures 0x00688691, sounds 0x0068869A, stores 0x006886A3,
    // areas of effect 0x006886AC), so that the new ids each trigger takes come in the same order.
    // Every trigger is an object of the area, the reverb and sounds regions (3, 4) too, as the area's load makes each
    // (`CCArea::ReadTriggerList` 0x00687AC0: every class reaches the add to the area, slot 62, `CALL EDX` at 0x00687C82,
    // and only the classes whose slot 0x1d0 answers go on the crossing list +0x338, 0x00687CE6-0x00687D03). The ones the
    // creatures cross
    // (interact.rs) are those placed from a template (its .utt's script) and the music regions (kind 5, their script empty
    // in every area), each with its outline; the reverb and sounds regions are left out, as `CCTrigger::SetLocation`
    // 0x0079B6B0 leaves them off the area's +0x1C0 (DAOLib dev/AUDIO.md, 28e94d5). What a save keeps of each that its
    // object does not hold is kept by its id (`Fixtures`).
    for t in &area.triggers {
        let template = (t.kind < 0)
            .then(|| paragon_data::templates::template_script(&install.0, &format!("{}.utt", t.placed.template)))
            .flatten();
        let id = paragon_core::world::area::add_trigger(
            &mut world.0,
            area_object,
            paragon_core::world::area::TriggerObject {
                restored: t.placed.saved.is_some(),
                class: t.class,
                tag: &t.placed.tag,
                template: &t.placed.template,
                at: t.placed.at.core(),
                active: t.placed.active,
                template_locals: template.map(|tt| paragon_core::world::area::TemplateLocals {
                    script: tt.script,
                    locals: tt.locals,
                }),
                region_script: &t.script,
                reactions: &t.placed.instance_reactions(),
            },
            |locals| t.placed.set_vars(locals),
        );
        // Its orientation as placed or saved (the common read 0x00698ED0), which a save writes back.
        if let Some(o) = world.0.get_mut(id) {
            o.load_rotation(t.placed.turn.core());
        }
        if let Some(saved) = &t.placed.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::saved_objects::apply_saved(f, id, saved)
            });
        }
        if paragon_core::world::area::on_area_trigger_list(t.kind) && t.outline.len() >= 3 {
            made.outlines.push((id, t.outline.iter().map(|p| p.core()).collect()));
        }
        made.triggers.insert(id, t.shape());
    }
    info!("area {}: {} script triggers", area.tag, made.outlines.len());
    for (placed, look) in area.creatures.iter().zip(creature_looks) {
        // A saved creature whose id the world already holds (a party member) is not made again (core's
        // `saved_creature_is_made`, `CCArea::ReadCreatureList` 0x00683820).
        if let Some(crate::save::savegame::SavedObject::Creature(c)) = &placed.saved
            && !paragon_core::world::area_index::saved_creature_is_made(&world.0, c.id)
        {
            continue;
        }
        debug!("creature {} at {:?}", placed.template, placed.at);
        let drawn_as = d.as_deref_mut().map(|d| d.draw_creature(placed, look.as_ref()));
        // Its appearance as drawn, else as its looks or its template give it.
        let appearance = match &drawn_as {
            Some((_, built)) => {
                made.drawn += built.drawn;
                built.appearance
            }
            None => creature_appearance(&install.0, &placed.template, look.as_ref()),
        };
        made.creatures += 1;
        // Every creature is an object of the script world, drawn or not, active or not (a script
        // wakes the inactive with SetObjectActive: the Fade's demons, Mouse's other shapes).
        let object = world.0.add_waiting(
            placed.saved.as_ref().map(|s| s.id()),
            paragon_core::world::state::object::ObjectType::Creature,
            &placed.tag,
            &placed.template,
            area_object,
            placed.at.core(),
        );
        // Its script and its template's variables, the instance's ints over them; then the
        // engine's EVENT_TYPE_SPAWN (3), which the creature's script (creature_core) handles.
        let template = {
            let _phase = daolib_sys::profile::phase("template_script utc");
            paragon_data::templates::template_script(&install.0, &format!("{}.utc", placed.template))
        };
        // The template load's sound set (0x006C06F0): its default and its set, a save's laid over them below.
        if let Some(t) = &template {
            paragon_core::world::creature::set_sound_set::load_sound_set(&mut world.0, object, &t.sound_set);
        }
        let mut template_abilities = Vec::new();
        if let Some(o) = world.0.get_mut(object) {
            // The template's head-morph name (`CAppearance::ReadFromGff3` 0x00748AE0, `SetMorphName` at 0x00748CB9), a
            // save's laid over it below.
            if let Some(t) = &template
                && let Some(c) = o.creature_data_mut()
            {
                c.morph_name = paragon_core::animation::character::set_morph_name(&t.head_morph).to_owned();
            }
            o.active = placed.active;
            o.appearance = appearance.unwrap_or(0);
            if let Some(t) = template {
                // sf-creatures (#18): kept with the object, as CreateObject keeps a made one's, so that it is drawn
                // with it in another area (draw_made): the camp's recruits in the Wilds, where
                // pre200pt_dying_soldier's UT_Talk(oJory, oPC) found none. With HasConversation's answer, as a
                // placeable's, and in lower case (0x006C0B87).
                paragon_core::world::area::load_template_dialog(o, &t.dialog);
                o.script = t.script;
                o.locals = t.locals;
                for (key, v) in t.state {
                    o.set_field(key, paragon_core::world::state::record::Value::Int(v));
                }
                template_abilities = t.abilities;
                // Its perception range: ranges.gda's PrimaryRange at its PerceptionClass (the
                // script crate's default where it has none).
                if let Some(range) = t
                    .perception_class
                    .and_then(|c| install.0.worksheet_cell(134, c, "PrimaryRange").ok()?.number())
                    && let Some(c) = o.creature_data_mut()
                {
                    c.perception.set_range(range as f32);
                }
            }
            placed.set_vars(&mut o.locals);
            // Its own TeamId, Rank, TreasureCategory and IsSelectable over its template's, as CCCreature::ReadFields
            // 0x006C06F0 reads the .are instance (area.rs's instance_state; #275).
            for (key, v) in placed.instance_state(o.kind) {
                o.set_field(key, paragon_core::world::state::record::Value::Int(v));
            }
            // Its InteractRadius (+0x3CC, CCObject's part of the reader 0x0069AAD0): the instance's where it has one.
            if let Some(r) = placed.fields.interact_radius {
                o.interaction_radius = r;
            }
            // Its Importance (+0xCF8): the instance's (`CCCreature::ReadFields` 0x006C06F0, 0x006C076A) or the save's
            // (`LoadFromStruct` 0x006BE980, 0x3F87), which its save writes again (`SaveToStruct` 0x006B2470).
            if let Some(importance) = placed.importance
                && let Some(c) = o.creature_data_mut()
            {
                c.profile.importance = importance;
            }
            // Its WeaponsDrawn (the instance's, combat data +0xA): read by `CCCreature::ReadFields` (0x006C06F0, the store at
            // 0x006C0AE5); its model's load (`OnModelLoaded` 0x006C04C0) then draws its weapons at once with no clip
            // (0x006A8580(1, 0), below, once its equipment is on); kept for the idle re-check (`scripting::idle_twitch`).
            if placed.weapons_drawn
                && let Some(c) = o.creature_data_mut()
            {
                c.combat.set_keeps_weapons_drawn(true);
            }
        }
        // The template's lists (`LoadTemplateAbilityLists` 0x0071F1F0, from `LoadFromTemplate`), before its items: each
        // ability given with its passive, or, for a creature a save restores, quietly (`CCCreature::Load` 0x006ABDC0 holds
        // the loading word across the template's lists and the save's).
        let how = if placed.saved.is_some() {
            paragon_core::game::abilities::giving::Acquisition::FromSave
        } else {
            paragon_core::game::abilities::giving::Acquisition::Live
        };
        crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
            paragon_core::game::abilities::lists::give_template_abilities(&mut f.game, object, &template_abilities, how)
        });
        // The rest of CCObject's part of the reader (0x0069AAD0, called by the creature's ReadFields at 0x006C0745) over the
        // template's values just set: EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the reaction
        // block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(object, &placed.instance_reactions()); // call 0x006C0745
        // Its GroupId, read by `CCCreature::ReadFields` (0x006C0833) through `SetGroupId`: its IsHostile is cached then.
        paragon_core::game::combat::perception::cache_hostility(&mut world.0, object);
        if let Some(saved) = &placed.saved {
            // Restored from a save: its values as saved over its template's, and no SPAWN, no template items
            // (its equipment and backpack are the save's) and no CREATURE_SPAWN_DEAD.
            world.0.mark_spawned(object);
            // With the scripts: the restore of its equipment delivers EQUIP at once to its script, as the exe's Equipment
            // loader does (0x00797D10 -> 0x006C16E0), and player_core's handler puts a worn item set's bonus on it (#422).
            crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
                crate::save::savegame::saved_objects::apply_saved(f, object, saved)
            });
            // The row it was saved looping (`CCObject::LoadFromStruct` 0x00698ED0, 0x00698F90 to 0x00699045), where the
            // save has one, played again in place of the pause its drawing stood it in: a creature saved sitting sits
            // (#566). The exe asks for an animation base, which every creature has (made with its template's read,
            // 0x006C06F0); here the row is kept until the creature is drawn, now for the area shown, when it is entered
            // for another of the list (`give_kept_rows`, #571).
            if let crate::save::savegame::SavedObject::Creature(c) = saved
                && let Some(row) = c.looping_animation
            {
                made.looping.push((object, row as i32));
            }
        } else {
            // Its first entry (add-to-area 0x006B6BC0: +0xC54 still 0, as an area's placed creatures keep it) queues its SPAWN
            // to itself, the event naming no creator, when the area's waiting list is entered (DAOLib dev/LOAD_EVENTS.md
            // "SPAWN at the first entry"; `World::enter_waiting_objects`).
            {
                let _phase = daolib_sys::profile::phase("give_template_items");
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
                crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
                    paragon_core::game::items::give_template_items(&mut f.game, object, &placed.template);
                    // `CCArea::CreateObjectFromTemplate` (0x0068631A) ends in `RestoreState` (0x006A8AC0).
                    paragon_core::world::creature::restore_state::restore_state(f.game.world, object);
                });
            }
            // CREATURE_SPAWN_DEAD read after the instance (0x006BF710), before its SPAWN is delivered.
            world.0.spawn_dead_pending.push(object);
            // Its ambient idle (`ChooseAmbientIdle` 0x006A26D0, at the end of the template's read, 0x006C0BB1): the first pose
            // of its AMBIENT_ANIM_PATTERN as its next animation, where its ambient state has ENABLED and SPAWNSTART.
            let data = crate::scripting::install_data::InstallData::new(&install.0, None);
            let row = paragon_core::game::creature_update::ambient_idle_row(
                &world.0,
                &data,
                object,
                &|r| paragon_core::game::performing::row_loops(&data, r),
                &|r| paragon_core::game::performing::row_transition(&data, r),
            );
            if let (Some(row), Some(d), Some((entity, _))) = (row, d.as_deref_mut(), &drawn_as) {
                d.commands
                    .entity(*entity)
                    .insert(crate::scripting::performer::play_rows::StartRow(row));
            }
        }
        // The load's last step (`CCCreature::OnCreated` 0x006C2010), after the equipment, whose equip events sheathe
        // (`refresh_wielded_weapons`): the PHYSICS_DISABLED local's controller count, its model loaded (`OnModelLoaded`
        // 0x006C04C0 in its first mode: a template with WeaponsDrawn raises the draws of both hands at once, with no clip, and
        // the statue byte is given again to SetIsStatue) and a restored body's interactive effect.
        crate::scripting::with_functions(world, &install.0, script_cache, None, |f| {
            paragon_core::world::creature::model_loaded::on_created(&mut f.game, object)
        });
        if let (Some(d), Some((entity, built))) = (d.as_deref_mut(), drawn_as) {
            d.commands.entity(entity).insert(crate::scripting::ScriptObject(object));
            if !placed.active {
                d.commands.entity(entity).insert(Visibility::Hidden);
            }
            d.animate_creature(entity, placed, &built);
        }
    }
    // After the creatures, as the area's load reads them (`CCArea::ReadFromSave` 0x006882C0: creatures 0x00688691, sounds
    // 0x0068869A, stores 0x006886A3, then areas of effect 0x006886AC), so that the new ids a store and a creature the .are
    // adds take come in the same order.
    // The sound objects of the area's own list (`CCArea::ReadSoundList` 0x0067DA40), objects of the area under the ids
    // they were read with, which the scripts' sound commands reach and the audio host follows (ambience.rs). A sounds
    // region's objects stay the audio host's: they are never added to the area (0x0079A620).
    for s in &area.sounds {
        let id = paragon_core::world::area::add_sound(
            &mut world.0,
            area_object,
            paragon_core::world::area::SoundObject {
                // An entry without an ObjectId (0) takes a new one, as the exe's -1 does (`CGameObject`'s constructor).
                id: (s.id != 0).then_some(s.id),
                tag: &s.tag,
                at: paragon_core::math::Vec3::from_array(s.at),
                turn: paragon_core::math::Quat::from_array(s.turn),
                active: s.active,
            },
        );
        made.sounds.push(id);
    }
    // The stores (#148): objects the merchants' plots find by tag (`store_` and the merchant's), each loaded by core's
    // store load from its template and, for one a save kept (#154), the save. A store reads no ObjectID from a save: it
    // gets a new id at each load (SAVES.md). One whose template does not load is not placed, its id spent (`add_store`,
    // `CCArea::ReadStoreList` 0x0067AC00).
    for st in &area.stores {
        let Some(id) = paragon_core::world::area::add_store(
            &mut world.0,
            area_object,
            &st.tag,
            &st.template,
            st.at.core(),
            st.active,
            paragon_data::templates::template_script(&install.0, &format!("{}.utm", st.template)).map(|tt| {
                paragon_core::world::area::TemplateLocals {
                    script: tt.script,
                    locals: tt.locals,
                }
            }),
            |locals| st.set_vars(locals),
        ) else {
            continue;
        };
        // The rest of CCObject's reader over the instance (`Store::ReadFields` 0x007EBDD0, slot +0x5C at 0x007EB94E, calls
        // `CCObject::ReadFields` 0x0069AAD0): EventScript, IsDestroyable, Plot, Immortal, EnabledEvents, the listeners, the
        // reaction block, GroupId, AILevel and Conversation, each only where the instance has it.
        world.0.read_instance_reactions(id, &st.instance_reactions());
        if let Some(saved) = &st.saved {
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                crate::save::savegame::saved_objects::apply_saved(f, id, saved)
            });
        } else {
            // DAOLib's area reader gives a store's instance only its placement and variables, so the area's own fields
            // for the store (0x007EB7F0, flags 2) come empty.
            let template = paragon_data::templates::store_template(&install.0, &st.template);
            crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
                paragon_core::game::store::load::load(
                    &mut f.game,
                    id,
                    template.as_ref(),
                    paragon_core::game::store::load::Source::Area(&Default::default()),
                )
            });
        }
    }
    if !area.stores.is_empty() {
        info!("area {}: {} stores", area.tag, area.stores.len());
    }
    // The areas of effect the save tree kept (#322): put back under their ids, so the effects that made them still
    // name them; the creatures inside cross into them again (savegame::restore_aoe).
    for saved in &area.saved_aoes {
        crate::scripting::install_data::with_install_data(&mut world.0, &install.0, |f| {
            crate::save::savegame::area_overlay::restore_aoe(f, area_object, saved)
        });
    }
    made
}
