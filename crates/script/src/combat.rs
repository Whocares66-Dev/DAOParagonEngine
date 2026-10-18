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

/// script.ldf's `EVENT_TYPE_LOAD_TACTICS_PRESET`.
const LOAD_TACTICS_PRESET: i32 = 83;

/// A creature's cast record as `SetAbilityResult` fills it (the exe's 0x50-byte record behind
/// creature+0xB54: DAOLib dev/script_commands/spells_combat.md).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CastRecord {
    /// Its current command's int 0, the ability (+0).
    pub ability: i32,
    /// nResistanceCheckResult (+8), ABILITY_CAST_IMPACT's int 1.
    pub resistance: i32,
    /// nProjectileTarget (+0x40); what reads it is not read.
    pub projectile_target: i32,
}

/// An enemy's threat changed, as `UpdateThreatTable` (0x00741D80, DAOLib
/// dev/script_commands/threatsystem.md) changes the table: an entry's threat never below 0; a
/// new enemy appended with its change (at least 0), but at 5 entries only if its change is at
/// least the fifth's; then sorted, most hated first, and, if there were more than 5 before, the
/// entry at the old size's last index erased (the exe's cap, off by one: the table reaches 6, and a
/// 7th newcomer erases the 6th-ranked, not itself). The exe's sort is not stable; this one is.
pub(crate) fn update_threat(table: &mut Vec<(u32, f32)>, enemy: u32, change: f32) {
    let n = table.len();
    match table.iter().rposition(|e| e.0 == enemy) {
        Some(i) => table[i].1 = (table[i].1 + change).max(0.0),
        None if n == 5 && change < table[4].1 => return,
        None => table.push((enemy, change.max(0.0))),
    }
    table.sort_by(|a, b| b.1.total_cmp(&a.1));
    if n > 5 {
        table.remove(n - 1);
    }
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
    /// Whether each one perceived was hostile when last announced (APPEAR) (perception.rs).
    pub announced: HashMap<u32, bool>,
    /// Those perceived whose hostility a change of group or of group hostility may have changed,
    /// to be announced again at the next perception update (the exe's pending list, +0xC28:
    /// DAOLib dev/script_commands/reaction.md).
    pub pending: Vec<u32>,
    /// How far it perceives newcomers, in metres; 0 for perception.rs's default (the engine's
    /// source of the value is not read). The host sets it.
    pub perception_range: f32,
    /// Its tactics by index, how many it may have, its preset and the presets added it.
    pub tactics: BTreeMap<i32, Tactic>,
    pub num_tactics: i32,
    pub tactic_preset: i32,
    pub tactic_presets: Vec<i32>,
    /// #34: its party AI switched off (the tactics' `Enabled` false, +0x5C; party.rs's
    /// `party_ai`).
    pub party_ai_off: bool,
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
    /// Its cast record, as `SetAbilityResult` last filled it.
    pub cast: Option<CastRecord>,
    /// Its modal (sustained) abilities switched on, as `Engine_SetModalAbilityGUI` set them
    /// (effect_upkeep_h's upkeep effect does on its apply and its removal); read by
    /// `IsModalAbilityActive`.
    pub modal: std::collections::HashSet<i32>,
    /// The passives applied to its property modifiers, by ability, what each added
    /// (properties.rs, `sync_passives`).
    pub passives: BTreeMap<i32, Vec<(i32, f32)>>,
    /// The weapon condition its conditional passives were last applied for (the stats' +0x1B8:
    /// 1 one weapon, 2 weapon and shield, 4 two-handed, 8 dual melee, 16 ranged or staff, 0xFF
    /// none; properties.rs, `passive_condition`); none before the first equip or unequip (its
    /// initial value is not read: taken as 0xFF, none).
    pub passive_condition: Option<i32>,
    /// Whether `ScaleEquippedItems` has scaled its items (the exe's ItemsScaled, +0xCC4, saved as
    /// SavegameCreatureItemsScaled): a later call with level 0 does nothing (items.rs).
    pub items_scaled: bool,
}

/// The default float answer of the weapon getters' shared handler (0x0066A3B0): -0.1, the
/// constant at 0x00B0839C.
const WEAPON_DEFAULT: f32 = -0.1;

/// An object's property of a value type, as `GetCreatureProperty` answers it, without
/// properties.gda's rows at hand (properties.rs's stand-ins), for tests; the script functions
/// have the rows (`Functions::property`).
#[cfg(test)]
pub(crate) fn property(o: &crate::world::Object, property: i32, kind: i32) -> f32 {
    crate::properties::get(&crate::properties::Rows::new(), o, property, kind)
}

/// Whether `a` and `b` are hostile, as the exe's IsObjectHostile (0x0064B900, DAOLib
/// dev/script_commands/reaction.md) answers it: never unless both are creatures; of different
/// groups, where either has a reaction override (SetReactionOverride), hostile if either's is 1
/// exactly; else, and always within one group, their groups' hostility.
pub fn hostile_to(world: &World, a: u32, b: u32) -> bool {
    let (Some(x), Some(y)) = (world.get(a), world.get(b)) else {
        return false;
    };
    if x.kind != ObjectType::Creature || y.kind != ObjectType::Creature {
        return false;
    }
    let group = |o: &crate::world::Object| o.state.get("group").copied().unwrap_or(0);
    let over = |o: &crate::world::Object| o.state.get("reaction_override").copied();
    let (gx, gy) = (group(x), group(y));
    if gx != gy && (over(x).is_some() || over(y).is_some()) {
        return over(x) == Some(1) || over(y) == Some(1);
    }
    world.hostile(gx, gy)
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

    /// A creature's own data; none for any other object (the exe's handlers find the creature
    /// with `GetCreatureById`, null for anything else).
    fn creature_only_mut(&mut self, o: u32) -> Option<&mut CreatureData> {
        self.world
            .get_mut(o)
            .filter(|o| o.kind == ObjectType::Creature)
            .map(|o| &mut o.creature)
    }

    fn is_creature(&self, o: u32) -> bool {
        self.world.get(o).is_some_and(|o| o.kind == ObjectType::Creature)
    }

    /// Whether a creature has a tactic at `index`, counted from 1 to its number of tactics (the
    /// exe's entry by index, 0x007ADCF0, takes index - 1 unsigned).
    fn has_tactic(&self, o: u32, index: i32) -> bool {
        self.is_creature(o)
            && self
                .creature_data(o)
                .is_some_and(|c| (1..=c.num_tactics).contains(&index))
    }

    /// Whether `SetTacticEntry` takes a tactic (0x006615F0, DAOLib
    /// dev/script_commands/Party.md): the FollowerAI column non-zero at the condition's row of
    /// TacticsConditions (137), at its ConditionBase's row of the base conditions (139), at the
    /// target type's row of 140 and at the command type's of 141. The exe's further test of the
    /// command against the creature's abilities and items (0x007B0040, its lists not read) is not
    /// made. With no tables at hand every tactic is taken.
    fn tactic_allowed(&self, t: &Tactic) -> bool {
        let Some(d) = self.data else { return true };
        let ai = |table: i32, row: i32| d.m2da_int(table, "FollowerAI", row, "").unwrap_or(0) != 0;
        let base = d.m2da_int(137, "ConditionBase", t.condition, "").unwrap_or(0);
        ai(137, t.condition) && ai(139, base) && ai(140, t.target_type) && ai(141, t.command)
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
                // ClearCreatureProperties (0x00795C10): each property's base, and a depletable's
                // current, back to its default, max(Min, 0) (health's Min 1); the modifiers, the
                // passives' and the items' stats among them, kept (read in the exe by
                // lib-agent-2, 2026-10-18, lib-agent-2-scalepass.md). No event is raised.
                let o = m.pop_object()?;
                if let Some(o) = self.world.get_mut(o) {
                    o.properties.retain(|&(_, kind), _| kind == crate::properties::MODIFIER);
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
                // UpdateThreatTable (0x00741D80, DAOLib dev/script_commands/threatsystem.md), on a
                // creature alone; the enemy is not checked (an invalid one is an entry too).
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                let change = m.pop_float()?;
                if let Some(c) = self.creature_only_mut(o) {
                    update_threat(&mut c.threat, enemy, change);
                }
            }
            202 => {
                // ClearThreatTable (0x00673030): emptied, no event.
                let o = m.pop_object()?;
                if let Some(c) = self.creature_only_mut(o) {
                    c.threat.clear();
                }
            }
            203 => {
                // ClearEnemyThreat (0x00741900): the enemy's entry erased; the rest not sorted again.
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                if let Some(c) = self.creature_only_mut(o) {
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
                // #34: GetNumTactics (0x0066D580) answers 0 while the party AI is off.
                let o = m.pop_object()?;
                let v = self
                    .creature_data(o)
                    .map_or(0, |c| if command == 772 { c.num_tactics } else { c.tactic_preset });
                let off = command == 772 && self.creature_data(o).is_some_and(|c| c.party_ai_off);
                m.push(Value::Int(if off { 0 } else { v }));
            }
            773 => {
                // SetNumTactics (0x0066D600, Party.md): a creature's tactics resized to n, those past
                // it deleted, no clamp; bSendNotification's notice of new slots is the interface's.
                // The exe takes a negative n unsigned, a resize past memory (inferred: a fault);
                // here it changes nothing.
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                m.pop_int()?;
                if let Some(c) = self.creature_only_mut(o)
                    && n >= 0
                {
                    c.num_tactics = n;
                    c.tactics.retain(|&i, _| i <= n);
                }
            }
            367 => {
                // AddTacticPresetID (0x007AF4E0): any id, once, on a creature.
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                if let Some(c) = self.creature_only_mut(o)
                    && !c.tactic_presets.contains(&preset)
                {
                    c.tactic_presets.push(preset);
                }
            }
            366 => {
                // SetTacticPresetID (0x007ADB40, Party.md): only a preset AddTacticPresetID added.
                // Every tactic is reset (enabled, the rest 0), EVENT_TYPE_LOAD_TACTICS_PRESET (83)
                // delivered at once to the creature (object 0 the creature, int 0 the preset) for
                // its scripts to fill them, and only then is the preset its own.
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                let Some(c) = self.creature_only_mut(o).filter(|c| c.tactic_presets.contains(&preset)) else {
                    return Ok(());
                };
                for i in 1..=c.num_tactics {
                    c.tactics.insert(
                        i,
                        Tactic {
                            enabled: true,
                            ..Tactic::default()
                        },
                    );
                }
                let mut e = crate::events::EventData::new(LOAD_TACTICS_PRESET);
                e.creator = o;
                e.target = o;
                e.objects = vec![o];
                e.ints = vec![preset];
                if let Err(error) = self.run_on_object(o, e) {
                    self.log.push(format!("LOAD_TACTICS_PRESET of {o}: {error}"));
                }
                if let Some(c) = self.creature_only_mut(o) {
                    c.tactic_preset = preset;
                }
            }
            774..=778 => {
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = self.tactic(o, index);
                m.push(Value::Int(match command {
                    // #34: IsTacticEnabled (0x0066ACC0): on, and a target, a condition and a
                    // command all set; the party AI switch not read.
                    774 => (t.enabled && t.target_type != 0 && t.condition != 0 && t.command != 0).into(),
                    775 => t.target_type,
                    776 => t.condition,
                    777 => t.command,
                    _ => t.param,
                }));
            }
            372 | 373 => {
                // GetTacticTargetObject, GetTacticConditionObject (Party.md): the objects a
                // per-follower tactic names, which SetTacticEntry sets none of (an entry's first
                // value, from its constructor, is not read: none). Out of range, or not a creature,
                // the target's handler answers object 0, not OBJECT_INVALID (`xor esi,esi`); the
                // condition's OBJECT_INVALID.
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let none = if command == 372 && !self.has_tactic(o, index) {
                    0
                } else {
                    OBJECT_INVALID
                };
                m.push(Value::Object(none));
            }
            374 => {
                // GetTacticCommandItemTag: the item's tag, which SetTacticEntry does not set; "".
                m.pop_object()?;
                m.pop_int()?;
                m.push(Value::String("".into()));
            }
            319 => {
                // SetTacticEntry (0x006615F0, Party.md): the index counted from 1, within the
                // creature's number of tactics; a tactic its tables refuse (tactic_allowed) is
                // silently not set. The preset is not marked changed.
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = Tactic {
                    enabled: m.pop_int()? != 0,
                    target_type: m.pop_int()?,
                    condition: m.pop_int()?,
                    command: m.pop_int()?,
                    param: m.pop_int()?,
                };
                if self.has_tactic(o, index)
                    && self.tactic_allowed(&t)
                    && let Some(c) = self.creature_only_mut(o)
                {
                    c.tactics.insert(index, t);
                }
            }

            // Weapons and appearance.
            354 => {
                // GetWeaponStyle (0x00668A20 to 0x006A3C30, DAOLib dev/script_commands/
                // spells_combat.md): the style of its combat animation set, 0 for anything not a
                // creature. The set is not kept: it is taken from the weapons in hand (items.rs).
                let o = m.pop_object()?;
                m.push(Value::Int(self.weapon_style(o)));
            }
            700 => {
                // DEPRECATED_GetCreatureStrengthModifier (0x0066A490, spells_combat.md): computes
                // nothing; 0 for a creature (which has its stats), -1 for anything else.
                let o = m.pop_object()?;
                m.push(Value::Int(if self.is_creature(o) { 0 } else { -1 }));
            }
            693 | 699 | 703 => {
                // GetWeaponAttackRating, GetWeaponBaseDamage, GetWeaponArmorPenetration: a
                // bitm_base column of the hand's weapon (items.rs). Their shared handler,
                // 0x0066A3B0, starts its float answer at -0.1 (0x00B0839C) and its int at -1, and
                // keeps them for an attacker that is no creature (GetCreatureById 0x005D58C0), or
                // with 703 a target that is none (read by lib-agent-2, 2026-10-18,
                // lib-agent-2-wstyle.md); 703's target is otherwise unused.
                let o = m.pop_object()?;
                let target = if command == 703 { Some(m.pop_object()?) } else { None };
                let main_hand = m.pop_int()? == 1;
                let valid = self.is_creature(o) && target.is_none_or(|t| self.is_creature(t));
                m.push(match (command, valid) {
                    (699, false) => Value::Int(-1),
                    (_, false) => Value::Float(WEAPON_DEFAULT),
                    (699, true) => Value::Int(self.weapon_column(o, main_hand, command) as i32),
                    _ => Value::Float(self.weapon_column(o, main_hand, command)),
                });
            }
            701 => {
                // GetWeaponStrengthModifier: always -0.1. Its case in 0x0066A3B0 (0x0066A4B6)
                // pops the hand, then looks up a target it never popped (handle -1, always none)
                // and so answers the handler's default float, -0.1 (0x00B0839C); the backend
                // reading bitm_base's StrengthModifier (0x006A8770) is never reached (read by
                // lib-agent-2, 2026-10-18, lib-agent-2-wstyle.md; seen in play: -0.1 for a
                // longsword and daggers, either hand). No shipped script calls it.
                for _ in 0..arity(command).expect("listed") {
                    m.pop()?;
                }
                m.push(Value::Float(WEAPON_DEFAULT));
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
                // GetCanDiePermanently (0x006645A0, spells_combat.md): a creature not in the party
                // pool whose template's NoPermDeath (+0xBD8, where the host gives it:
                // "no_perm_death") is 0; anything not a creature FALSE. Death is not consulted.
                let o = m.pop_object()?;
                let can = self.is_creature(o)
                    && !crate::party::pool(self.world).contains(&o)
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

            715 => {
                // SetAbilityResult (0x0065E050, spells_combat.md): the creature's cast record
                // takes its current command's ability and the two results, which the impact's
                // ABILITY_CAST_IMPACT gives back (ability.rs's cast_impact). Nothing for anything
                // not a creature or a creature with no command under way.
                let o = m.pop_object()?;
                let resistance = m.pop_int()?;
                let projectile_target = m.pop_int()?;
                if let Some(x) = self.world.get_mut(o).filter(|x| x.kind == ObjectType::Creature)
                    && let Some(current) = x.current.as_ref()
                {
                    x.creature.cast = Some(CastRecord {
                        ability: current.ints.first().copied().unwrap_or(0),
                        resistance,
                        projectile_target,
                    });
                }
            }
            // Combat and animation not played yet: their arguments taken, nothing done.
            // SetBodybagDecayDelay, PlayAdditiveAnimation.
            698 | 196 => {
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
            pending_effects: Vec::new(),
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

    #[test]
    fn the_threat_tables_cap_and_floor() {
        // UpdateThreatTable as threatsystem.md reads the exe (0x00741D80).
        let mut t = Vec::new();
        for (enemy, threat) in [(1, 5.0), (2, 4.0), (3, 3.0), (4, 2.0), (5, 1.0)] {
            update_threat(&mut t, enemy, threat);
        }
        // At 5, a newcomer below the fifth is not taken; one at least as much is, to 6.
        update_threat(&mut t, 6, 0.5);
        assert_eq!(t.len(), 5);
        update_threat(&mut t, 6, 1.0);
        assert_eq!(t.len(), 6);
        // At 6 a newcomer goes in and the 6th-ranked out, whoever is lowest.
        update_threat(&mut t, 7, 0.1);
        assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 2, 3, 4, 5, 7]);
        // An update at 6 erases the 6th-ranked: back to 5.
        update_threat(&mut t, 1, -100.0);
        assert_eq!(t.iter().map(|e| e.0).collect::<Vec<_>>(), [2, 3, 4, 5, 7]);
        // A threat never below 0; a negative change for a newcomer is a 0 entry.
        let mut t = Vec::new();
        update_threat(&mut t, 9, -3.0);
        assert_eq!(t, [(9, 0.0)]);
    }

    #[test]
    fn threat_on_a_creature_alone_the_enemy_unchecked() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        call(&mut w, c, 204, &[O(c), O(OBJECT_INVALID), F(2.0)]);
        assert_eq!(call(&mut w, c, 201, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 198, &[O(c), O(OBJECT_INVALID)]), [F(2.0)]);
        call(&mut w, c, 204, &[O(p), O(c), F(2.0)]);
        assert_eq!(call(&mut w, c, 201, &[O(p)]), [I(0)]);
        assert_eq!(call(&mut w, c, 199, &[O(c), I(-1)]), [F(0.0)]);
    }

    #[test]
    fn tactics_counted_from_one_presets_loaded() {
        let mut w = World::default();
        let c = creature(&mut w);
        let entry = |i: i32| [O(c), I(i), I(1), I(2), I(3), I(4), I(5)];
        // No tactics yet: out of range, not set; the target object 0 out of range.
        call(&mut w, c, 319, &entry(1));
        assert_eq!(call(&mut w, c, 776, &[O(c), I(1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 372, &[O(c), I(1)]), [O(0)]);
        assert_eq!(call(&mut w, c, 373, &[O(c), I(1)]), [O(OBJECT_INVALID)]);
        // Two tactics: 1 and 2 taken, 0 and 3 not.
        call(&mut w, c, 773, &[O(c), I(2), I(1)]);
        for i in 0..=3 {
            call(&mut w, c, 319, &entry(i));
        }
        let conditions: Vec<_> = (0..=3).map(|i| call(&mut w, c, 776, &[O(c), I(i)])).collect();
        assert_eq!(conditions, [[I(0)], [I(3)], [I(3)], [I(0)]]);
        assert_eq!(call(&mut w, c, 372, &[O(c), I(1)]), [O(OBJECT_INVALID)]);
        // Shrunk, the second is gone; a negative count changes nothing.
        call(&mut w, c, 773, &[O(c), I(1), I(0)]);
        call(&mut w, c, 773, &[O(c), I(-1), I(0)]);
        assert_eq!(call(&mut w, c, 772, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 776, &[O(c), I(2)]), [I(0)]);
        // A preset not added: nothing. Added: the tactics reset, enabled.
        call(&mut w, c, 366, &[O(c), I(8)]);
        assert_eq!(call(&mut w, c, 365, &[O(c)]), [I(0)]);
        call(&mut w, c, 367, &[O(c), I(8)]);
        call(&mut w, c, 366, &[O(c), I(8)]);
        assert_eq!(call(&mut w, c, 365, &[O(c)]), [I(8)]);
        // Reset enabled, but IsTacticEnabled wants a target, a condition and a command too (#34).
        assert_eq!(call(&mut w, c, 774, &[O(c), I(1)]), [I(0)]);
        assert_eq!(call(&mut w, c, 776, &[O(c), I(1)]), [I(0)]);
        // A placeable has none.
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        call(&mut w, c, 773, &[O(p), I(3), I(0)]);
        assert_eq!(call(&mut w, c, 772, &[O(p)]), [I(0)]);
    }

    #[test]
    fn rank_strength_permanent_death_and_the_cast_record() {
        let mut w = World::default();
        let c = creature(&mut w);
        let p = w.add(ObjectType::Placeable, "p", "p", w.module(), [0.0; 3]);
        assert_eq!(call(&mut w, c, 700, &[O(c)]), [I(0)]);
        assert_eq!(call(&mut w, c, 700, &[O(p)]), [I(-1)]);
        assert_eq!(call(&mut w, c, 354, &[O(p)]), [I(0)]);
        // GetWeaponStrengthModifier: -0.1 always, the handler's default; 693 and 703 keep it for
        // an attacker or (703) a target that is no creature, 699 its -1.
        assert_eq!(call(&mut w, c, 701, &[O(c), I(1)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 701, &[O(p), I(0)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 693, &[O(p), I(1)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 703, &[O(c), O(p), I(1)]), [F(-0.1)]);
        assert_eq!(call(&mut w, c, 703, &[O(c), O(c), I(1)]), [F(0.0)]);
        assert_eq!(call(&mut w, c, 699, &[O(p), I(1)]), [I(-1)]);
        // GetCanDiePermanently: not for a placeable, nor a member of the pool out of the party.
        assert_eq!(call(&mut w, c, 184, &[O(c)]), [I(1)]);
        assert_eq!(call(&mut w, c, 184, &[O(p)]), [I(0)]);
        call(&mut w, c, 706, &[O(c), I(2)]);
        assert_eq!(call(&mut w, c, 184, &[O(c)]), [I(0)]);
        // SetAbilityResult: nothing with no command under way; else the record, which the impact
        // gives back in its int 1.
        call(&mut w, c, 715, &[O(c), I(3), I(1)]);
        assert!(w.get(c).unwrap().creature.cast.is_none());
        w.get_mut(c).unwrap().current = Some(crate::commands::CommandData {
            ints: vec![10500],
            ..Default::default()
        });
        call(&mut w, c, 715, &[O(c), I(3), I(1)]);
        let record = w.get(c).unwrap().creature.cast;
        assert_eq!(
            record,
            Some(CastRecord {
                ability: 10500,
                resistance: 3,
                projectile_target: 1
            })
        );
        crate::ability::cast_impact(&mut w, c, 10500, c, [0.0; 3], &[]);
        let (_, q) = w.next_due_to().unwrap();
        assert_eq!(q.event.ints, [10500, 3, 0, 0]);
    }
}
