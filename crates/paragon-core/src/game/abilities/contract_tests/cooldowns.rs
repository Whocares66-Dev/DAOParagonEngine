//! The cooldowns' requirements: a timer an ability's giving makes, the scripts' SetCooldown and GetRemainingCooldown
//! (`CooldownManager::SetCooldown` 0x0071D630, `ScriptBackend::ForScript_GetRemainingCooldown` 0x0071CE60), the
//! creature's client update that runs it down (`CooldownManager::Tick` 0x0071C840 through `TickCooldowns` 0x0071CA70),
//! and the timer of an ability taken (`CooldownManager::Remove` 0x0071C7E0).

use super::*;

/// `c` given TOUGH and its timer set for `seconds` by the scripts.
fn cooling(w: &mut World, c: u32, seconds: f32) {
    give(w, c, TOUGH);
    set_cooldown(w, c, TOUGH, seconds, "");
}

/// An item tagged `tag` and the item's ability POTION given with it to `c`.
fn with_potion(w: &mut World, c: u32, tag: &str) {
    let potion = item(w, tag, 0);
    give_with_item(w, c, POTION, potion);
}

/// When a script sets a timer of an ability a creature holds, the cooldowns shall immediately answer
/// GetRemainingCooldown with the time set, 0 for a negative one, the fraction 1. [`CooldownManager::SetCooldown`
/// 0x0071D630: 0x0071D66E; `GetRemainingCooldown` 0x0066A280 into 0x0071CE60]
#[test]
fn a_cooldown_set_is_read_at_once() {
    struct Case {
        name: &'static str,
        first: Option<f32>,
        set: f32,
        left: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the time set", first: None, set: 5.0, left: 5.0 },
        Case { name: "zero seconds", first: None, set: 0.0, left: 0.0 },
        Case { name: "a negative time: 0", first: None, set: -3.0, left: 0.0 },
        Case { name: "set anew while running", first: Some(6.0), set: 8.0, left: 8.0 },
        Case { name: "set shorter while running", first: Some(6.0), set: 2.0, left: 2.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        give(&mut w, cr, TOUGH);
        if let Some(first) = c.first {
            set_cooldown(&mut w, cr, TOUGH, first, "");
            client_update(&mut w, cr, 1.5);
        }
        set_cooldown(&mut w, cr, TOUGH, c.set, "");
        assert_eq!(left(&mut w, cr, TOUGH, ""), c.left, "{}", c.name);
        assert_eq!(fraction(&w, cr, TOUGH, ""), 1.0, "{}", c.name);
    }
    let (mut w, cr) = scene();
    cooling(&mut w, cr, f32::NAN);
    assert!(left(&mut w, cr, TOUGH, "").is_nan(), "a NaN is kept as set");
    let (mut w, cr) = scene();
    give(&mut w, cr, TOUGH);
    assert!(
        run(
            &mut w,
            SET_COOLDOWN,
            &[O(cr), I(TOUGH), F(7.5), Value::String("".into())]
        )
        .is_empty(),
        "four arguments: pushes nothing"
    );
    assert_eq!(
        left(&mut w, cr, TOUGH, ""),
        7.5,
        "the object, the ability, the seconds, the tag popped in order"
    );
    assert!(
        run(&mut w, SET_COOLDOWN, &[O(cr), I(TOUGH), F(5.0)]).is_empty(),
        "three arguments: pushes nothing"
    );
    assert_eq!(left(&mut w, cr, TOUGH, ""), 5.0, "three arguments: the empty tag's");
}

/// When a script reads or sets a timer, the cooldowns shall find it by the ability exactly and the tag without case,
/// another tag or another ability another timer. [`CooldownManager::Find` 0x0071C250: 0x0071C288,
/// `ECString::EqualsNoCase` 0x004C0A50 at 0x0071C28C]
#[test]
fn a_timer_is_its_ability_and_its_tag_without_case() {
    struct Case {
        name: &'static str,
        set_tag: &'static str,
        ability: i32,
        read_tag: &'static str,
        left: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "the tag as given", set_tag: "Ring", ability: POTION, read_tag: "Ring", left: 4.0 },
        Case { name: "set in capitals, read in small", set_tag: "RING", ability: POTION, read_tag: "ring", left: 4.0 },
        Case { name: "the empty tag is another timer", set_tag: "ring", ability: POTION, read_tag: "", left: 0.0 },
        Case { name: "another tag", set_tag: "ring", ability: POTION, read_tag: "amulet", left: 0.0 },
        Case { name: "another ability under the tag", set_tag: "ring", ability: TOUGH, read_tag: "ring", left: 0.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        with_potion(&mut w, cr, "Ring");
        give(&mut w, cr, TOUGH);
        set_cooldown(&mut w, cr, POTION, 4.0, c.set_tag);
        assert_eq!(left(&mut w, cr, c.ability, c.read_tag), c.left, "{}", c.name);
        assert_eq!(fraction(&w, cr, c.ability, c.read_tag), c.left / 4.0, "{}", c.name);
    }
}

/// If a script sets a timer for an ability the creature was never given, an item's ability under the empty tag, or a
/// non-creature, then the cooldowns shall never start one. [`CooldownManager::SetCooldown` 0x0071D630 (the found and
/// known entry alone); `SetCooldown` 0x0066A150; `AddAbility` 0x0071EAC0: the entry under the item's tag,
/// 0x0071EC16..0x0071EC55]
#[test]
fn a_cooldown_is_set_only_for_a_timer_the_creature_holds() {
    /// What the case sets the timer on.
    #[derive(Clone, Copy)]
    enum On {
        NeverGiven,
        ItemUnderNoTag,
        Placeable,
        JustMade,
    }
    struct Case {
        name: &'static str,
        on: On,
        ability: i32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "never given", on: On::NeverGiven, ability: PLAIN_TALENT },
        Case { name: "an item's ability asked with no tag", on: On::ItemUnderNoTag, ability: POTION },
        Case { name: "a placeable", on: On::Placeable, ability: TOUGH },
        Case { name: "a creature just made", on: On::JustMade, ability: TOUGH },
    ];
    for c in cases {
        let (mut w, area) = world();
        let o = match c.on {
            On::Placeable => placeable(&mut w, area),
            _ => creature(&mut w, area),
        };
        match c.on {
            On::NeverGiven => give(&mut w, o, TOUGH),
            On::ItemUnderNoTag => with_potion(&mut w, o, "pot"),
            On::Placeable | On::JustMade => {}
        }
        set_cooldown(&mut w, o, c.ability, 5.0, "");
        assert_eq!(left(&mut w, o, c.ability, ""), 0.0, "{}", c.name);
        if matches!(c.on, On::JustMade | On::Placeable) {
            assert_eq!(timers(&w, o), 0, "{}: no timer", c.name);
        }
    }
    let (mut w, cr) = scene();
    with_potion(&mut w, cr, "pot");
    set_cooldown(&mut w, cr, POTION, 5.0, "belt");
    assert_eq!(
        left(&mut w, cr, POTION, "belt"),
        0.0,
        "under another item's tag it is not"
    );
    set_cooldown(&mut w, cr, POTION, 5.0, "POT");
    assert_eq!(left(&mut w, cr, POTION, "pot"), 5.0, "under its item's tag it is set");
}

/// When a creature's client update runs, the cooldowns shall immediately take its seconds off each running timer, to 0
/// and no further, the fraction the time left over the time set. [`CooldownManager::Tick` 0x0071C840:
/// 0x0071C879..0x0071C8AE, 0x0071C88A..0x0071C899, 0x0071C8C4..0x0071C8DA; `TickCooldowns` 0x0071CA70:
/// 0x0071CA75..0x0071CA7F]
#[test]
fn each_client_update_takes_its_seconds_off() {
    struct Case {
        name: &'static str,
        left: f32,
        duration: f32,
        updates: &'static [f32],
        after: f32,
        fraction: f32,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "one second off", left: 4.0, duration: 4.0, updates: &[1.0], after: 3.0, fraction: 0.75 },
        Case { name: "then half a second", left: 4.0, duration: 4.0, updates: &[1.0, 0.5], after: 2.5, fraction: 0.625 },
        Case { name: "exactly the seconds given", left: 4.0, duration: 4.0, updates: &[0.25, 1.5], after: 2.25, fraction: 0.5625 },
        Case { name: "past 0: 0", left: 2.0, duration: 2.0, updates: &[5.0], after: 0.0, fraction: 0.0 },
        Case { name: "a NaN left: 0", left: f32::NAN, duration: 4.0, updates: &[1.0], after: 0.0, fraction: 0.0 },
        Case { name: "a time set of 0: fraction 0", left: 3.0, duration: 0.0, updates: &[1.0], after: 2.0, fraction: 0.0 },
        Case { name: "a negative time set: fraction 0", left: 3.0, duration: -1.0, updates: &[1.0], after: 2.0, fraction: 0.0 },
        Case { name: "a NaN time set: fraction 0", left: 3.0, duration: f32::NAN, updates: &[1.0], after: 2.0, fraction: 0.0 },
    ];
    for c in cases {
        let (mut w, cr) = scene();
        give(&mut w, cr, TOUGH);
        running(&mut w, cr, TOUGH, "", c.left, c.duration);
        for &s in c.updates {
            client_update(&mut w, cr, s);
        }
        assert_eq!(left(&mut w, cr, TOUGH, ""), c.after, "{}", c.name);
        assert_eq!(fraction(&w, cr, TOUGH, ""), c.fraction, "{}", c.name);
    }
}

/// When a creature's client update runs, the cooldowns shall immediately run down every running timer of it, an item's
/// under its tag too, one ending stopping neither the others nor coming back after. [`CooldownManager::Tick`
/// 0x0071C840: 0x0071C8DC..0x0071C909, 0x0071C8F1, 0x0071C90E..0x0071C95B]
#[test]
fn every_running_timer_runs_in_the_one_update() {
    let (mut w, cr) = scene();
    cooling(&mut w, cr, 2.0);
    give(&mut w, cr, SPELL);
    set_cooldown(&mut w, cr, SPELL, 5.0, "");
    with_potion(&mut w, cr, "ring");
    set_cooldown(&mut w, cr, POTION, 6.0, "ring");
    let read = |w: &mut World| {
        [
            left(w, cr, TOUGH, ""),
            left(w, cr, SPELL, ""),
            left(w, cr, POTION, "ring"),
        ]
    };
    client_update(&mut w, cr, 3.0);
    assert_eq!(read(&mut w), [0.0, 2.0, 3.0], "one ends, the others go on");
    assert_eq!(fraction(&w, cr, SPELL, ""), 0.4);
    for _ in 0..3 {
        throttled_update(&mut w, cr, 1.0);
    }
    client_update(&mut w, cr, 1.0);
    assert_eq!(read(&mut w), [0.0, 1.0, 2.0], "the ended one stays ended");
}

/// Whenever a creature's client update does not run, the cooldowns shall never take time off its timers, a throttled
/// creature's gathered seconds coming with its next update. [`CCCreature::AIUpdate` 0x006BD4D0: `TickCooldowns` at
/// 0x006BD6A2, the combatant test 0x006BD600]
#[test]
fn a_timer_runs_only_with_the_creatures_own_client_update() {
    let (mut w, area) = world();
    let cr = creature(&mut w, area);
    cooling(&mut w, cr, 20.0);
    for _ in 0..2 {
        throttled_update(&mut w, cr, 1.0);
    }
    assert_eq!(left(&mut w, cr, TOUGH, ""), 20.0, "throttled: nothing taken off");
    let other = creature(&mut w, area);
    cooling(&mut w, other, 20.0);
    w.slice_mut().set_client_pass([(cr, Some(3.0)), (other, None)]);
    crate::world::properties::tick_cooldowns(&mut w, 1.0);
    assert_eq!(left(&mut w, cr, TOUGH, ""), 17.0, "the gathered seconds at once");
    assert_eq!(
        left(&mut w, other, TOUGH, ""),
        20.0,
        "another creature's update not run"
    );
    w.insert_frozen(cr);
    client_update(&mut w, cr, 1.0);
    assert_eq!(left(&mut w, cr, TOUGH, ""), 16.0, "a conversation does not stop it");
    w.creature_data_mut(cr).profile.combatant = 1;
    client_update(&mut w, cr, 1.0);
    assert_eq!(left(&mut w, cr, TOUGH, ""), 16.0, "a combatant type not 0: never");
}

/// After an ability is taken while its timer runs, the cooldowns shall keep the timer readable until it runs out, never
/// set it again, and keep its time left if the ability comes back. [`RemoveAbility` 0x0071EF00;
/// `CooldownManager::Remove` 0x0071C7E0; `SetCooldown` 0x0071D630; `FindOrCreate` 0x0071D6D0; `Tick` 0x0071C840]
#[test]
fn a_running_timer_outlives_its_ability() {
    let (mut w, cr) = scene();
    cooling(&mut w, cr, 10.0);
    queue_use(&mut w, cr, TOUGH);
    take(&mut w, cr, TOUGH);
    assert_eq!(left(&mut w, cr, TOUGH, ""), 10.0, "taken: still read");
    set_cooldown(&mut w, cr, TOUGH, 30.0, "");
    assert_eq!(left(&mut w, cr, TOUGH, ""), 10.0, "taken: not settable");
    client_update(&mut w, cr, 4.0);
    assert_eq!(left(&mut w, cr, TOUGH, ""), 6.0, "taken: still running");
    assert_eq!(fraction(&w, cr, TOUGH, ""), 0.6);
    give(&mut w, cr, TOUGH);
    assert_eq!(left(&mut w, cr, TOUGH, ""), 6.0, "given back: its time left");
    set_cooldown(&mut w, cr, TOUGH, 30.0, "");
    assert_eq!(left(&mut w, cr, TOUGH, ""), 30.0, "held again: settable");

    let (mut w, cr) = scene();
    give(&mut w, cr, TOUGH);
    take(&mut w, cr, TOUGH);
    assert_eq!(timers(&w, cr), 0, "taken while idle: gone");
    cooling(&mut w, cr, 2.0);
    take(&mut w, cr, TOUGH);
    client_update(&mut w, cr, 5.0);
    assert_eq!(timers(&w, cr), 0, "run out after its ability went: gone");
    set_cooldown(&mut w, cr, TOUGH, 1.0, "");
    assert_eq!(left(&mut w, cr, TOUGH, ""), 0.0);
}

/// When a script asks GetRemainingCooldown, the cooldowns shall immediately push one float, the time left under the tag
/// (the empty tag for two arguments), 0 for no timer or creature. [`GetRemainingCooldown` 0x0066A280: 0x0066A2C1,
/// 0x0066A2DD, 0x0066A2FC, 0x0066A309, 0x0066A32A, 0x0066A33E, 0x0066A357, 0x0066A36E; 0x0071CE60: 0x0071CE85]
#[test]
fn get_remaining_cooldown_pops_its_arguments_and_pushes_the_time_left() {
    use crate::scripting::commands::names::GET_REMAINING_COOLDOWN;
    let (mut w, area) = world();
    let cr = creature(&mut w, area);
    with_potion(&mut w, cr, "ring");
    running(&mut w, cr, POTION, "ring", 3.0, 4.0);
    let ring = || Value::String("ring".into());
    assert_eq!(
        run(&mut w, GET_REMAINING_COOLDOWN, &[O(cr), I(POTION), ring()]),
        [F(3.0)]
    );
    assert_eq!(
        run(&mut w, GET_REMAINING_COOLDOWN, &[O(cr), I(POTION)]),
        [F(0.0)],
        "two arguments: the empty tag's"
    );
    give(&mut w, cr, TOUGH);
    running(&mut w, cr, TOUGH, "", 4.0, 4.0);
    assert_eq!(
        run(&mut w, GET_REMAINING_COOLDOWN, &[O(cr), I(TOUGH)]),
        [F(4.0)],
        "two arguments: the empty tag's"
    );
    let p = placeable(&mut w, area);
    running(&mut w, p, TOUGH, "", 4.0, 4.0);
    assert_eq!(
        run(
            &mut w,
            GET_REMAINING_COOLDOWN,
            &[O(p), I(TOUGH), Value::String("".into())]
        ),
        [F(0.0)],
        "a placeable"
    );
    let none = run(
        &mut w,
        GET_REMAINING_COOLDOWN,
        &[O(OBJECT_INVALID), I(TOUGH), Value::String("".into())],
    );
    assert_eq!(none, [F(0.0)], "no object");
    let (mut w, cr) = scene();
    client_update(&mut w, cr, 1.0);
    assert_eq!(
        timers(&w, cr),
        0,
        "a creature just made has no timer, its update making none"
    );
}
