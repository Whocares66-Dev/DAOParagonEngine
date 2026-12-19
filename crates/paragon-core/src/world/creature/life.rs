//! A creature's life: the writes of its stats that tell it something, and what health and mana crossing zero do to it.
//!
//! A creature is dead while its health, truncated to an int, is 0 or less ([`World::creature_dead`]); there is no dead
//! flag. So a death and a revival are what a write of health does. The stats' writers (a script's SetCreatureProperty
//! and UpdateCreatureProperty, and the engine's own: the effects, the passives, regeneration) read the property's
//! current, write the property (properties.rs keeps a depletable's current within its limits), and then tell the
//! creature, with the current from before the write and the writer's flag:
//! 1. health: from above 0 to 0 or below is a death, from 0 or below to above a revival ([`Crossing`]);
//!    - a death: with the writer's flag and a mortal creature, a death effect; its perception forgotten; a party
//!      member's tracking worked out again; and, unless a simulated death is on, the death hook (the host's look-at,
//!      the obstacle, the AI level, [`crate::game::effects::death::on_death`]);
//!    - a revival: its commands cleared; with the flag, its death effects removed; the corpse's clock back to 0; the
//!      party's tracking; its regions; the spawn-dead local put back; its interactive marker taken off; and, unless a
//!      simulated death is on, the revive hook ([`crate::game::effects::death::on_revive`]);
//! 2. mana or stamina from above 0 to 0 or below: MANA_STAM_DEPLETED queued to it;
//! 3. any other property: no one is told.
//!
//! A write through `SetHealth` (what the scripts' SetMaxHealth reaches) tells no one, so it is never a death. A
//! creature a save left with a death on top and health above 0 dies through the same write as the load ends
//! ([`die_if_saved_dead`]).
//!
//! In the exe: `CCCreatureStats::SetBase` 0x0071B230, `SetModifier` 0x0071B280, `AddModifier` 0x0071B2D0, `SetCurrent`
//! 0x0071B320, `AddToCurrent` 0x0071B370 and `NotifyPropertyChanged` 0x00719A00 (the writes);
//! `CCCreature::OnHealthChanged` 0x006BC4B0 (1); `OnManaStaminaChanged` 0x006AFB90 (2); `CCCreature::SetHealth`
//! 0x006AB5B0; and the death check of `CCCreature::LoadFromStruct` 0x006BE980.

use crate::game::Game;
use crate::game::combat;
use crate::game::combat::aoe;
use crate::game::combat::perception;
use crate::game::combat::{HEALTH, MANA_STAMINA};
use crate::game::creature_update;
use crate::game::effects::shimmer;
use crate::game::party::membership;
use crate::scripting::events;
use crate::world::World;
use crate::world::creature::immortal;
use crate::world::game::Data;
use crate::world::properties;
use crate::world::properties::set::List;
use crate::world::properties::{CURRENT, MODIFIER, PropertyValue};
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_MANA_STAM_DEPLETED`.
pub(crate) const MANA_STAM_DEPLETED: i32 = crate::scripting::event_types::mana_stam_depleted::KIND;

/// What a write of health did to a creature's life, from the current before it (a float, as `OnHealthChanged` compares
/// it) and whether the creature is dead after it (`GetHealth`, the current truncated).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crossing {
    /// From above 0 to 0 or below (0x006BC4EC).
    Died,
    /// From 0 or below to above 0 (0x006BC586).
    Revived,
    /// Alive to alive, dead to dead, or an old value that is not a number (0x006BC662).
    Unchanged,
}

impl Crossing {
    /// `was_dead` is the old value's side of 0: at or below it. An old value that is no number is neither side (the
    /// unordered compare, `JP` past both branches at 0x006BC573), which the callers pass as [`Crossing::Unchanged`].
    fn of(was_dead: bool, now_dead: bool) -> Self {
        match (was_dead, now_dead) {
            (false, true) => Self::Died,
            (true, false) => Self::Revived,
            _ => Self::Unchanged,
        }
    }
}

/// A property of an object as `GetCreatureProperty` answers it ([`World::property`]); none for no object.
pub(crate) fn property(world: &mut World, tables: &dyn Data, o: u32, p: i32, value: PropertyValue) -> Option<f32> {
    properties::read_property_tables(world, tables);
    world.get(o)?;
    Some(world.property(o, p, value))
}

/// A write as `SetCreatureProperty` (0x00669890) makes it, with the writer's flag set (`PUSH 1` before `SetBase` at
/// 0x0066994A, `SetCurrent` at 0x00669970, `SetModifier` at 0x00669982): the property's current read, the property
/// written, the creature told ([`notify_property_changed`]). A party-wide property tells no one.
pub(crate) fn set_property(game: &mut Game<'_>, o: u32, p: i32, value: PropertyValue, to: f32) {
    set_property_flagged(game, o, p, value, to, true);
}

/// `CCCreatureStats::SetBase` (0x0071B230), `SetModifier` (0x0071B280) and `SetCurrent` (0x0071B320) with the caller's
/// flag: the property's current read, the property written through its own setter (a depletable's current held within
/// its minimum and its total, `CreaturePropertyDepletable::SetCurrent` 0x0079C8D0), the creature told with the old
/// current ([`notify_property_changed`]). A party-wide property tells no one.
pub(crate) fn set_property_flagged(game: &mut Game<'_>, o: u32, p: i32, value: PropertyValue, to: f32, flag: bool) {
    properties::read_property_tables(game.world, game.tables);
    if List::of(p).is_some_and(|(list, _)| list == List::Party) {
        game.world.set_property_value(o, p, value, to);
        return;
    }
    let old = property(game.world, game.tables, o, p, CURRENT).unwrap_or(0.0);
    game.world.set_property_value(o, p, value, to);
    notify_property_changed(game, o, p, old, flag);
}

/// `CCCreature::SetCurrentHealth` (0x006A7DD0), the object's slot 0x124, with its callers' flag: a creature's health
/// written as property 7's current made a float (FILD at 0x006A7DE6) through the stats' `SetCurrent(7, value, flag)`
/// ([`set_property_flagged`]: held within Health's minimum, so an immortal's stays at 1, and the health handler told),
/// a placeable's through `CCPlaceable::SetCurrentHealth` (0x0074E8E0, [`set_placeable_current_health`]). Any other
/// object's slot stores nothing GetHealth reads ([`World::health_of`]). Its callers: the script's SetPlaceableHealth
/// (flag 1), the death command's write (`ExecuteEffect` 0x007AAC10, flag 0) and the death check of a creature's load
/// (`LoadFromStruct` 0x006BE980, flag 1).
///
/// [`set_placeable_current_health`]: crate::world::objects::placeables::set_placeable_current_health
pub(crate) fn set_current_health(game: &mut Game<'_>, o: u32, value: i32, flag: bool) {
    match game.world.get(o).map(|x| x.kind) {
        Some(ObjectType::Creature) => set_property_flagged(game, o, HEALTH, CURRENT, value as f32, flag),
        Some(ObjectType::Placeable) => {
            crate::world::objects::placeables::set_placeable_current_health(game, o, value);
        }
        _ => {}
    }
}

/// An addition to a current or a modifier as the engine's own callers make it, with no flag: the effects'. (The
/// passives and an item's stats pass the flag, through [`update_property_flagged`].)
pub(crate) fn update_property(game: &mut Game<'_>, o: u32, p: i32, value: PropertyValue, delta: f32) {
    update_property_flagged(game, o, p, value, delta, false);
}

/// `CCCreatureStats::AddModifier` (0x0071B2D0) and `AddToCurrent` (0x0071B370), as `UpdateCreatureProperty`
/// (0x006699C0) reaches them with the flag 1 (0x00669A61, 0x00669A87): the current read, the addition made, the
/// creature told with the old current. A party-wide property updates the shared set and tells no one. Any other kind
/// of value reaches neither and tells no one.
pub(crate) fn update_property_flagged(
    game: &mut Game<'_>,
    o: u32,
    p: i32,
    value: PropertyValue,
    delta: f32,
    flag: bool,
) {
    if !matches!(value, CURRENT | MODIFIER) {
        return;
    }
    properties::read_property_tables(game.world, game.tables);
    if List::of(p).is_some_and(|(list, _)| list == List::Party) {
        game.world.add_property_value(o, p, value, delta);
        return;
    }
    let old = property(game.world, game.tables, o, p, CURRENT).unwrap_or(0.0);
    game.world.add_property_value(o, p, value, delta);
    notify_property_changed(game, o, p, old, flag);
}

/// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): `old` is property `p`'s current before the write. Only a
/// creature's stats tell anyone (stats+0x5C, `TEST ECX, ECX; JZ` at 0x00719A03): health goes to
/// [`health_changed`], mana or stamina to [`mana_changed`], any other property nowhere.
pub(crate) fn notify_property_changed(game: &mut Game<'_>, o: u32, p: i32, old: f32, flag: bool) {
    if !combat::is_creature(game.world, o) {
        return;
    }
    match p {
        HEALTH => match old.partial_cmp(&0.0) {
            Some(std::cmp::Ordering::Greater) => health_changed(game, o, false, flag),
            Some(_) => health_changed(game, o, true, flag),
            None => {}
        },
        MANA_STAMINA => mana_changed(game.world, game.tables, o, p, old),
        _ => {}
    }
}

/// `CCCreature::OnHealthChanged` (0x006BC4B0): `was_dead` is the old health's side of 0 as the caller compared the
/// float (strictly above 0 is alive, `TEST AH, 0x41; JNZ` at 0x006BC4DD), `flag` the writer's. The new side is
/// `GetHealth` (slot 0x120 at 0x006BC4BE), the current truncated.
pub(crate) fn health_changed(game: &mut Game<'_>, o: u32, was_dead: bool, flag: bool) {
    if !combat::is_creature(game.world, o) {
        return;
    }
    match Crossing::of(was_dead, game.world.creature_dead(o)) {
        Crossing::Died => die(game, o, flag),
        Crossing::Revived => revive(game, o, flag),
        Crossing::Unchanged => {}
    }
}

/// The death (0x006BC4EC to 0x006BC567), in the exe's order: with the flag and not immortal (`IsImmortal` 0x006A3750 at
/// 0x006BC503: the immortal word, or a deathblow under way), `ApplyDeathEffect` (0x007A1A40 at 0x006BC512);
/// `ClearPerceptionList` (0x006B8D20 at 0x006BC516); for a party member, the party's tracking (`UpdateSurvival`
/// 0x00631F30 at 0x006BC533); the glow off (`SetGlow(0)` at 0x006BC544, the host's, drawn from state); and, unless a
/// SimulateDeath effect is held (`HasSimulateDeath(0)` 0x0079FD80), `SEffectsHolder_OnDeath` (0x006B3620 at
/// 0x006BC561).
fn die(game: &mut Game<'_>, o: u32, flag: bool) {
    if flag && immortal::is_immortal(game.world, o) == 0 {
        crate::game::effects::death::apply_death_effect(game, o);
    }
    perception::clear_perception_list(game.world, o);
    if membership::in_party(game.world, o) {
        perception::refresh_survival(game.world, game.tables);
    }
    if !simulates_death(game.world, o) {
        crate::game::effects::death::on_death(game.world, game.tables, o);
    }
}

/// The revival (0x006BC586 to 0x006BC65B), in the exe's order: the hard `ClearAllCommands(1, 0)` (0x0073C930 at
/// 0x006BC58C: a static current command, the death's ExecuteEffect, stays); with the flag, `RemoveDeathEffects`
/// (0x007A0D30 at 0x006BC5A1); the corpse's clock (+0xC88) back to 0 (0x006BC5A9); for a party member, the party's
/// tracking (0x006BC5C5); `RefreshTriggerMembership` (0x006B2F70 at 0x006BC5E4); `CREATURE_SPAWN_DEAD` 1 made 0
/// (0x006BC60B, 0x006BC631); the interactive marker taken off (`RemoveInnateType2Effects` 0x0069B830 at 0x006BC638);
/// and, unless a SimulateDeath effect is held, `SEffectsHolder_OnRevive` (0x006B3690 at 0x006BC655).
fn revive(game: &mut Game<'_>, o: u32, flag: bool) {
    let tables = game.tables;
    game.world.clear_all_commands_hard(tables, o);
    if flag {
        remove_death_effects(game, o);
    }
    if let Some(x) = game.world.creature_mut(o) {
        x.decay.dead_ms = 0.0;
    }
    if membership::in_party(game.world, o) {
        perception::refresh_survival(game.world, game.tables);
    }
    aoe::refresh_trigger_membership(game.world, o);
    if let Some(x) = game.world.script_state_mut(o)
        && x.locals.ints.get(crate::game::effects::death::SPAWN_DEAD) == Some(&1)
    {
        x.locals.ints.insert(crate::game::effects::death::SPAWN_DEAD.into(), 0);
    }
    shimmer::remove_markers(game, o);
    if !simulates_death(game.world, o) {
        crate::game::effects::death::on_revive(game.world, game.tables, o);
    }
}

/// Whether a SimulateDeath effect is held (`EffectsHolder::HasSimulateDeath(0)` 0x0079FD80): the death and revive hooks
/// wait for it to end.
fn simulates_death(world: &World, o: u32) -> bool {
    world
        .effects(o)
        .is_some_and(crate::game::effects::death::has_simulate_death)
}

/// `CCCreature::OnManaStaminaChanged` (0x006AFB90): the current was strictly above 0 (`TEST AH, 5; JP` at 0x006AFC21: a
/// NaN goes no further) and is now at or below it (0x006AFC30), and the creature has MANA_STAM_DEPLETED enabled: the
/// event is queued to it, its own creator (0x006AFC96) and no target field, with no delay
/// (`AIMaster::AddEventDeltaTime` 0x0064ACE0 at 0x006AFCB6, the creature the entry's caller).
pub(crate) fn mana_changed(world: &mut World, tables: &dyn Data, o: u32, p: i32, old: f32) {
    use std::cmp::Ordering::Greater;
    if p != MANA_STAMINA || old.partial_cmp(&0.0) != Some(Greater) || !combat::is_creature(world, o) {
        return;
    }
    let Some(now) = property(world, tables, o, MANA_STAMINA, CURRENT) else {
        return;
    };
    if matches!(now.partial_cmp(&0.0), Some(Greater) | None) || events::gated(&*world, o, MANA_STAM_DEPLETED) {
        return;
    }
    creature_update::raise(world, o, crate::scripting::event_types::mana_stam_depleted::depleted(o));
}

/// The effects holder's `RemoveDeathEffects` (0x007A0D30, through `RemoveMatchingEffects` with the protection off):
/// every effect of duration type DEATH removed, each with its REMOVE_EFFECT.
pub(crate) fn remove_death_effects(game: &mut Game<'_>, o: u32) {
    let ids: Vec<i32> = game.world.effects(o).map_or_default(|x| {
        x.valid()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
            .map(|e| e.id)
            .collect()
    });
    for id in ids {
        crate::game::effects::life::remove_effect(game, o, id);
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0, the creature's slot 0x12C, which the scripts' SetMaxHealth 0x0065A330 calls at
/// 0x0065A388): the health property's own `SetCurrent` (0x0079C8D0, held within its minimum and its total), not the
/// stats' writer, so no one is told: a health set to 0 this way is no death.
pub(crate) fn set_health(world: &mut World, o: u32, value: i32) {
    if let Some(x) = world.properties_mut(o) {
        x.set(HEALTH, CURRENT, value as f32);
    }
}

/// The death check of a creature's load from a save (`CCCreature::LoadFromStruct` 0x006BE980, after its stats, at
/// 0x006BEBA9 to 0x006BEBCF): a creature whose top effect is a valid death (`HasTopDeathEffect(false)` 0x0079F4A0)
/// while its health is above 0 has `SetCurrentHealth(0, 1)` (slot 0x124, 0x006A7DD0: the stats' writer with the flag),
/// so it dies as any notified write kills: its perception forgotten and the death hook run, a second death effect
/// refused as its holder has one. An immortal creature's health is held at 1 and it lives.
pub fn die_if_saved_dead(game: &mut Game<'_>, o: u32) {
    let dead_on_top = game.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature)
        && game
            .world
            .effects(o)
            .is_some_and(|x| crate::game::effects::death::has_top_death_effect(x, false));
    if dead_on_top && game.world.health_of(o) > 0 {
        set_current_health(game, o, 0, true);
    }
}
