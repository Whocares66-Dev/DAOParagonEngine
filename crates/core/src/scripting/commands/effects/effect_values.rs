//! The script commands' handlers of an effect value (its constructors, its fields' getters and setters, the local and current effect), each a slot of the exe's `CVirtualMachineCommands` table.

use crate::game::effects::life;
use crate::game::effects::record;
use crate::game::effects::script_commands;
use crate::game::effects::script_commands::null_effect;
use crate::game::effects::{
    EffectData, TYPE_AOE, TYPE_DAMAGE, TYPE_DECREASE_PROPERTY, TYPE_IMPACT, TYPE_MODIFY_PROPERTY,
};
use crate::scripting::commands;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    EFFECT_MODIFY_PROPERTY_HOSTILE, GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION, GET_EFFECT_CREATOR,
    GET_EFFECT_DURATION_TYPE, GET_EFFECT_FLAGS, GET_EFFECT_FLOAT, GET_EFFECT_INTEGER, GET_EFFECT_OBJECT,
    GET_EFFECT_TYPE, SET_EFFECT_ABILITY_ID, SET_EFFECT_CREATOR, SET_EFFECT_ENGINE_FLOAT, SET_EFFECT_ENGINE_INTEGER,
    SET_EFFECT_ENGINE_VECTOR, SET_EFFECT_FLAGS, SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // Effect 0x0065C460: handler (DAOLib dev/script_commands)
    pub(crate) fn effect(&mut self, m: &mut Machine) -> Result<(), String> {
        let kind = m.pop_int()?;
        // The creator is the caller's id only where it is a game object, an area of effect's replaced by its own
        // creator (SetCreatorFromObjectId 0x0079F410, reached at 0x0065C510, the caller's lookup at 0x0065C519); else it stays -1.
        let creator = script_commands::self_creator(self.game.world, m);
        let e = record::new_effect(self.game.world, self.game.tables, kind, creator); // EFFECT's CGameEffect constructor call, 0x0065C4DD
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    /// The handler of `SET_EFFECT_CREATOR | SET_EFFECT_ABILITY_ID | SET_EFFECT_FLAGS | SET_EFFECT_ANIMATION`.
    pub(crate) fn set_effect_creator(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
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
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    // GetEffectInteger 0x00651270: handler (DAOLib dev/script_commands)
    /// The handler of `GET_EFFECT_INTEGER | GET_EFFECT_FLOAT | GET_EFFECT_OBJECT | GET_EFFECT_STRING`.
    pub(crate) fn get_effect_integer(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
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
            _ => Value::String(e.script.strings().get(i).cloned().unwrap_or_default().into()),
        });
        Ok(())
    }

    // GetLocalEffect 0x00657670: handler (DAOLib dev/script_commands)
    pub(crate) fn get_local_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetLocalEffect (`ScriptBackend::ForScript_GetLocalEffect` 0x00703210): the object popped, then the name.
        // No such object (GetGameObjectById null, `JZ` at 0x00657721), or one with no variable table: the null
        // effect pushed (EDI's 0 at 0x006576BC). Only three classes keep a table: an area by its type byte (4,
        // +0x260 at 0x00657733), the module (3, +0x394 at 0x00657746) and a `CCObject` by its cast (slot +0x18,
        // +0x2E0 at 0x00657760); the party, a world map or a pin has none (`JZ` at 0x00657755,
        // `ObjectType::has_script_state`). Else a copy of the variable's effect (`CGameEffect_copy` 0x00A65130),
        // or, with no variable of that name, a new `CGameEffect(0)` (0x00703287): type 0, id 0, its creator the
        // constructor's -1 (0x00A652FD).
        // Not ported: the VM's error codes for a failed pop or push (0x006576D8, 0x006577B7), which are `?` here;
        // `operator new` answering null (0x007032A3), which Rust's allocation never does; the key built from the
        // name (0x00657777) and the frees (0x006577CA, 0x004C0DB0), which the map and ownership do.
        let object = m.pop_object()?;
        let name = m.pop_string()?;
        let Some(o) = self.game.world.kept_script_state(object) else {
            m.push(null_effect());
            return Ok(());
        };
        let e = match o.locals.effects.get(&*name).cloned() {
            Some(e) => e,
            None => record::new_effect(self.game.world, self.game.tables, 0, OBJECT_INVALID),
        };
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    // SetLocalEffect 0x00657800: handler (DAOLib dev/script_commands)
    pub(crate) fn set_local_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetLocalEffect (`ScriptBackend::ForScript_SetLocalEffect` 0x007040C0): the object popped, the name, then
        // the effect. No such object (GetGameObjectById null, `JZ` at 0x006578C4), or one with no variable table,
        // stores nothing: only an area by its type byte (4, +0x260 at 0x006578D6), the module (3, +0x394 at
        // 0x006578E7) and a `CCObject` by its cast (slot +0x18, +0x2E0 at 0x00657901) keep one; the party, a world
        // map or a pin has none (`JZ` at 0x006578F6, `ObjectType::has_script_state`).
        // Not ported: the VM's error codes for a failed pop (0x00657865, 0x00657890), which are `?` here; the key
        // built from the name (0x0065791D) and the frees (0x0065794A, 0x004C0DB0), which the map and ownership do.
        // Left: the null effect (an `effect` variable never assigned), which the exe hands on unchecked
        // (0x00657927) and both copies read through (`MOV EAX,[EDI+0x20]` at 0x00A65169, `MOV EDX,[ECX+0x4]` at
        // 0x007023D6): a crash under a name found. Here it is stored as an empty effect (`pop_effect`).
        let object = m.pop_object()?;
        let name = m.pop_string()?.to_string();
        let e = script_commands::pop_effect(m)?;
        // ForScript_SetLocalEffect (0x007040C0): a declared name only (`FindOrCreateVariable` 0x00703BF0 with
        // create 0, `PUSH 0x0` at 0x0065792D), as the other setters; the effect stored as a copy
        // (`CGameEffect_copy` 0x00A65130 into a new one, `operator=` 0x007023D0 over one already there).
        if let Some(o) = self.game.world.kept_script_state_mut(object) {
            commands::store(&mut o.locals.effects, name, e);
        }
        Ok(())
    }

    // GetCurrentEffect 0x006604D0: handler (DAOLib dev/script_commands)
    pub(crate) fn get_current_effect(&mut self, m: &mut Machine) -> Result<(), String> {
        // GetCurrentEffect (ScriptCommand::GETCURRENTEFFECT 0x006604D0): a copy of the effect 0 of the calling
        // object's own current event where that is an APPLY_EFFECT or REMOVE_EFFECT one ([`Self::current_effect`]),
        // so a script run on the object by no event of its own (Deprecated_ExecuteScript) inside one reads it too;
        // with no event, any other, or no such object, the null effect (the `edi = 0` default pushed through
        // structure 3 at 0x00660561; effect_access.md), which GetEffectType reads as -1 and IsEffectValid as 0.
        let v = match life::current_effect(self.game.world, m.caller).cloned() {
            Some(e) => script_commands::effect_value(e),
            None => null_effect(),
        };
        m.push(v);
        Ok(())
    }

    // SetIsCurrentEffectValid 0x00660580: handler (DAOLib dev/script_commands)
    pub(crate) fn set_is_current_effect_valid(&mut self, m: &mut Machine) -> Result<(), String> {
        // SetIsCurrentEffectValid (ScriptCommand::SETISCURRENTEFFECTVALID 0x00660580): the effect found as
        // GetCurrentEffect finds it (0x00660580's lookup is 0x006604D0's, [`Self::current_effect`]: effect 0 of the
        // caller's own APPLY_EFFECT or REMOVE_EFFECT event) has its invalid word set to "the value is 0" (`SETZ` at
        // 0x0066063A, `SetInvalidWord` 0x00424030 at 0x00660640), whatever ran the event: so GetCurrentEffect's copy
        // reads it after. Nothing is done with no such effect. The code that raised the event reads the word once it
        // is done; here that is the raise's own flag (`Running::valid`), set too while a raise is running.
        let valid = m.pop_int()? != 0;
        if life::current_effect(self.game.world, m.caller).is_some() {
            if let Some(v) = self.game.world.effect_events.valid.as_mut() {
                *v = valid;
            }
            if let Some(e) = self
                .game
                .world
                .script_state_mut(m.caller)
                .and_then(|o| o.current_event.as_mut())
                .and_then(|e| e.effects.first_mut())
            {
                e.invalid = !valid;
            }
        }
        Ok(())
    }

    // EffectDamage 0x00662870: handler (DAOLib dev/script_commands)
    pub(crate) fn effect_damage(&mut self, m: &mut Machine) -> Result<(), String> {
        // EffectDamage: the amount in float 0, the damage type, flags and impact effect in
        // ints 0 to 2 (effect_damage_h reads them so; the exe sets them so).
        let amount = m.pop_float()?;
        let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
        let creator = script_commands::self_creator(self.game.world, m);
        let e = EffectData {
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                ints,
                floats: vec![amount],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..record::new_effect(self.game.world, self.game.tables, TYPE_DAMAGE, creator) // EffectDamage 0x00662870: creator set at 0x006629A6
        };
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    pub(crate) fn effect_impact(&mut self, m: &mut Machine) -> Result<(), String> {
        // EffectImpact (0x00662A00, effect_access.md): the damage in float 0, the weapon
        // (unchecked) in object 0, the impact effect, ability and damage type in ints 0 to
        // 2 (combat_h reads them so); its creator OBJECT_SELF where that is an object.
        let damage = m.pop_float()?;
        let weapon = m.pop_object()?;
        let ints = vec![m.pop_int()?, m.pop_int()?, m.pop_int()?];
        let creator = script_commands::self_creator(self.game.world, m);
        let e = EffectData {
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                ints,
                floats: vec![damage],
                objects: vec![weapon],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..record::new_effect(self.game.world, self.game.tables, TYPE_IMPACT, creator)
        };
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    /// The handler of `EFFECT_MODIFY_PROPERTY | EFFECT_MODIFY_PROPERTY_HOSTILE`.
    pub(crate) fn effect_modify_property(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // EffectModifyProperty, and its hostile twin (EFFECT_TYPE_DECREASE_PROPERTY):
        // property i in int i, its change in float i; the second and third pairs only
        // while their property is above 0 (0x00662BB0, effect_access.md); its creator
        // OBJECT_SELF where that is an object.
        let kind = if command == EFFECT_MODIFY_PROPERTY_HOSTILE {
            TYPE_DECREASE_PROPERTY
        } else {
            TYPE_MODIFY_PROPERTY
        };
        let creator = script_commands::self_creator(self.game.world, m);
        let mut e = record::new_effect(self.game.world, self.game.tables, kind, creator);
        let mut taking = true;
        for slot in 0..3 {
            let property = m.pop_int()?;
            let change = m.pop_float()?;
            taking &= slot == 0 || property > 0;
            if taking {
                e.script.push_int(property);
                e.script.push_float(change);
            }
        }
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    // EffectAreaOfEffect 0x00662610: handler (DAOLib dev/script_commands)
    pub(crate) fn effect_area_of_effect(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // EffectAreaOfEffect (effect_access.md): its id in int 0, its script in string 0 with the
        // first ".ncs" REMOVED (0x00662765 calls the replace 0x004C2FC0 on the script with the pattern
        // 0x00B00A38 ".ncs" first, its length taken for the cut, and 0x00ADEF14, "", second), its visual
        // effect in engine int 2 (EFFECT_INTEGER_VFX, the +0x54 arrays) where one is given. Its apply makes the
        // area (aoe.rs).
        // Not ported: the VM's error codes for a failed pop or push (0x0066268C, 0x006626BA, 0x0066280F), which
        // are `?` here, `Machine::push` never failing; `operator new` answering null (0x006626FA), which Rust's
        // allocation never does; the local effect's deleting destructor once the VM holds its copy (0x00662822)
        // and the wide strings' (0x004C0DB0), which ownership does.
        let id = m.pop_int()?;
        let script = m.stack_pop_resource()?; // StackPopResource, 0x0066269D
        // The visual effect is popped for more than 2 arguments alone (`006626cc CMP argc,2 / JLE`), else 0.
        let vfx = if args > 2 { m.pop_int()? } else { 0 };
        // The creator is the caller's id itself wherever `GetGameObjectById` (0x005D5840 at 0x006627B2) answers it,
        // an area and the module too but not the party, which the object array does not hold: `CGameEffect::SetCreator`
        // (0x00A65250 at 0x006627C1) stores it as given, so an area of effect calling stays the creator, not its own
        // creator as `SetCreatorFromObjectId` would make it. Else the constructor's -1.
        let creator = if self
            .game
            .world
            .get(m.caller)
            .is_some_and(|o| o.kind != ObjectType::Party)
        {
            m.caller
        } else {
            OBJECT_INVALID
        };
        let mut e = EffectData {
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                ints: vec![id],
                // String::ToLowerAscii first (0x0066271C), so a ".NCS" is cut too and the name is kept in lower case.
                strings: vec![script.to_ascii_lowercase().replacen(".ncs", "", 1)],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..record::new_effect(self.game.world, self.game.tables, TYPE_AOE, creator)
        };
        if vfx > 0 {
            e.engine.set_int(2, vfx);
        }
        let v = script_commands::effect_value(e);
        m.push(v);
        Ok(())
    }

    /// IsEffectValid (`ScriptCommand::GETEFFECTVALID` 0x0065D290): the effect popped; 1 for an effect with a type
    /// (+0x24) that is not marked invalid (+0x48), 0 for one without, and for the null handle an empty effect variable
    /// holds (RSADD pushes null, effect_access.md "The factory returns null").
    pub(crate) fn is_effect_valid(&mut self, m: &mut Machine) -> Result<(), String> {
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
    pub(crate) fn get_effect_property(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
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

    /// SetEffectInteger (684), SetEffectFloat (686), SetEffectObject (688) and SetEffectString (690): one handler in
    /// the exe (`ScriptCommand::SetEffectValue` 0x00651430). It pops the effect and the index, then the value by the
    /// number's own typed pop (`StackPopInteger`, `StackPopFloat`, `StackPopObject`, `StackPopString`), which fails
    /// the command for a value of another type before the effect is looked at, a null effect's too. The value goes
    /// into the script's arguments of the effect (`CDataArrays::SetInteger` and its like: the list grows to the index;
    /// -1 empties it, [`DataArrays::set_int_at`](crate::game::data_arrays::DataArrays::set_int_at) and its kin) and
    /// the effect is pushed back; for a null effect nothing is written and the null is pushed back.
    pub(crate) fn set_effect_value(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut e = script_commands::pop_effect_or_null(m)?;
        let i = m.pop_int()?;
        match command {
            SET_EFFECT_INTEGER => {
                let v = m.pop_int()?;
                if let Some(e) = e.as_mut() {
                    e.script.set_int_at(i, v);
                }
            }
            SET_EFFECT_FLOAT => {
                let v = m.pop_float()?;
                if let Some(e) = e.as_mut() {
                    e.script.set_float_at(i, v);
                }
            }
            SET_EFFECT_OBJECT => {
                let v = m.pop_object()?;
                if let Some(e) = e.as_mut() {
                    e.script.set_object_at(i, v);
                }
            }
            _ => {
                let v = m.pop_string()?;
                if let Some(e) = e.as_mut() {
                    e.script.set_string_at(i, v.to_string());
                }
            }
        }
        let v = match e {
            Some(e) => script_commands::effect_value(e),
            None => null_effect(),
        };
        m.push(v);
        Ok(())
    }

    /// SetEffectEngineInteger (655), SetEffectEngineVector (727), SetEffectEngineFloat (761) and
    /// SetEffectEngineObject (762): one handler in the exe (`ScriptCommand::SetEffectEngineValue` 0x00660650). It
    /// pops the effect and the index, then the value by the number's own typed pop (0x006606C7's table) before it
    /// tests the effect (0x00660752), so a value of another type fails the command for a null effect too
    /// (0xFFFFFD81). The value goes into the engine's arguments of the effect, apart from the script's (effect+0x54,
    /// effect_access.md), and the effect is pushed back; for a null effect nothing is written and the null is pushed
    /// back.
    pub(crate) fn set_effect_engine_value(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let mut e = script_commands::pop_effect_or_null(m)?;
        let i = m.pop_int()?;
        match command {
            SET_EFFECT_ENGINE_INTEGER => {
                let v = m.pop_int()?;
                if let Some(e) = e.as_mut() {
                    e.engine.set_int_at(i, v);
                }
            }
            SET_EFFECT_ENGINE_VECTOR => {
                let v = m.pop_vector()?;
                if let Some(e) = e.as_mut() {
                    e.engine.set_vector_at(i, v);
                }
            }
            SET_EFFECT_ENGINE_FLOAT => {
                let v = m.pop_float()?;
                if let Some(e) = e.as_mut() {
                    e.engine.set_float_at(i, v);
                }
            }
            _ => {
                let v = m.pop_object()?;
                if let Some(e) = e.as_mut() {
                    e.engine.set_object_at(i, v);
                }
            }
        }
        let v = match e {
            Some(e) => script_commands::effect_value(e),
            None => null_effect(),
        };
        m.push(v);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::game::effects::EffectData;
    use crate::scripting::events::EventData;
    use crate::world::World;

    /// The effect of an APPLY_EFFECT or REMOVE_EFFECT event: type 1013, id 42, ints [3, 4].
    fn applied() -> EffectData {
        EffectData {
            kind: 1013,
            id: 42,
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                ints: vec![3, 4],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..EffectData::default()
        }
    }

    /// `o`'s own current event: of `kind`, holding `effects`.
    fn with_event(w: &mut World, o: u32, kind: i32, effects: Vec<EffectData>) {
        let mut e = EventData::new(kind);
        e.effects = effects;
        w.script_state_mut(o).unwrap().current_event = Some(e);
    }

    /// The constructors that take OBJECT_SELF as their creator (`script_commands::self_creator`): EffectDamage
    /// (`ScriptCommand::EFFECTDAMAGE` 0x00662870), EffectImpact (`ScriptCommand::EFFECTIMPACT` 0x00662A00) and
    /// EffectModifyProperty with its hostile twin (`ScriptCommand::EffectModifyProperty` 0x00662BB0).
    mod self_created {
        use crate::game::effects::{EffectData, TYPE_DAMAGE, TYPE_IMPACT, TYPE_MODIFY_PROPERTY};
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::{aoe, one_effect};
        use crate::scripting::commands::names::{
            EFFECT_DAMAGE, EFFECT_IMPACT, EFFECT_MODIFY_PROPERTY, EFFECT_MODIFY_PROPERTY_HOSTILE,
        };
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// The four constructors.
        const COMMANDS: [u16; 4] = [
            EFFECT_DAMAGE,
            EFFECT_IMPACT,
            EFFECT_MODIFY_PROPERTY,
            EFFECT_MODIFY_PROPERTY_HOSTILE,
        ];

        /// The cells each constructor is called on: EffectDamage (fAmount, nType, nFlags, nImpact), EffectImpact
        /// (fDamage, oWeapon, nImpactVfx, nAbility, nDamageType), EffectModifyProperty (nProperty, fChange, nProperty2,
        /// fChange2, nProperty3, fChange3).
        fn cells(command: u16) -> Vec<Value> {
            match command {
                EFFECT_DAMAGE => vec![F(12.5), I(3), I(4), I(5)],
                EFFECT_IMPACT => vec![F(7.5), O(OBJECT_INVALID), I(8), I(9), I(2)],
                _ => vec![I(5), F(1.5), I(6), F(2.5), I(7), F(3.5)],
            }
        }

        /// The effect `command` made for `caller`.
        fn made(w: &mut World, caller: u32, command: u16) -> EffectData {
            one_effect(&call(w, caller, command, &cells(command)))
        }

        /// EffectDamage's CGameEffect(0x3F5) at 0x0066292D, EffectImpact's CGameEffect(0x400) at 0x00662AC5,
        /// EffectModifyProperty's CGameEffect(0x3F4) at 0x00662CAD: an effect of the constructor's type, a new id each
        /// call.
        #[test]
        fn each_constructor_pushes_a_new_effect_of_its_type() {
            let (mut w, _) = world();
            let hero = w.hero();
            for (command, kind) in [
                (EFFECT_DAMAGE, TYPE_DAMAGE),
                (EFFECT_IMPACT, TYPE_IMPACT),
                (EFFECT_MODIFY_PROPERTY, TYPE_MODIFY_PROPERTY),
            ] {
                let a = made(&mut w, hero, command);
                let b = made(&mut w, hero, command);
                assert_eq!((a.kind, b.kind), (kind, kind), "{command}");
                assert_ne!(a.id, 0, "{command}");
                assert_ne!(a.id, b.id, "{command}");
            }
        }

        /// A caller GetGameObject finds (EffectDamage 0x0066298E, EffectImpact 0x00662B35, EffectModifyProperty
        /// 0x00662D3A): SetCreatorFromObjectId (0x006629A6, 0x00662B4E, 0x00662D53) stores the caller's id, an area's
        /// and the module's too; an area of effect stands for its own creator (+0x4AC, 0x0079F43E). No object (`JNZ` at
        /// 0x00662999, 0x00662B40, 0x00662D45): the constructor's -1.
        #[test]
        fn each_constructor_takes_its_caller_as_creator() {
            let (mut w, area) = world();
            let hero = w.hero();
            let module = w.module();
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            let owned = aoe(&mut w, area, other);
            let rows = [
                (hero, hero),
                (other, other),
                (area, area),
                (module, module),
                (owned, other),
                (9999, OBJECT_INVALID),
                (OBJECT_INVALID, OBJECT_INVALID),
            ];
            for command in COMMANDS {
                for (caller, creator) in rows {
                    assert_eq!(made(&mut w, caller, command).creator, creator, "{command} by {caller}");
                }
            }
        }

        /// EffectDamage's SetFloat(0) at 0x0066294B and SetInteger(0), (1), (2) at 0x00662958, 0x00662966, 0x00662974:
        /// the amount in float 0 alone, the ints in the order popped.
        #[test]
        fn effectdamage_0x00662870_keeps_the_amount_in_float_0_and_the_ints_in_pop_order() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made(&mut w, hero, EFFECT_DAMAGE);
            assert_eq!(e.script.floats(), [12.5]);
            assert_eq!(e.script.ints(), [3, 4, 5]);
            assert!(e.script.objects().is_empty() && e.script.strings().is_empty());
        }

        /// 0x006628BA: any of the four pops of the wrong type fails the command, no effect pushed.
        #[test]
        fn effectdamage_0x00662870_a_failed_pop_fails_the_command() {
            for args in [
                [I(1), I(3), I(4), I(5)],
                [F(1.0), F(3.0), I(4), I(5)],
                [F(1.0), I(3), O(4), I(5)],
                [F(1.0), I(3), I(4), F(5.0)],
            ] {
                let (mut w, _) = world();
                let hero = w.hero();
                let ran = crate::scripting::contract_tests::call(&mut w, hero, EFFECT_DAMAGE, &args);
                assert!(!ran.ok());
                assert!(!ran.stack.iter().any(|v| matches!(v, Value::Engine(_))));
            }
        }

        /// EffectImpact's SetFloat(0) at 0x00662AE4 and SetInteger(0), (1), (2) at 0x00662B00, 0x00662B0E, 0x00662B1C:
        /// the damage in float 0 alone, the ints in the order popped.
        #[test]
        fn effectimpact_0x00662a00_keeps_the_damage_in_float_0_and_the_ints_in_pop_order() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made(&mut w, hero, EFFECT_IMPACT);
            assert_eq!(e.script.floats(), [7.5]);
            assert_eq!(e.script.ints(), [8, 9, 2]);
            assert!(e.script.strings().is_empty());
        }

        /// SetObject(0) at 0x00662AF2: the weapon in object 0 as given, an object that exists or not.
        #[test]
        fn effectimpact_0x00662a00_keeps_the_weapon_unchecked_in_object_0() {
            let (mut w, area) = world();
            let hero = w.hero();
            let weapon = w.add(ObjectType::Item, "w", "w", area, Vec3::ZERO);
            for weapon in [weapon, 9999, OBJECT_INVALID] {
                let e = one_effect(&call(
                    &mut w,
                    hero,
                    EFFECT_IMPACT,
                    &[F(7.5), O(weapon), I(8), I(9), I(2)],
                ));
                assert_eq!(e.script.objects(), [weapon]);
            }
        }

        /// EffectModifyProperty run with the properties `properties`, the changes 1.5, 2.5 and 3.5.
        fn modify(w: &mut World, command: u16, properties: [i32; 3]) -> EffectData {
            let [a, b, c] = properties;
            let hero = w.hero();
            one_effect(&call(w, hero, command, &[I(a), F(1.5), I(b), F(2.5), I(c), F(3.5)]))
        }

        /// The pairs a modify-property effect keeps: its ints and its floats.
        fn pairs(e: &EffectData) -> (Vec<i32>, Vec<f32>) {
            (e.script.ints().to_vec(), e.script.floats().to_vec())
        }

        /// `CMP [ESP+0x38],0x34F` at 0x00662C72, CGameEffect(0x422) at 0x00662C93: the hostile command's is a
        /// decrease-property effect, with the same pairs.
        #[test]
        fn effectmodifyproperty_0x00662bb0_the_hostile_command_makes_a_decrease_property_effect() {
            let (mut w, _) = world();
            let e = modify(&mut w, EFFECT_MODIFY_PROPERTY_HOSTILE, [5, 6, 7]);
            assert_eq!(e.kind, crate::game::effects::TYPE_DECREASE_PROPERTY);
            assert_eq!(pairs(&e), (vec![5, 6, 7], vec![1.5, 2.5, 3.5]));
        }

        /// Which pairs are kept: SetInteger(0) at 0x00662CC9 and SetFloat(0) at 0x00662CDA take the first pair whatever
        /// its property, 0 or below too; `JLE` at 0x00662CE5 jumps a second property of 0 or below to 0x00662D25, past
        /// the second pair's and the third pair's SetInteger and SetFloat; `JLE` at 0x00662D08, reached only past
        /// 0x00662CE5, takes the third pair when its property is above 0 and the second was taken, so a positive third
        /// after a second of 0 is dropped.
        #[test]
        fn effectmodifyproperty_0x00662bb0_takes_each_later_pair_only_while_its_property_is_above_0() {
            let (mut w, _) = world();
            let rows: [([i32; 3], &[i32], &[f32]); 8] = [
                ([5, 0, 0], &[5], &[1.5]),
                ([0, 0, 0], &[0], &[1.5]),
                ([-3, 0, 0], &[-3], &[1.5]),
                ([5, 6, 0], &[5, 6], &[1.5, 2.5]),
                ([5, -1, 0], &[5], &[1.5]),
                ([5, 6, 7], &[5, 6, 7], &[1.5, 2.5, 3.5]),
                ([5, 6, -7], &[5, 6], &[1.5, 2.5]),
                ([5, 0, 7], &[5], &[1.5]),
            ];
            for (properties, ints, floats) in rows {
                let e = modify(&mut w, EFFECT_MODIFY_PROPERTY, properties);
                assert_eq!(pairs(&e), (ints.to_vec(), floats.to_vec()), "{properties:?}");
            }
        }
    }

    /// `ScriptCommand::APPLYEFFECTONPARTY` (0x00672200): Engine_ApplyEffectOnParty (nDurationType, eEffect, fDuration,
    /// oCreator, nAbilityId, bExcludeCreator).
    mod apply_effect_on_party {
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::game::effects::{DURATION_TEMPORARY, EffectData};
        use crate::game::party::membership::ACTIVE;
        use crate::game::party::membership::AVAILABLE;
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::{KIND, aoe, of_kind};
        use crate::scripting::commands::names::{ENGINE_APPLY_EFFECT_ON_PARTY, SET_FOLLOWER_STATE};
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::call;
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        fn handle() -> Value {
            effect_value(EffectData {
                id: 77,
                ..of_kind(KIND)
            })
        }

        /// A world with the hero, one more active member and one in the pool alone.
        fn party() -> (World, u32, u32, u32) {
            let mut w = World::default();
            let hero = w.hero();
            let a = w.add(ObjectType::Creature, "a", "a", w.module(), Vec3::ZERO);
            let pooled = w.add(ObjectType::Creature, "p", "p", w.module(), Vec3::ZERO);
            call(&mut w, hero, SET_FOLLOWER_STATE, &[O(a), I(ACTIVE)]);
            call(&mut w, hero, SET_FOLLOWER_STATE, &[O(pooled), I(AVAILABLE)]);
            (w, hero, a, pooled)
        }

        fn held(w: &World, o: u32) -> Vec<EffectData> {
            w.effects(o)
                .unwrap()
                .iter()
                .filter(|e| e.kind == KIND)
                .cloned()
                .collect()
        }

        fn apply(w: &mut World, caller: u32, effect: Value, creator: u32, exclude: i32) {
            call(
                w,
                caller,
                ENGINE_APPLY_EFFECT_ON_PARTY,
                &[I(DURATION_TEMPORARY), effect, F(9.0), O(creator), I(7), I(exclude)],
            );
        }

        /// Prepare (0x00672312) then AddEffect (0x006723C5): each active member holds a copy of the duration type,
        /// duration, creator and ability given.
        #[test]
        fn applyeffectonparty_0x00672200_each_member_gets_a_prepared_copy() {
            let (mut w, hero, a, _) = party();
            let other = w.add(ObjectType::Creature, "o", "o", w.module(), Vec3::ZERO);
            apply(&mut w, hero, handle(), other, 0);
            for m in [hero, a] {
                let on = held(&w, m);
                assert_eq!(on.len(), 1);
                assert_eq!(
                    (on[0].duration_type, on[0].duration_ms, on[0].creator, on[0].ability),
                    (DURATION_TEMPORARY, 9000, other, 7)
                );
            }
        }

        /// CGameEffect_copy (0x00A65130): one effect prepared and copied, so every member's copy keeps its id.
        #[test]
        fn applyeffectonparty_0x00672200_every_copy_has_the_same_id() {
            let (mut w, hero, a, _) = party();
            apply(&mut w, hero, handle(), hero, 0);
            assert_eq!((held(&w, hero)[0].id, held(&w, a)[0].id), (77, 77));
        }

        /// 0x0067238C..0x00672394: with the exclude flag the member that is the creator gets nothing; without it, a
        /// copy.
        #[test]
        fn applyeffectonparty_0x00672200_the_creator_is_left_out_only_when_asked() {
            let (mut w, hero, a, _) = party();
            apply(&mut w, hero, handle(), hero, 1);
            assert_eq!((held(&w, hero).len(), held(&w, a).len()), (0, 1));
            apply(&mut w, hero, handle(), hero, 0);
            assert_eq!((held(&w, hero).len(), held(&w, a).len()), (1, 2));
        }

        /// 0x0067238C compares the creator as popped: an area of effect given as creator, whose own creator is the
        /// hero, does not leave the hero out, though the hero's copy names the hero as its creator (Prepare).
        #[test]
        fn applyeffectonparty_0x00672200_the_left_out_creator_is_compared_as_given() {
            let (mut w, hero, a, _) = party();
            let module = w.module();
            let owned = aoe(&mut w, module, hero);
            apply(&mut w, hero, handle(), owned, 1);
            let on = held(&w, hero);
            assert_eq!((on.len(), on[0].creator, held(&w, a).len()), (1, hero, 1));
        }

        /// The active list (+0x234) alone: a pool member outside the active party and a creature in no party get
        /// nothing.
        #[test]
        fn applyeffectonparty_0x00672200_only_the_active_party_is_walked() {
            let (mut w, hero, _, pooled) = party();
            let stranger = w.add(ObjectType::Creature, "s", "s", w.module(), Vec3::ZERO);
            apply(&mut w, stranger, handle(), stranger, 0);
            assert!(held(&w, pooled).is_empty() && held(&w, stranger).is_empty());
            assert_eq!(held(&w, hero).len(), 1);
        }

        /// `JZ` at 0x006722D4: a null effect is neither prepared nor applied; no member holds anything new.
        #[test]
        fn applyeffectonparty_0x00672200_a_null_effect_applies_nothing() {
            let (mut w, hero, a, _) = party();
            let before = (w.effects(hero).unwrap().len(), w.effects(a).unwrap().len());
            apply(&mut w, hero, null_effect(), hero, 0);
            assert_eq!((w.effects(hero).unwrap().len(), w.effects(a).unwrap().len()), before);
        }

        /// GetObjectById (0x0067236E) is the only test on a member: one in another area than the caller's and the
        /// creator's gets its copy.
        #[test]
        fn applyeffectonparty_0x00672200_a_member_elsewhere_still_gets_it() {
            let (mut w, hero, a, _) = party();
            let here = w.add(ObjectType::Area, "h", "h", w.module(), Vec3::ZERO);
            let elsewhere = w.add(ObjectType::Area, "x", "x", w.module(), Vec3::ZERO);
            w.put_in_area(hero, here);
            w.put_in_area(a, elsewhere);
            apply(&mut w, hero, handle(), hero, 1);
            assert_eq!((held(&w, hero).len(), held(&w, a).len()), (0, 1));
        }
    }

    /// `ScriptCommand::EFFECTAREAOFEFFECT` (0x00662610): EffectAreaOfEffect (nId, rScript, nVfx).
    mod effect_area_of_effect {
        use crate::game::effects::{EffectData, TYPE_AOE};
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::{aoe, effect_of, one_effect};
        use crate::scripting::commands::names::EFFECT_AREA_OF_EFFECT;
        use crate::scripting::contract_tests::res;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, call_counted, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// The effect made by `caller` with the three arguments.
        fn made(w: &mut World, caller: u32, script: &str, vfx: i32) -> EffectData {
            one_effect(&call(w, caller, EFFECT_AREA_OF_EFFECT, &[I(7), res(script), I(vfx)]))
        }

        /// CGameEffect(5) at 0x00662700: an area-of-effect effect, with a new id of its own each time.
        #[test]
        fn effectareaofeffect_0x00662610_pushes_a_new_type_5_effect() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = made(&mut w, hero, "s", 0);
            let b = made(&mut w, hero, "s", 0);
            assert_eq!((a.kind, b.kind), (TYPE_AOE, TYPE_AOE));
            assert_ne!(a.id, 0);
            assert_ne!(a.id, b.id);
        }

        /// SetInteger(0) at 0x00662795: the id in int 0, alone.
        #[test]
        fn effectareaofeffect_0x00662610_keeps_the_id_in_int_0() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(made(&mut w, hero, "s", 0).script.ints(), [7]);
        }

        /// ToLowerAscii (0x0066271C) before ReplaceFirst (0x00662765): string 0 the lower-cased name, its ".ncs" cut;
        /// ReplaceFirst replaces one occurrence only, and a name without one is kept, lower-cased.
        #[test]
        fn effectareaofeffect_0x00662610_lowercases_then_cuts_the_first_ncs() {
            let (mut w, _) = world();
            let hero = w.hero();
            for (given, kept) in [
                ("My_Script.NCS", "my_script"),
                ("a.ncs.ncs", "a.ncs"),
                ("Fire_AoE", "fire_aoe"),
            ] {
                assert_eq!(made(&mut w, hero, given, 0).script.strings(), [kept], "{given}");
            }
        }

        /// 0x006627CA `JLE`: a visual effect above 0 goes to engine int 2 (SetInteger(2) on +0x54 at 0x006627D4); 0 or
        /// below writes nothing, and the script's ints are not touched.
        #[test]
        fn effectareaofeffect_0x00662610_sets_engine_int_2_for_a_positive_vfx() {
            let (mut w, _) = world();
            let hero = w.hero();
            let e = made(&mut w, hero, "s", 9);
            assert_eq!(e.engine.ints().get(2), Some(&9));
            assert_eq!(e.script.ints(), [7]);
            for vfx in [0, -3] {
                assert!(made(&mut w, hero, "s", vfx).engine.ints().is_empty());
            }
        }

        /// 0x006626C4 `CMP argc,2 / JLE`: with two arguments the third is not popped, what lies below stays, and the
        /// visual effect is the 0 of 0x0066264C: no engine int.
        #[test]
        fn effectareaofeffect_0x00662610_with_two_arguments_pops_no_vfx() {
            let (mut w, _) = world();
            let hero = w.hero();
            let stack = call_counted(&mut w, hero, EFFECT_AREA_OF_EFFECT, &[I(7), res("s"), I(77)], 2);
            assert_eq!(stack.len(), 2);
            assert_eq!(stack[0], I(77));
            let e = effect_of(&stack[1]);
            assert_eq!(e.script.ints(), [7]);
            assert!(e.engine.ints().is_empty());
        }

        /// GetGameObjectById (0x005D5840 at 0x006627B2) then SetCreator (0x00A65250): the caller's own id, an area, the
        /// module and an area of effect too (not the area of effect's creator).
        #[test]
        fn effectareaofeffect_0x00662610_the_creator_is_the_caller_as_it_is() {
            let (mut w, area) = world();
            let hero = w.hero();
            let module = w.module();
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            let owned = aoe(&mut w, area, other);
            for caller in [hero, area, module, owned] {
                assert_eq!(made(&mut w, caller, "s", 0).creator, caller);
            }
        }

        /// No object found (`JZ` at 0x006627B9): the constructor's -1; the party is not in the object array.
        #[test]
        fn effectareaofeffect_0x00662610_no_object_leaves_the_creator_invalid() {
            let (mut w, _) = world();
            let party = w.party();
            for caller in [9999, OBJECT_INVALID, party] {
                assert_eq!(made(&mut w, caller, "s", 0).creator, OBJECT_INVALID);
            }
        }

        /// A pop of the wrong type (0x0066268C, 0x006626BA): the command fails and pushes nothing.
        #[test]
        fn effectareaofeffect_0x00662610_a_failed_pop_fails_the_command() {
            for args in [[F(1.0), res("s"), I(0)], [I(1), O(3), I(0)], [I(1), res("s"), F(2.0)]] {
                let (mut w, _) = world();
                let hero = w.hero();
                let ran = crate::scripting::contract_tests::call(&mut w, hero, EFFECT_AREA_OF_EFFECT, &args);
                assert!(!ran.ok());
                assert!(!ran.stack.iter().any(|v| matches!(v, Value::Engine(_))));
            }
        }
    }

    /// `ScriptCommand::SetEffectEngineValue` (0x00660650): SetEffectEngineInteger, Vector, Float and Object.
    mod set_effect_engine_value {
        use crate::game::data_arrays::{DataArrays, Lists};
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::{effect_of, one_effect, with_lists};
        use crate::scripting::commands::names::{
            SET_EFFECT_ENGINE_FLOAT, SET_EFFECT_ENGINE_INTEGER, SET_EFFECT_ENGINE_OBJECT, SET_EFFECT_ENGINE_VECTOR,
        };
        use crate::scripting::contract_tests;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, call_counted};
        use crate::world::World;

        /// Whether the command run on `cells` (top first) with a count of 3 ran through.
        fn runs(w: &mut World, command: u16, cells: &[Value]) -> bool {
            let me = w.module();
            contract_tests::call_counted(w, me, command, 3, cells).ok()
        }

        /// 0x0066066F, 0x00660683, 0x006606C7: the effect, then the index, then the value of the command's type; the
        /// effect pushed back, alone.
        #[test]
        fn seteffectenginevalue_0x00660650_pops_effect_index_then_value() {
            let mut w = World::default();
            let me = w.module();
            let e = effect_value(EffectData::default());
            let out = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(1), I(42)]);
            assert_eq!(one_effect(&out).engine.ints(), [0, 42]);
            let e = effect_value(EffectData::default());
            let cells = [e, I(0), F(3.0), F(2.0), F(1.0)];
            let out = call_counted(&mut w, me, SET_EFFECT_ENGINE_VECTOR, &cells, 3);
            assert_eq!(one_effect(&out).engine.vectors(), [Vec3::new(1.0, 2.0, 3.0)]);
        }

        /// SetInteger at 0x00660776, SetFloat at 0x0066078A, SetObject at 0x0066079B and SetVector at 0x006607AC, each
        /// on effect+0x54: the engine's list of the command's type, the script's left as it was.
        #[test]
        fn seteffectenginevalue_0x00660650_sets_the_engine_list_of_its_type() {
            let mut w = World::default();
            let me = w.module();
            let rows: [(u16, Lists, Vec<Value>, Lists); 4] = [
                (
                    SET_EFFECT_ENGINE_INTEGER,
                    Lists {
                        ints: vec![5],
                        ..Lists::default()
                    },
                    vec![I(9)],
                    Lists {
                        ints: vec![9],
                        ..Lists::default()
                    },
                ),
                (
                    SET_EFFECT_ENGINE_FLOAT,
                    Lists {
                        floats: vec![5.0],
                        ..Lists::default()
                    },
                    vec![F(2.5)],
                    Lists {
                        floats: vec![2.5],
                        ..Lists::default()
                    },
                ),
                (
                    SET_EFFECT_ENGINE_OBJECT,
                    Lists {
                        objects: vec![7],
                        ..Lists::default()
                    },
                    vec![O(33)],
                    Lists {
                        objects: vec![33],
                        ..Lists::default()
                    },
                ),
                (
                    SET_EFFECT_ENGINE_VECTOR,
                    Lists {
                        vectors: vec![Vec3::new(9.0, 9.0, 9.0)],
                        ..Lists::default()
                    },
                    vec![F(6.0), F(5.0), F(4.0)],
                    Lists {
                        vectors: vec![Vec3::new(4.0, 5.0, 6.0)],
                        ..Lists::default()
                    },
                ),
            ];
            for (command, script, value, engine) in rows {
                let mut cells = vec![effect_value(with_lists(script.clone())), I(0)];
                cells.extend(value);
                let d = one_effect(&call_counted(&mut w, me, command, &cells, 3));
                assert_eq!(d.engine, DataArrays::from(engine), "{command}");
                assert_eq!(d.script, DataArrays::from(script), "{command}");
            }
        }

        /// SetSize(index + 1) (0x00A5AA28): past the end the list grows, the slots between the zero, earlier entries
        /// kept; an object's too (`CDataArrays::SetObject` 0x00A5B950 resizes a `vector<unsigned int>`, 0x00A5B9CF).
        #[test]
        fn seteffectenginevalue_0x00660650_grows_the_list_to_the_index() {
            let mut w = World::default();
            let me = w.module();
            let e = effect_value(EffectData::default());
            let e = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(0), I(4)]).remove(0);
            let e = call(&mut w, me, SET_EFFECT_ENGINE_INTEGER, &[e, I(3), I(8)]).remove(0);
            assert_eq!(effect_of(&e).engine.ints(), [4, 0, 0, 8]);
            let e = call(&mut w, me, SET_EFFECT_ENGINE_OBJECT, &[e, I(2), O(5)]).remove(0);
            assert_eq!(effect_of(&e).engine.objects(), [0, 0, 5]);
            let e = call(&mut w, me, SET_EFFECT_ENGINE_FLOAT, &[e, I(1), F(1.5)]).remove(0);
            assert_eq!(effect_of(&e).engine.floats(), [0.0, 1.5]);
        }

        /// `JZ` at 0x00660754: a null effect has its index and value popped, nothing written, and the null pushed back
        /// (0x006607BE).
        #[test]
        fn seteffectenginevalue_0x00660650_pushes_a_null_effect_back_unchanged() {
            let mut w = World::default();
            let me = w.module();
            for (command, value) in [
                (SET_EFFECT_ENGINE_INTEGER, I(1)),
                (SET_EFFECT_ENGINE_FLOAT, F(1.0)),
                (SET_EFFECT_ENGINE_OBJECT, O(1)),
            ] {
                assert_eq!(
                    call(&mut w, me, command, &[null_effect(), I(0), value]),
                    [null_effect()]
                );
            }
            let out = call_counted(
                &mut w,
                me,
                SET_EFFECT_ENGINE_VECTOR,
                &[null_effect(), I(0), F(1.0), F(2.0), F(3.0)],
                3,
            );
            assert_eq!(out, [null_effect()]);
        }

        /// 0x006606E2 and the like: a value not of the command's type fails its pop and the command, a null effect's
        /// too, for the pops come before the effect is tested (0x00660752).
        #[test]
        fn seteffectenginevalue_0x00660650_fails_on_a_value_of_another_type() {
            let mut w = World::default();
            for (command, wrong) in [
                (SET_EFFECT_ENGINE_INTEGER, F(1.0)),
                (SET_EFFECT_ENGINE_FLOAT, I(1)),
                (SET_EFFECT_ENGINE_OBJECT, I(1)),
            ] {
                let e = effect_value(EffectData::default());
                assert!(!runs(&mut w, command, &[e, I(0), wrong.clone()]), "{command}");
                assert!(!runs(&mut w, command, &[null_effect(), I(0), wrong]), "{command} null");
            }
            let e = effect_value(EffectData::default());
            assert!(!runs(&mut w, SET_EFFECT_ENGINE_VECTOR, &[e, I(0), I(1), I(2), I(3)]));
        }

        /// `ScriptCommand::SetEffectValue` (0x00651430) pops its value by the command's own typed pop (0x00651478,
        /// 0x006514A6, 0x006514D4, 0x00651520) before it looks at the effect: a value of another type fails the
        /// command, a null effect's too.
        #[test]
        fn seteffectvalue_0x00651430_fails_on_a_value_of_another_type() {
            use crate::scripting::commands::names::{
                SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING,
            };
            let mut w = World::default();
            for (command, wrong) in [
                (SET_EFFECT_INTEGER, F(1.0)),
                (SET_EFFECT_FLOAT, I(1)),
                (SET_EFFECT_OBJECT, I(1)),
                (SET_EFFECT_STRING, I(1)),
            ] {
                let e = effect_value(EffectData::default());
                assert!(!runs(&mut w, command, &[e, I(0), wrong.clone()]), "{command}");
                assert!(!runs(&mut w, command, &[null_effect(), I(0), wrong]), "{command} null");
            }
        }
    }

    /// `ScriptCommand::EFFECTVISUALEFFECT` (0x0065D300): ApplyEffectVisualEffect.
    mod effect_visual_effect {
        use crate::game::effects::EffectData;
        use crate::game::effects::{DURATION_DEATH, DURATION_INNATE, DURATION_PERMANENT, TYPE_VISUAL_EFFECT};
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::{KIND, aoe, of_kind};
        use crate::scripting::commands::names::APPLY_EFFECT_VISUAL_EFFECT;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, set_health, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// ApplyEffectVisualEffect(creator, target, vfx, duration type, duration, ability) from the hero; the stack
        /// after.
        fn visual(
            w: &mut World,
            creator: u32,
            target: u32,
            vfx: i32,
            duration_type: i32,
            duration: f32,
            ability: i32,
        ) -> Vec<Value> {
            let hero = w.hero();
            call(
                w,
                hero,
                APPLY_EFFECT_VISUAL_EFFECT,
                &[O(creator), O(target), I(vfx), I(duration_type), F(duration), I(ability)],
            )
        }

        /// The type-4 effects listed on `o`.
        fn visuals(w: &World, o: u32) -> Vec<EffectData> {
            w.effects(o)
                .map(|o| o.iter().filter(|e| e.kind == TYPE_VISUAL_EFFECT).cloned().collect())
                .unwrap_or_default()
        }

        /// 0x0065D32F-0x0065D3AB: creator, target, row, duration type, duration, ability popped in that order; nothing
        /// pushed.
        #[test]
        fn effectvisualeffect_0x0065d300_pops_its_six_arguments_in_order_and_pushes_nothing() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            assert!(visual(&mut w, caster, target, 77, DURATION_PERMANENT, 2.5, 9).is_empty());
            let on = visuals(&w, target);
            assert_eq!(on.len(), 1);
            let e = &on[0];
            assert_eq!(
                (
                    e.creator,
                    e.script.ints().to_vec(),
                    e.duration_type,
                    e.duration_ms,
                    e.ability
                ),
                (caster, vec![77], DURATION_PERMANENT, 2500, 9)
            );
            assert!(visuals(&w, caster).is_empty());
        }

        /// CGameEffect(4) at 0x0065D3D2, SetInteger(0) at 0x0065D3FE: a type-4 effect with the row in int 0.
        #[test]
        fn effectvisualeffect_0x0065d300_makes_a_visual_effect_with_the_row_in_int_0() {
            let (mut w, area) = world();
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            visual(&mut w, target, target, 1514, DURATION_PERMANENT, 0.0, 0);
            let on = visuals(&w, target);
            assert_eq!(on.len(), 1);
            assert_eq!(
                (on[0].kind, on[0].script.ints().first().copied()),
                (TYPE_VISUAL_EFFECT, Some(1514))
            );
        }

        /// `MOVZX` at 0x0065D3ED, no Prepare: the duration type's low byte as it is, 7 kept and 0x105 stored as 5.
        #[test]
        fn effectvisualeffect_0x0065d300_stores_the_duration_types_low_byte_without_prepare() {
            for (given, stored) in [(7, 7), (0x105, DURATION_INNATE), (0x103, DURATION_PERMANENT)] {
                let (mut w, area) = world();
                let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
                visual(&mut w, target, target, 1, given, 0.0, 0);
                let on = visuals(&w, target);
                assert_eq!(on.len(), 1, "type {given}");
                assert_eq!(on[0].duration_type, stored, "type {given}");
            }
        }

        /// 0x0065D403-0x0065D42B: seconds times 1000.0 (0x00AEBC00), truncated toward zero (`FISTP` under control word
        /// 0xC00), for any duration type.
        #[test]
        fn effectvisualeffect_0x0065d300_stores_the_duration_in_whole_milliseconds_for_any_type() {
            for (given, stored) in [(1.5, 1500), (1.0009, 1000), (0.0004, 0), (-0.0025, -2)] {
                let (mut w, area) = world();
                let target = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
                visual(&mut w, target, target, 1, DURATION_PERMANENT, given, 0);
                assert_eq!(visuals(&w, target)[0].duration_ms, stored, "{given} seconds");
            }
        }

        /// SetCreatorFromObjectId (0x0079F410 at 0x0065D438): an area of effect stands for its own creator; any other
        /// id, one of no object too, is stored as given.
        #[test]
        fn effectvisualeffect_0x0065d300_puts_an_area_of_effects_creator_in_its_place() {
            let (mut w, area) = world();
            let caster = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            let owned = aoe(&mut w, area, caster);
            for (given, stored) in [(owned, caster), (caster, caster), (9999, 9999)] {
                visual(&mut w, given, target, 1, DURATION_PERMANENT, 0.0, 0);
                assert_eq!(visuals(&w, target).last().unwrap().creator, stored);
            }
        }

        /// 0x0065D441: the ability as given.
        #[test]
        fn effectvisualeffect_0x0065d300_stores_the_ability_as_given() {
            let (mut w, area) = world();
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 200_254);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, -5);
            let abilities: Vec<i32> = visuals(&w, target).iter().map(|e| e.ability).collect();
            assert_eq!(abilities, [200_254, -5]);
        }

        /// GetObjectById (0x005D5BE0) then AddEffect (0x007A1A20 at 0x0065D45F), no type test: a placeable and an item
        /// take it as a creature does.
        #[test]
        fn effectvisualeffect_0x0065d300_lists_it_on_any_object_whatever_its_kind() {
            let (mut w, area) = world();
            for kind in [ObjectType::Creature, ObjectType::Placeable, ObjectType::Item] {
                let target = w.add(kind, "o", "o", area, Vec3::ZERO);
                visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
                assert_eq!(visuals(&w, target).len(), 1, "{kind:?}");
            }
        }

        /// `JZ` at 0x0065D459, the free at 0x0065D481: an area, the module, the party or no object takes nothing.
        #[test]
        fn effectvisualeffect_0x0065d300_drops_it_for_an_area_the_module_the_party_or_no_object() {
            let (mut w, area) = world();
            let (module, party) = (w.module(), w.party());
            for target in [area, module, party, 9999] {
                visual(&mut w, area, target, 1, DURATION_PERMANENT, 0.0, 0);
            }
            for o in w.ids() {
                assert!(visuals(&w, o).is_empty(), "{o} holds one");
            }
        }

        /// CGameEffect(4) at 0x0065D3D2 comes before GetObjectById at 0x0065D452, and the constructor takes the game's
        /// next effect id (0x00A65321-0x00A65334): a call dropped for its target still uses one up.
        #[test]
        fn effectvisualeffect_0x0065d300_takes_an_effect_id_for_a_target_that_is_no_object() {
            let (mut w, area) = world();
            let target = w.add(ObjectType::Creature, "t", "t", area, Vec3::ZERO);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
            let first = visuals(&w, target)[0].id;
            visual(&mut w, target, area, 1, DURATION_PERMANENT, 0.0, 0);
            visual(&mut w, target, 9999, 1, DURATION_PERMANENT, 0.0, 0);
            visual(&mut w, target, target, 1, DURATION_PERMANENT, 0.0, 0);
            let ids: Vec<i32> = visuals(&w, target).iter().map(|e| e.id).collect();
            assert_eq!(ids, [first, first + 3]);
        }

        /// No death test in the command: an innate visual on a dead creature, or one holding a death effect, is listed
        /// on it all the same (AddEffect lists whatever the type-4 handler 0x007A00A0 answers).
        #[test]
        fn effectvisualeffect_0x0065d300_lists_an_innate_visual_on_a_dying_creature() {
            let (mut w, area) = world();
            let dead = w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
            set_health(&mut w, dead, 0.0);
            let dying = w.add(ObjectType::Creature, "y", "y", area, Vec3::ZERO);
            w.effects_mut(dying).unwrap().push(EffectData {
                duration_type: DURATION_DEATH,
                ..of_kind(KIND)
            });
            for target in [dead, dying] {
                visual(&mut w, target, target, 3006, DURATION_INNATE, 0.0, 0);
                let on = visuals(&w, target);
                assert_eq!(on.len(), 1);
                assert_eq!(
                    (on[0].duration_type, on[0].script.ints().to_vec()),
                    (DURATION_INNATE, vec![3006])
                );
            }
        }
    }

    /// `ScriptCommand::GETCURRENTEFFECT` (0x006604D0): GetCurrentEffect.
    mod get_current_effect {
        use super::{applied, with_event};
        use crate::game::effects::EffectData;
        use crate::game::effects::life::{EVENT_APPLY, EVENT_REMOVE};
        use crate::game::effects::script_commands::null_effect;
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::{effect_or_null, one_effect};
        use crate::scripting::commands::names::{
            GET_CURRENT_EFFECT, GET_EFFECT_TYPE, IS_EFFECT_VALID, SET_IS_CURRENT_EFFECT_VALID,
        };
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::Int as I;
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// GetCurrentEffect run by `caller`; the stack after.
        fn current(w: &mut World, caller: u32) -> Vec<Value> {
            call(w, caller, GET_CURRENT_EFFECT, &[])
        }

        fn is_null(w: &mut World, caller: u32, v: Value) -> bool {
            let ty = call(w, caller, GET_EFFECT_TYPE, std::slice::from_ref(&v));
            let valid = call(w, caller, IS_EFFECT_VALID, std::slice::from_ref(&v));
            v == null_effect() && ty == [I(-1)] && valid == [I(0)]
        }

        /// StackPushEngineStructure(3) at 0x00660561, nothing popped: in an APPLY_EFFECT event (0x00660545) or a
        /// REMOVE_EFFECT one (`CMP EAX,0x22` at 0x0066054A), one effect pushed, a copy of the event's effect 0
        /// (GetIntegerAt(0) at 0x00660551).
        #[test]
        fn getcurrenteffect_0x006604d0_gives_the_apply_or_remove_events_effect_0() {
            for kind in [EVENT_APPLY, EVENT_REMOVE] {
                let (mut w, area) = world();
                let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
                with_event(
                    &mut w,
                    me,
                    kind,
                    vec![
                        applied(),
                        EffectData {
                            kind: 7,
                            ..EffectData::default()
                        },
                    ],
                );
                let e = one_effect(&current(&mut w, me));
                assert_eq!(
                    (e.kind, e.id, e.script.ints().to_vec()),
                    (1013, 42, vec![3, 4]),
                    "event {kind}"
                );
            }
        }

        /// `JNZ` at 0x0066054D, `TEST ECX,ECX` at 0x0066053E: another event's type, or no event, the null effect.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_null_in_another_event_or_none() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let out = current(&mut w, me).remove(0);
            assert!(is_null(&mut w, me, out));
            for kind in [EVENT_APPLY - 1, EVENT_REMOVE + 1, 10] {
                with_event(&mut w, me, kind, vec![applied()]);
                let out = current(&mut w, me).remove(0);
                assert!(is_null(&mut w, me, out), "event {kind}");
            }
        }

        /// `GetGameObjectById` on the command's +8 (0x006604DE), then that object's own event (+0x2A8 at 0x00660503): a
        /// run with no event of its own (as Deprecated_ExecuteScript's) on an object inside an APPLY_EFFECT event gets
        /// that event's effect, and a caller with no event of its own gets the null effect while another object is in
        /// one.
        #[test]
        fn getcurrenteffect_0x006604d0_reads_the_callers_own_event() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            let other = w.add(ObjectType::Creature, "o", "o", area, Vec3::ZERO);
            with_event(&mut w, other, EVENT_APPLY, vec![applied()]);
            let out = current(&mut w, me).remove(0);
            assert!(is_null(&mut w, me, out));
            assert_eq!(one_effect(&current(&mut w, other)).id, 42);
        }

        /// An area's event (+0x3C4) and the module's (+0x390) are read as an object's.
        #[test]
        fn getcurrenteffect_0x006604d0_reads_an_areas_and_the_modules_event() {
            let (mut w, area) = world();
            let module = w.module();
            for o in [area, module] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                assert_eq!(one_effect(&current(&mut w, o)).id, 42, "{o}");
            }
        }

        /// `JZ` at 0x006604E7, and the party, a map or a pin (no slot 0x18 cast, type byte neither 4 nor 3): the null
        /// effect, whatever event they are given.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_null_for_no_object_or_one_with_no_event_slot() {
            let (mut w, _) = world();
            if w.get(w.party()).is_none() {
                w.create_party();
            }
            let party = w.party();
            let module = w.module();
            let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
            let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
            for o in [party, map, pin] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                let out = current(&mut w, o).remove(0);
                assert!(is_null(&mut w, o, out), "{o}");
            }
            let out = current(&mut w, 9999).remove(0);
            assert!(is_null(&mut w, 9999, out));
        }

        /// GetIntegerAt (0x0069BDB0) answers 0 for an empty list: an effect event with no effect gives the null effect.
        #[test]
        fn getcurrenteffect_0x006604d0_gives_null_for_an_effect_event_with_no_effect() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_APPLY, Vec::new());
            let out = current(&mut w, me).remove(0);
            assert!(is_null(&mut w, me, out));
        }

        /// SetIsCurrentEffectValid (0x00660580) writes the effect GetCurrentEffect reads: after FALSE, its copy is
        /// invalid.
        #[test]
        fn getcurrenteffect_0x006604d0_reads_what_setiscurrenteffectvalid_wrote() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "me", "me", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            w.effect_events.valid = Some(true);
            let before = current(&mut w, me).remove(0);
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[before]), [I(1)]);
            call(&mut w, me, SET_IS_CURRENT_EFFECT_VALID, &[I(0)]);
            let after = current(&mut w, me).remove(0);
            assert!(effect_or_null(&after).is_some_and(|e| e.invalid));
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &[after]), [I(0)]);
            assert_eq!(w.effect_events.valid, Some(false));
        }
    }

    /// `ScriptCommand::SETISCURRENTEFFECTVALID` (0x00660580): SetIsCurrentEffectValid.
    mod set_is_current_effect_valid {
        use super::{applied, with_event};
        use crate::game::effects::life::{EVENT_APPLY, EVENT_REMOVE};
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::one_effect;
        use crate::scripting::commands::names::{GET_CURRENT_EFFECT, IS_EFFECT_VALID, SET_IS_CURRENT_EFFECT_VALID};
        use crate::scripting::value::Value::Int as I;
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// The invalid flag of effect 0 of `o`'s own current event.
        fn invalid(w: &World, o: u32) -> Option<bool> {
            w.script_state(o)?
                .current_event
                .as_ref()?
                .effects
                .first()
                .map(|e| e.invalid)
        }

        /// SetIsCurrentEffectValid(`value`) run by `caller`: one int popped (StackPopInteger at 0x00660597), nothing
        /// pushed.
        fn set(w: &mut World, caller: u32, value: i32) {
            assert!(call(w, caller, SET_IS_CURRENT_EFFECT_VALID, &[I(value)]).is_empty());
        }

        /// A creature in `area` whose own current event is an APPLY_EFFECT one holding [`applied`].
        fn applying(w: &mut World, area: u32) -> u32 {
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            with_event(w, me, EVENT_APPLY, vec![applied()]);
            me
        }

        /// `SETZ` at 0x0066063A, SetInvalidWord at 0x00660640: FALSE marks the APPLY_EFFECT event's effect 0 invalid,
        /// which GetCurrentEffect's copy reads and the running raise's flag carries back.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_false_marks_the_apply_events_effect_invalid() {
            let (mut w, area) = world();
            let me = applying(&mut w, area);
            w.effect_events.valid = Some(true);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, me), Some(true));
            assert_eq!(w.effect_events.valid, Some(false));
            let copy = call(&mut w, me, GET_CURRENT_EFFECT, &[]);
            let e = one_effect(&copy);
            assert!(e.invalid && e.id == 42);
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &copy), [I(0)]);
        }

        /// `SETZ`: any non-zero value writes 0, valid; FALSE then TRUE leaves it valid.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_any_non_zero_value_makes_it_valid_again() {
            for value in [1, 2, -1] {
                let (mut w, area) = world();
                let me = applying(&mut w, area);
                w.effect_events.valid = Some(true);
                set(&mut w, me, 0);
                set(&mut w, me, value);
                assert_eq!(invalid(&w, me), Some(false), "{value}");
                assert_eq!(w.effect_events.valid, Some(true), "{value}");
            }
        }

        /// `CMP EAX,0x22` at 0x00660624: a REMOVE_EFFECT event's effect 0 is marked too.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_marks_the_remove_events_effect_too() {
            let (mut w, area) = world();
            let me = applying(&mut w, area);
            with_event(&mut w, me, EVENT_REMOVE, vec![applied()]);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, me), Some(true));
        }

        /// `JNZ` at 0x00660627, `TEST ECX,ECX` at 0x00660618: another event's type, or none, writes nothing.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_nothing_in_another_event_or_none() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.effect_events.valid = Some(true);
            set(&mut w, me, 0);
            assert_eq!(w.effect_events.valid, Some(true));
            for kind in [EVENT_APPLY - 1, EVENT_REMOVE + 1, 10] {
                with_event(&mut w, me, kind, vec![applied()]);
                set(&mut w, me, 0);
                assert_eq!(invalid(&w, me), Some(false), "event {kind}");
                assert_eq!(w.effect_events.valid, Some(true), "event {kind}");
            }
        }

        /// `JZ` at 0x006605BD, `JNZ` at 0x00660603: no object, the party, a map or a pin writes nothing.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_nothing_for_no_object_or_one_with_no_event_slot() {
            let (mut w, _) = world();
            if w.get(w.party()).is_none() {
                w.create_party();
            }
            let party = w.party();
            let module = w.module();
            let map = w.add(ObjectType::Map, "m", "m", module, Vec3::ZERO);
            let pin = w.add(ObjectType::MapPatch, "p", "p", module, Vec3::ZERO);
            w.effect_events.valid = Some(true);
            for o in [party, map, pin] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                set(&mut w, o, 0);
                assert_eq!(invalid(&w, o), Some(false), "{o}");
            }
            set(&mut w, 9999, 0);
            assert_eq!(w.effect_events.valid, Some(true));
        }

        /// `CMP AL,0x4` at 0x006605E8 (the area's event, +0x3C4), `CMP AL,0x3` at 0x00660601 (the module's, +0x390): an
        /// area's or the module's own effect event has its effect 0 marked as any object's.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_marks_an_areas_and_the_modules_effect() {
            let (mut w, area) = world();
            let module = w.module();
            for o in [area, module] {
                with_event(&mut w, o, EVENT_APPLY, vec![applied()]);
                set(&mut w, o, 0);
                assert_eq!(invalid(&w, o), Some(true), "{o}");
            }
        }

        /// GetIntegerAt (0x0069BDB0) 0, `JZ` at 0x00660632: an effect event with no effect writes nothing.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_nothing_for_an_effect_event_with_no_effect() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            with_event(&mut w, me, EVENT_APPLY, Vec::new());
            w.effect_events.valid = Some(true);
            set(&mut w, me, 0);
            assert_eq!(w.effect_events.valid, Some(true));
        }

        /// No raise running (the event handed on later): the effect is marked all the same, and the script's
        /// GetCurrentEffect reads it invalid.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_marks_the_effect_outside_a_raise() {
            let (mut w, area) = world();
            let me = applying(&mut w, area);
            assert_eq!(w.effect_events.valid, None);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, me), Some(true));
            let copy = call(&mut w, me, GET_CURRENT_EFFECT, &[]);
            assert_eq!(call(&mut w, me, IS_EFFECT_VALID, &copy), [I(0)]);
        }

        /// The caller's own event alone: another object's current effect event is left as it was.
        #[test]
        fn setiscurrenteffectvalid_0x00660580_writes_only_the_callers_own_event() {
            let (mut w, area) = world();
            let me = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let other = applying(&mut w, area);
            set(&mut w, me, 0);
            assert_eq!(invalid(&w, other), Some(false));
            with_event(&mut w, me, EVENT_APPLY, vec![applied()]);
            set(&mut w, me, 0);
            assert_eq!((invalid(&w, me), invalid(&w, other)), (Some(true), Some(false)));
        }
    }

    /// `ScriptCommand::GETEFFECTVALID` (0x0065D290): IsEffectValid.
    mod get_effect_valid {
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::scripting::commands::effects::tests_support::{KIND, effect_of, of_kind, with_lists};
        use crate::scripting::commands::names::IS_EFFECT_VALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::Int as I;
        use crate::test_support::{call, world};
        use crate::world::World;

        fn ask(w: &mut World, v: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, IS_EFFECT_VALID, &[v])
        }

        /// StackPopEngineStructure(3) at 0x0065D2A5, StackPushInteger at 0x0065D2D7: one effect in, one int out. `TEST
        /// EAX,EAX / JZ` at 0x0065D2BA: the null effect answers 0; `CMP [EAX+0x24],0` at 0x0065D2C3: type 0 answers 0,
        /// even not marked invalid; `CMP [EAX+0x48],1` at 0x0065D2C9: an effect marked invalid answers 0 whatever its
        /// type; 0x0065D2BC: a non-zero type not marked invalid answers 1, a negative type too.
        #[test]
        fn geteffectvalid_0x0065d290_answers_1_for_a_typed_effect_not_marked_invalid_else_0() {
            let (mut w, _) = world();
            let rows = [
                ("the null effect", null_effect(), 0),
                ("type 0", effect_value(EffectData::default()), 0),
                (
                    "marked invalid",
                    effect_value(EffectData {
                        invalid: true,
                        ..of_kind(KIND)
                    }),
                    0,
                ),
                ("type 1", effect_value(of_kind(1)), 1),
                ("type 1000", effect_value(of_kind(KIND)), 1),
                ("type -1", effect_value(of_kind(-1)), 1),
            ];
            for (case, v, valid) in rows {
                assert_eq!(ask(&mut w, v), [I(valid)], "{case}");
            }
        }

        /// The popped copy is only read (and freed at 0x0065D2F6): the kept effect is unchanged and asks again the
        /// same.
        #[test]
        fn geteffectvalid_0x0065d290_changes_nothing_and_answers_the_same_again() {
            let (mut w, _) = world();
            let e = EffectData {
                ability: 5,
                ..with_lists(crate::game::data_arrays::Lists {
                    ints: vec![3],
                    ..crate::game::data_arrays::Lists::default()
                })
            };
            let v = effect_value(e.clone());
            assert_eq!(ask(&mut w, v.clone()), [I(1)]);
            assert_eq!(ask(&mut w, v.clone()), [I(1)]);
            assert_eq!(effect_of(&v), e);
        }
    }

    /// `ScriptCommand::GetEffectValue` (0x00651270): GetEffectInteger, Float, Object and String.
    mod get_effect_value {
        use crate::game::data_arrays::Lists;
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::scripting::commands::effects::tests_support::{effect_of, with_lists};
        use crate::scripting::commands::names::{
            GET_EFFECT_FLOAT, GET_EFFECT_INTEGER, GET_EFFECT_OBJECT, GET_EFFECT_STRING,
        };
        use crate::scripting::contract_tests::st as s;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;

        /// An effect holding ints [5, 6], floats [1.5, 2.5], objects [7, 8] and strings ["a", "b"], kept by the world.
        fn effect() -> Value {
            effect_value(with_lists(Lists {
                ints: vec![5, 6],
                floats: vec![1.5, 2.5],
                objects: vec![7, 8],
                strings: vec!["a".into(), "b".into()],
                ..Lists::default()
            }))
        }

        fn get(w: &mut World, command: u16, effect: Value, index: i32) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, command, &[effect, I(index)])
        }

        /// The null effect's answers: 0x006512E9, GetEffectInteger -1; 0x00651323 (0x00AE2E00), GetEffectFloat -1.0;
        /// 0x0065136F, GetEffectObject OBJECT_INVALID; 0x006513A2, GetEffectString the empty string.
        #[test]
        fn get_effect_value_0x00651270_a_null_effect_gives_each_getters_null_answer() {
            let (mut w, _) = world();
            let rows = [
                (GET_EFFECT_INTEGER, 0, I(-1)),
                (GET_EFFECT_INTEGER, 3, I(-1)),
                (GET_EFFECT_FLOAT, 0, F(-1.0)),
                (GET_EFFECT_OBJECT, 0, O(OBJECT_INVALID)),
                (GET_EFFECT_STRING, 0, s("")),
            ];
            for (command, index, answer) in rows {
                assert_eq!(
                    get(&mut w, command, null_effect(), index),
                    [answer],
                    "{command} at {index}"
                );
            }
        }

        /// 0x006512B3 then 0x006512D1: the effect is popped first, the index second, and one value is pushed: the
        /// effect's int at the index (0x006512F5, `CDataArrays::GetInteger` 0x00A5A220), its float (0x00651336,
        /// `GetFloat` 0x00A5A250), its object (0x0065137B, `GetObject` 0x00A5A2B0) or its string (0x006513BC,
        /// `GetString` 0x00A5A2E0). Past an effect's array each getter's own default, not the null effect's: 0, 0.0
        /// (FLDZ at 0x00A5A279), OBJECT_INVALID (0x00A5A2D9) and the empty string; the index compared unsigned (JNC at
        /// 0x00A5A26C, 0x00A5A2CC), so a negative one is past the end.
        #[test]
        fn get_effect_value_0x00651270_reads_the_value_at_the_index_else_the_getters_default() {
            let (mut w, _) = world();
            let rows = [
                (GET_EFFECT_INTEGER, [I(5), I(6), I(0), I(0)]),
                (GET_EFFECT_FLOAT, [F(1.5), F(2.5), F(0.0), F(0.0)]),
                (GET_EFFECT_OBJECT, [O(7), O(8), O(OBJECT_INVALID), O(OBJECT_INVALID)]),
                (GET_EFFECT_STRING, [s("a"), s("b"), s(""), s("")]),
            ];
            for (command, answers) in rows {
                for (index, answer) in [0, 1, 9, -1].into_iter().zip(answers) {
                    assert_eq!(get(&mut w, command, effect(), index), [answer], "{command} at {index}");
                }
            }
        }

        /// 0x0065140A: the getters read a copy; the kept effect's arrays are unchanged after them.
        #[test]
        fn get_effect_value_0x00651270_leaves_the_effect_as_it_was() {
            let (mut w, _) = world();
            let e = effect();
            let before = effect_of(&e);
            for c in [
                GET_EFFECT_INTEGER,
                GET_EFFECT_FLOAT,
                GET_EFFECT_OBJECT,
                GET_EFFECT_STRING,
            ] {
                get(&mut w, c, e.clone(), 0);
                get(&mut w, c, e.clone(), 5);
            }
            assert_eq!(effect_of(&e), before);
        }
    }

    /// `ScriptCommand::SetEffectValue` (0x00651430): SetEffectInteger, Float, Object and String.
    mod set_effect_value {
        use crate::game::data_arrays::Lists;
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::scripting::commands::effects::tests_support::{effect_of, one_effect, with_lists};
        use crate::scripting::commands::names::{
            SET_EFFECT_FLOAT, SET_EFFECT_INTEGER, SET_EFFECT_OBJECT, SET_EFFECT_STRING,
        };
        use crate::scripting::contract_tests::st as s;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;

        /// The script arguments of [`effect`].
        fn lists() -> Lists {
            Lists {
                ints: vec![5, 6],
                floats: vec![1.5, 2.5],
                objects: vec![7, 8],
                strings: vec!["a".into(), "b".into()],
                ..Lists::default()
            }
        }

        /// An effect holding ints [5, 6], floats [1.5, 2.5], objects [7, 8] and strings ["a", "b"], kept by the world.
        fn effect() -> Value {
            effect_value(with_lists(lists()))
        }

        /// The command run on `effect` with `index` and `value`; the one value it pushes.
        fn set(w: &mut World, command: u16, effect: Value, index: i32, value: Value) -> Value {
            let hero = w.hero();
            let mut out = call(w, hero, command, &[effect, I(index), value]);
            assert_eq!(out.len(), 1, "one value pushed");
            out.remove(0)
        }

        /// The script arguments of the effect `command` pushed after writing `value` at `index` of [`effect`].
        fn written(w: &mut World, command: u16, index: i32, value: Value) -> Lists {
            let e = effect_of(&set(w, command, effect(), index, value));
            Lists {
                ints: e.script.ints().to_vec(),
                floats: e.script.floats().to_vec(),
                objects: e.script.objects().to_vec(),
                strings: e.script.strings().to_vec(),
                ..Lists::default()
            }
        }

        /// 0x00651473, 0x0065148B, then the value: the effect, the index, the value, in that order; one effect pushed
        /// back (0x006515CA). The value at the index (the JC at 0x00A5B849 skipping the resize inside the array): the
        /// int (0x006514D1, `CDataArrays::SetInteger` 0x00A5B710), the float (0x00651513, `SetFloat` 0x00A5B7D0), the
        /// object (0x0065154A, `SetObject` 0x00A5B950) or the string (0x006515A7, `SetString` 0x00A5BA10), that entry
        /// alone and in its own array alone, the length kept.
        #[test]
        fn set_effect_value_0x00651430_writes_the_value_at_the_index_of_its_own_array() {
            let (mut w, _) = world();
            let rows = [
                (
                    SET_EFFECT_INTEGER,
                    1,
                    I(9),
                    Lists {
                        ints: vec![5, 9],
                        ..lists()
                    },
                ),
                (
                    SET_EFFECT_INTEGER,
                    0,
                    I(-3),
                    Lists {
                        ints: vec![-3, 6],
                        ..lists()
                    },
                ),
                (
                    SET_EFFECT_FLOAT,
                    1,
                    F(4.25),
                    Lists {
                        floats: vec![1.5, 4.25],
                        ..lists()
                    },
                ),
                (
                    SET_EFFECT_OBJECT,
                    0,
                    O(42),
                    Lists {
                        objects: vec![42, 8],
                        ..lists()
                    },
                ),
                (
                    SET_EFFECT_OBJECT,
                    1,
                    O(3),
                    Lists {
                        objects: vec![7, 3],
                        ..lists()
                    },
                ),
                (
                    SET_EFFECT_STRING,
                    1,
                    s("z"),
                    Lists {
                        strings: vec!["a".into(), "z".into()],
                        ..lists()
                    },
                ),
            ];
            for (command, index, value, after) in rows {
                assert_eq!(written(&mut w, command, index, value), after, "{command} at {index}");
            }
        }

        /// The resize to index + 1 (0x00A5B84F): past the end the array grows, the entries between zeroed, those there
        /// kept; an object's too (`CDataArrays::SetObject` 0x00A5B950 resizes a `vector<unsigned int>`, 0x00A5B9CF).
        #[test]
        fn set_effect_value_0x00651430_past_the_end_grows_the_array_with_zeros() {
            let (mut w, _) = world();
            let out = set(&mut w, SET_EFFECT_INTEGER, effect(), 4, I(1));
            assert_eq!(effect_of(&out).script.ints(), [5, 6, 0, 0, 1]);
            let out = set(&mut w, SET_EFFECT_FLOAT, effect(), 3, F(1.0));
            assert_eq!(effect_of(&out).script.floats(), [1.5, 2.5, 0.0, 1.0]);
            let out = set(&mut w, SET_EFFECT_OBJECT, effect(), 3, O(1));
            assert_eq!(effect_of(&out).script.objects(), [7, 8, 0, 1]);
            let out = set(&mut w, SET_EFFECT_STRING, effect(), 3, s("d"));
            assert_eq!(effect_of(&out).script.strings(), ["a", "b", "", "d"]);
        }

        /// An index of -1: the resize to 0 empties the array; the value goes to the shared default slot (0x00A5B86F).
        #[test]
        fn set_effect_value_0x00651430_minus_one_empties_the_array() {
            let (mut w, _) = world();
            let out = set(&mut w, SET_EFFECT_INTEGER, effect(), -1, I(9));
            assert!(effect_of(&out).script.ints().is_empty());
            let out = set(&mut w, SET_EFFECT_FLOAT, effect(), -1, F(9.0));
            assert!(effect_of(&out).script.floats().is_empty());
            let out = set(&mut w, SET_EFFECT_OBJECT, effect(), -1, O(9));
            assert!(effect_of(&out).script.objects().is_empty());
            let out = set(&mut w, SET_EFFECT_STRING, effect(), -1, s("x"));
            assert!(effect_of(&out).script.strings().is_empty());
        }

        /// The null effect: the value popped, nothing written (the JZ to 0x006515BD), the null pushed back
        /// (0x006515CA).
        #[test]
        fn set_effect_value_0x00651430_null_effect_pops_the_value_and_pushes_the_null() {
            let (mut w, _) = world();
            assert_eq!(set(&mut w, SET_EFFECT_INTEGER, null_effect(), 0, I(1)), null_effect());
            assert_eq!(set(&mut w, SET_EFFECT_FLOAT, null_effect(), 0, F(1.0)), null_effect());
            assert_eq!(set(&mut w, SET_EFFECT_OBJECT, null_effect(), 0, O(1)), null_effect());
            assert_eq!(set(&mut w, SET_EFFECT_STRING, null_effect(), 0, s("x")), null_effect());
        }

        /// CopyGameDefinedStructure (0x00674AF0): an effect (type 3) is copied whole into new memory (CGameEffect_copy
        /// 0x00A65130, called at 0x00674C42): a change to the copy leaves the original effect as it was. The exe writes
        /// StackPopEngineStructure's copy and pushes that: the handle given still reads as it was.
        #[test]
        fn copy_game_defined_structure_0x00674af0_copies_an_effect_apart_from_the_original() {
            let (mut w, _) = world();
            let e = effect();
            let before = effect_of(&e);
            let out = set(&mut w, SET_EFFECT_INTEGER, e.clone(), 0, I(42));
            assert_eq!(one_effect(&[out]).script.ints(), [42, 6]);
            assert_eq!(effect_of(&e), before);
            assert_eq!(effect_of(&e).script.ints(), [5, 6]);
        }
    }

    /// `ScriptCommand::GETLOCALEFFECT` (0x00657670).
    mod get_local_effect {
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::null_effect;
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::effect_of;
        use crate::scripting::commands::names::{
            GET_EFFECT_CREATOR, GET_EFFECT_ID, GET_EFFECT_TYPE, GET_LOCAL_EFFECT, IS_EFFECT_VALID, SET_EFFECT_INTEGER,
        };
        use crate::scripting::contract_tests::st;
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// A stored effect: type 1000, id 7, creator 5, ints [3].
        fn stored() -> EffectData {
            EffectData {
                id: 7,
                kind: 1000,
                creator: 5,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    ints: vec![3],
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..EffectData::default()
            }
        }

        fn set_local(w: &mut World, o: u32, name: &str, e: EffectData) {
            w.script_state_mut(o).unwrap().locals.effects.insert(name.into(), e);
        }

        /// GetLocalEffect(object, name): the one value pushed.
        fn get(w: &mut World, object: u32, name: &str) -> Value {
            let hero = w.hero();
            let mut out = call(w, hero, GET_LOCAL_EFFECT, &[O(object), st(name)]);
            assert_eq!(out.len(), 1, "one effect pushed");
            out.remove(0)
        }

        fn ask(w: &mut World, command: u16, v: Value) -> Value {
            let hero = w.hero();
            call(w, hero, command, &[v]).remove(0)
        }

        /// No object of that id (`JZ` at 0x00657721): the null effect, which reads as not valid, type -1, creator
        /// invalid.
        #[test]
        fn get_local_effect_0x00657670_no_object_pushes_the_null_effect() {
            let (mut w, _) = world();
            let unknown = 0x7654_3210;
            assert!(w.get(unknown).is_none());
            let v = get(&mut w, unknown, "E");
            assert_eq!(v, null_effect());
            assert_eq!(ask(&mut w, IS_EFFECT_VALID, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(-1));
            assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(OBJECT_INVALID));
        }

        /// The party, a world map and a pin are neither an area nor the module and their slot +0x18 cast answers null
        /// (`JZ` at 0x00657755): no variable table, so the null effect, whatever is held under the name.
        #[test]
        fn get_local_effect_0x00657670_an_object_with_no_table_pushes_the_null_effect() {
            let (mut w, area) = world();
            for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
                let o = w.add(kind, "o", "o", area, Vec3::ZERO);
                set_local(&mut w, o, "E", stored());
                assert_eq!(get(&mut w, o, "E"), null_effect(), "{kind:?}: a held name");
                assert_eq!(get(&mut w, o, "NONE"), null_effect(), "{kind:?}: no such name");
            }
        }

        /// 0x006576BE then 0x006576E9: the object popped, then the name; one effect pushed (0x0065779D). A stored
        /// effect variable: a copy of it (`CGameEffect_copy` 0x00A65130), type, id, creator and arrays as stored.
        #[test]
        fn get_local_effect_0x00657670_pushes_a_copy_of_the_stored_effect() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            set_local(&mut w, c, "E", stored());
            let v = get(&mut w, c, "E");
            assert_eq!(effect_of(&v), stored());
            assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(1000));
            assert_eq!(ask(&mut w, GET_EFFECT_ID, v.clone()), I(7));
            assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(5));
        }

        /// No variable of that name: a new `CGameEffect(0)` (0x0070328B), type 0, id 0 (no id taken, `JZ` at
        /// 0x00A6531F), its creator -1 (0x00A652FD); not null, so IsEffectValid 0 and GetEffectType 0.
        #[test]
        fn get_local_effect_0x00657670_no_variable_is_a_new_type_zero_effect() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let last = w.effect_events.last_id;
            let v = get(&mut w, c, "NONE");
            assert_ne!(v, null_effect());
            assert_eq!(ask(&mut w, IS_EFFECT_VALID, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_TYPE, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_ID, v.clone()), I(0));
            assert_eq!(ask(&mut w, GET_EFFECT_CREATOR, v), O(OBJECT_INVALID));
            assert_eq!(w.effect_events.last_id, last, "no effect id taken");
        }

        /// The copy (`CGameEffect_copy` 0x00A65130 at 0x00703263) takes every field: id, type, duration type and
        /// length, creator, ability, flags, animation and the int, float, object, string and engine lists.
        #[test]
        fn get_local_effect_0x00657670_copies_every_field() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let full = super::full(c, area);
            set_local(&mut w, c, "E", full.clone());
            assert_eq!(effect_of(&get(&mut w, c, "E")), full);
        }

        /// FindVariable asks type 10 (0x00703238): a local of the same name of another type is not an effect, so the
        /// new type-0 effect is answered as for a missing name.
        #[test]
        fn get_local_effect_0x00657670_reads_effect_variables_alone() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let l = &mut w.script_state_mut(c).unwrap().locals;
            l.ints.declare("I".into(), 9);
            l.floats.insert("F".to_owned(), 3.0);
            l.strings.insert("S".to_owned(), "5".to_owned());
            l.objects.insert("O".to_owned(), area);
            for name in ["I", "F", "S", "O"] {
                let v = get(&mut w, c, name);
                assert_ne!(v, null_effect(), "{name}");
                let e = effect_of(&v);
                assert_eq!((e.kind, e.id, e.creator), (0, 0, OBJECT_INVALID), "{name}");
            }
        }

        /// The pushed effect is a copy: a SetEffectInteger on it leaves the variable, which reads back as stored.
        #[test]
        fn get_local_effect_0x00657670_the_copy_leaves_the_variable() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            set_local(&mut w, c, "E", stored());
            let v = get(&mut w, c, "E");
            let hero = w.hero();
            call(&mut w, hero, SET_EFFECT_INTEGER, &[v, I(0), I(99)]);
            assert_eq!(w.script_state(c).unwrap().locals.effects["E"], stored());
            let again = get(&mut w, c, "E");
            assert_eq!(effect_of(&again).script.ints(), [3]);
        }

        /// Each object its own table: a name set on one is not found on another.
        #[test]
        fn get_local_effect_0x00657670_variables_are_per_object() {
            let (mut w, area) = world();
            let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
            let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::ZERO);
            set_local(&mut w, a, "E", stored());
            let v = get(&mut w, b, "E");
            assert_eq!(effect_of(&v).kind, 0);
        }

        /// An area (type 4, +0x260 at 0x00657733) and the module (type 3, +0x394 at 0x00657746) have their own tables.
        #[test]
        fn get_local_effect_0x00657670_reads_an_areas_and_the_modules_own() {
            let (mut w, area) = world();
            let module = w.module();
            set_local(&mut w, area, "E", stored());
            let in_module = EffectData { id: 8, ..stored() };
            set_local(&mut w, module, "E", in_module.clone());
            let v = get(&mut w, area, "E");
            assert_eq!(effect_of(&v), stored());
            let v = get(&mut w, module, "E");
            assert_eq!(effect_of(&v), in_module);
        }
    }

    /// An effect each of whose fields holds a value of its own, `c` its creator and `area` its object: id, type,
    /// duration type and length, creator, ability, flags, animation and the int, float, object, string and engine
    /// lists.
    fn full(c: u32, area: u32) -> EffectData {
        let mut full = EffectData {
            id: 11,
            kind: 1002,
            creator: c,
            ability: 300,
            duration_type: 2,
            duration_ms: 4500,
            flags: 6,
            animation: 12,
            script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                ints: vec![1, 2],
                floats: vec![0.5],
                objects: vec![area],
                strings: vec!["s".into()],
                ..crate::game::data_arrays::Lists::default()
            }),
            ..EffectData::default()
        };
        full.engine.set_ints(vec![0, 0, 8]);
        full
    }

    /// `ScriptCommand::SETLOCALEFFECT` (0x00657800).
    mod set_local_effect {
        use crate::game::data_arrays::Lists;
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::effect_value;
        use crate::math::Vec3;
        use crate::scripting::commands::effects::tests_support::effect_of;
        use crate::scripting::commands::names::{
            GET_LOCAL_EFFECT, GET_LOCAL_INT, SET_EFFECT_INTEGER, SET_LOCAL_EFFECT,
        };
        use crate::scripting::contract_tests::{self, st};
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;
        use crate::world::state::object::ObjectType;

        /// An effect: type 1000, id 7, creator 5, ints [3].
        fn effect() -> EffectData {
            EffectData {
                id: 7,
                kind: 1000,
                creator: 5,
                script: crate::game::data_arrays::DataArrays::from(Lists {
                    ints: vec![3],
                    ..Lists::default()
                }),
                ..EffectData::default()
            }
        }

        /// `object`'s local effect `name` declared, as its template declares one (SetLocalEffect keeps a declared name
        /// alone).
        fn declare(w: &mut World, object: u32, name: &str) {
            w.script_state_mut(object)
                .unwrap()
                .locals
                .effects
                .insert(name.into(), EffectData::default());
        }

        /// SetLocalEffect(object, name, effect) run, a 7 pushed under its arguments: the stack left.
        fn set(w: &mut World, object: u32, name: &str, effect: &Value) -> Vec<Value> {
            let hero = w.hero();
            let cells = [O(object), st(name), effect.clone(), I(7)];
            let ran = contract_tests::call_counted(w, hero, SET_LOCAL_EFFECT, 3, &cells);
            assert!(ran.ok(), "{:?}", ran.result);
            ran.stack
        }

        fn get(w: &mut World, object: u32, name: &str) -> EffectData {
            let hero = w.hero();
            effect_of(&call(w, hero, GET_LOCAL_EFFECT, &[O(object), st(name)]).remove(0))
        }

        /// 0x0065784B, 0x00657876, 0x006578A7: the object, the name, then the effect popped; nothing pushed, the 7
        /// under them left as it was.
        #[test]
        fn set_local_effect_0x00657800_pops_object_name_effect_and_pushes_nothing() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            declare(&mut w, c, "E");
            assert_eq!(set(&mut w, c, "E", &effect_value(effect())), [I(7)]);
            assert_eq!(w.script_state(c).unwrap().locals.effects["E"], effect());
        }

        /// An id `GetGameObjectById` (0x005D5840) does not find (`JZ` at 0x006578C4): nothing stored on any object.
        #[test]
        fn set_local_effect_0x00657800_an_id_not_found_stores_nothing() {
            let (mut w, area) = world();
            w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let unknown = 0x0012_3456;
            assert!(w.get(unknown).is_none());
            assert_eq!(set(&mut w, unknown, "E", &effect_value(effect())), [I(7)]);
            assert!(w.get(unknown).is_none());
            for id in w.ids() {
                assert!(w.script_state(id).unwrap().locals.effects.is_empty(), "{id}");
            }
        }

        /// The party, a world map and a pin (slot +0x18 null, `JZ` at 0x006578F6) keep nothing, even under a held name;
        /// an area (type 4, +0x260), the module (type 3, +0x394) and a creature (+0x2E0) keep the effect.
        #[test]
        fn set_local_effect_0x00657800_only_objects_with_a_table_keep_it() {
            let (mut w, area) = world();
            let e = effect_value(effect());
            for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
                let o = w.add(kind, "o", "o", area, Vec3::ZERO);
                declare(&mut w, o, "E");
                set(&mut w, o, "E", &e);
                set(&mut w, o, "OTHER", &e);
                let locals = &w.script_state(o).unwrap().locals.effects;
                assert_eq!(locals["E"], EffectData::default(), "{kind:?}");
                assert!(!locals.contains_key("OTHER"), "{kind:?}");
            }
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let module = w.module();
            for o in [area, module, c] {
                declare(&mut w, o, "E");
                set(&mut w, o, "E", &e);
                assert_eq!(get(&mut w, o, "E"), effect(), "{o}");
            }
        }

        /// Create 0 (`PUSH 0x0` at 0x0065792D) to `FindOrCreateVariable` (0x00703BF0): an undeclared name is left alone
        /// and a declared one written; set again, the new value replaces the old (`operator=` 0x007023D0). The changed
        /// byte (0x00704142) is not kept: a save writes no effect variable (`Locals`, `GetSaveLabelForType`
        /// 0x007024A0).
        #[test]
        fn set_local_effect_0x00657800_writes_only_a_declared_name() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            declare(&mut w, c, "KNOWN");
            let e = effect_value(effect());
            set(&mut w, c, "NEW", &e);
            set(&mut w, c, "KNOWN", &e);
            let locals = &w.script_state(c).unwrap().locals.effects;
            assert!(!locals.contains_key("NEW"));
            assert_eq!(locals["KNOWN"], effect());
            let second = EffectData { id: 8, ..effect() };
            set(&mut w, c, "KNOWN", &effect_value(second.clone()));
            assert_eq!(w.script_state(c).unwrap().locals.effects["KNOWN"], second);
        }

        /// A copy is stored (`CGameEffect_copy` 0x00A65130): a SetEffectInteger on the script's effect after the set
        /// leaves the variable, which GetLocalEffect reads back as it was set.
        #[test]
        fn set_local_effect_0x00657800_stores_a_copy() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let e = effect_value(effect());
            declare(&mut w, c, "E");
            set(&mut w, c, "E", &e);
            let hero = w.hero();
            call(&mut w, hero, SET_EFFECT_INTEGER, &[e, I(0), I(99)]);
            assert_eq!(get(&mut w, c, "E").script.ints(), [3]);
        }

        /// ForScript_SetLocalEffect (0x007040C0): the copy (`CGameEffect_copy` 0x00A65130 at 0x00704120) keeps every
        /// field, read back whole by GetLocalEffect.
        #[test]
        fn set_local_effect_0x007040c0_stores_every_field() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let full = super::full(c, area);
            declare(&mut w, c, "E");
            set(&mut w, c, "E", &effect_value(full.clone()));
            assert_eq!(w.script_state(c).unwrap().locals.effects["E"], full);
            assert_eq!(get(&mut w, c, "E"), full);
        }

        /// ForScript_SetLocalEffect (0x007040C0): over an effect already held, `operator=` (0x007023D0 at 0x00704136)
        /// copies every field, so nothing of the old effect is left, its lists neither.
        #[test]
        fn set_local_effect_0x007040c0_replaces_a_held_effect_whole() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            let old = EffectData {
                ability: 9,
                script: crate::game::data_arrays::DataArrays::from(Lists {
                    floats: vec![1.0, 2.0],
                    strings: vec!["old".into()],
                    ..Lists::default()
                }),
                ..effect()
            };
            declare(&mut w, c, "E");
            set(&mut w, c, "E", &effect_value(old));
            let new = EffectData {
                id: 20,
                kind: 1001,
                ..EffectData::default()
            };
            set(&mut w, c, "E", &effect_value(new.clone()));
            assert_eq!(get(&mut w, c, "E"), new);
        }

        /// ForScript_SetLocalEffect (0x007040C0): the effect table alone (type 10, `PUSH 0xa` at 0x007040EA). An int of
        /// the same name is no declared effect, so nothing is stored, and the int stays.
        #[test]
        fn set_local_effect_0x007040c0_writes_the_effect_table_alone() {
            let (mut w, area) = world();
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.script_state_mut(c).unwrap().locals.ints.declare("E".into(), 9);
            set(&mut w, c, "E", &effect_value(effect()));
            let hero = w.hero();
            assert!(!w.script_state(c).unwrap().locals.effects.contains_key("E"));
            assert_eq!(call(&mut w, hero, GET_LOCAL_INT, &[O(c), st("E")]), [I(9)]);
        }
    }

    /// `ScriptCommand::GetEffectProperty` (0x0065C270), the handler of the seven effect getters.
    mod get_effect_property {
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::scripting::commands::names::{
            GET_EFFECT_ABILITY_ID, GET_EFFECT_ANIMATION, GET_EFFECT_CREATOR, GET_EFFECT_DURATION_TYPE,
            GET_EFFECT_FLAGS, GET_EFFECT_ID, GET_EFFECT_TYPE,
        };
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;

        /// The seven getters the handler serves.
        const GETTERS: [u16; 7] = [
            GET_EFFECT_TYPE,
            GET_EFFECT_FLAGS,
            GET_EFFECT_ANIMATION,
            GET_EFFECT_DURATION_TYPE,
            GET_EFFECT_CREATOR,
            GET_EFFECT_ID,
            GET_EFFECT_ABILITY_ID,
        ];

        /// An effect each of whose fields holds its own value.
        fn effect() -> EffectData {
            EffectData {
                kind: 11,
                flags: 22,
                animation: 33,
                duration_type: 2,
                creator: 55,
                id: 66,
                ability: 77,
                ..EffectData::default()
            }
        }

        /// The getter run on `v`: the whole stack it leaves.
        fn ask(w: &mut World, command: u16, v: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, command, &[v])
        }

        /// 0x0065C27D: the effect popped, one value pushed, for each getter. The jump table at 0x0065C2B0: type +0x24,
        /// flags +0x3C, animation +0x34, duration type +0x28, creator +0x40, id +0x20, ability +0x44, each getter its
        /// own; `CMP ESI,0x264` at 0x0065C2E2: GetEffectCreator alone pushes an object (0x0065C2FE), the rest an int
        /// (0x0065C2EC).
        #[test]
        fn get_effect_property_0x0065c270_each_getter_reads_its_own_field() {
            let (mut w, _) = world();
            let want = [I(11), I(22), I(33), I(2), O(55), I(66), I(77)];
            for (command, value) in GETTERS.into_iter().zip(want) {
                assert_eq!(ask(&mut w, command, effect_value(effect())), [value], "{command}");
            }
        }

        /// A null effect (`JZ` at 0x0065C29C) pushes the `OR EAX,-1` default (0x0065C292): -1, OBJECT_INVALID for the
        /// creator.
        #[test]
        fn get_effect_property_0x0065c270_a_null_effect_gives_minus_one() {
            let (mut w, _) = world();
            for command in GETTERS {
                let want = if command == GET_EFFECT_CREATOR {
                    O(OBJECT_INVALID)
                } else {
                    I(-1)
                };
                assert_eq!(ask(&mut w, command, null_effect()), [want], "{command}");
            }
        }
    }

    /// `ScriptCommand::EFFECT` (0x0065C460).
    mod effect_command {
        use crate::scripting::commands::effects::tests_support::{aoe, effect_of, one_effect};
        use crate::scripting::commands::names::EFFECT as EFFECT_COMMAND;
        use crate::scripting::commands::names::{GET_EFFECT_CREATOR, IS_EFFECT_VALID};
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;

        /// Effect(kind) run as `caller`: the whole stack it leaves.
        fn effect(w: &mut World, caller: u32, kind: i32) -> Vec<Value> {
            call(w, caller, EFFECT_COMMAND, &[I(kind)])
        }

        /// 0x0065C49A, 0x0065C4DD, 0x0065C52F: the type popped, one effect of that type pushed.
        #[test]
        fn effect_0x0065c460_pops_the_type_and_pushes_one_effect_of_it() {
            let (mut w, _) = world();
            let hero = w.hero();
            assert_eq!(one_effect(&effect(&mut w, hero, 1013)).kind, 1013);
        }

        /// The constructor (0x00A652A0): a non-zero type takes the next id, so two in a row are consecutive; type 0
        /// takes none, its id 0 and the counter left.
        #[test]
        fn effect_0x0065c460_a_typed_effect_takes_the_next_id_type_zero_none() {
            let (mut w, _) = world();
            let hero = w.hero();
            let a = one_effect(&effect(&mut w, hero, 1)).id;
            let b = one_effect(&effect(&mut w, hero, 2)).id;
            assert_eq!(b, a + 1);
            let last = w.effect_events.last_id;
            assert_eq!(one_effect(&effect(&mut w, hero, 0)).id, 0);
            assert_eq!(w.effect_events.last_id, last);
        }

        /// SetCreatorFromObjectId (0x0079F410): an area of effect as caller makes its own creator (+0x4AC) the
        /// effect's; an area or the module (GetObjectById 0x005D5BE0 null) is the creator itself.
        #[test]
        fn effect_0x0065c460_an_area_of_effect_stands_for_its_creator() {
            let (mut w, area) = world();
            let hero = w.hero();
            let owned = aoe(&mut w, area, hero);
            let module = w.module();
            for (caller, creator) in [(owned, hero), (area, area), (module, module)] {
                let e = effect(&mut w, caller, 1).remove(0);
                assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[e]), [O(creator)], "{caller}");
            }
        }

        /// The new effect is valid for a non-zero type alone (IsEffectValid 0x0065D290), and nothing else is set: no
        /// duration type, ability or arguments.
        #[test]
        fn effect_0x0065c460_valid_for_a_non_zero_type_alone_nothing_else_set() {
            let (mut w, _) = world();
            let hero = w.hero();
            let zero = effect(&mut w, hero, 0).remove(0);
            assert_eq!(call(&mut w, hero, IS_EFFECT_VALID, &[zero]), [I(0)]);
            let typed = effect(&mut w, hero, 1013).remove(0);
            assert_eq!(
                call(&mut w, hero, IS_EFFECT_VALID, std::slice::from_ref(&typed)),
                [I(1)]
            );
            let e = effect_of(&typed);
            assert_eq!((e.duration_type, e.ability), (0, 0));
            assert!(
                e.script.ints().is_empty()
                    && e.script.floats().is_empty()
                    && e.script.objects().is_empty()
                    && e.script.strings().is_empty()
            );
        }
    }

    /// `ScriptCommand::SetEffectProperty` (0x0065C360), the handler of the four effect setters.
    mod set_effect_property {
        use crate::game::effects::EffectData;
        use crate::game::effects::script_commands::{effect_value, null_effect};
        use crate::scripting::commands::effects::tests_support::{effect_of, one_effect};
        use crate::scripting::commands::names::{
            GET_EFFECT_CREATOR, SET_EFFECT_ABILITY_ID, SET_EFFECT_ANIMATION, SET_EFFECT_CREATOR, SET_EFFECT_FLAGS,
        };
        use crate::scripting::value::Value;
        use crate::scripting::value::Value::{Int as I, Object as O};
        use crate::test_support::{call, world};
        use crate::world::World;

        /// An effect each of whose fields holds its own value.
        fn effect() -> EffectData {
            EffectData {
                kind: 11,
                flags: 22,
                animation: 33,
                duration_type: 2,
                creator: 55,
                id: 66,
                ability: 77,
                script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
                    ints: vec![1],
                    ..crate::game::data_arrays::Lists::default()
                }),
                ..EffectData::default()
            }
        }

        /// The setter run on `effect` with `value`: the whole stack it leaves.
        fn set(w: &mut World, command: u16, effect: Value, value: Value) -> Vec<Value> {
            let hero = w.hero();
            call(w, hero, command, &[effect, value])
        }

        /// 0x0065C36F then 0x0065C3BB / 0x0065C39B: the effect popped, then the value (an object for SetEffectCreator,
        /// an int for the rest); one effect pushed (0x0065C415). The jump table at 0x0065C3EC: flags +0x3C, animation
        /// +0x34, creator +0x40 (SetCreator 0x00A65250), ability +0x44; every other field as it was.
        #[test]
        fn set_effect_property_0x0065c360_each_setter_writes_its_own_field() {
            let (mut w, _) = world();
            let cases: [(u16, Value, EffectData); 4] = [
                (SET_EFFECT_FLAGS, I(101), EffectData { flags: 101, ..effect() }),
                (
                    SET_EFFECT_ANIMATION,
                    I(102),
                    EffectData {
                        animation: 102,
                        ..effect()
                    },
                ),
                (
                    SET_EFFECT_CREATOR,
                    O(103),
                    EffectData {
                        creator: 103,
                        ..effect()
                    },
                ),
                (
                    SET_EFFECT_ABILITY_ID,
                    I(104),
                    EffectData {
                        ability: 104,
                        ..effect()
                    },
                ),
            ];
            for (command, value, want) in cases {
                let out = set(&mut w, command, effect_value(effect()), value);
                assert_eq!(one_effect(&out), want, "{command}");
            }
        }

        /// StackPushEngineStructure (0x0065C415) pushes a copy: the handle given still reads its old creator, the one
        /// pushed the new, through GetEffectCreator.
        #[test]
        fn set_effect_property_0x0065c360_pushes_a_copy() {
            let (mut w, _) = world();
            let e = effect_value(effect());
            let out = set(&mut w, SET_EFFECT_CREATOR, e.clone(), O(9)).remove(0);
            let hero = w.hero();
            assert_eq!(
                call(&mut w, hero, GET_EFFECT_CREATOR, std::slice::from_ref(&e)),
                [O(55)]
            );
            assert_eq!(call(&mut w, hero, GET_EFFECT_CREATOR, &[out]), [O(9)]);
            assert_eq!(effect_of(&e), effect());
        }

        /// A null effect (`JZ` at 0x0065C3D8): the value popped all the same, nothing written, the null pushed back.
        #[test]
        fn set_effect_property_0x0065c360_a_null_effect_pushes_the_null_back() {
            let (mut w, _) = world();
            for (command, value) in [
                (SET_EFFECT_FLAGS, I(1)),
                (SET_EFFECT_ANIMATION, I(2)),
                (SET_EFFECT_CREATOR, O(3)),
                (SET_EFFECT_ABILITY_ID, I(4)),
            ] {
                assert_eq!(set(&mut w, command, null_effect(), value), [null_effect()], "{command}");
            }
        }

        /// No test between the pop and the store: a negative ability or flags, and a creator naming no object, are
        /// kept.
        #[test]
        fn set_effect_property_0x0065c360_writes_any_value_unchecked() {
            let (mut w, _) = world();
            let unknown = 0x0012_3456;
            assert!(w.get(unknown).is_none());
            let out = set(&mut w, SET_EFFECT_ABILITY_ID, effect_value(effect()), I(-5));
            assert_eq!(one_effect(&out).ability, -5);
            let out = set(&mut w, SET_EFFECT_FLAGS, effect_value(effect()), I(-1));
            assert_eq!(one_effect(&out).flags, -1);
            let out = set(&mut w, SET_EFFECT_CREATOR, effect_value(effect()), O(unknown));
            assert_eq!(one_effect(&out).creator, unknown);
        }
    }
}
