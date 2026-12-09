//! Live 3D ground path & attack-range preview during the active player's turn.

use paragon_engine::input::UnderCursor;
use paragon_engine::movement::ground::walk_scene;
use paragon_engine::movement::walk::{PathResult, find_path};
use paragon_engine::vector::ToCore;
use paragon_plugin::prelude::*;

use crate::core::rules::{attack_cost_ms, walk_cost_ms};
use crate::core::types::{HoverPreview, TurnPhase};
use crate::plugin::state::{TurnBasedState, TurnHudState};

/// Updates [`TurnHudState::preview`] and submits 3D ground paths/rings into [`ModWorldDraw`].
pub fn update_hover_preview(world: &mut World) {
    if let Some(mut draw) = world.get_resource_mut::<ModWorldDraw>() {
        draw.clear();
    }
    if !world.contains_resource::<ActiveModule>() {
        return;
    }

    let ui_state = *world.resource::<ModUiState>();
    let cursor = world
        .get_resource::<UnderCursor>()
        .copied()
        .unwrap_or(UnderCursor::Nothing);
    let state = world.resource::<TurnBasedState>().clone();
    let tables = world.resource::<ModTables>().clone();
    let install = world.get_resource::<Install>().map(|i| i.0.clone());

    let budget = state.machine.lock().unwrap().budget_view();
    let Some(budget) = budget else {
        world.resource_mut::<TurnHudState>().preview = HoverPreview::default();
        return;
    };

    // Subtle crimson turn ring beneath an active AI enemy (the hero already has DAO's golden selection ring).
    if budget.phase == TurnPhase::AiTurn
        && let Some(pos) = {
            let rules = ParagonWorld::from_ecs(world);
            rules.place(budget.active_id).map(|p| p.position)
        }
    {
        world.resource_mut::<ModWorldDraw>().ground_decal(
            pos,
            0.78,
            GroundDecalKind::TrailRing,
            Color::srgba(0.95, 0.18, 0.14, 0.92),
        );
    }

    if !matches!(budget.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) || ui_state.over_any_ui() {
        world.resource_mut::<TurnHudState>().preview = HoverPreview::default();
        return;
    }

    let preview = {
        let rules = ParagonWorld::from_ecs(world);
        let Some(from) = rules.place(budget.active_id).map(|p| p.position) else {
            world.resource_mut::<TurnHudState>().preview = HoverPreview::default();
            return;
        };

        let search = |from: Vec3, to: Vec3| -> PathResult {
            if let Some(inst) = install.as_deref() {
                find_path(rules, inst, from, to)
            } else {
                PathResult {
                    reachable: true,
                    waypoints: vec![from, to],
                    length: (to.x - from.x).hypot(to.y - from.y),
                    blocked_by_door: None,
                }
            }
        };

        match cursor {
            UnderCursor::Nothing => HoverPreview::default(),
            UnderCursor::Ground { at, walkable } => {
                let at = at.core();
                if walkable {
                    let path = search(from, at);
                    let cost = walk_cost_ms(path.length, budget.free_step_left_m, budget.pace_mps);
                    let affordable = path.reachable && cost <= budget.remaining_ms;
                    HoverPreview {
                        active: true,
                        label: if !path.reachable {
                            "Blocked".to_owned()
                        } else if affordable {
                            format!("Move {:.1}m ({:.1}s)", path.length, cost as f32 / 1000.0)
                        } else {
                            format!("Too far: {:.1}m ({:.1}s)", path.length, cost as f32 / 1000.0)
                        },
                        distance_m: path.length,
                        cost_ms: cost,
                        affordable,
                        reachable: path.reachable,
                        overflows: !affordable,
                        waypoints: path.waypoints,
                        target_pos: Some(at),
                        target_radius: 0.38,
                    }
                } else {
                    HoverPreview {
                        active: true,
                        label: "Unreachable".to_owned(),
                        distance_m: 0.0,
                        cost_ms: 0,
                        affordable: false,
                        reachable: false,
                        overflows: false,
                        waypoints: Vec::new(),
                        target_pos: Some(at),
                        target_radius: 0.35,
                    }
                }
            }
            UnderCursor::Object(target_id) => {
                if target_id == budget.active_id {
                    HoverPreview::default()
                } else if let Some(target_pos) = rules.place(target_id).map(|p| p.position) {
                    let hostile = is_hostile(rules, budget.active_id, target_id);
                    let target_name = creature_name(rules, &tables, target_id);
                    if hostile {
                        let los = walk_scene().is_none_or(|g| {
                            let eye_a = from + Vec3::Z * 1.4;
                            let eye_b = target_pos + Vec3::Z * 1.4;
                            g.line_of_sight([eye_a.x, eye_a.y, eye_a.z], [eye_b.x, eye_b.y, eye_b.z])
                        });
                        let approach = attack_approach(rules, &tables, los, budget.active_id, target_id);
                        let (path_pts, walk_m, reachable) = if approach.in_reach && approach.line_of_sight {
                            (vec![from, target_pos], 0.0, true)
                        } else {
                            let path = search(from, target_pos);
                            let trimmed_len = (path.length - approach.strike_distance).max(0.0);
                            (path.waypoints, trimmed_len, path.reachable)
                        };
                        let walk_ms = walk_cost_ms(walk_m, budget.free_step_left_m, budget.pace_mps);
                        let atk_ms = attack_cost_ms(approach.ranged);
                        let total_ms = walk_ms + atk_ms;
                        let affordable = reachable && total_ms <= budget.remaining_ms;
                        let verb = if approach.ranged { "Shoot" } else { "Attack" };
                        HoverPreview {
                            active: true,
                            label: if !reachable {
                                format!("{verb} {target_name}: Blocked")
                            } else if affordable {
                                format!("{verb} {target_name} ({:.1}s)", total_ms as f32 / 1000.0)
                            } else {
                                format!("{verb} {target_name} ({:.1}s, overflows)", total_ms as f32 / 1000.0)
                            },
                            distance_m: walk_m,
                            cost_ms: total_ms,
                            affordable,
                            reachable,
                            overflows: reachable && !affordable,
                            waypoints: path_pts,
                            target_pos: Some(target_pos),
                            target_radius: 0.72,
                        }
                    } else {
                        HoverPreview::default()
                    }
                } else {
                    HoverPreview::default()
                }
            }
        }
    };

    if preview.active {
        let gold = Color::srgba(1.0, 0.84, 0.38, 0.95);
        let red = Color::srgba(0.95, 0.16, 0.12, 0.96);
        let max_walk_m = budget.free_step_left_m + budget.remaining_secs() * budget.pace_mps;

        let mut draw = world.resource_mut::<ModWorldDraw>();
        if preview.waypoints.len() >= 2 {
            emit_dotted_ring_trail(&mut draw, &preview.waypoints, max_walk_m, preview.reachable, gold, red);
        }
        if let Some(pos) = preview.target_pos {
            let marker_color = if preview.reachable && preview.affordable {
                gold
            } else {
                red
            };
            draw.ground_decal(pos, 0.50, GroundDecalKind::MoveTarget, marker_color);
        }
    }

    world.resource_mut::<TurnHudState>().preview = preview;
}

/// Places small glowing ground rings along `waypoints` matching `DAOTurnBased/src/game/Preview.cpp`:
/// starting `0.70 m` from the walker (clear of the walker's selection ring), stopping `0.40 m`
/// short of the destination marker, spaced every `0.22 m` (widened if needed to cap at 140 rings),
/// colored gold within `max_walk_m` and crimson beyond the turn's remaining reach.
fn emit_dotted_ring_trail(
    draw: &mut ModWorldDraw,
    waypoints: &[Vec3],
    max_walk_m: f32,
    reachable: bool,
    gold: Color,
    red: Color,
) {
    const START_OFFSET_M: f32 = 0.70;
    const END_MARGIN_M: f32 = 0.40;
    const BASE_STEP_M: f32 = 0.22;
    const MAX_RINGS: usize = 140;
    const RING_RADIUS_M: f32 = 0.11;

    let mut seg_lens = Vec::with_capacity(waypoints.len().saturating_sub(1));
    let mut total_len = 0.0f32;
    for pair in waypoints.windows(2) {
        let d = (pair[1].x - pair[0].x).hypot(pair[1].y - pair[0].y);
        seg_lens.push(d);
        total_len += d;
    }

    let usable_end = total_len - END_MARGIN_M;
    if usable_end <= START_OFFSET_M {
        return;
    }

    let span = usable_end - START_OFFSET_M;
    let step = BASE_STEP_M.max(span / MAX_RINGS as f32);

    let mut dist = START_OFFSET_M;
    let mut seg_idx = 0usize;
    let mut seg_start = 0.0f32;
    while dist <= usable_end {
        while seg_idx + 1 < seg_lens.len() && seg_start + seg_lens[seg_idx] < dist {
            seg_start += seg_lens[seg_idx];
            seg_idx += 1;
        }
        let seg_len = seg_lens[seg_idx];
        let t = if seg_len > 1e-4 {
            ((dist - seg_start) / seg_len).clamp(0.0, 1.0)
        } else {
            0.0
        };
        let a = waypoints[seg_idx];
        let b = waypoints[seg_idx + 1];
        let pos = Vec3::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t, a.z + (b.z - a.z) * t);
        let color = if reachable && dist <= max_walk_m + 0.05 {
            gold
        } else {
            red
        };
        draw.ground_decal(pos, RING_RADIUS_M, GroundDecalKind::TrailRing, color);
        dist += step;
    }
}
