//! Live 3D ground path & attack-range preview during the active player's turn.

use paragon_mod_sdk::engine::{CursorTarget, InputFrame};
use paragon_mod_sdk::{ColorRgba, GroundDecalKind, Vec3, combat, world_draw};

use crate::core::machine::TurnMachine;
use crate::core::rules::{attack_cost_ms, walk_cost_ms};
use crate::core::types::{HoverPreview, TurnPhase};
use crate::world_view::{FrameWorld, creature_name};

/// Updates `preview` and submits 3D ground paths/rings into `host-world-draw`.
pub fn update_hover_preview(machine: &TurnMachine, frame_world: &FrameWorld, input: &InputFrame) -> HoverPreview {
    world_draw::clear();

    if !frame_world.has_module {
        return HoverPreview::default();
    }

    let Some(budget) = machine.budget_view() else {
        return HoverPreview::default();
    };

    if !matches!(budget.phase, TurnPhase::AwaitingPlayer | TurnPhase::Settling) || input.pointer_over_gui {
        return HoverPreview::default();
    }

    // Do not draw movement/attack previews for the active fighter while another party member is selected.
    let controlled = frame_world.party.selection.controlled;
    if controlled != 0 && controlled != budget.active_id {
        return HoverPreview::default();
    }

    let active_snap = frame_world.snapshot_creature(budget.active_id);
    if !active_snap.exists {
        return HoverPreview::default();
    }
    let from = active_snap.position;

    let preview = match input.cursor_target() {
        CursorTarget::Nothing => HoverPreview::default(),
        CursorTarget::Ground { at, walkable } => {
            if walkable {
                let path = combat::find_path(from, at);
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
                    target_pos: None,
                    target_radius: 0.0,
                }
            }
        }
        CursorTarget::Object(target_id) => {
            if target_id != budget.active_id && combat::is_hostile(budget.active_id, target_id) {
                let target_snap = frame_world.snapshot_creature(target_id);
                if target_snap.exists && !target_snap.dead {
                    let approach = combat::attack_approach(budget.active_id, target_id);
                    let target_pos = target_snap.position;
                    let target_name = if target_snap.name.is_empty() {
                        creature_name(target_id)
                    } else {
                        target_snap.name
                    };
                    let (path_pts, walk_m, reachable) = if approach.in_reach && approach.line_of_sight {
                        (vec![from, target_pos], 0.0, true)
                    } else {
                        let path = combat::find_path(from, target_pos);
                        let trimmed_len = (path.length - approach.strike_distance).max(0.0);
                        (path.waypoints, trimmed_len, path.reachable)
                    };
                    let walk_ms = walk_cost_ms(walk_m, budget.free_step_left_m, budget.pace_mps);
                    let atk_ms = if active_snap.attack_cost_ms > 0 {
                        active_snap.attack_cost_ms
                    } else {
                        attack_cost_ms(approach.ranged)
                    };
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
                        // An attack's walk ends at its target, which already has its own selection ring.
                        target_pos: None,
                        target_radius: 0.72,
                    }
                } else {
                    HoverPreview::default()
                }
            } else {
                HoverPreview::default()
            }
        }
    };

    if preview.active {
        let gold = ColorRgba::new(1.0, 0.84, 0.38, 0.95);
        let red = ColorRgba::new(0.95, 0.16, 0.12, 0.96);
        let max_walk_m = budget.free_step_left_m + budget.remaining_secs() * budget.pace_mps;

        if preview.waypoints.len() >= 2 {
            emit_dotted_ring_trail(&preview.waypoints, max_walk_m, preview.reachable, gold, red);
        }
        if let Some(pos) = preview.target_pos {
            let marker_color = if preview.reachable && preview.affordable {
                gold
            } else {
                red
            };
            world_draw::draw_ground_decal(pos, 0.50, GroundDecalKind::MoveTarget, marker_color);
        }
    }

    preview
}

/// Places small glowing ground rings along `waypoints` matching `DAOTurnBased/src/game/Preview.cpp`:
/// starting `0.70 m` from the walker (clear of the walker's selection ring), stopping `0.40 m`
/// short of the destination marker, spaced every `0.22 m` (widened if needed to cap at 140 rings),
/// colored gold within `max_walk_m` and crimson beyond the turn's remaining reach.
fn emit_dotted_ring_trail(waypoints: &[Vec3], max_walk_m: f32, reachable: bool, gold: ColorRgba, red: ColorRgba) {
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
        world_draw::draw_ground_decal(pos, RING_RADIUS_M, GroundDecalKind::TrailRing, color);
        dist += step;
    }
}
