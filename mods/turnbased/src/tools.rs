//! MCP / remote tool definitions and handlers for Turn-Based Combat.

use paragon_mod_sdk::i18n::Catalog;
use paragon_mod_sdk::remote::{self, parse_bool_switch};
use paragon_mod_sdk::serde_json::{self, json};
use paragon_mod_sdk::{RemoteToolSpec, options};

use crate::core::machine::TurnMachine;
use crate::core::rules::{DAMAGE_LABELS, SPEED_LABELS};
use crate::core::types::TurnPhase;
use crate::{KEY_ENABLED, apply_directives};

pub fn register_tools() {
    remote::register_tool(
        RemoteToolSpec::new(
            "turnbased_state",
            "Read Turn-Based Combat state: enabled/settings, active round and phase, turn budget, and full combatant initiative order.",
            r#"{"type":"object","properties":{},"additionalProperties":false}"#,
        )
        .read_only(),
    );
    remote::register_tool(RemoteToolSpec::new(
        "turnbased_toggle",
        "Enable or disable Turn-Based Combat (takes effect outside of combat only).",
        r#"{"type":"object","properties":{"enabled":{"type":"boolean","description":"Explicit target state; omit to toggle"}},"additionalProperties":false}"#,
    ));
    remote::register_tool(RemoteToolSpec::new(
        "turnbased_end_turn",
        "End the currently active player fighter's turn and bank unused rollover time.",
        r#"{"type":"object","properties":{},"additionalProperties":false}"#,
    ));
    remote::register_tool(RemoteToolSpec::new(
        "turnbased_delay",
        "Delay the currently active player fighter's turn to the end of the current round.",
        r#"{"type":"object","properties":{},"additionalProperties":false}"#,
    ));
    remote::register_tool(RemoteToolSpec::new(
        "turnbased_pause",
        "Toggle player tactical pause during a turn-based fight.",
        r#"{"type":"object","properties":{},"additionalProperties":false}"#,
    ));
}

pub fn handle_remote_tool(
    machine: &mut TurnMachine,
    catalog: &Catalog,
    name: &str,
    args_json: &str,
) -> Result<String, String> {
    match name {
        "turnbased_state" => Ok(state_json(machine)),
        "turnbased_toggle" => {
            if machine.in_combat() {
                return Err("cannot toggle turn-based combat during active combat".to_owned());
            }
            let target = parse_bool_switch(args_json, name, "enabled")?.unwrap_or(!machine.settings.enabled);
            options::set_toggle(KEY_ENABLED, target);
            let mut next = machine.settings;
            next.enabled = target;
            machine.apply_settings(next);
            let dirs = machine.take_directives();
            apply_directives(&dirs, catalog);
            Ok(state_json(machine))
        }
        "turnbased_end_turn" => {
            if !machine.in_combat() {
                return Err("not currently in turn-based combat".to_owned());
            }
            machine.request_end_turn();
            let dirs = machine.take_directives();
            apply_directives(&dirs, catalog);
            Ok(state_json(machine))
        }
        "turnbased_delay" => {
            if !machine.in_combat() {
                return Err("not currently in turn-based combat".to_owned());
            }
            machine.request_delay_turn();
            let dirs = machine.take_directives();
            apply_directives(&dirs, catalog);
            Ok(state_json(machine))
        }
        "turnbased_pause" => {
            if !machine.in_combat() {
                return Err("not currently in turn-based combat".to_owned());
            }
            machine.toggle_player_pause();
            let dirs = machine.take_directives();
            apply_directives(&dirs, catalog);
            Ok(state_json(machine))
        }
        other => Err(format!("unknown turnbased tool {other:?}")),
    }
}

fn phase_name(phase: TurnPhase) -> &'static str {
    match phase {
        TurnPhase::Idle => "idle",
        TurnPhase::AwaitingPlayer => "awaiting_player",
        TurnPhase::ExecutingPlayer => "executing_player",
        TurnPhase::Settling => "settling",
        TurnPhase::AiTurn => "ai_turn",
        TurnPhase::Suspended => "suspended",
    }
}

fn state_json(machine: &TurnMachine) -> String {
    let budget = machine.budget_view().map(|b| {
        let active_name = machine.order.fighter(b.active_id).map_or("", |f| f.name.as_str());
        json!({
            "active_id": b.active_id,
            "active_name": active_name,
            "round": b.round,
            "phase": phase_name(b.phase),
            "remaining_ms": b.remaining_ms,
            "total_ms": b.total_ms,
            "remaining_secs": b.remaining_secs(),
            "total_secs": b.total_secs(),
            "remaining_meters": b.remaining_meters(),
            "pace_mps": b.pace_mps,
            "can_delay": b.can_delay,
            "player_paused": b.player_paused,
        })
    });

    let fighters: Vec<_> = machine
        .order
        .fighters()
        .iter()
        .map(|f| {
            let s = &f.last_snapshot;
            json!({
                "id": f.id,
                "name": f.name,
                "tag": f.tag,
                "is_party": f.is_party,
                "is_hero": f.is_hero,
                "initiative": f.initiative,
                "delayed": f.delayed_this_round,
                "dead": s.dead,
                "hp": s.health_current,
                "hp_max": s.health_total,
                "energy": s.energy_current,
                "energy_max": s.energy_total,
            })
        })
        .collect();

    let damage_label = DAMAGE_LABELS
        .get(machine.settings.damage_scale_index)
        .copied()
        .unwrap_or("Unknown");
    let speed_label = SPEED_LABELS
        .get(machine.settings.fight_speed_index)
        .copied()
        .unwrap_or("Unknown");

    serde_json::to_string(&json!({
        "enabled": machine.settings.enabled,
        "in_combat": machine.in_combat(),
        "phase": phase_name(machine.phase()),
        "damage_scale": damage_label,
        "fight_speed": speed_label,
        "budget": budget,
        "fighters": fighters,
    }))
    .unwrap_or_else(|_| "{}".to_owned())
}
