//! The script functions of a creature in a fight, by their numbers in script.ldf.

use crate::scripting::commands::names::{
    ADD_TACTIC_PRESET_ID, CAN_USE_CONDITIONED_ABILITY, CLEAR_CREATURE_PROPERTIES, CLEAR_ENEMY_THREAT,
    CLEAR_PERCEPTION_LIST, CLEAR_THREAT_TABLE, DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER, GET_ABILITIES_DUE_TO_AOES,
    GET_ABILITY_COUNT, GET_ABILITY_LIST, GET_ATTACK_TARGET, GET_CAN_DIE_PERMANENTLY, GET_CONDITIONED_ABILITIES,
    GET_CREATURE_ATTRIBUTE, GET_CREATURE_BODY_BAG, GET_CREATURE_MANA, GET_CREATURE_MAX_MANA, GET_CREATURE_MAX_STAMINA,
    GET_CREATURE_STAMINA, GET_CREATURES_IN_MELEE_RING, GET_HEALTH, GET_NUM_TACTICS, GET_PERCEIVED_CREATURE_LIST,
    GET_REMAINING_COOLDOWN, GET_TACTIC_COMMAND_ITEM_TAG, GET_TACTIC_COMMAND_PARAM, GET_TACTIC_CONDITION_OBJECT,
    GET_TACTIC_PRESET_ID, GET_TACTIC_TARGET_OBJECT, GET_THREAT_ENEMY, GET_THREAT_TABLE_SIZE, GET_THREAT_VALUE_BY_INDEX,
    GET_THREAT_VALUE_BY_OBJECT_ID, GET_WEAPON_ARMOR_PENETRATION, GET_WEAPON_ATTACK_RATING, GET_WEAPON_BASE_DAMAGE,
    GET_WEAPON_STRENGTH_MODIFIER, GET_WEAPON_STYLE, IS_ABILITY_AVAILABLE, IS_CONJURING, IS_MOVING,
    IS_PARTY_PERCEIVING_HOSTILES, IS_PERCEIVING, IS_PERCEIVING_HOSTILES, PLAY_ADDITIVE_ANIMATION, SET_ABILITY_RESULT,
    SET_APPEARANCE_TYPE, SET_BODYBAG_DECAY_DELAY, SET_COOLDOWN, SET_CREATURE_MANA, SET_CREATURE_MAX_MANA,
    SET_CREATURE_MAX_STAMINA, SET_CREATURE_STAMINA, SET_DEAD, SET_MAX_HEALTH, SET_NUM_TACTICS, SET_TACTIC_ENTRY,
    SET_TACTIC_PRESET_ID, SPAWN_BODY_BAG, SWITCH_WEAPON_SET, TRIGGER_PERCEPTION, UPDATE_CREATURE_PROPERTY,
    UPDATE_THREAT_TABLE,
};

/// How far `TriggerPerception` sees, on the ground (0x006A2BB0's double 60.0 at 0x00B03BF8; its doc comment: "the
/// visual radius (about 60m)").
pub(crate) const VISUAL_RADIUS: f32 = 60.0;

/// The first single type of GetAbilityList's case 1 to 3: talents (the loop's counter starts at 1, 0x0071D985).
pub(crate) const TALENTS: i32 = 1;
/// The last single type of GetAbilityList's case 1 to 3: skills (the loop ends at 3, `CMP EDI,3` at 0x0071D9A3).
pub(crate) const SKILLS: i32 = 3;

/// The hostile flag of GetCreaturesInMeleeRing that filters: exactly 1 (`0x0067143E CMP [ESP+0x20],1`).
pub(crate) const HOSTILE_ONLY_FLAG: i32 = 1;

/// The default float answer of the weapon getters' shared handler (0x0066A3B0): -0.1, the
/// constant at 0x00B0839C.
pub(crate) const WEAPON_DEFAULT: f32 = -0.1;

/// The arguments the combat functions take (script.ldf).
pub(crate) fn handles(command: u16) -> bool {
    match command {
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
        | GET_CREATURE_BODY_BAG => true,
        // GetCreatureStamina, GetCreatureMaxStamina, ClearCreatureProperties,
        // DEPRECATED_GetCreatureStrengthModifier
        GET_CREATURE_STAMINA
        | GET_CREATURE_MAX_STAMINA
        | CLEAR_CREATURE_PROPERTIES
        | DEPRECATED_GET_CREATURE_STRENGTH_MODIFIER => true,
        // SetCreatureMaxStamina, SetCreatureMaxMana, GetWeaponAttackRating, GetWeaponBaseDamage,
        // GetWeaponStrengthModifier, SetDead
        SET_CREATURE_MAX_STAMINA
        | SET_CREATURE_MAX_MANA
        | GET_WEAPON_ATTACK_RATING
        | GET_WEAPON_BASE_DAMAGE
        | GET_WEAPON_STRENGTH_MODIFIER
        | SET_DEAD => true,
        // GetWeaponArmorPenetration, SetAbilityResult, CanUseConditionedAbility
        GET_WEAPON_ARMOR_PENETRATION | SET_ABILITY_RESULT | CAN_USE_CONDITIONED_ABILITY => true,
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
        | SPAWN_BODY_BAG => true,
        // GetCreatureAttribute, UpdateThreatTable, GetRemainingCooldown, GetAbilityCount,
        // SetNumTactics, SetAppearanceType, PlayAdditiveAnimation
        GET_CREATURE_ATTRIBUTE
        | UPDATE_THREAT_TABLE
        | GET_REMAINING_COOLDOWN
        | GET_ABILITY_COUNT
        | SET_NUM_TACTICS
        | SET_APPEARANCE_TYPE
        | PLAY_ADDITIVE_ANIMATION => true,
        GET_ABILITY_LIST => true, // GetAbilityList, not in script.ldf (the exe's registration)
        UPDATE_CREATURE_PROPERTY | SET_COOLDOWN => true, // UpdateCreatureProperty, SetCooldown
        GET_CREATURES_IN_MELEE_RING => true, // GetCreaturesInMeleeRing (SetAttackResult is attack.rs's)
        SET_TACTIC_ENTRY => true, // SetTacticEntry
        _ => false,
    }
}
