//! The totals a holder's effects give it.
//!
//! Three numbers on an object exist only as the total of the effects it holds:
//! - how fast a creature moves: the product of the multipliers of its movement rate effects (a haste, a slow);
//! - how solid an object is drawn: the product of the multipliers of its alpha effects (a fade);
//! - what a creature's sustained abilities cost it: the sum of the costs of its upkeep effects.
//!
//! No effect writes its number alone. Whenever an effect of one of these kinds is applied or removed, the total is
//! worked out again over every effect of the kind the holder lists and stored on the holder, where movement, the draw
//! and the character's numbers read it. This module holds nothing itself: the effects are the holder's list, the totals
//! fields of the holder.
//!
//! What happens, in order ([`recompute`], called by an effect's apply and by its removal):
//! 1. the effect's type says which total it belongs to ([`Total::of`]); an effect of any other type changes none;
//! 2. the total starts from the changed effect's own share when it is being applied, and from nothing (1 for a product,
//!    0 for a sum) when it is being removed;
//! 3. every other effect of the kind the holder lists adds its share. "Other" is by id: the changed effect is often
//!    listed already (it is removed while listed; it is applied again when its holder is resumed), and must not count
//!    twice or count after its removal;
//! 4. the total is stored on the holder ([`Total`] says where, and who reads it).
//!
//! The exe has no such function: it has a handler a type and a direction, and the upkeep sum written out twice inside
//! the manager's apply and remove. [`recompute`] stands for `EffectsManager::ApplyMovementRate` 0x007A0610,
//! `RemoveMovementRate` 0x007A0690, `ApplyAlpha` 0x007A06F0, `RemoveAlpha` 0x0079FA30, their shared
//! `GetEffectFloatProduct` 0x0079F910, and the upkeep sums of `ApplyEffect` (0x007A1114 to 0x007A11C9) and
//! `RemoveEffect` (0x007A09B2 to 0x007A0A63).

use super::{EffectData, TYPE_UPKEEP};
use crate::world::World;

/// script.ldf's `EFFECT_TYPE_MOVEMENT_RATE`: a multiplier on how fast its holder moves.
pub(super) const TYPE_MOVEMENT_RATE: i32 = 9;
/// script.ldf's `EFFECT_TYPE_ALPHA`: a multiplier on how solid its holder is drawn.
pub(super) const TYPE_ALPHA: i32 = 10;
/// script.ldf's `EFFECT_TYPE_MOVEMENT_RATE_DEBUFF`: a second type of movement rate effect, with the same handlers; the
/// two types' multipliers make one product.
pub(super) const TYPE_MOVEMENT_RATE_DEBUFF: i32 = 11;

/// A number a holder has as the total of its effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Total {
    /// A creature's movement speed multiplier, the product over its valid effects of types 9 and 11. Stored as
    /// `speed_multiplier` on a creature (the holder's slot 0x58, `CCCreature::SetMovementSpeedMultiplier` 0x006A3700),
    /// which the movement controller multiplies into the speed it wants (`MovementController::GetSpeed` 0x00A63120). An
    /// object that is no creature has nowhere to keep it (the base class's empty slot, 0x00455850), and nothing is
    /// stored.
    MovementRate,
    /// An object's fade, the product over its valid effects of type 10. Stored as `fade_scale` on any object (the
    /// holder's slot 0x5C, `CCObject::SetFadeScale` 0x00699F60), which the draw multiplies the object's alpha by.
    Fade,
    /// A creature's upkeep cost, the sum over its effects of type 1016. Stored as `ability_upkeep_cost` (the holder's
    /// slot 0x80), which the character's numbers and the interface read.
    UpkeepCost,
}

impl Total {
    /// The total an effect of this type has a share in, if any.
    pub(super) fn of(effect_type: i32) -> Option<Total> {
        match effect_type {
            TYPE_MOVEMENT_RATE | TYPE_MOVEMENT_RATE_DEBUFF => Some(Total::MovementRate),
            TYPE_ALPHA => Some(Total::Fade),
            TYPE_UPKEEP => Some(Total::UpkeepCost),
            _ => None,
        }
    }
}

/// What has just happened to the effect a total is recomputed for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Change {
    /// It is being applied, for the first time or again: its own share counts.
    Applied,
    /// It is being removed, and may still be listed: its share is left out.
    Removed,
}

/// Works out again, and stores on `holder`, the total that `changed` has a share in; nothing for an effect with none,
/// or a holder that is gone. See the module's head for the order.
pub(super) fn recompute(world: &mut World, holder: u32, changed: &EffectData, change: Change) {
    let Some(total) = Total::of(changed.kind) else { return };
    let Some(listed) = world.effects(holder) else { return };
    let applied = change == Change::Applied;
    let others = || listed.with_invalid().iter().filter(|e| e.id != changed.id);
    match total {
        Total::MovementRate => {
            let own = if applied { multiplier(changed) } else { 1.0 };
            // The rate effects' multipliers first, then the debuffs', as the exe's two calls go (the type 9 pushed for
            // the call at 0x007A0648, the type 11 for the one at 0x007A0662).
            let rates = product(others(), TYPE_MOVEMENT_RATE, own);
            let rate = product(others(), TYPE_MOVEMENT_RATE_DEBUFF, rates);
            if let Some(c) = world.creature_mut(holder) {
                c.speed_multiplier = Some(rate);
            }
        }
        Total::Fade => {
            let own = if applied { multiplier(changed) } else { 1.0 };
            let fade = product(others(), TYPE_ALPHA, own);
            if let Some(model) = world.model_state_mut(holder) {
                model.fade_scale = fade;
            }
        }
        Total::UpkeepCost => {
            // Unlike the products, the sum asks no validity (the exe's loops at 0x007A1120 and 0x007A09B2 test the type
            // and the id alone): an upkeep effect that has ended still costs until its holder's update drops it.
            // The sum is handed to the holder's slot +0x80, a creature's `SEffectsHolder_SetAbilityUpkeepCost`
            // (`EffectsManager::ApplyEffect` 0x007A0E30): only a creature keeps it.
            // The apply's sum starts from the applied effect's own cost and adds the listed ones in list order, a
            // float at each step (`FADD dword; FSTP dword` at 0x007A11A8); the removal's starts from nothing.
            let own = if applied { upkeep_cost(changed) } else { 0.0 };
            let sum = others()
                .filter(|e| e.kind == TYPE_UPKEEP)
                .map(upkeep_cost)
                .fold(own, |sum, cost| cost + sum);
            if let Some(c) = world.creature_mut(holder) {
                c.ability_upkeep_cost = sum;
            }
        }
    }
}

/// `from` times the multiplier of each valid effect of `effect_type` among `effects`, in list order
/// (`EffectsManager::GetEffectFloatProduct` 0x0079F910, whose matchers are the type, a clear invalid word and not the
/// changed effect's id). The exe's function leaves no effect out when it is handed the id -1; each of its four callers
/// hands it the changed effect's own id, and no effect has the id -1 (the game's counter passes over it), so that
/// branch has no counterpart here.
fn product<'a>(effects: impl Iterator<Item = &'a EffectData>, effect_type: i32, from: f32) -> f32 {
    effects
        .filter(|e| e.kind == effect_type && !e.invalid)
        .fold(from, |product, e| product * multiplier(e))
}

/// The multiplier a movement rate or alpha effect carries: its engine float 1 (`CDataArrays::GetFloat(1)` of the
/// effect's engine arguments, +0x54, read at 0x0079F9F3). An effect made without one multiplies by 0: the exe reads 0.0
/// for a float that was never set (0x00A5A279), so such a creature stands still and such an object is not drawn.
fn multiplier(e: &EffectData) -> f32 {
    e.engine.floats().get(1).copied().unwrap_or(0.0)
}

/// What an upkeep effect costs: its script float 0, which the ability's script gives it; 0 where it gave none.
fn upkeep_cost(e: &EffectData) -> f32 {
    e.script.floats().first().copied().unwrap_or(0.0)
}
