//! The creature's requirements: regeneration, its period over the creature's own update time and its steps
//! (`CCCreatureStats::UpdateRegeneration`, `RegenerateAll`, `CreaturePropertyDepletable::Regenerate`).

use super::*;
use crate::gui::GameMode;

/// Health and mana after the first frame (which starts the creature's own clock) and then frames of `ms`.
fn after(w: &mut World, c: u32, ms: &[f32]) -> (f32, f32) {
    frames(w, &Sight::default(), &[16.0]);
    frames(w, &Sight::default(), ms);
    (get(w, c, HEALTH, CURRENT), get(w, c, MANA, CURRENT))
}

/// Whether a case's health row is properties.gda's or taken out.
#[derive(Clone, Copy, PartialEq)]
enum HealthRow {
    Held,
    Missing,
}

/// A case of the period: the combat state, the frames' update times, health after (50 at the start, [`rates`]).
struct Period {
    name: &'static str,
    combat_state: i32,
    ms: &'static [f32],
    health: f32,
}

fn period(name: &'static str, combat_state: i32, ms: &'static [f32], health: f32) -> Period {
    Period {
        name,
        combat_state,
        ms,
        health,
    }
}

/// Whenever a living creature's own update time since its last step is strictly past the period (3000 ms, 2000 at
/// combat state 1), the properties shall immediately make one step a period. [`CCCreatureStats::UpdateRegeneration`
/// 0x0071B0E0 (ADD at 0x0071B0EB, the periods at 0x0071B0F5 and 0x0071B101, JLE at 0x0071B17D, SUB at 0x0071B186, JG at
/// 0x0071B1EE)]
#[test]
fn regeneration_steps_once_for_each_period_strictly_past() {
    #[rustfmt::skip]
    let cases = [
        period("strictly past 3000 ms: one step", 0, &[3001.0], 53.0),
        period("at 3000 ms exactly: none", 0, &[3000.0], 50.0),
        period("combat state 1: 2000 ms, the combat rate", 1, &[2001.0], 55.0),
        period("combat state 2 is not combat: 3000 ms", 2, &[2001.0], 50.0),
        period("two periods: two steps", 0, &[6001.0], 56.0),
        period("gathered over two updates", 0, &[2000.0, 1500.0], 53.0),
        period("what a step leaves counts towards the next", 0, &[2000.0, 1500.0, 2750.0], 56.0),
        period("a period exactly, gathered: none yet", 0, &[1500.0, 1500.0], 50.0),
        period("the period passed strictly once more", 0, &[1500.0, 1500.0, 1.0], 53.0),
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        rates(&mut w, c);
        if case.combat_state != 0 {
            call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(case.combat_state)]);
        }
        assert_eq!(after(&mut w, c, case.ms).0, case.health, "{}", case.name);
    }
}

/// What a step's case gives the creature besides [`rates`]: nothing, SetPlot, or mana's rate ids from a load.
#[derive(Clone, Copy)]
enum Given {
    Rates,
    Plot,
    ManaRateIds(i32, i32),
}

/// A case of a step: the combat state, health before, what is given, health and mana after one step.
struct Stepped {
    name: &'static str,
    combat_state: i32,
    health: f32,
    given: Given,
    after: (f32, f32),
}

fn stepped(name: &'static str, combat_state: i32, health: f32, given: Given, after: (f32, f32)) -> Stepped {
    Stepped {
        name,
        combat_state,
        health,
        given,
        after,
    }
}

/// When a regeneration step runs on a living creature, the properties shall immediately add to each depletable's
/// current its rate property's total (the combat one at combat state 1), held within its limits. [`RegenerateAll`
/// 0x00795BA0, `CreaturePropertyDepletable::Regenerate` 0x0079CAD0 (0x0079CADA, JLE at 0x0079CAEC and 0x0079CB10),
/// `AddCurrent` 0x0079C4A0, `ForScript_SetPlot` 0x006AD1A0]
#[test]
fn a_step_adds_each_rate_propertys_total() {
    use Given::{ManaRateIds, Plot, Rates};
    #[rustfmt::skip]
    let cases = [
        stepped("out of combat: the out-of-combat rates", 0, 50.0, Rates, (53.0, 24.0)),
        stepped("in combat: the combat rates", 1, 50.0, Rates, (55.0, 26.0)),
        stepped("SetPlot holds health's, not mana's", 0, 50.0, Plot, (50.0, 24.0)),
        stepped("rate ids of 0 and below add nothing", 0, 50.0, ManaRateIds(0, -1), (53.0, 20.0)),
        stepped("a rate id with no property adds 0", 0, 50.0, ManaRateIds(NO_ROW, NO_ROW), (53.0, 20.0)),
        stepped("held at the total", 0, 99.0, Rates, (100.0, 24.0)),
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        rates(&mut w, c);
        set(&mut w, c, HEALTH, CURRENT, case.health);
        if case.combat_state != 0 {
            call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(case.combat_state)]);
        }
        match case.given {
            Rates => {}
            Plot => _ = call(&mut w, c, SET_PLOT, &[O(c), I(1)]),
            ManaRateIds(regen, combat_regen) => load_rate_ids(&mut w, c, MANA, regen, combat_regen),
        }
        let ms = if case.combat_state == 1 { 2001.0 } else { 3001.0 };
        assert_eq!(after(&mut w, c, &[ms]), case.after, "{}", case.name);
    }

    // An attribute whose row names rate properties is no depletable: a step leaves it.
    const RATED_ATTRIBUTE: i32 = 51;
    let rated = Row {
        regen: HEALTH_REGEN,
        regen_combat: HEALTH_REGEN_COMBAT,
        ..row(Kind::Attribute, 0.0, 100.0, 0)
    };
    let (mut w, area) = world_with(&[(RATED_ATTRIBUTE, Some(rated))]);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    rates(&mut w, c);
    set(&mut w, c, RATED_ATTRIBUTE, BASE, 10.0);
    after(&mut w, c, &[3001.0]);
    assert_eq!(get(&mut w, c, RATED_ATTRIBUTE, BASE), 10.0);
}

/// Whether a plot case's health element is loaded after its SetPlot calls.
#[derive(Clone, Copy, PartialEq)]
enum Load {
    None,
    Health,
}

/// A case of SetPlot: the ints given in order, a load after them, health after one step (50 at the start).
struct Plotted {
    name: &'static str,
    plots: &'static [i32],
    load: Load,
    health: f32,
}

fn plotted(name: &'static str, plots: &'static [i32], load: Load, health: f32) -> Plotted {
    Plotted {
        name,
        plots,
        load,
        health,
    }
}

/// When SetPlot is given a creature, the properties shall immediately hold its health's regeneration for any int but 0
/// and let it go for 0, a load of its health leaving the hold as it was. [`ForScript_SetPlot` 0x006AD1A0 into
/// `SetRegenerationParameter` 0x0079C4D0 (kind 2), `ReadFromSave` 0x0079D230]
#[test]
fn set_plot_holds_health_regeneration() {
    #[rustfmt::skip]
    let cases = [
        plotted("1 holds it", &[1], Load::None, 50.0),
        plotted("any int but 0 holds it", &[3], Load::None, 50.0),
        plotted("0 lets it go", &[1, 0], Load::None, 53.0),
        plotted("never set: it regenerates", &[], Load::None, 53.0),
        plotted("a load leaves the hold", &[1], Load::Health, 50.0),
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        rates(&mut w, c);
        for &plot in case.plots {
            call(&mut w, c, SET_PLOT, &[O(c), I(plot)]);
        }
        if case.load == Load::Health {
            load_current(&mut w, c, HEALTH, 50.0);
        }
        assert_eq!(after(&mut w, c, &[3001.0]).0, case.health, "{}", case.name);
    }
}

/// A case of health at a step: health's row, health before and its rate, the frames, health and mana after.
struct Living {
    name: &'static str,
    health_row: HealthRow,
    health: (f32, f32),
    ms: &'static [f32],
    after: (f32, f32),
}

fn living(
    name: &'static str,
    health_row: HealthRow,
    health: (f32, f32),
    ms: &'static [f32],
    after: (f32, f32),
) -> Living {
    Living {
        name,
        health_row,
        health,
        ms,
        after,
    }
}

/// If a step finds health at 0 or less, or no health property, then the properties shall immediately add nothing in
/// that step, the period still taken; health is asked again at each step. [`UpdateRegeneration` 0x0071B0E0 (0x0071B189,
/// 0x0071B18C-0x0071B1A4, 0x0071B1D2-0x0071B1DD)]
#[test]
fn nothing_regenerates_without_health_above_0() {
    use HealthRow::{Held, Missing};
    #[rustfmt::skip]
    let cases = [
        living("health 0: mana neither", Held, (0.0, 3.0), &[3001.0], (0.0, 20.0)),
        living("health NaN: nothing", Held, (f32::NAN, 3.0), &[3001.0], (f32::NAN, 20.0)),
        living("no health property: nothing", Missing, (50.0, 3.0), &[3001.0], (0.0, 20.0)),
        living("health taken to 0 by a step stops the steps after", Held, (5.0, -5.0), &[9001.0], (0.0, 24.0)),
    ];
    for case in cases {
        let (mut w, area) = if case.health_row == Missing {
            world_with(&[(HEALTH, None)])
        } else {
            world()
        };
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        rates(&mut w, c);
        set(&mut w, c, HEALTH_REGEN, BASE, case.health.1);
        load_current(&mut w, c, HEALTH, case.health.0);
        let (h, m) = after(&mut w, c, case.ms);
        let same = |a: f32, b: f32| a == b || (a.is_nan() && b.is_nan());
        assert!(
            same(h, case.after.0) && same(m, case.after.1),
            "{}: {h}, {m}",
            case.name
        );
    }
}

/// A creature's life as IsDead answers it.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Life {
    Alive,
    Dead,
}

/// A case of a step's notice of health: health's row, health's rate, its life after, the death effects held.
struct Killed {
    name: &'static str,
    health_row: HealthRow,
    rate: f32,
    life: Life,
    death_effects: usize,
}

fn killed(name: &'static str, health_row: HealthRow, rate: f32, life: Life, death_effects: usize) -> Killed {
    Killed {
        name,
        health_row,
        rate,
        life,
        death_effects,
    }
}

/// When a step takes health from above 0 to 0 or below, the properties shall immediately notify health after the
/// update's steps, which kills the creature with a death effect. [`UpdateRegeneration` 0x0071B201
/// (`NotifyPropertyChanged(7, old, 1)`, FLDZ at 0x0071B143), `OnHealthChanged` 0x006BC4B0]
#[test]
fn a_step_that_takes_health_to_0_kills() {
    use HealthRow::{Held, Missing};
    use Life::{Alive, Dead};
    #[rustfmt::skip]
    let cases = [
        killed("a negative rate to 0", Held, -60.0, Dead, 1),
        killed("a negative rate leaving it above 0", Held, -10.0, Alive, 0),
        killed("no health property: an old value of 0, no death", Missing, -60.0, Dead, 0),
    ];
    for case in cases {
        let (mut w, area) = if case.health_row == Missing {
            world_with(&[(HEALTH, None)])
        } else {
            world()
        };
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, HEALTH_REGEN, BASE, case.rate);
        after(&mut w, c, &[3001.0]);
        let life = if is_dead(&mut w, c) { Life::Dead } else { Life::Alive };
        assert_eq!(
            (life, death_effects(&w, c)),
            (case.life, case.death_effects),
            "{}",
            case.name
        );
    }
}

/// What takes a case's mana down: a script's write of its current, or a step of rate -10.
#[derive(Clone, Copy)]
enum Spent {
    Written(f32),
    Step,
}

/// Whether the creature's script has MANA_STAM_DEPLETED switched off.
#[derive(Clone, Copy, PartialEq)]
enum Event {
    On,
    Off,
}

/// A case of mana run out: mana before, what spends it, the event's switch, the events queued.
struct RunOut {
    name: &'static str,
    mana: f32,
    spent: Spent,
    event: Event,
    queued: usize,
}

fn run_out(name: &'static str, mana: f32, spent: Spent, event: Event, queued: usize) -> RunOut {
    RunOut {
        name,
        mana,
        spent,
        event,
        queued,
    }
}

/// When a write or a regeneration step takes mana or stamina from above 0 to 0 or below, the properties shall
/// immediately queue MANA_STAM_DEPLETED (64) to the creature, once. [`CCCreature::OnManaStaminaChanged` 0x006AFB90,
/// `NotifyPropertyChanged` 0x00719A00, `UpdateRegeneration` 0x0071B214]
#[test]
fn mana_run_out_tells_the_creature() {
    use Event::{Off, On};
    use Spent::{Step, Written};
    #[rustfmt::skip]
    let cases = [
        run_out("a script's write to 0", 20.0, Written(0.0), On, 1),
        run_out("a script's write below 0", 20.0, Written(-5.0), On, 1),
        run_out("a step to 0", 5.0, Step, On, 1),
        run_out("a step leaving it above 0", 20.0, Step, On, 0),
        run_out("a write leaving it at 0 again", 0.0, Written(0.0), On, 0),
        run_out("the event switched off", 20.0, Written(0.0), Off, 0),
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set(&mut w, c, MANA, CURRENT, case.mana);
        set(&mut w, c, MANA_REGEN, BASE, -10.0);
        if case.event == Off {
            switch_off(&mut w, c, MANA_STAM_DEPLETED);
        }
        told(&mut w, c);
        match case.spent {
            Written(v) => set(&mut w, c, MANA, CURRENT, v),
            Step => _ = after(&mut w, c, &[3001.0]),
        }
        let depleted = told(&mut w, c).iter().filter(|e| e.0 == MANA_STAM_DEPLETED).count();
        assert_eq!(depleted, case.queued, "{}", case.name);
    }
}

/// In a conversation, the properties shall never regenerate a participant, the time kept whole for its first update
/// after it. [`CCCreature::Update` 0x006BE4B0 (the participant's return at 0x006BE51C, its
/// `ObjectTimer` read at 0x006BE58D), `UpdateRegeneration` 0x0071B0E0]
#[test]
fn a_conversations_participant_regenerates_after_it_with_the_time_whole() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    rates(&mut w, c);
    frames(&mut w, &Sight::default(), &[16.0]);
    talking(&mut w, c, true);
    frames(&mut w, &Sight::default(), &[1000.0; 5]);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 50.0, "while it talks: none");
    talking(&mut w, c, false);
    frames(&mut w, &Sight::default(), &[1000.0]);
    assert_eq!(
        get(&mut w, c, HEALTH, CURRENT),
        53.0,
        "6000 ms at once: one step, 3000 kept"
    );
    frames(&mut w, &Sight::default(), &[1000.0]);
    assert_eq!(
        get(&mut w, c, HEALTH, CURRENT),
        56.0,
        "the 3000 kept and 1000: the next step"
    );
}

/// In a cutscene, the properties shall never regenerate. [`World_Update` 0x0064B010 (the hold byte's `JNZ` at
/// 0x0064B027), `CCCreature::Update` 0x006BE4B0]
#[test]
fn nothing_regenerates_in_a_cutscene() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    rates(&mut w, c);
    frames(&mut w, &Sight::default(), &[16.0]);
    w.switch_mode_at_once(GameMode::Cutscene, true);
    frames(&mut w, &Sight::default(), &[6001.0, 6001.0]);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 50.0);
    w.switch_mode_at_once(GameMode::Explore, true);
    frames(&mut w, &Sight::default(), &[3001.0]);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 53.0, "after it, a step");
}
