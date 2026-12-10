//! Area transitions (issue #18): when a script asks for one (DoAreaTransition, through
//! UT_DoAreaTransition: `World::ask_area_transition`, an area's tag and a waypoint's), the area shown
//! is let go and the next loaded as the first was: its level, walk grid, objects, the walked
//! creature at the waypoint, and its load events (ENTER, AREALOAD_PRELOADEXIT and POSTLOADEXIT;
//! the module's own are sent only with the first area).
//!
//! Within the list in memory the area left is kept as it is and the area entered shown from its objects (every area of
//! a list is built at the list's load, `CSAreaList::LoadAreas` 0x006FABB0). A swap to another list writes every area of
//! the list left into the save tree and lets their objects go (savegame::leave_areas); the area entered is built from
//! the tree's struct under the same ids, or from its templates the first time (savegame.rs), and the rest of its list
//! with it. The game builds it in mode 9 (Loading): the transition is a request for that mode
//! (`World::ask_area_transition`), taken by the controller's update once the current mode gives way to it (a
//! conversation's or a cutscene's end), and carried out by the mode's update ([`update_loading_mode`]); the area's load
//! steps end it.

mod loading;

use crate::scripting::install_data::{InstallData, as_data};
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName, LevelRoot, Player, StartAt};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::ecs::query::QueryFilter;
use bevy::prelude::*;
use paragon_core::gui::{Interface, mode_effects::LoadKind};
use paragon_core::world::area_list::ModuleLists;
use paragon_core::world::resources::AreaListIndex;
use paragon_core::world::state::timer::WorldClock;
use paragon_core::world::transition::Arrival;

pub(crate) use loading::update_loading_mode;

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
                (update_loading_mode, run_world_load.run_if(loading::world_load_pending))
                    .chain()
                    .run_if(in_state(paragon_core::gui::GameMode::Loading))
                    .run_if(load_in_progress),
            )
            .add_systems(
                Update,
                (
                    crate::world::level::redraw::redraw_changed,
                    crate::world::level::drawing::draw_made,
                    crate::world::level::figures::draw_sitters,
                )
                    .chain()
                    // What the world pass made or changed is drawn in its frame, before cutscenes bind.
                    .after(crate::frame::WorldPassSet)
                    .before(crate::conversation::cutscene::CutsceneBindSet)
                    .before(crate::frame::ModeUpdateSet),
            )
            .add_systems(
                Update,
                (
                    crate::world::level::redraw::redraw_worn,
                    crate::world::level::figures::draw_figures,
                    crate::world::level::redraw::redraw_hero,
                )
                    .chain()
                    // Cutscene binds set `cut_worn` and spawn cutscene `Figure`s; dress and draw them before
                    // `CutsceneStepSet` prepares clips and steps the timeline at `t = 0`.
                    .in_set(crate::conversation::cutscene::CutsceneDressSet)
                    .before(crate::frame::ModeUpdateSet),
            );
    }
}

fn load_in_progress(interface: Option<Res<Interface>>) -> bool {
    interface.is_some_and(|ui| !ui.loading.is_finished() && ui.loading_kind != LoadKind::Save as i32)
}

/// Dispatch the loading routines that replace the scene and its world graph.
fn run_world_load(world: &mut World) {
    use paragon_core::game_modes::game_mode_loading::LoadRoutine;
    match rules::rules(world).loading_routine() {
        Some(LoadRoutine::AreaTransition(arrival)) => change_area(world, &arrival.area, &arrival.waypoint),
        Some(LoadRoutine::GameLoad) => crate::save::savegame::loading::load_routine(world),
        _ => {}
    }
}

/// The area transition's routine (`UpdateAreaTransition` 0x006C7380), in the loading mode the controller entered for
/// the request: the arrival read (`ReadArrivalPoint` 0x006C7080: none for the area the party is in, which ends the
/// load), then the light loading or the list swap, the party placed, the area's load steps begun.
fn change_area(world: &mut World, tag: &str, waypoint: &str) {
    // A transition to the area the party is already in sets no load: `ReadArrivalPoint` finds the target's id equal to
    // the controlled creature's area (0x006C7236) and answers false, so the kind becomes 1, which ends the load.
    // Nothing is saved, unloaded or loaded, the waypoint isn't read and the arrival isn't reached (DAOLib
    // dev/LOAD_EVENTS.md:202; issue #140). Scripts move within an area with UT_LocalJump and UT_TeamJump instead.
    let current = paragon_core::world::transition::is_current_area(
        world.resource::<AreaToShow>().0.as_ref().map(|a| a.tag.as_str()),
        tag,
    );
    if current {
        info!("area transition to {tag} at {waypoint}: the area is the current one, so nothing is done");
        world
            .run_system_cached_with(loading::accept_arrival, (tag.is_empty(), None))
            .expect("arrival state can be updated");
        return;
    }
    let started = std::time::Instant::now();
    load_area(world, tag, waypoint);
    if paragon_assets::profile::enabled() {
        info!(
            "area transition took {:.2} s\n{}",
            started.elapsed().as_secs_f32(),
            paragon_assets::profile::take_report()
        );
        if let Some(stats) = world.get_resource::<crate::world::level::pictures::PictureStats>() {
            crate::world::level::pictures::report_pictures(stats, "after the transition");
        }
    }
}

fn load_area(world: &mut World, tag: &str, waypoint: &str) {
    let _phase = paragon_assets::profile::phase("change_area (self)");
    let install = world.resource::<Install>().0.clone();
    let area = match crate::world::area::Area::read(&install, tag) {
        Ok(area) => area,
        Err(e) => {
            // The area's file does not open: the load fails (`FailLoad` 0x006C5A60 with 0x12, the swap's and the light
            // loading's failure), to the front end with its box.
            let failure = world
                .run_system_cached(loading::fail_area_load)
                .expect("area load failure can be recorded");
            warn!("area transition to {tag}: {e}: {:?}", failure.reason);
            return;
        }
    };
    info!("area transition to {tag} at {waypoint}: level {}", area.layout);
    // A conversation's line cut let go now, its actors put back and unfrozen before the party is placed in the area
    // entered: let go a frame later, its release would put the party back at its places in the area left (#63:
    // Ostagar's gate to the Wilds, the gate guard's line).
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::loading::let_go_line) {
        warn!("area transition: the line's cut: {e}");
    }
    // The area left is written into the save tree and its objects let go (the engine's 0x00683C80); the area
    // entered is built from the tree's struct for it, under the ids it had, when there is one (0x0068B1B0), else
    // from its templates.
    // The screen the engine shows: LightLoading when the area is in the list in memory (state 5), Loading when another
    // list is swapped in (state 4; 0x006C7080).
    let current_list = world.resource::<ModuleLists>().current_list.as_deref();
    let next_list = world
        .resource::<AreaListIndex>()
        .0
        .get(&tag.to_ascii_lowercase())
        .map(String::as_str);
    let same_list = paragon_core::world::transition::same_list(current_list, next_list);
    info!("area transition: list {current_list:?} to {next_list:?}");
    let next = if same_list {
        crate::ui::loadscreen::Kind::Light
    } else {
        crate::ui::loadscreen::Kind::Town
    };
    world
        .resource_mut::<crate::ui::loadscreen::LoadScreen>()
        .map_unchanged(|screen| &mut screen.next)
        .set_if_neq(next);
    // The remote control answers while the load holds the main thread (#207).
    #[cfg(feature = "remote")]
    let gate = crate::remote::status::LoadGate::open(world);
    // The party is taken out of its area, which tells the area EVENT_TYPE_EXIT for the controlled creature
    // (0x0068B050): by the swap of another list's first step (0x006C8800 state 1, 0x006C8720), and within the list by
    // the arrival (0x006C8420 step 0xD, 0x006C73C0), whose add to the new area (slot 0xF8, CCObject::SetLocation
    // 0x00696F90) first takes each creature out of its old one (slot 0xFC, 0x006B6E60, 0x00697060), before the new
    // area's ENTER (CCArea::AddObject 0x0068BF90; spawn_area's). Delivered here, before the area is written and let go:
    // the camp's script clears the party-at-camp flag on it (#292).
    if let Err(e) = world.run_system_cached(crate::scripting::exit_area) {
        warn!("area transition: the controlled creature's exit: {e}");
    }
    // The swap's step 1 pauses the game once the party has left (`UpdateAreaListSwap` 0x006C8800, 0x006C8B15).
    if !same_list && !world.resource::<WorldClock>().paused() {
        rules::rules_mut(world).update_area_list_swap_begin();
    }
    // Within the list in memory nothing is written or let go (the light loading, state 5): the area left keeps its
    // objects and the rooms seen in it. A swap writes and lets go every area of the list (state 4's steps 3 to 5).
    let gone = paragon_core::world::transition::areas_to_let_go(rules::rules(world), tag);
    if !gone.is_empty() {
        crate::save::savegame::loading::leave_areas(world, &gone);
    }
    // The area is built in mode 9 (Loading), the mode in which a placed creature is not snapped to the ground
    // (0x006B5F76); the area's load steps end it (core's `World::update_loading_mode`). The kind's routine
    // (`UpdateAreaTransition` 0x006C7380): the arrival found above, `ReadArrivalPoint` (0x006C7080) sets the light
    // loading's kind or the list swap's.
    let failed = world
        .run_system_cached_with(loading::accept_arrival, (tag.is_empty(), Some(same_list)))
        .expect("arrival state can be updated");
    if let Some(failure) = failed {
        warn!("area transition to {tag}: the load failed: {:?}", failure.reason);
        return;
    }
    // The light loading's first step resets the world it leaves (`ResetWorldForLoad` 0x006C5E40, core's
    // `reset_world_for_load`): the area's own effects removed, every projectile cleared and every bark ended with its
    // end action. The area's sounds and visual effects go with its root below. The list swap has no such step.
    if same_list {
        rules::rules_mut(world)
            .with_installed_tables(|f| paragon_core::game_modes::game_mode_loading::reset_world_for_load(&mut f.game));
    }
    let area = world
        .run_system_cached_with(crate::world::area::prepare_arrival, area)
        .expect("arrival area can be prepared");
    // The area left: its level and everything placed under it, and any drawing of the hero left
    // outside it (one spawned for the area as its root went is left without a parent). The next rows of the creatures
    // that stay in it are kept for their drawing again (a creature seated sits when the party comes back, #571).
    crate::scripting::performer::play_rows::keep_drawn_rows(world);
    despawn_level(world);
    let grade = area
        .area_id
        .and_then(|id| crate::render::grade::of_area(&install, id).ok());
    world.insert_resource(crate::render::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(AreaToShow(Some(area)));
    // The next, loaded as the first was.
    let report = |what, result: Result<(), bevy::ecs::system::RegisteredSystemError>| {
        if let Err(e) = result {
            warn!("area transition: {what}: {e}");
        }
    };
    report(
        "level",
        world.run_system_cached(crate::world::level::layout::spawn_level),
    );
    report(
        "walk grid",
        world.run_system_cached(crate::movement::walk::grid_overlay::read_grid),
    );
    report(
        "area",
        world.run_system_cached(crate::world::level::area_contents::spawn_area),
    );
    // The arrival waypoint, found by its tag in the module's tag index now that the area's objects are in it
    // (`GetWaypointIdByTag` 0x005FF890). An empty tag, or one no waypoint has: the point is the origin, facing +y
    // (0x006C7080, 0x006C7288 .. 0x006C7320: the request's tag empty or GetWayPointById null; DAOLib
    // dev/LOAD_EVENTS.md, "An arrival at an empty or unknown waypoint"; #72). The party is then placed about it as
    // about a waypoint (0x006C73C0).
    let found = paragon_core::world::transition::find_waypoint(rules::rules(world), waypoint)
        .map(|(at, turn)| (at.glam(), turn.glam()));
    if found.is_none() {
        warn!("area transition to {tag}: no waypoint {waypoint:?}; arriving at the origin, as the engine does");
    }
    let start = found.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    world.insert_resource(StartAt(Some(start.0.truncate()), Some(start.1)));
    if !crate::settings::Settings::in_world(world).no_character {
        report(
            "character",
            world.run_system_cached(crate::world::level::hero::spawn_character),
        );
    }
    // The hero where the transition put it: a teleport a script or a cutscene's end told of it (World::is_placed)
    // belongs to the area left, and is let go.
    let hero_pose = world
        .run_system_cached(arrival_hero_pose)
        .expect("arrival hero can be read");
    // The party's other members come along, placed by `paragon_core::world::transition::place_party` (the engine's
    // arrival formation, PlaceParty 0x006C73C0); the nearest safe place about each slot is found here, on the walk grid
    // and the ground.
    let install = Install::of(world);
    let data = InstallData::of(install.as_deref());
    let tables = as_data(data.as_ref()).unwrap_or(&paragon_core::game::NoTables);
    let ground = crate::movement::ground::Ground::walk_of(world).cloned();
    let (at, turn) = start;
    let arrival = Arrival {
        at: at.core(),
        right: (turn * Vec3::X).core(),
        ahead: (turn * Vec3::Y).core(),
        facing: turn.to_euler(EulerRot::ZYX).0.to_degrees(),
    };
    // Placement transfers creatures between area indexes and updates their activation, effects and AI levels.
    let rules = rules::rules_mut(world);
    if let Some(at) = hero_pose {
        paragon_core::world::transition::put_hero(
            rules,
            at.translation.core(),
            at.rotation.to_euler(EulerRot::ZYX).0.to_degrees(),
        );
    }
    let played = paragon_core::world::transition::place_party(rules, arrival, |rules, member, spot| {
        let grid = crate::movement::walk::shown_grid_in(rules.ecs())?;
        // `GetSafeLocation` about the slot as the arrival asks it (`GameModeLoading`, PlaceParty 0x006C73C0):
        // within 20 m, the member's movement path (IsLocationSafe's radius and ray, its own controller passing),
        // reachable 1, snap 1, no creature check, a least radius of 0; over the area's scene.
        let probe = paragon_core::world::placement::safe_probe(rules, tables, member, false);
        let ask = paragon_core::ai::pathfinding::placement::SafeLocationAsk {
            min_radius: 0.0,
            max_radius: paragon_core::ai::pathfinding::placement::ARRIVAL_REACH,
            reachable: true,
            snap: true,
        };
        let scene = crate::movement::walkgrid::SceneOf(ground.as_ref());
        match grid.get_safe_location(Some(&scene), spot, ask, &probe) {
            paragon_core::world::placement::SafeSearch::Found(found) => Some(found),
            paragon_core::world::placement::SafeSearch::Stopped(_)
            | paragon_core::world::placement::SafeSearch::Nothing => None,
        }
    });
    // `UpdateLightLoading` sets the loading mode's LOD gate right after `PlaceParty` (0x006C8650); the swap's steps
    // 0xD and 0xE set none and unpause the game (`UpdateAreaListSwap` 0x006C8800).
    if !same_list {
        // Training can refuse the unpause and send the popup refresh through the rules.
        rules.update_area_list_swap_end();
    }
    world
        .run_system_cached_with(show_arrival, (start, same_list, played))
        .expect("arrival presentation can run");
    #[cfg(feature = "remote")]
    if let Some(gate) = gate {
        gate.close(world);
    }
}

fn arrival_hero_pose(heroes: Query<&Transform, With<Player>>) -> Option<Transform> {
    heroes.iter().next().copied()
}

/// Let the level go before querying for hero drawings that survived outside its root.
pub(crate) fn despawn_level(world: &mut World) {
    world
        .run_system_cached(despawn_entities::<With<LevelRoot>>)
        .expect("level roots can be despawned");
    world
        .run_system_cached(despawn_entities::<With<Player>>)
        .expect("remaining hero drawings can be despawned");
    world
        .run_system_cached(despawn_entities::<With<crate::movement::walk::grid_overlay::Overlay>>)
        .expect("walk grid overlays can be despawned");
    let orphaned_effects: Vec<Entity> = {
        let mut query = world.query::<(Entity, &crate::render::vfx::playing::VisualEffect)>();
        query
            .iter(world)
            .filter_map(|(entity, effect)| world.get_entity(effect.root).is_err().then_some(entity))
            .collect()
    };
    for entity in orphaned_effects {
        if let Ok(entity_mut) = world.get_entity_mut(entity) {
            entity_mut.despawn();
        }
    }
    if let Some(mut look) = world.get_resource_mut::<crate::world::rooms::RoomLook>() {
        look.clear();
    }
    if let Some(mut library) = world.get_resource_mut::<crate::render::vfx::EffectLibrary>() {
        library.clear_area_assets();
    }
    if let Some(mut cache) = world.get_resource_mut::<crate::creature::anim::ClipCache>() {
        cache.clear();
    }
    if world.contains_resource::<crate::audio::creature_sound::ClipNames>() {
        world.resource_scope(|world, mut names: Mut<crate::audio::creature_sound::ClipNames>| {
            if let Some(assets) = world.get_resource::<Assets<AnimationClip>>() {
                names.retain_live(assets);
            }
        });
    }
}

pub(crate) fn despawn_entities<F: QueryFilter + 'static>(entities: Query<Entity, F>, mut commands: Commands) {
    for entity in &entities {
        commands.entity(entity).try_despawn();
    }
}

/// Hand the party's pause row to the drawings and put the free camera behind the arrival.
/// The explore camera covers it from the next frame.
fn show_arrival(
    In(((at, turn), light_load, played)): In<((Vec3, Quat), bool, Vec<u32>)>,
    mut interface: ResMut<Interface>,
    mut rows: Option<MessageWriter<crate::scripting::performer::play_rows::PlayRow>>,
    mut cameras: Query<(&mut Transform, Option<&mut FreeCameraState>), With<crate::render::render_path::PathCamera>>,
) {
    if light_load && !interface.loading_lod {
        interface.loading_lod = true;
    }
    // `CCCreature::Play(1, 1.0, 0x00AFF63C, 1)`, PlaceParty 0x006C7511.
    if !played.is_empty()
        && let Some(rows) = rows.as_mut()
    {
        rows.write_batch(
            played
                .into_iter()
                .map(|object| crate::scripting::performer::play_rows::PlayRow { object, row: 1 }),
        );
    }
    let facing = turn * Vec3::Y;
    let target = crate::coords::to_bevy(at + Vec3::Z * 1.2);
    let behind = Vec3::new(-facing.x, 0.0, facing.y).normalize_or(Vec3::Z) * 5.0;
    let eye = target + behind + Vec3::Y * 2.0;
    let pose = Transform::from_translation(eye).looking_at(target, Vec3::Y);
    let (yaw, pitch, _) = pose.rotation.to_euler(EulerRot::YXZ);
    for (mut camera, state) in &mut cameras {
        *camera = pose;
        if let Some(mut state) = state {
            state.yaw = yaw;
            state.pitch = pitch;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_teardown_removes_hero_drawings_before_the_next_scene_is_built() {
        let mut world = World::new();
        let root = world.spawn(LevelRoot).id();
        let attached_hero = world.spawn((Player, ChildOf(root))).id();
        let detached_hero = world.spawn(Player).id();
        let overlay = world.spawn(crate::movement::walk::grid_overlay::Overlay).id();
        let vfx_root = world.spawn(ChildOf(root)).id();
        let orphaned_vfx = world
            .spawn(crate::render::vfx::playing::VisualEffect::bare(
                [None, None, None, None],
                vfx_root,
            ))
            .id();
        let retained = world.spawn_empty().id();
        let live_vfx = world
            .spawn(crate::render::vfx::playing::VisualEffect::bare(
                [None, None, None, None],
                retained,
            ))
            .id();

        despawn_level(&mut world);

        assert!(world.get_entity(root).is_err());
        assert!(world.get_entity(attached_hero).is_err());
        assert!(world.get_entity(detached_hero).is_err());
        assert!(world.get_entity(overlay).is_err());
        assert!(world.get_entity(orphaned_vfx).is_err());
        assert!(world.get_entity(live_vfx).is_ok());
        assert!(world.get_entity(retained).is_ok());
    }
}
