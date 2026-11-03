//! Area transitions (issue #18): when a script asks for one (DoAreaTransition, through
//! UT_DoAreaTransition: `World.area_transition`, an area's tag and a waypoint's), the area shown
//! is let go and the next loaded as the first was: its level, walk grid, objects, the walked
//! creature at the waypoint, and its load events (ENTER, AREALOAD_PRELOADEXIT and POSTLOADEXIT;
//! the module's own are sent only with the first area).
//!
//! The area left is written into the save tree and its objects let go (savegame::leave_area); the area entered is
//! built from the tree's struct under the same ids, or from its templates the first time (savegame.rs). The game builds
//! it in mode 9 (Loading), which ends with its last load event.

use crate::scripting::ScriptWorld;
use crate::world::level::{AreaToShow, Install, LevelBounds, LevelName, LevelRoot, StartAt};
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::prelude::*;

pub struct TransitionPlugin;

impl Plugin for TransitionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StartAt>()
            .init_resource::<crate::world::level::ModuleLoaded>()
            .init_resource::<crate::world::level::ShownArea>()
            .init_resource::<crate::save::savegame::SaveTree>()
            .add_systems(Last, change_area)
            .add_systems(
                Update,
                (
                    crate::world::level::redraw_changed,
                    crate::world::level::redraw_worn,
                    crate::world::level::draw_made,
                    crate::world::level::draw_figures,
                    crate::world::level::draw_sitters,
                    crate::world::level::redraw_hero,
                )
                    .chain(),
            );
    }
}

fn change_area(world: &mut World) {
    // A transition asked for while a script's cutscene plays waits for its end (the plot that loads
    // bhm500cs_harrowing asks for the Fade at once; in the game the cutscene plays first. Inferred:
    // how the mode controller takes a loading request in cutscene mode is not read).
    if world
        .resource::<crate::conversation::cutscene::Cutscenes>()
        .playing
        .as_ref()
        .is_some_and(|p| !p.is_line_cut())
    {
        return;
    }
    let Some((tag, waypoint)) = world.resource_mut::<ScriptWorld>().0.area_transition.take() else {
        return;
    };
    // A transition to the area the party is already in is dropped: the loading mode's state 7 (0x006C7236) finds
    // the target's id equal to the controlled creature's area and sets no load. Nothing is saved, unloaded or loaded,
    // the waypoint isn't read and the arrival isn't reached (DAOLib dev/LOAD_EVENTS.md:202; issue #140). Scripts move
    // within an area with UT_LocalJump and UT_TeamJump instead.
    if world
        .resource::<AreaToShow>()
        .0
        .as_ref()
        .is_some_and(|a| a.tag.eq_ignore_ascii_case(&tag))
    {
        info!("area transition to {tag} at {waypoint}: the area is the current one, so nothing is done");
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
                crate::world::level::report_pictures("after the transition");
            }
        }
    }
    let _report = Report(std::time::Instant::now());
    let _phase = daolib_sys::profile::phase("change_area (self)");
    let install = world.resource::<Install>().0.clone();
    let mut area = match crate::world::area::Area::read(&install, &tag) {
        Ok(area) => area,
        Err(e) => {
            warn!("area transition to {tag}: {e}");
            return;
        }
    };
    let found = (!waypoint.is_empty())
        .then(|| {
            area.waypoints
                .iter()
                .find(|w| w.tag.eq_ignore_ascii_case(&waypoint))
                .map(|w| (w.at, w.turn))
        })
        .flatten();
    // An empty tag, or one no waypoint of the area has: the point is the origin, facing +y (0x006C7080, 0x006C7288 ..
    // 0x006C7320: the request's tag empty or GetWayPointById null; DAOLib dev/LOAD_EVENTS.md, "An arrival at an empty or
    // unknown waypoint"; #72). The party is then placed about it as about a waypoint (0x006C73C0).
    if found.is_none() {
        warn!("area transition to {tag}: no waypoint {waypoint:?}; arriving at the origin, as the engine does");
    }
    let start = found.unwrap_or((Vec3::ZERO, Quat::IDENTITY));
    info!("area transition to {tag} at {waypoint}: level {}", area.layout);
    world.resource_scope(|world, mut dialogue: Mut<crate::conversation::dialogue::Dialogue>| {
        dialogue.stop(&mut world.resource_mut::<ScriptWorld>());
    });
    // The stopped conversation's line cut let go now, its actors put back and unfrozen before the
    // party is placed in the area entered: let go a frame later, its release would put the party
    // back at its places in the area left (#63: Ostagar's gate to the Wilds, the gate guard's line).
    if let Err(e) = world.run_system_cached(crate::conversation::cutscene::let_go_line) {
        warn!("area transition: the line's cut: {e}");
    }
    // The area left is written into the save tree and its objects let go (the engine's 0x00683C80); the area
    // entered is built from the tree's struct for it, under the ids it had, when there is one (0x0068B1B0), else
    // from its templates.
    // The screen the engine shows: LightLoading when the area is in the list in memory (state 5), Loading when another list
    // is swapped in (state 4; 0x006C7080).
    let same_list = {
        let w = &world.resource::<ScriptWorld>().0;
        w.current_list().is_some() && w.current_list() == w.list_of(&tag).as_deref()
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
    let gate = crate::remote::LoadGate::open(world);
    // The party is taken out of its area, which tells the area EVENT_TYPE_EXIT for the controlled creature (0x0068B050):
    // by the swap of another list's first step (0x006C8800 state 1, 0x006C8720), and within the list by the arrival
    // (0x006C8420 step 0xD, 0x006C73C0), whose add to the new area (slot 0xF8, CCObject::SetLocation 0x00696F90) first
    // takes each creature out of its old one (slot 0xFC, 0x006B6E60, 0x00697060), before the new area's ENTER
    // (CCArea::AddObject 0x0068BF90; spawn_area's). Delivered here, before the area is written and let go: the camp's
    // script clears the party-at-camp flag on it (#292).
    if let Err(e) = world.run_system_cached(crate::scripting::exit_area) {
        warn!("area transition: the controlled creature's exit: {e}");
    }
    crate::save::savegame::leave_area(world);
    // The engine builds the area in mode 9 (Loading), the mode in which a placed creature is not snapped to the ground
    // (0x006B5F76); it ends with the area's last load event (savegame::end_loading). A kind-7 request (DoAreaTransition,
    // 0x00600B90; DAOLib dev/LOAD_EVENTS.md "A request's kind").
    world.resource_mut::<ScriptWorld>().0.begin_loading(7);
    if let Some(saved) = world.resource::<crate::save::savegame::SaveTree>().area(&area.tag) {
        crate::save::savegame::overlay_area(&mut area, &saved);
        info!("area {} built from the save tree", area.tag);
    }
    // The area left: its level and everything placed under it, and any drawing of the hero left
    // outside it (one spawned for the area as its root went is left without a parent).
    let roots: Vec<Entity> = world.query_filtered::<Entity, With<LevelRoot>>().iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let heroes: Vec<Entity> = world
        .query_filtered::<Entity, With<crate::world::level::Player>>()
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
    world.insert_resource(StartAt(Some(start.0.truncate()), Some(start.1)));
    world.insert_resource(AreaToShow(Some(area)));
    // The next, loaded as the first was.
    let run = |_: &mut World, what: &str, result: Result<(), String>| {
        if let Err(e) = result {
            warn!("area transition: {what}: {e}");
        }
    };
    let r = world
        .run_system_cached(crate::world::level::spawn_level)
        .map_err(|e| e.to_string());
    run(world, "level", r);
    let r = world
        .run_system_cached(crate::movement::walk::read_grid)
        .map_err(|e| e.to_string());
    run(world, "walk grid", r);
    let r = world
        .run_system_cached(crate::world::level::spawn_area)
        .map_err(|e| e.to_string());
    run(world, "area", r);
    if std::env::var_os("PARAGON_NO_CHARACTER").is_none() {
        let r = world
            .run_system_cached(crate::world::level::spawn_character)
            .map_err(|e| e.to_string());
        run(world, "character", r);
    }
    // The hero where the transition put it: a place a script or a cutscene's end left queued for it
    // (World::placed, applied in the next frame) belongs to the area left, and would pull it back.
    let mut heroes = world.query_filtered::<&Transform, With<crate::world::level::Player>>();
    if let Some(at) = heroes.iter(world).next().copied() {
        let mut script = world.resource_mut::<ScriptWorld>();
        let hero = script.0.hero();
        script.0.placed.retain(|o| *o != hero);
        if let Some(o) = script.0.get_mut(hero) {
            o.position = at.translation.to_array();
            o.facing = at.rotation.to_euler(EulerRot::ZYX).0.to_degrees();
        }
    }
    // The party's other members come along (followers outside it too), each at its slot of the engine's arrival
    // formation about the waypoint (PlaceParty 0x006C73C0, which asks PartyFollow::SlotLocation 0x007605B0): the slot
    // GetFollowerSlot counts from the controlled creature (0x00631D90, `slot_of`), its offset (x right, y forward, metres)
    // on the sides the party has (the byte +0x450, flipped by a turn against the leader's facing, 0x0062EB50), turned to the
    // waypoint's facing, at the nearest safe place within 20 m (GetSafeLocation 0x0073E370 as 0x006C73C0 calls it: the spot
    // if it is free, else square rings about it by half a cell, a line from the spot to the place asked; the creature
    // check and the physics rays are not ported); all facing the waypoint's way;
    // their commands dropped (draw_made draws them in the new area). Not yet: the walk test to the leader.
    let grid = world.get_resource::<crate::movement::walk::Grid>().map(|g| g.0.clone());
    let install = world
        .get_resource::<crate::world::level::Install>()
        .map(|i| i.0.clone());
    let ground = world.get_resource::<crate::movement::ground::Ground>().cloned();
    {
        let mut script = world.resource_mut::<ScriptWorld>();
        let hero = script.0.hero();
        let arrival = start;
        if let Some((area, at, turn)) = script.0.get(hero).map(|h| {
            let (at, turn) = arrival;
            (h.area, at, turn)
        }) {
            let mut members: Vec<u32> = paragon_script::party_members(&script.0)
                .into_iter()
                .filter(|m| *m != hero)
                .collect();
            members.extend(script.0.party_state.non_party.iter().copied().filter(|m| *m != hero));
            // The rest of the party pool comes too, whatever its state (AVAILABLE, UNAVAILABLE,
            // SUSPENDED): not into the formation but deactivated at its old place (the arrival,
            // 0x006C73C0, walks the pool at party+0x244 and gives each member outside the active
            // party SetActive(false), its coordinates kept; lib-agent-2's reading). The scripts
            // activate them there (bhm100tr_jowan_caught finds UNAVAILABLE Jowan and Lily through
            // Party_GetFollowerByTag).
            let rest: Vec<u32> = paragon_script::party_pool(&script.0)
                .into_iter()
                .filter(|m| *m != hero && !members.contains(m))
                .collect();
            for m in rest {
                if let Some(o) = script.0.get_mut(m) {
                    o.area = area;
                    o.active = false;
                }
            }
            let right = turn * Vec3::X;
            let ahead = turn * Vec3::Y;
            let facing = turn.to_euler(EulerRot::ZYX).0.to_degrees();
            let controlled = paragon_script::controlled(&script.0);
            let swapped = script.0.party_state.follow.swapped;
            for member in members {
                // A creature in neither list counts as the last (-1 past the table: slot_raw's), which the table's last
                // slot takes as a slot past it does.
                let slot = paragon_script::slot_of(&script.0, member, controlled).unwrap_or(paragon_script::SLOTS);
                // The controlled creature is put at the arrival point itself (0x006C74B8).
                let (x, y) = if member == controlled {
                    (0.0, 0.0)
                } else {
                    paragon_script::slot_offset(slot, true, swapped)
                };
                let mut spot = at + right * x + ahead * y;
                if let Some(grid) = &grid
                    && let Some(found) = grid.get_safe_location(
                        spot.truncate(),
                        0.0,
                        crate::movement::walkgrid::ARRIVAL_REACH,
                        // The member's own size and ghost flag, as the walks the scripts give it have.
                        install
                            .as_ref()
                            .map_or_else(crate::movement::walkgrid::Mover::default, |install| {
                                crate::scripting::route::mover_of(install, &script.0, member)
                            }),
                        true,
                    )
                {
                    // The found point is put on the ground (0x0073E75B): the collision's, else the grid's.
                    let (row, column) = grid.cell_of(found);
                    let z = grid.height(row, column);
                    spot = found.extend(z);
                    if let Some(ground) = &ground {
                        spot.z = ground.height([found.x, found.y, z]);
                    }
                }
                if let Some(o) = script.0.get_mut(member) {
                    o.area = area;
                    o.position = spot.to_array();
                    o.facing = facing;
                    o.commands.clear();
                    o.current = None;
                    // A member's move ending clears its deactivation pending and no more
                    // (World::command_ended); this drop of its move is silent, so it is cleared here.
                    o.deactivating = false;
                }
                // sf-creatures (#18): placed, so that a member already drawn (one the area itself
                // places, entered again: the camp's Alistair, Daveth and Jory back from the Wilds,
                // drawn by spawn_area where the script world had them, in the area left) is moved
                // to its slot rather than its old place copied back from its entity
                // (places_to_world).
                if !script.0.placed.contains(&member) {
                    script.0.placed.push(member);
                }
            }
            // The area changed under the party: UpdateAILevel for every creature (the show/hide pass, 0x006AA890).
            paragon_script::update_all_ai_levels(&mut script.0);
        }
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
