//! Generated `wit-bindgen` guest bridge active on `wasm32` targets.

#![allow(clippy::all)]

wit_bindgen::generate!({
    path: "../../wit",
    world: "paragon-mod",
    pub_export_macro: true,
    export_macro_name: "export_wit_guest",
});

/// Composable hook world bindings for mods that also export optional `paragon:modding/command-gate-guest`.
pub mod command_gate_world {
    wit_bindgen::generate!({
        path: "../../wit",
        world: "command-gate-hook",
        pub_export_macro: true,
        export_macro_name: "export_wit_command_gate",
        with: {
            "paragon:modding/types@0.1.0": crate::wit_bridge::wit_types,
        },
    });
}

/// Composable hook world bindings for mods that also export optional `paragon:modding/effect-gate-guest`.
pub mod effect_gate_world {
    wit_bindgen::generate!({
        path: "../../wit",
        world: "effect-gate-hook",
        pub_export_macro: true,
        export_macro_name: "export_wit_effect_gate",
        with: {
            "paragon:modding/types@0.1.0": crate::wit_bridge::wit_types,
        },
    });
}

pub use command_gate_world::exports::paragon::modding::command_gate_guest::Guest as WitCommandGateGuest;
pub use effect_gate_world::exports::paragon::modding::effect_gate_guest::Guest as WitEffectGateGuest;
pub use exports::paragon::modding::guest::Guest as WitGuest;
pub use paragon::modding::{
    host_actions, host_assets, host_camera, host_combat, host_ecs, host_events, host_hooks, host_hud, host_log,
    host_options, host_remote, host_scaleform, host_schedule, host_world_draw, types as wit_types,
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
        (C::SHARED_STATE, W::SHARED_STATE),
        (C::COMBAT_QUERY, W::COMBAT_QUERY),
        (C::HOOKS, W::HOOKS),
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

pub fn command_source_from_wit(src: wit_types::CommandSource) -> CommandSource {
    match src {
        wit_types::CommandSource::Player => CommandSource::Player,
        wit_types::CommandSource::Script => CommandSource::Script,
        wit_types::CommandSource::Engine => CommandSource::Engine,
    }
}

pub fn command_decision_to_wit(dec: CommandDecision) -> wit_types::CommandDecision {
    match dec {
        CommandDecision::Allow => wit_types::CommandDecision::Allow,
        CommandDecision::Block => wit_types::CommandDecision::Block,
        CommandDecision::HoldConjure => wit_types::CommandDecision::HoldConjure,
    }
}

pub fn ability_info_from_wit(info: wit_types::AbilityInfo) -> AbilityInfo {
    AbilityInfo {
        id: info.id,
        name: info.name,
        ability_type: info.ability_type,
        use_type: info.use_type,
        is_sustained: info.is_sustained,
        is_modal_active: info.is_modal_active,
        conjure_anim: info.conjure_anim,
        conjure_loops: info.conjure_loops,
        flags: info.ability_flags,
    }
}

pub(crate) fn property_values_from_wit(v: wit_types::PropertyValues) -> PropertyValues {
    PropertyValues {
        base: v.base,
        modifier: v.modifier,
        total: v.total,
        current: v.current,
    }
}

pub(crate) fn attack_approach_from_wit(a: wit_types::AttackApproach) -> AttackApproach {
    AttackApproach {
        ranged: a.ranged,
        in_reach: a.in_reach,
        line_of_sight: a.line_of_sight,
        strike_distance: a.strike_distance,
        straight_distance: a.straight_distance,
        walk_needed: a.walk_needed,
    }
}

pub(crate) fn path_result_from_wit(p: wit_types::PathResult) -> PathResult {
    PathResult {
        reachable: p.reachable,
        waypoints: p.waypoints.into_iter().map(vec3_from_wit).collect(),
        length: p.length,
    }
}

pub fn command_gate_request_from_wit(req: wit_types::CommandGateRequest) -> CommandGateRequest {
    CommandGateRequest {
        object: req.object,
        command_kind: req.command_kind,
        source: command_source_from_wit(req.source),
        ability: req.ability.map(ability_info_from_wit),
        ranged: req.ranged,
        target: req.target,
        target_location: req.target_location.map(vec3_from_wit),
        wait_seconds: req.wait_seconds,
        approach: req.approach.map(attack_approach_from_wit),
    }
}

pub fn effect_gate_request_from_wit(req: wit_types::EffectGateRequest) -> EffectGateRequest {
    EffectGateRequest {
        holder: req.holder,
        creator: req.creator,
        effect_type: req.effect_type,
        duration_type: req.duration_type,
        duration_secs: req.duration_secs,
        ability_id: req.ability_id,
        amount: req.amount,
        param_int: req.param_int,
    }
}

pub fn effect_decision_to_wit(dec: EffectDecision) -> wit_types::EffectDecision {
    match dec {
        EffectDecision::Allow => wit_types::EffectDecision::Allow,
        EffectDecision::Block => wit_types::EffectDecision::Block,
        EffectDecision::Modify { amount, duration_secs } => {
            wit_types::EffectDecision::Modify(wit_types::EffectModification { amount, duration_secs })
        }
    }
}

pub(crate) fn active_step_timing_from_wit(t: wit_types::ActiveStepTiming) -> ActiveStepTiming {
    ActiveStepTiming {
        step_kind: t.step_kind,
        spent_ms: t.spent_ms,
        length_ms: t.length_ms,
        uninterruptible: t.uninterruptible,
    }
}

pub(crate) fn local_value_to_wit(val: LocalValue) -> wit_types::LocalValue {
    match val {
        LocalValue::Int(v) => wit_types::LocalValue::IntVal(v),
        LocalValue::Float(v) => wit_types::LocalValue::FloatVal(v),
        LocalValue::String(v) => wit_types::LocalValue::StrVal(v),
        LocalValue::Object(v) => wit_types::LocalValue::ObjVal(v),
    }
}

pub(crate) fn effect_spec_to_wit(spec: EffectSpec) -> wit_types::EffectSpec {
    wit_types::EffectSpec {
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
