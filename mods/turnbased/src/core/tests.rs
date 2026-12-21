use paragon_mod_sdk::{AbilityInfo, CommandDecision, CommandSource, Vec3, ability, command};

use crate::core::machine::TurnMachine;
use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{
    SplitMix64, ability_cost_ms, base_turn_budget_ms, effective_pace_mps, movement_rate_multiplier, roll_initiative,
    rollover_cap_ms, tactics_bonus_ms, walk_cost_ms,
};
use crate::core::turn_order::TurnOrder;
use crate::core::types::{
    CreatureSnapshot, MachineDirective, MovementEffectValues, OrderSlot, PartyControl, TurnPhase,
};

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
        ability_type: ability::SPELL,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 1,
        conjure_loops: 4, // 5000 ms > 4000 ms budget!
        flags: 0,
    };
    assert_eq!(ability_cost_ms(&ritual), 5000);
    let verdict = m.evaluate_command(
        10,
        command::USE_ABILITY,
        CommandSource::Player,
        Some(&ritual),
        false,
        20,
    );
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
    let encoded = pt.encode();
    let decoded = PartyTactics::decode(&encoded);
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
fn player_walk_settles_into_unpaused_idle_and_supports_wasd_and_manual_pause() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    let mut foe = make_snap(20, "Wisp", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    // Player turn starts unpaused so character idles naturally and WASD works immediately.
    let start_dirs = m.take_directives();
    assert!(start_dirs.contains(&MachineDirective::SetPaused { paused: false }));
    assert!(!start_dirs.contains(&MachineDirective::SetPaused { paused: true }));

    // Spacebar toggles manual pause during AwaitingPlayer.
    m.toggle_player_pause();
    assert!(
        m.take_directives()
            .contains(&MachineDirective::SetPaused { paused: true })
    );

    // WASD drive unpauses automatically and transitions to ExecutingPlayer.
    assert_eq!(
        m.evaluate_command(10, command::DRIVE, CommandSource::Player, None, false, 0),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::SetPaused { paused: false }));

    // Drive completes: enters Settling, then returns to AwaitingPlayer unpaused (character keeps idling).
    m.on_command_ended(10, command::DRIVE);
    assert_eq!(m.phase(), TurnPhase::Settling);
    m.tick(0.20, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::Settling);
    m.tick(0.30, &[hero], &[foe]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert!(
        !m.take_directives()
            .contains(&MachineDirective::SetPaused { paused: true })
    );
}

#[test]
fn click_move_stops_at_budget_limit_and_non_active_enemies_are_cleared() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    hero.tactics_rank = 0;
    hero.combat_speed = 5.0; // 1.0 m free + 4.0 s * 5 m/s = 21.0 m total
    let mut foe = make_snap(20, "Wolf", false, false, true);
    foe.dexterity = 8.0;

    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    m.take_directives();

    // Click-to-move uses command::MOVE_TO_LOCATION.
    assert_eq!(
        m.evaluate_command(10, command::MOVE_TO_LOCATION, CommandSource::Player, None, false, 0),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);

    // Stray script auto-attack during player's ExecutingPlayer phase is blocked.
    assert_eq!(
        m.evaluate_command(10, command::ATTACK, CommandSource::Script, None, false, 20),
        CommandDecision::Block
    );

    // Walk 22 m (past the 21 m budget) while a non-active wolf still has a lingering Attack command.
    hero.position = Vec3::new(22.0, 0.0, 0.0);
    hero.moving = true;
    hero.current_command = command::MOVE_TO_LOCATION;
    foe.current_command = command::ATTACK;
    m.tick(0.016, &[hero.clone()], &[foe.clone()]);
    let dirs = m.take_directives();
    assert!(
        dirs.contains(&MachineDirective::ClearCommands {
            creature: 10,
            hard: true,
        }),
        "hero must be stopped at the movement budget limit"
    );
    assert!(
        dirs.contains(&MachineDirective::ClearCommands {
            creature: 20,
            hard: true,
        }),
        "non-active wolf with lingering attack command must be cleared"
    );
    assert_eq!(m.phase(), TurnPhase::Settling);
    // Repeated move commands while out of budget are blocked and emit "Out of movement" only once.
    for _ in 0..5 {
        assert_eq!(
            m.evaluate_command(10, command::MOVE_TO_LOCATION, CommandSource::Player, None, false, 0),
            CommandDecision::Block
        );
        assert_eq!(
            m.evaluate_command(10, command::DRIVE, CommandSource::Player, None, false, 0),
            CommandDecision::Block
        );
    }
    let floaties: Vec<_> = m
        .take_directives()
        .into_iter()
        .filter(|d| matches!(d, MachineDirective::DisplayFloaty { text, .. } if text == "Out of movement"))
        .collect();
    assert_eq!(
        floaties.len(),
        1,
        "repeated blocked moves must debounce the Out of movement floaty"
    );
}

#[test]
fn unengaged_nearby_hostiles_stay_out_of_turn_order_until_they_enter_combat() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Lyna", true, true, true);
    hero.dexterity = 100.0;
    let mut engaged_wolf = make_snap(245, "Wolf", false, false, true);
    engaged_wolf.dexterity = 8.0;
    let mut unengaged_wolf = make_snap(246, "Wolf", false, false, false);
    unengaged_wolf.dexterity = 12.0;

    m.tick(0.016, &[hero.clone()], &[engaged_wolf.clone(), unengaged_wolf.clone()]);
    assert!(m.in_combat());
    assert!(m.order.contains(245), "engaged wolf must join combat");
    assert!(
        !m.order.contains(246),
        "unengaged wolf without combat state must not be pulled into turn order"
    );
    // Unengaged wolf's ambient animations are not blocked by CommandGate.
    assert_eq!(
        m.evaluate_command(246, command::PLAY_ANIMATION, CommandSource::Script, None, false, 0),
        CommandDecision::Allow
    );
    // Once the second wolf enters combat, it joins mid-fight and is cleared/gated until its turn.
    unengaged_wolf.in_combat = true;
    m.take_directives();
    m.tick(0.016, &[hero], &[engaged_wolf, unengaged_wolf]);
    assert!(m.order.contains(246), "wolf must join once engaged in combat");
    assert_eq!(
        m.evaluate_command(246, command::ATTACK, CommandSource::Script, None, false, 10),
        CommandDecision::Block
    );
}

#[test]
fn ordering_non_active_party_member_blocks_with_debounced_not_their_turn_floaty() {
    let mut m = TurnMachine::new(1);
    let mut lyna = make_snap(10, "Lyna", true, true, true);
    lyna.dexterity = 100.0;
    let mut tamlen = make_snap(11, "Tamlen", true, false, true);
    tamlen.dexterity = 10.0;
    let mut wolf = make_snap(245, "Wolf", false, false, true);
    wolf.dexterity = 8.0;

    m.tick(0.016, &[lyna.clone(), tamlen.clone()], &[wolf.clone()]);
    assert_eq!(m.active_id(), Some(10));
    m.take_directives();

    // Script/engine commands on Tamlen are blocked silently without a player refusal floaty.
    assert_eq!(
        m.evaluate_command(11, command::MOVE_TO_LOCATION, CommandSource::Script, None, false, 0),
        CommandDecision::Block
    );
    assert!(
        m.take_directives()
            .iter()
            .all(|d| !matches!(d, MachineDirective::DisplayFloaty { .. })),
        "non-player commands must not spam refusal floaties"
    );

    // Repeated player WASD / move / attack attempts on Tamlen during Lyna's turn are blocked
    // and emit a single debounced "Not Tamlen's turn" floaty over Tamlen.
    for _ in 0..4 {
        assert_eq!(
            m.evaluate_command(11, command::DRIVE, CommandSource::Player, None, false, 0),
            CommandDecision::Block
        );
        assert_eq!(
            m.evaluate_command(11, command::MOVE_TO_LOCATION, CommandSource::Player, None, false, 0),
            CommandDecision::Block
        );
    }
    let floaties: Vec<_> = m
        .take_directives()
        .into_iter()
        .filter(|d| matches!(d, MachineDirective::DisplayFloaty { .. }))
        .collect();
    assert_eq!(
        floaties,
        vec![MachineDirective::DisplayFloaty {
            target: 11,
            text: "Not Tamlen's turn".to_owned(),
            color: 0xC0C0C0,
        }]
    );

    // After the 1 s refusal cooldown elapses, another player order emits the floaty again.
    m.tick(1.1, &[lyna, tamlen], &[wolf]);
    m.take_directives();
    assert_eq!(
        m.evaluate_command(11, command::ATTACK, CommandSource::Player, None, false, 245),
        CommandDecision::Block
    );
    let after_cooldown: Vec<_> = m
        .take_directives()
        .into_iter()
        .filter(
            |d| matches!(d, MachineDirective::DisplayFloaty { target: 11, text, .. } if text == "Not Tamlen's turn"),
        )
        .collect();
    assert_eq!(after_cooldown.len(), 1);
}
