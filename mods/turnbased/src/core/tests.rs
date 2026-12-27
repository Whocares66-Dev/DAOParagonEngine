use paragon_mod_sdk::engine::GameMode;
use paragon_mod_sdk::{AbilityInfo, CommandDecision, CommandSource, Vec3, ability, command, effect};

use crate::core::machine::TurnMachine;
use crate::core::party_tactics::PartyTactics;
use crate::core::rules::{
    CMD_RESULT_CLEARED, CMD_RESULT_INVALID_PATH, CMD_RESULT_SUCCESS, SplitMix64, WeaponStyle, ability_cost_ms,
    base_turn_budget_ms, effective_pace_mps, movement_rate_multiplier, roll_initiative, rollover_cap_ms, swing_seconds,
    tactics_bonus_ms, walk_cost_ms,
};
use crate::core::turn_order::TurnOrder;
use crate::core::turn_time::TurnTime;
use crate::core::types::{
    CreatureSnapshot, MachineDirective, MovementEffectValues, OrderSlot, PartyControl, RunningCooldownInfo, TurnPhase,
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
        hostile: !in_party,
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
        attack_cost_ms: 0,
        has_staff: false,
        own_mode_ability: None,
    }
}

fn tick_combat(m: &mut TurnMachine, dt: f32, party: &[CreatureSnapshot], hostiles: &[CreatureSnapshot]) {
    m.tick(dt, &GameMode::Combat, false, party, hostiles);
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

    // Exact swing seconds formulas.
    assert!((swing_seconds(WeaponStyle::Single, 0.0, 1.0) - 2.0).abs() < 0.001);
    assert!((swing_seconds(WeaponStyle::Dual, 0.0, 1.0) - 1.5).abs() < 0.001);
    assert!((swing_seconds(WeaponStyle::TwoHanded, 0.0, 1.0) - 2.5).abs() < 0.001);
    // Haste (-0.25 -> 0.75 modifier) speeds up attacks; below 0.5 falls back to 1.0 (vanilla bug).
    assert!((swing_seconds(WeaponStyle::Single, 0.0, 0.75) - 1.5).abs() < 0.001);
    assert!((swing_seconds(WeaponStyle::Single, 0.0, 0.45) - 2.0).abs() < 0.001);
}

#[test]
fn turn_time_fixed_point_ratio_keeps_4s_clock_regardless_of_tactics_and_rollover() {
    // 4000 ms turn + 1000 ms Tactics bonus + 2000 ms rollover = 7000 ms capacity, STILL 4000 ms clock!
    let mut tt = TurnTime::new(4000, 1000, 2000);
    assert_eq!(tt.capacity(), 7000);
    assert_eq!(tt.clock_elapsed(), 0);

    // Spending half the bar (3500 ms) moves the creature's own clock by exactly 2000 ms (half of 4s).
    let p1 = tt.spend(3500);
    assert_eq!(p1.capacity_ms, 3500);
    assert_eq!(p1.clock_ms, 2000);
    assert_eq!(tt.clock_elapsed(), 2000);

    // Finishing the turn leaves 2000 ms rollover (capped at 2000) and advances the final 2000 ms of clock.
    let end = tt.finish(2000);
    assert_eq!(end.rollover_ms, 2000);
    assert_eq!(end.clock_ms, 2000);
    assert_eq!(tt.clock_elapsed(), 4000);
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
    assert_eq!(walk_cost_ms(5.66, 1.0, 4.66), 1000);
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
    hero.dexterity = 100.0;
    hero.tactics_rank = 2; // 4500 ms base, 1500 ms rollover cap
    let mut foe = make_snap(20, "Genlock", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert!(m.in_combat());
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);

    // ALL combatants are placed on OwnClock = true at fight start!
    let start_dirs = m.take_directives();
    assert!(start_dirs.contains(&MachineDirective::SetOwnClock {
        creature: 10,
        own: true
    }));
    assert!(start_dirs.contains(&MachineDirective::SetOwnClock {
        creature: 20,
        own: true
    }));

    // Off-turn foe is blocked.
    assert_eq!(
        m.evaluate_command(20, 1, CommandSource::Script, None, false, 10),
        CommandDecision::Block
    );

    // Active hero's melee attack is allowed and spends 2000 ms default melee cost.
    assert_eq!(
        m.evaluate_command(10, 1, CommandSource::Player, None, false, 20),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    assert_eq!(m.budget_view().unwrap().remaining_ms, 4500 - 2000);

    // Voluntary End Turn grants rollover capped at 1500 ms and keeps OwnClock = true.
    m.take_directives();
    m.request_end_turn();
    assert_eq!(m.order.fighter(10).unwrap().carry_ms, 1500);
    assert_eq!(m.active_id(), Some(20));
    assert_eq!(m.phase(), TurnPhase::AiTurn);
    let end_dirs = m.take_directives();
    assert!(
        !end_dirs.contains(&MachineDirective::SetOwnClock {
            creature: 10,
            own: false
        }),
        "combatants must remain on OwnClock throughout the fight"
    );

    // Combat ends cleanly when foe dies.
    foe.dead = true;
    tick_combat(&mut m, 0.016, &[hero], &[foe]);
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
    mage.has_staff = true;
    let mut foe = make_snap(20, "Darkspawn", false, false, true);
    foe.dexterity = 8.0;
    tick_combat(&mut m, 0.016, &[mage], &[foe]);

    let ritual = AbilityInfo {
        id: 10001,
        name: "Tempest".to_owned(),
        ability_type: ability::SPELL,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 245,
        conjure_loops: 2, // 0.77 + 2*2.70 + 0.80 = 6.97 s = 6970 ms > 4000 ms budget
        flags: 0,
    };
    assert_eq!(ability_cost_ms(&ritual, true), 6970);
    let verdict = m.evaluate_command(
        10,
        command::USE_ABILITY,
        CommandSource::Player,
        Some(&ritual),
        false,
        20,
    );
    assert_eq!(verdict, CommandDecision::HoldConjure);
    assert_eq!(m.budget_view().unwrap().pending_owed_ms, 2970);
}

#[test]
fn flame_blast_execute_effect_steps_own_clock_and_finishes_cleanly() {
    // Reproduces the exact bug from the screenshot:
    // Mage casts Flame Blast (10001), which applies EFFECT_TYPE_CONECASTING -> queues
    // ExecuteEffect (32) and hard-clears UseAbility (status = CLEARED = -2).
    // Two enemies exist (one killed by Flame Blast, one bear still alive).
    let mut m = TurnMachine::new(1);
    let mut mage = make_snap(10, "Mage", true, true, true);
    mage.dexterity = 100.0;
    mage.tactics_rank = 0; // 4000 ms bar
    let mut victim = make_snap(20, "Wolf", false, false, true);
    victim.dexterity = 8.0;
    let mut bear = make_snap(21, "Bear", false, false, true);
    bear.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[mage.clone()], &[victim.clone(), bear.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    m.take_directives();

    let flame_blast = AbilityInfo {
        id: 10001,
        name: "Flame Blast".to_owned(),
        ability_type: ability::SPELL,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 0,
        conjure_loops: 0,
        flags: 0,
    };
    assert_eq!(
        m.evaluate_command(
            10,
            command::USE_ABILITY,
            CommandSource::Player,
            Some(&flame_blast),
            false,
            20
        ),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);

    // Engine runs Flame Blast impact -> queues ExecuteEffect (CONECASTING), hard-clears UseAbility,
    // starts 10s cooldown, and kills Wolf (20) while Bear (21) survives.
    m.on_cooldown_started(10, 10001, String::new(), 10.0);
    m.on_command_ended(10, command::USE_ABILITY, CMD_RESULT_CLEARED);
    assert_eq!(
        m.phase(),
        TurnPhase::ExecutingPlayer,
        "CLEARED UseAbility must NOT exit ExecutingPlayer while ExecuteEffect is queued"
    );

    victim.dead = true;
    mage.current_command = command::EXECUTE_EFFECT;
    m.take_directives();

    // Advance 6 * 250ms = 1500ms of world time while mage is in ExecuteEffect.
    // Every 250ms, TurnMachine MUST emit AdvanceCreatureEffectsMs(10, 250) so EFFECT_TYPE_CONECASTING
    // and the fire cone VFX age and expire instead of freezing forever!
    let mut stepped_ms = 0u32;
    for _ in 0..6 {
        tick_combat(&mut m, 0.25, &[mage.clone()], &[victim.clone(), bear.clone()]);
        assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
        for d in m.take_directives() {
            if let MachineDirective::AdvanceCreatureEffectsMs { creature: 10, ms } = d {
                stepped_ms += ms;
            }
        }
    }
    assert_eq!(
        stepped_ms, 1500,
        "ExecuteEffect must age caster's cone effect in 250ms steps"
    );

    // Flame Blast's 10s cooldown must NOT have been double-aged by the cone effect steps —
    // only by the initial action spend (which happened before on_cooldown_started)!
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(10_000));

    // EFFECT_TYPE_CONECASTING expires -> ExecuteEffect finishes cleanly!
    mage.current_command = 0;
    m.on_command_ended(10, command::EXECUTE_EFFECT, CMD_RESULT_SUCCESS);
    // Needs 2 consecutive idle frames to move ExecutingPlayer -> Settling.
    tick_combat(&mut m, 0.016, &[mage.clone()], &[victim.clone(), bear.clone()]);
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    tick_combat(&mut m, 0.016, &[mage.clone()], &[victim.clone(), bear.clone()]);
    assert_eq!(m.phase(), TurnPhase::Settling);

    // After 0.40s settle, mage still has 2500ms left on bar -> cleanly returns to AwaitingPlayer!
    tick_combat(&mut m, 0.45, &[mage], &[victim, bear]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
}

#[test]
fn cooldowns_stay_frozen_while_idling_and_tick_strictly_on_owners_4s_turn_clock() {
    let mut m = TurnMachine::new(1);
    let mut mage = make_snap(10, "Mage", true, true, true);
    mage.dexterity = 100.0;
    mage.tactics_rank = 4; // 5000 ms bar (+1000 ms Tactics bonus), still EXACTLY 4000 ms clock!
    mage.running_cooldowns.push(RunningCooldownInfo {
        ability: 10001,
        item_tag: String::new(),
        remaining: 10.0,
        total: 10.0,
    });
    let mut foe = make_snap(20, "Genlock", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[mage.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(10_000));
    m.take_directives();

    // Idle on the player's turn for 60 full real seconds thinking -> cooldown MUST NOT budge!
    for _ in 0..60 {
        tick_combat(&mut m, 1.0, &[mage.clone()], &[foe.clone()]);
    }
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(10_000));
    let idle_dirs = m.take_directives();
    assert!(
        !idle_dirs.iter().any(|d| matches!(
            d,
            MachineDirective::SetCooldown { .. } | MachineDirective::AdvanceCreatureEffectsMs { .. }
        )),
        "idling on player turn must never tick cooldowns or effects"
    );

    // Spend half the 5000 ms bar (2500 ms) -> clock advances by 2000 ms (half of 4000 ms)!
    let mid_spell = AbilityInfo {
        id: 20001,
        name: "Arcane Bolt".to_owned(),
        ability_type: ability::SPELL,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 0,
        conjure_loops: 0,
        flags: 0,
    };
    // Spend 1500 ms -> clock advances 1500 * 4000 / 5000 = 1200 ms -> cooldown becomes 8800 ms.
    assert_eq!(
        m.evaluate_command(
            10,
            command::USE_ABILITY,
            CommandSource::Player,
            Some(&mid_spell),
            false,
            20
        ),
        CommandDecision::Allow
    );
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(8800));
    let mid_dirs = m.take_directives();
    assert!(mid_dirs.iter().any(|d| matches!(
        d,
        MachineDirective::SetCooldown {
            creature: 10,
            ability: 10001,
            remaining_secs,
            ..
        } if (*remaining_secs - 8.8).abs() < 0.01
    )));

    // End turn -> remaining 2800 ms of the 4000 ms clock advances -> cooldown is now EXACTLY 6000 ms!
    m.request_end_turn();
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(6000));
    assert_eq!(m.active_id(), Some(20));

    // During foe's entire turn, mage's cooldown stays at 6000 ms!
    tick_combat(&mut m, 2.0, &[mage.clone()], &[foe.clone()]);
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(6000));
    // Foe finishes -> round 2 starts (AdvanceSharedEffectsMs 4000), mage's turn begins with 6000 ms left.
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.order.round, 2);
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(6000));

    // Round 2 end -> 2000 ms left.
    m.request_end_turn();
    assert_eq!(m.tracked_cooldown_ms(10, 10001), Some(2000));
    tick_combat(&mut m, 2.0, &[mage.clone()], &[foe.clone()]); // foe passes -> round 3

    // Round 3: spend half the bar (now 5000 + 2000 rollover = 7000 ms capacity, so 3500 ms = 2000 ms clock)
    // -> 2000 ms cooldown lifts MID-TURN!
    let heavy_spell = AbilityInfo {
        id: 20002,
        name: "Cone".to_owned(),
        ability_type: ability::SPELL,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 245,
        conjure_loops: 1, // 0.67 + 2.27 + 0.80 = 3.74 s = 3740 ms (> 3500 ms -> > 2000 ms clock!)
        flags: 0,
    };
    m.take_directives();
    assert_eq!(
        m.evaluate_command(
            10,
            command::USE_ABILITY,
            CommandSource::Player,
            Some(&heavy_spell),
            false,
            20
        ),
        CommandDecision::Allow
    );
    assert_eq!(
        m.tracked_cooldown_ms(10, 10001),
        None,
        "2.0s remaining cooldown must lift mid-turn when clock crosses 2.0s"
    );
    let lift_dirs = m.take_directives();
    assert!(lift_dirs.iter().any(|d| matches!(
        d,
        MachineDirective::SetCooldown {
            creature: 10,
            ability: 10001,
            remaining_secs,
            ..
        } if *remaining_secs == 0.0
    )));
}

#[test]
fn delay_does_not_clear_own_clock_or_advance_cooldowns_and_requires_unspent_turn() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    hero.running_cooldowns.push(RunningCooldownInfo {
        ability: 500,
        item_tag: String::new(),
        remaining: 8.0,
        total: 8.0,
    });
    let mut foe = make_snap(20, "Wolf", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert!(m.budget_view().unwrap().can_delay);
    m.take_directives();

    m.request_delay_turn();
    assert_eq!(m.active_id(), Some(20));
    // Delay must NOT clear OwnClock and must NOT tick hero's cooldown!
    assert_eq!(m.tracked_cooldown_ms(10, 500), Some(8000));
    let dirs = m.take_directives();
    assert!(!dirs.contains(&MachineDirective::SetOwnClock {
        creature: 10,
        own: false
    }));
    assert!(
        !dirs
            .iter()
            .any(|d| matches!(d, MachineDirective::AdvanceCreatureEffectsMs { creature: 10, .. }))
    );
}

#[test]
fn conditions_skip_full_turn_and_dock_partial_turn_removing_effects() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    hero.tactics_rank = 0; // 4000 ms bar
    hero.disabled = true;
    hero.disabled_remaining_secs = 6.0; // 6000 ms -> loses 1 full turn (4000), owes 2000 ms next turn!
    let mut foe = make_snap(20, "Ogre", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    // Hero lost round 1 turn immediately -> Ogre is now active!
    assert_eq!(m.active_id(), Some(20));
    assert_eq!(m.phase(), TurnPhase::AiTurn);
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::AdvanceCreatureEffectsMs { creature: 10, ms: 4000 }));

    // Ogre passes its turn -> Round 2 begins, Hero's turn starts with 2000 ms docked & effects cleared!
    tick_combat(&mut m, 2.0, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.order.round, 2);
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert_eq!(m.budget_view().unwrap().remaining_ms, 2000);
    let r2_dirs = m.take_directives();
    assert!(r2_dirs.contains(&MachineDirective::RemoveEffectType {
        creature: 10,
        effect_type: effect::STUN,
    }));
}

#[test]
fn multi_turn_grab_freezes_actor_and_victim_skips_victim_and_resumes_next_turn() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 8.0;
    let mut ogre = make_snap(20, "Ogre", false, false, true);
    ogre.dexterity = 100.0; // Ogre goes first
    ogre.tactics_rank = 0; // 4000 ms bar

    tick_combat(&mut m, 0.016, &[hero.clone()], &[ogre.clone()]);
    assert_eq!(m.active_id(), Some(20));
    assert_eq!(m.phase(), TurnPhase::AiTurn);

    // Ogre uses Grab (1500 ms) on Hero (10), entering ExecuteEffect.
    let grab = AbilityInfo {
        id: 90001,
        name: "Grab".to_owned(),
        ability_type: ability::TALENT,
        use_type: 1,
        is_sustained: false,
        is_modal_active: false,
        conjure_anim: 0,
        conjure_loops: 0,
        flags: 0,
    };
    assert_eq!(
        m.evaluate_command(20, command::USE_ABILITY, CommandSource::Script, Some(&grab), false, 10),
        CommandDecision::Allow
    );
    ogre.current_command = command::EXECUTE_EFFECT;
    m.take_directives();

    // Run 4.25s of ExecuteEffect (first 1.5s covered by grab cost, next 2.5s empties bar, +0.25s overflows!).
    for _ in 0..17 {
        if m.active_id() != Some(20) {
            break;
        }
        tick_combat(&mut m, 0.25, &[hero.clone()], &[ogre.clone()]);
    }
    let freeze_dirs = m.take_directives();
    assert!(freeze_dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 20,
        frozen: true,
    }));
    assert!(freeze_dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 10,
        frozen: true,
    }));

    // Hero's turn was skipped while frozen by Ogre's grab, wrapping straight to Round 2 Ogre,
    // which unfreezes both and resumes the grab!
    assert_eq!(m.order.round, 2);
    assert_eq!(m.active_id(), Some(20));
    assert!(freeze_dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 20,
        frozen: false,
    }));
    assert!(freeze_dirs.contains(&MachineDirective::FreezeAnimation {
        creature: 10,
        frozen: false,
    }));
}

#[test]
fn own_mode_command_does_not_block_player_and_sustained_abilities_are_free() {
    let mut m = TurnMachine::new(1);
    let mut bard = make_snap(10, "Leliana", true, true, true);
    bard.dexterity = 100.0;
    bard.tactics_rank = 0;
    let mut foe = make_snap(20, "Bandit", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[bard.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);

    let song = AbilityInfo {
        id: 4001,
        name: "Captivating Song".to_owned(),
        ability_type: ability::TALENT,
        use_type: 2,
        is_sustained: true,
        is_modal_active: false,
        conjure_anim: 0,
        conjure_loops: 0,
        flags: 0,
    };
    assert_eq!(ability_cost_ms(&song, false), 0);
    assert_eq!(
        m.evaluate_command(10, command::USE_ABILITY, CommandSource::Player, Some(&song), false, 0),
        CommandDecision::Allow
    );
    assert_eq!(
        m.budget_view().unwrap().remaining_ms,
        4000,
        "sustained activation is free"
    );

    // Engine puts bard into EXECUTE_EFFECT for her own sustained song -> stays in AwaitingPlayer cleanly.
    bard.current_command = command::EXECUTE_EFFECT;
    bard.own_mode_ability = Some(4001);
    tick_combat(&mut m, 0.5, &[bard.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
}

#[test]
fn failed_command_refunds_bar_and_ai_wait_passes_with_rollover() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    hero.tactics_rank = 0; // 4000 ms
    let mut foe = make_snap(20, "Archer", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(
        m.evaluate_command(10, command::ATTACK, CommandSource::Player, None, false, 20),
        CommandDecision::Allow
    );
    assert_eq!(m.budget_view().unwrap().remaining_ms, 2000);

    // Attack fails with INVALID_PATH -> full 2000 ms refunded!
    m.on_command_ended(10, command::ATTACK, CMD_RESULT_INVALID_PATH);
    assert_eq!(m.budget_view().unwrap().remaining_ms, 4000);

    // End hero's turn -> foe's AI turn starts.
    m.request_end_turn();
    assert_eq!(m.active_id(), Some(20));

    // Foe's script queues WAIT -> blocked at gate and passes turn cleanly WITH rollover!
    assert_eq!(
        m.evaluate_command(20, command::WAIT, CommandSource::Script, None, false, 0),
        CommandDecision::Block
    );
    tick_combat(&mut m, 0.016, &[hero], &[foe]);
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.order.round, 2);
    assert!(m.order.fighter(20).unwrap().carry_ms > 0);
}

#[test]
fn dialogue_suspends_and_resumes_fight_preserving_order_and_cooldowns() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 100.0;
    hero.running_cooldowns.push(RunningCooldownInfo {
        ability: 777,
        item_tag: String::new(),
        remaining: 12.0,
        total: 12.0,
    });
    let mut foe = make_snap(20, "Boss", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    m.take_directives();

    // Mid-combat conversation begins -> suspends fight, disables gate, unholds effects.
    m.tick(0.016, &GameMode::Conversation, false, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::Suspended);
    assert!(!m.gate_active());
    assert!(
        m.take_directives()
            .contains(&MachineDirective::HoldEffects { held: false })
    );

    // Returning to Combat resumes cleanly with cooldown & active fighter intact.
    tick_combat(&mut m, 0.016, &[hero], &[foe]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    assert!(m.gate_active());
    assert_eq!(m.active_id(), Some(10));
    assert_eq!(m.tracked_cooldown_ms(10, 777), Some(12_000));
}

#[test]
fn fallen_party_member_stays_in_order_and_revives() {
    let mut m = TurnMachine::new(1);
    let mut hero = make_snap(10, "Hero", true, true, true);
    hero.dexterity = 200.0;
    let mut alistair = make_snap(11, "Alistair", true, false, true);
    alistair.dexterity = 100.0;
    let mut foe = make_snap(20, "Ogre", false, false, true);
    foe.dexterity = 8.0;

    tick_combat(&mut m, 0.016, &[hero.clone(), alistair.clone()], &[foe.clone()]);
    assert_eq!(m.active_id(), Some(10));

    // Alistair falls -> stays in TurnOrder marked down, skipped on his turn.
    alistair.dead = true;
    tick_combat(&mut m, 0.016, &[hero.clone(), alistair.clone()], &[foe.clone()]);
    assert!(m.order.fighter(11).is_some_and(|f| f.down));

    m.request_end_turn();
    assert_eq!(m.active_id(), Some(20), "downed Alistair is skipped to Ogre");

    // Hero revives Alistair -> no longer down!
    alistair.dead = false;
    tick_combat(&mut m, 0.016, &[hero, alistair], &[foe]);
    assert!(m.order.fighter(11).is_some_and(|f| !f.down));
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

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    let start_dirs = m.take_directives();
    assert!(start_dirs.contains(&MachineDirective::SetPaused { paused: false }));
    assert!(!start_dirs.contains(&MachineDirective::SetPaused { paused: true }));

    m.toggle_player_pause();
    assert!(
        m.take_directives()
            .contains(&MachineDirective::SetPaused { paused: true })
    );

    assert_eq!(
        m.evaluate_command(10, command::DRIVE, CommandSource::Player, None, false, 0),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::SetPaused { paused: false }));

    // Drive completes -> 2 consecutive idle frames enter Settling, then 0.40s returns to AwaitingPlayer.
    m.on_command_ended(10, command::DRIVE, CMD_RESULT_SUCCESS);
    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::Settling);
    tick_combat(&mut m, 0.20, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::Settling);
    tick_combat(&mut m, 0.25, &[hero], &[foe]);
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

    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    assert_eq!(m.phase(), TurnPhase::AwaitingPlayer);
    m.take_directives();

    assert_eq!(
        m.evaluate_command(10, command::MOVE_TO_LOCATION, CommandSource::Player, None, false, 0),
        CommandDecision::Allow
    );
    assert_eq!(m.phase(), TurnPhase::ExecutingPlayer);

    assert_eq!(
        m.evaluate_command(10, command::ATTACK, CommandSource::Script, None, false, 20),
        CommandDecision::Block
    );

    hero.position = Vec3::new(22.0, 0.0, 0.0);
    hero.moving = true;
    hero.current_command = command::MOVE_TO_LOCATION;
    foe.current_command = command::ATTACK;
    tick_combat(&mut m, 0.016, &[hero.clone()], &[foe.clone()]);
    let dirs = m.take_directives();
    assert!(dirs.contains(&MachineDirective::ClearCommands {
        creature: 10,
        hard: true,
    }));
    assert!(dirs.contains(&MachineDirective::ClearCommands {
        creature: 20,
        hard: true,
    }));
    assert_eq!(m.phase(), TurnPhase::Settling);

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
    assert_eq!(floaties.len(), 1);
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

    tick_combat(
        &mut m,
        0.016,
        &[hero.clone()],
        &[engaged_wolf.clone(), unengaged_wolf.clone()],
    );
    assert!(m.in_combat());
    assert!(m.order.contains(245));
    assert!(!m.order.contains(246));

    assert_eq!(
        m.evaluate_command(246, command::PLAY_ANIMATION, CommandSource::Script, None, false, 0),
        CommandDecision::Allow
    );

    unengaged_wolf.in_combat = true;
    m.take_directives();
    tick_combat(&mut m, 0.016, &[hero], &[engaged_wolf, unengaged_wolf]);
    assert!(m.order.contains(246));
    assert!(m.take_directives().contains(&MachineDirective::SetOwnClock {
        creature: 246,
        own: true,
    }));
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

    tick_combat(&mut m, 0.016, &[lyna.clone(), tamlen.clone()], &[wolf.clone()]);
    assert_eq!(m.active_id(), Some(10));
    m.take_directives();

    assert_eq!(
        m.evaluate_command(11, command::MOVE_TO_LOCATION, CommandSource::Script, None, false, 0),
        CommandDecision::Block
    );
    assert!(
        m.take_directives()
            .iter()
            .all(|d| !matches!(d, MachineDirective::DisplayFloaty { .. }))
    );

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

    tick_combat(&mut m, 1.1, &[lyna, tamlen], &[wolf]);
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

#[test]
fn deactivated_destroyed_or_surrendered_enemies_are_pruned_and_end_combat() {
    // Regression for Mage Origin Harrowing spirit wolves (`bhm600cr_spirit_wolf`), which call
    // `SetObjectActive(false)` on low/zero HP while still reporting a sliver of health, or vanish
    // from the area scan completely.
    let hero = make_snap(1, "Neria", true, true, true);
    let mut wolf1 = make_snap(101, "Wolf", false, false, true);
    wolf1.health_current = 4.0;
    let mut wolf2 = make_snap(102, "Wolf", false, false, true);
    wolf2.health_current = 4.0;

    let mut m = TurnMachine::new(9);
    tick_combat(
        &mut m,
        0.016,
        std::slice::from_ref(&hero),
        &[wolf1.clone(), wolf2.clone()],
    );
    assert!(m.in_combat());
    assert_eq!(m.order.len(), 3);

    // Wolf 1 is deactivated (`SetObjectActive(false)`) with >0 HP still showing -> pruned immediately.
    wolf1.active = false;
    tick_combat(&mut m, 0.016, std::slice::from_ref(&hero), &[wolf1, wolf2]);
    assert!(m.in_combat());
    assert!(!m.order.contains(101));
    assert!(m.order.contains(102));

    // Wolf 2 disappears from the scan entirely (e.g. `DestroyObject`) -> pruned and combat ends!
    tick_combat(&mut m, 0.016, std::slice::from_ref(&hero), &[]);
    assert!(!m.in_combat());
    assert!(m.order.is_empty());

    // Also verify surrender (`hostile = false`) ends combat immediately.
    let mut foe = make_snap(103, "Duelist", false, false, true);
    tick_combat(&mut m, 0.016, std::slice::from_ref(&hero), std::slice::from_ref(&foe));
    assert!(m.in_combat());
    foe.hostile = false;
    tick_combat(&mut m, 0.016, &[hero], &[foe]);
    assert!(!m.in_combat());
}
