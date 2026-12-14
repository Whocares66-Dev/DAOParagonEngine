//! Read the JSON log and the script trace.

use crate::remote::{bad, param_str, param_u64};
use crate::scripting::ScriptTrace;
use bevy::prelude::*;
use bevy::remote::BrpResult;
use serde_json::{Value, json};

/// The most lines `paragon/log` answers with when `limit` is not given: a page a reader takes in at once.
const LOG_PAGE: u64 = 200;

/// Issue #86: the log's lines as PARAGON_LOG_JSON has them (log_json.rs), each whole: from line `since` (0, the first),
/// of `level` or more severe (error, warn, info, debug, trace), whose target begins with `target`, whose message holds
/// `contains` (without case), at most `limit`. Answers the lines and `next`, the `since` that goes on from them.
pub(in crate::remote) fn log_lines(
    In(params): In<Option<Value>>,
    settings: Option<Res<crate::settings::Settings>>,
) -> BrpResult {
    let path = settings
        .as_ref()
        .and_then(|s| s.diagnostics.log_json.as_deref())
        .ok_or_else(|| bad("PARAGON_LOG_JSON names no file: the log is written as JSON lines only when it does"))?;
    let text = |name: &str| param_str(params.as_ref(), name).map(str::to_owned);
    let level = match param_str(params.as_ref(), "level") {
        Some(level) => Some(level.parse().map_err(|_| bad(format!("no log level {level}")))?),
        None => None,
    };
    let query = crate::log_json::Query {
        since: param_u64(params.as_ref(), "since").unwrap_or(0) as usize,
        level,
        target: text("target"),
        contains: text("contains"),
        limit: param_u64(params.as_ref(), "limit").unwrap_or(LOG_PAGE) as usize,
    };
    let file = std::fs::File::open(path).map_err(|e| bad(format!("{}: {e}", path.display())))?;
    let found = crate::log_json::query(std::io::BufReader::new(file), &query)
        .map_err(|e| bad(format!("{}: {e}", path.display())))?;
    Ok(Value::Object(
        [
            ("lines".to_owned(), Value::Array(found.lines)),
            ("next".to_owned(), json!(found.next)),
        ]
        .into_iter()
        .collect(),
    ))
}

/// The script trace since `after` (a line's number): events delivered and commands begun and ended.
#[expect(
    clippy::unnecessary_wraps,
    reason = "a remote method's handler, registered with Bevy's remote plugin, answers a BrpResult whether or not it can fail"
)]
pub(in crate::remote) fn trace(In(params): In<Option<Value>>, trace: Res<ScriptTrace>) -> BrpResult {
    let after = param_u64(params.as_ref(), "after").unwrap_or(0);
    let lines: Vec<Value> = trace
        .since(after)
        .map(|(n, line)| json!({ "n": n, "line": line }))
        .collect();
    Ok(Value::Object(
        [
            ("lines".to_owned(), Value::Array(lines)),
            ("last".to_owned(), json!(trace.last())),
        ]
        .into_iter()
        .collect(),
    ))
}

/// Bound disk and parsing work on the engine thread to the last 256 KiB, even after hours of play.
fn recent_log(path: &std::path::Path) -> std::io::Result<Value> {
    use std::io::{BufRead, Seek, SeekFrom};
    let mut file = std::io::BufReader::new(std::fs::File::open(path)?);
    let start = file.get_ref().metadata()?.len().saturating_sub(256 * 1024);
    if start > 0 {
        file.seek(SeekFrom::Start(start - 1))?;
        file.skip_until(b'\n')?;
    }
    let query = crate::log_json::Query {
        since: 0,
        level: Some(bevy::log::Level::WARN),
        target: None,
        contains: None,
        limit: usize::MAX,
    };
    let mut counts = std::collections::BTreeMap::new();
    let (mut warn, mut error) = (0, 0);
    for line in crate::log_json::query(file, &query)?.lines {
        let level = line["level"].as_str().unwrap_or_default();
        if level == "ERROR" {
            error += 1;
        } else {
            warn += 1;
        }
        let message = line["message"].as_str().unwrap_or_default();
        let prefix: String = message
            .split(": ")
            .next()
            .unwrap_or_default()
            .chars()
            .take(96)
            .collect();
        *counts.entry((level.to_owned(), prefix)).or_insert(0usize) += 1;
    }
    let mut top: Vec<_> = counts.into_iter().collect();
    top.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    let top: Vec<_> = top
        .into_iter()
        .take(15)
        .map(|((level, prefix), count)| json!({"level":level,"prefix":prefix,"count":count}))
        .collect();
    Ok(json!({"warn":warn,"error":error,"top":top}))
}

/// An encounter can swap an enemy for a living dialogue actor who joins the
/// party. The retired actor can still have a bag and a marker. Require a
/// different template and the same named character, not just a shared bark.
fn living_replacement(
    w: &paragon_core::world::World,
    area: u32,
    corpse: &paragon_core::world::state::object::Object,
) -> Option<u32> {
    use crate::conversation::dialogue::open_conversation::Dialogue;
    use paragon_core::world::state::activity::Activity;
    if !corpse.dialog.is_set() || corpse.resref.is_empty() || corpse.name == Default::default() {
        return None;
    }
    let owner = w.ecs().get_resource::<Dialogue>().and_then(Dialogue::owner);
    owner
        .into_iter()
        .chain(w.party_state().membership.pool().iter().copied())
        .find(|&id| {
            w.creature(id).is_some()
                && w.activity(id).is_some_and(Activity::is_active)
                && w.place(id).is_some_and(|p| p.area == area)
                && !w.is_dead(id)
                && w.get(id).is_some_and(|live| {
                    !live.resref.is_empty()
                        && live.resref != corpse.resref
                        && live.dialog == corpse.dialog
                        && super::area::name(w, live) == super::area::name(w, corpse)
                })
        })
}

/// A quest can stage a hidden corpse beside a placeable that handles the
/// interaction with the body. Both can be dormant while the NPC is alive.
/// Match the named conversation at the body, even after the NPC leaves.
fn staged_body(w: &paragon_core::world::World, corpse: &paragon_core::world::state::object::Object) -> Option<u32> {
    use paragon_core::world::state::object::ObjectType;
    if !corpse.dialog.is_set() || corpse.name == Default::default() {
        return None;
    }
    let at = w.place(corpse.id)?;
    w.area_lists(at.area)?.statics().iter().copied().find(|&id| {
        w.get(id).is_some_and(|o| {
            o.kind == ObjectType::Placeable
                && o.dialog == corpse.dialog
                && o.name != Default::default()
                && super::area::name(w, o) == super::area::name(w, corpse)
                && w.place(id).is_some_and(|p| p.position.distance(at.position) <= 0.5)
        })
    })
}

/// A pooled corpse normally has no bag. creature_core can also force a
/// non-interactive bag, hide it and schedule its destruction. The creature
/// keeps that id after removal (GetCreatureBodyBag, 0x0065F407).
fn returned_without_pickup(w: &paragon_core::world::World, id: u32) -> bool {
    if !w.get_pool_available(id) {
        return false;
    }
    let Some(bag) = w.creature(id).and_then(|c| c.corpse.body_bag) else {
        return true;
    };
    w.get(bag).is_none()
        || (w.placeable(bag).is_some()
            && w.activity(bag).is_some_and(|a| !a.is_active())
            && w.standing(bag).is_some_and(|s| !s.interaction.interactive)
            && w.destroyable(bag)
            && paragon_core::world::destroy::due_at(w, bag).is_some())
}

/// On a step the controller's rounded foot can rest on the upper edge while
/// the centre ray sees the lower floor. Probe the bottom cap across the
/// controller's contact margin. A wall beside the cap overlaps both probes.
pub(super) fn supported_on_edge(
    ground: &crate::movement::ground::Ground,
    [x, y, z]: [f32; 3],
    capsule: paragon_core::world::placement::Controller,
) -> bool {
    use paragon_core::ai::movement::controller::{MOVE_MASK, SKIN};
    let centre = z + capsule.above - 0.5 * capsule.height;
    let radius = capsule.radius + SKIN;
    ground
        .with_collision(|scene| {
            scene.overlaps_sphere([x, y, centre - SKIN], radius, MOVE_MASK)
                && !scene.overlaps_sphere([x, y, centre + SKIN], radius, MOVE_MASK)
        })
        .unwrap_or(false)
}

pub(in crate::remote) fn watchdog(
    In(_): In<Option<Value>>,
    world: &World,
    shapes: crate::input::controls::CreatureShapes,
) -> BrpResult {
    use super::area;
    use crate::save::savegame::loading::{LoadOutcome, LoadTracker};
    use paragon_core::{
        conversation::dialog_participant::Frozen,
        gui::{GameMode, explore_actions::is_hostile},
        world::{
            World as Rules,
            game::NoTables,
            state::{
                object::{Object, ObjectType},
                object_table::Objects,
            },
        },
    };
    let w = Rules::from_ecs(world);
    let mode = w.game_mode_controller().mode();
    let mut issues = Vec::new();
    let area = w
        .place(w.hero())
        .map(|p| p.area)
        .or_else(|| {
            issues.push(json!({"kind":"invalid_position","id":w.hero()}));
            world.get_resource::<crate::world::level::ShownArea>()?.0
        })
        .ok_or_else(|| bad("no active area"))?;
    let tables = area::tables(world);
    let data = crate::scripting::install_data::as_data(tables.as_ref()).unwrap_or(&NoTables);
    let ground = crate::movement::ground::Ground::walk_of(world);
    let grid = w.walk_grid(area);
    let mut hostiles = Vec::new();
    let mut scenery = Vec::new();
    let mut idle = Vec::new();
    let mut checked = 0;
    let mut held = None;
    for (id, entity) in world.resource::<Objects>().iter() {
        if !matches!(mode, GameMode::Dialog | GameMode::Cutscene) && world.get::<Frozen>(entity).is_some() {
            issues.push(json!({"kind":"frozen","id":id}));
        }
        let Some(o) = world.get::<Object>(entity).filter(|o| o.kind == ObjectType::Creature) else {
            continue;
        };
        let place = w.place(id);
        if place.is_none() && id == w.hero() {
            continue;
        }
        if place.is_some_and(|p| p.area != area) {
            continue;
        }
        checked += 1;
        let position = place
            .map(|p| p.position)
            .filter(|p| p.to_array().into_iter().all(f32::is_finite));
        let active = w
            .activity(id)
            .is_some_and(paragon_core::world::state::activity::Activity::is_active);
        if w.is_dead(id) {
            let loot = area::corpse(w, data, o);
            if loot.items || loot.sparkle {
                // HasLootableItems reads the shared party pack for a downed
                // follower. Only a bag or marker indicates a pickup here.
                if loot.bag.is_none() && !loot.sparkle && w.pack_of(id) == w.party() {
                    continue;
                }
                // OnCreated can restore the innate marker from the slot's
                // retained inventory even though no body is in the scene.
                if !active && position.is_some() && !w.is_hero(id) && returned_without_pickup(w, id) {
                    scenery.push(json!({"kind":"returned_to_pool","id":id}));
                    continue;
                }
                if !active
                    && position.is_some()
                    && !w.is_hero(id)
                    && let Some(replacement) = living_replacement(w, area, o)
                {
                    scenery.push(json!({"kind":"retired_actor","id":id,"replacement":replacement,"bag":loot.bag}));
                    continue;
                }
                if !active
                    && loot.bag.is_none()
                    && !w.is_hero(id)
                    && let Some(body) = staged_body(w, o)
                {
                    scenery.push(json!({"kind":"staged_body","id":id,"placeable":body}));
                    continue;
                }
                // ApplySpawnDead temporarily activates even a disabled encounter's
                // preplaced bodies. They can have treasure and a marker before
                // the encounter opens. Check them normally once active.
                if !active
                    && position.is_some()
                    && loot.bag.is_none()
                    && !w.is_hero(id)
                    && w.script_state(id)
                        .is_some_and(|s| s.locals.ints.get(paragon_core::game::effects::death::SPAWN_DEAD) == Some(&1))
                {
                    scenery.push(json!({"kind":"inactive_spawn_dead","id":id}));
                    continue;
                }
                // Exploding creatures (creature_core) hide until DestroyObject fires.
                // Their inventory never becomes a pickup. A refused destroy leaves
                // the pending flag set, so require a real event and an eligible target.
                if !active
                    && position.is_some()
                    && !loot.sparkle
                    && loot.bag.is_none()
                    && !w.is_hero(id)
                    && w.destroyable(id)
                    && paragon_core::world::destroy::due_at(w, id).is_some()
                {
                    continue;
                }
                // Picking skips hidden drawings. Both room visibility and distance
                // culling can hide a lootable body (see active_wanted).
                let shown = paragon_core::world::objects::scene::in_scene(w, id)
                    && paragon_core::world::creature::room_visibility::shown_in_room(w, id);
                let collider = active && shown && held.get_or_insert_with(|| shapes.held()).has_valid_body(id);
                if position.is_none() || !active || (shown && !collider) {
                    issues.push(
                        json!({"kind":"invalid_loot","id":id,"tag":o.tag,"collider":collider,"bag":loot.bag,
                        "position":position.map(paragon_core::math::Vec3::to_array)}),
                    );
                }
            }
            continue;
        }
        let Some(pos) = position else {
            issues.push(json!({"kind":"invalid_position","id":id,"tag":o.tag}));
            continue;
        };
        // Inactive encounters (e.g. the Harrowing's spare wisps) retain their authored
        // positions until activation. Only live actors need to stand on the current ground.
        if !active {
            continue;
        }
        let height = ground
            .and_then(|g| g.ground_height(pos.to_array()))
            .map(|h| h.point[2])
            .or_else(|| {
                let g = grid?;
                let (row, col) = g.cell_of(pos.xy());
                g.index(row, col).map(|_| g.cell_height(pos.xy()))
            });
        let hostile = is_hostile(w, id);
        let member = w.party_state().membership.active().contains(&id);
        if let Some(z) = height
            && (pos.z - z).abs() > 0.75
            && !(pos.z > z
                && ground.is_some_and(|g| {
                    supported_on_edge(
                        g,
                        pos.to_array(),
                        paragon_core::world::placement::controller_of(w, data, id),
                    )
                }))
        {
            // Noninteractive ambient actors can be staged on scenery outside
            // the walk grid, e.g. the Ostagar wall patrol above the ravine.
            // Keep the measurement, but don't treat the ravine as their floor.
            let off_grid = w.standing(id).is_some_and(|s| !s.interaction.interactive)
                && w.orders(id)
                    .is_none_or(|q| q.current.is_none() && q.commands.is_empty())
                && grid.is_some_and(|g| {
                    let (row, col) = g.cell_of(pos.xy());
                    !g.walkable(row, col)
                });
            // Perched wildlife can be interactive above walkable ground. Only
            // exempt an ambient pose explicitly detached from floor physics.
            let perched = pos.z > z
                && !o.dialog.is_set()
                && paragon_core::game::creature_update::ambient_branch(w, id)
                && w.script_state(id)
                    .is_some_and(|s| s.locals.ints.get(paragon_core::gui::PHYSICS_DISABLED) == Some(&1))
                && w.orders(id).is_none_or(|q| {
                    q.current
                        .iter()
                        .chain(&q.commands)
                        .all(|c| c.kind == paragon_core::game::commands::PLAY_ANIMATION)
                });
            let ambient = !member && !hostile && (off_grid || perched);
            let report =
                json!({"kind":"off_ground","id":id,"tag":o.tag,"position":pos.to_array(),"ground":z,"delta":pos.z-z});
            if ambient {
                scenery.push(report);
            } else {
                issues.push(report);
            }
        }
        if hostile {
            hostiles.push((id, pos));
        }
        if member
            && w.creature(id).is_some_and(|c| c.combat.is_in_combat())
            && w.orders(id).is_none_or(|q| q.current.is_none())
        {
            idle.push((id, pos));
        }
    }
    for (id, pos) in idle {
        if let Some((enemy, _)) = hostiles.iter().find(|(_, at)| pos.distance(*at) <= 25.) {
            issues.push(json!({"kind":"idle_in_combat","id":id,"enemy":enemy}));
        }
    }
    #[cfg(feature = "gui")]
    if mode == GameMode::Gui
        // Closing the last panel finishes GUI now. The controller leaves it on the next update.
        && !w.mode_finished()
        && world
            .get_resource::<crate::ui::gui::SharedTree>()
            .is_none_or(|tree| tree.lock().full_screens.is_empty())
    {
        issues.push(json!({"kind":"empty_gui"}));
    }
    if mode == GameMode::Explore
        && w.paused()
        && !w.user_paused()
        && !w.interface().tutorials.paused
        && w.interface().training_mode == 0
    {
        issues.push(json!({"kind":"unexpected_pause"}));
    }
    if let Some(record) = world.get_resource::<LoadTracker>().and_then(LoadTracker::latest)
        && matches!(record.outcome, LoadOutcome::Failed { .. })
    {
        issues.push(json!({"kind":"load_failed","load":crate::remote::status::load_record_json(record)}));
    }
    let logs = world
        .get_resource::<crate::settings::Settings>()
        .and_then(|s| s.diagnostics.log_json.as_deref())
        .map(|path| recent_log(path).unwrap_or_else(|e| json!({"read_error":e.to_string()})));
    Ok(
        json!({"ok":issues.is_empty(),"issues":issues,"summary":{"mode":super::snapshot::mode_name(mode),
        "creatures":checked,"hostiles":hostiles.len(),"scenery":scenery,"logs":logs}}),
    )
}

#[cfg(test)]
#[test]
fn watchdog_counts_complete_warnings_by_prefix() {
    let file = std::env::temp_dir().join(format!("paragon-watchdog-{}.jsonl", std::process::id()));
    std::fs::write(
        &file,
        concat!(
            "{\"level\":\"WARN\",\"message\":\"texture: a\"}\n",
            "{\"level\":\"INFO\",\"message\":\"texture: b\"}\n",
            "{\"level\":\"WARN\",\"message\":\"texture: c\"}\n",
            "{\"level\":\"ERROR\",\"message\":\"script\"}\n",
            "{\"level\":\"ERROR\"}",
        ),
    )
    .unwrap();
    let found = recent_log(&file).unwrap();
    std::fs::remove_file(file).unwrap();
    assert_eq!(found["warn"], 2);
    assert_eq!(found["error"], 1);
    assert_eq!(found["top"][0], json!({"level":"WARN","prefix":"texture","count":2}));
}
