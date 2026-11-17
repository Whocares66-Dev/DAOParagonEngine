//! The combat script commands: their tables (by command number, a handler each) and the handlers' files.

use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_TACTIC_PRESET_ID, CAN_USE_CONDITIONED_ABILITY, CLEAR_CREATURE_PROPERTIES, CLEAR_ENEMY_THREAT,
    CLEAR_PERCEPTION_LIST, CLEAR_THREAT_TABLE, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, GET_ABILITIES_DUE_TO_AOES,
    GET_ABILITY_COUNT, GET_ABILITY_LIST, GET_ATTACK_IMPACT_DAMAGE_EFFECT, GET_ATTACK_TARGET, GET_CAN_DIE_PERMANENTLY,
    GET_CONDITIONED_ABILITIES, GET_CREATURE_ATTRIBUTE, GET_CREATURE_BODY_BAG, GET_CREATURE_MANA, GET_CREATURE_MAX_MANA,
    GET_CREATURE_MAX_STAMINA, GET_CREATURE_STAMINA, GET_CREATURES_IN_MELEE_RING, GET_HEALTH, GET_NUM_TACTICS,
    GET_PERCEIVED_CREATURE_LIST, GET_REMAINING_COOLDOWN, GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_COMMAND_PARAM,
    GET_TACTIC_CONDITION_OBJECT, GET_TACTIC_PRESET_ID, GET_TACTIC_TARGET_OBJECT, GET_THREAT_ENEMY,
    GET_THREAT_TABLE_SIZE, GET_THREAT_VALUE_BY_INDEX, GET_THREAT_VALUE_BY_OBJECT_ID, GET_WEAPON_ARMOR_PENETRATION,
    GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE, GET_WEAPON_STRENGTH_MODIFIER, GET_WEAPON_STYLE,
    IS_ABILITY_AVAILABLE, IS_CONJURING, IS_MOVING, IS_PARTY_PERCEIVING_HOSTILES, IS_PERCEIVING, IS_PERCEIVING_HOSTILES,
    PLAY_ADDITIVE_ANIMATION, SET_ABILITY_RESULT, SET_AIM_LOOP_DURATION, SET_APPEARANCE_TYPE, SET_ATTACK_DURATION,
    SET_ATTACK_RESULT, SET_BODYBAG_DECAY_DELAY, SET_COOLDOWN, SET_CREATURE_MANA, SET_CREATURE_MAX_MANA,
    SET_CREATURE_MAX_STAMINA, SET_CREATURE_STAMINA, SET_DEAD, SET_MAX_HEALTH, SET_NUM_TACTICS, SET_TACTIC_ENTRY,
    SET_TACTIC_PRESET_ID, SPAWN_BODY_BAG, SWITCH_WEAPON_SET, TRIGGER_PERCEPTION, UPDATE_CREATURE_PROPERTY,
    UPDATE_THREAT_TABLE,
};
use crate::scripting::machine::Machine;

mod abilities;
mod attacks;
mod creature_state;
mod perception;
mod properties;
mod tactics;
mod threat;
mod weapons;

impl Functions<'_> {
    /// A combat function by its number (one `handles` lists).
    pub(crate) fn combat_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            GET_HEALTH => self.get_health(m),
            SET_MAX_HEALTH => self.set_max_health(m),
            SET_CREATURE_MAX_STAMINA | SET_CREATURE_MAX_MANA => self.set_creature_max_stamina(m),
            GET_CREATURE_MANA | GET_CREATURE_MAX_MANA | GET_CREATURE_STAMINA | GET_CREATURE_MAX_STAMINA => {
                self.get_creature_mana(m, command)
            }
            SET_CREATURE_MANA | SET_CREATURE_STAMINA => self.set_creature_mana(m),
            UPDATE_CREATURE_PROPERTY => self.update_creature_property(m),
            GET_CREATURE_ATTRIBUTE => self.get_creature_attribute(m),
            CLEAR_CREATURE_PROPERTIES => self.clear_creature_properties(m, args),
            GET_THREAT_TABLE_SIZE => self.get_threat_table_size(m),
            GET_THREAT_ENEMY | GET_THREAT_VALUE_BY_INDEX => self.get_threat_enemy(m, command),
            GET_THREAT_VALUE_BY_OBJECT_ID => self.get_threat_value_by_object_id(m),
            UPDATE_THREAT_TABLE => self.update_threat_table(m),
            CLEAR_THREAT_TABLE => self.clear_threat_table(m),
            CLEAR_ENEMY_THREAT => self.clear_enemy_threat(m),
            IS_PERCEIVING => self.is_perceiving(m),
            IS_PERCEIVING_HOSTILES => self.is_perceiving_hostiles(m, args),
            IS_PARTY_PERCEIVING_HOSTILES => self.is_party_perceiving_hostiles(m, args),
            TRIGGER_PERCEPTION => self.trigger_perception(m),
            GET_PERCEIVED_CREATURE_LIST => self.get_perceived_creature_list(m),
            CLEAR_PERCEPTION_LIST => self.clear_perception_list_command(m),
            GET_ATTACK_TARGET => self.get_attack_target(m),
            GET_CREATURES_IN_MELEE_RING => self.get_creatures_in_melee_ring(m, args),
            GET_REMAINING_COOLDOWN => self.get_remaining_cooldown(m, args),
            SET_COOLDOWN => self.set_cooldown(m, args),
            GET_ABILITY_LIST => self.get_ability_list(m),
            IS_ABILITY_AVAILABLE => self.is_ability_available(m),
            GET_ABILITY_COUNT => self.get_ability_count(m, args),
            GET_ABILITIES_DUE_TO_AOES => self.get_abilities_due_to_aoes(m),
            GET_CONDITIONED_ABILITIES => self.get_conditioned_abilities(m),
            IS_CONJURING => self.is_conjuring(m),
            CAN_USE_CONDITIONED_ABILITY => self.can_use_conditioned_ability(m),
            GET_NUM_TACTICS | GET_TACTIC_PRESET_ID => self.get_num_tactics(m, command),
            SET_NUM_TACTICS => self.set_num_tactics(m, args),
            ADD_TACTIC_PRESET_ID => self.add_tactic_preset_id(m),
            SET_TACTIC_PRESET_ID => self.set_tactic_preset_id(m),
            774..=GET_TACTIC_COMMAND_PARAM => self.is_tactic_enabled(m, command),
            GET_TACTIC_TARGET_OBJECT | GET_TACTIC_CONDITION_OBJECT => self.get_tactic_target_object(m, command),
            GET_TACTIC_COMMAND_ITEM_TAG => self.get_tactic_command_item_tag(m),
            SET_TACTIC_ENTRY => self.set_tactic_entry(m),
            GET_WEAPON_STYLE => self.get_weapon_style(m, args),
            DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER => self.deprecated_get_creature_strength_modifier(m),
            GET_WEAPON_ATTACK_RATING | GET_WEAPON_BASE_DAMAGE | GET_WEAPON_ARMOR_PENETRATION => {
                self.get_weapon_attack_rating(m, command)
            }
            GET_WEAPON_STRENGTH_MODIFIER => self.get_weapon_strength_modifier(m),
            SWITCH_WEAPON_SET => self.switch_weapon_set_command(m),
            SET_APPEARANCE_TYPE => self.set_appearance_type(m, args),
            IS_MOVING => self.is_moving(m),
            GET_CAN_DIE_PERMANENTLY => self.get_can_die_permanently(m),
            GET_CREATURE_BODY_BAG => self.get_creature_body_bag(m),
            SPAWN_BODY_BAG => self.spawn_body_bag(m, args),
            SET_DEAD => {
                // SetDead: the exe registers no handler for 729 (the coverage example's handler
                // column is empty; no shipped script calls it), so ExecuteCommand (0x0064DD60)
                // answers -642 before popping anything and the calling script aborts, as for 649
                // and 650 (gui.rs). IsDead is health at or below 0, there is no flag to set.
                Err(format!(
                    "script function {command} has no implementation in the game (-642): the script aborts"
                ))
            }
            SET_ABILITY_RESULT => self.set_ability_result(m, args),
            PLAY_ADDITIVE_ANIMATION => self.play_additive_animation(m),
            SET_BODYBAG_DECAY_DELAY => self.set_bodybag_decay_delay(m, args),
            _ => unreachable!("handles() lists only these"),
        }
    }

    /// An attack function by its number (one `handles` lists).
    pub(crate) fn attack_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        match command {
            SET_ATTACK_RESULT => self.set_attack_result(m),
            SET_ATTACK_DURATION | SET_AIM_LOOP_DURATION => self.set_attack_duration(m, command),
            GET_ATTACK_IMPACT_DAMAGE_EFFECT => self.get_attack_impact_damage_effect(m),
            _ => unreachable!("handles() lists only these"),
        }
    }
}
