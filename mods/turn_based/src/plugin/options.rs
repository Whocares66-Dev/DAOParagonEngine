//! Declarative native Options & Controls Key Bindings registration, hotkey dispatch, and per-save co-save persistence.

use paragon_plugin::prelude::*;

use crate::core::rules::{DAMAGE_LABELS, SPEED_LABELS};
use crate::core::types::{ModSettings, PartyControl};
use crate::plugin::state::TurnBasedState;

pub const MOD_ID: &str = "turn_based";
pub const KEY_ENABLED: &str = "TurnBasedCombat";
pub const KEY_DAMAGE_SCALE: &str = "TurnBasedDamageScale";
pub const KEY_FIGHT_SPEED: &str = "TurnBasedSpeed";
pub const KEY_PARTY_CONTROL: &str = "party_control";
pub const KEY_CAMERA_FOLLOW: &str = "camera_follow";
pub const KEY_TOGGLE_MODE: &str = "TurnBasedToggle";
pub const KEY_DELAY_TURN: &str = "TurnBasedDelay";
pub const KEY_END_TURN: &str = "TurnBasedEndTurn";

/// Registers all Turn-Based Combat options & keybindings natively into Dragon Age's `optionsmenu.swf`.
pub fn register_options(mut registry: ResMut<ModOptionsRegistry>) {
    registry.register_section(ModOptionSection {
        mod_id: MOD_ID.to_owned(),
        title: "Turn-based".to_owned(),
        tab: ModOptionsTab::Game,
        column: None,
        entries: vec![
            ModOptionEntry::toggle(
                KEY_ENABLED,
                "Turn-based combat",
                "Play fights in turns. Changes outside a fight only.",
                true,
            )
            .out_of_combat_only(),
            ModOptionEntry::toggle(
                KEY_CAMERA_FOLLOW,
                "Camera follows turn",
                "Center the camera on the active combatant at the start of each turn.",
                true,
            ),
            ModOptionEntry::choice(
                KEY_PARTY_CONTROL,
                "Companion control",
                "Default control mode for party companions during turn-based fights.",
                vec!["Manual".to_owned(), "Tactics".to_owned()],
                0,
            ),
            ModOptionEntry::choice(
                KEY_DAMAGE_SCALE,
                "Damage scaling",
                "Damage to your party and enemies during turn-based fights",
                DAMAGE_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                0,
            ),
            ModOptionEntry::choice(
                KEY_FIGHT_SPEED,
                "Fight speed",
                "How fast a turn-based fight runs",
                SPEED_LABELS.iter().map(|s| (*s).to_owned()).collect(),
                1,
            ),
            ModOptionEntry::keybind(
                KEY_TOGGLE_MODE,
                "Toggle turn-based combat",
                "Toggles turn-based combat on or off while out of combat.",
                KeyChord::NONE,
            ),
            ModOptionEntry::keybind(
                KEY_DELAY_TURN,
                "Delay turn",
                "Moves the active fighter to the end of the current round.",
                KeyChord::NONE,
            ),
            ModOptionEntry::keybind(
                KEY_END_TURN,
                "End turn",
                "Ends the active fighter's turn and banks unused rollover time.",
                KeyChord::key(KeyCode::Enter),
            ),
        ],
    });
}

/// Synchronizes `ModOptionsRegistry` changes into [`TurnMachine`] and handles native `ActionKeys` mod hotkeys + Space.
pub fn sync_options_and_hotkeys(
    mut registry: ResMut<ModOptionsRegistry>,
    mut pause_events: MessageReader<PauseKeyPressed>,
    mut key_actions: MessageReader<ModKeyActionFired>,
    state: Res<TurnBasedState>,
    mut last_version: Local<u64>,
) {
    let version = registry.version();
    if *last_version != version {
        *last_version = version;
        let settings = read_settings(&registry);
        state.machine.lock().unwrap().apply_settings(settings);
    }

    let pause_presses = pause_events.read().count();
    if pause_presses > 0 {
        let mut m = state.machine.lock().unwrap();
        for _ in 0..pause_presses {
            m.toggle_player_pause();
        }
    }

    for ev in key_actions.read() {
        match ev.action.as_str() {
            KEY_END_TURN => {
                state.machine.lock().unwrap().request_end_turn();
            }
            KEY_DELAY_TURN => {
                state.machine.lock().unwrap().request_delay_turn();
            }
            KEY_TOGGLE_MODE => {
                let mut m = state.machine.lock().unwrap();
                if !m.in_combat() {
                    let next = !m.settings.enabled;
                    registry.set_bool(MOD_ID, KEY_ENABLED, next);
                    let updated = read_settings(&registry);
                    m.apply_settings(updated);
                }
            }
            _ => {}
        }
    }
}

fn read_settings(registry: &ModOptionsRegistry) -> ModSettings {
    ModSettings {
        enabled: registry.get_bool(MOD_ID, KEY_ENABLED).unwrap_or(true),
        fight_speed_index: registry.get_choice(MOD_ID, KEY_FIGHT_SPEED).unwrap_or(1),
        damage_scale_index: registry.get_choice(MOD_ID, KEY_DAMAGE_SCALE).unwrap_or(0),
        party_control: match registry.get_choice(MOD_ID, KEY_PARTY_CONTROL).unwrap_or(0) {
            1 => PartyControl::Tactics,
            _ => PartyControl::Manual,
        },
        camera_follow: registry.get_bool(MOD_ID, KEY_CAMERA_FOLLOW).unwrap_or(true),
    }
}

/// Persists per-companion Manual/Tactics overrides into Paragon's per-save JSON co-save sidecar.
pub fn capture_cosave(state: Res<TurnBasedState>, mut cosave: ResMut<ModCoSave>) {
    let party_tactics = &state.machine.lock().unwrap().party_tactics;
    if party_tactics.is_empty() {
        cosave.remove(MOD_ID);
    } else if let Err(err) = cosave.write(MOD_ID, party_tactics) {
        warn!("turn_based cosave serialize failed: {err}");
    }
}

/// Restores per-companion Manual/Tactics overrides when a saved game finishes loading.
pub fn restore_cosave(state: Res<TurnBasedState>, cosave: Res<ModCoSave>) {
    let mut machine = state.machine.lock().unwrap();
    machine.party_tactics = cosave.read(MOD_ID).unwrap_or_default();
}
