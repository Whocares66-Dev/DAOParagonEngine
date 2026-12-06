//! What a modify-property effect does to its creature: the changes it names made to (or, at its removal, taken from)
//! the creature's property modifiers. The rule is the creature's properties' and the items'
//! (`ApplyOrRemoveEffectModifyProperty` 0x0066B3C0); the area hands it the effect.

use super::EffectData;
use crate::game::Game;
use crate::scripting::delivery::through_functions;

/// effect_modify_property_h's `EFFECT_MODIFY_PROPERTY_ATTRIBUTE_ALL`: the six attributes, 1 to 6.
pub(crate) const ALL_ATTRIBUTES: i32 = -1000;

/// script.ldf's `PROPERTY_VALUE_TOTAL`, `PROPERTY_VALUE_BASE` and `PROPERTY_VALUE_MODIFIER`.
#[cfg(test)]
pub(crate) const VALUE_TOTAL: crate::world::properties::PropertyValue = crate::world::properties::TOTAL;
#[cfg(test)]
pub(crate) const VALUE_BASE: crate::world::properties::PropertyValue = crate::world::properties::BASE;
pub(crate) const VALUE_MODIFIER: crate::world::properties::PropertyValue = crate::world::properties::MODIFIER;

/// A modify property effect's changes made to (or, `sign` -1, taken from) a creature's
/// property modifiers, as the exe's ApplyEffectModifyProperty does: the first pair always,
/// the second and third while their property is not 0; -1000 for all six attributes. The
/// totals follow, worked out on each read (properties.rs). Each add is `CCCreatureStats::AddModifier` (0x0071B2D0)
/// with its flag 1 (`PUSH 0x1` at 0x0066B4F0 and before every other call in `ApplyOrRemoveEffectModifyProperty`
/// 0x0066B3C0), so a health modifier that takes the creature to 0 applies its death effect as a script's write does.
pub(crate) fn modify_properties(game: &mut Game<'_>, object: u32, e: &EffectData, sign: f32) {
    for slot in 0..3 {
        let property = e.script.ints().get(slot).copied().unwrap_or(0);
        if slot > 0 && property == 0 {
            break;
        }
        let change = sign * e.script.floats().get(slot).copied().unwrap_or(0.0);
        let properties: Vec<i32> = if property == ALL_ATTRIBUTES {
            (1..=6).collect()
        } else {
            vec![property]
        };
        for p in properties {
            through_functions(game, |f| {
                crate::world::creature::life::update_property_flagged(
                    &mut f.game,
                    object,
                    p,
                    VALUE_MODIFIER,
                    change,
                    true,
                )
            });
        }
    }
}
