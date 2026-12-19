use super::builder::{Builder, Node};
use super::templates::{TMPL_SVF1, TMPL_SVI1, TMPL_SVO1, TMPL_SVR1, TMPL_SVS1};

use crate::save::effect::{DataArrays, SavedCommand, SavedEffect, SavedSubaction};
use crate::save::labels as l;
use crate::save::variables::{Var, VarValue};

pub(super) fn write_variables(b: &mut Builder, n: Node, vars: &[Var]) {
    b.write_generic_list(
        n,
        l::SCRIPT_VAR_TABLE,
        vars,
        |v| match v.value {
            VarValue::Int(_) => TMPL_SVI1,
            VarValue::Float(_) => TMPL_SVF1,
            VarValue::Text(_) => TMPL_SVS1,
            VarValue::Object(_) => TMPL_SVO1,
            VarValue::Resource(_) => TMPL_SVR1,
        },
        |b, node, var| {
            b.put_str(node, l::SCRIPT_VAR_TABLE_NAME, &var.name);
            match &var.value {
                VarValue::Int(v) => b.put_i32(node, l::SCRIPT_VAR_TABLE_VALUE, *v),
                VarValue::Float(v) => b.put_f32(node, l::SCRIPT_VAR_TABLE_VALUE, *v),
                VarValue::Text(v) | VarValue::Resource(v) => b.put_str(node, l::SCRIPT_VAR_TABLE_VALUE, v),
                VarValue::Object(v) => b.put_u32(node, l::SCRIPT_VAR_TABLE_VALUE, *v),
            }
        },
    );
}

pub(super) fn write_data_arrays(b: &mut Builder, n: Node, data: &DataArrays) {
    b.put_i32_list(n, l::DATAARRAY_INT, &data.ints);
    b.put_f32_list(n, l::DATAARRAY_FLOAT, &data.floats);
    b.put_truncated_u8_list(n, l::DATAARRAY_BOOL, &data.bools);
    b.put_u32_list(n, l::DATAARRAY_OID, &data.objects);
    b.put_str_list(n, l::DATAARRAY_STRING, &data.strings);
    b.put_vec3_list(n, l::DATAARRAY_VECTOR, &data.vectors);
    b.put_quat_list(n, l::DATAARRAY_QUATERNION, &data.quaternions);
}

pub(super) fn write_effects(b: &mut Builder, n: Node, effects: &[SavedEffect]) {
    let nodes = b.alloc_struct_list(n, l::EFFECT_LIST, effects.len());
    for (node, eff) in nodes.zip(effects) {
        b.put_i32(node, l::EFFECT_ID, eff.id);
        b.put_i32(node, l::EFFECT_TYPE, eff.kind);
        b.put_i32(node, l::EFFECT_DURATION_TYPE, eff.duration_type);
        b.put_i32(node, l::EFFECT_DURATION, eff.duration_ms);
        b.put_i32(node, l::EFFECT_TIME_INDEX, eff.elapsed_ms);
        b.put_i32(node, l::EFFECT_ANIMATION, eff.animation);
        b.put_i32(node, l::EFFECT_PRIORITY, eff.priority());
        b.put_u32(node, l::EFFECT_CREATOR, eff.creator);
        b.put_i32(node, l::EFFECT_ABILITY_ID, eff.ability);
        if let Some(eng) = b.inline_child(node, l::EFFECT_ENGINE_DATA) {
            write_data_arrays(b, eng, &eff.engine);
        }
        b.put_i32(node, l::EFFECT_RESOURCE2, eff.aoe_object_id.map_or(-1, |id| id as i32));
        b.put_opt_unset_i32(node, l::EFFECT_FLAGS, eff.flags);
        if let Some(d) = b.inline_child(node, l::DATAARRAY) {
            write_data_arrays(b, d, &eff.data);
        }
    }
}

fn write_command(b: &mut Builder, n: Node, cmd: &SavedCommand) {
    b.put_u8(n, l::COMMAND_COMMANDID, cmd.kind);
    b.put_bool(n, l::COMMAND_STATIC, cmd.is_static);
    if let Some(d) = b.inline_child(n, l::COMMAND_DATA) {
        write_data_arrays(b, d, &cmd.data);
    }
    b.put_bool(n, l::COMMAND_PLAYER_ISSUED, cmd.player_issued);
}

pub(super) fn write_commands(b: &mut Builder, n: Node, commands: &[SavedCommand]) {
    let nodes = b.alloc_struct_list(n, l::COMMAND_LIST, commands.len());
    for (node, cmd) in nodes.zip(commands) {
        write_command(b, node, cmd);
    }
}

pub(super) fn write_action_queue(
    b: &mut Builder,
    n: Node,
    current: Option<&SavedCommand>,
    subactions: Option<&[SavedSubaction]>,
) {
    let Some(queue) = b.inline_child(n, l::CURRENT_ACTION_QUEUE) else {
        return;
    };
    if let Some(cmd) = current
        && let Some(c) = b.alloc_ref_child(queue, l::CURRENT_COMMAND)
    {
        write_command(b, c, cmd);
    }
    if let Some(subs) = subactions {
        let nodes = b.alloc_struct_list(queue, l::SUBACTION_LIST, subs.len());
        for (node, sub) in nodes.zip(subs) {
            b.put_u32(node, l::SUBACTION_ID, sub.kind);
            b.put_bool(node, l::SUBACTION_CORE_SUBACTION, sub.flag);
            b.put_u8(node, l::SUBACTION_CORE_INTERRUPTABLE, sub.interruptable);
            b.put_i32(node, l::SUBACTION_TIME_INDEX, sub.elapsed_ms);
            b.put_i32(node, l::SUBACTION_LAST_TIME_INDEX, sub.last_ms);
            b.put_i32(node, l::SUBACTION_LENGTH, sub.length_ms);
            b.put_i32(node, l::SAVE_NAME_SUBACTION_START_TIME, sub.delay_ms);
            if let Some(d) = b.inline_child(node, l::SUBACTION_DATA) {
                write_data_arrays(b, d, &sub.data);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::save::Save;
    use crate::save::creature::SavedCreature;
    use crate::save::effect::SavedEffect;
    use crate::save::write::write_save;

    /// When an effect is written, the save shall carry `CGameEffect::GetAnimationPriority`'s answer (0x00A65380,
    /// written at CGameEffect.cpp:149) in its order: 999 for the death duration type whatever the effect stores, then
    /// 0 for a type of 12 and up with no animation, then the stored priority, 0 where it stores none.
    #[test]
    fn the_priority_written_is_the_death_then_no_animation_then_stored() {
        const DEATH: i32 = 6;
        const INSTANT: i32 = 1;
        // (type, duration type, animation, stored priority) and the priority the save shall carry.
        let cases = [
            ((1001, DEATH, 0, None), 999),
            ((1001, DEATH, 3, Some(5)), 999),
            ((8, DEATH, 0, Some(998)), 999),
            ((1002, INSTANT, 0, Some(7)), 0),
            ((12, INSTANT, 0, Some(7)), 0),
            ((1002, INSTANT, 3, Some(7)), 7),
            ((11, INSTANT, 0, Some(7)), 7),
            ((8, INSTANT, 0, Some(998)), 998),
            ((1002, INSTANT, 3, None), 0),
            ((8, INSTANT, 0, None), 0),
        ];
        let effects: Vec<SavedEffect> = cases
            .iter()
            .zip(1..)
            .map(
                |(&((kind, duration_type, animation, saved_priority), _), id)| SavedEffect {
                    id,
                    kind,
                    duration_type,
                    animation,
                    saved_priority,
                    ..Default::default()
                },
            )
            .collect();
        for (effect, (case, written)) in effects.iter().zip(cases) {
            assert_eq!(effect.priority(), written, "{case:?}");
        }
        let save = Save {
            hero: Some(SavedCreature {
                id: Some(100),
                effects,
                ..Default::default()
            }),
            ..Default::default()
        };

        let bytes = write_save(&save);
        let parsed = Save::parse(&bytes).expect("round-tripped save");
        let read = parsed.hero.expect("hero").effects;
        assert_eq!(read.len(), cases.len());
        for (effect, (case, written)) in read.iter().zip(cases) {
            assert_eq!(effect.saved_priority, Some(written), "{case:?}");
            assert_eq!(effect.priority(), written, "{case:?}");
        }
    }
}
