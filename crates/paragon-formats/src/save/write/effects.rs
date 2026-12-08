use super::builder::{Builder, Node};
use super::templates::{TMPL_SVF1, TMPL_SVI1, TMPL_SVO1, TMPL_SVR1, TMPL_SVS1};

use crate::save::effect::{DataArrays, SavedCommand, SavedEffect, SavedSubaction};
use crate::save::labels as l;
use crate::save::variables::{Var, VarValue};

/// Unmodeled `GME1` field `SavegameEffectResource2` (16625); the engine's effect constructor defaults it to `-1`.
const EFF_RESOURCE2: u32 = 16625;

pub(super) fn write_variables(b: &mut Builder, n: Node, vars: &[Var]) {
    b.write_generic_list(
        n,
        l::VARIABLES,
        vars,
        |v| match v.value {
            VarValue::Int(_) => TMPL_SVI1,
            VarValue::Float(_) => TMPL_SVF1,
            VarValue::Text(_) => TMPL_SVS1,
            VarValue::Object(_) => TMPL_SVO1,
            VarValue::Resource(_) => TMPL_SVR1,
        },
        |b, node, var| {
            b.put_str(node, l::VAR_NAME, &var.name);
            match &var.value {
                VarValue::Int(v) => b.put_i32(node, l::VAR_VALUE, *v),
                VarValue::Float(v) => b.put_f32(node, l::VAR_VALUE, *v),
                VarValue::Text(v) | VarValue::Resource(v) => b.put_str(node, l::VAR_VALUE, v),
                VarValue::Object(v) => b.put_u32(node, l::VAR_VALUE, *v),
            }
        },
    );
}

pub(super) fn write_data_arrays(b: &mut Builder, n: Node, data: &DataArrays) {
    b.put_i32_list(n, l::ARR_INT, &data.ints);
    b.put_f32_list(n, l::ARR_FLOAT, &data.floats);
    b.put_truncated_u8_list(n, l::ARR_BOOL, &data.bools);
    b.put_u32_list(n, l::ARR_OID, &data.objects);
    b.put_str_list(n, l::ARR_STRING, &data.strings);
    b.put_vec3_list(n, l::ARR_VECTOR, &data.vectors);
    b.put_quat_list(n, l::ARR_QUATERNION, &data.quaternions);
}

pub(super) fn write_effects(b: &mut Builder, n: Node, effects: &[SavedEffect]) {
    let nodes = b.alloc_struct_list(n, l::EFFECT_LIST, effects.len());
    for (node, eff) in nodes.zip(effects) {
        b.put_i32(node, l::EFF_ID, eff.id);
        b.put_i32(node, l::EFF_TYPE, eff.kind);
        b.put_i32(node, l::EFF_DURATION_TYPE, eff.duration_type);
        b.put_i32(node, l::EFF_DURATION, eff.duration_ms);
        b.put_i32(node, l::EFF_TIME_INDEX, eff.elapsed_ms);
        b.put_i32(node, l::EFF_ANIMATION, eff.animation);
        if let Some(p) = eff.saved_priority {
            b.put_i32(node, l::EFF_PRIORITY, p);
        }
        b.put_u32(node, l::EFF_CREATOR, eff.creator);
        b.put_i32(node, l::EFF_ABILITY, eff.ability);
        if let Some(eng) = b.inline_child(node, l::EFF_ENGINE_DATA) {
            write_data_arrays(b, eng, &eff.engine);
        }
        b.put_i32(node, EFF_RESOURCE2, -1);
        b.put_opt_unset_i32(node, l::EFF_FLAGS, eff.flags);
        if let Some(d) = b.inline_child(node, l::EFF_DATAARRAY) {
            write_data_arrays(b, d, &eff.data);
        }
    }
}

fn write_command(b: &mut Builder, n: Node, cmd: &SavedCommand) {
    b.put_u8(n, l::CMD_COMMAND_ID, cmd.kind);
    b.put_bool(n, l::CMD_STATIC, cmd.is_static);
    if let Some(d) = b.inline_child(n, l::CMD_DATA) {
        write_data_arrays(b, d, &cmd.data);
    }
    b.put_bool(n, l::CMD_PLAYER_ISSUED, cmd.player_issued);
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
            b.put_u32(node, l::SUB_ID, sub.kind);
            b.put_bool(node, l::SUB_CORE, sub.flag);
            b.put_u8(node, l::SUB_INTERRUPTABLE, sub.interruptable);
            b.put_i32(node, l::SUB_TIME_INDEX, sub.elapsed_ms);
            b.put_i32(node, l::SUB_LAST_TIME_INDEX, sub.last_ms);
            b.put_i32(node, l::SUB_LENGTH, sub.length_ms);
            b.put_i32(node, l::SUB_START_TIME, sub.delay_ms);
            if let Some(d) = b.inline_child(node, l::SUB_DATA) {
                write_data_arrays(b, d, &sub.data);
            }
        }
    }
}
