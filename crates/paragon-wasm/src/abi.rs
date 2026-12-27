//! Generated Wasmtime Component Model bindings for `wit/paragon-mod.wit` and conversions
//! between WIT ABI types and Paragon / Bevy ECS types.

#![allow(clippy::all)]

wasmtime::component::bindgen!({
    path: "../../wit",
    world: "paragon-mod",
});

/// Optional `command-gate-hook` export bindings sharing `types` with [`ParagonMod`].
pub mod command_gate_abi {
    wasmtime::component::bindgen!({
        path: "../../wit",
        world: "command-gate-hook",
        with: {
            "paragon:modding/types": crate::abi::types,
        },
    });
}

/// Optional `effect-gate-hook` export bindings sharing `types` with [`ParagonMod`].
pub mod effect_gate_abi {
    wasmtime::component::bindgen!({
        path: "../../wit",
        world: "effect-gate-hook",
        with: {
            "paragon:modding/types": crate::abi::types,
        },
    });
}

pub use command_gate_abi::CommandGateHook;
pub use effect_gate_abi::EffectGateHook;
pub use exports::paragon::modding::guest;
pub use paragon::modding::{
    host_actions, host_assets, host_camera, host_combat, host_ecs, host_events, host_hooks, host_hud, host_log,
    host_options, host_remote, host_scaleform, host_schedule, host_world_draw, types,
};

use bevy_color::Color;
use paragon_core::modding::{CommandDecision, CommandSource, EffectDecision};
use paragon_math::math::Vec3;
use paragon_plugin::ModStage;
use paragon_plugin::actions::{EffectSpec, LocalVarValue};
use paragon_plugin::combat::{AbilityInfo, AttackApproach};
use paragon_plugin::gui::{ScaleformScaleMode, ScaleformValue};
use paragon_plugin::options::{
    KeyChord, ModOptionEntry, ModOptionSection, ModOptionValue, ModOptionsColumn, ModOptionsTab, parse_key_code,
};
use paragon_plugin::world_draw::GroundDecalKind;

pub(crate) fn vec3_to_wit(v: Vec3) -> types::Vec3 {
    types::Vec3 { x: v.x, y: v.y, z: v.z }
}

pub(crate) fn vec3_from_wit(v: types::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub(crate) fn color_from_wit(c: types::ColorRgba) -> Color {
    Color::srgba(c.r, c.g, c.b, c.a)
}

pub(crate) fn stage_from_wit(stage: types::ModStage) -> Option<ModStage> {
    match stage {
        types::ModStage::Startup => None,
        types::ModStage::PreInput => Some(ModStage::PreInput),
        types::ModStage::InputDispatch => Some(ModStage::InputDispatch),
        types::ModStage::PreWorldTick => Some(ModStage::PreWorldTick),
        types::ModStage::WorldTick => Some(ModStage::WorldTick),
        types::ModStage::PostWorldTick => Some(ModStage::PostWorldTick),
        types::ModStage::ModeUpdate => Some(ModStage::ModeUpdate),
        types::ModStage::FrameStep => Some(ModStage::FrameStep),
        types::ModStage::InterfaceUpdate => Some(ModStage::InterfaceUpdate),
        types::ModStage::OnSaveCapture => Some(ModStage::OnSaveCapture),
        types::ModStage::OnSaveRestore => Some(ModStage::OnSaveRestore),
    }
}

pub(crate) fn scaleform_scale_mode_from_wit(mode: types::ScaleformScaleMode) -> ScaleformScaleMode {
    match mode {
        types::ScaleformScaleMode::NoScale => ScaleformScaleMode::NoScale,
        types::ScaleformScaleMode::ShowAll => ScaleformScaleMode::ShowAll,
    }
}

pub(crate) fn scaleform_value_to_wit(val: &ScaleformValue) -> types::ScaleformValue {
    match val {
        ScaleformValue::Undefined => types::ScaleformValue::Undefined,
        ScaleformValue::Null => types::ScaleformValue::NullVal,
        ScaleformValue::Bool(b) => types::ScaleformValue::BoolVal(*b),
        ScaleformValue::Number(n) => types::ScaleformValue::Number(*n),
        ScaleformValue::String(s) => types::ScaleformValue::Str(s.clone()),
        ScaleformValue::List(items) => {
            if items.iter().all(|v| matches!(v, ScaleformValue::Number(_))) {
                types::ScaleformValue::NumList(
                    items
                        .iter()
                        .filter_map(|v| match v {
                            ScaleformValue::Number(n) => Some(*n),
                            _ => None,
                        })
                        .collect(),
                )
            } else {
                types::ScaleformValue::StrList(
                    items
                        .iter()
                        .map(|v| match v {
                            ScaleformValue::String(s) => s.clone(),
                            ScaleformValue::Number(n) => n.to_string(),
                            ScaleformValue::Bool(b) => b.to_string(),
                            _ => String::new(),
                        })
                        .collect(),
                )
            }
        }
    }
}

pub(crate) fn scaleform_value_from_wit(val: types::ScaleformValue) -> ScaleformValue {
    match val {
        types::ScaleformValue::Undefined => ScaleformValue::Undefined,
        types::ScaleformValue::NullVal => ScaleformValue::Null,
        types::ScaleformValue::BoolVal(b) => ScaleformValue::Bool(b),
        types::ScaleformValue::Number(n) => ScaleformValue::Number(n),
        types::ScaleformValue::Str(s) => ScaleformValue::String(s),
        types::ScaleformValue::StrList(xs) => {
            ScaleformValue::List(xs.into_iter().map(ScaleformValue::String).collect())
        }
        types::ScaleformValue::NumList(xs) => {
            ScaleformValue::List(xs.into_iter().map(ScaleformValue::Number).collect())
        }
    }
}

pub(crate) fn decal_kind_from_wit(kind: types::GroundDecalKind) -> GroundDecalKind {
    match kind {
        types::GroundDecalKind::TrailRing => GroundDecalKind::TrailRing,
        types::GroundDecalKind::MoveTarget => GroundDecalKind::MoveTarget,
    }
}

pub(crate) fn command_source_to_wit(source: CommandSource) -> types::CommandSource {
    match source {
        CommandSource::Player => types::CommandSource::Player,
        CommandSource::Script => types::CommandSource::Script,
        CommandSource::Engine => types::CommandSource::Engine,
    }
}

pub(crate) fn command_decision_from_wit(decision: types::CommandDecision) -> CommandDecision {
    match decision {
        types::CommandDecision::Allow => CommandDecision::Allow,
        types::CommandDecision::Block => CommandDecision::Block,
        types::CommandDecision::HoldConjure => CommandDecision::HoldConjure,
    }
}

pub(crate) fn effect_decision_from_wit(decision: types::EffectDecision) -> EffectDecision {
    match decision {
        types::EffectDecision::Allow => EffectDecision::Allow,
        types::EffectDecision::Block => EffectDecision::Block,
        types::EffectDecision::Modify(m) => EffectDecision::Modify {
            amount: m.amount,
            duration_ms: m
                .duration_secs
                .filter(|s| s.is_finite() && *s >= 0.0)
                .map(|s| (s * 1000.0).round() as i32),
        },
    }
}

pub(crate) fn local_value_from_wit(val: types::LocalValue) -> LocalVarValue {
    match val {
        types::LocalValue::IntVal(v) => LocalVarValue::Int(v),
        types::LocalValue::FloatVal(v) => LocalVarValue::Float(v),
        types::LocalValue::StrVal(v) => LocalVarValue::String(v),
        types::LocalValue::ObjVal(v) => LocalVarValue::Object(v),
    }
}

pub(crate) fn effect_spec_from_wit(spec: types::EffectSpec) -> EffectSpec {
    EffectSpec {
        target: spec.target,
        creator: spec.creator,
        effect_type: spec.effect_type,
        duration_type: spec.duration_type,
        duration_secs: spec.duration_secs,
        ability_id: spec.ability_id,
        ints: spec.ints,
        floats: spec.floats,
        strings: spec.strings,
    }
}

pub(crate) fn ability_info_to_wit(info: &AbilityInfo) -> types::AbilityInfo {
    types::AbilityInfo {
        id: info.id,
        name: info.name.clone(),
        ability_type: info.ability_type,
        use_type: info.use_type,
        is_sustained: info.is_sustained,
        is_modal_active: info.is_modal_active,
        conjure_anim: info.conjure_anim,
        conjure_loops: info.conjure_loops,
        ability_flags: info.flags,
    }
}

pub(crate) fn attack_approach_to_wit(approach: AttackApproach) -> types::AttackApproach {
    types::AttackApproach {
        ranged: approach.ranged,
        in_reach: approach.in_reach,
        line_of_sight: approach.line_of_sight,
        strike_distance: approach.strike_distance,
        straight_distance: approach.straight_distance,
        walk_needed: approach.walk_needed,
    }
}

pub(crate) fn option_section_from_wit(mod_id: &str, section: types::OptionSection) -> ModOptionSection {
    let tab = match section.tab {
        types::OptionsTab::Game => ModOptionsTab::Game,
        types::OptionsTab::Video => ModOptionsTab::Video,
        types::OptionsTab::Paragon => ModOptionsTab::Paragon,
    };
    let column = section.column.map(|c| match c {
        types::OptionsColumn::Left => ModOptionsColumn::Left,
        types::OptionsColumn::Right => ModOptionsColumn::Right,
    });
    let entries = section
        .entries
        .into_iter()
        .map(|entry| {
            let value = match entry.value {
                types::OptionValue::Toggle(v) => ModOptionValue::Toggle(v),
                types::OptionValue::Choice(choice) => ModOptionValue::Choice {
                    selected: choice.selected as usize,
                    labels: choice.labels,
                },
                types::OptionValue::Keybind(chord) => {
                    let key = if chord.key.trim().is_empty() || chord.key.eq_ignore_ascii_case("none") {
                        None
                    } else {
                        parse_key_code(&chord.key)
                    };
                    ModOptionValue::Keybind(KeyChord {
                        key,
                        ctrl: chord.ctrl,
                        alt: chord.alt,
                        shift: chord.shift,
                    })
                }
            };
            ModOptionEntry {
                key: entry.key,
                label: entry.label,
                description: entry.description,
                default_value: value.clone(),
                value,
                dropdown: entry.dropdown,
                out_of_combat_only: entry.out_of_combat_only,
                keymap: entry.keymap,
            }
        })
        .collect();
    ModOptionSection {
        mod_id: mod_id.to_owned(),
        title: section.title,
        tab,
        column,
        entries,
    }
}
