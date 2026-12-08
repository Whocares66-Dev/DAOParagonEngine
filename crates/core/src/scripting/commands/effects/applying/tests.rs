/// `ScriptCommand::ApplyOrRemoveEffectModifyProperty` (0x0066B3C0): ApplyEffectModifyProperty and
/// RemoveEffectModifyProperty (eEffect), on OBJECT_SELF.
mod apply_or_remove_effect_modify_property;

/// `ScriptCommand::SIGNALDAMAGE` (0x00662310): SignalDamage (oDamager, oTarget).
mod signal_damage;

/// `CGameEffect::Prepare` (0x0065C760), as the `Engine_Apply*` commands run it.
mod prepare;

/// `ScriptCommand::APPLYEFFECTONOBJECT` (0x0065CA20): Engine_ApplyEffectOnObject.
mod apply_effect_on_object;

/// `ScriptCommand::APPLYEFFECTATLOCATION` (0x0065C830): Engine_ApplyEffectAtLocation.
mod apply_effect_at_location;

mod remove_effects_by_parameters;

mod remove_all_effects;

mod get_effects_or_has_effects;

mod get_effects_by_creator;

mod remove_effect;

mod remove_effects_by_creator;
