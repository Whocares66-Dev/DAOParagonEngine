//! The totals a holder's effects give it.
//!
//! Three numbers on an object exist only as the total of the effects it holds:
//! - how fast a creature moves: the product of the multipliers of its movement rate effects (a haste, a slow);
//! - how solid an object is drawn: the product of the multipliers of its alpha effects (a fade);
//! - what a creature's sustained abilities cost it: the sum of the costs of its upkeep effects.
//!
//! No effect writes its number alone. Whenever an effect of one of these kinds is applied or removed, the total is worked
//! out again over every effect of the kind the holder lists and stored on the holder, where movement, the draw and the
//! character's numbers read it. This module holds nothing itself: the effects are the holder's list, the totals fields of
//! the holder.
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
//! `GetEffectFloatProduct` 0x0079F910, and the upkeep sums of `ApplyEffect` (0x007A1114 to 0x007A11C9) and `RemoveEffect`
//! (0x007A09B2 to 0x007A0A63).

use super::{EffectData, TYPE_UPKEEP};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// script.ldf's `EFFECT_TYPE_MOVEMENT_RATE`: a multiplier on how fast its holder moves.
pub(super) const TYPE_MOVEMENT_RATE: i32 = 9;
/// script.ldf's `EFFECT_TYPE_ALPHA`: a multiplier on how solid its holder is drawn.
pub(super) const TYPE_ALPHA: i32 = 10;
/// script.ldf's `EFFECT_TYPE_MOVEMENT_RATE_DEBUFF`: a second type of movement rate effect, with the same handlers; the two
/// types' multipliers make one product.
pub(super) const TYPE_MOVEMENT_RATE_DEBUFF: i32 = 11;

/// A number a holder has as the total of its effects.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Total {
    /// A creature's movement speed multiplier, the product over its valid effects of types 9 and 11. Stored as
    /// `speed_multiplier` on a creature (the holder's slot 0x58, `CCCreature::SetMovementSpeedMultiplier` 0x006A3700),
    /// which the movement controller multiplies into the speed it wants (`MovementController::GetSpeed` 0x00A63120). An
    /// object that is no creature has nowhere to keep it (the base class's empty slot, 0x00455850), and nothing is stored.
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

/// Works out again, and stores on `holder`, the total that `changed` has a share in; nothing for an effect with none, or
/// a holder that is gone. See the module's head for the order.
pub(super) fn recompute(world: &mut World, holder: u32, changed: &EffectData, change: Change) {
    let Some(total) = Total::of(changed.kind) else { return };
    let Some(object) = world.get_mut(holder) else { return };
    let applied = change == Change::Applied;
    let others = || object.effects.with_invalid().iter().filter(|e| e.id != changed.id);
    match total {
        Total::MovementRate => {
            let own = if applied { multiplier(changed) } else { 1.0 };
            // The rate effects' multipliers first, then the debuffs', as the exe's two calls go (the type 9 pushed for the call at 0x007A0648, the type 11 for the one at 0x007A0662).
            let rates = product(others(), TYPE_MOVEMENT_RATE, own);
            let rate = product(others(), TYPE_MOVEMENT_RATE_DEBUFF, rates);
            if object.kind == ObjectType::Creature {
                object.creature.speed_multiplier = Some(rate);
            }
        }
        Total::Fade => {
            let own = if applied { multiplier(changed) } else { 1.0 };
            object.fade_scale = product(others(), TYPE_ALPHA, own);
        }
        Total::UpkeepCost => {
            // Unlike the products, the sum asks no validity (the exe's loops at 0x007A1120 and 0x007A09B2 test the type
            // and the id alone): an upkeep effect that has ended still costs until its holder's update drops it.
            let listed: f32 = others().filter(|e| e.kind == TYPE_UPKEEP).map(upkeep_cost).sum();
            object.creature.ability_upkeep_cost = if applied { upkeep_cost(changed) + listed } else { listed };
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
    e.engine.floats.get(1).copied().unwrap_or(0.0)
}

/// What an upkeep effect costs: its script float 0, which the ability's script gives it; 0 where it gave none.
fn upkeep_cost(e: &EffectData) -> f32 {
    e.script.floats.first().copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::test_support::world;

    /// The three totals as a holder has them.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Totals {
        speed: Option<f32>,
        fade: f32,
        upkeep: f32,
    }

    /// What every case's holder starts with: values no total works out to, so a total that was not stored shows.
    const UNTOUCHED: Totals = Totals {
        speed: None,
        fade: 0.1,
        upkeep: 7.0,
    };

    /// An effect of a type, valid, its multiplier `share` (for an upkeep effect, its cost).
    fn effect(id: i32, effect_type: i32, share: f32) -> EffectData {
        let mut e = EffectData {
            id,
            kind: effect_type,
            ..EffectData::default()
        };
        if effect_type == TYPE_UPKEEP {
            e.script.floats = vec![share];
        } else {
            e.engine.floats = vec![0.0, share];
        }
        e
    }

    /// The same, ended and still listed.
    fn ended(id: i32, effect_type: i32, share: f32) -> EffectData {
        EffectData {
            invalid: true,
            ..effect(id, effect_type, share)
        }
    }

    /// An effect whose engine floats are exactly `floats`: one made without a multiplier.
    fn with_engine_floats(id: i32, effect_type: i32, floats: &[f32]) -> EffectData {
        let mut e = effect(id, effect_type, 0.0);
        e.engine.floats = floats.to_vec();
        e
    }

    /// An effect type with no total (a scripted damage over time).
    const TYPE_WITHOUT_TOTAL: i32 = 1014;

    /// Each case: a holder of a kind listing some effects, one effect applied or removed, and the totals the holder has
    /// after. The holder's list itself is never changed by a recompute.
    #[test]
    fn a_holders_totals_after_an_effect_is_applied_or_removed() {
        use Change::{Applied, Removed};
        use ObjectType::{Creature, Placeable};
        let cases: Vec<(&str, ObjectType, Vec<EffectData>, EffectData, Change, Totals)> = vec![
            // The fade.
            (
                "an alpha effect applied again is counted once, and ended alphas and other types add nothing to the fade",
                Creature,
                vec![
                    effect(1, TYPE_ALPHA, 0.5),
                    ended(2, TYPE_ALPHA, 0.25),
                    effect(3, TYPE_MOVEMENT_RATE, 0.25),
                    effect(4, TYPE_MOVEMENT_RATE_DEBUFF, 0.25),
                ],
                effect(1, TYPE_ALPHA, 0.5),
                Applied,
                Totals { fade: 0.5, ..UNTOUCHED },
            ),
            (
                "an alpha effect made with no engine floats fades its holder out, whatever the others carry",
                Creature,
                vec![effect(1, TYPE_ALPHA, 0.5)],
                with_engine_floats(2, TYPE_ALPHA, &[]),
                Applied,
                Totals { fade: 0.0, ..UNTOUCHED },
            ),
            (
                "an alpha effect with engine float 0 alone has no multiplier either",
                Creature,
                vec![effect(1, TYPE_ALPHA, 0.5)],
                with_engine_floats(2, TYPE_ALPHA, &[0.5]),
                Applied,
                Totals { fade: 0.0, ..UNTOUCHED },
            ),
            (
                "a placeable fades as a creature does",
                Placeable,
                vec![],
                effect(1, TYPE_ALPHA, 0.5),
                Applied,
                Totals { fade: 0.5, ..UNTOUCHED },
            ),
            (
                "an alpha's removal leaves the fade of the others, and the movement rate alone",
                Creature,
                vec![effect(1, TYPE_ALPHA, 0.5), effect(2, TYPE_MOVEMENT_RATE, 0.75)],
                effect(1, TYPE_ALPHA, 0.5),
                Removed,
                Totals { fade: 1.0, ..UNTOUCHED },
            ),
            // The movement rate.
            (
                "a movement rate effect applied again is counted once, and ended rates and debuffs add nothing",
                Creature,
                vec![
                    effect(1, TYPE_MOVEMENT_RATE, 0.5),
                    ended(2, TYPE_MOVEMENT_RATE, 0.25),
                    ended(3, TYPE_MOVEMENT_RATE_DEBUFF, 0.25),
                ],
                effect(1, TYPE_MOVEMENT_RATE, 0.5),
                Applied,
                Totals {
                    speed: Some(0.5),
                    ..UNTOUCHED
                },
            ),
            (
                "a placeable has no movement rate to keep, whatever its rate and debuff effects multiply to",
                Placeable,
                vec![
                    effect(1, TYPE_MOVEMENT_RATE, 2.0),
                    effect(2, TYPE_MOVEMENT_RATE_DEBUFF, 0.5),
                    effect(3, TYPE_MOVEMENT_RATE, 0.0),
                ],
                effect(4, TYPE_MOVEMENT_RATE_DEBUFF, -3.0),
                Applied,
                UNTOUCHED,
            ),
            // The upkeep cost.
            (
                "the first upkeep effect costs its own cost",
                Creature,
                vec![],
                effect(1, TYPE_UPKEEP, -20.0),
                Applied,
                Totals {
                    upkeep: -20.0,
                    ..UNTOUCHED
                },
            ),
            (
                "a second upkeep effect adds its cost to the first's",
                Creature,
                vec![effect(1, TYPE_UPKEEP, -20.0)],
                effect(2, TYPE_UPKEEP, -30.0),
                Applied,
                Totals {
                    upkeep: -50.0,
                    ..UNTOUCHED
                },
            ),
            (
                "an effect of another type changes no total",
                Creature,
                vec![effect(1, TYPE_UPKEEP, -20.0), effect(2, TYPE_UPKEEP, -30.0)],
                effect(3, TYPE_WITHOUT_TOTAL, 9.0),
                Applied,
                UNTOUCHED,
            ),
            (
                "an upkeep effect's removal leaves its own cost out, and no other",
                Creature,
                vec![effect(1, TYPE_UPKEEP, -20.0), effect(2, TYPE_UPKEEP, -30.0)],
                effect(1, TYPE_UPKEEP, -20.0),
                Removed,
                Totals {
                    upkeep: -30.0,
                    ..UNTOUCHED
                },
            ),
            (
                "the last upkeep effect's removal leaves no cost",
                Creature,
                vec![effect(2, TYPE_UPKEEP, -30.0)],
                effect(2, TYPE_UPKEEP, -30.0),
                Removed,
                Totals {
                    upkeep: 0.0,
                    ..UNTOUCHED
                },
            ),
        ];
        for (name, kind, listed, changed, change, expected) in cases {
            let (mut w, area) = world();
            let holder = w.add(kind, "holder", "holder", area, Vec3::ZERO);
            let o = w.get_mut(holder).unwrap();
            o.effects = listed.clone().into();
            o.creature.speed_multiplier = UNTOUCHED.speed;
            o.fade_scale = UNTOUCHED.fade;
            o.creature.ability_upkeep_cost = UNTOUCHED.upkeep;
            recompute(&mut w, holder, &changed, change);
            let o = w.get(holder).unwrap();
            let totals = Totals {
                speed: o.creature.speed_multiplier,
                fade: o.fade_scale,
                upkeep: o.creature.ability_upkeep_cost,
            };
            assert_eq!(totals, expected, "{name}");
            assert_eq!(
                o.effects.with_invalid(),
                listed.as_slice(),
                "{name}: the list is left as it was"
            );
        }
    }
}
