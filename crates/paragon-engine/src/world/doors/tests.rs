use super::*;
use crate::movement::ground::Ground;
use crate::scripting::rules;
use crate::vector::{ToCore, ToGlam};
use crate::world::area::{Area, Placed};
use paragon_core::ai::movement::controller::Slide;
use paragon_core::ai::pathfinding::Mover;
use paragon_core::ai::pathfinding::grid::WalkGrid;
use paragon_core::game::combat::attack::line_of_sight::DEFAULT_HEAD;
use paragon_core::world::objects::placeables::on_model_ready;
use paragon_core::world::placement::{Controller, SafeProbe};
use paragon_core::world::state::object::ObjectType;

/// The walker's personal space and its controller capsule's radius in these tests.
const WALKER_RADIUS: f32 = 0.35;

/// A run's frame, a thirtieth of a second, and the step it takes at 6 m/s.
const FRAME: f32 = 1.0 / 30.0;
const RUN_STEP: f32 = 0.2;

/// A placeable's patches where its appearance is ever put on the walk grid: a door, or a model whose physics
/// object's groups mask leaves bit 0 (Items) clear (`ApplyWalkPatch` 0x0074DBA0's test of the mask `AddToScene`
/// 0x0074F7A0 takes).
fn grid_patches_of(
    install: &paragon_assets::Index,
    appearance: i32,
) -> Option<std::sync::Arc<Vec<paragon_core::ai::pathfinding::placeable_patch::WalkPatch>>> {
    let door = paragon_data::placeable_types::base_type(install, appearance)
        == Some(paragon_core::world::objects::door::DOOR_BASE_TYPE);
    let stamps =
        door || paragon_data::placeable_types::groups_mask(install, appearance).is_some_and(|mask| mask & 1 == 0);
    paragon_data::placeable_types::patches_of(install, appearance).filter(|_| stamps)
}

/// The bare walk grid of a layout, as the level reads it.
fn bare_grid(install: &paragon_assets::Index, layout: &str) -> WalkGrid {
    crate::movement::walkgrid::read(&install.read(&format!("{layout}.arl")).expect("arl")).expect("grid")
}

/// The area's placeable `p`'s patch in `state` stamped on `grid` where the area places it; false where its
/// appearance is never put on the grid or has no patch for the state.
fn stamp_placed(install: &paragon_assets::Index, grid: &mut WalkGrid, p: &Placed, state: i32) -> bool {
    let Some(patch) = crate::world::area::placeable_appearance(install, &p.template)
        .and_then(|appearance| grid_patches_of(install, appearance))
        .and_then(|patches| patches.get(state as usize).cloned())
    else {
        return false;
    };
    grid.stamp(&patch, p.at.truncate().core(), p.turn.core().y_axis());
    true
}

/// The area's placeable `p` added to `world` with its appearance, facing, and `area`.
fn add_placed(world: &mut paragon_core::world::World, p: &Placed, appearance: i32, area: u32) -> u32 {
    let id = world.add(ObjectType::Placeable, &p.tag, &p.template, area, p.at.core());
    world.model_state_mut(id).expect("object").appearance = appearance;
    world.place_mut(id).expect("object").load_rotation(p.turn.core());
    id
}

/// A default-mover route on `grid` from `from` to `to`.
fn route(grid: &WalkGrid, from: Vec2, to: Vec2) -> Option<paragon_core::ai::pathfinding::request_path::Route> {
    grid.find_route(from.core(), to.core(), Mover::default())
}

/// Reads an environment variable parsed as `T`, falling back to `default`.
fn env_parse<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name).ok().and_then(|s| s.parse().ok()).unwrap_or(default)
}

/// Adds a world placeable's collision shapes to `ground` when its model has shapes.
fn add_placeable_shapes(
    install: &paragon_assets::Index,
    world: &paragon_core::world::World,
    ground: &Ground,
    id: u32,
    appearance: i32,
    sight_only: bool,
) {
    let Some(place) = world.place(id) else {
        return;
    };
    let Some((phy, mmh)) = paragon_data::placeable_types::cell(install, appearance, "ModelName")
        .and_then(|c| c.text().map(str::to_ascii_lowercase))
        .and_then(|m| crate::movement::ground::model_shapes(install, &m))
    else {
        return;
    };
    let data = crate::scripting::install_data::InstallData::new(install, None);
    let on = !paragon_core::world::objects::door::is_door(world, &data, id)
        || paragon_core::world::objects::door::door_blocks(world, &data, id);
    ground.add_placeable(
        id,
        &phy,
        &mmh,
        place.position.to_array(),
        Quat::from_rotation_z(place.facing().to_radians()).to_array(),
        on,
        sight_only,
    );
}

/// The area's placeable of a tag.
fn placed<'a>(area: &'a Area, tag: &str) -> &'a Placed {
    area.placeables.iter().find(|p| p.tag == tag).expect(tag)
}

/// [`use_spot`] for the walker of these tests (its personal space, the default head) from `user`.
fn walker_spot(
    install: &paragon_assets::Index,
    grid: &WalkGrid,
    world: &paragon_core::world::World,
    target: u32,
    ground: Option<&Ground>,
    user: Vec3,
    retry: bool,
) -> Option<Vec2> {
    let probe = SafeProbe::default();
    use_spot(
        install,
        grid,
        world,
        target,
        ground,
        user,
        WALKER_RADIUS,
        DEFAULT_HEAD,
        retry,
        &probe,
    )
}

/// Steps the hero's controller one frame toward `target` over `ground`.
fn step_feet(ground: &Ground, feet: [f32; 3], target: Vec2, slide: &mut Slide) -> [f32; 3] {
    ground
        .controller_step(feet, target.to_array(), capsule(), &[], slide, FRAME)
        .feet
        .to_array()
}

/// Reads `layout`'s ground and adds `plc_bdoor01_0` at `placed` with `turn`.
fn bdoor_ground(
    install: &std::sync::Arc<paragon_assets::Index>,
    layout: &str,
    placed: &Placed,
    turn: Quat,
) -> (Ground, u32) {
    let ground = Ground::read(install, layout);
    let (phy, mmh) = crate::movement::ground::model_shapes(install, "plc_bdoor01_0").expect("shapes");
    let prop = ground
        .add_placeable(1, &phy, &mmh, placed.at.to_array(), turn.to_array(), true, false)
        .expect("the wall's prop");
    (ground, prop)
}

/// The hero's controller run over `ground` from `feet` along `path`, a run's frame at a time for at most `frames`,
/// a waypoint passed only on it (walk.rs's ARRIVED), so one the controller holds short of is walked toward again,
/// frame after frame: where the walk ends.
fn run_along(ground: &Ground, mut feet: [f32; 3], path: &[Vec2], slide: &mut Slide, frames: usize) -> Vec2 {
    let mut next = 0;
    for _ in 0..frames {
        let Some(&waypoint) = path.get(next) else { break };
        let here = Vec2::new(feet[0], feet[1]);
        feet = step_feet(ground, feet, here + (waypoint - here).clamp_length_max(RUN_STEP), slide);
        if Vec2::new(feet[0], feet[1]).distance(waypoint) < 0.01 {
            next += 1;
        }
    }
    Vec2::new(feet[0], feet[1])
}

/// The hero's controller capsule.
fn capsule() -> Controller {
    Controller::new(1.8, WALKER_RADIUS)
}

/// Issue #80: Ishal's first floor with every placeable stamped as at the area's load. The doors on the way
/// (ambush_door_02 at (29, -7), the one at (34, -19.7)) are shut (kind 7), the way from the chest room to the
/// stairs goes through them: RequestPath answers 6 (a barred route naming the door) and the use of the stairs walks
/// to its melee-ring spot, which is free ground.
#[test]
fn the_shut_door_bars_the_way_to_the_stairs_and_the_stairs_have_a_spot() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = Area::read(&install, "pre410ar_tower_level_1").expect("area");
    let mut grid = bare_grid(&install, "ost001d");
    let bare = grid.clone();
    let mut doors = Vec::new();
    for (id, p) in area.placeables.iter().enumerate() {
        stamp_placed(&install, &mut grid, p, p.state);
        if p.tag.contains("door") && p.state == 0 {
            doors.push(id);
        }
    }
    let stairs = placed(&area, "pre410ip_to_tower2");
    let appearance = crate::world::area::placeable_appearance(&install, &stairs.template).expect("appearance");
    let mut world = paragon_core::world::World::default();
    let id = add_placed(&mut world, stairs, appearance, 0);
    let from = Vec2::new(16.0, -8.0);
    let spot = walker_spot(&install, &grid, &world, id, None, from.extend(stairs.at.z), false).expect("a spot");
    assert!(grid.is_free(spot.core(), Mover::default().stamp_radius()));
    let barred = route(&grid, from, spot).expect("an answer").barred.expect("answer 6");
    let (r, c) = grid.cell_of(barred);
    // The first shut door on the way (ambush_door_02, then the first floor's own at (34, -19.7)).
    assert!(
        doors
            .iter()
            .any(|&d| shuts(&install, &area.placeables[d], &bare, (r, c))),
        "{barred:?}"
    );
}

/// Whether the area's placeable `p`, its patch in the state the area gives it stamped alone on `bare` where the
/// area places it, shuts the cell `(r, c)` (kind 7 or more where the bare grid has it open): the door that bars a
/// walk there. The grid keeps kinds alone (`StampPatch` 0x00A46CC0 notes no owner), so the stamp is made again to
/// ask.
fn shuts(install: &paragon_assets::Index, p: &Placed, bare: &WalkGrid, (r, c): (i32, i32)) -> bool {
    let mut alone = bare.clone();
    stamp_placed(install, &mut alone, p, p.state) && bare.kind(r, c) < 7 && alone.kind(r, c) >= 7
}

/// An area's walk grid with every placeable stamped as at the area's load (the survey below).
fn stamped_grid(area_name: &str) -> Option<WalkGrid> {
    let install = crate::test_support::install()?;
    let area = Area::read(&install, area_name).expect("area");
    let mut grid = bare_grid(&install, &area.layout);
    // The states the running game's saved placeables are in, where they are not the area file's:
    // `PARAGON_SURVEY_STATES="tag=state,tag=state"`.
    let states_env = std::env::var("PARAGON_SURVEY_STATES").ok();
    let overrides: HashMap<&str, i32> = states_env
        .as_deref()
        .into_iter()
        .flat_map(|l| l.split(','))
        .filter_map(|kv| kv.split_once('=').and_then(|(t, v)| Some((t, v.parse().ok()?))))
        .collect();
    for p in &area.placeables {
        let state = overrides.get(p.tag.as_str()).copied().unwrap_or(p.state);
        stamp_placed(&install, &mut grid, p, state);
    }
    // `PARAGON_SURVEY_CREATURES=1`: the area's creatures standing where it places them, stamped as the engine does
    // (#130), for the vanilla samples that were taken with creatures about.
    if std::env::var_os("PARAGON_SURVEY_CREATURES").is_some() {
        let data = crate::scripting::install_data::InstallData::new(&install, None);
        for (id, c) in area.creatures.iter().enumerate().filter(|(_, c)| c.active) {
            let appearance = install
                .read(&format!("{}.utc", c.template))
                .ok()
                .and_then(|b| {
                    paragon_formats::template::Template::parse(&b)
                        .ok()?
                        .creature()
                        .appearance_data()?
                        .appearance_type()
                })
                .unwrap_or(0);
            grid.place_creature(
                1_000_000 + id as u32,
                paragon_core::ai::pathfinding::CreatureStamp {
                    position: c.at.truncate().core(),
                    personal_space: paragon_core::game::combat::attack::reach::per_space_of(&data, appearance),
                    ghost: false,
                    soft: false,
                },
            );
        }
    }
    Some(grid)
}

/// Issue #98: Ishal's third floor, the hero arriving at (7.9, -7.9) in a part whose one way on is the shut door at
/// (-20.4, 35.3), a diagonal door the straight line from the hero meets along its length. The line puts the first
/// spot beyond the door's end, on the side the hero cannot reach without crossing the door, so the walk to it is
/// barred by the door itself (answer 6 naming it); ApproachMelee's second ask (`retry`, 0x0074F240's 5th argument)
/// takes the far side's spot, which the hero reaches.
#[test]
fn a_door_that_bars_the_walk_to_its_near_spot_is_used_from_its_far_side() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = Area::read(&install, "pre430ar_tower_level_3").expect("area");
    let grid = stamped_grid("pre430ar_tower_level_3").expect("grid");
    let ground = Some(Ground::read(&install, &area.layout));
    let from = Vec2::new(7.9, -7.9);
    let bare = bare_grid(&install, &area.layout);
    let p = area
        .placeables
        .iter()
        .find(|p| (p.at.x + 20.4).abs() < 0.1 && (p.at.y - 35.3).abs() < 0.1)
        .expect("the door");
    let appearance = crate::world::area::placeable_appearance(&install, &p.template).expect("appearance");
    let mut world = paragon_core::world::World::default();
    let id = add_placed(&mut world, p, appearance, 0);
    let spot =
        |retry| walker_spot(&install, &grid, &world, id, ground.as_ref(), from.extend(0.0), retry).expect("a spot");
    let (near, far) = (spot(false), spot(true));
    let bar = route(&grid, from, near)
        .and_then(|r| r.barred)
        .expect("the near spot is barred");
    let (r, c) = grid.cell_of(bar);
    assert!(shuts(&install, p, &bare, (r, c)), "the door itself bars it");
    let far_route = route(&grid, from, far).expect("a route to the far side");
    assert!(far_route.barred.is_none() && far_route.points.len() >= 2, "{far:?}");
    assert!(near.distance(far) > 1.0, "{near:?} {far:?}");
}

/// Issue #96 survey of the engine's searches against ours, `PARAGON_SURVEY=<area>` with the rest of the switches in
/// the test (`cargo test -p paragon path_survey -- --ignored --nocapture`): `PARAGON_SURVEY_DUMP=<json>` writes
/// sample goals for Eluvian's `geometry` with `walk` to be asked (over the grid's free cells,
/// `PARAGON_SURVEY_STRIDE` cells apart, from `PARAGON_SURVEY_FROM="x,y"`); `PARAGON_SURVEY_RAW` measures the
/// search's cells, not the smoothed path (the engine's passes, walksmooth.rs); `PARAGON_SURVEY_SIZE` gives the
/// walker's personal space, `PARAGON_SURVEY_MAP="x0,y0,x1,y1"` prints the kinds of a window and
/// `PARAGON_SURVEY_POINTS` the points of each walk that differs; `PARAGON_SURVEY_ALL` also runs the first level
/// alone and the flat search; `PARAGON_SURVEY_IN=<json>` reads what the engine answered (rows of `to`, `from`,
/// `result`, `length`, `reached`) and prints each beside this search's route.
/// `PARAGON_RING_DUMP=<area>,<out.json>,x0,y0,x1,y1`: the walk grid's kinds over a window (the area's placeables
/// stamped as [`stamped_grid`] does), for rebuilding a melee ring offline at a recorded fight's positions (#213):
/// the cell size, the base, and each cell's (row, column, middle, kind) whose middle is in the window.
#[test]
#[ignore = "reads the install and writes"]
fn ring_grid_dump() {
    let Ok(spec) = std::env::var("PARAGON_RING_DUMP") else {
        return;
    };
    let parts: Vec<&str> = spec.split(',').collect();
    let Some(grid) = stamped_grid(parts[0]) else {
        return;
    };
    let v: Vec<f32> = parts[2..].iter().filter_map(|t| t.parse().ok()).collect();
    let (low, high) = (
        grid.cell_of(Vec2::new(v[0], v[1]).core()),
        grid.cell_of(Vec2::new(v[2], v[3]).core()),
    );
    let mut cells = Vec::new();
    for row in low.0..=high.0 {
        for column in low.1..=high.1 {
            let m = grid.centre(row, column).xy();
            cells.push(serde_json::json!([row, column, m.x, m.y, grid.kind(row, column)]));
        }
    }
    let out = serde_json::json!({ "cell": grid.cell, "base": [grid.base.x, grid.base.y], "cells": cells });
    std::fs::write(parts[1], out.to_string()).expect("write");
    println!("{} cells", cells.len());
}

/// #266: Redcliffe castle's dungeon is two parts, no walkable cell between y 12 and 41. A move from Jowan's cells
/// toward the courtyard door finds no route, and RequestPath's last fallback, WalkLine (0x00685920) through the
/// level's shapes, meets the walls between: no path (answer 5). With no shapes the line is clear, as the engine's
/// is with no physics world (0x006851D0), and the two points are the path.
#[test]
fn the_last_fallback_line_is_stopped_by_the_dungeon_walls() {
    let Some(grid) = stamped_grid("arl210ar_castle_dungeon") else {
        return;
    };
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let layout = Area::read(&install, "arl210ar_castle_dungeon").expect("area").layout;
    let scene = Ground::read(&install, &layout);
    assert!(grid.clearance > 0.0, "the layout's AreaGridClearance");
    let (from, to) = (Vec2::new(-15.4, 44.5), Vec2::new(3.9, 8.0));
    assert!(
        grid.find_route_with(
            from.core(),
            to.core(),
            Mover::default(),
            true,
            Some(&crate::movement::walkgrid::SceneOf(Some(&scene))),
            &mut Default::default()
        )
        .is_none()
    );
    // The ends are within 0.5 m of a height, so it is the line that refuses the fallback.
    let z = |p: Vec2| scene.height([p.x, p.y, grid.cell_height(p.core())]);
    assert!((z(from) - z(to)).abs() <= 0.5);
    assert!(!scene.walk_line(
        from.extend(z(from)),
        to.extend(z(to)),
        Mover::default().stamp_radius(),
        paragon_core::ai::pathfinding::placement::WALK_SEGMENT_LIFT,
        grid.clearance
    ));
    let bare = route(&grid, from, to).expect("the line");
    assert_eq!(bare.points.len(), 2);
}

#[test]
#[ignore = "reads the install and prints"]
fn path_survey() {
    let Ok(name) = std::env::var("PARAGON_SURVEY") else {
        return;
    };
    let Some(grid) = stamped_grid(&name) else {
        return;
    };
    // The level's own shapes for the last fallback's physics line (no placeable's shapes added).
    let scene = {
        let install = crate::test_support::install().expect("the install");
        let layout = Area::read(&install, &name).expect("area").layout;
        Some(Ground::read(&install, &layout))
    };
    if let Ok(out) = std::env::var("PARAGON_SURVEY_DUMP") {
        let stride: i32 = env_parse("PARAGON_SURVEY_STRIDE", 40);
        let mut goals = Vec::new();
        for r in (0..grid.rows).step_by(stride as usize) {
            for c in (0..grid.columns).step_by(stride as usize) {
                if grid.kind(r, c) < 5 {
                    let at = grid.centre(r, c);
                    goals.push([at.x, at.y, at.z]);
                }
            }
        }
        std::fs::write(out, serde_json::to_string(&goals).expect("json")).expect("write");
        println!("{} goals", goals.len());
        return;
    }
    let rows: Vec<serde_json::Value> = serde_json::from_str(
        &std::fs::read_to_string(std::env::var("PARAGON_SURVEY_IN").expect("input")).expect("read"),
    )
    .expect("json");
    let xy = |v: &serde_json::Value| {
        Vec2::new(
            v["x"].as_f64().unwrap_or(0.0) as f32,
            v["y"].as_f64().unwrap_or(0.0) as f32,
        )
    };
    // The same grid with no coarse level: the search as one fine A* over the whole grid, for the comparison.
    let mut flat = grid.clone();
    std::sync::Arc::make_mut(&mut flat.levels).clear();
    // And with the first coarse level only, as the search was before the second level (#96).
    let mut first = grid.clone();
    std::sync::Arc::make_mut(&mut first.levels).truncate(1);
    // The length a found path may differ from the engine's by, as a fraction (`PARAGON_SURVEY_TOL`, 0.1).
    let tolerance: f32 = env_parse("PARAGON_SURVEY_TOL", 0.1);
    println!("levels: {} cell {} base {:?}", grid.levels.len(), grid.cell, grid.base);
    // PARAGON_SURVEY_ALL also runs the first level alone and the one flat search, for the comparison.
    let all = std::env::var("PARAGON_SURVEY_ALL").is_ok();
    // PARAGON_SURVEY_MAP="x0,y0,x1,y1" prints the kinds of the cells in that window, north first.
    if let Ok(w) = std::env::var("PARAGON_SURVEY_MAP") {
        let v: Vec<f32> = w.split(',').filter_map(|t| t.parse().ok()).collect();
        let mut y = v[3];
        while y >= v[1] {
            let line: String = (0..)
                .map(|i| v[0] + i as f32 * 0.5)
                .take_while(|&x| x <= v[2])
                .map(|x| {
                    let (r, c) = grid.cell_of(Vec2::new(x, y).core());
                    char::from_digit(u32::from(grid.kind(r, c)), 16).unwrap_or('?')
                })
                .collect();
            println!("{y:7.2} {line}");
            y -= 0.5;
        }
    }
    // The sampled walker's personal space (`PARAGON_SURVEY_SIZE`), the stand-in's 0.5 by default.
    let mover = Mover {
        size: env_parse("PARAGON_SURVEY_SIZE", Mover::default().size),
        ..Mover::default()
    };
    for (label, grid) in [
        ("coarse to fine", &grid),
        ("first coarse level only", &first),
        ("one fine search", &flat),
    ]
    .into_iter()
    .filter(|(label, _)| all || *label == "coarse to fine")
    {
        let mut tally = std::collections::BTreeMap::<String, u32>::new();
        for row in &rows {
            if row["to"].is_null() || row["result"].is_null() {
                continue;
            }
            let (from, to) = (xy(&row["from"]), xy(&row["to"]));
            let vanilla = row["result"].as_str().unwrap_or("?");
            let route = grid.find_route_with(
                from.core(),
                to.core(),
                mover,
                std::env::var("PARAGON_SURVEY_RAW").is_err(),
                Some(&crate::movement::walkgrid::SceneOf(scene.as_ref())),
                &mut Default::default(),
            );
            let (class, end, length) = match &route {
                None => ("none".to_owned(), None, 0.0),
                Some(r) if r.barred.is_some() => ("barred".to_owned(), r.barred.glam(), 0.0),
                Some(r) => {
                    let length: f32 = r.points.windows(2).map(|w| w[0].distance(w[1])).sum();
                    let end = r.points.last().map(|p| Vec2::new(p.x, p.y));
                    let near = end.is_some_and(|e| e.distance(to) < 2.5);
                    (if near { "found" } else { "gave up" }.to_owned(), end, length)
                }
            };
            let v_class = match vanilla {
                "found" => "found",
                "something is in the way" => "barred",
                "gave up part way" => "gave up",
                "none" => "none",
                _ => "no ground",
            };
            let reached = row.get("reached").filter(|r| !r.is_null()).map(xy);
            let agree = class == v_class
                && match v_class {
                    "found" => {
                        let v = row["length"].as_f64().unwrap_or(0.0) as f32;
                        (length - v).abs() <= tolerance * v.max(1.0)
                    }
                    "barred" | "gave up" => reached.zip(end).is_none_or(|(a, b)| a.distance(b) < 1.5),
                    _ => true,
                }
                || (v_class == "no ground" && class == "none");
            *tally
                .entry(format!("{v_class} -> {class}{}", if agree { " ok" } else { " DIFF" }))
                .or_default() += 1;
            if !agree && label != "one fine search" {
                println!(
                    "{label} {} {:?} to ({:.2},{:.2}): vanilla {vanilla} len {:?} reached {:?}; ours {class} end {:?} len {length:.1}",
                    row["tag"].as_str().unwrap_or(""),
                    (from.x, from.y),
                    to.x,
                    to.y,
                    row["length"].as_f64().map(|l| (l * 10.0).round() / 10.0),
                    reached.map(|r| (r.x, r.y)),
                    end.map(|e| (e.x, e.y)),
                );
                if std::env::var("PARAGON_SURVEY_POINTS").is_ok()
                    && let Some(r) = &route
                {
                    println!("  points {:?}", r.points.iter().map(|p| (p.x, p.y)).collect::<Vec<_>>());
                }
            }
        }
        println!("{label}: {tally:#?}");
    }
}

/// An area's placeables in a script world, in an area whose walk grid is the bare grid of its layout, each with its
/// appearance (its template's), state, activity and facing as the area places them, its model entered into the
/// scene (`OnModelReady` 0x00751FB0 with `AddToScene` 0x0074F7A0: its collision mask taken and its patch stamped).
/// Returns the app, the bare grid, the read area, and the placeables' ids by tag (the last of a tag); none without the install.
fn area_on_grid(name: &str) -> Option<(App, WalkGrid, Area, HashMap<String, u32>)> {
    let install = crate::test_support::install()?;
    let area = Area::read(&install, name).expect("area");
    let bare = bare_grid(&install, &area.layout);
    let mut world = paragon_core::world::World::default();
    let module = world.module();
    let area_object = world.add(ObjectType::Area, name, name, module, paragon_core::math::Vec3::ZERO);
    let mut level = crate::movement::walk::LevelGrid(Some(bare.clone()));
    crate::movement::walk::install_level_grid(&mut world, &mut level, &install, Some(area_object));
    let mut ids = HashMap::default();
    for p in &area.placeables {
        let appearance = crate::world::area::placeable_appearance(&install, &p.template).unwrap_or(0);
        let id = add_placed(
            &mut world,
            p,
            appearance,
            paragon_core::scripting::value::OBJECT_INVALID,
        );
        world.activity_mut(id).expect("object").active = p.active;
        world.placeable_mut(id).unwrap().load(p.state);
        world.put_in_area(id, area_object);
        crate::scripting::install_data::with_install_data(&mut world, &install, |f| {
            on_model_ready(&mut f.game, id, false);
        });
        ids.insert(p.tag.clone(), id);
    }
    let mut app = App::new();
    app.insert_resource(crate::world::level::Install(install))
        .insert_resource(crate::world::level::ShownArea(Some(area_object)));
    rules::rules_into(app.world_mut(), world);
    Some((app, bare, area, ids))
}

/// The world's walk grid of the area shown.
fn grid(app: &App) -> &WalkGrid {
    crate::movement::walk::shown_grid_in(app.world()).expect("the area's grid")
}

#[test]
fn spider_forest_tree_leaves_the_southern_passage_open() {
    let Some((mut app, bare, _, _)) = area_on_grid("ran210ar_forest_spiders") else {
        return;
    };
    let check = |g: &WalkGrid| {
        let (row, col) = g.cell_of(Vec2::new(131.0, 121.0).core());
        assert!(g.walkable(row, col));
        assert!(route(g, Vec2::new(131.0, 123.5), Vec2::new(133.0, 112.0)).is_some());
    };
    check(&bare);
    check(grid(&app));
    read_again(&mut app, &bare);
    check(grid(&app));
}

/// Whether a placeable's patch has changed a cell's kind within 2 m of it, against the bare grid.
fn stamped_near(app: &App, grid: &WalkGrid, bare: &WalkGrid, id: u32) -> bool {
    /// How far about the placeable its patch's cells are sought, in cells (2 m of half-metre cells).
    const REACH: i32 = 4;
    let at = rules::rules(app.world()).place(id).expect("the placeable").position;
    let (row, column) = grid.cell_of(at.xy());
    (row - REACH..=row + REACH).any(|r| (column - REACH..=column + REACH).any(|c| grid.kind(r, c) != bare.kind(r, c)))
}

/// The grid read again as `walk::read_grid` reads it on an area returned to or a save loaded into the area shown: a
/// new grid handed to the world for the area, the same objects in the same states and places in it, which stamp it.
fn read_again(app: &mut App, bare: &WalkGrid) {
    let install = app.world().resource::<crate::world::level::Install>().0.clone();
    let area = app.world().resource::<crate::world::level::ShownArea>().0;
    let mut level = crate::movement::walk::LevelGrid(Some(bare.clone()));
    let world = rules::rules_mut(app.world_mut());
    crate::movement::walk::install_level_grid(world, &mut level, &install, area);
}

/// Runs `check` on the area's grid and then on the grid read again ([`read_again`]).
fn check_both_grids(app: &mut App, bare: &WalkGrid, mut check: impl FnMut(&str, &App, &WalkGrid)) {
    for pass in ["the area's grid", "the grid read again"] {
        if pass != "the area's grid" {
            read_again(app, bare);
        }
        check(pass, app, grid(app));
    }
}

/// Issue #248: the Gauntlet's three locked doors (state 1, Closed_Locked, whose patch is kind 8: the Guardian's
/// door, the riddle door and the doppelganger's) hold a walker on the side it comes from, on the area's grid and
/// again on a grid read again; on the bare grid it walks through. The hero's walk to the Urn ends at the first
/// door.
#[test]
fn the_gauntlets_locked_doors_hold_on_a_grid_read_again() {
    let Some((mut app, bare, _, ids)) = area_on_grid("urn230ar_the_gauntlet") else {
        return;
    };
    let doors = [
        ("urn230ip_guantlet_door", -24.0, -15.0, -3.3),
        ("urn230ip_riddle_door", 31.0, 41.0, -4.0),
        ("urn230ip_dplg_door_2", 79.0, 89.0, -3.3),
    ];
    let holds = |grid: &WalkGrid, door: f32, from: f32, to: f32, y: f32| {
        route(grid, Vec2::new(from, y), Vec2::new(to, y))
            .expect("an answer")
            .points
            .last()
            .is_some_and(|p| p.x < door)
    };
    for (tag, from, to, y) in doors {
        let door = rules::rules(app.world()).place(ids[tag]).expect("door").position.x;
        assert!(
            !holds(&bare, door, from, to, y),
            "{tag}: the bare grid lets the walker through"
        );
    }
    check_both_grids(&mut app, &bare, |pass, app, grid| {
        for (tag, from, to, y) in doors {
            let id = ids[tag];
            assert!(stamped_near(app, grid, &bare, id), "{pass}: {tag}");
            let door = rules::rules(app.world()).place(id).expect("door").position.x;
            assert!(holds(grid, door, from, to, y), "{pass}: {tag} lets the walker through");
        }
        let urn = route(grid, Vec2::new(-50.0, -19.0), Vec2::new(190.0, -4.0)).expect("an answer");
        let end = urn.points.last().expect("an end");
        assert!(end.x < -19.0, "{pass}: the walk to the Urn ends at {end:?}");
    });
}

/// Issue #213: the Circle tower's basement, its shut door 0x4315d (genip_door_tev_lrg, appearance 94, rooms
/// 1291/1278, at (-19.2, -12.0)) stamped with its closed patch (kind 7) on the area's grid and on a grid read
/// again; a walk through the doorway answers 6 with the door's cell named (PATH_ACTION_REQUIRED, DAOLib
/// dev/PATHFINDING.md:160, :236).
#[test]
fn the_basement_door_bars_the_way_on_a_grid_read_again() {
    let Some((mut app, bare, area, _)) = area_on_grid("bhm700ar_tower_basement") else {
        return;
    };
    let at = {
        let world = rules::rules(app.world());
        let door = world
            .ids()
            .into_iter()
            .filter_map(|id| world.get(id).zip(world.place(id)))
            .find(|(o, place)| {
                o.resref == "genip_door_tev_lrg"
                    && Vec2::new(place.position.x, place.position.y).distance(Vec2::new(-19.2, -12.0)) < 0.5
            })
            .expect("the door");
        Vec2::new(door.1.position.x, door.1.position.y)
    };
    let install = app.world().resource::<crate::world::level::Install>().0.clone();
    let door = area
        .placeables
        .iter()
        .find(|p| p.template == "genip_door_tev_lrg" && Vec2::new(p.at.x, p.at.y).distance(at) < 0.5)
        .expect("the door as the area places it");
    let (from, to) = (Vec2::new(-19.2, -14.5), Vec2::new(-19.2, -9.5));
    assert!(route(&bare, from, to).expect("an answer").barred.is_none());
    check_both_grids(&mut app, &bare, |pass, _, grid| {
        let barred = route(grid, from, to)
            .expect("an answer")
            .barred
            .unwrap_or_else(|| panic!("{pass}: the doorway walked through"));
        let (r, c) = grid.cell_of(barred);
        assert!(shuts(&install, door, &bare, (r, c)), "{pass}");
        assert!(barred.distance(at.core()) < 2.0, "{pass}: {barred:?}");
    });
}

/// Issue #96: Ostagar's camp at night, the Tower of Ishal's door (pre100ip_to_tower, a double Tevinter door whose
/// patches are kind 8 in both states: it never opens) used from the courtyard at (648, 278). Returns the grid, the
/// door's place and the spot the ring gives. Built once per process for the two tests that read it.
fn tower_door_spot() -> Option<(WalkGrid, Vec3, Vec2)> {
    static SPOT: std::sync::OnceLock<Option<(WalkGrid, Vec3, Vec2)>> = std::sync::OnceLock::new();
    SPOT.get_or_init(build_tower_door_spot).clone()
}

fn build_tower_door_spot() -> Option<(WalkGrid, Vec3, Vec2)> {
    let install = crate::test_support::install()?;
    let area = Area::read(&install, "pre100ar_kings_camp_night").expect("area");
    let mut grid = bare_grid(&install, &area.layout);
    let ground = Some(Ground::read(&install, &area.layout));
    let mut world = paragon_core::world::World::default();
    let mut door = None;
    for p in &area.placeables {
        let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
            continue;
        };
        let id = add_placed(&mut world, p, appearance, 0);
        world.placeable_mut(id).expect("placeable").load(p.state);
        stamp_placed(&install, &mut grid, p, p.state);
        // The shapes a sight ray can meet: the placeables that block sight (doors and base type 8).
        if let Some(ground) = &ground
            && crate::movement::ground::blocks_sight(&install, appearance)
        {
            add_placeable_shapes(&install, &world, ground, id, appearance, true);
        }
        if p.tag == "pre100ip_to_tower" {
            door = Some(id);
        }
    }
    let door = door.expect("the tower door");
    let door_place = world.place(door).expect("object");
    let user = Vec3::new(648.0, 278.0, door_place.position.z);
    let spot = walker_spot(&install, &grid, &world, door, ground.as_ref(), user, false).expect("a spot");
    Some((grid, door_place.position.glam(), spot))
}

/// The ring as 0x0074F240 makes it for that door: the line from the user enters the rectangle at its west end,
/// where the pushed spot (the door's extra of 2.5 m) is inside the wall, not free; so the near side's spot is
/// taken, 1.3 m from the rectangle's centre along the facing, free and seen.
#[test]
fn the_tower_door_ring_tries_the_line_spot_then_the_near_side() {
    let Some((grid, door, spot)) = tower_door_spot() else {
        return;
    };
    assert!(grid.is_free(spot.core(), Mover::default().stamp_radius()), "{spot:?}");
    // Along the door's facing (-30 degrees, so (0.5, 0.866)) from the door, not along the line from the user.
    let along = (spot - door.truncate()).normalize();
    assert!(along.dot(Vec2::new(0.5, 0.866)) > 0.9, "{spot:?}");
}

/// Issue #96: the spot above is walled off from the courtyard (the door's patch is kind 8, which the fine search
/// cannot step onto), and the engine's fine search ends a failed search at the nearest cell it reached
/// (0x00A555B0, 0x00A4D1F0), so the route is a walk to the courtyard's side of the door: two points or more, not
/// barred (no kind 7 cell), and ending within 2 m of the door.
#[test]
fn the_tower_door_is_walked_to_from_the_courtyard_as_near_as_the_ground_goes() {
    let Some((grid, door, spot)) = tower_door_spot() else {
        return;
    };
    let route = route(&grid, Vec2::new(648.0, 278.0), spot).expect("a route");
    assert!(route.barred.is_none() && route.points.len() >= 2, "{spot:?} {route:?}");
    let end = route.points.last().expect("an end").xy();
    assert!(end.distance(door.truncate().core()) < 2.0, "{end:?} {door:?}");
}

/// #268 again (the level 2 stairs, `cir210ip_to_level_3` at (5.2, -16.4, 2.5)): the landing's cells are on the grid
/// (the stair strip climbs to 2.5 m from the southern hall), and the hall the hero arrives in reaches them only
/// round through room 3297. That way is closed by the two blood mage barriers (`cir210ip_blood_mage_barrier`, team
/// 134, active), the other by the Metal Door (`genip_door_tev_lrg_r`, Closed_Locked, its patch a strip of kind 8):
/// DAOLib dev/PLACEABLES.md, "the Circle tower's level 2", where a move from the hall to the stairs fails in
/// vanilla too until the blood mages' TEAM_DESTROYED makes the barriers inactive (`UT_TeamAppears(134, FALSE,
/// ...)`, `cir210ar_tower_level_2.nss`:111-130), which takes their patches out (`CCPlaceable::SetActive`
/// 0x0074F200). So the walk from the hall ends short with the barriers up and reaches the landing once they are
/// down.
#[test]
fn the_level_2_landing_is_reached_from_the_hall_once_the_barriers_drop() {
    let Some((mut app, _, _, _)) = area_on_grid("cir210ar_tower_level_2") else {
        return;
    };
    let (hall, landing) = (Vec2::new(-3.1, 8.1), Vec2::new(4.6, -17.6));
    let end = |app: &App| {
        let route = route(grid(app), hall, landing).expect("an answer");
        assert!(route.barred.is_none(), "{route:?}");
        *route.points.last().expect("an end")
    };
    let short = end(&app);
    assert!(short.xy().distance(landing.core()) > 10.0, "{short:?}");
    let barriers: Vec<u32> = {
        let world = rules::rules(app.world());
        world
            .ids()
            .into_iter()
            .filter(|id| world.get(*id).is_some_and(|o| o.tag == "cir210ip_blood_mage_barrier"))
            .collect()
    };
    assert_eq!(barriers.len(), 2);
    for id in barriers {
        rules::with_tables(app.world_mut(), |game| {
            paragon_core::world::objects::script_commands::set_active(game, id, false);
        });
    }
    let reached = end(&app);
    assert!(reached.xy().distance(landing.core()) < 0.5, "{reached:?}");
    assert!(reached.z > 2.0, "the landing is 2.5 m up: {reached:?}");
}

/// #281: the install's tripwires (45, 490) and oil barrel (111) stamp, as a door (90) does; a dwarf's corpse (183)
/// and a coin bag (139), whose shapes have the Items flag, do not, though each has a `.pwk`.
#[test]
fn tripwires_stamp_and_corpses_do_not() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    for appearance in [45, 490, 111, 90] {
        assert!(grid_patches_of(&install, appearance).is_some(), "{appearance}");
    }
    for appearance in [183, 139] {
        assert!(
            paragon_data::placeable_types::patches_of(&install, appearance).is_some(),
            "{appearance} has a .pwk"
        );
        assert!(grid_patches_of(&install, appearance).is_none(), "{appearance}");
    }
}

/// #281: Jarvia's inner room in the Carta hideout, its tripwires and their barrels stamped as the area places them:
/// the way from the room (172, -97) to her locked door (197, -85) is open up to the door, past the wires, and the
/// way back west ends at the shut entrance door (answer 6 naming it).
#[test]
fn jarvias_tripwires_leave_the_room_open() {
    let Some((app, bare, area, ids)) = area_on_grid("orz230ar_gangsters_hideout") else {
        return;
    };
    let grid = grid(&app);
    for tag in [
        "jarvia_tripwire_center",
        "jarvia_tripwire_left",
        "jarvia_widetripwire_left",
    ] {
        assert!(stamped_near(&app, grid, &bare, ids[tag]), "{tag}");
    }
    let from = Vec2::new(172.0, -97.0);
    let to_door = Vec2::new(196.9, -87.0);
    let door_route = route(grid, from, to_door).expect("a route");
    assert!(door_route.barred.is_none(), "{door_route:?}");
    let end = door_route.points.last().expect("an end").xy();
    assert!(end.distance(to_door.core()) < 1.0, "{end:?}");
    let out = route(grid, from, Vec2::new(158.0, -97.0)).expect("an answer");
    let (r, c) = grid.cell_of(out.barred.expect("the entrance door bars it"));
    let install = app.world().resource::<crate::world::level::Install>().0.clone();
    assert!(shuts(
        &install,
        placed(&area, "orz230ip_jarvia_ent_door"),
        &bare,
        (r, c)
    ));
}

/// Issue #284: Haven chantry's bricked doorway (urn110ip_doorway_bricked, appearance 50, at (-7.76, 6.43), facing
/// -90: plc_bdoor01_0.phy's one box, 2.8 m wide and 0.32 thick under PLC_BDoor01_M). The hero's walk to its use
/// spot, along the path the run gave it (the alcove's mouth at (-9.75, 6.57), then (-9.42, 6.46), (-9.09, 6.36),
/// the spot at (-8.76, 6.25)), through the level's shapes and the doorway's. Turned by its facing, the box stands
/// across the alcove's back and the walk reaches the spot; put in at facing 0 (its shapes added before the object
/// had its facing, which level.rs now sets as the object is made), the box lies along the alcove and holds the hero
/// at its mouth, at (-9.457, 6.464): the stand seen in play, which ended the use with "stood too long".
#[test]
fn the_doorways_box_turned_by_its_facing_leaves_the_way_to_its_spot() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = Area::read(&install, "urn110ar_chantry").expect("area");
    let placed = placed(&area, "urn110ip_doorway_bricked");
    // The facing as level.rs gives the object: -90.
    let facing = placed.turn.to_euler(EulerRot::ZYX).0.to_degrees();
    assert!((facing + 90.0).abs() < 0.01, "{facing}");
    let spot = Vec2::new(-8.7599, 6.2532);
    let walk = |degrees: f32| {
        let (ground, _) = bdoor_ground(
            &install,
            &area.layout,
            placed,
            Quat::from_rotation_z(degrees.to_radians()),
        );
        let path = [Vec2::new(-9.42, 6.4642), Vec2::new(-9.0899, 6.3587), spot];
        run_along(&ground, [-9.75, 6.5697, 0.0], &path, &mut Slide(0.0), 120)
    };
    let turned = walk(facing);
    assert!(turned.distance(spot) < 0.05, "turned by its facing: {turned:?}");
    let flat = walk(0.0);
    assert!(
        flat.x < -9.3,
        "at facing 0 the box holds the hero at the alcove's mouth: {flat:?}"
    );
}

/// Issue #284: Haven chantry's bricked doorway opened (state 1). Its Open idle (plc_bdoor01_0.mvd.ani) holds the
/// wall's node, PLC_BDoor01_M, 2.85 m along the placeable's x, as its Open walk patch is the closed one moved so.
/// The wall's box is kinematic (its cobj's MMHNodeCollisionObjType 1) and follows the node (#288, ground.rs
/// `kinematic_shapes`): with the node put there, the hero's controller walks the grid's route from the nave through
/// the doorway into Genitivi's room, to (-4.5, 12.5). With the node at rest, where the closed wall stands, it is
/// held in the doorway.
#[test]
fn the_opened_doorways_wall_slides_aside_and_the_hero_walks_through() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    // The wall's node at rest in the model: its own pose under its parents' (none moves it but the Open idle).
    let nodes = paragon_assets::Model::parse(&install.read("plc_bdoor01_0.mmh").expect("mmh"))
        .expect("model")
        .nodes();
    let index = nodes
        .iter()
        .position(|n| n.name.eq_ignore_ascii_case("PLC_BDoor01_M"))
        .expect("the wall's node");
    let mut rest = Transform::IDENTITY;
    let mut at = Some(index);
    while let Some(i) = at {
        let n = &nodes[i];
        rest = Transform::from_translation(Vec3::from_array(n.translation))
            .with_rotation(Quat::from_array(n.rotation))
            .mul_transform(rest);
        at = n.parent;
    }
    let area = Area::read(&install, "urn110ar_chantry").expect("area");
    let placed = placed(&area, "urn110ip_doorway_bricked");
    let turn = Quat::from_rotation_z(placed.turn.to_euler(EulerRot::ZYX).0);
    let mut grid = bare_grid(&install, &area.layout);
    assert!(stamp_placed(&install, &mut grid, placed, 1), "the Open patch");
    let (from, to) = (Vec2::new(-12.0, 6.45), Vec2::new(-4.5, 12.5));
    let route = route(&grid, from, to).expect("an answer");
    assert!(route.barred.is_none(), "{route:?}");
    assert!(
        route.points.last().is_some_and(|p| p.xy().distance(to.core()) < 0.05),
        "{route:?}"
    );
    let path: Vec<Vec2> = route.points[1..].iter().map(|p| p.xy().glam()).collect();
    let walk = |shift: f32| {
        let (ground, prop) = bdoor_ground(&install, &area.layout, placed, turn);
        let keys: Vec<String> = ground.kinematic_nodes(prop).into_iter().map(|n| n.actor).collect();
        assert_eq!(keys, ["PLC_BDoor01_M"], "the wall's box is kinematic");
        let mut slide = Slide(0.0);
        // The controller scene built first, with the wall closed: the slide then moves the wall's kinematic actor
        // in it, as the node's update does in the game, not a scene built again.
        step_feet(&ground, [from.x, from.y, 0.0], from, &mut slide);
        // The node slid along the placeable's x, as the Open idle holds it.
        let node = Transform::from_translation(Vec3::X * shift).mul_transform(rest);
        ground.set_node_pose(prop, "PLC_BDoor01_M", node.rotation, node.translation);
        run_along(&ground, [from.x, from.y, 0.0], &path, &mut slide, 600)
    };
    let through = walk(2.85);
    assert!(through.distance(to) < 0.05, "the wall slid aside: {through:?}");
    let held = walk(0.0);
    assert!(
        held.distance(to) > 1.0,
        "the wall where the closed one stands: {held:?}"
    );
}

/// Issue #291: Haven's village (urn100ar_cultists_village): from the arrival at (334, 135), the routes to (300,
/// 180) and to the chantry door (urn100ip_to_chantry) walked by the hero's controller through the level's shapes
/// and the placeables', the waypoints passed as the path follower passes them ([`crate::movement::walk::follow`],
/// AdvanceAlongPath 0x00A63F40). Both walks reach their route's end.
#[test]
fn the_hero_walks_from_havens_arrival_to_the_chantry() {
    let Some((app, _, area, ids)) = area_on_grid("urn100ar_cultists_village") else {
        return;
    };
    let install = &app.world().resource::<crate::world::level::Install>().0;
    let world = rules::rules(app.world());
    let grid = grid(&app);
    let ground = Ground::read(install, &area.layout);
    // The placeables' shapes, as ground.rs's `placeable_shapes` puts them in: a door's by its state, the rest on.
    for id in world.ids() {
        let (Some(o), Some(appearance)) = (world.get(id), world.model_state(id).map(|m| m.appearance)) else {
            continue;
        };
        if o.kind == ObjectType::Placeable && appearance > 0 && world.activity(id).is_some_and(|a| a.active) {
            add_placeable_shapes(install, world, &ground, id, appearance, false);
        }
    }
    // A run's frames along a route, the waypoints passed by `follow`; where the walk ends.
    let walk = |points: &[Vec3]| {
        let mut slide = Slide(0.0);
        let mut feet = points[0].to_array();
        let mut next = 1;
        let flat: Vec<paragon_core::math::Vec2> = points.iter().map(|p| p.truncate().core()).collect();
        for _ in 0..3000 {
            if next >= points.len() {
                break;
            }
            let here = Vec2::new(feet[0], feet[1]);
            let advance =
                paragon_core::ai::movement::aim_along_path(here.core(), &flat, next, 0.0, RUN_STEP, Vec2::ZERO.core());
            feet = step_feet(&ground, feet, advance.position.glam(), &mut slide);
            if advance.passed {
                next += 1;
            }
        }
        Vec2::new(feet[0], feet[1])
    };
    let from = Vec2::new(334.0, 135.0);
    let door = world.place(ids["urn100ip_to_chantry"]).expect("the chantry door");
    for to in [Vec2::new(300.0, 180.0), Vec2::new(door.position.x, door.position.y)] {
        let route = route(grid, from, to).expect("a route");
        assert!(route.barred.is_none(), "{route:?}");
        let end = route.points.last().expect("an end").xy();
        assert!(end.distance(to.core()) < 1.5, "{end:?}");
        let points = route.points.glam();
        let walked = walk(&points);
        assert!(walked.distance(end.glam()) < 0.05, "to {to:?}: {walked:?}");
    }
}

/// Ostagar's king's camp (pre100ar_kings_camp, layout ost000t): a talk order to Alistair, who stands at (662.39,
/// 462.37) on the temple's level, given from the prisoner's cage at (632, 531). The way up is the stone ramp, whose
/// foot is entered across the north end of its side wall, at about (656.5, 485.8). The wall is a mesh of the
/// level's (mask 0x81002020, NONWALKABLE among its bits) whose top comes down to the ground there: 0.23 m over it at
/// y 485.9, 0.47 m at 485.4. The walk grid has the cells over that end walkable (rows 664 and 665, columns 364 and
/// 365) and the wall's own cells from where its top is a step over the ground, so RequestPath's path crosses the
/// low end ((655.38, 485.95) to (658.97, 485.67)), and the walker's capsule steps over it as the game's does
/// (`CCCreature::UpdateController` 0x006B6880: one `NxController::move` under 0x2011134 with the step offset 0.5, no
/// test of the shape's mask). Walked as the move update walks it (RequestPath once a frame with the follower's next
/// waypoint, `AdvanceAlongPath` 0x00A63F40, the controller through the level's shapes and the placeables'), from the
/// cage and from the corner west of the wall at (655.99, 485.11), the walk reaches Alistair's place. (While the native
/// controller refused a step onto a shape whose mask says Nonwalkable, the capsule slid south along the wall's west
/// face into that corner and stood there, which ended the talk order with "stood too long", -4.)
#[test]
fn the_hero_walks_from_the_prisoners_cage_up_the_ramp_to_alistair() {
    /// The controlled creature's AI level, the highest (`AIMaster`'s lists are 0 to 4): the standing count runs above
    /// level 1.
    const CONTROLLED_AI_LEVEL: i32 = 4;
    let Some((app, _, area, _)) = area_on_grid("pre100ar_kings_camp") else {
        return;
    };
    let install = &app.world().resource::<crate::world::level::Install>().0;
    let world = rules::rules(app.world());
    let grid = grid(&app);
    let ground = Ground::read(install, &area.layout);
    for id in world.ids() {
        let (Some(o), Some(appearance)) = (world.get(id), world.model_state(id).map(|m| m.appearance)) else {
            continue;
        };
        if o.kind == ObjectType::Placeable && appearance > 0 && world.activity(id).is_some_and(|a| a.active) {
            add_placeable_shapes(install, world, &ground, id, appearance, false);
        }
    }
    let scene = crate::movement::walkgrid::SceneOf(Some(&ground));
    // The hero's mover: a human's personal space, the stand-in's class and no time limit.
    let mover = Mover {
        size: WALKER_RADIUS,
        ..Mover::default()
    };
    let to = Vec2::new(662.39, 462.37);
    // A walk as the move update makes it: where it ends, and whether it ended by standing too long (the update's
    // standing count out of combat, `Stall`).
    let walk = |from: Vec2| {
        let mut search = None;
        let mut rng = paragon_core::random::Randoms::default();
        let mut stall = paragon_core::game::combat::melee_ring::Stall::default();
        stall.restart();
        let mut slide = Slide(0.0);
        let mut feet = [from.x, from.y, grid.cell_height(from.core())];
        let mut path: Vec<paragon_core::math::Vec3> = Vec::new();
        let mut next = 0;
        let mut stood = false;
        for _ in 0..3000 {
            let here = Vec2::new(feet[0], feet[1]);
            let request = grid.request(
                &mut search,
                paragon_core::math::Vec3::from_array(feet),
                to.core().extend(grid.cell_height(to.core())),
                mover,
                Some(next),
                &|_| false,
                Some(&scene),
                None,
                &mut rng,
            );
            match request.answer {
                paragon_core::ai::pathfinding::request_path::Answer::Path { points, .. } if points.len() > 1 => {
                    // A path's first walk heads for its second point; a grown one keeps the walker's waypoint.
                    next = if path.is_empty() {
                        1
                    } else {
                        paragon_core::ai::movement::grown_path_next(next, points.len(), 1)
                    };
                    path = points;
                }
                paragon_core::ai::pathfinding::request_path::Answer::NoPath
                | paragon_core::ai::pathfinding::request_path::Answer::Barred(_) => break,
                _ => {}
            }
            if path.is_empty() {
                continue;
            }
            let flat: Vec<paragon_core::math::Vec2> = path.iter().map(|p| p.xy()).collect();
            let advance = paragon_core::ai::movement::aim_along_path(
                here.core(),
                &flat,
                next,
                paragon_core::ai::movement::STOP_RADIUS,
                RUN_STEP,
                Vec2::ZERO.core(),
            );
            feet = step_feet(&ground, feet, advance.position.glam(), &mut slide);
            if advance.passed {
                next = paragon_core::ai::movement::advance_waypoint(next, path.len()).unwrap_or(next);
            }
            let now = Vec2::new(feet[0], feet[1]);
            stood = stall.stood(now.core(), FRAME * 1000.0, false, CONTROLLED_AI_LEVEL);
            if advance.done || stood {
                break;
            }
        }
        (Vec2::new(feet[0], feet[1]), stood, path)
    };
    for from in [Vec2::new(632.0, 531.0), Vec2::new(655.99, 485.11)] {
        let (end, stood, path) = walk(from);
        assert!(
            path.last().is_some_and(|p| p.xy().glam().distance(to) < 0.05),
            "from {from:?}: the path ends at Alistair's place: {path:?}"
        );
        assert!(
            !stood && end.distance(to) < 0.05,
            "from {from:?}: the walk ends at {end:?}, stood too long: {stood}"
        );
    }
}

/// Redcliffe's Fade (`arl300ar_fade`), the portal to platform 4: an invisible double door (`plc_invisdbldr_01_0`, one
/// box 4 m by 0.3 m by 3.4 m) the area places 0.776 m under the ramp's surface, its model with no crust hook, so the
/// ray of a use runs to a point under the ground (`Combat::LineOfSight` 0x0067C750, `GetStrikePoint` 0x0074D580) and
/// meets the ramp 0.7 m short of it. Its type has EnableCollisionEvent, so its box has a trigger twin 0.2 m larger
/// (`CCPlaceable::AddToScene` 0x0074F7A0), which the SDK's rays meet as the door's own shape, the ray's target, which
/// lets the sight through (`CCArea::LineOfSight` 0x0067C4BB). The twin stands out of the ramp before the door:
/// - `MeleeRingSpot` (0x0074F240): a patch spot is seen from a head high enough, and is the spot; else
///   `GetSafeLocation` about the door passes over the candidates whose footprint ray meets the twin, and the spot is
///   0.64 m before the door;
/// - from either the use's ray meets the twin before the ramp, for an elf's head and a human's: `UseObject`
///   (0x007A78F0) goes on to the door's USE.
///
/// Without the twin (as the scene was before it had them) the one spot is 0.56 m before the door, and the ramp is met
/// first from it: the use is refused (-1) wherever it starts.
#[test]
fn the_fades_buried_portal_is_seen_from_its_use_spot_through_its_trigger_twin() {
    use paragon_core::game::combat::attack::line_of_sight::{PLC_AT_DEST_AREA_TAG, sight_ray_from};
    use paragon_core::game::traps::{REPORT_CAPSULE_SCALE, TRIGGER_MARGIN};
    /// The portal's type, "Area Transition, Invisible, Double".
    const APPEARANCE: i32 = 162;
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let area = Area::read(&install, "arl300ar_fade").expect("area");
    let mut grid = bare_grid(&install, &area.layout);
    let ground = Ground::read(&install, &area.layout);
    let mut world = paragon_core::world::World::default();
    let mut door = None;
    for p in &area.placeables {
        let Some(appearance) = crate::world::area::placeable_appearance(&install, &p.template) else {
            continue;
        };
        let id = add_placed(&mut world, p, appearance, 0);
        world.placeable_mut(id).expect("placeable").load(p.state);
        stamp_placed(&install, &mut grid, p, p.state);
        if p.tag == "arl300ip_to_platform_4" {
            assert_eq!(appearance, APPEARANCE);
            door = Some(id);
        } else {
            add_placeable_shapes(&install, &world, &ground, id, appearance, false);
        }
    }
    let door = door.expect("the portal");
    // Its type's BaseType (a door's, the byte the template's load sets) and its instance's destination, which together
    // make its sight ray take the level's shapes too (`HasLosMask` 0x0074D250).
    world.placeable_mut(door).expect("placeable").base_type =
        paragon_data::placeable_types::base_type(&install, APPEARANCE);
    world
        .script_state_mut(door)
        .expect("its locals")
        .locals
        .strings
        .insert(PLC_AT_DEST_AREA_TAG.into(), "arl300ar_fade".into());
    let place = world.place(door).expect("placed");
    let origin = place.position.glam();
    let (phy, mmh) = crate::movement::ground::model_shapes(&install, "plc_invisdbldr_01_0").expect("its shapes");
    let prop = ground
        .add_placeable(
            door,
            &phy,
            &mmh,
            origin.to_array(),
            Quat::from_rotation_z(place.facing().to_radians()).to_array(),
            true,
            true,
        )
        .expect("the door's prop");
    assert!(crate::movement::ground::has_collision_event(&install, APPEARANCE));
    let surface = ground.height([origin.x, origin.y, origin.z + 2.0]);
    assert!(
        (surface - origin.z - 0.776).abs() < 0.01,
        "the ramp over the origin is at {surface}"
    );
    // A party member's movement radius, max(0.6 x PersonalSpace, 0.1) of the floor 0.35 (0x006B1ED0).
    let probe = SafeProbe {
        half: 0.6 * WALKER_RADIUS,
        ..SafeProbe::default()
    };
    // Where the save's hero stands, 30 m off, and a place 1.6 m before the door on the ramp.
    let starts = [Vec2::new(71.53, 75.74), Vec2::new(75.6, 46.7)];
    // GetHeight(1) of an elf, of a human, and the default.
    let heads = [1.45, 1.54, DEFAULT_HEAD];
    let spot = |start: Vec2, head: f32| {
        let user = start.extend(ground.height([start.x, start.y, origin.z + 3.0]));
        use_spot(
            &install,
            &grid,
            &world,
            door,
            Some(&ground),
            user,
            WALKER_RADIUS,
            head,
            false,
            &probe,
        )
        .expect("a spot")
    };
    let sees = |from: Vec2, head: f32| {
        let feet = ground.height([from.x, from.y, origin.z + 3.0]);
        let ray = sight_ray_from(&world, from.extend(feet + head).core(), door).expect("a ray");
        ground.attack_sight(
            ray.from.to_array(),
            ray.to.to_array(),
            door,
            ray.end.to_array(),
            ray.mask,
        )
    };
    let facing = paragon_core::world::doors::facing_direction(place.facing());
    let before = |at: Vec2| (at - origin.truncate()).dot(Vec2::new(facing.x, facing.y));
    // The scene without the twin: the one spot, and the ramp met first from it.
    for start in starts {
        for head in heads {
            let bare = spot(start, head);
            assert!(
                bare.distance(origin.truncate() + Vec2::new(0.25, 0.5)) < 0.01,
                "{start} {head}: {bare}"
            );
            assert!(!sees(bare, head), "{start} {head}: the ramp is met first");
        }
    }
    // And with it.
    ground.set_trigger_twins(prop, true);
    for start in starts {
        for head in heads {
            let twinned = spot(start, head);
            assert!(
                sees(twinned, head),
                "{start} {head}: the twin is met above the ground, before the ramp"
            );
            // The spot is clear of the twin: the walk to it raises no collision event, the use is the click's own.
            assert!(before(twinned) - REPORT_CAPSULE_SCALE * probe.half > 0.15 + TRIGGER_MARGIN);
        }
    }
    // From the ramp the patch's spots are passed over and the spot is the first of the rings about the door clear of
    // the twin, 0.64 m before it; from afar a human's head sees the door from the patch's line spot, 1.06 m before it.
    let near = spot(starts[1], heads[1]);
    assert!(near.distance(origin.truncate() + Vec2::new(0.5, 0.5)) < 0.01, "{near}");
    let far = spot(starts[0], DEFAULT_HEAD);
    assert!((before(far) - 1.056).abs() < 0.01, "{far}");
}

/// RequestPath's time limit for each A* call of a creature's search at AI level 3 or below (0.003 s, the double at
/// 0x00B1B7E0, `paragon_core::game::approach::search_limit`).
const SEARCH_LIMIT: f32 = 0.003;

/// Issues #300 and #315: Fort Drakon's second floor, its doors as on arrival. The walks vanilla gives up on are given
/// up on: east past the locked `cli210ip_door_blocked` the hero stops at its face, with no door named; from the east
/// hall to the west rooms the search is barred at the near `genip_door_tev_lrg` (30.8, -100.1), as vanilla's is, not at
/// the west door round the far side (-4.5, -95.3), whose own patch bars both its use spots, so that its use looped. The
/// near door's use spot is then reached. All this however fast the host runs the search. [`AbstractSearch::Search`
/// 0x00A53440's limit, `RequestPath` 0x0073EA80 at
/// 0x0073EDEA; `FineSearch::BuildPath` 0x00A54EF0]
#[test]
fn fort_drakons_second_floor_walks_give_up_and_bar_where_vanillas_do() {
    let Some((app, bare, area, _)) = area_on_grid("cli210ar_fort_second_floor") else {
        return;
    };
    let install = app.world().resource::<crate::world::level::Install>().0.clone();
    let ground = Some(Ground::read(&install, &area.layout));
    let world = rules::rules(app.world());
    // However fast the host searches: a clock that stands still, as a release build's search all but does (#300: the
    // whole long leg in about 2.6 ms).
    let g = &grid(&app)
        .clone()
        .with_clock(paragon_core::ai::pathfinding::stopwatch::Clock::default());
    let walker = Mover {
        budget: Some(SEARCH_LIMIT),
        ..Default::default()
    };
    let walk = |from: Vec2, to: Vec2| g.find_route(from.core(), to.core(), walker).expect("an answer");
    let near = area
        .placeables
        .iter()
        .find(|p| p.template == "genip_door_tev_lrg" && p.at.truncate().distance(Vec2::new(30.77, -100.11)) < 0.1)
        .expect("the near door");
    // East past the locked door: given up at its face.
    let past = walk(Vec2::new(20.0, -105.0), Vec2::new(45.0, -104.7));
    let end = past.points.last().expect("as far as it goes").xy().glam();
    assert!(past.barred.is_none() && end.x < 27.6, "{end:?}");
    for to in [Vec2::new(5.0, -100.0), Vec2::new(25.0, -100.0)] {
        let from = Vec2::new(39.09, -118.94);
        let barred = walk(from, to).barred.expect("barred by a door");
        assert!(
            shuts(&install, near, &bare, g.cell_of(barred)),
            "to {to:?}: barred at {barred:?}, not in the near door"
        );
        let id = world
            .ids()
            .into_iter()
            .find(|&id| {
                world
                    .place(id)
                    .is_some_and(|p| p.position.xy().glam().distance(near.at.truncate()) < 0.01)
            })
            .expect("the near door's object");
        let spot = walker_spot(&install, g, world, id, ground.as_ref(), from.extend(0.0), false).expect("a spot");
        let there = walk(from, spot);
        assert!(there.barred.is_none(), "the near door's spot {spot:?} is barred");
        assert!(there.points.last().expect("a path").xy().glam().distance(spot) < 0.5);
    }
}
