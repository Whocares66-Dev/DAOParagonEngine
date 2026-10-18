//! Script functions of a creature in a fight (dev/plan.md, workstream 3): its health, mana and
//! stamina and its other properties, its threat table, what it perceives, its cooldowns and
//! abilities, its tactics, its weapons and its body. Combat itself is not played yet: no attack is
//! made, no ring of melee kept, no body bag dropped, and the functions that would read them answer
//! as for a creature out of a fight.

use std::collections::{BTreeMap, HashMap};

use crate::functions::Functions;
use crate::machine::Machine;
use crate::value::{OBJECT_INVALID, Value};
use crate::world::{ObjectType, World};

pub(crate) use crate::properties::{BASE, CURRENT, TOTAL};

/// script.ldf's `PROPERTY_DEPLETABLE_HEALTH` and `PROPERTY_DEPLETABLE_MANA_STAMINA` (a creature
/// has mana or stamina by its class, one property for both).
pub(crate) const HEALTH: i32 = 7;
pub(crate) const MANA_STAMINA: i32 = 8;

/// How far `TriggerPerception` sees (its doc comment: "the visual radius (about 60m)").
const VISUAL_RADIUS: f32 = 60.0;

/// The int[] and object[] type bytes.
const INTS: u8 = 0x40;
const OBJECTS: u8 = 0x43;

/// One of a creature's tactics, as `SetTacticEntry` sets it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tactic {
    pub enabled: bool,
    pub target_type: i32,
    pub condition: i32,
    pub command: i32,
    pub param: i32,
}

/// What a creature keeps of a fight and of its party life besides its properties.
#[derive(Clone, Debug, Default)]
pub struct CreatureData {
    /// Its threat table: each enemy and its threat, the most hated first (the AI's
    /// `GetThreatEnemy(oCreature, 0)`: "0 is the most hated").
    pub threat: Vec<(u32, f32)>,
    /// When each ability's cooldown ends (the world's time), by ability and its item's tag.
    pub cooldowns: HashMap<(i32, String), f64>,
    /// Its perception list, in the order perceived (perception.rs, `TriggerPerception`).
    pub perceived: Vec<u32>,
    /// Whether each one perceived was hostile when last announced (APPEAR), so a change of
    /// hostility is announced again (perception.rs).
    pub announced: HashMap<u32, bool>,
    /// How far it perceives newcomers, in metres; 0 for perception.rs's default (the engine's
    /// source of the value is not read). The host sets it.
    pub perception_range: f32,
    /// Its tactics by index, how many it may have, its preset and the presets added it.
    pub tactics: BTreeMap<i32, Tactic>,
    pub num_tactics: i32,
    pub tactic_preset: i32,
    pub tactic_presets: Vec<i32>,
    /// Its appearance before `SetAppearanceType` changed it.
    pub original_appearance: Option<i32>,
    /// Its heartbeat's interval in seconds, while it beats (`InitHeartbeat`). Raising
    /// EVENT_TYPE_HEARTBEAT on it is the host's.
    pub heartbeat: Option<f32>,
    /// Its rank in each class, as `SetClassRank` set it (creature.rs), by class.
    pub class_ranks: HashMap<i32, i32>,
    /// Its attack's record: the swing's results, times and damage effects (attack.rs).
    pub attack: crate::attack::AttackRecord,
    /// The milliseconds counted toward its next regeneration step (properties.rs).
    pub regenerate_ms: f32,
    /// Its modal (sustained) abilities switched on, as `Engine_SetModalAbilityGUI` set them
    /// (effect_upkeep_h's upkeep effect does on its apply and its removal); read by
    /// `IsModalAbilityActive`.
    pub modal: std::collections::HashSet<i32>,
}

/// An object's property of a value type, as `GetCreatureProperty` answers it, without
/// properties.gda's rows at hand (properties.rs's stand-ins), for tests; the script functions
/// have the rows (`Functions::property`).
#[cfg(test)]
pub(crate) fn property(o: &crate::world::Object, property: i32, kind: i32) -> f32 {
    crate::properties::get(&crate::properties::Rows::new(), o, property, kind)
}

/// Whether `b` is hostile to `a`: `b`'s reaction override where set, else their groups'.
pub fn hostile_to(world: &World, a: u32, b: u32) -> bool {
    let group = |id| world.get(id).and_then(|o| o.state.get("group")).copied().unwrap_or(0);
    match world.get(b).and_then(|o| o.state.get("reaction_override")) {
        Some(&v) if v >= 0 => v != 0,
        _ => world.hostile(group(a), group(b)),
    }
}

impl Functions<'_> {
    /// An object's property as the engine answers it (properties.rs); 0 for no object.
    pub(crate) fn property(&mut self, o: u32, p: i32, kind: i32) -> Option<f32> {
        let rows = self.property_rows();
        self.world.get(o).map(|o| crate::properties::get(&rows, o, p, kind))
    }

    /// Sets an object's property as `SetCreatureProperty` does.
    pub(crate) fn set_property(&mut self, o: u32, p: i32, kind: i32, value: f32) {
        let rows = self.property_rows();
        if let Some(o) = self.world.get_mut(o) {
            crate::properties::set(&rows, o, p, kind, value);
        }
    }

    /// Adds to an object's property as `UpdateCreatureProperty` does.
    pub(crate) fn update_property(&mut self, o: u32, p: i32, kind: i32, delta: f32) {
        let rows = self.property_rows();
        if let Some(o) = self.world.get_mut(o) {
            crate::properties::update(&rows, o, p, kind, delta);
        }
    }

    fn creature_data(&self, o: u32) -> Option<&CreatureData> {
        self.world.get(o).map(|o| &o.creature)
    }

    fn creature_data_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        self.world.get_mut(o).map(|o| &mut o.creature)
    }

    /// Whether a creature perceives a hostile, living one.
    fn perceives_hostiles(&self, o: u32) -> bool {
        self.creature_data(o).is_some_and(|c| {
            c.perceived
                .iter()
                .any(|&p| self.world.get(p).is_some_and(|p| !p.dead) && hostile_to(self.world, o, p))
        })
    }

    fn tactic(&self, o: u32, index: i32) -> Tactic {
        self.creature_data(o)
            .and_then(|c| c.tactics.get(&index))
            .copied()
            .unwrap_or_default()
    }

    /// A combat function by its number (one `arity` lists).
    pub(crate) fn combat_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Properties.
            233 => {
                // GetHealth: -1 for no object.
                let o = m.pop_object()?;
                let v = self.property(o, HEALTH, CURRENT).map_or(-1, |v| v as i32);
                m.push(Value::Int(v));
            }
            236 | 241 | 245 => {
                // SetMaxHealth, SetCreatureMaxStamina, SetCreatureMaxMana: the base such that the
                // total is as asked, the current no more (stamina and mana one property).
                let o = m.pop_object()?;
                let n = m.pop_int()? as f32;
                let p = if command == 236 { HEALTH } else { MANA_STAMINA };
                if let (Some(total), Some(base)) = (self.property(o, p, TOTAL), self.property(o, p, BASE)) {
                    // The base less what the modifier and the engine's share add to it.
                    self.set_property(o, p, BASE, n - (total - base));
                }
            }
            242 | 244 | 238 | 240 => {
                // GetCreatureMana, GetCreatureMaxMana, GetCreatureStamina, GetCreatureMaxStamina.
                let o = m.pop_object()?;
                let kind = if command == 242 || command == 238 {
                    CURRENT
                } else {
                    TOTAL
                };
                let v = self.property(o, MANA_STAMINA, kind).map_or(0, |v| v as i32);
                m.push(Value::Int(v));
            }
            243 | 239 => {
                // SetCreatureMana, SetCreatureStamina: one property, one function in the exe.
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                self.set_property(o, MANA_STAMINA, CURRENT, n as f32);
            }
            741 => {
                // UpdateCreatureProperty: adds to a current or a modifier; the others are not
                // updated (its doc comment).
                let o = m.pop_object()?;
                let p = m.pop_int()?;
                let delta = m.pop_float()?;
                let kind = m.pop_int()?;
                self.update_property(o, p, kind, delta);
            }
            248 => {
                let o = m.pop_object()?;
                let p = m.pop_int()?;
                let kind = m.pop_int()?;
                let v = self.property(o, p, kind).map_or(0, |v| v as i32);
                m.push(Value::Int(v));
            }
            333 => {
                // ClearCreatureProperties: health 1, every other property 0 (its doc comment);
                // no event is raised for the change.
                let o = m.pop_object()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.properties.clear();
                    o.properties.insert((HEALTH, BASE), 1.0);
                    o.properties.insert((HEALTH, CURRENT), 1.0);
                }
            }

            // The threat table.
            201 => {
                let o = m.pop_object()?;
                let n = self.creature_data(o).map_or(0, |c| c.threat.len());
                m.push(Value::Int(n as i32));
            }
            200 | 199 => {
                let o = m.pop_object()?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                let entry = self.creature_data(o).and_then(|c| c.threat.get(i)).copied();
                m.push(match command {
                    200 => Value::Object(entry.map_or(OBJECT_INVALID, |e| e.0)),
                    _ => Value::Float(entry.map_or(0.0, |e| e.1)),
                });
            }
            198 => {
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                let v = self
                    .creature_data(o)
                    .and_then(|c| c.threat.iter().find(|e| e.0 == enemy))
                    .map_or(0.0, |e| e.1);
                m.push(Value::Float(v));
            }
            204 => {
                // An enemy's threat changed, the table kept most hated first (an entry that
                // falls to 0 or below is kept: whether the engine drops it is not read).
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                let change = m.pop_float()?;
                if self.world.get(enemy).is_none() {
                    return Ok(());
                }
                if let Some(c) = self.creature_data_mut(o) {
                    match c.threat.iter_mut().find(|e| e.0 == enemy) {
                        Some(e) => e.1 += change,
                        None => c.threat.push((enemy, change)),
                    }
                    c.threat.sort_by(|a, b| b.1.total_cmp(&a.1));
                }
            }
            202 => {
                let o = m.pop_object()?;
                if let Some(c) = self.creature_data_mut(o) {
                    c.threat.clear();
                }
            }
            203 => {
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                if let Some(c) = self.creature_data_mut(o) {
                    c.threat.retain(|e| e.0 != enemy);
                }
            }

            // Perception: the list is kept by perception.rs's update (the host calls it) and
            // TriggerPerception. GetNearestObject*'s nCheckPerceived is not read against it
            // (creature.rs: every object counts as perceived there).
            170 => {
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let creature = |id| self.world.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
                let yes = creature(a) && creature(b) && self.creature_data(a).is_some_and(|c| c.perceived.contains(&b));
                m.push(Value::Int(yes.into()));
            }
            164 => {
                let o = m.pop_object()?;
                let yes = self.perceives_hostiles(o);
                m.push(Value::Int(yes.into()));
            }
            165 => {
                // The creature's party: the player's for a member of it, else itself alone.
                let o = m.pop_object()?;
                let party = if crate::party::in_party(self.world, o) {
                    crate::party::members(self.world)
                } else {
                    vec![o]
                };
                let yes = party.into_iter().any(|p| self.perceives_hostiles(p));
                m.push(Value::Int(yes.into()));
            }
            166 => {
                // Perceived if alive, not itself, in its area and within the visual radius; one
                // newly perceived is announced with EVENT_TYPE_PERCEPTION_APPEAR, as the update
                // announces it (inferred: the engine's TriggerPerception is not read).
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let seen = match (self.world.get(a), self.world.get(b)) {
                    (Some(x), Some(y)) => {
                        let d = (0..3).map(|i| (x.position[i] - y.position[i]).powi(2)).sum::<f32>();
                        a != b && !y.dead && x.area == y.area && d <= VISUAL_RADIUS * VISUAL_RADIUS
                    }
                    _ => false,
                };
                if seen {
                    crate::perception::appear(self.world, a, b);
                }
                m.push(Value::Int(seen.into()));
            }
            169 => {
                let o = m.pop_object()?;
                let hostile_only = m.pop_int()? != 0;
                let list = self.creature_data(o).map_or(Vec::new(), |c| c.perceived.clone());
                let found = list
                    .into_iter()
                    .filter(|&p| self.world.get(p).is_some())
                    .filter(|&p| !hostile_only || hostile_to(self.world, o, p))
                    .map(Value::Object)
                    .collect();
                m.push(Value::Array(OBJECTS, found));
            }
            446 => {
                let o = m.pop_object()?;
                if let Some(c) = self.creature_data_mut(o) {
                    c.perceived.clear();
                    c.announced.clear();
                }
            }

            // Combat, not played: no target, no melee ring.
            522 => {
                m.pop_object()?;
                m.push(Value::Object(OBJECT_INVALID));
            }
            205 => {
                for _ in 0..5 {
                    m.pop()?;
                }
                m.push(Value::Array(OBJECTS, Vec::new()));
            }

            // Cooldowns, against the world's clock.
            195 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let tag = m.pop_string()?.to_ascii_lowercase();
                let now = self.world.now;
                let left = self
                    .creature_data(o)
                    .and_then(|c| c.cooldowns.get(&(ability, tag)))
                    .map_or(0.0, |&end| (end - now).max(0.0));
                m.push(Value::Float(left as f32));
            }
            194 => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let seconds = m.pop_float()?;
                let tag = m.pop_string()?.to_ascii_lowercase();
                let end = self.world.now + f64::from(seconds.max(0.0));
                if let Some(c) = self.creature_data_mut(o) {
                    c.cooldowns.insert((ability, tag), end);
                }
            }

            // Abilities.
            859 => {
                // GetAbilityList (oCreature, nAbilityType, bOnCooldownOnly), registered by the exe
                // and not declared in script.ldf (lib-agent-2's reading, the names theirs): the
                // creature's abilities of an ABILITY_TYPE_* (0 for talents, spells and skills
                // together; items or another type none), by abi_base's AbilityType; with the
                // third, only those still cooling down. The exe first asks the creature
                // ForScript_IsAbilityAvailable, which is not read; it is taken to pass.
                let o = m.pop_object()?;
                let kind = m.pop_int()?;
                let cooling = m.pop_int()? != 0;
                let data = self.data;
                let type_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
                let now = self.world.now;
                let mut found: Vec<i32> = self.world.get(o).map_or(Vec::new(), |c| {
                    c.abilities
                        .iter()
                        .copied()
                        .filter(|&a| match kind {
                            0 => matches!(type_of(a), Some(1..=3)),
                            1..=3 => type_of(a) == Some(kind),
                            _ => false,
                        })
                        .filter(|&a| !cooling || c.creature.cooldowns.iter().any(|((b, _), &end)| *b == a && end > now))
                        .collect()
                });
                found.sort_unstable();
                m.push(Value::Array(INTS, found.into_iter().map(Value::Int).collect()));
            }
            610 => {
                // Whether a point could be spent on it: its prerequisites (abi_base's and the
                // class's lists) are not read, so none is offered.
                m.pop_object()?;
                m.pop_int()?;
                m.push(Value::Int(0));
            }
            615 => {
                // The abilities it has (creature.rs's), by abi_base's (m2da 1) AbilityType and
                // GUIType where a filter asks and the tables are at hand.
                let o = m.pop_object()?;
                let kind = m.pop_int()?;
                let gui = m.pop_int()?;
                let abilities: Vec<i32> = self
                    .world
                    .get(o)
                    .map_or(Vec::new(), |o| o.abilities.iter().copied().collect());
                let data = self.data;
                let column = |a: i32, c: &str| data.and_then(|d| d.m2da_int(1, c, a, ""));
                let n = abilities
                    .into_iter()
                    .filter(|&a| kind == 0 || column(a, "AbilityType") == Some(kind))
                    .filter(|&a| gui == 0 || column(a, "GUIType") == Some(gui))
                    .count();
                m.push(Value::Int(n as i32));
            }
            389 | 816 => {
                // In no area of effect (none is made yet); no ability conditioned off, abilities
                // not being used yet.
                m.pop_object()?;
                if command == 816 {
                    m.pop_int()?;
                }
                m.push(Value::Array(INTS, Vec::new()));
            }
            731 => {
                // Conjuring: no ability is used yet.
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            819 => {
                // CanUseConditionedAbility: abi_base's conditions (a shield, a melee weapon, ...)
                // are not checked, nothing being equipped yet, so none holds an ability back: TRUE,
                // as GetConditionedAbilities (816) turns none off. No shipped script calls it.
                m.pop_object()?;
                m.pop_int()?;
                m.pop_int()?;
                m.push(Value::Int(1));
            }

            // Tactics: kept as scripts set them; nothing plays them yet.
            772 | 365 => {
                let o = m.pop_object()?;
                let v = self
                    .creature_data(o)
                    .map_or(0, |c| if command == 772 { c.num_tactics } else { c.tactic_preset });
                m.push(Value::Int(v));
            }
            773 => {
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                m.pop_int()?; // bSendNotification: the interface's
                if let Some(c) = self.creature_data_mut(o) {
                    c.num_tactics = n.max(0);
                }
            }
            366 | 367 => {
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                if let Some(c) = self.creature_data_mut(o) {
                    if command == 366 {
                        c.tactic_preset = preset;
                    } else if !c.tactic_presets.contains(&preset) {
                        c.tactic_presets.push(preset);
                    }
                }
            }
            774..=778 => {
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = self.tactic(o, index);
                m.push(Value::Int(match command {
                    774 => t.enabled.into(),
                    775 => t.target_type,
                    776 => t.condition,
                    777 => t.command,
                    _ => t.param,
                }));
            }
            372 | 373 => {
                // The party member a per-follower tactic targets: SetTacticEntry sets none.
                m.pop_object()?;
                m.pop_int()?;
                m.push(Value::Object(OBJECT_INVALID));
            }
            374 => {
                m.pop_object()?;
                m.pop_int()?;
                m.push(Value::String("".into()));
            }
            319 => {
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = Tactic {
                    enabled: m.pop_int()? != 0,
                    target_type: m.pop_int()?,
                    condition: m.pop_int()?,
                    command: m.pop_int()?,
                    param: m.pop_int()?,
                };
                if let Some(c) = self.creature_data_mut(o) {
                    c.tactics.insert(index, t);
                }
            }

            // Weapons and appearance.
            354 => {
                // WEAPONSTYLE_NONE: items are not equipped yet (items.rs).
                m.pop_object()?;
                m.push(Value::Int(0));
            }
            693 | 701 | 703 | 699 | 700 => {
                // GetWeaponAttackRating, GetWeaponStrengthModifier, GetWeaponArmorPenetration,
                // GetWeaponBaseDamage, DEPRECATED_GetCreatureStrengthModifier: read from the
                // attacker's combat interaction data (their doc comments), which only an attack
                // under way has; no attack is made and no weapon equipped, so 0 (rules_h's
                // Rules_GetWeapon* take them as the weapon's own, nothing for none).
                for _ in 0..arity(command).expect("listed") {
                    m.pop()?;
                }
                m.push(if command == 699 || command == 700 {
                    Value::Int(0)
                } else {
                    Value::Float(0.0)
                });
            }
            273 => {
                // To the set asked, or the other of the two for INVALID_WEAPON_SET (-1); the
                // weapons change hands (items.rs).
                let o = m.pop_object()?;
                let set = m.pop_int()?;
                if let Some(now) = self
                    .world
                    .get(o)
                    .map(|o| o.state.get("weapon_set").copied().unwrap_or(0))
                {
                    let next = if set == 0 || set == 1 { set } else { 1 - now };
                    self.switch_weapon_set(o, next);
                }
            }
            178 => {
                // -1 goes back to the original; bSetAsOriginal makes this the original.
                let o = m.pop_object()?;
                let id = m.pop_int()?;
                let as_original = m.pop_int()? != 0;
                if let Some(o) = self.world.get_mut(o) {
                    let original = *o.creature.original_appearance.get_or_insert(o.appearance);
                    o.appearance = if id == -1 { original } else { id };
                    if as_original {
                        o.creature.original_appearance = Some(o.appearance);
                    }
                }
            }
            388 => {
                // Moving while a move command is under way.
                let o = m.pop_object()?;
                let moving = self.world.get(o).and_then(|o| o.current.as_ref()).is_some_and(|c| {
                    c.kind == crate::commands::MOVE_TO_LOCATION || c.kind == crate::commands::MOVE_TO_OBJECT
                });
                m.push(Value::Int(moving.into()));
            }

            // Death and bodies.
            184 => {
                // FALSE for a party member (its doc comment); else the template's NoPermDeath
                // turned round, where the host gives it ("no_perm_death").
                let o = m.pop_object()?;
                let can = !crate::party::in_party(self.world, o)
                    && self
                        .world
                        .get(o)
                        .is_some_and(|o| o.state.get("no_perm_death").copied().unwrap_or(0) == 0);
                m.push(Value::Int(can.into()));
            }
            827 => {
                // The body bag SpawnBodyBag left it (the exe's CCCreature +0x790), else none.
                let o = m.pop_object()?;
                m.push(Value::Object(body_bag(self.world, o)));
            }
            672 => {
                let o = m.pop_object()?;
                let force = m.pop_int()? != 0;
                spawn_body_bag(self.world, o, force);
            }
            729 => {
                // SetDead: the object's dead flag, which IsDead (game.rs) reads; nothing else is
                // done (no death event, no animation), as the doc comment has it.
                let o = m.pop_object()?;
                let dead = m.pop_int()? != 0;
                if let Some(o) = self.world.get_mut(o) {
                    o.dead = dead;
                }
            }

            // Combat and animation not played yet: their arguments taken, nothing done.
            // SetBodybagDecayDelay, PlayAdditiveAnimation,
            // SetAbilityResult (61 shipped scripts report an ability's resistance check and
            // projectile target to the engine with it; abilities are not played yet).
            698 | 196 | 715 => {
                for _ in 0..arity(command).expect("listed") {
                    m.pop()?;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The template of the placeable a body bag is (the exe's `gen_ip_bodybag`, which
/// `CCCreature::ForScript_SpawnBodyBag` names) and what the host needs of it here: its script
/// (the template's EventScript).
const BODY_BAG: &str = "gen_ip_bodybag";
const BODY_BAG_SCRIPT: &str = "placeable_core";

/// A creature's body bag, where SpawnBodyBag left one that is still there.
fn body_bag(world: &World, creature: u32) -> u32 {
    world
        .get(creature)
        .and_then(|o| o.state.get("body_bag"))
        .map(|&b| b as u32)
        .filter(|&b| world.get(b).is_some())
        .unwrap_or(OBJECT_INVALID)
}

/// Whether a creature has anything to loot: money, or a droppable item carried or worn (the
/// exe's `0x006A90D0`, which counts money and two item lists by a test; that the test is the
/// droppable flag and the lists the backpack and the equipment is inferred).
fn has_loot(world: &World, o: &crate::world::Object) -> bool {
    o.state.get("money").is_some_and(|&m| m > 0)
        || o.inventory
            .iter()
            .chain(o.equipped.values())
            .chain(o.weapon_sets.values())
            .any(|&i| world.get(i).and_then(|i| i.item.as_ref()).is_some_and(|i| i.droppable))
}

/// SpawnBodyBag, as `CCCreature::ForScript_SpawnBodyBag` (`0x006A91E0`, read here): unless
/// forced, only for a creature dead and with loot or a bag already (its +0x2D8, some other
/// refusal, is not read). The bag is the placeable `gen_ip_bodybag` at the creature's place and
/// facing, active, made once and moved there again after; the creature keeps its body bag and the
/// bag its creature (+0x664 on the placeable: kept as "body_bag_of"). Nothing moves into it here
/// (the bag's slot 0x130 only copies the creature's name, lib-agent-2's reading): the creature's
/// droppable items, backpack then worn, and its money go into the bag when it is opened or the
/// corpse decays (0x006B9620), which is not played yet. Nothing for a creature in no area. The bag
/// is the script world's: drawing it is the host's.
fn spawn_body_bag(world: &mut World, creature: u32, force: bool) {
    let Some(o) = world.get(creature) else { return };
    if o.kind != ObjectType::Creature || world.get(o.area).is_none() {
        return;
    }
    let bag = body_bag(world, creature);
    if !force && !(o.dead && (has_loot(world, o) || bag != OBJECT_INVALID)) {
        return;
    }
    let (area, position, facing) = (o.area, o.position, o.facing);
    let bag = if bag == OBJECT_INVALID {
        world.add(ObjectType::Placeable, BODY_BAG, BODY_BAG, area, position)
    } else {
        bag
    };
    if let Some(b) = world.get_mut(bag) {
        b.area = area;
        b.position = position;
        b.facing = facing;
        b.active = true;
        b.script = BODY_BAG_SCRIPT.to_owned();
        b.state.insert("interactive", 1);
        b.state.insert("body_bag_of", creature as i32);
    }
    if let Some(o) = world.get_mut(creature) {
        o.state.insert("body_bag", bag as i32);
    }
}

/// The arguments the combat functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        // GetHealth, GetCreatureMana, GetCreatureMaxMana, GetThreatTableSize, ClearThreatTable,
        // IsPerceivingHostiles, IsPartyPerceivingHostiles, ClearPerceptionList, GetAttackTarget,
        // GetAbilitiesDueToAOEs, IsConjuring, GetNumTactics, GetTacticPresetID, GetWeaponStyle,
        // IsMoving, GetCanDiePermanently, GetCreatureBodyBag
        233 | 242 | 244 | 201 | 202 | 164 | 165 | 446 | 522 | 389 | 731 | 772 | 365 | 354 | 388 | 184 | 827 => 1,
        // GetCreatureStamina, GetCreatureMaxStamina, ClearCreatureProperties,
        // DEPRECATED_GetCreatureStrengthModifier
        238 | 240 | 333 | 700 => 1,
        // SetCreatureMaxStamina, SetCreatureMaxMana, GetWeaponAttackRating, GetWeaponBaseDamage,
        // GetWeaponStrengthModifier, SetDead
        241 | 245 | 693 | 699 | 701 | 729 => 2,
        // GetWeaponArmorPenetration, SetAbilityResult, CanUseConditionedAbility
        703 | 715 | 819 => 3,
        // SetMaxHealth, SetCreatureMana, SetCreatureStamina, GetThreatEnemy, GetThreatValueBy*,
        // ClearEnemyThreat, IsPerceiving, TriggerPerception, GetPerceivedCreatureList,
        // IsAbilityAvailable, GetConditionedAbilities, Set/AddTacticPresetID, the tactic getters,
        // SwitchWeaponSet, SetBodybagDecayDelay, SpawnBodyBag (SetAttackDuration and
        // SetAimLoopDuration are attack.rs's)
        236
        | 243
        | 239
        | 200
        | 199
        | 198
        | 203
        | 170
        | 166
        | 169
        | 610
        | 816
        | 366
        | 367
        | 774..=778
        | 372
        | 373
        | 374
        | 273
        | 698
        | 672 => 2,
        // GetCreatureAttribute, UpdateThreatTable, GetRemainingCooldown, GetAbilityCount,
        // SetNumTactics, SetAppearanceType, PlayAdditiveAnimation
        248 | 204 | 195 | 615 | 773 | 178 | 196 => 3,
        859 => 3,       // GetAbilityList, not in script.ldf (the exe's registration)
        741 | 194 => 4, // UpdateCreatureProperty, SetCooldown
        205 => 5,       // GetCreaturesInMeleeRing (SetAttackResult is attack.rs's)
        319 => 7,       // SetTacticEntry
        _ => return None,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::machine::{Op, Script};

    /// Calls a script function with its arguments (the first first) as `caller`, and returns
    /// what it left on the stack.
    pub(crate) fn call(world: &mut World, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        machine.run(&script, &mut Functions::new(world)).unwrap();
        machine.stack().to_vec()
    }

    fn creature(world: &mut World) -> u32 {
        let area = world.add(ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        world.add(ObjectType::Creature, "c", "c", area, [0.0; 3])
    }

    use Value::{Float as F, Int as I, Object as O};

    #[test]
    fn health_and_mana() {
        let mut w = World::default();
        let c = creature(&mut w);
        // GetHealth of nothing is -1; a creature's health 1 before anything sets it (its Min).
        assert_eq!(call(&mut w, c, 233, &[O(OBJECT_INVALID)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(1)]);
        // A maximum of 50 does not fill the current (the scripts' spawn does); set, then -20.
        call(&mut w, c, 236, &[O(c), I(50)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(1)]);
        call(&mut w, c, 740, &[O(c), I(HEALTH), F(50.0), I(CURRENT)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(50)]);
        call(&mut w, c, 741, &[O(c), I(HEALTH), F(-20.0), I(CURRENT)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(30)]);
        assert_eq!(call(&mut w, c, 248, &[O(c), I(HEALTH), I(TOTAL)]), [I(50)]);
        // GetCreatureProperty (game.rs) reads the same.
        assert_eq!(call(&mut w, c, 738, &[O(c), I(HEALTH), I(CURRENT)]), [F(30.0)]);
        // A lower maximum takes the current down with it; no current below 0.
        call(&mut w, c, 236, &[O(c), I(20)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(20)]);
        call(&mut w, c, 741, &[O(c), I(HEALTH), F(-100.0), I(CURRENT)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(0)]);
        // Mana is held to its total: 0 before a maximum is given; stamina is the same property.
        call(&mut w, c, 243, &[O(c), I(15)]);
        assert_eq!(call(&mut w, c, 242, &[O(c)]), [I(0)]);
        call(&mut w, c, 740, &[O(c), I(MANA_STAMINA), F(10.0), I(BASE)]);
        call(&mut w, c, 239, &[O(c), I(15)]);
        assert_eq!(call(&mut w, c, 242, &[O(c)]), [I(10)]);
        assert_eq!(call(&mut w, c, 244, &[O(c)]), [I(10)]);
    }

    #[test]
    fn stamina_cleared_and_dead() {
        let mut w = World::default();
        let c = creature(&mut w);
        // A maximum of stamina; the current set above it is held to it, and is the mana too.
        call(&mut w, c, 241, &[O(c), I(40)]);
        assert_eq!(call(&mut w, c, 240, &[O(c)]), [I(40)]);
        call(&mut w, c, 239, &[O(c), I(55)]);
        assert_eq!(call(&mut w, c, 238, &[O(c)]), [I(40)]);
        assert_eq!(call(&mut w, c, 242, &[O(c)]), [I(40)]);
        // A lower maximum of mana takes the current down with it.
        call(&mut w, c, 245, &[O(c), I(25)]);
        assert_eq!(call(&mut w, c, 244, &[O(c)]), [I(25)]);
        assert_eq!(call(&mut w, c, 238, &[O(c)]), [I(25)]);
        // ClearCreatureProperties: health 1, the rest 0.
        call(&mut w, c, 236, &[O(c), I(50)]);
        call(&mut w, c, 333, &[O(c)]);
        assert_eq!(call(&mut w, c, 233, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 240, &[O(c)]), [I(0)]);
        // SetDead and IsDead.
        call(&mut w, c, 729, &[O(c), I(1)]);
        assert_eq!(call(&mut w, c, 237, &[O(c)]), [I(1)]);
        call(&mut w, c, 729, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 237, &[O(c)]), [I(0)]);
        // No attack under way: the weapons' values are 0.
        assert_eq!(call(&mut w, c, 693, &[O(c), I(1)]), [F(0.0)]);
        assert_eq!(call(&mut w, c, 699, &[O(c), I(1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 819, &[O(c), I(10), I(-1)]), [I(1)]);
    }

    #[test]
    fn threat_table() {
        let mut w = World::default();
        let c = creature(&mut w);
        let a = w.add(ObjectType::Creature, "a", "a", w.module(), [0.0; 3]);
        let b = w.add(ObjectType::Creature, "b", "b", w.module(), [0.0; 3]);
        call(&mut w, c, 204, &[O(c), O(a), F(5.0)]);
        call(&mut w, c, 204, &[O(c), O(b), F(3.0)]);
        call(&mut w, c, 204, &[O(c), O(b), F(4.0)]);
        assert_eq!(call(&mut w, c, 201, &[O(c)]), [I(2)]);
        // The most hated first.
        assert_eq!(call(&mut w, c, 200, &[O(c), I(0)]), [O(b)]);
        assert_eq!(call(&mut w, c, 199, &[O(c), I(1)]), [F(5.0)]);
        assert_eq!(call(&mut w, c, 198, &[O(c), O(b)]), [F(7.0)]);
        assert_eq!(call(&mut w, c, 200, &[O(c), I(5)]), [O(OBJECT_INVALID)]);
        call(&mut w, c, 203, &[O(c), O(b)]);
        assert_eq!(call(&mut w, c, 200, &[O(c), I(0)]), [O(a)]);
        call(&mut w, c, 202, &[O(c)]);
        assert_eq!(call(&mut w, c, 201, &[O(c)]), [I(0)]);
    }

    #[test]
    fn cooldowns_expire() {
        let mut w = World::default();
        let c = creature(&mut w);
        let s = |t: &str| Value::String(Arc::from(t));
        call(&mut w, c, 194, &[O(c), I(10), F(6.0), s("")]);
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("")]), [F(6.0)]);
        // Another item's is its own.
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("ring")]), [F(0.0)]);
        w.now = 4.0;
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("")]), [F(2.0)]);
        w.now = 7.0;
        assert_eq!(call(&mut w, c, 195, &[O(c), I(10), s("")]), [F(0.0)]);
    }

    #[test]
    fn perception_tactics_and_appearance() {
        let mut w = World::default();
        let c = creature(&mut w);
        let area = w.get(c).unwrap().area;
        let near = w.add(ObjectType::Creature, "n", "n", area, [10.0, 0.0, 0.0]);
        let far = w.add(ObjectType::Creature, "f", "f", area, [100.0, 0.0, 0.0]);
        w.get_mut(near).unwrap().state.insert("group", 1);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(far)]), [I(0)]);
        assert_eq!(call(&mut w, c, 166, &[O(c), O(near)]), [I(1)]);
        assert_eq!(call(&mut w, c, 170, &[O(c), O(near)]), [I(1)]);
        assert_eq!(call(&mut w, c, 164, &[O(c)]), [I(1)]);
        // Not hostile once overridden.
        call(&mut w, c, 471, &[O(near), I(0)]);
        assert_eq!(call(&mut w, c, 169, &[O(c), I(1)]), [Value::Array(OBJECTS, vec![])]);
        call(&mut w, c, 446, &[O(c)]);
        assert_eq!(call(&mut w, c, 170, &[O(c), O(near)]), [I(0)]);
        // Tactics.
        call(&mut w, c, 773, &[O(c), I(6), I(0)]);
        call(&mut w, c, 319, &[O(c), I(1), I(1), I(2), I(3), I(4), I(5)]);
        assert_eq!(call(&mut w, c, 772, &[O(c)]), [I(6)]);
        assert_eq!(call(&mut w, c, 774, &[O(c), I(1)]), [I(1)]);
        assert_eq!(call(&mut w, c, 778, &[O(c), I(1)]), [I(5)]);
        assert_eq!(call(&mut w, c, 776, &[O(c), I(2)]), [I(0)]);
        // The weapon set flips; the appearance goes back to the original.
        call(&mut w, c, 273, &[O(c), I(-1)]);
        assert_eq!(call(&mut w, c, 167, &[O(c)]), [I(1)]);
        call(&mut w, c, 178, &[O(c), I(42), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(42)]);
        call(&mut w, c, 178, &[O(c), I(-1), I(0)]);
        assert_eq!(call(&mut w, c, 150, &[O(c)]), [I(0)]);
        call(&mut w, c, 264, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, 263, &[O(c)]), [I(2)]);
    }

    #[test]
    fn print_integer_is_not_a_state() {
        // STATES' 0 ("no getter") once took PrintInteger (0) for a setter.
        let mut w = World::default();
        let c = creature(&mut w);
        call(&mut w, c, 0, &[I(7), I(0)]);
    }

    #[test]
    fn each_number_answered_once() {
        let modules: [fn(u16) -> Option<u8>; 4] = [
            crate::game::arity,
            crate::creature::arity,
            crate::combat::arity,
            crate::party::arity,
        ];
        for command in 0..=1000u16 {
            let n = modules.iter().filter(|a| a(command).is_some()).count();
            assert!(n <= 1, "{command} answered {n} times");
        }
    }

    /// abi_base's AbilityType alone: ability 10 a talent (1), 20 a spell (2), 30 an item's (4).
    struct Abilities;

    impl crate::game::Data for Abilities {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let kind = match row {
                10 => 1,
                20 => 2,
                30 => 4,
                _ => return None,
            };
            (table == 1 && column == "AbilityType").then_some(kind)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    #[test]
    fn ability_lists_by_type_and_cooldown() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().abilities.extend([10, 20, 30]);
        let list = |w: &mut World, kind: i32, cooling: i32| {
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(I(cooling)),
                    Op::Const(I(kind)),
                    Op::Const(O(c)),
                    Op::Action { command: 859, args: 3 },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            let mut f = Functions::new(w);
            f.data = Some(&Abilities);
            machine.run(&script, &mut f).unwrap();
            machine.stack().to_vec()
        };
        assert_eq!(list(&mut w, 0, 0), [Value::Array(INTS, vec![I(10), I(20)])]);
        assert_eq!(list(&mut w, 2, 0), [Value::Array(INTS, vec![I(20)])]);
        assert_eq!(list(&mut w, 4, 0), [Value::Array(INTS, vec![])]);
        // SetCooldown on the talent for 5 s: it alone is cooling down, until the 5 s are up.
        call(&mut w, c, 194, &[O(c), I(10), F(5.0), Value::String("".into())]);
        assert_eq!(list(&mut w, 0, 1), [Value::Array(INTS, vec![I(10)])]);
        w.now = 5.0;
        assert_eq!(list(&mut w, 0, 1), [Value::Array(INTS, vec![])]);
    }

    fn item(world: &mut World, holder: u32, droppable: bool) -> u32 {
        let area = world.get(holder).unwrap().area;
        let id = world.add(ObjectType::Item, "i", "i", area, [0.0; 3]);
        world.get_mut(id).unwrap().item = Some(crate::items::ItemData {
            base_item: 1,
            material: 0,
            material_progress: 0,
            stack: 1,
            owner: holder,
            droppable,
            stealable: false,
            indestructible: false,
            irremovable: false,
            plot: false,
            unique: false,
            damaged: false,
            heraldry: 0,
            value: 0,
            ability: 0,
            applied: Vec::new(),
        });
        world.get_mut(holder).unwrap().inventory.push(id);
        id
    }

    #[test]
    fn body_bag_spawned_for_the_dead_with_loot() {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c).unwrap().position = [3.0, 4.0, 5.0];
        // Alive, or dead with nothing to loot: no bag (unless forced).
        call(&mut w, c, 672, &[O(c), I(0)]);
        w.get_mut(c).unwrap().dead = true;
        call(&mut w, c, 672, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 827, &[O(c)]), [O(OBJECT_INVALID)]);
        // Dead with a droppable item: a bag at its place, empty: its items stay on the creature
        // until the bag is opened or the corpse decays.
        let kept = item(&mut w, c, false);
        let loot = item(&mut w, c, true);
        call(&mut w, c, 672, &[O(c), I(0)]);
        let [O(bag)] = call(&mut w, c, 827, &[O(c)])[..] else {
            panic!()
        };
        let b = w.get(bag).unwrap();
        assert_eq!(
            (b.kind, b.resref.as_str(), b.position),
            (ObjectType::Placeable, BODY_BAG, [3.0, 4.0, 5.0])
        );
        assert!(b.inventory.is_empty());
        assert_eq!(w.get(loot).unwrap().item.as_ref().unwrap().owner, c);
        assert_eq!(w.get(c).unwrap().inventory, [kept, loot]);
        // Spawned again, the same bag; forced, a living creature gets one too.
        call(&mut w, c, 672, &[O(c), I(0)]);
        assert_eq!(call(&mut w, c, 827, &[O(c)]), [O(bag)]);
        let living = creature(&mut w);
        call(&mut w, living, 672, &[O(living), I(1)]);
        assert_ne!(call(&mut w, living, 827, &[O(living)]), [O(OBJECT_INVALID)]);
        // A bag destroyed is no longer its creature's.
        w.destroy(bag);
        assert_eq!(call(&mut w, c, 827, &[O(c)]), [O(OBJECT_INVALID)]);
    }
}
