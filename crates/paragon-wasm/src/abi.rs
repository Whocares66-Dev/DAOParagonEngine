//! Generated Wasmtime Component Model bindings for `wit/paragon-mod.wit` and conversions
//! between WIT ABI types and Paragon / Bevy ECS types.

#![allow(clippy::all)]

wasmtime::component::bindgen!({
    path: "../../wit",
    world: "paragon-mod",
});

pub use exports::paragon::modding::guest;
pub use paragon::modding::{
    host_actions, host_assets, host_camera, host_ecs, host_events, host_hud, host_log, host_options, host_remote,
    host_scaleform, host_schedule, host_world_draw, types,
};

use bevy_color::Color;
use paragon_math::math::Vec3;
use paragon_plugin::ModStage;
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
