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
    w.script_state_mut(o).unwrap().replace_current_event(e);
}

/// The constructors that take OBJECT_SELF as their creator (`script_commands::self_creator`): EffectDamage
/// (`ScriptCommand::EFFECTDAMAGE` 0x00662870), EffectImpact (`ScriptCommand::EFFECTIMPACT` 0x00662A00) and
/// EffectModifyProperty with its hostile twin (`ScriptCommand::EffectModifyProperty` 0x00662BB0).
mod self_created;

/// `ScriptCommand::APPLYEFFECTONPARTY` (0x00672200): Engine_ApplyEffectOnParty (nDurationType, eEffect, fDuration,
/// oCreator, nAbilityId, bExcludeCreator).
mod apply_effect_on_party;

/// `ScriptCommand::EFFECTAREAOFEFFECT` (0x00662610): EffectAreaOfEffect (nId, rScript, nVfx).
mod effect_area_of_effect;

/// `ScriptCommand::SetEffectEngineValue` (0x00660650): SetEffectEngineInteger, Vector, Float and Object.
mod set_effect_engine_value;

/// `ScriptCommand::EFFECTVISUALEFFECT` (0x0065D300): ApplyEffectVisualEffect.
mod effect_visual_effect;

/// `ScriptCommand::GETCURRENTEFFECT` (0x006604D0): GetCurrentEffect.
mod get_current_effect;

/// `ScriptCommand::SETISCURRENTEFFECTVALID` (0x00660580): SetIsCurrentEffectValid.
mod set_is_current_effect_valid;

/// `ScriptCommand::GETEFFECTVALID` (0x0065D290): IsEffectValid.
mod get_effect_valid;

/// `ScriptCommand::GetEffectValue` (0x00651270): GetEffectInteger, Float, Object and String.
mod get_effect_value;

/// `ScriptCommand::SetEffectValue` (0x00651430): SetEffectInteger, Float, Object and String.
mod set_effect_value;

/// `ScriptCommand::GETLOCALEFFECT` (0x00657670).
mod get_local_effect;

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
mod set_local_effect;

/// `ScriptCommand::GetEffectProperty` (0x0065C270), the handler of the seven effect getters.
mod get_effect_property;

/// `ScriptCommand::EFFECT` (0x0065C460).
mod effect_command;

/// `ScriptCommand::SetEffectProperty` (0x0065C360), the handler of the four effect setters.
mod set_effect_property;
