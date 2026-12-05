//! Area transitions (issue #18): when a script asks for one (DoAreaTransition, through
//! UT_DoAreaTransition: `World::ask_area_transition`, an area's tag and a waypoint's), the area shown
//! is let go and the next loaded as the first was: its level, walk grid, objects, the walked
//! creature at the waypoint, and its load events (ENTER, AREALOAD_PRELOADEXIT and POSTLOADEXIT;
//! the module's own are sent only with the first area).
//!
//! Within the list in memory the area left is kept as it is and the area entered shown from its objects (every area of a
//! list is built at the list's load, `CSAreaList::LoadAreas` 0x006FABB0). A swap to another list writes every area of the
//! list left into the save tree and lets their objects go (savegame::leave_areas); the area entered is built from the tree's
//! struct under the same ids, or from its templates the first time (savegame.rs), and the rest of its list with it. The game
//! builds it in mode 9 (Loading): the transition is a request for that mode (`World::ask_area_transition`), taken by the
//! controller's update once the current mode gives way to it (a conversation's or a cutscene's end), and carried out by
//! the mode's update ([`update_loading_mode`]); the area's load steps end it.

use crate::scripting::ScriptWorld;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName, LevelRoot, StartAt};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::prelude::*;

pub struct TransitionPlugin;

impl Plugin for TransitionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StartAt>()
            .init_resource::<crate::world::level::module_events::ModuleLoaded>()
            .init_resource::<crate::world::level::ShownArea>()
            .init_resource::<crate::save::savegame::SaveTree>()
            .init_resource::<crate::world::area::Fixtures>()
            .init_resource::<crate::world::area::KeptAreas>()
            .add_systems(
                Last,
                update_loading_mode.run_if(in_state(paragon_core::gui::GameMode::Loading)),
            )
            .add_systems(
                Update,
                (
                    crate::world::level::redraw::redraw_changed,
                    crate::world::level::redraw::redraw_worn,
                    crate::world::level::drawing::draw_made,
                    crate::world::level::figures::draw_figures,
                    crate::world::level::figures::draw_sitters,
                    crate::world::level::redraw::redraw_hero,
                )
                    .chain()
                    // What the world pass made or changed is drawn in its frame.
                    .after(crate::frame::WorldPassSet)
                    .before(crate::frame::ModeUpdateSet),
            );
    }
}

/// The loading mode's update (`GameModeLoading::Update` 0x006C9680): the routine core names for the load's kind
/// (`World::loading_routine`) carried out where it needs the install and the scene: an area transition's ([`change_area`]),
/// a saved game's load (`savegame::loading::load_routine`), the end of the area's load steps (core's
/// `World::update_loading_mode`). A save's worker is saving.rs's. Run in the loading mode alone (its run condition); the
/// routine is none once the load is finished.
pub(crate) fn update_loading_mode(world: &mut World) {
    use paragon_core::game_modes::game_mode_loading::LoadRoutine;
    let routine = world.resource::<ScriptWorld>().0.loading_routine();
    match routine {
        Some(LoadRoutine::AreaTransition(arrival)) => change_area(world, &arrival.area, &arrival.waypoint),
        Some(LoadRoutine::GameLoad) => crate::save::savegame::loading::load_routine(world),
        Some(LoadRoutine::AreaLoadSteps) => world.resource_mut::<ScriptWorld>().0.update_loading_mode(),
        Some(LoadRoutine::Save) | None => {}
    }
}

/// The area transition's routine (`UpdateAreaTransition` 0x006C7380), in the loading mode the controller entered for the
/// request: the arrival read (`ReadArrivalPoint` 0x006C7080: none for the area the party is in, which ends the load),
/// then the light loading or the list swap, the party placed, the area's load steps begun.
fn change_area(world: &mut World, tag: &str, waypoint: &str) {
    let (tag, waypoint) = (tag.to_owned(), waypoint.to_owned());
    // A transition to the area the party is already in sets no load: `ReadArrivalPoint` finds the target's id equal to the
    // controlled creature's area (0x006C7236) and answers false, so the kind becomes 1, which ends the load. Nothing is
    // saved, unloaded or loaded, the waypoint isn't read and the arrival isn't reached (DAOLib dev/LOAD_EVENTS.md:202;
    // issue #140). Scripts move within an area with UT_LocalJump and UT_TeamJump instead.
    let current = paragon_core::world::transition::is_current_area(
        world.resource::<AreaToShow>().0.as_ref().map(|a| a.tag.as_str()),
        &tag,
    );
    if current {
        info!("area transition to {tag} at {waypoint}: the area is the current one, so nothing is done");
        world
            .resource_mut::<ScriptWorld>()
            .0
            .update_area_transition(&tag, |_| false);
        return;
    }
    // PARAGON_PROFILE: this transition's time and its phases, when the function ends.
    struct Report(std::time::Instant);
    impl Drop for Report {
        fn drop(&mut self) {
            if daolib_sys::profile::enabled() {
                info!(
                    "area transition took {:.2} s
{}",
                    self.0.elapsed().as_secs_f32(),
                    daolib_sys::profile::take_report()
                );
                crate::world::level::pictures::report_pictures("after the transition");
            }
        }
    }
    let _report = Report(std::time::Instant::now());
    let _phase = daolib_sys::profile::phase("change_area (self)");
    let install = world.resource::<Install>().0.clone();
    let mut area = match crate::world::area::Area::read(&install, &tag) {
        Ok(area) => area,
        Err(e) => {
            // The area's file does not open: the load fails (`FailLoad` 0x006C5A60 with 0x12, the swap's and the light
            // loading's failure), to the front end with its box.
            let failure = world
                .resource_mut::<ScriptWorld>()
                .0
                .fail_load(paragon_core::gui::mode_effects::FAIL_LOAD_AREA);
            warn!("area transition to {tag}: {e}: {:?}", failure.reason);
            return;
        }
    };
    info!("area transition to {tag} at {waypoint}: level {}", area.layout);
    // A conversation's line cut let go now, its actors put back and unfrozen before the party is placed in the area
    // entered: let go a frame later, its release would put the party back at its places in the area left (#63: Ostagar's
    // gate to the Wilds, the gate guard's line).
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("area transition: the line's cut: {e}");
    }
    // The area left is written into the save tree and its objects let go (the engine's 0x00683C80); the area
    // entered is built from the tree's struct for it, under the ids it had, when there is one (0x0068B1B0), else
    // from its templates.
    // The screen the engine shows: LightLoading when the area is in the list in memory (state 5), Loading when another list
    // is swapped in (state 4; 0x006C7080).
    let same_list = {
        let w = &world.resource::<ScriptWorld>().0;
        paragon_core::world::transition::same_list(w.current_list(), w.list_of(&tag).as_deref())
    };
    info!(
        "area transition: list {:?} to {:?}",
        world.resource::<ScriptWorld>().0.current_list(),
        world.resource::<ScriptWorld>().0.list_of(&tag)
    );
    world.resource_mut::<crate::ui::loadscreen::LoadScreen>().next = if same_list {
        crate::ui::loadscreen::Kind::Light
    } else {
        crate::ui::loadscreen::Kind::Town
    };
    // The remote control answers while the load holds the main thread (#207).
    #[cfg(feature = "remote")]
    let gate = crate::remote::status::LoadGate::open(world);
    // The party is taken out of its area, which tells the area EVENT_TYPE_EXIT for the controlled creature (0x0068B050):
    // by the swap of another list's first step (0x006C8800 state 1, 0x006C8720), and within the list by the arrival
    // (0x006C8420 step 0xD, 0x006C73C0), whose add to the new area (slot 0xF8, CCObject::SetLocation 0x00696F90) first
    // takes each creature out of its old one (slot 0xFC, 0x006B6E60, 0x00697060), before the new area's ENTER
    // (CCArea::AddObject 0x0068BF90; spawn_area's). Delivered here, before the area is written and let go: the camp's
    // script clears the party-at-camp flag on it (#292).
    if let Err(e) = world.run_system_cached(crate::scripting::exit_area) {
        warn!("area transition: the controlled creature's exit: {e}");
    }
    // The swap's step 1 pauses the game once the party has left (`UpdateAreaListSwap` 0x006C8800, 0x006C8B15).
    if !same_list {
        world.resource_mut::<ScriptWorld>().0.update_area_list_swap_begin();
    }
    // Within the list in memory nothing is written or let go (the light loading, state 5): the area left keeps its objects and
    // the rooms seen in it. A swap writes and lets go every area of the list (state 4's steps 3 to 5).
    let gone = paragon_core::world::transition::areas_to_let_go(&world.resource::<ScriptWorld>().0, &tag);
    if !gone.is_empty() {
        crate::save::savegame::loading::leave_areas(world, &gone);
    }
    // The area is built in mode 9 (Loading), the mode in which a placed creature is not snapped to the ground (0x006B5F76);
    // the area's load steps end it (core's `World::update_loading_mode`). The kind's routine (`UpdateAreaTransition` 0x006C7380): the arrival found above, `ReadArrivalPoint` (0x006C7080) sets
    // the light loading's kind or the list swap's.
    let failed = world.resource_mut::<ScriptWorld>().0.update_area_transition(&tag, |w| {
        w.set_load_kind(paragon_core::world::transition::arrival_load_kind(same_list) as i32);
        true
    });
    if let Some(failure) = failed {
        warn!("area transition to {tag}: the load failed: {:?}", failure.reason);
        return;
    }
    // The light loading's first step resets the world it leaves (`ResetWorldForLoad` 0x006C5E40, core's
    // `reset_world_for_load`): the area's own effects removed and every bark ended with its end action. The area's
    // sounds, visual effects and projectiles go with its root below. The list swap has no such step.
    if same_list {
        let mut script = world.resource_mut::<ScriptWorld>();
        script
            .0
            .with_installed_tables(|f| paragon_core::game_modes::game_mode_loading::reset_world_for_load(&mut f.game));
    }
    // The creatures the graphics detail chooses (CCArea::ReadCreatureList 0x00683820, ClientOptions +0x4F0; #438).
    let detail = world.resource::<ScriptWorld>().0.interface.graphics_detail_level;
    let kept = {
        let w = &world.resource::<ScriptWorld>().0;
        paragon_core::world::transition::area_named(w, &area.tag).and_then(|id| {
            let k = world.resource::<crate::world::area::KeptAreas>().0.get(&id)?;
            Some(k.area.clone())
        })
    };
    if let Some(kept) = kept {
        // An area of the list in memory: shown as its load read it, its objects as they are, the rooms seen in it its own.
        area = kept;
        info!("area {} entered as the list in memory keeps it", area.tag);
    } else if let Some(saved) = world.resource::<crate::save::savegame::SaveTree>().area(&area.tag) {
        crate::save::savegame::area_overlay::overlay_area(&mut area, &saved, detail);
        info!("area {} built from the save tree", area.tag);
    } else {
        area.select_creatures(detail);
    }
    // The area left: its level and everything placed under it, and any drawing of the hero left
    // outside it (one spawned for the area as its root went is left without a parent). The next rows of the creatures
    // that stay in it are kept for their drawing again (a creature seated sits when the party comes back, #571).
    crate::scripting::performer::play_rows::keep_drawn_rows(world);
    let roots: Vec<Entity> = world.query_filtered::<Entity, With<LevelRoot>>().iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let heroes: Vec<Entity> = world
        .query_filtered::<Entity, With<crate::world::level::hero::Player>>()
        .iter(world)
        .collect();
    for hero in heroes {
        world.despawn(hero);
    }
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(AreaToShow(Some(area)));
    // The next, loaded as the first was.
    let run = |_: &mut World, what: &str, result: Result<(), String>| {
        if let Err(e) = result {
            warn!("area transition: {what}: {e}");
        }
    };
    let r = world
        .run_system_cached(crate::world::level::layout::spawn_level)
        .map_err(|e| e.to_string());
    run(world, "level", r);
    let r = world
        .run_system_cached(crate::movement::walk::grid_overlay::read_grid)
        .map_err(|e| e.to_string());
    run(world, "walk grid", r);
    let r = world
        .run_system_cached(crate::world::level::area_contents::spawn_area)
        .map_err(|e| e.to_string());
    run(world, "area", r);
    // The arrival waypoint, found by its tag in the module's tag index now that the area's objects are in it
    // (`GetWaypointIdByTag` 0x005FF890). An empty tag, or one no waypoint has: the point is the origin, facing +y (0x006C7080,
    // 0x006C7288 .. 0x006C7320: the request's tag empty or GetWayPointById null; DAOLib dev/LOAD_EVENTS.md, "An arrival at an
    // empty or unknown waypoint"; #72). The party is then placed about it as about a waypoint (0x006C73C0).
    let found = paragon_core::world::transition::find_waypoint(&world.resource::<ScriptWorld>().0, &waypoint)
        .map(|(at, turn)| (at.glam(), turn.glam()));
    if found.is_none() {
        warn!("area transition to {tag}: no waypoint {waypoint:?}; arriving at the origin, as the engine does");
    }
    let start = found.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    world.insert_resource(StartAt(Some(start.0.truncate()), Some(start.1)));
    if std::env::var_os("PARAGON_NO_CHARACTER").is_none() {
        let r = world
            .run_system_cached(crate::world::level::hero::spawn_character)
            .map_err(|e| e.to_string());
        run(world, "character", r);
    }
    // The hero where the transition put it: a place a script or a cutscene's end left queued for it
    // (World::placed, applied in the next frame) belongs to the area left, and would pull it back.
    let mut heroes = world.query_filtered::<&Transform, With<crate::world::level::hero::Player>>();
    if let Some(at) = heroes.iter(world).next().copied() {
        let mut script = world.resource_mut::<ScriptWorld>();
        paragon_core::world::transition::put_hero(
            &mut script.0,
            at.translation.core(),
            at.rotation.to_euler(EulerRot::ZYX).0.to_degrees(),
        );
    }
    // The party's other members come along, placed by `paragon_core::world::transition::place_party` (the engine's arrival formation,
    // PlaceParty 0x006C73C0); the nearest safe place about each slot is found here, on the walk grid and the ground.
    let grid = crate::movement::walk::shown_grid_in(world).cloned();
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    let ground = world.get_resource::<crate::movement::ground::Ground>().cloned();
    let played;
    {
        let mut script = world.resource_mut::<ScriptWorld>();
        let (at, turn) = start;
        let arrival = paragon_core::world::transition::Arrival {
            at: at.core(),
            right: (turn * Vec3::X).core(),
            ahead: (turn * Vec3::Y).core(),
            facing: turn.to_euler(EulerRot::ZYX).0.to_degrees(),
        };
        played = paragon_core::world::transition::place_party(&mut script.0, arrival, |script, member, spot| {
            let spot = spot.glam();
            let grid = grid.as_ref()?;
            // The reachable flag's ray (0x0067CFA0, creatures excluded) from the spot.
            // GetSafeLocation's reachable ray (CALL 0x0073E5A8).
            let scene = crate::movement::ground::sight(); // the area's scene, 0x0073E5A8
            let scene = crate::movement::walkgrid::SceneOf(scene.as_ref());
            let reach = grid.reach_ray(Some(&scene), spot.truncate().core()); // 0x0073E5A8
            let found = grid.get_safe_location(
                spot.truncate().core(),
                0.0,
                paragon_core::ai::pathfinding::placement::ARRIVAL_REACH,
                // The member's own size and ghost flag, as the walks the scripts give it have.
                install
                    .as_ref()
                    .map_or_else(paragon_core::ai::pathfinding::Mover::default, |install| {
                        crate::scripting::route::mover_of(install, script, member)
                    }),
                Some(&reach),
            )?;
            // The found point is put on the ground (0x0073E75B): the collision's, else the grid's.
            let (row, column) = grid.cell_of(found);
            let z = grid.height(row, column);
            let mut spot = found.extend(z);
            if let Some(ground) = &ground {
                spot.z = ground.height([found.x, found.y, z]);
            }
            Some(spot)
        });
        // `UpdateLightLoading` sets the loading mode's LOD gate right after `PlaceParty` (0x006C8650); the swap's steps 0xD and
        // 0xE set none and unpause the game (`UpdateAreaListSwap` 0x006C8800).
        if same_list {
            script.0.set_loading_lod();
        } else {
            script.0.update_area_list_swap_end();
        }
    }
    // The pool's members in the party play the pause row (`CCCreature::Play(1, 1.0, 0x00AFF63C, 1)`, PlaceParty 0x006C7511).
    for object in played {
        world.write_message(crate::scripting::performer::play_rows::PlayRow { object, row: 1 });
    }
    // The camera behind and above where the party arrives, looking the way the waypoint faces: the free camera's, which the
    // camera rig (camera/rig.rs) leaves alone; the explore camera's pose covers it from the next frame.
    {
        let (at, turn) = start;
        let facing = turn * Vec3::Y;
        let target = crate::coords::to_bevy(at + Vec3::Z * 1.2);
        let behind = Vec3::new(-facing.x, 0.0, facing.y).normalize_or(Vec3::Z) * 5.0;
        let eye = target + behind + Vec3::Y * 2.0;
        let mut cameras = world
            .query_filtered::<(&mut Transform, Option<&mut FreeCameraState>), With<crate::render::render_path::PathCamera>>();
        for (mut camera, state) in cameras.iter_mut(world) {
            *camera = Transform::from_translation(eye).looking_at(target, Vec3::Y);
            if let Some(mut state) = state {
                let (yaw, pitch, _) = camera.rotation.to_euler(EulerRot::YXZ);
                state.yaw = yaw;
                state.pitch = pitch;
            }
        }
    }
    #[cfg(feature = "remote")]
    if let Some(gate) = gate {
        gate.close(world);
    }
}
