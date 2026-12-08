//! Construct script effect values and initialize their argument lists.

use crate::game::data_arrays::{DataArrays, Lists};
use crate::game::effects::{
    EffectData, TYPE_AOE, TYPE_DAMAGE, TYPE_DECREASE_PROPERTY, TYPE_IMPACT, TYPE_MODIFY_PROPERTY,
};
use crate::game::effects::{record, script_commands};
use crate::scripting::commands::Functions;
use crate::scripting::commands::machine::helpers::opt_int;
use crate::scripting::commands::names::EFFECT_MODIFY_PROPERTY_HOSTILE;
use crate::scripting::machine::Machine;
use crate::scripting::value::OBJECT_INVALID;
use crate::world::state::object::ObjectType;

impl Functions<'_> {
    // Effect 0x0065C460: handler (DAOLib dev/script_commands)
    pub(crate) fn effect(&mut self, m: &mut Machine) -> Result<(), String> {
        let kind = m.pop_int()?;
        // The creator is the caller's id only where it is a game object, an area of effect's replaced by its own
        // creator (SetCreatorFromObjectId 0x0079F410, reached at 0x0065C510, the caller's lookup at 0x0065C519); else
        // it stays -1.
        let creator = script_commands::self_creator(self.game.world, m);
        // EFFECT's CGameEffect constructor call, 0x0065C4DD
        let e = record::new_effect(self.game.world, self.game.tables, kind, creator);
        m.push(script_commands::effect_value(e));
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
            script: DataArrays::from(Lists {
                ints,
                floats: vec![amount],
                ..Lists::default()
            }),
            // EffectDamage 0x00662870: creator set at 0x006629A6
            ..record::new_effect(self.game.world, self.game.tables, TYPE_DAMAGE, creator)
        };
        m.push(script_commands::effect_value(e));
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
            script: DataArrays::from(Lists {
                ints,
                floats: vec![damage],
                objects: vec![weapon],
                ..Lists::default()
            }),
            ..record::new_effect(self.game.world, self.game.tables, TYPE_IMPACT, creator)
        };
        m.push(script_commands::effect_value(e));
        Ok(())
    }

    /// The handler of `EFFECT_MODIFY_PROPERTY | EFFECT_MODIFY_PROPERTY_HOSTILE`.
    pub(crate) fn effect_modify_property(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        // EffectModifyProperty, and its hostile twin (EFFECT_TYPE_DECREASE_PROPERTY): property i in int i, its change
        // in float i; the second and third pairs only while their property is above 0 (0x00662BB0, effect_access.md);
        // its creator OBJECT_SELF where that is an object.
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
        m.push(script_commands::effect_value(e));
        Ok(())
    }

    // EffectAreaOfEffect 0x00662610: handler (DAOLib dev/script_commands)
    pub(crate) fn effect_area_of_effect(&mut self, m: &mut Machine, args: u8) -> Result<(), String> {
        // EffectAreaOfEffect (effect_access.md): its id in int 0, its script in string 0 with the first ".ncs" REMOVED
        // (0x00662765 calls the replace 0x004C2FC0 on the script with the pattern 0x00B00A38 ".ncs" first, its length
        // taken for the cut, and 0x00ADEF14, "", second), its visual effect in engine int 2 (EFFECT_INTEGER_VFX, the
        // +0x54 arrays) where one is given. Its apply makes the area (aoe.rs). Not ported: the VM's error codes for a
        // failed pop or push (0x0066268C, 0x006626BA, 0x0066280F), which are `?` here, `Machine::push` never failing;
        // `operator new` answering null (0x006626FA), which Rust's allocation never does; the local effect's deleting
        // destructor once the VM holds its copy (0x00662822) and the wide strings' (0x004C0DB0), which ownership does.
        let id = m.pop_int()?;
        let script = m.stack_pop_resource()?; // StackPopResource, 0x0066269D
        // The visual effect is popped for more than 2 arguments alone (`006626cc CMP argc,2 / JLE`), else 0.
        let vfx = opt_int(m, args, 3, 0)?;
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
        // String::ToLowerAscii first (0x0066271C), so a ".NCS" is cut too.
        let mut script = script.to_ascii_lowercase();
        if let Some(extension) = script.find(".ncs") {
            script.replace_range(extension..extension + ".ncs".len(), "");
        }
        let mut e = EffectData {
            script: DataArrays::from(Lists {
                ints: vec![id],
                strings: vec![script],
                ..Lists::default()
            }),
            ..record::new_effect(self.game.world, self.game.tables, TYPE_AOE, creator)
        };
        if vfx > 0 {
            e.engine.set_int(2, vfx);
        }
        m.push(script_commands::effect_value(e));
        Ok(())
    }
}
