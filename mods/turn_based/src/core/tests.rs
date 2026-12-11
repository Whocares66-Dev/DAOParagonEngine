use paragon_plugin::combat::{AbilityInfo, MovementEffectValues};
use paragon_plugin::hooks::{CommandDecision, CommandSource};
use paragon_plugin::prelude::{CreatureSnapshot, ModCoSave, Vec3, serde_json};

use crate::core::machine::TurnMachine;
use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{
    SplitMix64, ability_cost_ms, base_turn_budget_ms, effective_pace_mps, movement_rate_multiplier, roll_initiative,
    rollover_cap_ms, tactics_bonus_ms, walk_cost_ms,
};
use crate::core::turn_order::TurnOrder;
use crate::core::types::{MachineDirective, OrderSlot, PartyControl, TurnPhase};

fn make_snap(id: u32, name: &str, in_party: bool, hero: bool, in_combat: bool) -> CreatureSnapshot {
    CreatureSnapshot {
        id,
        name: name.to_owned(),
        tag: name.to_ascii_lowercase(),
        hero,
        in_party,
        exists: true,
        active: true,
        dead: false,
        in_combat,
        rank: 2,
        dexterity: 14.0,
        combat_speed: 4.66,
        health_current: 100.0,
        health_total: 100.0,
        energy_current: 80.0,
        energy_total: 100.0,
        energy_reserved: 20.0,
        is_mage: false,
        tactics_rank: 2,
        survival_rank: 1,
        position: Vec3::ZERO,
        moving: false,
        current_command: 0,
        command_queue_len: 0,
        attack_target: None,
        disabled: false,
        disabled_remaining_secs: 0.0,
        movement_effects: MovementEffectValues::default(),
        running_cooldowns: Vec::new(),
        conjure_held: false,
    }
}

#[test]
fn tactics_bonus_and_rollover_caps_match_daoturnbased() {
    assert_eq!(tactics_bonus_ms(0), 0);
    assert_eq!(tactics_bonus_ms(1), 0);
    assert_eq!(tactics_bonus_ms(2), 500);
    assert_eq!(tactics_bonus_ms(4), 1000);
    assert_eq!(tactics_bonus_ms(6), 1500);

    assert_eq!(rollover_cap_ms(0), 1000);
    assert_eq!(rollover_cap_ms(1), 1500);
    assert_eq!(rollover_cap_ms(2), 1500);
    assert_eq!(rollover_cap_ms(3), 2000);
    assert_eq!(rollover_cap_ms(4), 2000);
    assert_eq!(base_turn_budget_ms(2), 4500);
}

#[test]
fn movement_pace_multiplies_haste_and_slow_ignoring_zeros() {
    let fx = MovementEffectValues {
        rates: vec![1.3, 1.2],
        debuffs: vec![0.0, 0.5],
    };
    let mult = movement_rate_multiplier(&fx);
    assert!((mult - 0.78).abs() < 0.001);
    let pace = effective_pace_mps(4.66, &fx);
    assert!((pace - 4.66 * 0.78).abs() < 0.01);
    assert_eq!(walk_cost_ms(0.8, 1.0, 4.66), 0);
    assert!(walk_cost_ms(5.66, 1.0, 4.66) == 1000);
}

#[test]
fn initiative_and_delay_preserve_next_round_order() {
    let mut rng = SplitMix64::new(42);
    let r = roll_initiative(&mut rng, 18.0, 2);
    assert!((7..=26).contains(&r));

    let mut order = TurnOrder::new(7);
    let a = make_snap(1, "Hero", true, true, true);
    let mut b = make_snap(2, "Alistair", true, false, true);
    b.dexterity = 10.0;
    let c = make_snap(3, "Hurlock", false, false, true);
    order.start_fight(vec![a, b, c]);

    let first_id = order.active_id().unwrap();
    assert!(order.can_delay_active());
    assert!(order.delay_active());
    assert_ne!(order.active_id(), Some(first_id));

    // At start of round (active_index == 0), every fighter appears exactly once with no wrap divider.
    let slots = order.upcoming_slots(10);
    let fighter_ids: Vec<u32> = slots
        .iter()
        .filter_map(|s| match *s {
            OrderSlot::Fighter { id, .. } => Some(id),
            OrderSlot::RoundDivider { .. } => None,
        })
        .collect();
    assert_eq!(fighter_ids.len(), 3);
    assert!(!slots.contains(&OrderSlot::RoundDivider { round: 2 }));

    // After advancing once, active_index == 1: still 3 unique fighters, now separated by Round 2 divider.
    order.advance();
    let mid_slots = order.upcoming_slots(10);
    let mid_ids: Vec<u32> = mid_slots
        .iter()
        .filter_map(|s| match *s {
            OrderSlot::Fighter { id, .. } => Some(id),
            OrderSlot::RoundDivider { .. } => None,
        })
        .collect();
    assert_eq!(mid_ids.len(), 3);
    assert!(mid_slots.contains(&OrderSlot::RoundDivider { round: 2 }));
}

#[test]
fn machine_starts_gates_commands_and_carries_rollover_on_voluntary_end() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0; // Guarantee Hero out-rolls d20 regardless of seed
    hero.tactics_rank = 2; // 4500 ms base, 1500 ms rollover cap
    let mut foe = make_snap(20, "Genlock", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    assert!(m.in_combat());
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);

    // Off-turn foe is blocked!
    assert_eq!(
        m.evaluate_command(20, 1, CommandSource::Script, None, false, 10),
        CommandDecision::Block
    );

    // Active hero's attack is allowed and spends bar.
    assert_eq!(
        m.evaluate_command(10, 1, CommandSource::Player, None, false, 20),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    assert_eq!(m.budget_view().unwrap().remaining_ms, 4500 - 1800);

    // Voluntary End Turn grants rollover capped at 1500 ms!
    m.request_end_turn();
    assert_eq!(m.order.fighter(10).unwrap().carry_ms, 1500);
    assert_eq!(m.active_id(), Some(20));
    assert_eq!(m.phase(), TurnPhase::AiTurn);

    // Combat ends cleanly when foe dies.
    foe.dead = true;
    m.take_directives();
    m.tick(0.016, &[hero], &[foe]);
    assert!(!m.in_combat());
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::HoldEffects { held: false }));
}

#[test]
fn overflowing_conjure_spell_returns_hold_conjure() {
    let mut m = TurnMachine::new(1);
    let mut mage = make_snap(10, "Morrigan", true, true, true);
    mage.dexterity = 100.0;
    mage.tactics_rank = 0; // 4000 ms budget
    let mut foe = make_snap(20, "Darkspawn", false, false, true);
    foe.dexterity = 8.0;
    m.tick(0.016, &[mage], &[foe]);

    let ritual = AbilityInfo {
        id: 10001,
        name: "Tempest".to_owned(),
        ability_type: 2,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 1,
        conjure_loops: 4, // 5000 ms > 4000 ms budget!
        flags: 0,
    };
    assert_eq!(ability_cost_ms(&ritual), 5000);
    let verdict = m.evaluate_command(10, 25, CommandSource::Player, Some(&ritual), false, 20);
    assert_eq!(verdict, CommandDecision::HoldConjure);
    assert_eq!(m.budget_view().unwrap().pending_owed_ms, 1000);
}

#[test]
fn party_tactics_cosave_roundtrip() {
    let mut pt = PartyTactics::default();
    assert_eq!(
        pt.toggle("alistair", false, PartyControl::Manual),
        PartyControl::Tactics
    );
    assert_eq!(pt.toggle("player", true, PartyControl::Tactics), PartyControl::Manual);

    let mut cosave = ModCoSave::default();
    cosave.write("turn_based", &pt).unwrap();
    let encoded = cosave.encode();
    let parsed: serde_json::Value = serde_json::from_str(&encoded).unwrap();
    assert_eq!(parsed["turn_based"]["overrides"]["alistair"], "tactics");

    let restored = ModCoSave::decode(&encoded).unwrap();
    let decoded: PartyTactics = restored.read("turn_based").unwrap();
    assert_eq!(decoded, pt);
    assert_eq!(
        decoded.effective_control("Alistair", false, PartyControl::Manual),
        PartyControl::Tactics
    );
    assert_eq!(
        decoded.effective_control("player", true, PartyControl::Tactics),
        PartyControl::Manual
    );
}

#[test]
fn player_walk_settles_into_idle_before_pausing() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    let mut foe = make_snap(20, "Wisp", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    m.take_directives();

    // Player orders a move.
    assert_eq!(
        m.evaluate_command(10, 2, CommandSource::Player, None, false, 0),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::SetPaused { paused: false }));

    // Move completes: enters Settling (stays unpaused so walk-to-idle blend runs!).
    m.on_command_ended(10, 2);
    assert_eq!(m.phase(), TurnPhase::Settling);
    assert!(
        !m.take_directives()
            .contains(&MachineDirective::SetPaused { paused: true })
    );

    // After 0.2s still settling, unpaused.
    m.tick(0.20, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::Settling);
    assert!(
        !m.take_directives()
            .contains(&MachineDirective::SetPaused { paused: true })
    );

    // After 0.3s more (>= 0.45s total), pauses cleanly into AwaitingPlayer!
    m.tick(0.30, &[hero], &[foe]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert!(
        m.take_directives()
            .contains(&MachineDirective::SetPaused { paused: true })
    );
}

#[test]
fn turn_based_mod_registers_cleanly_in_native_bevy_ecs_app() {
    use paragon_plugin::prelude::*;

    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>();
    app.init_resource::<Time<Real>>();
    ParagonWorld::install(app.world_mut());
    app.register_paragon_mod(&crate::TurnBasedMod).unwrap();

    assert!(app.world().resource::<ModRegistry>().get("turn_based").is_some());
    app.update();

    let reg = app.world().resource::<ModOptionsRegistry>();
    assert_eq!(
        reg.get_bool("turn_based", crate::plugin::options::KEY_ENABLED),
        Some(true)
    );
    assert!(app.world().resource::<ModHooks>().has_command_gates());
}

#[test]
fn all_incapacitated_encounter_bounds_pass_and_resumes_after_recovery() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    hero.disabled = true;
    let mut foe = make_snap(20, "Genlock", false, false, true);
    foe.dexterity = 8.0;
    foe.disabled = true;

    // Starting combat with every fighter incapacitated must not recurse infinitely.
    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    assert!(m.in_combat());
    assert_eq!(m.phase(), TurnPhase::Advancing);
    assert_eq!(m.order.round, 2);

    let dirs = m.take_directives();
    let shared_advances = dirs
        .iter()
        .filter(|d| matches!(d, MachineDirective::AdvanceSharedEffectsMs { ms } if *ms == 4000))
        .count();
    assert_eq!(shared_advances, 1);
    assert!(dirs.contains(&MachineDirective::SetPaused { paused: false }));

    // Next tick after host steps effects and hero recovers resumes normally on hero's turn.
    hero.disabled = false;
    m.tick(0.016, &[hero], &[foe]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert_eq!(m.active_id(), Some(10));
}

#[test]
fn vanished_inactive_or_friendly_opponent_is_removed_and_ends_combat() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    let mut foe = make_snap(20, "Bandit", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone()], &[foe]);
    assert!(m.in_combat());
    m.take_directives();

    // Bridge omits foe because it despawned, became inactive, or turned friendly.
    m.tick(0.016, &[hero], &[]);
    assert!(!m.in_combat());
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 20,
        frozen: false,
    }));
    assert!(dirs.contains(&MachineDirective::HoldEffects { held: false }));
}

#[test]
fn delay_blocked_after_spending_budget_and_preserves_rollover_when_unspent() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 200.0;
    hero.tactics_rank = 0; // 4000 ms base, 1000 ms rollover cap
    let mut ally = make_snap(11, "Alistair", true, false, true);
    ally.dexterity = 100.0;
    let mut foe = make_snap(20, "Genlock", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone(), ally.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(10));

    // Hero banks 1000 ms rollover into round 2 by ending turn early.
    m.request_end_turn();
    assert_eq!(m.order.fighter(10).unwrap().carry_ms, 1000);
    // Advance ally and foe to round 2 so hero starts with 5000 ms (4000 + 1000 carry).
    assert_eq!(m.active_id(), Some(11));
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(20));
    m.tick(1.5, &[hero.clone(), ally.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.budget_view().unwrap().total_ms, 5000);
    assert!(m.budget_view().unwrap().can_delay);

    // Delaying before spending anything moves hero to the end of round 2 AND keeps the 1000 ms carry.
    m.request_delay_turn();
    assert_eq!(m.active_id(), Some(11));
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(20));
    m.tick(1.5, &[hero.clone(), ally.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.budget_view().unwrap().total_ms, 5000);
    assert!(!m.budget_view().unwrap().can_delay); // already delayed / last in round

    // Round 3: after spending an attack and settling back into AwaitingPlayer, Delay is forbidden.
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(10));
    assert!(m.budget_view().unwrap().can_delay);
    assert_eq!(
        m.evaluate_command(10, 1, CommandSource::Player, None, false, 20),
        CommandDecision::Allow
    );
    m.on_command_ended(10, 1);
    m.tick(0.5, &[hero, ally], &[foe]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert!(!m.budget_view().unwrap().can_delay);
    let active_before = m.active_id();
    let rem_before = m.budget_view().unwrap().remaining_ms;
    m.request_delay_turn();
    assert_eq!(m.active_id(), active_before);
    assert_eq!(m.budget_view().unwrap().remaining_ms, rem_before);
}

#[test]
fn removed_combatant_releases_animation_clock_conjure_and_pending_debt() {
    let mut m = TurnMachine::new(1);
    let mut mage = make_snap(10, "Morrigan", true, true, true);
    mage.dexterity = 200.0;
    mage.tactics_rank = 0;
    let mut ally = make_snap(11, "Alistair", true, false, true);
    ally.dexterity = 100.0;
    let mut foe = make_snap(20, "Darkspawn", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[mage.clone(), ally.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(10));

    let ritual = AbilityInfo {
        id: 10001,
        name: "Tempest".to_owned(),
        ability_type: 2,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 1,
        conjure_loops: 4,
        flags: 0,
    };
    assert_eq!(
        m.evaluate_command(10, 25, CommandSource::Player, Some(&ritual), false, 20),
        CommandDecision::HoldConjure
    );
    assert!(m.pending_action(10).is_some());

    // End mage's turn so mage is frozen off-turn while Alistair is active.
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(11));
    m.take_directives();

    // Mage dies off-turn while Alistair & foe remain alive.
    mage.dead = true;
    m.tick(0.016, &[mage, ally], &[foe]);
    assert!(m.in_combat());
    assert!(m.pending_action(10).is_none());
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 10,
        frozen: false,
    }));
    assert!(dirs.contains(&MachineDirective::SetOwnClock {
        creature: 10,
        own: false,
    }));
    assert!(dirs.contains(&MachineDirective::ReleaseConjure { creature: 10 }));
}

#[test]
fn revived_party_member_rejoins_ongoing_encounter() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 200.0;
    let mut ally = make_snap(11, "Wynne", true, false, true);
    ally.dexterity = 100.0;
    let mut foe = make_snap(20, "Ogre", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone(), ally.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(10));

    // Ally dies and is removed from the order.
    ally.dead = true;
    m.tick(0.016, &[hero.clone(), ally.clone()], &[foe.clone()]);
    assert!(!m.order.contains(11));
    m.take_directives();

    // Ally is revived mid-fight and must rejoin the turn order.
    ally.dead = false;
    m.tick(0.016, &[hero.clone(), ally.clone()], &[foe.clone()]);
    assert!(m.order.contains(11));
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 11,
        frozen: true,
    }));

    // Advancing through Hero and Ogre gives the revived companion their turn.
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(20));
    m.tick(1.5, &[hero, ally], &[foe]);
    assert_eq!(m.active_id(), Some(11));
    assert_eq!(
        m.evaluate_command(11, 1, CommandSource::Player, None, false, 20),
        CommandDecision::Allow
    );
}

#[test]
fn hostile_radius_applies_join_radius_to_newcomers_and_tracks_existing() {
    use crate::plugin::bridge::should_include_hostile;

    // Out of combat: 50m combat detection radius.
    assert!(should_include_hostile(false, false, 45.0));
    assert!(should_include_hostile(false, false, 50.0));
    assert!(!should_include_hostile(false, false, 50.5));

    // In combat: newcomers must be within 30m JOIN_RADIUS_M.
    assert!(should_include_hostile(true, false, 29.5));
    assert!(should_include_hostile(true, false, 30.0));
    assert!(!should_include_hostile(true, false, 40.0));

    // In combat: already-tracked enemies remain tracked beyond 30m.
    assert!(should_include_hostile(true, true, 40.0));
    assert!(should_include_hostile(true, true, 80.0));
}

#[test]
fn turn_command_gate_does_not_spend_budget_when_later_gate_vetoes() {
    use std::sync::{Arc, Mutex};

    use paragon_plugin::prelude::{CommandGate, ParagonWorld, paragon_core};

    struct VetoAll;
    impl CommandGate for VetoAll {
        fn on_command(
            &self,
            _world: &ParagonWorld,
            _tables: &dyn paragon_core::world::game::Data,
            _object: u32,
            _command: &paragon_core::game::commands::CommandData,
            _source: CommandSource,
        ) -> CommandDecision {
            CommandDecision::Block
        }
    }

    let mut world = ParagonWorld::default();
    let hero_id = world.hero();

    let machine = Arc::new(Mutex::new(TurnMachine::new(1)));
    {
        let mut m = machine.lock().unwrap();
        let mut hero = make_snap(hero_id, "Hero", true, true, true);
        hero.dexterity = 100.0;
        let mut foe = make_snap(20, "Genlock", false, false, true);
        foe.dexterity = 8.0;
        m.tick(0.016, &[hero], &[foe]);
        m.take_directives();
    }

    world.mod_hooks_mut().add_command_gate_keyed(
        "turn_based",
        0,
        Arc::new(crate::plugin::state::TurnCommandGate::new(machine.clone())),
    );
    world
        .mod_hooks_mut()
        .add_command_gate_keyed("veto_mod", 10, Arc::new(VetoAll));

    let cmd = paragon_core::game::commands::CommandData {
        kind: 1, // ATTACK
        player_issued: true,
        objects: vec![20],
        ..Default::default()
    };
    assert!(!world.add_command(hero_id, cmd));

    let mut m = machine.lock().unwrap();
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert_eq!(m.budget_view().unwrap().remaining_ms, m.budget_view().unwrap().total_ms);
    assert!(m.take_directives().is_empty());
    drop(m);

    // Once the vetoing gate is removed, the same command commits normally.
    world.mod_hooks_mut().remove_command_gate("veto_mod");
    let cmd2 = paragon_core::game::commands::CommandData {
        kind: 1,
        player_issued: true,
        objects: vec![20],
        ..Default::default()
    };
    assert!(world.add_command(hero_id, cmd2));
    let m = machine.lock().unwrap();
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    assert_eq!(
        m.budget_view().unwrap().remaining_ms,
        m.budget_view().unwrap().total_ms - 1800
    );
}

#[test]
fn ai_admitted_attack_completes_when_budget_exhausted_while_followups_blocked() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 8.0;
    let mut foe = make_snap(20, "Hurlock", false, false, true);
    foe.dexterity = 100.0;
    foe.rank = 2; // 4000 ms budget

    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(20));
    assert_eq!(m.phase(), TurnPhase::AiTurn);

    // AI spends 1800ms on first attack (2200ms left), finishes it, then starts a 2200ms ranged
    // attack that drops remaining_ms to 0 (or overflows into pending debt).
    assert_eq!(
        m.evaluate_command(20, 1, CommandSource::Script, None, false, 10),
        CommandDecision::Allow
    );
    m.on_command_ended(20, 1);
    assert_eq!(
        m.evaluate_command(20, 1, CommandSource::Script, None, true, 10),
        CommandDecision::Allow
    );
    assert_eq!(m.budget_view().unwrap().remaining_ms, 0);
    m.take_directives();

    // While the admitted attack is still winding up/executing, AI tick must NOT hard-clear it!
    foe.current_command = 1;
    m.tick(0.1, &[hero], &[foe]);
    assert_eq!(m.active_id(), Some(20));
    assert_eq!(m.phase(), TurnPhase::AiTurn);
    let dirs = m.take_directives();
    assert!(!dirs.iter().any(|d| matches!(d, MachineDirective::ClearCommands { .. })));

    // Follow-up attack attempts while budget is exhausted are blocked.
    assert_eq!(
        m.evaluate_command(20, 1, CommandSource::Script, None, false, 10),
        CommandDecision::Block
    );

    // Once the admitted attack lands and ends, the AI turn finishes cleanly.
    m.on_command_ended(20, 1);
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
}

#[test]
fn removing_last_fighter_in_order_emits_shared_effect_advance_for_new_round() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 200.0;
    let mut foe1 = make_snap(20, "Genlock A", false, false, true);
    foe1.dexterity = 100.0;
    let mut foe2 = make_snap(21, "Genlock B", false, false, true);
    foe2.dexterity = 8.0;

    m.tick(0.016, &[hero.clone()], &[foe1.clone(), foe2.clone()]);
    assert_eq!(m.active_id(), Some(10));
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(20));
    m.tick(1.5, &[hero.clone()], &[foe1.clone(), foe2.clone()]);
    assert_eq!(m.active_id(), Some(21));
    assert_eq!(m.order.round, 1);
    m.take_directives();

    // Active fighter at the end of the turn order dies -> wraps to round 2 and advances shared effects.
    foe2.dead = true;
    m.tick(0.016, &[hero], &[foe1, foe2]);
    assert!(m.in_combat());
    assert_eq!(m.order.round, 2);
    assert_eq!(m.active_id(), Some(10));
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::AdvanceSharedEffectsMs { ms: 4000 }));
}

#[test]
fn party_control_and_camera_follow_options_register_roundtrip_and_sync() {
    use paragon_plugin::prelude::*;

    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>();
    app.init_resource::<Time<Real>>();
    ParagonWorld::install(app.world_mut());
    app.register_paragon_mod(&crate::TurnBasedMod).unwrap();
    app.update();

    {
        let mut reg = app.world_mut().resource_mut::<ModOptionsRegistry>();
        assert_eq!(
            reg.get_choice(
                crate::plugin::options::MOD_ID,
                crate::plugin::options::KEY_PARTY_CONTROL
            ),
            Some(0)
        );
        assert_eq!(
            reg.get_bool(
                crate::plugin::options::MOD_ID,
                crate::plugin::options::KEY_CAMERA_FOLLOW
            ),
            Some(true)
        );
        reg.apply_ini(
            crate::plugin::options::MOD_ID,
            "party_control = Tactics\ncamera_follow = false\n",
        );
        assert_eq!(
            reg.get_choice(
                crate::plugin::options::MOD_ID,
                crate::plugin::options::KEY_PARTY_CONTROL
            ),
            Some(1)
        );
        assert_eq!(
            reg.get_bool(
                crate::plugin::options::MOD_ID,
                crate::plugin::options::KEY_CAMERA_FOLLOW
            ),
            Some(false)
        );
    }

    app.update();
    let state = app.world().resource::<crate::plugin::state::TurnBasedState>();
    let m = state.machine.lock().unwrap();
    assert_eq!(m.settings.party_control, PartyControl::Tactics);
    assert!(!m.settings.camera_follow);
}

#[test]
fn disabled_post_tick_cleans_up_once_and_skips_creature_scan() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use paragon_plugin::combat::{ClassMeta, ModTableProvider, ModTables, PropertyMeta};
    use paragon_plugin::prelude::*;

    struct CountingData(Arc<AtomicUsize>);
    impl paragon_core::world::game::Data for CountingData {
        fn m2da_float(&self, _table: i32, _column: &str, _row: i32, _default: &str) -> Option<f32> {
            self.0.fetch_add(1, Ordering::Relaxed);
            None
        }
    }
    impl ModTableProvider for CountingData {
        fn as_data(&self) -> &dyn paragon_core::world::game::Data {
            self
        }
        fn talk_string(&self, _strref: u32) -> Option<String> {
            None
        }
        fn property_table(&self) -> Vec<PropertyMeta> {
            Vec::new()
        }
        fn class_table(&self) -> Vec<ClassMeta> {
            Vec::new()
        }
    }

    let table_reads = Arc::new(AtomicUsize::new(0));
    let mut app = App::new();
    app.init_resource::<ButtonInput<KeyCode>>();
    app.init_resource::<Time<Real>>();
    ParagonWorld::install(app.world_mut());
    app.register_paragon_mod(&crate::TurnBasedMod).unwrap();
    app.insert_resource(ModTables::new(Arc::new(CountingData(table_reads.clone()))));

    // First update runs Startup (registering options) with turn-based enabled -> scans hero snapshot.
    app.update();
    assert!(table_reads.load(Ordering::Relaxed) > 0);

    // Disable turn-based combat and step once to sync settings.
    assert!(app.world_mut().resource_mut::<ModOptionsRegistry>().set_bool(
        crate::plugin::options::MOD_ID,
        crate::plugin::options::KEY_ENABLED,
        false,
    ));
    table_reads.store(0, Ordering::Relaxed);
    app.update();

    // With turn-based disabled, zero snapshot table lookups occur!
    assert_eq!(table_reads.load(Ordering::Relaxed), 0);
}
