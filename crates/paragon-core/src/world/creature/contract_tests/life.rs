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

/// OnHealthChanged (0x006BC4B0) checks integer health (0x006AB4B0). Death clears the
/// perceived set without DISAPPEAR (0x006B8D20). Only a flagged write (0x00669890)
/// to a mortal creature (0x006A3750) applies a death effect.
#[test]
fn crossing_zero_clears_perception_but_only_a_flagged_mortal_death_adds_an_effect() {
    for (case, writer, value, dead, effects) in [
        ("fraction truncates to zero", By::Script, 0.5, true, 1),
        ("zero", By::Script, 0.0, true, 1),
        ("negative", By::Script, -50.0, true, 1),
        ("still alive", By::Script, 1.0, false, 0),
        ("unflagged engine write", By::Engine, -50.0, true, 0),
        ("deathblow in progress", By::Deathblow, -50.0, true, 0),
    ] {
        let (mut w, me, other, third) = three_perceiving(0);
        write_health(&mut w, me, writer, value);
        assert_eq!(is_dead(&mut w, me), dead, "{case}");
        assert_eq!(death_effects(&w, me), effects, "{case}");
        for seen in [other, third] {
            assert_eq!(perceives(&mut w, me, seen), !dead, "{case}");
        }
        assert!(told(&mut w, me).iter().all(|e| e.0 != DISAPPEAR), "{case}");
    }
}

/// OnHealthChanged (0x006BC4B0) clears non-static commands (0x0073C930), resets the decay timer and
/// clears CREATURE_SPAWN_DEAD if it was 1. Only a flagged write also removes the death effects.
#[test]
fn revival_resets_corpse_state_and_removes_death_effects_only_for_a_flagged_write() {
    use crate::game::commands::{CommandData, SHEATHING, WAIT};
    for (writer, effects) in [(By::Script, 0), (By::Engine, 1)] {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, HEALTH, CURRENT, 0.0);
        let queue = &mut w.orders_mut(c).unwrap().commands;
        for (kind, is_static) in [(WAIT, false), (SHEATHING, true)] {
            queue.push_back(CommandData {
                kind,
                is_static,
                ..Default::default()
            });
        }
        w.creature_data_mut(c).decay.dead_ms = 4000.0;
        local_int(&mut w, c, SPAWN_DEAD, 1);
        write_health(&mut w, c, writer, 20.0);
        assert!(!is_dead(&mut w, c));
        let queue = &w.orders(c).unwrap().commands;
        assert!(queue.iter().all(|command| command.is_static));
        assert!(queue.iter().any(|command| command.kind == SHEATHING));
        assert_eq!(death_effects(&w, c), effects);
        assert_eq!(w.creature_data(c).decay.dead_ms, 0.0);
        assert_eq!(w.script_state(c).unwrap().locals.ints.get(SPAWN_DEAD), Some(&0));
    }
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

/// LoadFromStruct (0x006BE980) calls SetCurrentHealth(0, 1) for a top death effect and positive health.
/// The saved immortal byte (0x00698ED0) leaves the minimum alone. Only Engine_SetImmortal (0x006AD130)
/// installs the minimum of 1.
#[test]
fn a_creature_saved_dead_is_dead_after_the_load() {
    enum Protection {
        Mortal,
        Saved,
        Script,
    }
    for (case, protection, dead, health) in [
        ("mortal", Protection::Mortal, true, 0.0),
        ("saved immortal", Protection::Saved, true, 0.0),
        ("script set the minimum", Protection::Script, false, 1.0),
    ] {
        let (mut w, me, other, _) = three_perceiving(0);
        match protection {
            Protection::Mortal => {}
            Protection::Saved => crate::world::creature::immortal::restore_immortal(&mut w, me, 1),
            Protection::Script => {
                call(&mut w, me, ENGINE_SET_IMMORTAL, &[O(me), I(1)]);
            }
        }
        let death = crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            ..Default::default()
        };
        give_effect(&mut w, me, death);
        crate::world::creature::life::die_if_saved_dead(&mut crate::scripting::delivery::functions(&mut w).game, me);
        assert_eq!(is_dead(&mut w, me), dead, "{case}");
        assert_eq!(get(&mut w, me, HEALTH, CURRENT), health, "{case}");
        assert_eq!(!perceives(&mut w, me, other), dead, "{case}: its perception forgotten");
        assert_eq!(
            w.told_on::<crate::game::effects::death::DeathNotice>().contains(&me),
            dead,
            "{case}: the host told"
        );
    }
}
