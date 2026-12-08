//! Read and write an effect value's fields and indexed arguments.

use crate::game::effects::script_commands::{self, null_effect};
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION, GET_EFFECT_CREATOR, GET_EFFECT_DURATION_TYPE, GET_EFFECT_FLAGS,
    GET_EFFECT_FLOAT, GET_EFFECT_INTEGER, GET_EFFECT_OBJECT, GET_EFFECT_TYPE, SET_EFFECT_ABILITY_ID,
    SET_EFFECT_CREATOR, SET_EFFECT_ENGINE_FLOAT, SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_ENGINE_OBJECT,
    SET_EFFECT_ENGINE_VECTOR, SET_EFFECT_FLAGS, SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT,
    SET_EFFECT_STRING,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};

#[expect(
    clippy::unused_self,
    reason = "a script command's handler is a member of the commands object, as the exe's CVirtualMachineCommands handlers are, and the handler table calls each alike whether or not it reads the object"
)]
impl Functions<'_> {
    /// The handler of `SET_EFFECT_CREATOR | SET_EFFECT_ABILITY_ID | SET_EFFECT_FLAGS | SET_EFFECT_ANIMATION`.
    pub(crate) fn set_effect_creator(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        // The setters (0x0065C360): on a null effect the value is popped, nothing written and the null pushed
        // back (effect_access.md, SetEffectCreator).
        let e = script_commands::pop_effect_or_null(m)?;
        let value = if command == SET_EFFECT_CREATOR {
            Value::Object(m.pop_object()?)
        } else {
            Value::Int(m.pop_int()?)
        };
        let Some(mut e) = e else {
            m.push(null_effect());
            return Ok(());
        };
        match (command, value) {
            (SET_EFFECT_CREATOR, Value::Object(o)) => e.creator = o,
            (SET_EFFECT_ABILITY_ID, Value::Int(v)) => e.ability = v,
            (SET_EFFECT_FLAGS, Value::Int(v)) => e.flags = v,
            (_, Value::Int(v)) => e.animation = v,
            _ => unreachable!("popped as the command wants"),
        }
        m.push(script_commands::effect_value(e));
        Ok(())
    }

    // GetEffectInteger 0x00651270: handler (DAOLib dev/script_commands)
    /// The handler of `GET_EFFECT_INTEGER | GET_EFFECT_FLOAT | GET_EFFECT_OBJECT | GET_EFFECT_STRING`.
    pub(crate) fn get_effect_integer(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        // GetEffectInteger, Float, Object, String: a null effect gives -1, -1.0, OBJECT_INVALID and the empty
        // string (effect_access.md).
        let e = script_commands::pop_effect_or_null(m)?;
        let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
        let Some(e) = e else {
            m.push(match command {
                GET_EFFECT_INTEGER => Value::Int(-1),
                GET_EFFECT_FLOAT => Value::Float(-1.0),
                GET_EFFECT_OBJECT => Value::Object(OBJECT_INVALID),
                _ => Value::String("".into()),
            });
            return Ok(());
        };
        m.push(match command {
            GET_EFFECT_INTEGER => Value::Int(e.script.ints().get(i).copied().unwrap_or(0)),
            GET_EFFECT_FLOAT => Value::Float(e.script.floats().get(i).copied().unwrap_or(0.0)),
            GET_EFFECT_OBJECT => Value::Object(e.script.objects().get(i).copied().unwrap_or(OBJECT_INVALID)),
            _ => Value::String(e.script.strings().get(i).map_or("", String::as_str).into()),
        });
        Ok(())
    }

    /// IsEffectValid (`ScriptCommand::GETEFFECTVALID` 0x0065D290): the effect popped; 1 for an effect with a type
    /// (+0x24) that is not marked invalid (+0x48), 0 for one without, and for the null handle an empty effect variable
    /// holds (RSADD pushes null, effect_access.md "The factory returns null").
    pub(crate) fn is_effect_valid(&self, m: &mut Machine) -> Result<(), String> {
        let e = script_commands::pop_effect_or_null(m)?;
        let valid = e.is_some_and(|e| e.kind != 0 && !e.invalid);
        m.push(Value::Int(valid.into()));
        Ok(())
    }

    /// GetEffectType (604), GetEffectFlags (605), GetEffectAnimation (607), GetEffectDurationType (608),
    /// GetEffectCreator (612), GetEffectID (614) and GetEffectAbilityID (620): one handler in the exe
    /// (`ScriptCommand::GetEffectProperty` 0x0065C270), which pops the effect and switches on the number for the field
    /// of the copy. The null handle answers the -1 the answer starts with (`or eax,-1`), OBJECT_INVALID for the
    /// creator, which alone is pushed as an object; a type-0 effect from Effect() answers its fields.
    pub(crate) fn get_effect_property(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        let Some(e) = script_commands::pop_effect_or_null(m)? else {
            m.push(match command {
                GET_EFFECT_CREATOR => Value::Object(OBJECT_INVALID),
                _ => Value::Int(-1),
            });
            return Ok(());
        };
        m.push(match command {
            GET_EFFECT_TYPE => Value::Int(e.kind),
            GET_EFFECT_CREATOR => Value::Object(e.creator),
            GET_EFFECT_DURATION_TYPE => Value::Int(e.duration_type),
            GET_EFFECT_ABILITY_ID => Value::Int(e.ability),
            GET_EFFECT_FLAGS => Value::Int(e.flags),
            GET_EFFECT_ANIMATION => Value::Int(e.animation),
            _ => Value::Int(e.id),
        });
        Ok(())
    }

    /// The handler of `SET_EFFECT_INTEGER | SET_EFFECT_FLOAT | SET_EFFECT_OBJECT | SET_EFFECT_STRING`
    /// (`ScriptCommand::SetEffectValue` 0x00651430) and `SET_EFFECT_ENGINE_INTEGER | SET_EFFECT_ENGINE_VECTOR |
    /// SET_EFFECT_ENGINE_FLOAT | SET_EFFECT_ENGINE_OBJECT` (`ScriptCommand::SetEffectEngineValue` 0x00660650):
    /// pops the effect, the index, then the typed value (failing on wrong type even for a null effect), writes to the
    /// effect's `script` or `engine` arrays, and pushes the effect (or null) back.
    pub(crate) fn set_effect_value(&self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut e = script_commands::pop_effect_or_null(m)?;
        let i = m.pop_int()?;
        let arrays = e.as_mut().map(|e| {
            if matches!(
                command,
                SET_EFFECT_INTEGER | SET_EFFECT_FLOAT | SET_EFFECT_OBJECT | SET_EFFECT_STRING
            ) {
                &mut e.script
            } else {
                &mut e.engine
            }
        });
        match command {
            SET_EFFECT_INTEGER | SET_EFFECT_ENGINE_INTEGER => {
                let v = m.pop_int()?;
                if let Some(a) = arrays {
                    a.set_int_at(i, v);
                }
            }
            SET_EFFECT_FLOAT | SET_EFFECT_ENGINE_FLOAT => {
                let v = m.pop_float()?;
                if let Some(a) = arrays {
                    a.set_float_at(i, v);
                }
            }
            SET_EFFECT_OBJECT | SET_EFFECT_ENGINE_OBJECT => {
                let v = m.pop_object()?;
                if let Some(a) = arrays {
                    a.set_object_at(i, v);
                }
            }
            SET_EFFECT_ENGINE_VECTOR => {
                let v = m.pop_vector()?;
                if let Some(a) = arrays {
                    a.set_vector_at(i, v);
                }
            }
            _ => {
                let v = m.pop_string()?;
                if let Some(a) = arrays {
                    a.set_string_at(i, v.to_string());
                }
            }
        }
        m.push(e.map_or_else(null_effect, script_commands::effect_value));
        Ok(())
    }
}
