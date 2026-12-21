//! Generated `wit-bindgen` guest bridge active on `wasm32` targets.

#![allow(clippy::all)]

wit_bindgen::generate!({
    path: "../../wit",
    world: "paragon-mod",
    pub_export_macro: true,
    export_macro_name: "export_wit_guest",
});

pub use exports::paragon::modding::guest::Guest as WitGuest;
pub use paragon::modding::{
    host_actions, host_assets, host_camera, host_ecs, host_events, host_hud, host_log, host_options, host_remote,
    host_scaleform, host_schedule, host_world_draw, types as wit_types,
};

use crate::types::*;

pub(crate) fn vec3_to_wit(v: Vec3) -> wit_types::Vec3 {
    wit_types::Vec3 { x: v.x, y: v.y, z: v.z }
}

pub(crate) fn vec3_from_wit(v: wit_types::Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub(crate) fn color_to_wit(c: ColorRgba) -> wit_types::ColorRgba {
    wit_types::ColorRgba {
        r: c.r,
        g: c.g,
        b: c.b,
        a: c.a,
    }
}

pub(crate) fn stage_to_wit(stage: ModStage) -> wit_types::ModStage {
    match stage {
        ModStage::Startup => wit_types::ModStage::Startup,
        ModStage::PreInput => wit_types::ModStage::PreInput,
        ModStage::InputDispatch => wit_types::ModStage::InputDispatch,
        ModStage::PreWorldTick => wit_types::ModStage::PreWorldTick,
        ModStage::WorldTick => wit_types::ModStage::WorldTick,
        ModStage::PostWorldTick => wit_types::ModStage::PostWorldTick,
        ModStage::ModeUpdate => wit_types::ModStage::ModeUpdate,
        ModStage::FrameStep => wit_types::ModStage::FrameStep,
        ModStage::InterfaceUpdate => wit_types::ModStage::InterfaceUpdate,
        ModStage::OnSaveCapture => wit_types::ModStage::OnSaveCapture,
        ModStage::OnSaveRestore => wit_types::ModStage::OnSaveRestore,
    }
}

pub(crate) fn log_level_to_wit(level: LogLevel) -> wit_types::LogLevel {
    match level {
        LogLevel::Trace => wit_types::LogLevel::Trace,
        LogLevel::Debug => wit_types::LogLevel::Debug,
        LogLevel::Info => wit_types::LogLevel::Info,
        LogLevel::Warn => wit_types::LogLevel::Warn,
        LogLevel::Error => wit_types::LogLevel::Error,
    }
}

pub(crate) fn scale_mode_to_wit(mode: ScaleformScaleMode) -> wit_types::ScaleformScaleMode {
    match mode {
        ScaleformScaleMode::NoScale => wit_types::ScaleformScaleMode::NoScale,
        ScaleformScaleMode::ShowAll => wit_types::ScaleformScaleMode::ShowAll,
    }
}

pub fn scaleform_value_to_wit(val: ScaleformValue) -> wit_types::ScaleformValue {
    match val {
        ScaleformValue::Undefined => wit_types::ScaleformValue::Undefined,
        ScaleformValue::Null => wit_types::ScaleformValue::NullVal,
        ScaleformValue::Bool(b) => wit_types::ScaleformValue::BoolVal(b),
        ScaleformValue::Number(n) => wit_types::ScaleformValue::Number(n),
        ScaleformValue::String(s) => wit_types::ScaleformValue::Str(s),
        ScaleformValue::StrList(xs) => wit_types::ScaleformValue::StrList(xs),
        ScaleformValue::NumList(xs) => wit_types::ScaleformValue::NumList(xs),
    }
}

pub fn scaleform_value_from_wit(val: wit_types::ScaleformValue) -> ScaleformValue {
    match val {
        wit_types::ScaleformValue::Undefined => ScaleformValue::Undefined,
        wit_types::ScaleformValue::NullVal => ScaleformValue::Null,
        wit_types::ScaleformValue::BoolVal(b) => ScaleformValue::Bool(b),
        wit_types::ScaleformValue::Number(n) => ScaleformValue::Number(n),
        wit_types::ScaleformValue::Str(s) => ScaleformValue::String(s),
        wit_types::ScaleformValue::StrList(xs) => ScaleformValue::StrList(xs),
        wit_types::ScaleformValue::NumList(xs) => ScaleformValue::NumList(xs),
    }
}

pub(crate) fn condition_to_wit(c: SystemRunCondition) -> wit_types::SystemRunCondition {
    let mut out = wit_types::SystemRunCondition::empty();
    if (c.0 & SystemRunCondition::ALWAYS.0) != 0 {
        out |= wit_types::SystemRunCondition::ALWAYS;
    }
    if (c.0 & SystemRunCondition::EXPLORE_OR_COMBAT.0) != 0 {
        out |= wit_types::SystemRunCondition::EXPLORE_OR_COMBAT;
    }
    if (c.0 & SystemRunCondition::ON_SAVE_CAPTURE.0) != 0 {
        out |= wit_types::SystemRunCondition::ON_SAVE_CAPTURE;
    }
    if (c.0 & SystemRunCondition::ON_SAVE_RESTORE.0) != 0 {
        out |= wit_types::SystemRunCondition::ON_SAVE_RESTORE;
    }
    out
}

pub(crate) fn capabilities_to_wit(c: CapabilityFlags) -> wit_types::CapabilityFlags {
    use CapabilityFlags as C;
    use wit_types::CapabilityFlags as W;
    let mut out = W::empty();
    let pairs = [
        (C::INPUT, W::INPUT),
        (C::OBJECTS, W::OBJECTS),
        (C::TABLES, W::TABLES),
        (C::EVENTS, W::EVENTS),
        (C::CAMERA_DIRECTOR, W::CAMERA_DIRECTOR),
        (C::HUD, W::HUD),
        (C::ACTIONS, W::ACTIONS),
        (C::OPTIONS_READ, W::OPTIONS_READ),
        (C::OPTIONS_WRITE, W::OPTIONS_WRITE),
        (C::SCALEFORM, W::SCALEFORM),
        (C::WORLD_DRAW, W::WORLD_DRAW),
        (C::COMMANDS, W::COMMANDS),
    ];
    for (sdk, wit) in pairs {
        if (c.0 & sdk.0) != 0 {
            out |= wit;
        }
    }
    out
}

pub(crate) fn decal_kind_to_wit(k: GroundDecalKind) -> wit_types::GroundDecalKind {
    match k {
        GroundDecalKind::TrailRing => wit_types::GroundDecalKind::TrailRing,
        GroundDecalKind::MoveTarget => wit_types::GroundDecalKind::MoveTarget,
    }
}

pub(crate) fn option_section_to_wit(sec: OptionSection) -> wit_types::OptionSection {
    wit_types::OptionSection {
        title: sec.title,
        tab: match sec.tab {
            OptionsTab::Game => wit_types::OptionsTab::Game,
            OptionsTab::Video => wit_types::OptionsTab::Video,
            OptionsTab::Paragon => wit_types::OptionsTab::Paragon,
        },
        column: sec.column.map(|c| match c {
            OptionsColumn::Left => wit_types::OptionsColumn::Left,
            OptionsColumn::Right => wit_types::OptionsColumn::Right,
        }),
        entries: sec
            .entries
            .into_iter()
            .map(|e| wit_types::OptionEntry {
                key: e.key,
                label: e.label,
                description: e.description,
                value: match e.value {
                    OptionValue::Toggle(b) => wit_types::OptionValue::Toggle(b),
                    OptionValue::Choice { selected, labels } => {
                        wit_types::OptionValue::Choice(wit_types::ChoiceValue { selected, labels })
                    }
                    OptionValue::Keybind(k) => wit_types::OptionValue::Keybind(wit_types::KeyChord {
                        key: k.key,
                        ctrl: k.ctrl,
                        alt: k.alt,
                        shift: k.shift,
                    }),
                },
                dropdown: e.dropdown,
                out_of_combat_only: e.out_of_combat_only,
                keymap: e.keymap,
            })
            .collect(),
    }
}
