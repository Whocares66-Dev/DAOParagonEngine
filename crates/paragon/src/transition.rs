//! Area transitions (issue #18): when a script asks for one (DoAreaTransition, through
//! UT_DoAreaTransition: `World.area_transition`, an area's tag and a waypoint's), the area shown
//! is let go and the next loaded as the first was: its level, walk grid, objects, the walked
//! creature at the waypoint, and its load events (ENTER, AREALOAD_PRELOADEXIT and POSTLOADEXIT;
//! the module's own are sent only with the first area).
//!
//! The objects of the area left stay in the script world, no longer drawn, so that it is as it was
//! when entered again: the game keeps the areas of the campaign's area list loaded (the .cif's
//! area tree, its lists' shared archives) and lets a list go when the party moves to another. That
//! letting go is not done yet: nothing is ever unloaded.

use crate::level::{AreaToShow, Install, LevelBounds, LevelName, LevelRoot, StartAt};
use crate::scripting::ScriptWorld;
use bevy::camera_controller::free_camera::FreeCameraState;
use bevy::prelude::*;

pub struct TransitionPlugin;

impl Plugin for TransitionPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StartAt>()
            .init_resource::<crate::level::ModuleLoaded>()
            .init_resource::<crate::level::AreaObjects>()
            .add_systems(Last, change_area)
            .add_systems(
                Update,
                (
                    crate::level::redraw_changed,
                    crate::level::draw_made,
                    crate::level::redraw_hero,
                )
                    .chain(),
            );
    }
}

fn change_area(world: &mut World) {
    let Some((tag, waypoint)) = world.resource_mut::<ScriptWorld>().0.area_transition.take() else {
        return;
    };
    let install = world.resource::<Install>().0.clone();
    let area = match crate::area::Area::read(&install, &tag) {
        Ok(area) => area,
        Err(e) => {
            warn!("area transition to {tag}: {e}");
            return;
        }
    };
    let start = area
        .waypoints
        .iter()
        .find(|w| w.tag.eq_ignore_ascii_case(&waypoint))
        .map(|w| (w.at, w.turn));
    if start.is_none() {
        warn!("area transition to {tag}: no waypoint {waypoint}; starting at the grid's middle");
    }
    info!("area transition to {tag} at {waypoint}: level {}", area.layout);
    world.resource_scope(|world, mut dialogue: Mut<crate::dialogue::Dialogue>| {
        dialogue.stop(&mut world.resource_mut::<ScriptWorld>());
    });
    // The area left: its level and everything placed under it.
    let roots: Vec<Entity> = world.query_filtered::<Entity, With<LevelRoot>>().iter(world).collect();
    for root in roots {
        world.despawn(root);
    }
    let grade = area.area_id.and_then(|id| crate::grade::of_area(&install, id).ok());
    world.insert_resource(crate::grade::AreaGradeSetting(grade));
    world.insert_resource(LevelName(area.layout.to_ascii_lowercase()));
    world.insert_resource(LevelBounds::default());
    world.insert_resource(StartAt(start.map(|(at, _)| at.truncate()), start.map(|(_, turn)| turn)));
    world.insert_resource(AreaToShow(Some(area)));
    // The next, loaded as the first was.
    let run = |_: &mut World, what: &str, result: Result<(), String>| {
        if let Err(e) = result {
            warn!("area transition: {what}: {e}");
        }
    };
    let r = world
        .run_system_cached(crate::level::spawn_level)
        .map_err(|e| e.to_string());
    run(world, "level", r);
    let r = world
        .run_system_cached(crate::walk::read_grid)
        .map_err(|e| e.to_string());
    run(world, "walk grid", r);
    let r = world
        .run_system_cached(crate::level::spawn_area)
        .map_err(|e| e.to_string());
    run(world, "area", r);
    if std::env::var_os("PARAGON_NO_CHARACTER").is_none() {
        let r = world
            .run_system_cached(crate::level::spawn_character)
            .map_err(|e| e.to_string());
        run(world, "character", r);
    }
    // sf-objects: the party's other members come along, at the waypoint the hero arrives at,
    // their commands dropped (draw_made draws them in the new area). Inferred: the engine's
    // transition takes the whole party (DoAreaTransition: "the party"); where it places each
    // about the waypoint is not read.
    {
        let mut script = world.resource_mut::<ScriptWorld>();
        let hero = script.0.hero();
        let arrival = start.map(|(at, _)| at.to_array());
        if let Some((area, at)) = script.0.get(hero).map(|h| (h.area, arrival.unwrap_or(h.position))) {
            for member in paragon_script::party_members(&script.0) {
                if member == hero {
                    continue;
                }
                if let Some(o) = script.0.get_mut(member) {
                    o.area = area;
                    o.position = at;
                    o.commands.clear();
                    o.current = None;
                }
            }
        }
    }
    // The camera behind and above where the party arrives (Bevy's (x, y, z) is the game's
    // (x, z, -y)), looking the way the waypoint faces.
    if let Some((at, turn)) = start {
        let facing = turn * Vec3::Y;
        let target = Vec3::new(at.x, at.z + 1.2, -at.y);
        let behind = Vec3::new(-facing.x, 0.0, facing.y).normalize_or(Vec3::Z) * 5.0;
        let eye = target + behind + Vec3::Y * 2.0;
        let mut cameras = world.query_filtered::<(&mut Transform, Option<&mut FreeCameraState>), With<Camera3d>>();
        for (mut camera, state) in cameras.iter_mut(world) {
            *camera = Transform::from_translation(eye).looking_at(target, Vec3::Y);
            if let Some(mut state) = state {
                let (yaw, pitch, _) = camera.rotation.to_euler(EulerRot::YXZ);
                state.yaw = yaw;
                state.pitch = pitch;
            }
        }
    }
}
