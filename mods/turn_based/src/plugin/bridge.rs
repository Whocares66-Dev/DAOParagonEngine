//! Bridges live Paragon ECS world state with [`crate::core::machine::TurnMachine`] and executes
//! emitted [`MachineDirective`]s through [`paragon_plugin`] resources.

use std::collections::HashSet;
use std::sync::Arc;

use paragon_plugin::prelude::*;

use crate::core::rules::{COMBAT_RADIUS_M, JOIN_RADIUS_M};
use crate::core::types::MachineDirective;
use crate::plugin::options::MOD_ID;
use crate::plugin::state::{TurnBasedState, TurnCommandGate, TurnHudState};

/// Returns whether a hostile creature at `min_dist_to_party` meters from the party should be
/// snapshotted: existing combatants are tracked independently of join radius, mid-combat newcomers
/// must lie within [`JOIN_RADIUS_M`] (30 m), and out-of-combat detection uses [`COMBAT_RADIUS_M`] (50 m).
pub(crate) fn should_include_hostile(in_combat: bool, already_tracked: bool, min_dist_to_party: f32) -> bool {
    if !in_combat {
        min_dist_to_party <= COMBAT_RADIUS_M
    } else if already_tracked {
        true
    } else {
        min_dist_to_party <= JOIN_RADIUS_M
    }
}

/// Installs [`TurnCommandGate`] into `ModHooks` once the core world is ready.
pub fn install_command_gate(mut hooks: Option<ResMut<ModHooks>>, mut state: ResMut<TurnBasedState>) {
    if state.gate_installed {
        return;
    }
    let Some(ref mut hooks) = hooks else {
        return;
    };
    hooks.add_command_gate_keyed(MOD_ID, 0, Arc::new(TurnCommandGate::new(state.machine.clone())));
    state.gate_installed = true;
}

/// Pre-world-tick bridge: ensures command gate is wired, handles `GameLoaded` and
/// `CommandEnded` events, and flushes any pending directives before Paragon steps the world.
pub fn pre_tick_turn_machine(
    mut state: ResMut<TurnBasedState>,
    mut hooks: Option<ResMut<ModHooks>>,
    mut game_loaded: MessageReader<GameLoaded>,
    mut cmd_ended: MessageReader<CommandEnded>,
    mut actions: ResMut<ModActions>,
    mut pause_gate: ResMut<ModPauseGate>,
    mut speed: ResMut<ModSpeedOverride>,
    mut hud: ResMut<ModHudOverrides>,
    mut camera: ResMut<ModCameraDirector>,
    mut effect_clocks: Option<ResMut<EffectClockControl>>,
    mut hud_state: ResMut<TurnHudState>,
) {
    // Late-install command gate if ModHooks was inserted after Startup.
    if !state.gate_installed
        && let Some(ref mut h) = hooks
    {
        h.add_command_gate_keyed(MOD_ID, 0, Arc::new(TurnCommandGate::new(state.machine.clone())));
        state.gate_installed = true;
    }

    let mut machine = state.machine.lock().unwrap();
    if game_loaded.read().next().is_some() {
        machine.reset_for_load();
        hud_state.scroll_offset = 0;
        hud_state.hovered_fighter = None;
    }

    for ev in cmd_ended.read() {
        machine.on_command_ended(ev.object, ev.kind);
    }

    let directives = machine.take_directives();
    drop(machine);

    apply_directives(
        &directives,
        &mut actions,
        &mut pause_gate,
        &mut speed,
        &mut hud,
        hooks.as_deref_mut(),
        &mut camera,
        effect_clocks.as_deref_mut(),
    );
}

/// Post-world-tick bridge: snapshots party & nearby hostiles from the live ECS `ParagonWorld`,
/// ticks [`TurnMachine`], requests portraits for every combatant, and applies directives.
pub fn post_tick_turn_machine(world: &mut World) {
    if !world.contains_resource::<ActiveModule>() {
        return;
    }
    let state = world.resource::<TurnBasedState>().clone();

    // Skip world enumeration and creature snapshotting entirely when the mod is disabled and any
    // encounter cleanup has finished.
    let (enabled, in_combat_now, tracked_hostiles) = {
        let mut machine = state.machine.lock().unwrap();
        if machine.settings.enabled {
            let tracked = machine
                .order
                .fighters()
                .iter()
                .filter(|f| !f.is_party)
                .map(|f| f.id)
                .collect();
            (true, machine.in_combat(), tracked)
        } else {
            if machine.in_combat() {
                machine.tick(0.0, &[], &[]);
            }
            (false, false, HashSet::new())
        }
    };
    if !enabled {
        apply_pending_directives_world(world, &state);
        return;
    }

    let dt = world
        .get_resource::<Time<Real>>()
        .map_or(0.016, |t| t.delta_secs().min(0.1));
    let tables = world.resource::<ModTables>().clone();

    // Snapshot party members and hostile candidates (existing combatants independently of join
    // radius, newcomers within JOIN_RADIUS_M while in combat, or COMBAT_RADIUS_M out of combat).
    let fighter_ids = {
        let rules = ParagonWorld::from_ecs(world);
        let hero = hero_id(rules);
        let party_ids = party_members(rules);
        let mut party_snaps = Vec::with_capacity(party_ids.len());
        for id in &party_ids {
            party_snaps.push(snapshot_creature(rules, &tables, *id));
        }

        let area_creatures = creatures_in_area(rules, hero);
        let mut hostile_snaps = Vec::new();
        for id in area_creatures {
            if party_ids.contains(&id) {
                continue;
            }
            if !is_hostile(rules, hero, id) {
                continue;
            }
            let already_tracked = tracked_hostiles.contains(&id);
            let min_dist = party_ids
                .iter()
                .map(|&p| distance_between(rules, p, id))
                .fold(f32::INFINITY, f32::min);
            if !should_include_hostile(in_combat_now, already_tracked, min_dist) {
                continue;
            }
            let snap = snapshot_creature(rules, &tables, id);
            if snap.exists && snap.active && !snap.dead {
                hostile_snaps.push(snap);
            }
        }

        let mut machine = state.machine.lock().unwrap();
        machine.tick(dt, &party_snaps, &hostile_snaps);
        machine.order.fighters().iter().map(|f| f.id).collect::<Vec<u32>>()
    };

    // Request live portraits directly from Paragon's portrait studio for all combatants (party + enemies).
    #[cfg(feature = "gui")]
    if !fighter_ids.is_empty()
        && let Some(mut studio) = world.get_resource_mut::<paragon_engine::ui::portrait::Studio>()
    {
        for id in fighter_ids {
            studio.request_portrait(id);
        }
    }
    #[cfg(not(feature = "gui"))]
    let _ = fighter_ids;

    apply_pending_directives_world(world, &state);
}

fn apply_pending_directives_world(world: &mut World, state: &TurnBasedState) {
    let directives = state.machine.lock().unwrap().take_directives();
    if directives.is_empty() {
        return;
    }

    // Apply directives into SDK resources.
    for dir in &directives {
        match dir {
            MachineDirective::SetPaused { paused } => {
                world.resource_mut::<ModActions>().set_paused(*paused, false);
            }
            MachineDirective::SelectControlled { creature } => {
                world.resource_mut::<ModActions>().select_controlled(*creature);
            }
            MachineDirective::FocusCamera { creature } => {
                world
                    .resource_mut::<ModCameraDirector>()
                    .focus_creature_for(MOD_ID, 0, *creature);
            }
            MachineDirective::ReleaseCamera => {
                world.resource_mut::<ModCameraDirector>().release_for(MOD_ID);
            }
            MachineDirective::ClearCommands { creature, hard } => {
                world.resource_mut::<ModActions>().clear_commands(*creature, *hard);
            }
            MachineDirective::PokeAi { creature } => {
                world.resource_mut::<ModActions>().poke_ai(*creature);
            }
            MachineDirective::FreezeAnimation { creature, frozen } => {
                world
                    .resource_mut::<ModActions>()
                    .set_animation_frozen(*creature, *frozen);
            }
            MachineDirective::HoldEffects { held } => {
                if let Some(mut ec) = world.get_resource_mut::<EffectClockControl>() {
                    ec.set_held(*held);
                }
            }
            MachineDirective::SetOwnClock { creature, own } => {
                if let Some(mut ec) = world.get_resource_mut::<EffectClockControl>() {
                    ec.set_own_clock(*creature, *own);
                }
            }
            MachineDirective::AdvanceSharedEffectsMs { ms } => {
                if let Some(mut ec) = world.get_resource_mut::<EffectClockControl>() {
                    ec.advance_shared_ms(*ms);
                }
            }
            MachineDirective::AdvanceCreatureEffectsMs { creature, ms } => {
                if let Some(mut ec) = world.get_resource_mut::<EffectClockControl>() {
                    ec.advance_object_ms(*creature, *ms);
                }
            }
            MachineDirective::ReleaseConjure { creature } => {
                if let Some(mut ec) = world.get_resource_mut::<EffectClockControl>() {
                    ec.release_conjure(*creature);
                }
            }
            MachineDirective::DisplayFloaty { target, text, color } => {
                world
                    .resource_mut::<ModActions>()
                    .display_floaty(*target, text.clone(), *color);
            }
            MachineDirective::SetSpeedMultiplier { speed } => {
                world.resource_mut::<ModSpeedOverride>().set_for(MOD_ID, 0, *speed);
            }
            MachineDirective::SetDamageMultiplier { mult } => {
                if let Some(mut h) = world.get_resource_mut::<ModHooks>() {
                    h.set_damage_scale_factor(MOD_ID, *mult);
                }
            }
            MachineDirective::InterceptPauseKey { intercept } => {
                world.resource_mut::<ModPauseGate>().set_intercept(MOD_ID, *intercept);
            }
            MachineDirective::SuppressPauseBanner { suppress } => {
                world
                    .resource_mut::<ModHudOverrides>()
                    .set_suppress_pause_indicator(MOD_ID, *suppress);
            }
            MachineDirective::SuppressScriptPause { suppress } => {
                if let Some(mut h) = world.get_resource_mut::<ModHooks>() {
                    h.set_suppress_script_pause(MOD_ID, *suppress);
                }
            }
        }
    }
}

fn apply_directives(
    directives: &[MachineDirective],
    actions: &mut ModActions,
    pause_gate: &mut ModPauseGate,
    speed: &mut ModSpeedOverride,
    hud: &mut ModHudOverrides,
    mut hooks: Option<&mut ModHooks>,
    camera: &mut ModCameraDirector,
    mut effect_clocks: Option<&mut EffectClockControl>,
) {
    for dir in directives {
        match dir {
            MachineDirective::SetPaused { paused } => actions.set_paused(*paused, false),
            MachineDirective::SelectControlled { creature } => actions.select_controlled(*creature),
            MachineDirective::FocusCamera { creature } => camera.focus_creature_for(MOD_ID, 0, *creature),
            MachineDirective::ReleaseCamera => camera.release_for(MOD_ID),
            MachineDirective::ClearCommands { creature, hard } => actions.clear_commands(*creature, *hard),
            MachineDirective::PokeAi { creature } => actions.poke_ai(*creature),
            MachineDirective::FreezeAnimation { creature, frozen } => actions.set_animation_frozen(*creature, *frozen),
            MachineDirective::HoldEffects { held } => {
                if let Some(ec) = effect_clocks.as_deref_mut() {
                    ec.set_held(*held);
                }
            }
            MachineDirective::SetOwnClock { creature, own } => {
                if let Some(ec) = effect_clocks.as_deref_mut() {
                    ec.set_own_clock(*creature, *own);
                }
            }
            MachineDirective::AdvanceSharedEffectsMs { ms } => {
                if let Some(ec) = effect_clocks.as_deref_mut() {
                    ec.advance_shared_ms(*ms);
                }
            }
            MachineDirective::AdvanceCreatureEffectsMs { creature, ms } => {
                if let Some(ec) = effect_clocks.as_deref_mut() {
                    ec.advance_object_ms(*creature, *ms);
                }
            }
            MachineDirective::ReleaseConjure { creature } => {
                if let Some(ec) = effect_clocks.as_deref_mut() {
                    ec.release_conjure(*creature);
                }
            }
            MachineDirective::DisplayFloaty { target, text, color } => {
                actions.display_floaty(*target, text.clone(), *color);
            }
            MachineDirective::SetSpeedMultiplier { speed: sp } => speed.set_for(MOD_ID, 0, *sp),
            MachineDirective::SetDamageMultiplier { mult } => {
                if let Some(h) = hooks.as_deref_mut() {
                    h.set_damage_scale_factor(MOD_ID, *mult);
                }
            }
            MachineDirective::InterceptPauseKey { intercept } => pause_gate.set_intercept(MOD_ID, *intercept),
            MachineDirective::SuppressPauseBanner { suppress } => {
                hud.set_suppress_pause_indicator(MOD_ID, *suppress);
            }
            MachineDirective::SuppressScriptPause { suppress } => {
                if let Some(h) = hooks.as_deref_mut() {
                    h.set_suppress_script_pause(MOD_ID, *suppress);
                }
            }
        }
    }
}
