//! A creature's life: the writes of its stats that tell it something, and what health and mana crossing zero do to it.
//!
//! A creature is dead while its health, truncated to an int, is 0 or less ([`World::creature_dead`]); there is no dead flag.
//! So a death and a revival are what a write of health does. The stats' writers (a script's SetCreatureProperty and
//! UpdateCreatureProperty, and the engine's own: the effects, the passives, regeneration) read the property's current,
//! write the property (properties.rs keeps a depletable's current within its limits), and then tell the creature, with the
//! current from before the write and the writer's flag:
//! 1. health: from above 0 to 0 or below is a death, from 0 or below to above a revival ([`Crossing`]);
//!    - a death: with the writer's flag and a mortal creature, a death effect; its perception forgotten; a party member's
//!      tracking worked out again; and, unless a simulated death is on, the death hook (the host's look-at, the obstacle,
//!      the AI level, [`crate::game::effects::death::on_death`]);
//!    - a revival: its commands cleared; with the flag, its death effects removed; the corpse's clock back to 0; the
//!      party's tracking; its regions; the spawn-dead local put back; its interactive marker taken off; and, unless a
//!      simulated death is on, the revive hook ([`crate::game::effects::death::on_revive`]);
//! 2. mana or stamina from above 0 to 0 or below: MANA_STAM_DEPLETED queued to it;
//! 3. any other property: no one is told.
//!
//! A write through `SetHealth` (what the scripts' SetMaxHealth reaches) tells no one, so it is never a death. A creature a
//! save left with a death on top and health above 0 dies through the same write as the load ends ([`die_if_saved_dead`]).
//!
//! In the exe: `CCCreatureStats::SetBase` 0x0071B230, `SetModifier` 0x0071B280, `AddModifier` 0x0071B2D0, `SetCurrent`
//! 0x0071B320, `AddToCurrent` 0x0071B370 and `NotifyPropertyChanged` 0x00719A00 (the writes); `CCCreature::OnHealthChanged`
//! 0x006BC4B0 (1); `OnManaStaminaChanged` 0x006AFB90 (2); `CCCreature::SetHealth` 0x006AB5B0; and the death check of
//! `CCCreature::LoadFromStruct` 0x006BE980.

use crate::game::combat::{HEALTH, MANA_STAMINA};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::properties::set::List;
use crate::world::properties::{CURRENT, MODIFIER, PropertyValue};
use crate::world::state::object::ObjectType;

/// script.ldf's `EVENT_TYPE_MANA_STAM_DEPLETED`.
pub(crate) const MANA_STAM_DEPLETED: i32 = 64;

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
    fn of(was_dead: bool, now_dead: bool) -> Crossing {
        match (was_dead, now_dead) {
            (false, true) => Crossing::Died,
            (true, false) => Crossing::Revived,
            _ => Crossing::Unchanged,
        }
    }
}

impl Functions<'_> {
    /// A property of an object as `GetCreatureProperty` answers it ([`World::property`]); none for no object.
    pub(crate) fn property(&mut self, o: u32, p: i32, value: PropertyValue) -> Option<f32> {
        self.read_property_tables();
        self.game.world.get(o)?;
        Some(self.game.world.property(o, p, value))
    }

    /// A write as `SetCreatureProperty` (0x00669890) makes it, with the writer's flag set (`PUSH 1` before `SetBase` at
    /// 0x0066994A, `SetCurrent` at 0x00669970, `SetModifier` at 0x00669982): the property's current read, the property
    /// written, the creature told ([`Self::notify_property_changed`]). A party-wide property tells no one.
    pub(crate) fn set_property(&mut self, o: u32, p: i32, value: PropertyValue, to: f32) {
        self.read_property_tables();
        if List::of(p).is_some_and(|(list, _)| list == List::Party) {
            self.game.world.set_property_value(o, p, value, to);
            return;
        }
        let old = self.property(o, p, CURRENT).unwrap_or(0.0);
        self.game.world.set_property_value(o, p, value, to);
        self.notify_property_changed(o, p, old, true);
    }

    /// An addition to a current or a modifier as the engine's own callers make it, with no flag: the effects'. (The
    /// passives and an item's stats pass the flag, through [`Self::update_property_flagged`].)
    pub(crate) fn update_property(&mut self, o: u32, p: i32, value: PropertyValue, delta: f32) {
        self.update_property_flagged(o, p, value, delta, false);
    }

    /// `CCCreatureStats::AddModifier` (0x0071B2D0) and `AddToCurrent` (0x0071B370), as `UpdateCreatureProperty`
    /// (0x006699C0) reaches them with the flag 1 (0x00669A61, 0x00669A87): the current read, the addition made, the creature
    /// told with the old current. Any other kind of value, and a party-wide property, reaches neither and tells no one.
    pub(crate) fn update_property_flagged(&mut self, o: u32, p: i32, value: PropertyValue, delta: f32, flag: bool) {
        let party = List::of(p).is_some_and(|(list, _)| list == List::Party);
        if party || !matches!(value, CURRENT | MODIFIER) {
            return;
        }
        self.read_property_tables();
        let old = self.property(o, p, CURRENT).unwrap_or(0.0);
        if let Some(x) = self.game.world.get_mut(o) {
            x.properties.add(p, value, delta);
        }
        self.notify_property_changed(o, p, old, flag);
    }

    /// `CCCreatureStats::NotifyPropertyChanged` (0x00719A00): `old` is property `p`'s current before the write. Only a
    /// creature's stats tell anyone (stats+0x5C, `TEST ECX, ECX; JZ` at 0x00719A03): health goes to
    /// [`Self::health_changed`], mana or stamina to [`Self::mana_changed`], any other property nowhere.
    pub(crate) fn notify_property_changed(&mut self, o: u32, p: i32, old: f32, flag: bool) {
        if !crate::game::combat::is_creature(self.game.world, o) {
            return;
        }
        match p {
            HEALTH => match old.partial_cmp(&0.0) {
                Some(std::cmp::Ordering::Greater) => self.health_changed(o, false, flag),
                Some(_) => self.health_changed(o, true, flag),
                None => {}
            },
            MANA_STAMINA => self.mana_changed(o, p, old),
            _ => {}
        }
    }

    /// `CCCreature::OnHealthChanged` (0x006BC4B0): `was_dead` is the old health's side of 0 as the caller compared the
    /// float (strictly above 0 is alive, `TEST AH, 0x41; JNZ` at 0x006BC4DD), `flag` the writer's. The new side is
    /// `GetHealth` (slot 0x120 at 0x006BC4BE), the current truncated.
    pub(crate) fn health_changed(&mut self, o: u32, was_dead: bool, flag: bool) {
        if !crate::game::combat::is_creature(self.game.world, o) {
            return;
        }
        match Crossing::of(was_dead, self.game.world.creature_dead(o)) {
            Crossing::Died => self.die(o, flag),
            Crossing::Revived => self.revive(o, flag),
            Crossing::Unchanged => {}
        }
    }

    /// The death (0x006BC4EC to 0x006BC567), in the exe's order: with the flag and not immortal (`IsImmortal` 0x006A3750
    /// at 0x006BC503: the immortal word, or a deathblow under way), `ApplyDeathEffect` (0x007A1A40 at 0x006BC512);
    /// `ClearPerceptionList` (0x006B8D20 at 0x006BC516); for a party member, the party's tracking (`UpdateSurvival`
    /// 0x00631F30 at 0x006BC533); the glow off (`SetGlow(0)` at 0x006BC544, the host's, drawn from state); and, unless a
    /// SimulateDeath effect is held (`HasSimulateDeath(0)` 0x0079FD80), `SEffectsHolder_OnDeath` (0x006B3620 at 0x006BC561).
    fn die(&mut self, o: u32, flag: bool) {
        if flag && crate::world::creature::immortal::is_immortal(self.game.world, o) == 0 {
            crate::game::effects::death::apply_death_effect(&mut self.game, o);
        }
        crate::game::combat::perception::clear_perception_list(self.game.world, o);
        if crate::game::party::membership::in_party(self.game.world, o) {
            crate::game::combat::perception::refresh_survival(self.game.world, self.game.tables());
        }
        if !self.simulates_death(o) {
            crate::game::effects::death::on_death(self.game.world, o);
        }
    }

    /// The revival (0x006BC586 to 0x006BC65B), in the exe's order: the hard `ClearAllCommands(1, 0)` (0x0073C930 at
    /// 0x006BC58C: a static current command, the death's ExecuteEffect, stays); with the flag, `RemoveDeathEffects`
    /// (0x007A0D30 at 0x006BC5A1); the corpse's clock (+0xC88) back to 0 (0x006BC5A9); for a party member, the party's
    /// tracking (0x006BC5C5); `RefreshTriggerMembership` (0x006B2F70 at 0x006BC5E4); `CREATURE_SPAWN_DEAD` 1 made 0
    /// (0x006BC60B, 0x006BC631); the interactive marker taken off (`RemoveInnateType2Effects` 0x0069B830 at 0x006BC638); and,
    /// unless a SimulateDeath effect is held, `SEffectsHolder_OnRevive` (0x006B3690 at 0x006BC655).
    fn revive(&mut self, o: u32, flag: bool) {
        self.game.world.clear_all_commands_hard(o);
        if flag {
            self.remove_death_effects(o);
        }
        if let Some(x) = self.game.world.get_mut(o) {
            x.creature.decay.dead_ms = 0.0;
        }
        if crate::game::party::membership::in_party(self.game.world, o) {
            crate::game::combat::perception::refresh_survival(self.game.world, self.game.tables());
        }
        crate::game::combat::aoe::refresh_trigger_membership(self.game.world, o);
        if let Some(x) = self.game.world.get_mut(o)
            && x.locals.ints.get(crate::game::effects::death::SPAWN_DEAD) == Some(&1)
        {
            x.locals.set_int(crate::game::effects::death::SPAWN_DEAD, 0);
        }
        crate::game::effects::shimmer::remove_markers(&mut self.game, o);
        if !self.simulates_death(o) {
            crate::game::effects::death::on_revive(self.game.world, o);
        }
    }

    /// Whether a SimulateDeath effect is held (`EffectsHolder::HasSimulateDeath(0)` 0x0079FD80): the death and revive hooks
    /// wait for it to end.
    fn simulates_death(&self, o: u32) -> bool {
        self.game
            .world
            .get(o)
            .is_some_and(crate::game::effects::death::has_simulate_death)
    }

    /// `CCCreature::OnManaStaminaChanged` (0x006AFB90): the current was strictly above 0 (`TEST AH, 5; JP` at 0x006AFC21: a
    /// NaN goes no further) and is now at or below it (0x006AFC30), and the creature has MANA_STAM_DEPLETED enabled: the
    /// event is queued to it, its own creator and target, with no delay (`AIMaster::AddEventDeltaTime` 0x0064ACE0).
    pub(crate) fn mana_changed(&mut self, o: u32, p: i32, old: f32) {
        use std::cmp::Ordering::Greater;
        if p != MANA_STAMINA
            || old.partial_cmp(&0.0) != Some(Greater)
            || !crate::game::combat::is_creature(self.game.world, o)
        {
            return;
        }
        let Some(now) = self.property(o, MANA_STAMINA, CURRENT) else {
            return;
        };
        if matches!(now.partial_cmp(&0.0), Some(Greater) | None)
            || crate::scripting::events::gated(&*self.game.world, o, MANA_STAM_DEPLETED)
        {
            return;
        }
        crate::game::creature_update::raise(self.game.world, o, MANA_STAM_DEPLETED, Vec::new());
    }

    /// The effects holder's `RemoveDeathEffects` (0x007A0D30, through `RemoveMatchingEffects` with the protection off): every
    /// effect of duration type DEATH removed, each with its REMOVE_EFFECT.
    pub(crate) fn remove_death_effects(&mut self, o: u32) {
        let ids: Vec<i32> = self
            .game
            .world
            .get(o)
            .map(|x| {
                x.effects
                    .valid()
                    .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
                    .map(|e| e.id)
                    .collect()
            })
            .unwrap_or_default();
        for id in ids {
            crate::game::effects::life::remove_effect(&mut self.game, o, id);
        }
    }
}

/// `CCCreature::SetHealth` (0x006AB5B0, the creature's slot 0x12C, which the scripts' SetMaxHealth 0x0065A330 calls at
/// 0x0065A388): the health property's own `SetCurrent` (0x0079C8D0, held within its minimum and its total), not the stats'
/// writer, so no one is told: a health set to 0 this way is no death.
pub(crate) fn set_health(world: &mut World, o: u32, value: i32) {
    if let Some(x) = world.get_mut(o) {
        x.properties.set(HEALTH, CURRENT, value as f32);
    }
}

/// The death check of a creature's load from a save (`CCCreature::LoadFromStruct` 0x006BE980, after its stats, at
/// 0x006BEBA9 to 0x006BEBCF): a creature whose top effect is a valid death (`HasTopDeathEffect(false)` 0x0079F4A0) while
/// its health is above 0 has `SetCurrentHealth(0, 1)` (slot 0x124, 0x006A7DD0: the stats' writer with the flag), so it
/// dies as any notified write kills: its perception forgotten and the death hook run, a second death effect refused as
/// its holder has one. An immortal creature's health is held at 1 and it lives.
pub fn die_if_saved_dead(f: &mut Functions<'_>, o: u32) {
    let dead_on_top =
        f.game.world.get(o).is_some_and(|x| {
            x.kind == ObjectType::Creature && crate::game::effects::death::has_top_death_effect(x, false)
        });
    if dead_on_top && crate::world::properties::health_of(f.game.world, o) > 0 {
        f.set_property(o, HEALTH, CURRENT, 0.0);
    }
}
