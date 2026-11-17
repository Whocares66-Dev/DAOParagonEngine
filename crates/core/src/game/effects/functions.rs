//! The script functions of effects, by their numbers in script.ldf.

use super::{DURATION_PERMANENT, DURATION_TEMPORARY};
use super::{EFFECT, EffectData, creator_of, put};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    APPLY_EFFECT_MODIFY_PROPERTY, APPLY_EFFECT_VISUAL_EFFECT, EFFECT as EFFECT_COMMAND, EFFECT_AREA_OF_EFFECT,
    EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY_HOSTILE,
    ENGINE_APPLY_EFFECT_AT_LOCATION, ENGINE_APPLY_EFFECT_ON_OBJECT, ENGINE_APPLY_EFFECT_ON_PARTY,
    FIRE_HOMING_PROJECTILE, FIRE_PROJECTILE, GET_CURRENT_EFFECT, GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION,
    GET_EFFECT_CREATOR, GET_EFFECT_DURATION_TYPE, GET_EFFECT_FLAGS, GET_EFFECT_FLOAT, GET_EFFECT_ID,
    GET_EFFECT_INTEGER, GET_EFFECT_OBJECT, GET_EFFECT_STRING, GET_EFFECT_TYPE, GET_EFFECTS, GET_EFFECTS_BY_CREATOR,
    GET_EFFECTS_FLAGS, GET_HAS_EFFECTS, GET_LOCAL_EFFECT, HAS_DEATH_EFFECT, IS_EFFECT_VALID, REMOVE_ALL_EFFECTS,
    REMOVE_EFFECT, REMOVE_EFFECT_MODIFY_PROPERTY, REMOVE_EFFECTS_BY_CREATOR, REMOVE_EFFECTS_BY_PARAMETERS,
    SET_EFFECT_ABILITY_ID, SET_EFFECT_ANIMATION, SET_EFFECT_CREATOR, SET_EFFECT_ENGINE_FLOAT,
    SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_ENGINE_OBJECT, SET_EFFECT_ENGINE_VECTOR, SET_EFFECT_FLAGS, SET_EFFECT_FLOAT,
    SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING, SET_INDIVIDUAL_IMPACT_AOE_EVENT,
    SET_IS_CURRENT_EFFECT_VALID, SET_LOCAL_EFFECT, SET_PROJECTILE_IMPACT_EVENT, SIGNAL_DAMAGE,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;

/// The creator argument of `RemoveEffectsByParameters` that adds no `CreatorIs` matcher: -1 (`CMP EAX,-1` at 0x00673A5C).
pub(crate) const CREATOR_ANY: u32 = u32::MAX;

/// The null effect handle, as RSADD reserves it for an `effect` variable (effect_access.md "The factory returns null").
pub(crate) fn null_effect() -> Value {
    Value::Engine(Engine { kind: EFFECT, id: 0 })
}

/// `CGameEffect::Prepare` (0x0065C760, effect_access.md), as each `Engine_Apply*` runs it: a
/// duration type of 1 to 4 or 6 kept, any other made PERMANENT (3); the duration set for a
/// TEMPORARY one alone, in whole milliseconds (seconds times the double 1000.0 at 0x00AEBC00, `ftol` at 0x0065C79A:
/// truncated toward zero, a negative one kept, [`crate::ai::ai_slice::ms_of`]); the creator through
/// `SetCreatorFromObjectId` (0x0079F410, called at 0x0065C7B4: an area of effect's own creator in place of the area,
/// [`creator_of`]); the ability as given.
pub(crate) fn prepare(
    world: &World,
    e: &mut EffectData,
    duration_type: i32,
    duration: f32,
    creator: u32,
    ability: i32,
) {
    e.duration_type = if matches!(duration_type, 1..=4 | 6) {
        duration_type
    } else {
        DURATION_PERMANENT
    };
    if duration_type == DURATION_TEMPORARY {
        e.duration = crate::ai::ai_slice::ms_of(duration) / crate::ai::ai_slice::MS_PER_SECOND;
    }
    e.creator = creator_of(world, creator);
    e.ability = ability;
}

pub(crate) fn put_at<T: Clone>(list: &mut Vec<T>, index: i32, zero: T, value: T) {
    match usize::try_from(index) {
        Ok(i) => put(list, i, zero, value),
        Err(_) if index == -1 => list.clear(),
        Err(_) => {}
    }
}

impl Functions<'_> {
    /// OBJECT_SELF as an engine constructor's creator (EffectDamage, whose caller test is at 0x00662999; EffectImpact
    /// 0x00662A00, at 0x00662B4E; EffectModifyProperty 0x00662BB0, at 0x00662D4C):
    /// `SetCreatorFromObjectId` (0x0079F410) when the caller is an object, which puts an area of
    /// effect's own creator in its place ([`creator_of`]); else the constructor's default, which the scripts see as
    /// OBJECT_INVALID (effect_access.md). EffectAreaOfEffect (0x00662610) does not take it: it stores the caller's id
    /// as it is (`CGameEffect::SetCreator` 0x00A65250 at 0x006627C1).
    pub(crate) fn self_creator(&self, m: &Machine) -> u32 {
        if self.world.get(m.caller).is_some() {
            creator_of(self.world, m.caller)
        } else {
            OBJECT_INVALID
        }
    }

    pub(crate) fn keep_effect(&mut self, e: EffectData) -> Value {
        let id = self.world.keep(EngineData::Effect(e));
        Value::Engine(Engine { kind: EFFECT, id })
    }

    /// An effect popped; the null handle as a default (type-0) effect, for the functions that have not been read for it.
    pub(crate) fn pop_effect(&mut self, m: &mut Machine) -> Result<EffectData, String> {
        Ok(self.pop_effect_or_null(m)?.unwrap_or_default())
    }

    /// An effect popped, or none for the null handle: what RSADD reserves for an `effect` variable (0x00A30700 →
    /// 0x00A2D920(type − 0x10, 0) → the structure factory's slot 8, 0x00674AF0, which returns 0 for an effect with
    /// argument 0, 0x00674C5B; DAOLib dev/script_commands/effect_access.md "The factory returns null"). Only `Effect()`
    /// makes a type-0 object.
    pub(crate) fn pop_effect_or_null(&mut self, m: &mut Machine) -> Result<Option<EffectData>, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: EFFECT, id: 0 }) => Ok(None),
            Value::Engine(Engine { kind: EFFECT, id }) => Ok(Some(match self.world.engine(id) {
                Some(EngineData::Effect(e)) => e.clone(),
                _ => EffectData::default(),
            })),
            v => Err(format!("an effect wanted, {v:?} found")),
        }
    }

    pub(crate) fn effect_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            EFFECT_COMMAND => self.effect(m),
            IS_EFFECT_VALID
            | GET_EFFECT_TYPE
            | GET_EFFECT_CREATOR
            | GET_EFFECT_DURATION_TYPE
            | GET_EFFECT_ABILITY_ID
            | GET_EFFECT_FLAGS
            | GET_EFFECT_ANIMATION
            | GET_EFFECT_ID => self.is_effect_valid(m, command),
            SET_EFFECT_CREATOR | SET_EFFECT_ABILITY_ID | SET_EFFECT_FLAGS | SET_EFFECT_ANIMATION => {
                self.set_effect_creator(m, command)
            }
            GET_EFFECT_INTEGER | GET_EFFECT_FLOAT | GET_EFFECT_OBJECT | GET_EFFECT_STRING => {
                self.get_effect_integer(m, command)
            }
            SET_EFFECT_INTEGER
            | SET_EFFECT_FLOAT
            | SET_EFFECT_OBJECT
            | SET_EFFECT_STRING
            | SET_EFFECT_ENGINE_INTEGER
            | SET_EFFECT_ENGINE_FLOAT
            | SET_EFFECT_ENGINE_OBJECT => self.set_effect_integer(m, command),
            SET_EFFECT_ENGINE_VECTOR => self.set_effect_engine_vector(m),
            ENGINE_APPLY_EFFECT_ON_OBJECT => self.engine_apply_effect_on_object(m, args),
            ENGINE_APPLY_EFFECT_AT_LOCATION => self.engine_apply_effect_at_location(m, args),
            REMOVE_EFFECT => self.remove_effect_command(m),
            REMOVE_EFFECTS_BY_PARAMETERS => self.remove_effects_by_parameters(m),
            REMOVE_ALL_EFFECTS => self.remove_all_effects(m),
            REMOVE_EFFECTS_BY_CREATOR => self.remove_effects_by_creator(m),
            GET_EFFECTS => self.get_effects(m, args),
            GET_HAS_EFFECTS => self.get_has_effects(m, args),
            GET_EFFECTS_BY_CREATOR => self.get_effects_by_creator(m, args),
            HAS_DEATH_EFFECT => self.has_death_effect(m, args),
            GET_EFFECTS_FLAGS => self.get_effects_flags(m, args),
            APPLY_EFFECT_VISUAL_EFFECT => self.apply_effect_visual_effect(m),
            GET_LOCAL_EFFECT => self.get_local_effect(m),
            SET_LOCAL_EFFECT => self.set_local_effect(m),
            GET_CURRENT_EFFECT => self.get_current_effect(m),
            SET_IS_CURRENT_EFFECT_VALID => self.set_is_current_effect_valid(m),
            EFFECT_DAMAGE => self.effect_damage(m),
            EFFECT_IMPACT => self.effect_impact(m),
            EFFECT_MODIFY_PROPERTY | EFFECT_MODIFY_PROPERTY_HOSTILE => self.effect_modify_property(m, command),
            EFFECT_AREA_OF_EFFECT => self.effect_area_of_effect(m, args),
            APPLY_EFFECT_MODIFY_PROPERTY | REMOVE_EFFECT_MODIFY_PROPERTY => {
                self.apply_effect_modify_property(m, command)
            }
            ENGINE_APPLY_EFFECT_ON_PARTY => self.engine_apply_effect_on_party(m),
            SIGNAL_DAMAGE => self.signal_damage(m),
            SET_PROJECTILE_IMPACT_EVENT => self.set_projectile_impact_event(m),
            FIRE_HOMING_PROJECTILE => self.fire_homing_projectile(m),
            FIRE_PROJECTILE => self.fire_projectile_command(m),
            SET_INDIVIDUAL_IMPACT_AOE_EVENT => self.set_individual_impact_aoe_event(m, args),
            _ => unreachable!("handles() lists only these"),
        }
    }
}

pub(crate) fn handles(command: u16) -> bool {
    match command {
        EFFECT_COMMAND
        | IS_EFFECT_VALID
        | GET_EFFECT_TYPE
        | GET_EFFECT_CREATOR
        | GET_EFFECT_DURATION_TYPE
        | GET_EFFECT_ABILITY_ID
        | GET_EFFECT_FLAGS
        | GET_EFFECT_ANIMATION
        | GET_EFFECT_ID
        | SET_IS_CURRENT_EFFECT_VALID => true,
        SET_EFFECT_CREATOR
        | SET_EFFECT_ABILITY_ID
        | SET_EFFECT_FLAGS
        | SET_EFFECT_ANIMATION
        | GET_EFFECT_INTEGER
        | GET_EFFECT_FLOAT
        | GET_EFFECT_OBJECT
        | GET_EFFECT_STRING
        | REMOVE_EFFECT
        | REMOVE_EFFECTS_BY_CREATOR
        | GET_LOCAL_EFFECT => true,
        GET_EFFECTS_FLAGS => true, // GetEffectsFlags
        SET_EFFECT_INTEGER
        | SET_EFFECT_FLOAT
        | SET_EFFECT_OBJECT
        | SET_EFFECT_STRING
        | SET_EFFECT_ENGINE_INTEGER
        | SET_EFFECT_ENGINE_FLOAT
        | SET_EFFECT_ENGINE_OBJECT
        | SET_EFFECT_ENGINE_VECTOR
        | GET_HAS_EFFECTS
        | GET_EFFECTS_BY_CREATOR
        | SET_LOCAL_EFFECT
        | REMOVE_ALL_EFFECTS => true,
        REMOVE_EFFECTS_BY_PARAMETERS => true,
        ENGINE_APPLY_EFFECT_ON_OBJECT | ENGINE_APPLY_EFFECT_AT_LOCATION | APPLY_EFFECT_VISUAL_EFFECT | GET_EFFECTS => {
            true
        }
        HAS_DEATH_EFFECT => true,
        GET_CURRENT_EFFECT => true,
        EFFECT_DAMAGE => true,                                                // EffectDamage
        EFFECT_AREA_OF_EFFECT => true,                                        // EffectAreaOfEffect
        EFFECT_MODIFY_PROPERTY | EFFECT_MODIFY_PROPERTY_HOSTILE => true, // EffectModifyProperty, EffectModifyPropertyHostile
        EFFECT_IMPACT => true,                                           // EffectImpact
        APPLY_EFFECT_MODIFY_PROPERTY | REMOVE_EFFECT_MODIFY_PROPERTY => true, // ApplyEffectModifyProperty, RemoveEffectModifyProperty
        ENGINE_APPLY_EFFECT_ON_PARTY => true,                                 // Engine_ApplyEffectOnParty
        SIGNAL_DAMAGE | SET_PROJECTILE_IMPACT_EVENT => true,                  // SignalDamage, SetProjectileImpactEvent
        FIRE_HOMING_PROJECTILE => true,                                       // FireHomingProjectile
        FIRE_PROJECTILE => true,                                              // FireProjectile
        SET_INDIVIDUAL_IMPACT_AOE_EVENT => true,                              // SetIndividualImpactAOEEvent
        _ => false,
    }
}
