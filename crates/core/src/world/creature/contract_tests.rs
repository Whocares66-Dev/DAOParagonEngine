//! The creature's contract, asked at its boundary: the eleven properties of the area's page (the creature proper as the
//! exe has it, GOG 1.05: its numbers, its life and death, its corpse, its senses, its update and its combat state), each
//! in the page's order. A test writes a creature's numbers as a script does (`SetCreatureProperty`, `UpdateCreatureProperty`
//! and the other script commands), runs whole frames of the world's update as `World_Update` (0x0064B010) runs them
//! ([`crate::frame::update_creatures`], the host's rooms and sight a test's), and reads what a script, the creature's
//! event queue or a save is given. None reads a mechanism's internals.
//!
//! Every property here is exact: each result is an integer, a sum of small integers held in a float, an order, or a test
//! of a threshold.

use crate::frame::{CreatureHost, update_creatures};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ENGINE_SET_IMMORTAL, GET_ATTACK_TARGET, GET_COMBAT_STATE, GET_CREATURE_BODY_BAG, GET_CREATURE_PROPERTY, IS_DEAD,
    IS_PERCEIVING, IS_PLOT, SET_COMBAT_STATE, SET_CREATURE_PROPERTY, SET_GROUP_HOSTILITY, SET_GROUP_ID, SET_MAX_HEALTH,
    SET_PLOT, SPAWN_BODY_BAG,
};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{self, Float as F, Int as I, Object as O};
use crate::test_support::{call, events};
use crate::world::World;
use crate::world::properties::definitions::{Row, Rows};
use crate::world::properties::property::Kind;
use crate::world::state::object::ObjectType;

/// properties.gda's ids these tests use: the six attributes, health, mana or stamina, the attack (EngineLink 1), the
/// defence-like simple property (EngineLink 2), and the regeneration rates of health and mana out of combat and in it.
const STR: i32 = 1;
const DEX: i32 = 2;
const CON: i32 = 6;
const HEALTH: i32 = crate::game::combat::HEALTH;
const MANA: i32 = crate::game::combat::MANA_STAMINA;
const ATTACK: i32 = 9;
const SIMPLE_LINKED: i32 = 16;
const HEALTH_REGEN: i32 = 14;
const HEALTH_REGEN_COMBAT: i32 = 28;
const MANA_REGEN: i32 = 29;
const MANA_REGEN_COMBAT: i32 = 30;
/// An id properties.gda has no row for.
const NO_ROW: i32 = 99;
/// The engine links of the attack (`Formula_Attack` 0x0079CB30), defence (`Formula_Defense` 0x0079CC90), health
/// (`Formula_Health` 0x0079CEA0) and mana or stamina (`Formula_ManaStamina` 0x0079CF50).
const LINK_ATTACK: i32 = 1;
const LINK_DEFENSE: i32 = 2;
const LINK_HEALTH: i32 = 6;
const LINK_MANA: i32 = 7;
/// The attributes' limits in these rows.
const ATTRIBUTE_MAX: f32 = 100.0;
/// The events a creature's script is told: PERCEPTION_APPEAR, PERCEPTION_DISAPPEAR, MANA_STAM_DEPLETED.
const APPEAR: i32 = 25;
const DISAPPEAR: i32 = 26;
const MANA_STAM_DEPLETED: i32 = 64;

/// The value kinds a script names (script.ldf's `PROPERTY_VALUE_TOTAL`, `_BASE`, `_CURRENT`, `_MODIFIER`).
const TOTAL: i32 = 1;
const BASE: i32 = 2;
const CURRENT: i32 = 3;
const MODIFIER: i32 = 4;

/// The rows a test's properties.gda has.
fn rows() -> Rows {
    let row = |kind, min, max, link, regen, regen_combat| Row {
        kind,
        min,
        max,
        link,
        regen,
        regen_combat,
    };
    let mut rows: Rows = (1..=6)
        .map(|id| (id, row(Kind::Attribute, 0.0, ATTRIBUTE_MAX, 0, 0, 0)))
        .collect();
    rows.insert(
        HEALTH,
        row(
            Kind::Depletable,
            0.0,
            1000.0,
            LINK_HEALTH,
            HEALTH_REGEN,
            HEALTH_REGEN_COMBAT,
        ),
    );
    rows.insert(
        MANA,
        row(Kind::Depletable, 0.0, 1000.0, LINK_MANA, MANA_REGEN, MANA_REGEN_COMBAT),
    );
    rows.insert(ATTACK, row(Kind::Attribute, -100.0, 100.0, LINK_ATTACK, 0, 0));
    rows.insert(SIMPLE_LINKED, row(Kind::Simple, -100.0, 100.0, LINK_DEFENSE, 0, 0));
    for rate in [HEALTH_REGEN, HEALTH_REGEN_COMBAT, MANA_REGEN, MANA_REGEN_COMBAT] {
        rows.insert(rate, row(Kind::Attribute, -100.0, 100.0, 0, 0, 0));
    }
    rows
}

/// A world whose hero stands in its area (inactive: it perceives and is perceived by none), with [`rows`] read and the
/// time slice's clock still.
fn world() -> (World, u32) {
    let (mut w, area) = crate::test_support::world();
    w.slice.set_clock(|| 0);
    w.set_property_rows(rows());
    (w, area)
}

/// An active creature of `group` at `at`, updated at AI level 1, alive: health 50 of 100 and mana 20 of 100, as scripts
/// write them.
fn creature(w: &mut World, area: u32, group: i32, at: Vec3) -> u32 {
    let c = crate::test_support::creature(w, area, group, at);
    w.get_mut(c).unwrap().active = true;
    crate::ai::ai_level::store_ai_level(w, c, 1);
    for (p, kind, v) in [
        (HEALTH, BASE, 100.0),
        (HEALTH, CURRENT, 50.0),
        (MANA, BASE, 100.0),
        (MANA, CURRENT, 20.0),
    ] {
        set(w, c, p, kind, v);
    }
    w.look_at_switches.clear();
    w.death_notices.clear();
    c
}

/// `GetCreatureProperty(c, p, kind)`.
fn get(w: &mut World, c: u32, p: i32, kind: i32) -> f32 {
    match call(w, c, GET_CREATURE_PROPERTY, &[O(c), I(p), I(kind)])[..] {
        [F(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

/// `SetCreatureProperty(c, p, value, kind)`.
fn set(w: &mut World, c: u32, p: i32, kind: i32, value: f32) {
    call(w, c, SET_CREATURE_PROPERTY, &[O(c), I(p), F(value), I(kind)]);
}

/// A script command's one int answer.
fn int(w: &mut World, caller: u32, command: u16, args: &[Value]) -> i32 {
    match call(w, caller, command, args)[..] {
        [I(v)] => v,
        ref other => panic!("{other:?}"),
    }
}

fn is_dead(w: &mut World, c: u32) -> bool {
    int(w, c, IS_DEAD, &[O(c)]) != 0
}

fn perceives(w: &mut World, a: u32, b: u32) -> bool {
    int(w, a, IS_PERCEIVING, &[O(a), O(b)]) != 0
}

/// The death effects a creature holds.
fn death_effects(w: &World, c: u32) -> usize {
    w.get(c).map_or(0, |o| {
        o.effects
            .valid()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
            .count()
    })
}

/// The host's rooms and sight as a test gives them: every room sees every other but the pairs in `unseen_rooms`, every
/// segment is clear but the pairs in `blind`.
#[derive(Default)]
struct Sight {
    blind: Vec<(u32, u32)>,
    unseen_rooms: Vec<(u32, u32)>,
}

impl CreatureHost for Sight {
    fn views(&self, _: &World, a: u32, b: u32) -> bool {
        !self.unseen_rooms.contains(&(a, b))
    }
    fn sees(&self, _: &World, a: u32, b: u32) -> bool {
        !self.blind.contains(&(a, b))
    }
}

/// Whole frames of the world's update, one of each of `ms`, the commands' step recorded: who stepped, in order.
fn frames(w: &mut World, host: &dyn CreatureHost, ms: &[f32]) -> Vec<u32> {
    let mut stepped = Vec::new();
    for &ms in ms {
        let mut f = Functions::new(w);
        update_creatures(&mut f, ms, false, host, &mut |_, id| stepped.push(id));
    }
    stepped
}

/// The events queued to `to`: (kind, object 0, ints), in the order queued.
fn told(w: &mut World, to: u32) -> Vec<(i32, u32, Vec<i32>)> {
    events(w)
        .into_iter()
        .filter(|e| e.0 == to)
        .map(|(_, kind, object, ints)| (kind, object, ints))
        .collect()
}

/// 1. A property's TOTAL is its base, its modifier (none for a simple one) and its engine link's share of the attributes'
///    totals as they are at the read, held between its row's limits; BASE and MODIFIER are as stored; CURRENT is a
///    depletable's stored current and -1 for any other kind; an id the creature has no property for reads 0 and takes no
///    write (`CreaturePropertyAttribute::GetTotal` 0x0079C760, `CreaturePropertySimple::GetTotal` 0x0079C6D0,
///    `DerivedFunctionality::Evaluate` 0x0079C5B0, `CreatureProperty::GetCurrent` 0x00795940, `CreatureProperties::GetTotal`
///    0x006435C0, `SetCurrent` 0x0066C960).
#[test]
fn a_propertys_total_is_its_parts_held_between_its_limits() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, STR, BASE, 14.0);
    set(&mut w, c, STR, MODIFIER, 2.0);
    assert_eq!(get(&mut w, c, STR, TOTAL), 16.0, "an attribute: base and modifier");
    assert_eq!((get(&mut w, c, STR, BASE), get(&mut w, c, STR, MODIFIER)), (14.0, 2.0));

    // The attack's link: max(0, (STR - 10) / 2) + max(0, (DEX - 10) / 2), from the totals as they are at the read.
    set(&mut w, c, ATTACK, BASE, 1.0);
    set(&mut w, c, ATTACK, MODIFIER, 1.0);
    assert_eq!(get(&mut w, c, ATTACK, TOTAL), 1.0 + 1.0 + 3.0);
    set(&mut w, c, STR, MODIFIER, 6.0);
    assert_eq!(
        get(&mut w, c, ATTACK, TOTAL),
        1.0 + 1.0 + 5.0,
        "worked out again at the read, nothing stored"
    );

    // A simple property has no modifier: its write is not kept, its total is its base and its link's share.
    set(&mut w, c, DEX, BASE, 13.0);
    set(&mut w, c, SIMPLE_LINKED, BASE, 2.0);
    set(&mut w, c, SIMPLE_LINKED, MODIFIER, 5.0);
    assert_eq!(get(&mut w, c, SIMPLE_LINKED, MODIFIER), 0.0);
    assert_eq!(get(&mut w, c, SIMPLE_LINKED, TOTAL), 2.0 + 3.0);

    // Held between the row's limits.
    set(&mut w, c, STR, BASE, 200.0);
    assert_eq!(get(&mut w, c, STR, TOTAL), ATTRIBUTE_MAX);

    // CURRENT: a depletable's stored current, -1 for any other kind.
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 50.0);
    assert_eq!(get(&mut w, c, STR, CURRENT), -1.0);
    assert_eq!(get(&mut w, c, SIMPLE_LINKED, CURRENT), -1.0);

    // No such property: every kind reads 0 and a write changes nothing.
    for kind in [TOTAL, BASE, CURRENT, MODIFIER] {
        set(&mut w, c, NO_ROW, kind, 9.0);
    }
    for kind in [TOTAL, BASE, CURRENT, MODIFIER] {
        assert_eq!(get(&mut w, c, NO_ROW, kind), 0.0, "kind {kind}");
    }
}

/// 2. After a write to a depletable's current, base or modifier, its current is within [its minimum, its total]: a lowered
///    total pulls it down, a raised total does not lift it, and a total moved only through an attribute leaves it alone
///    until the depletable's next write. The minimum is 0, and 1 for health while the creature is immortal
///    (`CreaturePropertyDepletable::SetCurrent` 0x0079C8D0, `SetBase` 0x0079C860, `SetModifier` 0x0079C890,
///    `ForScript_Engine_SetImmortal` 0x006AD130).
#[test]
fn a_depletables_current_stays_between_its_minimum_and_its_total() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, HEALTH, BASE, 80.0);
    set(&mut w, c, HEALTH, CURRENT, 80.0);
    set(&mut w, c, HEALTH, BASE, 50.0);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 50.0, "a lowered base pulls it down");
    set(&mut w, c, HEALTH, BASE, 90.0);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 50.0, "a raised base does not lift it");
    set(&mut w, c, HEALTH, MODIFIER, -45.0);
    assert_eq!(
        get(&mut w, c, HEALTH, CURRENT),
        45.0,
        "a lowered modifier pulls it down"
    );
    set(&mut w, c, HEALTH, MODIFIER, 0.0);
    assert_eq!(
        get(&mut w, c, HEALTH, CURRENT),
        45.0,
        "a raised modifier does not lift it"
    );
    set(&mut w, c, HEALTH, CURRENT, 500.0);
    assert_eq!(
        get(&mut w, c, HEALTH, CURRENT),
        90.0,
        "a write past the total is held at it"
    );

    // Constitution's link: (CON - 10) * 5 joins the total; lowered again, the current stands above the total until the
    // next write to health.
    set(&mut w, c, CON, BASE, 20.0);
    set(&mut w, c, HEALTH, CURRENT, 140.0);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 140.0);
    set(&mut w, c, CON, BASE, 10.0);
    assert_eq!(get(&mut w, c, HEALTH, TOTAL), 90.0);
    assert_eq!(
        get(&mut w, c, HEALTH, CURRENT),
        140.0,
        "an attribute's change does not touch it"
    );
    set(&mut w, c, HEALTH, MODIFIER, 0.0);
    assert_eq!(get(&mut w, c, HEALTH, CURRENT), 90.0, "the next write to health does");

    // The minimum: 0, and 1 for an immortal creature's health.
    set(&mut w, c, MANA, CURRENT, -5.0);
    assert_eq!(get(&mut w, c, MANA, CURRENT), 0.0);
    let immortal = creature(&mut w, area, 0, Vec3::ZERO);
    call(&mut w, immortal, ENGINE_SET_IMMORTAL, &[O(immortal), I(1)]);
    set(&mut w, immortal, HEALTH, CURRENT, -5.0);
    assert_eq!(get(&mut w, immortal, HEALTH, CURRENT), 1.0);
    assert!(!is_dead(&mut w, immortal));
}

/// 3a. A notified write that takes health, truncated to an int, from above 0 to 0 or below kills at once: IsDead is true,
///     the perceived set is empty with no DISAPPEAR raised, and a death effect is applied (`OnHealthChanged` 0x006BC4B0,
///     `IsDead` 0x006A3660, `ForScript_ClearPerceptionList` 0x006B8D20). Scripts always pass the writer's flag
///     (`SetCreatureProperty` 0x00669890).
#[test]
fn health_written_to_zero_kills_at_once() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let seen = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(perceives(&mut w, c, seen), "fixture: it perceives the other");
    told(&mut w, c);
    // 0.5 is 0 as an int: a death.
    set(&mut w, c, HEALTH, CURRENT, 0.5);
    assert!(is_dead(&mut w, c));
    assert!(!perceives(&mut w, c, seen));
    assert!(told(&mut w, c).iter().all(|e| e.0 != DISAPPEAR), "no DISAPPEAR");
    assert_eq!(death_effects(&w, c), 1);
}

/// 3b. The death effect needs the writer's flag and a creature that is not immortal: an engine write with no flag
///     (`Functions::update_property`, the effects' caller) and a creature whose current command is a deathblow
///     (`IsImmortal` 0x006A3750) die with none (0x006BC4F7, 0x006BC503).
#[test]
fn the_death_effect_needs_the_writers_flag_and_a_mortal_creature() {
    let (mut w, area) = world();
    let unflagged = creature(&mut w, area, 0, Vec3::ZERO);
    Functions::new(&mut w).update_property(unflagged, HEALTH, crate::world::properties::CURRENT, -50.0);
    assert!(is_dead(&mut w, unflagged));
    assert_eq!(death_effects(&w, unflagged), 0, "no flag");

    let dealt = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(dealt).unwrap().current = Some(crate::game::commands::CommandData {
        kind: crate::game::commands::DEATHBLOW,
        ..Default::default()
    });
    set(&mut w, dealt, HEALTH, CURRENT, 0.0);
    assert!(is_dead(&mut w, dealt));
    assert_eq!(death_effects(&w, dealt), 0, "a deathblow under way: immortal");
}

/// 3c. The reverse crossing revives: the commands cleared (the hard clear keeps the death's own static command), the death
///     effects removed, the decay time 0 and the spawn-dead local put back to 0 (`OnHealthChanged` 0x006BC4B0, 0x006BC586
///     on).
#[test]
fn health_written_above_zero_revives() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    assert_eq!(death_effects(&w, c), 1, "fixture: dead");
    let o = w.get_mut(c).unwrap();
    o.commands.push_back(crate::game::commands::CommandData::default());
    o.creature.decay.dead_ms = 4000.0;
    o.locals.set_int(crate::game::effects::death::SPAWN_DEAD, 1);
    set(&mut w, c, HEALTH, CURRENT, 20.0);
    assert!(!is_dead(&mut w, c));
    let o = w.get(c).unwrap();
    assert!(
        o.commands.iter().all(|c| c.is_static),
        "the commands cleared, the static death's kept"
    );
    assert_eq!(death_effects(&w, c), 0, "the death effects removed");
    assert_eq!(o.creature.decay.dead_ms, 0.0, "the decay time back to 0");
    assert_eq!(o.locals.ints.get(crate::game::effects::death::SPAWN_DEAD), Some(&0));
}

/// 3d. While a simulated death is on, a crossing either way runs neither hook (`HasSimulateDeath` 0x0079FD80 at 0x006BC54D
///     and 0x006BC644): the host is told no death and no revival.
#[test]
fn a_simulated_death_runs_neither_hook() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        id: 900,
        kind: crate::game::effects::death::TYPE_SIMULATE_DEATH,
        ..Default::default()
    });
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    assert!(is_dead(&mut w, c));
    assert!(w.death_notices.is_empty(), "no death hook");
    set(&mut w, c, HEALTH, CURRENT, 20.0);
    assert!(!is_dead(&mut w, c));
    assert!(w.look_at_switches.is_empty(), "no revive hook");
}

/// 3e. A write through `SetHealth` (the creature's slot 75, 0x006AB5B0, which the scripts' SetMaxHealth 0x0065A330 calls)
///     tells no one: health 0 by number, no death effect, the perceived set kept.
#[test]
fn set_health_tells_no_one() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let seen = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    call(&mut w, c, SET_MAX_HEALTH, &[O(c), I(0)]);
    assert!(is_dead(&mut w, c), "dead by the number");
    assert_eq!(death_effects(&w, c), 0);
    assert!(perceives(&mut w, c, seen));
}

/// 4. A living creature of combatant type 0 that is no statue regenerates once for every period of its own update time
///    strictly past (3000 ms, 2000 while its combat state is exactly 1): each depletable gains its rate property's total,
///    held within its limits. At 0 health nothing gains; a plot creature's health holds; a rate id of 0 or less adds
///    nothing (`CCCreatureStats::UpdateRegeneration` 0x0071B0E0, `CreaturePropertyDepletable::Regenerate` 0x0079CAD0,
///    `ForScript_SetPlot` 0x006AD1A0).
#[test]
fn a_creature_regenerates_each_period_of_its_update_time() {
    struct Case {
        name: &'static str,
        combat_state: i32,
        health: f32,
        plot: bool,
        mana_rates: Option<(i32, i32)>,
        ms: f32,
        /// Health and mana after the frames.
        after: (f32, f32),
    }
    let base = Case {
        name: "",
        combat_state: 0,
        health: 50.0,
        plot: false,
        mana_rates: None,
        ms: 3001.0,
        after: (53.0, 24.0),
    };
    let cases = [
        Case {
            name: "out of combat, strictly past 3000 ms: one step",
            ..base
        },
        Case {
            name: "at 3000 ms exactly: none",
            ms: 3000.0,
            after: (50.0, 20.0),
            ..base
        },
        Case {
            name: "combat state 1: every 2000 ms, the combat rates",
            combat_state: 1,
            ms: 2001.0,
            after: (55.0, 26.0),
            ..base
        },
        Case {
            name: "combat state 2 is not in combat: 3000 ms",
            combat_state: 2,
            ms: 2001.0,
            after: (50.0, 20.0),
            ..base
        },
        Case {
            name: "two periods past: two steps",
            ms: 6001.0,
            after: (56.0, 28.0),
            ..base
        },
        Case {
            name: "a plot creature's health holds, its mana does not",
            plot: true,
            after: (50.0, 24.0),
            ..base
        },
        Case {
            name: "rate ids of 0 and below add nothing",
            mana_rates: Some((0, -1)),
            after: (53.0, 20.0),
            ..base
        },
        Case {
            name: "past the total: held at it",
            health: 99.0,
            after: (100.0, 24.0),
            ..base
        },
    ];
    for case in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for (rate, total) in [
            (HEALTH_REGEN, 3.0),
            (HEALTH_REGEN_COMBAT, 5.0),
            (MANA_REGEN, 4.0),
            (MANA_REGEN_COMBAT, 6.0),
        ] {
            set(&mut w, c, rate, BASE, total);
        }
        set(&mut w, c, HEALTH, CURRENT, case.health);
        if case.combat_state != 0 {
            call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(case.combat_state)]);
        }
        if case.plot {
            call(&mut w, c, SET_PLOT, &[O(c), I(1)]);
        }
        if let Some((rate, combat)) = case.mana_rates {
            let saved = crate::world::properties::property::SavedProperty {
                index: MANA,
                base: w.property(c, MANA, crate::world::properties::BASE),
                modifier: w.property(c, MANA, crate::world::properties::MODIFIER),
                current: Some(w.property(c, MANA, crate::world::properties::CURRENT)),
                regen: Some(rate),
                combat_regen: Some(combat),
            };
            crate::world::properties::save::load(&mut w, c, &[saved], &[], &[]);
        }
        frames(&mut w, &Sight::default(), &[16.0, case.ms]);
        let after = (get(&mut w, c, HEALTH, CURRENT), get(&mut w, c, MANA, CURRENT));
        assert_eq!(after, case.after, "{}", case.name);
    }

    // At 0 health, nothing gains, mana included.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, MANA_REGEN, BASE, 4.0);
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    frames(&mut w, &Sight::default(), &[16.0, 3001.0]);
    assert_eq!(get(&mut w, c, MANA, CURRENT), 20.0, "dead: no regeneration");
}

/// 4b. Mana or stamina taken from above 0 to 0 or below, by a notified write or by a regeneration step, queues
///     MANA_STAM_DEPLETED to the creature (`OnManaStaminaChanged` 0x006AFB90).
#[test]
fn mana_run_out_tells_the_creature() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, MANA, CURRENT, 0.0);
    assert!(
        told(&mut w, c).iter().any(|e| e.0 == MANA_STAM_DEPLETED),
        "a script's write"
    );
    set(&mut w, c, MANA, CURRENT, 5.0);
    set(&mut w, c, MANA_REGEN, BASE, -10.0);
    told(&mut w, c);
    frames(&mut w, &Sight::default(), &[16.0, 3001.0]);
    assert_eq!(get(&mut w, c, MANA, CURRENT), 0.0);
    assert!(
        told(&mut w, c).iter().any(|e| e.0 == MANA_STAM_DEPLETED),
        "a regeneration step"
    );
}

/// 5. A creature of the perceiver's area within its perception range, not yet perceived: a non-hostile is added with no
///    sight test; a hostile only with its room connected and the segment clear; a hostile in stealth never. On an add,
///    PERCEPTION_APPEAR is queued to the perceiver (object 0 the perceived, int 0 hostile, int 1 its stealth), and the set
///    holds the id as the event waits (`FindPerceptionNewcomers` 0x006B8540, `AddPerceived` 0x006B3240,
///    `SendPerceptionAppear` 0x006AFCF0).
#[test]
fn a_creature_in_range_is_perceived_as_the_rules_say() {
    struct Case {
        name: &'static str,
        group: i32,
        stealth: bool,
        blind: bool,
        at: f32,
        /// Added, and the APPEAR's ints when one is told.
        added: bool,
        appear: Option<[i32; 4]>,
    }
    let cases = [
        Case {
            name: "a friend in range, out of sight",
            group: 0,
            stealth: false,
            blind: true,
            at: 5.0,
            added: true,
            appear: Some([0, 0, 0, 0]),
        },
        Case {
            name: "a hostile in range, in sight",
            group: 1,
            stealth: false,
            blind: false,
            at: 5.0,
            added: true,
            appear: Some([1, 0, 0, 0]),
        },
        Case {
            name: "a hostile in range, out of sight",
            group: 1,
            stealth: false,
            blind: true,
            at: 5.0,
            added: false,
            appear: None,
        },
        Case {
            name: "a hostile in stealth, in sight",
            group: 1,
            stealth: true,
            blind: false,
            at: 5.0,
            added: false,
            appear: Some([1, 1, 0, 0]),
        },
        Case {
            name: "a friend past the range",
            group: 0,
            stealth: false,
            blind: false,
            at: 15.0,
            added: false,
            appear: None,
        },
    ];
    for case in cases {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, case.group, Vec3::new(case.at, 0.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.set_range(10.0);
        if case.stealth {
            w.get_mut(other).unwrap().state.insert("stealth", 1);
        }
        let sight = Sight {
            blind: if case.blind { vec![(me, other)] } else { Vec::new() },
            ..Sight::default()
        };
        frames(&mut w, &sight, &[16.0]);
        assert_eq!(perceives(&mut w, me, other), case.added, "{}", case.name);
        let appear: Vec<[i32; 4]> = told(&mut w, me)
            .into_iter()
            .filter(|e| e.0 == APPEAR && e.1 == other)
            .map(|e| <[i32; 4]>::try_from(e.2).unwrap())
            .collect();
        assert_eq!(appear, case.appear.into_iter().collect::<Vec<_>>(), "{}", case.name);
    }
}

/// 6. A perceived creature that is destroyed, in another area, in a room the perceiver's does not see, dead, inactive,
///    60 m or more away on the ground, or hostile and in stealth is lost at the perceiver's next update: DISAPPEAR is queued
///    and the id is gone. Range and sight are no tests for staying. Neither event is raised where the other's combatant
///    type is 1 and it is no active party member (`UpdatePerception` 0x006B89B0, `IsStillPerceived` 0x006A8D60).
#[test]
fn a_perceived_creature_is_lost_only_as_the_rules_say() {
    type Change = fn(&mut World, &mut Sight, u32, u32);
    let cases: [(&str, Change, bool); 9] = [
        (
            "destroyed",
            |w, _, _, b| {
                w.destroy(b);
            },
            true,
        ),
        (
            "in another area",
            |w, _, _, b| {
                let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
                w.put_in_area(b, elsewhere);
            },
            true,
        ),
        ("in a room not seen", |_, s, a, b| s.unseen_rooms.push((a, b)), true),
        ("dead", |w, _, _, b| set(w, b, HEALTH, CURRENT, 0.0), true),
        ("inactive", |w, _, _, b| w.get_mut(b).unwrap().active = false, true),
        (
            "60 m away on the ground",
            |w, _, _, b| w.get_mut(b).unwrap().position = Vec3::new(60.0, 0.0, 0.0),
            true,
        ),
        (
            "hostile and in stealth",
            |w, _, _, b| {
                call(w, b, SET_GROUP_ID, &[O(b), I(1)]);
                w.get_mut(b).unwrap().state.insert("stealth", 1);
            },
            true,
        ),
        (
            "under 60 m on the ground, high above, past the range and out of sight",
            |w, s, a, b| {
                w.get_mut(b).unwrap().position = Vec3::new(59.0, 0.0, 100.0);
                s.blind.push((a, b));
            },
            false,
        ),
        (
            "a friend in stealth",
            |w, _, _, b| _ = w.get_mut(b).unwrap().state.insert("stealth", 1),
            false,
        ),
    ];
    for (name, change, lost) in cases {
        let (mut w, area) = world();
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        w.get_mut(me).unwrap().creature.perception.set_range(10.0);
        let mut sight = Sight::default();
        frames(&mut w, &sight, &[16.0]);
        assert!(perceives(&mut w, me, other), "fixture: {name}");
        told(&mut w, me);
        change(&mut w, &mut sight, me, other);
        frames(&mut w, &sight, &[16.0]);
        assert_eq!(!perceives(&mut w, me, other), lost, "{name}");
        let disappeared = told(&mut w, me).iter().any(|e| e.0 == DISAPPEAR && e.1 == other);
        assert_eq!(disappeared, lost, "{name}");
    }

    // A non-combatant outside the party is added and lost with neither event.
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    w.get_mut(other).unwrap().state.insert("combatant", 1);
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(perceives(&mut w, me, other));
    w.get_mut(other).unwrap().active = false;
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(!perceives(&mut w, me, other));
    assert!(told(&mut w, me).iter().all(|e| e.1 != other), "no APPEAR, no DISAPPEAR");

    // A dead perceiver's set stays as its death left it.
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, me, HEALTH, CURRENT, 0.0);
    creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0, 16.0]);
    assert!(w.get(me).unwrap().creature.perception.perceived().next().is_none());
}

/// 7. A change of group or of group hostility that changes how a perceiver stands to a creature it perceives is told at
///    the perceiver's next update: APPEAR again with int 2 = 1, before the lost are let go (`OnGroupChanged` 0x006B8250,
///    `QueuePerceivedOfGroup` 0x006B8470, `UpdatePerception` 0x006B89B0).
#[test]
fn a_change_of_hostility_is_told_again_before_the_lost() {
    // SetGroupHostility between the perceiver's group and the other's, and the other dies in the same frame.
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 2, Vec3::new(5.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    assert!(perceives(&mut w, me, other), "fixture");
    told(&mut w, me);
    call(&mut w, me, SET_GROUP_HOSTILITY, &[I(0), I(2), I(1)]);
    set(&mut w, other, HEALTH, CURRENT, 0.0);
    frames(&mut w, &Sight::default(), &[16.0]);
    let kinds: Vec<(i32, i32)> = told(&mut w, me)
        .into_iter()
        .filter(|e| e.1 == other)
        .map(|e| (e.0, e.2.get(2).copied().unwrap_or(0)))
        .collect();
    assert_eq!(kinds, [(APPEAR, 1), (DISAPPEAR, 0)]);

    // SetGroupId of the perceived.
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let other = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    told(&mut w, me);
    call(&mut w, me, SET_GROUP_ID, &[O(other), I(1)]);
    frames(&mut w, &Sight::default(), &[16.0]);
    let again: Vec<Vec<i32>> = told(&mut w, me)
        .into_iter()
        .filter(|e| e.0 == APPEAR && e.1 == other)
        .map(|e| e.2)
        .collect();
    assert_eq!(again, [vec![1, 0, 1, 0]]);
}

/// 8. An active creature's world update runs its parts in its fixed order, each with its own update time: a non-zero
///    combatant type skips perception through regeneration, a statue the threat table through regeneration, and both still
///    beat and step their commands (`CCCreature::Update` 0x006BE4B0).
#[test]
fn the_world_update_runs_the_parts_a_creature_has() {
    // (combatant type, statue) -> (perceives, regenerates)
    let cases = [
        ("a combatant", 0, false, true, true),
        ("a statue", 0, true, true, false),
        ("a non-combatant", 1, false, false, false),
    ];
    for (name, combatant, statue, perceives_, regenerates) in cases {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let friend = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
        set(&mut w, c, HEALTH_REGEN, BASE, 3.0);
        let o = w.get_mut(c).unwrap();
        o.state.insert("combatant", combatant);
        o.state.insert("statue", i32::from(statue));
        o.creature.heartbeat = Some(1.0);
        let stepped = frames(&mut w, &Sight::default(), &[16.0, 3001.0]);
        assert_eq!(perceives(&mut w, c, friend), perceives_, "{name}");
        assert_eq!(get(&mut w, c, HEALTH, CURRENT) > 50.0, regenerates, "{name}");
        let beat = told(&mut w, c)
            .iter()
            .any(|e| e.0 == crate::game::creature_update::HEARTBEAT2);
        assert!(beat, "{name}: it beats");
        assert_eq!(
            stepped.iter().filter(|&&id| id == c).count(),
            2,
            "{name}: it steps each frame"
        );
    }
}

/// 9. SetCombatState with a new value: GetCombatState answers it, and the enter (1) or the leave (any other) has run before
///    the command returns, its command queued, the leave's with the attack target cleared; the stored value again does
///    nothing (`SetCombatState` 0x006AE0A0, `EnterCombat` 0x006ABA40, `LeaveCombat` 0x006ABBF0).
#[test]
fn a_combat_state_change_enters_or_leaves_inside_the_call() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().state.insert("humanoid", 1);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!(int(&mut w, c, GET_COMBAT_STATE, &[O(c)]), 1);
    assert_eq!(
        w.get(c).unwrap().commands.len(),
        1,
        "the enter's draw queued in the call"
    );
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    assert_eq!(w.get(c).unwrap().commands.len(), 1, "the same value: nothing");
    w.get_mut(c).unwrap().creature.combat.set_attack_target(Some(c));
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(0)]);
    assert_eq!(int(&mut w, c, GET_COMBAT_STATE, &[O(c)]), 0);
    assert_eq!(call(&mut w, c, GET_ATTACK_TARGET, &[O(c)]), [O(OBJECT_INVALID)]);
}

/// 9b. The leave's sheathe is queued before SetCombatState returns (`LeaveCombat` 0x006ABBF0, command 39 with int 0 = 0).
#[test]
#[ignore = "closed by queueing LeaveCombat's command inside the call: the command is carry_out's (the chain's), which files the leave for the host's turn"]
fn the_leave_queues_its_sheathe_inside_the_call() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().state.insert("humanoid", 1);
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Main);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(1)]);
    w.get_mut(c).unwrap().commands.clear();
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(0)]);
    assert_eq!(w.get(c).unwrap().commands.len(), 1);
}

/// 10. SpawnBodyBag on a dead creature with something to loot (or forced) makes a hidden, plot, interactive, empty bag at
///     the creature's place, which GetCreatureBodyBag answers, and gives the creature its interactive marker; on a living
///     creature or one with nothing to loot, unforced, nothing is made. The bag emptied, the creature is no longer
///     interactive and its corpse begins to fade; the corpse decayed unlooted, its droppable items are in the bag and the
///     bag is shown where it lay (`ForScript_SpawnBodyBag` 0x006A91E0, `GETCREATUREBODYBAG` 0x0065F3D0,
///     `HandleEmptiedBodyBag` 0x006A93F0, `DecayCorpse` 0x006B98E0, `MoveLootToBag` 0x006B9620).
#[test]
fn a_corpses_body_bag_is_made_filled_and_shown_as_the_rules_say() {
    let bag_of = |w: &mut World, c: u32| match call(w, c, GET_CREATURE_BODY_BAG, &[O(c)])[..] {
        [O(b)] => b,
        ref other => panic!("{other:?}"),
    };
    let (mut w, area) = world();
    let at = Vec3::new(3.0, 4.0, 0.0);
    let c = creature(&mut w, area, 0, at);
    w.set_money(c, 30);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    assert_eq!(bag_of(&mut w, c), OBJECT_INVALID, "alive, unforced: none");
    let empty = creature(&mut w, area, 0, at);
    set(&mut w, empty, HEALTH, CURRENT, 0.0);
    call(&mut w, empty, SPAWN_BODY_BAG, &[O(empty), I(0)]);
    assert_eq!(bag_of(&mut w, empty), OBJECT_INVALID, "dead with nothing: none");
    call(&mut w, empty, SPAWN_BODY_BAG, &[O(empty), I(1)]);
    assert_ne!(bag_of(&mut w, empty), OBJECT_INVALID, "forced: one");

    set(&mut w, c, HEALTH, CURRENT, 0.0);
    let loot = crate::game::combat::tests::item(&mut w, c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let bag = bag_of(&mut w, c);
    let b = w.get(bag).expect("a bag");
    assert_eq!((b.kind, b.position), (ObjectType::Placeable, at));
    assert!(w.backpack(bag).is_empty(), "still empty");
    assert_eq!(int(&mut w, c, IS_PLOT, &[O(bag)]), 1);
    assert_eq!(w.get(bag).unwrap().state.get("interactive"), Some(&1));
    assert!(
        crate::game::effects::shimmer::has_marker(&w, c),
        "the creature's marker"
    );

    // Decayed unlooted: the loot in the bag, the bag shown where the corpse lay.
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        duration_type: crate::game::effects::DURATION_DEATH,
        engine: crate::game::effects::Arguments {
            flags: vec![0, 0, 0, 1],
            ..crate::game::effects::Arguments::default()
        },
        ..Default::default()
    });
    let mut f = Functions::new(&mut w);
    for _ in 0..61 {
        f.world.now += 1.0;
        crate::game::combat::decay::decay_corpses(&mut f, 1.0);
        f.world.destroy_due();
    }
    assert!(w.get(c).is_none(), "the corpse decayed");
    assert!(w.backpack(bag).contains(&loot));
    let b = w.get(bag).unwrap();
    assert_eq!(
        b.state
            .get(crate::world::objects::placeables::IS_BODY_BAG)
            .copied()
            .unwrap_or(0),
        0,
        "shown"
    );
    assert_eq!((b.position.x, b.position.y), (at.x, at.y));

    // A bag emptied: the creature no longer interactive, its fade begun at once.
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    w.get_mut(c).unwrap().effects.push(crate::game::effects::EffectData {
        duration_type: crate::game::effects::DURATION_DEATH,
        engine: crate::game::effects::Arguments {
            flags: vec![0, 0, 0, 1],
            ..crate::game::effects::Arguments::default()
        },
        ..Default::default()
    });
    set(&mut w, c, HEALTH, CURRENT, 0.0);
    crate::game::combat::tests::item(&mut w, c, true);
    call(&mut w, c, SPAWN_BODY_BAG, &[O(c), I(0)]);
    let bag = bag_of(&mut w, c);
    // The body bag template's "nothing may be added" (+0x618), which a bag's emptying asks.
    w.get_mut(bag)
        .unwrap()
        .state
        .insert(crate::game::items::loot::CANNOT_ADD, 1);
    let mut f = Functions::new(&mut w);
    crate::game::items::loot::fill_body_bag(&mut f, bag);
    let taken: Vec<u32> = f.world.backpack(bag).to_vec();
    for item in taken {
        f.world.destroy(item);
    }
    f.emptied(bag);
    crate::game::combat::decay::decay_corpses(&mut f, 0.1);
    assert_eq!(w.get(c).unwrap().state.get("interactive").copied().unwrap_or(0), 0);
    assert!(!crate::game::effects::shimmer::has_marker(&w, c));
    assert!(w.get(c).unwrap().creature.decay.fade.is_some(), "fading at once");
}

/// 11a. A save lists a property only where it differs from what the template load left (`WriteToSaveList` 0x00796CD0,
///      the properties' `IsModified` 0x0079C3F0 to 0x0079C510).
#[test]
fn a_save_keeps_the_properties_a_creature_changed() {
    let (mut w, area) = world();
    let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let saved = |w: &World| {
        let own = crate::world::properties::save::write_to_save(w, w.get(c).unwrap(), false).own;
        own.iter().map(|s| s.index).collect::<Vec<_>>()
    };
    assert!(saved(&w).is_empty(), "as the template left it");
    set(&mut w, c, STR, BASE, 14.0);
    assert_eq!(saved(&w), [STR]);
    set(&mut w, c, STR, BASE, 0.0);
    assert!(saved(&w).is_empty(), "back to the template's value");
}

/// 11c. A load reads each saved element back into the property at its index as the save wrote it, nothing clamped: the
///      base, the modifier, a depletable's current (above its total too) and its regeneration ids; an index past the
///      list is skipped (`CreatureProperties::Load` 0x00795E30, `CreaturePropertyDepletable::ReadFromSave` 0x0079D230).
#[test]
fn a_load_reads_the_saved_properties_back_as_written() {
    use crate::world::properties::property::SavedProperty;
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    set(&mut w, c, HEALTH, BASE, 80.0);
    set(&mut w, c, HEALTH, MODIFIER, 5.0);
    set(&mut w, c, HEALTH, CURRENT, 60.0);
    set(&mut w, c, STR, BASE, 14.0);
    let saved = crate::world::properties::save::write_to_save(&w, w.get(c).unwrap(), false);
    let again = creature(&mut w, area, 0, Vec3::ZERO);
    crate::world::properties::save::load(&mut w, again, &saved.own, &[], &[]);
    for (p, kind) in [
        (HEALTH, BASE),
        (HEALTH, MODIFIER),
        (HEALTH, CURRENT),
        (STR, BASE),
        (STR, TOTAL),
    ] {
        assert_eq!(get(&mut w, again, p, kind), get(&mut w, c, p, kind), "{p} {kind}");
    }
    let above_total = SavedProperty {
        index: HEALTH,
        base: 10.0,
        current: Some(90.0),
        regen: Some(MANA_REGEN),
        combat_regen: Some(0),
        ..Default::default()
    };
    let past_the_list = SavedProperty {
        index: 5000,
        base: 1.0,
        ..Default::default()
    };
    crate::world::properties::save::load(&mut w, again, &[above_total, past_the_list], &[], &[]);
    assert_eq!(
        get(&mut w, again, HEALTH, CURRENT),
        90.0,
        "not clamped to the total of 10"
    );
    let own = crate::world::properties::save::write_to_save(&w, w.get(again).unwrap(), false).own;
    let health = own.iter().find(|s| s.index == HEALTH).unwrap();
    assert_eq!((health.regen, health.combat_regen), (Some(MANA_REGEN), Some(0)));
}

/// 11d. A creature's heroic properties are made as it joins the party pool and dropped as it leaves; while it holds
///      them a save writes each that differs from what `Create` left, which a row's limits alone do (`AddToPool`
///      0x0063A020 into `EnsurePartyData` 0x0071CCD0 and `LoadHeroicDefinitions` 0x007966D0; `DeleteHeroicStatList`
///      0x00796FF0; `IsModified` 0x0079C3F0).
#[test]
fn a_pool_members_heroic_properties_are_saved_while_it_holds_them() {
    let (mut w, area) = world();
    let mut rows = rows();
    let heroic = |max| Row {
        kind: Kind::Simple,
        min: 0.0,
        max,
        link: 0,
        regen: 0,
        regen_combat: 0,
    };
    rows.insert(1000, heroic(0.0));
    rows.insert(1001, heroic(9999.0));
    rows.insert(1002, heroic(100.0));
    w.set_property_rows(rows);
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let heroic_saved = |w: &World| {
        let saved = crate::world::properties::save::write_to_save(w, w.get(c).unwrap(), false).heroic;
        saved.iter().map(|s| (s.index, s.base)).collect::<Vec<_>>()
    };
    assert!(heroic_saved(&w).is_empty(), "no heroic properties out of the pool");
    crate::game::party::membership::set_follower_state(&mut w, c, crate::game::party::membership::ACTIVE);
    assert_eq!(heroic_saved(&w), [(1, 0.0), (2, 0.0)], "the rows with limits");
    set(&mut w, c, 1002, BASE, 7.0);
    assert_eq!(heroic_saved(&w), [(1, 0.0), (2, 7.0)]);
    crate::game::party::membership::set_follower_state(&mut w, c, 0);
    assert!(heroic_saved(&w).is_empty(), "dropped as it leaves");
}

/// 11b. A load leaves dead a creature with a death effect on top and health above 0, through the death (`LoadFromStruct`
///      0x006BE980: `HasTopDeathEffect(false)`, then `SetCurrentHealth(0, 1)`); an immortal one keeps its health of 1.
#[test]
fn a_creature_saved_dead_is_dead_after_the_load() {
    let (mut w, area) = world();
    let c = creature(&mut w, area, 0, Vec3::ZERO);
    let seen = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    frames(&mut w, &Sight::default(), &[16.0]);
    let death = crate::game::effects::EffectData {
        duration_type: crate::game::effects::DURATION_DEATH,
        ..Default::default()
    };
    w.get_mut(c).unwrap().effects.push(death.clone());
    crate::world::creature::life::die_if_saved_dead(&mut Functions::new(&mut w), c);
    assert!(is_dead(&mut w, c));
    assert!(
        !perceives(&mut w, c, seen),
        "through the death: its perception forgotten"
    );
    assert_eq!(w.death_notices, [c], "the host told");

    let immortal = creature(&mut w, area, 0, Vec3::ZERO);
    call(&mut w, immortal, ENGINE_SET_IMMORTAL, &[O(immortal), I(1)]);
    w.get_mut(immortal).unwrap().effects.push(death);
    crate::world::creature::life::die_if_saved_dead(&mut Functions::new(&mut w), immortal);
    assert_eq!(get(&mut w, immortal, HEALTH, CURRENT), 1.0);
}
