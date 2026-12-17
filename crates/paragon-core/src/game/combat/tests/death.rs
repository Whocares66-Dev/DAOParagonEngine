//! Tests of a creature dying and living again: the health handler, the death effects, and who can die for good.

use super::*;

/// `CCObject::RemoveInnateType2Effects` (0x0069B830) matches with `InvalidWordIs` (0x006953E0) asked 0: an innate
/// type-2 effect already invalid is left listed, the valid one removed, and one of another type kept.
#[test]
fn remove_innate_type_2_effects_leaves_an_invalid_one() {
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let innate = |id: i32, kind: i32, invalid: bool| crate::game::effects::EffectData {
        id,
        kind,
        invalid,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    };
    *w.effects_mut(c).unwrap() = vec![
        innate(1, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER, false),
        innate(2, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER, true),
        innate(3, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER + 1, false),
    ]
    .into();
    crate::game::effects::shimmer::remove_markers(&mut crate::scripting::delivery::functions(&mut w).game, c);
    // The ended one is listed invalid until the holder's update, beside the one that was invalid before.
    let valid: Vec<i32> = w
        .effects(c)
        .unwrap()
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(valid, [3]);
}

/// `SEffectsHolder::RemoveDeathEffects` (0x007A0D30) matches with `DurationTypeIs` (0x00695400) asked 6: the
/// death-duration effects go, those of every other duration type stay, in their order.
#[test]
fn remove_death_effects_takes_only_the_death_duration() {
    use crate::game::effects::{DURATION_DEATH, DURATION_INNATE, DURATION_TEMPORARY, EffectData};
    let mut w = World::default();
    let c = w.add(ObjectType::Creature, "c", "c", 0, Vec3::ZERO);
    let lasting = |id: i32, duration_type: i32| EffectData {
        id,
        kind: 1,
        duration_type,
        ..Default::default()
    };
    *w.effects_mut(c).unwrap() = vec![
        lasting(1, DURATION_DEATH),
        lasting(2, DURATION_TEMPORARY),
        lasting(3, DURATION_INNATE),
        lasting(4, DURATION_DEATH),
        lasting(5, 3),
    ]
    .into();
    life::remove_death_effects(&mut crate::scripting::delivery::functions(&mut w).game, c);
    let left: Vec<i32> = w
        .effects(c)
        .unwrap()
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(left, [2, 3, 5]);
}

fn can_die_permanently(w: &mut World, caller: u32, o: u32) -> Vec<Value> {
    call(w, caller, GET_CAN_DIE_PERMANENTLY, &[O(o)])
}

/// A creature outside the pool with NoPermDeath (+0xBD8) 0, or none given, answers 1. GetCanDiePermanently (0x006645A0)
/// pops one object (0x006645B7) and leaves exactly one integer (0x00664620).
#[test]
fn get_can_die_permanently_a_creature_outside_the_pool_without_no_perm_death_can() {
    let mut w = World::default();
    let c = creature(&mut w);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
    w.creature_data_mut(c).profile.no_permanent_death = false;
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// NoPermDeath set answers 0 whether in the pool or not (JNZ at 0x006645EE, the pool not asked); any nonzero value.
#[test]
fn get_can_die_permanently_no_perm_death_answers_zero() {
    let mut w = World::default();
    let c = creature(&mut w);
    for flag in [1, 2, -1] {
        w.creature_data_mut(c).profile.no_permanent_death = flag != 0;
        assert_eq!(can_die_permanently(&mut w, c, c), [I(0)], "flag {flag}");
    }
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::AVAILABLE);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(0)]);
}

/// The hero is in the pool (+0x244, `party::in_pool`) with no follower state given: it answers 0.
#[test]
fn get_can_die_permanently_the_hero_cannot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let hero = w.hero();
    assert_eq!(w.get(hero).unwrap().kind, ObjectType::Creature);
    assert!(!w.creature_data(hero).profile.no_permanent_death);
    assert_eq!(can_die_permanently(&mut w, c, hero), [I(0)]);
}

/// A pool member answers 0 though its NoPermDeath is 0 (`CCParty::IsInPartyPool` 0x006316F0 nonzero): every pool state
/// answers 0; a follower taken out of the pool (state 0) answers 1 again.
#[test]
fn get_can_die_permanently_every_pool_state_cannot_and_out_of_it_can() {
    use crate::game::party::membership::ACTIVE;
    use crate::game::party::membership::AVAILABLE;
    use crate::game::party::membership::LOCKED_ACTIVE;
    use crate::game::party::membership::SUSPENDED;
    use crate::game::party::membership::UNAVAILABLE;
    let mut w = World::default();
    let c = creature(&mut w);
    w.creature_data_mut(c).profile.no_permanent_death = false;
    for state in [ACTIVE, AVAILABLE, UNAVAILABLE, SUSPENDED, LOCKED_ACTIVE] {
        crate::game::party::membership::set_follower_state(&mut w, c, state);
        assert_eq!(can_die_permanently(&mut w, c, c), [I(0)], "state {state}");
    }
    crate::game::party::membership::set_follower_state(&mut w, c, 0);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// Anything GetCreatureById (0x005D58C0) does not find answers 0 (JZ at 0x006645DC): a placeable, an id of nothing,
/// OBJECT_INVALID; a placeable's NoPermDeath 0 alike.
#[test]
fn get_can_die_permanently_anything_not_a_creature_cannot() {
    let mut w = World::default();
    let c = creature(&mut w);
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    for o in [p, 9999, OBJECT_INVALID] {
        assert_eq!(can_die_permanently(&mut w, c, o), [I(0)], "object {o}");
    }
}

/// The handler tests only NoPermDeath (+0xBD8, 0x006645E0) and the pool (0x0066460B), no health: a dead creature
/// outside the pool with NoPermDeath 0 answers 1, as it does alive.
#[test]
fn get_can_die_permanently_does_not_ask_whether_the_creature_is_dead() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.set_dead_for_test(c, true);
    assert!(w.creature_dead(c));
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
    w.set_dead_for_test(c, false);
    assert_eq!(can_die_permanently(&mut w, c, c), [I(1)]);
}

/// The call changes nothing: the follower state, the flag and the pool are as they were.
#[test]
fn get_can_die_permanently_changes_nothing() {
    let mut w = World::default();
    let c = creature(&mut w);
    let a = creature(&mut w);
    crate::game::party::membership::set_follower_state(&mut w, a, crate::game::party::membership::AVAILABLE);
    w.creature_data_mut(c).profile.no_permanent_death = true;
    let states = |w: &World| [c, a].map(|o| w.object_records(o).unwrap());
    let before = (states(&w), crate::game::party::membership::pool(&w));
    for o in [c, a, w.hero()] {
        can_die_permanently(&mut w, c, o);
    }
    assert_eq!((states(&w), crate::game::party::membership::pool(&w)), before);
}

/// The health handler's world: [`set_modifier_world`]'s creature (health 50 of 50) with another creature in its
/// perception list, the queue left empty. The making's own write of the health from 0 to 50 is a revive (0x006BC586),
/// so the look-at enable its hook queued is dropped here: the world starts with no look-at switch and no death notice.
fn health_handler_world() -> (World, u32) {
    let (mut w, c) = set_modifier_world();
    let area = w.place(c).unwrap().area;
    let seen = w.add(ObjectType::Creature, "s", "s", area, Vec3::ZERO);
    w.creature_data_mut(c).perception.insert(seen);
    w.clear_look_at_writes();
    w.forget_told_on::<crate::game::effects::death::DeathNotice>();
    (w, c)
}

/// A write of the creature's health current to `value` by a writer with `flag`, notified with the current from before
/// the write (`CCCreatureStats::SetCurrent` 0x0071B320 into `NotifyPropertyChanged` 0x00719A00, then
/// `OnHealthChanged`).
fn write_health(w: &mut World, c: u32, value: f32, flag: bool) {
    let old = current(w, c, HEALTH);
    w.properties_mut(c)
        .unwrap()
        .store(HEALTH, crate::world::properties::CURRENT, value);
    life::notify_property_changed(&mut crate::scripting::delivery::functions(w).game, c, HEALTH, old, flag);
}

/// The creature dead as a stored health of 0 leaves it, with no handler run.
fn lay_dead(w: &mut World, c: u32) {
    w.properties_mut(c)
        .unwrap()
        .store(HEALTH, crate::world::properties::CURRENT, 0.0);
    assert!(w.creature_dead(c));
}

/// A SimulateDeath effect held by `c`.
fn simulating_death(w: &mut World, c: u32) {
    w.effects_mut(c).unwrap().push(crate::game::effects::EffectData {
        id: 900,
        kind: crate::game::effects::death::TYPE_SIMULATE_DEATH,
        ..Default::default()
    });
}

/// `OnHealthChanged` (0x006BC4B0) takes a branch only across 0: the death needs the old float above 0 (0x006BC4DD) and
/// the new health at or below (0x006BC4EA), the revive the old at or below (0x006BC573) and the new above (0x006BC580).
/// Alive to alive, dead to dead and a NaN old health do nothing (0x006BC662): no death effect, the perception list
/// kept.
#[test]
fn on_health_changed_0x006bc4b0_takes_a_branch_only_across_zero() {
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 20.0, true);
    assert_eq!(death_effects(&w, c), 0, "alive to alive");
    assert_eq!(w.creature_data(c).perception.perceived().count(), 1, "alive to alive");
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 1, "alive to dead");
    w.creature_data_mut(c).perception.insert(c);
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 1, "dead to dead: no second death");
    assert_eq!(
        w.creature_data(c).perception.perceived().collect::<Vec<_>>(),
        [c],
        "dead to dead"
    );
    write_health(&mut w, c, 20.0, true);
    assert_eq!(death_effects(&w, c), 0, "dead to alive");

    let (mut w, c) = health_handler_world();
    w.properties_mut(c)
        .unwrap()
        .store(HEALTH, crate::world::properties::CURRENT, f32::NAN);
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 0, "a NaN old health goes down neither branch");
    assert_eq!(w.creature_data(c).perception.perceived().count(), 1);
}

/// The death applies a death effect (slot 0x50 at 0x006BC512) only with the writer's flag (0x006BC4F7) and on a
/// creature that is not immortal (slot 0x168 at 0x006BC503: a deathblow at the head of its commands counts as
/// immortal).
#[test]
fn on_health_changed_0x006bc4b0_applies_a_death_effect_with_the_flag_unless_immortal() {
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 0.0, true);
    assert_eq!(death_effects(&w, c), 1, "flag, mortal");
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 0.0, false);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0, "no flag");
    let (mut w, c) = health_handler_world();
    w.orders_mut(c).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::DEATHBLOW,
        ..crate::game::commands::CommandData::default()
    });
    write_health(&mut w, c, 0.0, true);
    assert!(w.creature_dead(c));
    assert_eq!(death_effects(&w, c), 0, "immortal");
}

/// The death clears the creature's perception list (`ClearPerceptionList` 0x006B8D20 at 0x006BC516), flag or not.
#[test]
fn on_health_changed_0x006bc4b0_clears_the_perception_list_at_a_death() {
    for flag in [true, false] {
        let (mut w, c) = health_handler_world();
        write_health(&mut w, c, 0.0, flag);
        assert!(w.creature_data(c).perception.is_empty(), "flag {flag}");
    }
}

/// A party member in the active party with Survival rank 3 and health 50, in `c`'s area; the tracking worked out with
/// it.
fn tracking_member(w: &mut World, c: u32) -> u32 {
    let area = w.place(c).unwrap().area;
    let m = w.add(ObjectType::Creature, "m", "m", area, Vec3::ZERO);
    crate::game::party::membership::set_follower_state(w, m, crate::game::party::membership::ACTIVE);
    w.abilities_mut(m).unwrap().give(
        crate::game::abilities::held::AbilityType::Skill,
        crate::game::combat::perception::SURVIVAL_ABILITY + 3,
    );
    let o = w.properties_mut(m).unwrap();
    o.store(HEALTH, crate::world::properties::BASE, 50.0);
    o.store(HEALTH, crate::world::properties::CURRENT, 50.0);
    crate::game::combat::perception::refresh_survival(w, &crate::game::NoTables);
    assert_eq!(w.tracking().survival.rank, 3);
    m
}

/// A party member's death works the party's tracking out again (`UpdateSurvival` 0x00631F30 at 0x006BC533), without the
/// dead member: its rank no longer counts. Its revive works it out again (0x006BC5C5), the member counted again.
#[test]
fn on_health_changed_0x006bc4b0_works_a_members_tracking_out_again_at_death_and_revive() {
    let (mut w, c) = health_handler_world();
    let m = tracking_member(&mut w, c);
    write_health(&mut w, m, 0.0, false);
    assert_eq!(w.tracking().survival.rank, 0, "the dead member's rank no longer counts");
    write_health(&mut w, m, 20.0, false);
    assert_eq!(w.tracking().survival.rank, 3, "the revived member counts again");
}

/// The tracking is worked out again for a party member alone (+0x4F8, 0x006BC521 and 0x006BC5B3): a creature outside
/// the party dies and revives with the stored tracking as it was, a rank gained since by a member not counted.
#[test]
fn on_health_changed_0x006bc4b0_leaves_the_tracking_for_a_creature_outside_the_party() {
    let (mut w, c) = health_handler_world();
    let m = tracking_member(&mut w, c);
    w.abilities_mut(m).unwrap().give(
        crate::game::abilities::held::AbilityType::Skill,
        crate::game::combat::perception::SURVIVAL_ABILITY + 4,
    );
    write_health(&mut w, c, 0.0, false);
    assert_eq!(w.tracking().survival.rank, 3, "death");
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.tracking().survival.rank, 3, "revive");
}

/// The death runs slot 0x78 (`SEffectsHolder_OnDeath` 0x006B3620 at 0x006BC561: its notice to the host) unless a
/// SimulateDeath effect is held (`HasSimulateDeath(0)` 0x0079FD80 at 0x006BC54D).
#[test]
fn on_health_changed_0x006bc4b0_runs_the_death_hook_unless_a_simulate_death_is_held() {
    let (mut w, c) = health_handler_world();
    write_health(&mut w, c, 0.0, false);
    assert_eq!(w.told_on::<crate::game::effects::death::DeathNotice>(), [c]);
    let (mut w, c) = health_handler_world();
    simulating_death(&mut w, c);
    write_health(&mut w, c, 0.0, false);
    assert!(w.creature_dead(c));
    assert!(
        w.told_on::<crate::game::effects::death::DeathNotice>().is_empty(),
        "a SimulateDeath held: no death hook"
    );
}

/// The revive first clears the commands the hard way (`ClearAllCommands(1, 0)` 0x0073C930 at 0x006BC58C): the queued
/// ones go, a static current one (the death's ExecuteEffect) stays.
#[test]
fn on_health_changed_0x006bc4b0_clears_the_queued_commands_at_a_revive() {
    use crate::game::commands::{CommandData, EXECUTE_EFFECT};
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    w.orders_mut(c).unwrap().current = Some(CommandData {
        kind: EXECUTE_EFFECT,
        is_static: true,
        ..CommandData::default()
    });
    w.orders_mut(c).unwrap().commands.push_back(CommandData::default());
    write_health(&mut w, c, 20.0, false);
    let o = w.orders(c).unwrap();
    assert!(o.commands.is_empty(), "the queue cleared");
    assert!(
        o.current.as_ref().is_some_and(|x| x.kind == EXECUTE_EFFECT),
        "the static current kept"
    );
}

/// The revive removes the death effects (slot 0x54 at 0x006BC5A1, `RemoveDeathEffects` 0x007A0D30) only with the
/// writer's flag (0x006BC596).
#[test]
fn on_health_changed_0x006bc4b0_removes_the_death_effects_at_a_revive_with_the_flag() {
    for (flag, left) in [(true, 0), (false, 1)] {
        let (mut w, c) = health_handler_world();
        write_health(&mut w, c, 0.0, true);
        assert_eq!(death_effects(&w, c), 1);
        write_health(&mut w, c, 20.0, flag);
        assert!(!w.creature_dead(c));
        assert_eq!(death_effects(&w, c), left, "flag {flag}");
    }
}

/// The revive puts the dead time (+0xC88) back to 0 (0x006BC5A9); a death leaves it as it is.
#[test]
fn on_health_changed_0x006bc4b0_resets_the_dead_time_at_a_revive() {
    let (mut w, c) = health_handler_world();
    w.creature_data_mut(c).decay.dead_ms = 5000.0;
    write_health(&mut w, c, 0.0, false);
    assert_eq!(w.creature_data(c).decay.dead_ms, 5000.0, "the death keeps it");
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.creature_data(c).decay.dead_ms, 0.0, "the revive resets it");
}

/// The revive refreshes the creature's trigger membership (`RefreshTriggerMembership` 0x006B2F70 at 0x006BC5E4): the
/// region it stands in, which its death took it out of, holds it again, its ENTER queued in the call.
#[test]
fn on_health_changed_0x006bc4b0_puts_a_revived_creature_back_in_its_regions() {
    use crate::game::combat::aoe::{ENTER, refresh_trigger_membership};
    use crate::math::Vec2;
    let (mut w, c) = health_handler_world();
    let area = w.place(c).unwrap().area;
    let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
    w.script_state_mut(trigger).unwrap().script = "plate".into();
    w.set_trigger_outlines(vec![(
        trigger,
        vec![
            Vec2::new(-1.0, -1.0),
            Vec2::new(1.0, -1.0),
            Vec2::new(1.0, 1.0),
            Vec2::new(-1.0, 1.0),
        ],
    )]);
    refresh_trigger_membership(&mut w, c);
    assert_eq!(w.creature_data(c).regions, [trigger]);
    write_health(&mut w, c, 0.0, false);
    assert!(w.creature_data(c).regions.is_empty());
    w.take_due_for_test();
    write_health(&mut w, c, 20.0, false);
    assert_eq!(w.creature_data(c).regions, [trigger]);
    let kinds: Vec<i32> = w
        .take_due_for_test()
        .into_iter()
        .filter(|(to, _)| *to == trigger)
        .map(|(_, e)| e.kind)
        .collect();
    assert_eq!(kinds, [ENTER]);
}

/// The revive makes CREATURE_SPAWN_DEAD 0 where it is 1 (`ForScript_GetLocalInt` 0x00702E90 at 0x006BC60B, `== 1` at
/// 0x006BC610, `ForScript_SetLocalInt` 0x00703DB0 at 0x006BC631); any other value is left. A death does not touch it.
#[test]
fn on_health_changed_0x006bc4b0_clears_spawn_dead_1_at_a_revive() {
    use crate::game::effects::death::SPAWN_DEAD;
    for (value, after) in [(1, 0), (2, 2), (-1, -1), (0, 0)] {
        let (mut w, c) = health_handler_world();
        w.script_state_mut(c)
            .unwrap()
            .locals
            .ints
            .insert(SPAWN_DEAD.into(), value);
        write_health(&mut w, c, 0.0, false);
        assert_eq!(
            w.script_state(c)
                .unwrap()
                .locals
                .ints
                .get(SPAWN_DEAD)
                .copied()
                .unwrap_or(0),
            value,
            "death, {value}"
        );
        write_health(&mut w, c, 20.0, false);
        assert_eq!(
            w.script_state(c)
                .unwrap()
                .locals
                .ints
                .get(SPAWN_DEAD)
                .copied()
                .unwrap_or(0),
            after,
            "revive, {value}"
        );
    }
}

/// The revive removes the valid innate effects of type 2 (`RemoveInnateType2Effects` 0x0069B830 at 0x006BC638): an
/// innate effect of another type and a type-2 effect of another duration stay.
#[test]
fn on_health_changed_0x006bc4b0_removes_the_innate_type_2_effects_at_a_revive() {
    use crate::game::effects::{DURATION_INNATE, DURATION_TEMPORARY, EffectData};
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    let effect = |id, kind, duration_type| EffectData {
        id,
        kind,
        duration_type,
        creator: c,
        ..EffectData::default()
    };
    *w.effects_mut(c).unwrap() = vec![
        effect(1, 2, DURATION_INNATE),
        effect(2, 2, DURATION_TEMPORARY),
        effect(3, 4, DURATION_INNATE),
    ]
    .into();
    write_health(&mut w, c, 20.0, false);
    let ids: Vec<i32> = w
        .effects(c)
        .unwrap()
        .iter()
        .filter(|e| !e.invalid)
        .map(|e| e.id)
        .collect();
    assert_eq!(ids, [2, 3]);
}

/// The revive ends in slot 0x7C (`OnRevive` 0x006B3690 at 0x006BC655: the look-at enabled) unless a SimulateDeath
/// effect is held (`HasSimulateDeath(0)` 0x0079FD80 at 0x006BC644).
#[test]
fn on_health_changed_0x006bc4b0_runs_the_revive_hook_unless_a_simulate_death_is_held() {
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    write_health(&mut w, c, 20.0, false);
    assert_eq!(crate::test_support::switches_written(&w), [(c, true)]);
    let (mut w, c) = health_handler_world();
    lay_dead(&mut w, c);
    simulating_death(&mut w, c);
    write_health(&mut w, c, 20.0, false);
    assert!(!w.creature_dead(c));
    assert!(
        crate::test_support::switches_written(&w).is_empty(),
        "a SimulateDeath held: no revive hook"
    );
}

/// A held SimulateDeath skips only the hooks: `HasSimulateDeath(0)` is asked after every other step of the death
/// (0x006BC54D, after `ClearPerceptionList` at 0x006BC516) and of the revive (0x006BC644, after the command clear at
/// 0x006BC58C, the dead time at 0x006BC5A9 and the CREATURE_SPAWN_DEAD write at 0x006BC631), so those steps run with
/// one held.
#[test]
fn on_health_changed_0x006bc4b0_a_simulate_death_skips_the_hooks_alone() {
    use crate::game::effects::death::SPAWN_DEAD;
    let (mut w, c) = health_handler_world();
    simulating_death(&mut w, c);
    write_health(&mut w, c, 0.0, false);
    assert!(w.creature_data(c).perception.is_empty(), "the death's list clear");
    assert!(
        w.told_on::<crate::game::effects::death::DeathNotice>().is_empty(),
        "no death hook"
    );

    w.creature_data_mut(c).decay.dead_ms = 5000.0;
    w.orders_mut(c)
        .unwrap()
        .commands
        .push_back(crate::game::commands::CommandData::default());
    w.script_state_mut(c).unwrap().locals.ints.insert(SPAWN_DEAD.into(), 1);
    write_health(&mut w, c, 20.0, false);
    assert!(w.orders(c).unwrap().commands.is_empty(), "the revive's command clear");
    assert_eq!(w.creature_data(c).decay.dead_ms, 0.0, "the revive's dead time");
    assert_eq!(
        w.script_state(c).unwrap().locals.ints.get(SPAWN_DEAD),
        Some(&0),
        "the revive's CREATURE_SPAWN_DEAD"
    );
    assert!(crate::test_support::switches_written(&w).is_empty(), "no revive hook");
}

/// The death command's write (`ExecuteEffect` 0x007AAC10 at 0x007AB33B: `SetCurrentHealth(0, 0)`, slot 0x124) goes
/// through `CCCreature::SetCurrentHealth` (0x006A7DD0) into the stats' `SetCurrent` (0x0071B320), whose property
/// write clamps to Health's minimum (`CreaturePropertyDepletable::SetCurrent` 0x0079C8D0): an immortal creature
/// (`Engine_SetImmortal` 0x006AD130, the minimum 1) holding a death effect is held at 1 and does not die; a mortal one
/// is written 0 and dies, with no death effect applied for the flag 0.
#[test]
fn the_death_commands_health_write_is_held_at_an_immortals_minimum() {
    let (mut w, c) = health_handler_world();
    crate::world::creature::immortal::set_immortal(&mut w, c, 1);
    crate::game::effects::death::drop_dying_health(&mut crate::scripting::delivery::functions(&mut w).game, c);
    assert_eq!((w.health_of(c), w.creature_dead(c)), (1, false), "immortal: held at 1");
    let (mut w, c) = health_handler_world();
    crate::game::effects::death::drop_dying_health(&mut crate::scripting::delivery::functions(&mut w).game, c);
    assert_eq!((w.health_of(c), w.creature_dead(c)), (0, true), "mortal: dead");
    assert_eq!(w.told_on::<crate::game::effects::death::DeathNotice>(), [c]);
}

/// `SEffectsHolder_OnDeath` (0x006B3620) writes no stealth: the look-at, the hard stop, the obstacle, the trigger
/// membership and the AI level are all it does. A creature that dies in stealth keeps its mode until the scripts take
/// it off through `SetStealthEnabled` (0x006A2400), whose change then makes the hand items' stealth refresh due.
#[test]
fn the_death_hook_leaves_the_stealth_mode() {
    let (mut w, c) = health_handler_world();
    w.creature_data_mut(c).concealment.stealth_mode = 1;
    crate::game::effects::death::on_death(&mut w, &crate::game::NoTables, c);
    assert_eq!(w.creature_data(c).concealment.stealth_mode, 1);
}
