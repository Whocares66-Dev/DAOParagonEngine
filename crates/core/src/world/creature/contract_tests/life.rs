//! The creature's requirements: death and revival, the two crossings of health (`CCCreature::OnHealthChanged`
//! 0x006BC4B0), the write that crosses neither (`SetHealth`), and the death a save's load ends with.

use super::*;
use crate::game::commands::DEATHBLOW;
use crate::game::effects::death::{SPAWN_DEAD, TYPE_SIMULATE_DEATH};

/// A write of health a case makes: a script's (`SetCreatureProperty`, the writer's flag passed, 0x00669890), the
/// engine's with no flag (`life::update_property`, the effects' caller), or a script's on a creature whose command
/// under way is a deathblow.
#[derive(Clone, Copy)]
enum By {
    Script,
    Engine,
    Deathblow,
}

/// `c`'s health's current written to `value` as `by` writes it.
fn write_health(w: &mut World, c: u32, by: By, value: f32) {
    match by {
        By::Script => set(w, c, HEALTH, CURRENT, value),
        By::Engine => {
            let delta = value - get(w, c, HEALTH, CURRENT);
            crate::world::creature::life::update_property(
                &mut crate::scripting::delivery::functions(w).game,
                c,
                HEALTH,
                crate::world::properties::CURRENT,
                delta,
            );
        }
        By::Deathblow => {
            doing(w, c, DEATHBLOW, false);
            set(w, c, HEALTH, CURRENT, value);
        }
    }
}

/// When a notified write takes health, truncated to an int, from above 0 to 0 or below, the creature shall immediately
/// answer IsDead 1. [OnHealthChanged 0x006BC4B0; IsDead 0x006A3660]
#[test]
fn a_write_of_health_to_0_or_below_kills_at_once() {
    struct Case {
        name: &'static str,
        written: f32,
        dead: bool,
    }
    let case = |name, written, dead| Case { name, written, dead };
    let cases = [
        case("0.5 is 0 as an int", 0.5, true),
        case("0", 0.0, true),
        case("below 0", -50.0, true),
        case("1 is alive", 1.0, false),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, it, HEALTH, CURRENT, c.written);
        assert_eq!(is_dead(&mut w, it), c.dead, "{}", c.name);
    }
}

/// When a notified write kills a creature, the creature shall immediately empty its perceived set, queueing no
/// PERCEPTION_DISAPPEAR. [OnHealthChanged 0x006BC4B0; ForScript_ClearPerceptionList 0x006B8D20]
#[test]
fn a_death_empties_the_perceived_set_with_no_disappear() {
    let (mut w, me, other, third) = three_perceiving(0);
    set(&mut w, me, HEALTH, CURRENT, 0.0);
    assert!(!perceives(&mut w, me, other) && !perceives(&mut w, me, third));
    assert!(told(&mut w, me).iter().all(|e| e.0 != DISAPPEAR));
}

/// When a notified write kills a creature, the creature shall immediately hold one death effect where the writer passed
/// its flag and the creature is not immortal, else none. [OnHealthChanged 0x006BC4F7, 0x006BC503; IsImmortal
/// 0x006A3750; SetCreatureProperty 0x00669890 passes the flag]
#[test]
fn a_death_effect_needs_the_writers_flag_and_a_mortal_creature() {
    struct Case {
        name: &'static str,
        by: By,
        effects: usize,
    }
    let case = |name, by, effects| Case { name, by, effects };
    let cases = [
        case("a script's write", By::Script, 1),
        case("the engine's write with no flag", By::Engine, 0),
        case("a deathblow under way: immortal", By::Deathblow, 0),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        write_health(&mut w, it, c.by, -50.0);
        assert!(is_dead(&mut w, it), "{}", c.name);
        assert_eq!(death_effects(&w, it), c.effects, "{}", c.name);
    }
}

/// A creature killed by a script's write, with a command queued, its corpse 4000 ms into its decay and its spawn-dead
/// local 1; then revived by a script's write of 20.
fn revived() -> (World, u32) {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    queue_command(&mut w, c, crate::game::commands::WAIT);
    dead_for(&mut w, c, 4000.0);
    local_int(&mut w, c, SPAWN_DEAD, 1);
    set(&mut w, c, HEALTH, CURRENT, 20.0);
    (w, c)
}

/// When a notified write takes health from 0 or below to above 0, the creature shall immediately answer IsDead 0 and
/// clear its commands hard, keeping only static ones. [OnHealthChanged 0x006BC586; ClearAllCommands 0x0073C930]
#[test]
fn a_revival_clears_the_commands_hard() {
    let (mut w, c) = revived();
    assert!(!is_dead(&mut w, c));
    assert!(w.orders(c).unwrap().commands.iter().all(|c| c.is_static));
}

/// When a notified write takes health from 0 or below to above 0, the creature shall immediately hold no death effect.
/// [OnHealthChanged 0x006BC4B0: the effects holder's slot 21]
#[test]
fn a_revival_removes_the_death_effects() {
    let (w, c) = revived();
    assert_eq!(death_effects(&w, c), 0);
}

/// When a notified write takes health from 0 or below to above 0, the creature shall immediately put its decay time,
/// which a save writes, back to 0. [OnHealthChanged 0x006BC4B0: +0xC88; WriteToSave 0x006B2470]
#[test]
fn a_revival_puts_the_decay_time_back_to_0() {
    let (w, c) = revived();
    assert_eq!(crate::test_support::creature_data(w.get(c).unwrap()).decay.dead_ms, 0.0);
}

/// When a notified write takes health from 0 or below to above 0, the creature shall immediately set its local int
/// CREATURE_SPAWN_DEAD to 0. [OnHealthChanged 0x006BC4B0]
#[test]
fn a_revival_puts_the_spawn_dead_local_back_to_0() {
    let (w, c) = revived();
    assert_eq!(w.script_state(c).unwrap().locals.ints.get(SPAWN_DEAD), Some(&0));
}

/// When a notified write takes health across 0, the creature shall immediately tell the host of the death or the
/// revival, and tell it nothing while a simulated death is on.
/// [OnHealthChanged 0x006BC4B0: HasSimulateDeath 0x0079FD80 at 0x006BC54D and 0x006BC644; the hooks 0x006B3620,
/// 0x006B3690]
#[test]
fn a_crossing_tells_the_host_unless_a_simulated_death_is_on() {
    struct Case {
        name: &'static str,
        simulated: bool,
        told_of_death: bool,
        told_of_revival: bool,
    }
    let case = |name, simulated, told_of_death, told_of_revival| Case {
        name,
        simulated,
        told_of_death,
        told_of_revival,
    };
    let cases = [
        case("no simulated death", false, true, true),
        case("a simulated death on", true, false, false),
    ];
    for c in cases {
        let (mut w, area) = world();
        let it = creature(&mut w, area, 0, Vec3::ZERO);
        if c.simulated {
            let effect = crate::game::effects::EffectData {
                id: 900,
                kind: TYPE_SIMULATE_DEATH,
                ..Default::default()
            };
            give_effect(&mut w, it, effect);
        }
        set(&mut w, it, HEALTH, CURRENT, 0.0);
        assert_eq!(
            w.told_on::<crate::game::effects::death::DeathNotice>().contains(&it),
            c.told_of_death,
            "{}",
            c.name
        );
        set(&mut w, it, HEALTH, CURRENT, 20.0);
        assert_eq!(
            crate::test_support::switches_written(&w).contains(&(it, true)),
            c.told_of_revival,
            "{}",
            c.name
        );
    }
}

/// If SetMaxHealth takes a creature's health to 0, then the creature shall never run its death: it answers IsDead 1 by
/// the number, holds no death effect and keeps its perceived set. [SetMaxHealth 0x0065A330 calling SetHealth (slot
/// 0x12C) 0x006AB5B0 at 0x0065A388]
#[test]
fn set_max_health_to_0_runs_no_death() {
    let (mut w, me, other, _) = three_perceiving(0);
    call(&mut w, me, SET_MAX_HEALTH, &[O(me), I(0)]);
    assert!(is_dead(&mut w, me));
    assert_eq!(death_effects(&w, me), 0);
    assert!(perceives(&mut w, me, other));
}

/// When a save's load ends on a creature with a death on top and health above 0, the creature shall immediately die
/// through the notified write, its perception emptied and the host told (an immortal one held at 1). [LoadFromStruct
/// 0x006BE980: HasTopDeathEffect(false) 0x0079F4A0, SetCurrentHealth(0, 1) 0x006A7DD0, 0x006BEBA9-0x006BEBCF]
#[test]
fn a_creature_saved_dead_is_dead_after_the_load() {
    struct Case {
        name: &'static str,
        immortal: bool,
        dead: bool,
        health: f32,
    }
    let case = |name, immortal, dead, health| Case {
        name,
        immortal,
        dead,
        health,
    };
    let cases = [
        case("a mortal creature", false, true, 0.0),
        case("an immortal one", true, false, 1.0),
    ];
    for c in cases {
        let (mut w, me, other, _) = three_perceiving(0);
        if c.immortal {
            call(&mut w, me, ENGINE_SET_IMMORTAL, &[O(me), I(1)]);
        }
        let death = crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            ..Default::default()
        };
        give_effect(&mut w, me, death);
        crate::world::creature::life::die_if_saved_dead(&mut crate::scripting::delivery::functions(&mut w).game, me);
        assert_eq!(is_dead(&mut w, me), c.dead, "{}", c.name);
        assert_eq!(get(&mut w, me, HEALTH, CURRENT), c.health, "{}", c.name);
        assert_eq!(
            !perceives(&mut w, me, other),
            c.dead,
            "{}: its perception forgotten",
            c.name
        );
        assert_eq!(
            w.told_on::<crate::game::effects::death::DeathNotice>().contains(&me),
            c.dead,
            "{}: the host told",
            c.name
        );
    }
}
