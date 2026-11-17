//! The script functions of a creature in a fight, by their numbers in script.ldf.

use super::body_bag::{get_creature_body_bag, spawn_body_bag};
use super::tactics::{LOAD_TACTICS_PRESET, Tactic};
use super::threat::{clear_enemy_threat, threat_total, update_threat};
use super::{CONJURING, INTS, MANA_STAMINA, OBJECTS, hostile_to};
use crate::math::Vec3;
use crate::scripting::commands::{
    ADD_TACTIC_PRESET_ID, CAN_USE_CONDITIONED_ABILITY, CLEAR_CREATURE_PROPERTIES, CLEAR_ENEMY_THREAT,
    CLEAR_PERCEPTION_LIST, CLEAR_THREAT_TABLE, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, GET_ABILITIES_DUE_TO_AOES,
    GET_ABILITY_COUNT, GET_ABILITY_LIST, GET_ATTACK_TARGET, GET_CAN_DIE_PERMANENTLY, GET_CONDITIONED_ABILITIES,
    GET_CREATURE_ATTRIBUTE, GET_CREATURE_BODY_BAG, GET_CREATURE_MANA, GET_CREATURE_MAX_MANA, GET_CREATURE_MAX_STAMINA,
    GET_CREATURE_STAMINA, GET_CREATURES_IN_MELEE_RING, GET_HEALTH, GET_NUM_TACTICS, GET_PERCEIVED_CREATURE_LIST,
    GET_REMAINING_COOLDOWN, GET_TACTIC_COMMAND, GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_COMMAND_PARAM,
    GET_TACTIC_CONDITION, GET_TACTIC_CONDITION_OBJECT, GET_TACTIC_PRESET_ID, GET_TACTIC_TARGET_OBJECT,
    GET_TACTIC_TARGET_TYPE, GET_THREAT_ENEMY, GET_THREAT_TABLE_SIZE, GET_THREAT_VALUE_BY_INDEX,
    GET_THREAT_VALUE_BY_OBJECT_ID, GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE,
    GET_WEAPON_STRENGTH_MODIFIER, GET_WEAPON_STYLE, IS_ABILITY_AVAILABLE, IS_CONJURING, IS_MOVING,
    IS_PARTY_PERCEIVING_HOSTILES, IS_PERCEIVING, IS_PERCEIVING_HOSTILES, IS_TACTIC_ENABLED, PLAY_ADDITIVE_ANIMATION,
    SET_ABILITY_RESULT, SET_APPEARANCE_TYPE, SET_BODYBAG_DECAY_DELAY, SET_COOLDOWN, SET_CREATURE_MANA,
    SET_CREATURE_MAX_MANA, SET_CREATURE_MAX_STAMINA, SET_CREATURE_STAMINA, SET_DEAD, SET_MAX_HEALTH, SET_NUM_TACTICS,
    SET_TACTIC_ENTRY, SET_TACTIC_PRESET_ID, SPAWN_BODY_BAG, SWITCH_WEAPON_SET, TRIGGER_PERCEPTION,
    UPDATE_CREATURE_PROPERTY, UPDATE_THREAT_TABLE,
};
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::properties::{BASE, CURRENT, TOTAL};
use crate::world::state::object::ObjectType;

/// How far `TriggerPerception` sees, on the ground (0x006A2BB0's double 60.0 at 0x00B03BF8; its doc comment: "the
/// visual radius (about 60m)").
const VISUAL_RADIUS: f32 = 60.0;

/// The first single type of GetAbilityList's case 1 to 3: talents (the loop's counter starts at 1, 0x0071D985).
const TALENTS: i32 = 1;
/// The last single type of GetAbilityList's case 1 to 3: skills (the loop ends at 3, `CMP EDI,3` at 0x0071D9A3).
const SKILLS: i32 = 3;

/// The hostile flag of GetCreaturesInMeleeRing that filters: exactly 1 (`0x0067143E CMP [ESP+0x20],1`).
const HOSTILE_ONLY_FLAG: i32 = 1;

/// The default float answer of the weapon getters' shared handler (0x0066A3B0): -0.1, the
/// constant at 0x00B0839C.
pub(crate) const WEAPON_DEFAULT: f32 = -0.1;

impl Functions<'_> {
    /// A combat function by its number (one `arity` lists).
    pub(crate) fn combat_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            // Properties.
            GET_HEALTH => {
                // GetHealth (0x0065A1E0, the object's slot +0x120; DAOLib
                // dev/script_commands/stats.md): a creature's health's current, truncated; a
                // placeable's health (+0x66C, as SetPlaceableHealth keeps it); a waypoint's slot
                // answers 1; every other object, and no object, -1.
                // IsDead (game.rs) answers from the same slot.
                let o = m.pop_object()?;
                self.property_rows();
                m.push(Value::Int(self.world.health_of(o)));
            }
            SET_MAX_HEALTH => {
                // SetMaxHealth (0x0065A330, its slot call at 0x0065A388, stats.md): the value sign-extended from its low 16
                // bits. A creature's slot (0x006AB5B0) sets its health's CURRENT, not its maximum
                // (script.ldf's "maximum health" is not what the exe does): within its minimum and
                // its total, the base and modifier untouched, and with no health-changed notification
                // (`set_health`). A placeable's (0x00750F70) keeps it as
                // its maximum (+0x670), its health left as it is. Anything else, nothing: the plain CCObject's slot, which
                // an item, a trigger, a waypoint, an area of effect, a sound object and a visual effect inherit, is
                // `Stub::NoOp_4` (0x00455850, a bare `RET 0x4`). No object (0x0065A376), nothing.
                let o = m.pop_object()?;
                let n = i32::from(m.pop_int()? as i16);
                match self.world.get(o).map(|o| o.kind) {
                    Some(ObjectType::Creature) => {
                        let rows = self.property_rows();
                        super::set_health(self.world, &rows, o, n); // slot +0x12C, 0x0065A388
                    }
                    Some(ObjectType::Placeable) => {
                        if let Some(o) = self.world.get_mut(o) {
                            o.state.insert(crate::world::objects::MAX_HEALTH, n);
                        }
                    }
                    _ => {}
                }
            }
            SET_CREATURE_MAX_STAMINA | SET_CREATURE_MAX_MANA => {
                // SetCreatureMaxStamina, SetCreatureMaxMana (one handler, 0x0066CE90, stats.md):
                // property 8's SetBase, so the maximum is the value plus WIL's share and the
                // modifier; the current is pulled down to a lower total, not filled to a higher.
                // A creature alone (`GetCreatureById` 0x005D58C0, the `JZ` at 0x0066CED6). The handler calls the
                // property's own SetBase (slot +0x10, 0x0066CF3A), not `CCCreatureStats::SetBase` (0x0071B230): no
                // `NotifyPropertyChanged`, so a current pulled down to 0 raises no MANA_STAM_DEPLETED. The stats' dirty
                // byte (+0x1B0, 0x0066CF45), set only where the creature holds no property 8, is the mirror's, which
                // `refresh_creature_attribute` reads fresh.
                let o = m.pop_object()?;
                let n = m.pop_int()? as f32; // FILD at 0x0066CEEA
                if self.is_creature(o) {
                    let rows = self.property_rows();
                    if let Some(x) = self.world.get_mut(o) {
                        crate::world::properties::set(&rows, x, MANA_STAMINA, BASE, n);
                    }
                }
            }
            GET_CREATURE_MANA | GET_CREATURE_MAX_MANA | GET_CREATURE_STAMINA | GET_CREATURE_MAX_STAMINA => {
                // GetCreatureMana, GetCreatureMaxMana, GetCreatureStamina, GetCreatureMaxStamina
                // (0x0066CC30 and 0x0066CDC0, each pair one handler, stats.md): property 8's
                // current or total, truncated, whatever the class; -1 for anything not a creature.
                let o = m.pop_object()?;
                let kind = if command == GET_CREATURE_MANA || command == GET_CREATURE_STAMINA {
                    CURRENT
                } else {
                    TOTAL
                };
                let v = if self.is_creature(o) {
                    self.property(o, MANA_STAMINA, kind).map_or(0, |v| v as i32)
                } else {
                    -1
                };
                m.push(Value::Int(v));
            }
            SET_CREATURE_MANA | SET_CREATURE_STAMINA => {
                // SetCreatureMana, SetCreatureStamina (one handler, 0x0066CD00, stats.md): property
                // 8's current, within its minimum and its total; a creature alone (`GetCreatureById` 0x005D58C0, the
                // `JZ` at 0x0066CD46). The handler calls the property's own SetCurrent (slot +0x2C, 0x0066CDAA), not
                // `CCCreatureStats::SetCurrent` (0x0071B320): no `NotifyPropertyChanged`, so a current taken to 0 raises
                // no MANA_STAM_DEPLETED. The stats' dirty byte it sets (+0x1B0, 0x0066CDAC) is the mirror's, which
                // `refresh_creature_attribute` reads fresh.
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                if self.is_creature(o) {
                    let rows = self.property_rows();
                    if let Some(x) = self.world.get_mut(o) {
                        crate::world::properties::set(&rows, x, MANA_STAMINA, CURRENT, n as f32);
                    }
                }
            }
            UPDATE_CREATURE_PROPERTY => {
                // UpdateCreatureProperty (0x006699C0): pops the object, the property, the delta, then the value kind;
                // on a creature, kind 3 adds to the current and kind 4 to the modifier, each notified with the flag 1
                // ([`Self::update_property_flagged`]); any other kind is not updated.
                let o = m.pop_object()?;
                let p = m.pop_int()?;
                let delta = m.pop_float()?;
                let kind = m.pop_int()?;
                // `GetCreatureById` (0x005D58C0, called at 0x00669A30): anything not a creature is not updated.
                if self.is_creature(o) {
                    self.update_property_flagged(o, p, kind, delta, true);
                }
            }
            GET_CREATURE_ATTRIBUTE => {
                // GetCreatureAttribute (0x0066D0A0 over GetCreatureProperty's helper 0x0066CF60,
                // stats.md): the value truncated (`_ftol2_sse` at 0x0066D0BB); -1 for anything not a
                // creature (the `JZ` at 0x0066CFC3) or a value type outside 1 to 4 (0x0066CFE9): the
                // helper's -1.0 (0x00AE2E00) left as it is. GetCreatureProperty (0x0066D0E0) is the
                // same helper's float.
                let o = m.pop_object()?;
                let p = m.pop_int()?;
                let kind = m.pop_int()?;
                let v = if self.is_creature(o) && (TOTAL..=crate::world::properties::MODIFIER).contains(&kind) {
                    self.property(o, p, kind).map_or(-1, |v| v as i32)
                } else {
                    -1
                };
                m.push(Value::Int(v));
            }
            CLEAR_CREATURE_PROPERTIES => {
                // ClearCreatureProperties (0x0066BE50 into `CreatureProperties::ResetToDefaults` 0x00795C10 on the
                // stats' own set, +0x190, stats.md): each property of the main list (ids below 1000) given max(Min, 0)
                // within Max as its base and, a depletable, its current within its new total, as the template load
                // resets them (so health 1, DamageScale 1, Healing_Effect_Factor 100, not script.ldf's "all else 0").
                // The modifiers are kept, ids of 1000 and up untouched; no event, no notice. A creature alone.
                let o = m.pop_object()?;
                let rows = self.property_rows();
                if let Some(o) = self.world.get_mut(o).filter(|o| o.kind == ObjectType::Creature) {
                    crate::world::properties::reset_to_defaults(&rows, o);
                }
            }

            // The threat table.
            // GetThreatTableSize 0x0066CBA0: handler (DAOLib dev/script_commands)
            GET_THREAT_TABLE_SIZE => {
                // The table's entries (+0xC60's vector at +0x10..+0x14, 0xC bytes each, 0x0066CBEF); 0 for anything
                // `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066CBD9) finds no creature for, and for an empty table.
                let o = m.pop_object()?;
                let n = self
                    .creature_data(o)
                    .filter(|_| self.is_creature(o))
                    .map_or(0, |c| c.threat.len());
                m.push(Value::Int(n as i32));
            }
            // GetThreatEnemy 0x0065A000 (ForScript_GetThreatEnemy 0x00740CC0: entry `index` of the table, 0xC bytes each, its object; -1 out of range)
            GET_THREAT_ENEMY | GET_THREAT_VALUE_BY_INDEX => {
                // GetThreatEnemy (200) and GetThreatValueByIndex (199, 0x0065A0A0 -> 0x00740D10): an index out of range
                // (unsigned, so a negative one too) reads the shared default entry 0x00C0CA74, {-1, 0.0, 0.0} in the
                // exe's data: no object, 0.0 (DAOLib dev/script_commands/threatsystem.md).
                let o = m.pop_object()?;
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                let entry = self.creature_data(o).and_then(|c| c.threat.get(i)).copied();
                m.push(match command {
                    GET_THREAT_ENEMY => Value::Object(entry.map_or(OBJECT_INVALID, |e| e.0)),
                    _ => Value::Float(entry.map_or(0.0, |e| threat_total(&e))),
                });
            }
            // GetThreatValueByObjectID 0x0065A140 (ForScript_GetThreatValueByObjectID 0x00740FA0: `ThreatTable::FindEntryIndex`, then the entry's two floats added; 0.0 for none)
            GET_THREAT_VALUE_BY_OBJECT_ID => {
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                // `ThreatTable::FindEntryIndex` (0x00740D70, called at 0x00740FB0) walks the whole table and answers the
                // last match: of two entries for one enemy, the later's value.
                let v = self
                    .creature_data(o)
                    .and_then(|c| c.threat.iter().rfind(|e| e.0 == enemy))
                    .map_or(0.0, threat_total);
                m.push(Value::Float(v));
            }
            // UpdateThreatTable 0x00659EE0: handler (DAOLib dev/script_commands)
            UPDATE_THREAT_TABLE => {
                // UpdateThreatTable (0x00741D80, DAOLib dev/script_commands/threatsystem.md), on a
                // creature alone; the enemy is not checked (an invalid one is an entry too).
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                let change = m.pop_float()?;
                if let Some(c) = self.creature_only_mut(o) {
                    update_threat(&mut c.threat, enemy, change);
                }
            }
            CLEAR_THREAT_TABLE => {
                // ClearThreatTable (0x00673030): emptied (`ThreatTable::Resize` 0x00670BA0 to 0), no event.
                let o = m.pop_object()?;
                if let Some(c) = self.creature_only_mut(o) {
                    c.threat.clear();
                }
            }
            // ClearEnemyThreat 0x00659F80: handler (DAOLib dev/script_commands)
            CLEAR_ENEMY_THREAT => {
                // ClearEnemyThreat (0x00741900): the enemy's entry erased; the rest not sorted again.
                let o = m.pop_object()?;
                let enemy = m.pop_object()?;
                if let Some(c) = self.creature_only_mut(o) {
                    clear_enemy_threat(&mut c.threat, enemy);
                }
            }

            // Perception: the list is kept by perception.rs's update (the host calls it) and
            // TriggerPerception. GetNearestObject*'s nCheckPerceived reads the same set: membership
            // in the source creature's perceived list (+0xC18), creature.rs's `nearest`.
            // IsPerceiving (command 170, `ScriptCommand::IsPerceivingOrInAOE` 0x0066E040): the perceiver found by
            // `GetCreatureById` (0x005D58C0, the `JZ` at 0x0066E08C), the other id only looked for in its perceived set
            // (`std::set::Contains` 0x008704D0 on +0xC18 at 0x0066E0AB), whatever it names, a creature gone too.
            IS_PERCEIVING => {
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let creature = |id| self.world.get(id).is_some_and(|o| o.kind == ObjectType::Creature);
                let yes = creature(a) && self.creature_data(a).is_some_and(|c| c.perceived.contains(&b));
                m.push(Value::Int(yes.into()));
            }
            IS_PERCEIVING_HOSTILES => {
                // IsPerceivingHostiles (0x006AC230, DAOLib dev/script_commands/get_nearest.md):
                // any hostile in the creature's perception list; FALSE for anything not a
                // creature.
                let o = m.pop_object()?;
                let creature = self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
                let yes = creature && self.perceives_hostiles(o);
                m.push(Value::Int(yes.into()));
            }
            IS_PARTY_PERCEIVING_HOSTILES => {
                // IsPartyPerceivingHostiles (0x0062F9F0, get_nearest.md): the creature is only a
                // gate (FALSE unless it is a creature); the answer is the active party's, whoever
                // asks: any member perceiving a hostile. The pool outside the party is not asked.
                let o = m.pop_object()?;
                let creature = self.world.get(o).is_some_and(|x| x.kind == ObjectType::Creature);
                let yes = creature
                    && crate::game::party::membership::members_in_order(self.world)
                        .into_iter()
                        .any(|p| self.perceives_hostiles(p));
                m.push(Value::Int(yes.into()));
            }
            TRIGGER_PERCEPTION => {
                // `ScriptCommand::TRIGGERPERCEPTION` (0x0065A7B0): the perceiver (the first argument) a creature with an
                // area and a room (its room id +0x150 found by 0x0067B430), else 0. Then 0x006B32A0 on the perceiver:
                // 0 for itself or one already in its set (0x008704D0), and no event; else `CCCreature::CanPerceive`
                // (0x006A2BB0, read 2026-10-25 for #240 at 0x006A2BB9-0x006A2C9x): the other a creature in the same area
                // (+0x254), in a room the perceiver's room sees (0x00A285D0 on its +0x41C, `Data::room_views`), the
                // PERCEIVER NOT DEAD (its slot 0x1D0, 0x006A2C14-0x006A2C23), the other active (+0x70 slot 0x6C) and
                // not dead, and under 60.0 on the ground (0x0067A000, x and y alone); no sight test. Then
                // `CCCreature::AddPerceived` 0x006B3240 always raises EVENT_TYPE_PERCEPTION_APPEAR
                // (`CCCreature::SendPerceptionAppear` 0x006AFCF0) but puts the other in the perceived set (+0xC18) only
                // if it is not a stealthed hostile (CCCreature::IsStealthedHostileTo, 0x006A44D0): perception::trigger,
                // and answers 1 (DAOLib dev/COMBAT.md, dev/script_commands/get_nearest.md). The dead perceiver's test
                // matters at a fight's end (#240): rules_core's ATTACKED handler triggers perception both ways, and a
                // corpse struck must neither take its attacker into its list (which no update empties again: the
                // update skips a dead perceiver) nor get the APPEAR that puts a party member back in combat state.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let creature = |id: u32| self.world.get(id).filter(|o| o.kind == ObjectType::Creature);
                let seen = match (creature(a), creature(b)) {
                    (Some(x), Some(y)) => {
                        let d = crate::game::combat::perception::distance_2d(x.position, y.position); // CALL 0x0067A000 at 0x006A2C88
                        a != b
                            && !x.creature.perceived.contains(&b)
                            // The perceiver's area, `CCObject::Area` (0x00695180) as the handler finds it (0x0065A80C)
                            // and hands it on (0x006A2BB9: none, 0), and the other in it (+0x254, 0x006A2BF2).
                            && self.world.area(a).is_some()
                            && x.area == y.area
                            && self
                                .data
                                .and_then(|data| data.room_views(self.world, a, b))
                                .unwrap_or(true)
                            && !self.world.creature_dead(a)
                            && y.is_active()
                            && !self.world.creature_dead(b)
                            && d < VISUAL_RADIUS
                    }
                    _ => false,
                };
                if seen {
                    crate::game::combat::perception::trigger_perception(self.world, a, b);
                }
                m.push(Value::Int(seen.into()));
            }
            // GetPerceivedCreatureList (GETPERCEIVEDCREATURELIST 0x00670D40 over ForScript_GetPerceivedCreatureList; an object that is no creature answers an empty array)
            GET_PERCEIVED_CREATURE_LIST => {
                // GetPerceivedCreatureList (COMMAND_GETPERCEIVEDCREATURELIST 0x00670D40): pops the object, then bHostile.
                let o = m.pop_object()?;
                // The filter is 0 (all) or 1 (the hostile); any other value answers an empty array (the test at 0x006B33C4).
                let filter = m.pop_int()?; // the handler pops it for 0x006B3330 (0x006B33C4)
                // The exe's list is a `std::set` of ids (+0xC18, ForScript_GetPerceivedCreatureList 0x006B3330): ascending, as
                // vanilla answers. The object found by `GetObjectById` (0x00670DC2) is asked for its creature (its slot
                // +0x10, null for any other object, the `JZ` at 0x00670DD8): anything not a creature, or no object,
                // keeps the empty vector made at 0x00670DAA and answers an empty array.
                let mut list = self
                    .creature_data(o)
                    .filter(|_| self.is_creature(o))
                    .map_or(Vec::new(), |c| c.perceived.clone());
                list.sort_unstable();
                let found = list
                    .into_iter()
                    // Every id of the set is pushed, a destroyed object's too until the perception update drops it (0x006B33CD:
                    // push_back with no lookup of the object).
                    .filter(|&p| match filter {
                        0 => true,
                        1 => hostile_to(self.world, o, p), // IsHostileTo, 0x006B33AC
                        _ => false,
                    })
                    .map(Value::Object)
                    .collect();
                m.push(Value::array(OBJECTS, found));
            }
            // ClearPerceptionList 0x0065A870: handler (DAOLib dev/script_commands)
            CLEAR_PERCEPTION_LIST => {
                let o = m.pop_object()?;
                self.clear_perception_list(o);
            }

            // GetAttackTarget (0x00655000): the combat data's +4; none for a non-creature or a creature that has
            // none (OBJECT_INVALID).
            GET_ATTACK_TARGET => {
                let o = m.pop_object()?;
                let target = self.creature_only_mut(o).and_then(|c| c.attack_target);
                m.push(Value::Object(target.unwrap_or(OBJECT_INVALID)));
            }
            GET_CREATURES_IN_MELEE_RING => {
                // GetCreaturesInMeleeRing: the perceived bodies standing on the owner's ring (melee_ring.rs).
                let owner = m.pop_object()?;
                let start = m.pop_float()?;
                let end = m.pop_float()?;
                // The filter runs for exactly 1 (`0x0067143E CMP [ESP+0x20],1 / JNZ`), not any nonzero flag.
                let hostile_only = m.pop_int()? == HOSTILE_ONLY_FLAG; // StackPopInteger called at 0x0067138F
                let ring = m.pop_int()?; // StackPopInteger called at 0x006713AE
                let found = crate::game::combat::melee_ring::creatures_in_ring(
                    self.world,
                    owner,
                    start,
                    end,
                    hostile_only,
                    ring,
                )
                .into_iter()
                .map(Value::Object)
                .collect();
                m.push(Value::array(OBJECTS, found));
            }

            // Cooldowns, against the world's clock.
            // GetRemainingCooldown 0x0066A280: handler (DAOLib dev/script_commands)
            GET_REMAINING_COOLDOWN => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let tag = m.pop_string()?;
                let now = self.world.now;
                // `GetCreatureById` (0x005D58C0, called at 0x0066A337): anything not a creature keeps the 0.0 (0x0066A32A).
                let left = self
                    .creature_data(o)
                    .filter(|_| self.is_creature(o))
                    .map_or(0.0, |c| super::for_script_get_remaining_cooldown(c, ability, &tag, now));
                m.push(Value::Float(left as f32));
            }
            // SetCooldown 0x0066A150: handler (DAOLib dev/script_commands)
            SET_COOLDOWN => {
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let seconds = m.pop_float()?;
                let tag = m.pop_string()?;
                // `CCCreatureStats::SetCooldown` (0x0071DCE0, CALL at 0x0066A247) goes to `CooldownManager::SetCooldown`.
                super::set_cooldown(self.world, o, ability, &tag, seconds);
            }

            // Abilities.
            GET_ABILITY_LIST => {
                // GetAbilityList (oCreature, nAbilityType, bOnCooldownOnly; ScriptCommand::GETABILITYLIST
                // 0x00673080 over 0x0071D920, not declared in script.ldf): a creature's (GetStats) type vectors
                // (abilities.rs), for type 0 talents, spells and skills appended in turn (0x0071D410 for 0x007199D0's
                // 1, 2, 3), for 1 to 3 that one, for 4 or another none. With the third, the list is walked from its
                // end and an ability whose ForScript_GetRemainingCooldown(ability, "") is not above 0 is taken out by
                // moving the last into its place (0x0071D580), so the order left is the exe's swap-removal's.
                let o = m.pop_object()?;
                let kind = m.pop_int()?;
                let cooling = m.pop_int()? != 0;
                let data = self.data;
                let type_of = |a: i32| data.and_then(|d| d.m2da_int(1, "AbilityType", a, ""));
                let now = self.world.now;
                let found: Vec<i32> = self
                    .world
                    .get(o)
                    .filter(|c| c.kind == ObjectType::Creature)
                    // GetStats is 0 without the party data (stats+0x1B4), and no list is built (0x00673144).
                    .filter(|_| crate::gui::quickbar::has_party_data(self.world, o)) // GetStats called at 0x0067313D
                    .map_or(Vec::new(), |c| {
                        let mut found = match kind {
                            0 => c.abilities.talents_spells_skills(type_of), // GetAbilityList called at 0x00673157
                            TALENTS..=SKILLS => c.abilities.of_type(kind, type_of), // GetAbilityList called at 0x00673157
                            _ => Vec::new(),
                        };
                        if cooling {
                            let left = |a: i32| super::for_script_get_remaining_cooldown(&c.creature, a, "", now);
                            for i in (0..found.len()).rev() {
                                if left(found[i]) <= 0.0 {
                                    found.swap_remove(i);
                                }
                            }
                        }
                        found
                    });
                m.push(Value::array(INTS, found.into_iter().map(Value::Int).collect()));
            }
            IS_ABILITY_AVAILABLE => {
                // IsAbilityAvailable (0x0065A690 over 0x0071BEF0, stats.md): 0 for a creature without the party's
                // per-member data (stats+0x1B4, made by 0x0071CCD0 as it joins the pool; the getter 0x0069FE20).
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let yes = self.is_creature(o)
                    && crate::gui::quickbar::has_party_data(self.world, o)
                    && self.ability_available(o, ability);
                m.push(Value::Int(yes.into()));
            }
            GET_ABILITY_COUNT => {
                // GetAbilityCount (GetObjectProperty 0x00668A20 over `CCCreatureStats::CountAbilities`
                // 0x0071A2F0, stats.md): the stats' type vectors (abilities.rs); nType 0 counts the
                // four (+0x150 to +0x180), 1 to 4 one, any other the talents (0x007199D0's fallback).
                // Anything not a creature, 0.
                let o = m.pop_object()?;
                let kind = m.pop_int()?;
                let gui = m.pop_int()?;
                m.push(Value::Int(self.count_abilities(o, kind, gui)));
            }
            GET_ABILITIES_DUE_TO_AOES => {
                // GetAbilitiesDueToAOEs (0x006734B0, DAOLib dev/script_commands.csv): the creature's +0xBA8 list walked in
                // order, the triggers skipped, each area of effect's ability (+0x4D4) pushed when it is not 0; an
                // array. Empty for anything not a creature (`GetCreatureById` 0x005D58C0, the `JZ` at 0x00673529). Each id
                // is looked up with `GetAreaOfEffectObjectById` (0x005D5B90, called at 0x00673568): an id that names no
                // area of effect, a trigger or one gone, is skipped (0x0067356F).
                let o = m.pop_object()?;
                let abilities: Vec<Value> = self
                    .creature_data(o)
                    .filter(|_| self.is_creature(o))
                    .map(|c| c.regions.clone())
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|r| {
                        self.world
                            .get(r)
                            .filter(|r| r.kind == ObjectType::AreaOfEffect)
                            .and_then(|r| r.aoe.as_ref())
                            .map(|a| a.ability)
                    })
                    .filter(|&a| a != 0)
                    .map(Value::Int)
                    .collect();
                m.push(Value::array(INTS, abilities));
            }
            GET_CONDITIONED_ABILITIES => {
                // GetConditionedAbilities (0x006743A0 over `ScriptBackend::ForScript_GetConditionedAbilities`
                // 0x0071DD10): the creature's modal abilities switched on (the stats' +0xF8 list) whose asked
                // conditions fail now (`ForScript_CanUseConditionedAbility` 0x0071C310 not 1); empty for an invalid
                // or non-creature. player_core's UNEQUIP asks 0xC7 and removes their upkeep (#321).
                // The exe walks the list in the order the modes were switched on (0x0071DD20), which `modal` keeps.
                let o = m.pop_object()?;
                let conditions = m.pop_int()?;
                let mut modes: Vec<i32> = self
                    .world
                    .get(o)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .map_or(Vec::new(), |o| o.creature.modal.to_vec());
                modes.retain(|&a| !self.conditions_met(o, a, conditions));
                m.push(Value::array(INTS, modes.into_iter().map(Value::Int).collect()));
            }
            IS_CONJURING => {
                // IsConjuring (ScriptCommand 0x00659CC0): 1 when ForScript_IsConjuring (0x0073C7B0) gives sub-action type 7,
                // the current command's first, which is the conjure of an ability's use. The host files it on the creature
                // (`CONJURING`) as its cast enters and leaves the conjure phase; rules_core's damage test of a caster asks it.
                let o = m.pop_object()?;
                // `GetCreatureById` (0x005D58C0, called at 0x00659CEA): anything not a creature answers 0, unasked.
                let yes = self.is_creature(o)
                    && self
                        .world
                        .get(o)
                        .is_some_and(|c| c.state.get(CONJURING).is_some_and(|v| *v != 0));
                m.push(Value::Int(yes.into()));
            }
            CAN_USE_CONDITIONED_ABILITY => {
                // CanUseConditionedAbility (0x0066C1F0 over 0x0071C310, DAOLib
                // dev/script_commands/abilities.md); no shipped script calls it.
                let o = m.pop_object()?;
                let ability = m.pop_int()?;
                let conditions = m.pop_int()?;
                let yes = self.is_creature(o) && self.conditions_met(o, ability, conditions);
                m.push(Value::Int(yes.into()));
            }

            // Tactics: kept as scripts set them; the engine evaluates none (the scripts' ai_main_h_2
            // does: DAOLib dev/PARTY.md, "Does the engine evaluate tactics? No"). #34: only a
            // creature in the party's pool has them (`has_tactics`); the rest answer the defaults.
            GET_NUM_TACTICS | GET_TACTIC_PRESET_ID => {
                // #34: GetNumTactics (0x0066D580) answers 0 while the party AI is off, or with no
                // tactics. GetTacticPresetID (0x00651650, `ForScript_GetTacticPresetID` 0x007ADAB0) answers the preset SetTacticPresetID made
                // the creature's (PresetType 2), else 0, and 0 while Dirty (the screen's change of a
                // row, `DirtyPreset`: a save may carry it).
                let o = m.pop_object()?;
                let v = self.creature_data(o).filter(|_| self.has_tactics(o)).map_or(0, |c| {
                    if command == GET_NUM_TACTICS {
                        c.num_tactics
                    } else {
                        c.tactic_preset()
                    }
                });
                let off = command == GET_NUM_TACTICS && self.creature_data(o).is_some_and(|c| c.party_ai_off);
                m.push(Value::Int(if off { 0 } else { v }));
            }
            SET_NUM_TACTICS => {
                // SetNumTactics (0x0066D600, Party.md; `PartyTactics::SetNumTactics` 0x007AFB70 through
                // `PartyTactics::ResizeEntries` 0x007AF2E0): a creature's tactics resized to n, those past it deleted, no clamp; bSendNotification's notice of new slots is the interface's.
                // A negative n changes nothing: taken unsigned it is at least the row count, so no row is deleted
                // (0x007AF31F), and it is past the vector's maximum size, so the resize (0x007AF3A0) throws before any
                // row is made, the live rows' first (0x007AFB86), and the handler's alert (0x0066D697) is not reached.
                let o = m.pop_object()?;
                let n = m.pop_int()?;
                let notify = m.pop_int()? != 0;
                if let Some(c) = self.tactics_mut(o) {
                    let gained = n.wrapping_sub(c.num_tactics);
                    if n >= 0 {
                        c.num_tactics = n;
                        c.tactics.retain(|&i, _| i <= n);
                        // Every custom preset is resized with it (Party.md).
                        for custom in &mut c.tactic_custom {
                            custom.resize(n as usize, Tactic::default());
                        }
                    }
                    // ScriptCommand::SETNUMTACTICS (0x0066D6B9): bSendNotification set and the count up by a positive
                    // difference (the old count read before the resize): `Notifications::AddTacticsSlotAlert(creature,
                    // difference)` (0x00629870) to the party.
                    if notify && gained > 0 {
                        self.world
                            .interface
                            .alert_requests
                            .push(crate::gui::AlertRequest::TacticsSlots { creature: o, gained });
                    }
                }
            }
            // AddTacticPresetID 0x00651710: handler (DAOLib dev/script_commands)
            ADD_TACTIC_PRESET_ID => {
                // AddTacticPresetID (0x007AF4E0): any id, once, on a creature.
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                if let Some(c) = self.tactics_mut(o)
                    && !c.tactic_presets.contains(&preset)
                {
                    c.tactic_presets.push(preset);
                }
            }
            // SetTacticPresetID 0x006516B0: handler (DAOLib dev/script_commands)
            SET_TACTIC_PRESET_ID => {
                // SetTacticPresetID (0x007ADB40, Party.md): only a preset AddTacticPresetID added.
                // Every tactic is reset (enabled, the rest 0), EVENT_TYPE_LOAD_TACTICS_PRESET (83)
                // delivered at once to the creature (object 0 the creature, int 0 the preset) for
                // its scripts to fill them, and only then is the preset its own.
                let o = m.pop_object()?;
                let preset = m.pop_int()?;
                let Some(c) = self.tactics_mut(o).filter(|c| c.tactic_presets.contains(&preset)) else {
                    return Ok(());
                };
                // 0x007ABEC0 on each row: the per-follower objects kept.
                for i in 1..=c.num_tactics {
                    c.tactics.entry(i).or_default().reset();
                }
                let mut e = crate::scripting::events::EventData::new(LOAD_TACTICS_PRESET);
                // The creator alone (0x007ADC4E): the target stays OBJECT_INVALID, as the event's constructor leaves it, until
                // the delivery (`AIMaster::DeliverNow` 0x007ADC8F, `CCObject::EventHandler` type 10, then `DeliverEventScript`
                // 0x00698685) sets it to the creature: the script reads GetEventTarget() as the creature. The call at 0x006516FC.
                e.creator = o;
                e.objects = vec![o];
                e.ints = vec![preset];
                if let Err(error) = self.run_on_object(o, e) {
                    self.log.push(format!("LOAD_TACTICS_PRESET of {o}: {error}"));
                }
                // PresetIndex, PresetType 2 (0x007ADCB4); the dirty flag (+0xE4) is not written here.
                if let Some(c) = self.creature_only_mut(o) {
                    c.tactic_preset_index = c.tactic_presets.iter().position(|&p| p == preset).unwrap_or(0) as u8;
                    c.tactic_preset_type = 2;
                }
            }
            // GetTacticTargetType..GetTacticCommandParam: GetTacticCommandParam 0x0066B050 (entry +0xB8).
            774..=GET_TACTIC_COMMAND_PARAM => {
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = self.tactic(o, index);
                m.push(Value::Int(match command {
                    // #34: IsTacticEnabled (0x0066ACC0): on, and a target, a condition and a
                    // command all set; the party AI switch not read.
                    IS_TACTIC_ENABLED => (t.enabled && t.target_type != 0 && t.condition != 0 && t.command != 0).into(),
                    // GetTacticTargetType 0x0066AD80: handler (DAOLib dev/script_commands)
                    GET_TACTIC_TARGET_TYPE => t.target_type,
                    // GetTacticCondition 0x0066AEA0: handler (DAOLib dev/script_commands)
                    GET_TACTIC_CONDITION => t.condition,
                    // GetTacticCommand 0x0066AFC0: handler (DAOLib dev/script_commands)
                    GET_TACTIC_COMMAND => t.command,
                    _ => t.param,
                }));
            }
            // GetTacticTargetObject 0x0066AE10, GetTacticConditionObject 0x0066AF30: handler (DAOLib dev/script_commands)
            GET_TACTIC_TARGET_OBJECT | GET_TACTIC_CONDITION_OBJECT => {
                // GetTacticTargetObject, GetTacticConditionObject (Party.md): the objects a
                // per-follower tactic names, which SetTacticEntry sets none of: a row none was given
                // answers its constructor's 0 (0x007AD310 makes TargetID and ConditionID 0). Out of
                // range, or not a creature, the target's handler answers object 0 too (`xor esi,esi`);
                // the condition's OBJECT_INVALID.
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let none = if command == GET_TACTIC_CONDITION_OBJECT && !self.has_tactic(o, index) {
                    OBJECT_INVALID
                } else {
                    0
                };
                let t = self.tactic(o, index);
                m.push(Value::Object(
                    if command == GET_TACTIC_TARGET_OBJECT {
                        t.target_object
                    } else {
                        t.condition_object
                    }
                    .unwrap_or(none),
                ));
            }
            GET_TACTIC_COMMAND_ITEM_TAG => {
                // GetTacticCommandItemTag (0x006614F0): +0x128, the item's tag, which SetTacticEntry does not
                // set (a save's load and the item refresh, refresh_tactic_items, do).
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                m.push(Value::String(self.tactic(o, index).item_tag.as_str().into()));
            }
            SET_TACTIC_ENTRY => {
                // SetTacticEntry (0x006615F0, Party.md): the index counted from 1, within the
                // creature's number of tactics; a tactic its tables or the validity test refuse
                // (tactic_allowed) is silently not set, and nothing is pushed either way. The preset is not marked changed. Only +0x58, +0x68, +0x88, +0xA8
                // and +0xB8 are written: the row's objects, its item and the item's strings stay.
                let o = m.pop_object()?;
                let index = m.pop_int()?;
                let t = Tactic {
                    enabled: m.pop_int()? != 0,
                    target_type: m.pop_int()?,
                    condition: m.pop_int()?,
                    command: m.pop_int()?,
                    param: m.pop_int()?,
                    ..Tactic::default()
                };
                if self.has_tactic(o, index)
                    && self.tactic_allowed(o, &t)
                    && let Some(c) = self.tactics_mut(o)
                {
                    let e = c.tactics.entry(index).or_default();
                    (e.enabled, e.target_type, e.condition, e.command, e.param) =
                        (t.enabled, t.target_type, t.condition, t.command, t.param);
                }
            }

            // Weapons and appearance.
            GET_WEAPON_STYLE => {
                // GetWeaponStyle (0x00668A20 to 0x006A3C30, DAOLib dev/script_commands/
                // spells_combat.md): the style of its combat animation set, 0 for anything not a
                // creature. The set is not kept: it is taken from the weapons in hand (items.rs).
                let o = m.pop_object()?;
                m.push(Value::Int(self.weapon_style(o)));
            }
            DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER => {
                // DEPRECATED_GetCreatureStrengthModifier (0x0066A490, spells_combat.md): computes
                // nothing; 0 for a creature (which has its stats), -1 for anything else.
                let o = m.pop_object()?;
                m.push(Value::Int(if self.is_creature(o) { 0 } else { -1 }));
            }
            GET_WEAPON_ATTACK_RATING | GET_WEAPON_BASE_DAMAGE | GET_WEAPON_ARMOR_PENETRATION => {
                // GetWeaponAttackRating, GetWeaponBaseDamage, GetWeaponArmorPenetration: a
                // bitm_base column of the hand's weapon (items.rs). Their shared handler,
                // 0x0066A3B0, starts its float answer at -0.1 (0x00B0839C) and its int at -1, and
                // keeps them for an attacker that is no creature (GetCreatureById 0x005D58C0), or
                // with 703 a target that is none (read by lib-agent-2, 2026-10-18,
                // lib-agent-2-wstyle.md); 703's target is otherwise unused.
                let o = m.pop_object()?;
                let target = if command == GET_WEAPON_ARMOR_PENETRATION {
                    Some(m.pop_object()?)
                } else {
                    None
                };
                let main_hand = m.pop_int()? == 1;
                let valid = self.is_creature(o) && target.is_none_or(|t| self.is_creature(t));
                m.push(match (command, valid) {
                    (699, false) => Value::Int(-1),
                    (_, false) => Value::Float(WEAPON_DEFAULT),
                    (699, true) => Value::Int(self.weapon_column(o, main_hand, command) as i32),
                    _ => Value::Float(self.weapon_column(o, main_hand, command)),
                });
            }
            GET_WEAPON_STRENGTH_MODIFIER => {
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
            SWITCH_WEAPON_SET => {
                // `ScriptCommand::SWITCHWEAPONSET` (0x0065CCC0): pops the object, then the set; a creature
                // (`GetCreatureById` 0x005D58C0, called at 0x0065CCFF; anything else nothing, 0x0065CD06) goes to
                // `CCCreature::ForScript_SwitchWeaponSet` (0x006A8FA0, called at 0x0065CD0F, items.rs): a set below the
                // count is switched to, -1 the next after the active one, any other number nothing. Nothing is pushed.
                let o = m.pop_object()?;
                let set = m.pop_int()?;
                if self.is_creature(o) {
                    crate::game::items::switch_weapon_set(self, o, set);
                }
            }
            SET_APPEARANCE_TYPE => {
                // SetAppearanceType (0x00674C80, DAOLib dev/script_commands/bio_appearance.md), on
                // a creature alone: only -1 (back to the original row) or a row above 0, taken as
                // its low 16 bits. bSetAsOriginal with a row makes it the original first; the same
                // row as now changes nothing. The row is not checked against apr_base, and the
                // racial type is not touched. A row whose kind the creature's animation base cannot
                // take is refused (`Data::model_takes_appearance`); a row taken goes through
                // `SetAppearance`.
                // Left: the third argument popped only where 3 are given (0x00674CE6: every shipped
                // call has 3, script.ldf's default); a failed pop's -639 (0x00674CC2: `pop_*`'s Err
                // aborts the script the same); a creature with no appearance record (0x00674D37:
                // none in the script world); the copy's allocation and deletion (0x00674D62,
                // 0x00674E74: the row is written directly); the head morph handle (+0x1E4) cleared
                // for a new row (0x00674DB2, 0x00674E32: the host's model resource). And the
                // creature that may not build its model (+0x7B4 clear, 0x00674E09), whose own
                // appearance is only sized to the row (0x00674E2D) with no `SetAppearance`: the
                // script world keeps no such byte (equipment.rs's `set_appearance`), so its row is
                // taken here too, but through `set_appearance`; with the byte set and no animation
                // base, the exe's `SetAppearance` answers at once (0x006C1452) and the row stays.
                let o = m.pop_object()?;
                let id = m.pop_int()?;
                let as_original = m.pop_int()? != 0;
                if !(id == -1 || id > 0) {
                    return Ok(());
                }
                let row = id & 0xFFFF;
                // The animation base is made once, at the creature's load (`CCCreature::ReadFields` 0x006C0780: `CreateAnimBase`
                // 0x00694DB0 with `GetModelKind` of the appearance it has read, `AnimBase::Create` 0x00A61770, which makes none
                // for a kind of 0), and no later call makes another for a creature: the kind mask it gives (+0x10) is that of
                // the first row, whatever the creature becomes after, and a creature whose first row has no kind has no base
                // and no test (0x00674DEB: the base's virtual 0x60, called at 0x00674DE7, answers none).
                let Some(c) = self.world.get_mut(o).filter(|o| o.kind == ObjectType::Creature) else {
                    return Ok(()); // GetCreatureById 0x005D58C0 at 0x00674D20
                };
                let first = *c.creature.first_appearance.get_or_insert(c.appearance);
                // `SetOriginalType` (0x00747B40 at 0x00674D4E) comes first, before the row's compare and the model's test, so
                // the original is kept even where the row is the same or the model refuses it.
                let original = c.creature.original_appearance.get_or_insert(c.appearance);
                if as_original && id > 0 {
                    *original = row;
                }
                let original = *original;
                // 0x00674D57: the popped value's low 16 bits against the row (+0x58); -1's 0xFFFF is no row, so -1 goes on
                // even where the original is the row already.
                if id > 0 && row == c.appearance {
                    return Ok(());
                }
                let before = c.appearance;
                // The copy's row (0x00674D9F for -1, the original +0x5A; 0x00674DA7 for a row).
                let target = if id == -1 { original } else { row };
                // A loaded model whose kind bits do not overlap the copy's (0x00674DF6 to 0x00674E04: `(base +0x10) &
                // GetModelKind(copy)` zero) is left as it is, the creature's row too.
                if !self
                    .data
                    .and_then(|d| d.model_takes_appearance(first, target))
                    .unwrap_or(true)
                {
                    return Ok(());
                }
                if let Some(c) = self.world.get_mut(o) {
                    c.appearance = target;
                }
                // `SetAppearance` (CALL 0x006C1400 at 0x00674E1B, unforced): a changed row has the modal check, the
                // stuck projectiles' removal and the visuals stopped, then the model built again with the change.
                crate::game::items::equipment::set_appearance(self, o, target != before); // CALL at 0x00674E1B
            }
            // IsMoving 0x00666550: handler (DAOLib dev/script_commands)
            IS_MOVING => {
                // IsMoving (0x00666550): a creature (`GetCreatureById`, 0x00666582) whose mover's state (+0xB20, the movement
                // controller's +0xF0) is not 0 (`CMP [EAX+0xB20], EDX` at 0x0066658D, `SETNZ`): walking, running, stopping or
                // turning in place, whatever drives it, not only a move command. The host keeps those creatures in
                // `World::moving` as its walkers move.
                let o = m.pop_object()?;
                let moving = self
                    .world
                    .get(o)
                    .is_some_and(|c| c.kind == ObjectType::Creature && self.world.moving.contains(&o));
                m.push(Value::Int(moving.into()));
            }

            // Death and bodies.
            GET_CAN_DIE_PERMANENTLY => {
                // GetCanDiePermanently (0x006645A0, spells_combat.md): a creature not in the party
                // pool whose template's NoPermDeath (+0xBD8, where the host gives it:
                // "no_perm_death") is 0; anything not a creature FALSE. Death is not consulted. The pool is
                // `CCParty::IsInPartyPool` (0x006316F0, called at 0x0066460B), which holds the hero too.
                let o = m.pop_object()?;
                let can = self.is_creature(o)
                    && !crate::game::party::membership::in_pool(self.world, o)
                    && self
                        .world
                        .get(o)
                        .is_some_and(|o| o.state.get("no_perm_death").copied().unwrap_or(0) == 0);
                m.push(Value::Int(can.into()));
            }
            // GetCreatureBodyBag 0x0065F3D0: handler (DAOLib dev/script_commands)
            GET_CREATURE_BODY_BAG => {
                // The body bag SpawnBodyBag recorded (the exe's CCCreature +0x790), a destroyed one's id too; else none.
                let o = m.pop_object()?;
                m.push(Value::Object(get_creature_body_bag(self.world, o)));
            }
            // SpawnBodyBag 0x0065E3A0: handler (DAOLib dev/script_commands)
            SPAWN_BODY_BAG => {
                let o = m.pop_object()?;
                let force = m.pop_int()? != 0;
                spawn_body_bag(self, o, force);
            }
            SET_DEAD => {
                // SetDead: the exe registers no handler for 729 (the coverage example's handler
                // column is empty; no shipped script calls it), so ExecuteCommand (0x0064DD60)
                // answers -642 before popping anything and the calling script aborts, as for 649
                // and 650 (gui.rs). IsDead is health at or below 0, there is no flag to set.
                return Err(format!(
                    "script function {command} has no implementation in the game (-642): the script aborts"
                ));
            }

            SET_ABILITY_RESULT => {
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
                    // +0 the command's int 0, +4 its object 0, +0x10 its vector 0, +0x3C its object 1 (the item), +8
                    // and +0x40 the arguments; the counter (+0xC) is kept (spells_combat.md, corrected 2026-10-24).
                    let ability = current.ints.first().copied().unwrap_or(0);
                    let target = current.objects.first().copied().unwrap_or(OBJECT_INVALID);
                    let item = current.objects.get(1).copied().unwrap_or(OBJECT_INVALID);
                    let point = current.location.map_or(Vec3::ZERO, |l| l.position);
                    let record = &mut x.creature.cast;
                    record.ability = ability;
                    record.target = target;
                    record.point = point;
                    record.item = item;
                    record.resistance = resistance;
                    record.projectile_target = projectile_target;
                }
            }
            // PlayAdditiveAnimation(object, animation, bForceRestart): the animation row asked of the
            // creature for the host to play over what it does (the hit reaction's 103, an override
            // layer: lib-agent-2, anim2-hits).
            // The first argument is on top, as for every command (rules_core 0x678e pushes 0, 103,
            // then the target).
            PLAY_ADDITIVE_ANIMATION => {
                // PLAYOVERLAYANIMATION (0x00659300): GetObjectById must find the object (0x00659375); the row's state tests
                // (the playing animation's State 1 declines, 0x00659387: `performing::script_command_play_overlay_animation`;
                // the clip an override or additive one, a weight not 0 unless forced: 0x00696B50) are asked by the host,
                // which holds the animations.
                let o = m.pop_object()?;
                let row = m.pop_int()?;
                let force = m.pop_int()? != 0; // 0x00659358
                if self.world.get(o).is_some() {
                    self.world.additive_animations.push((o, row, force));
                }
            }
            // SetBodybagDecayDelay (0x0066BE50, case 0x2BA at 0x0066C118): only a placeable (the object's slot 0x24, `JZ` at
            // 0x0066C123) that is a body bag (+0x600, `JZ` at 0x0066C134) whose creature (+0x664) `GetCreatureById` (0x005D58C0,
            // `JZ` at 0x0066C14A) finds has that creature's decay delay set (0x0069F360 at 0x0066C153; decay.rs). Anything
            // else, a creature given itself too, nothing: a creature's own cases do not take 0x2BA (0x0066BF6C).
            SET_BODYBAG_DECAY_DELAY => {
                let o = m.pop_object()?;
                let ms = m.pop_int()?;
                let creature = self
                    .world
                    .get(o)
                    .filter(|b| b.kind == ObjectType::Placeable)
                    .filter(|b| {
                        b.state
                            .get(crate::world::objects::placeables::IS_BODY_BAG)
                            .is_some_and(|&v| v != 0)
                    })
                    .and_then(|b| b.state.get("body_bag_of"))
                    .map(|&c| c as u32)
                    .filter(|&c| self.is_creature(c));
                if let Some(creature) = creature {
                    crate::game::combat::decay::set_decay_delay(self.world, creature, f64::from(ms)); // CALL 0x0069F360 at 0x0066C153
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }
}

/// The arguments the combat functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        // GetHealth, GetCreatureMana, GetCreatureMaxMana, GetThreatTableSize, ClearThreatTable,
        // IsPerceivingHostiles, IsPartyPerceivingHostiles, ClearPerceptionList, GetAttackTarget,
        // GetAbilitiesDueToAOEs, IsConjuring, GetNumTactics, GetTacticPresetID, GetWeaponStyle,
        // IsMoving, GetCanDiePermanently, GetCreatureBodyBag
        GET_HEALTH
        | GET_CREATURE_MANA
        | GET_CREATURE_MAX_MANA
        | GET_THREAT_TABLE_SIZE
        | CLEAR_THREAT_TABLE
        | IS_PERCEIVING_HOSTILES
        | IS_PARTY_PERCEIVING_HOSTILES
        | CLEAR_PERCEPTION_LIST
        | GET_ATTACK_TARGET
        | GET_ABILITIES_DUE_TO_AOES
        | IS_CONJURING
        | GET_NUM_TACTICS
        | GET_TACTIC_PRESET_ID
        | GET_WEAPON_STYLE
        | IS_MOVING
        | GET_CAN_DIE_PERMANENTLY
        | GET_CREATURE_BODY_BAG => 1,
        // GetCreatureStamina, GetCreatureMaxStamina, ClearCreatureProperties,
        // DEPRECATED_GetCreatureStrengthModifier
        GET_CREATURE_STAMINA
        | GET_CREATURE_MAX_STAMINA
        | CLEAR_CREATURE_PROPERTIES
        | DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER => 1,
        // SetCreatureMaxStamina, SetCreatureMaxMana, GetWeaponAttackRating, GetWeaponBaseDamage,
        // GetWeaponStrengthModifier, SetDead
        SET_CREATURE_MAX_STAMINA
        | SET_CREATURE_MAX_MANA
        | GET_WEAPON_ATTACK_RATING
        | GET_WEAPON_BASE_DAMAGE
        | GET_WEAPON_STRENGTH_MODIFIER
        | SET_DEAD => 2,
        // GetWeaponArmorPenetration, SetAbilityResult, CanUseConditionedAbility
        GET_WEAPON_ARMOR_PENETRATION | SET_ABILITY_RESULT | CAN_USE_CONDITIONED_ABILITY => 3,
        // SetMaxHealth, SetCreatureMana, SetCreatureStamina, GetThreatEnemy, GetThreatValueBy*,
        // ClearEnemyThreat, IsPerceiving, TriggerPerception, GetPerceivedCreatureList,
        // IsAbilityAvailable, GetConditionedAbilities, Set/AddTacticPresetID, the tactic getters,
        // SwitchWeaponSet, SetBodybagDecayDelay, SpawnBodyBag (SetAttackDuration and
        // SetAimLoopDuration are attack.rs's)
        SET_MAX_HEALTH
        | SET_CREATURE_MANA
        | SET_CREATURE_STAMINA
        | GET_THREAT_ENEMY
        | GET_THREAT_VALUE_BY_INDEX
        | GET_THREAT_VALUE_BY_OBJECT_ID
        | CLEAR_ENEMY_THREAT
        | IS_PERCEIVING
        | TRIGGER_PERCEPTION
        | GET_PERCEIVED_CREATURE_LIST
        | IS_ABILITY_AVAILABLE
        | GET_CONDITIONED_ABILITIES
        | SET_TACTIC_PRESET_ID
        | ADD_TACTIC_PRESET_ID
        | 774..=GET_TACTIC_COMMAND_PARAM
        | GET_TACTIC_TARGET_OBJECT
        | GET_TACTIC_CONDITION_OBJECT
        | GET_TACTIC_COMMAND_ITEM_TAG
        | SWITCH_WEAPON_SET
        | SET_BODYBAG_DECAY_DELAY
        | SPAWN_BODY_BAG => 2,
        // GetCreatureAttribute, UpdateThreatTable, GetRemainingCooldown, GetAbilityCount,
        // SetNumTactics, SetAppearanceType, PlayAdditiveAnimation
        GET_CREATURE_ATTRIBUTE
        | UPDATE_THREAT_TABLE
        | GET_REMAINING_COOLDOWN
        | GET_ABILITY_COUNT
        | SET_NUM_TACTICS
        | SET_APPEARANCE_TYPE
        | PLAY_ADDITIVE_ANIMATION => 3,
        GET_ABILITY_LIST => 3, // GetAbilityList, not in script.ldf (the exe's registration)
        UPDATE_CREATURE_PROPERTY | SET_COOLDOWN => 4, // UpdateCreatureProperty, SetCooldown
        GET_CREATURES_IN_MELEE_RING => 5, // GetCreaturesInMeleeRing (SetAttackResult is attack.rs's)
        SET_TACTIC_ENTRY => 7, // SetTacticEntry
        _ => return None,
    })
}
