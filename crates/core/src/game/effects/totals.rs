//! The numbers a holder has as the total of its effects: movement rate, fade, upkeep cost; and the screen shake.

use super::manager::{EffectFilter, Test};
use super::{DURATION_TEMPORARY, EffectData, TYPE_UPKEEP};
use crate::scripting::commands::Functions;
use crate::world::World;

/// The type of a movement rate effect (the manager's table entry 9, `ApplyMovementRate` 0x007A0610).
pub(super) const TYPE_MOVEMENT_RATE: i32 = 9;

/// The type of an alpha effect (10, `ApplyAlpha` 0x007A06F0).
pub(super) const TYPE_ALPHA: i32 = 10;

/// The type of a movement rate debuff (11: the same handler, the product over 9 and 11).
pub(super) const TYPE_MOVEMENT_RATE_DEBUFF: i32 = 11;

/// The type of a camera shake (6, `ApplyCameraShake` 0x0079F300).
pub(super) const TYPE_CAMERA_SHAKE: i32 = 6;

/// The product of float 1 of the engine arguments of a holder's valid effects of a type, times `initial`, the effect whose id
/// is `excluded` left out (`EffectsManager::GetEffectFloatProduct` 0x0079F910; an `excluded` of -1 leaves none out).
pub(crate) fn effect_float_product(world: &World, holder: u32, kind: i32, initial: f32, excluded: i32) -> f32 {
    let mut filter = EffectFilter::default()
        .require(Test::Type(kind))
        .require(Test::Invalid(false));
    if excluded != -1 {
        filter = filter.exclude(Test::Id(excluded));
    }
    world.get(holder).map_or(initial, |o| {
        o.effects
            .list
            .iter()
            .filter(|e| filter.matches_all(e))
            .fold(initial, |product, e| product * engine_float_1(e))
    })
}

/// `CDataArrays::GetFloat(1)` of the effect's engine arguments (+0x54: 0x00A5A250 at 0x0079F9F3), the multiplier a movement rate
/// or alpha effect carries. A list too short answers 0.0 (`CDataArrays::GetFloat` returns `FLDZ` for an index past the end or no list, 0x00A5A279).
fn engine_float_1(e: &EffectData) -> f32 {
    e.engine.floats.get(1).copied().unwrap_or(0.0)
}

impl World {
    /// The multipliers a holder's movement rate effects make, handed to holder slot 0x58 (`CCCreature::SetMovementSpeedMultiplier`
    /// 0x006A3700: `FSTP [ECX + 0xA94]`, ECX the holder's base at creature +0x70, so the movement controller's speed multiplier
    /// +0xD4, which `MovementController::GetSpeed` 0x00A63120 multiplies in: `crate::ai::movement::get_speed`); a holder of
    /// another kind has the base's empty slot (0x00455850).
    fn set_movement_rate(&mut self, holder: u32, rate: f32) {
        if let Some(o) = self.get_mut(holder)
            && o.kind == crate::world::state::object::ObjectType::Creature
        {
            o.creature.speed_multiplier = Some(rate);
        }
    }

    /// Slot 0x5C (`SEffectsHolder::SetFadeScale` 0x00699F60, +0x94 of any object): the alpha scale its draw is multiplied by.
    fn set_fade_scale(&mut self, holder: u32, alpha: f32) {
        if let Some(o) = self.get_mut(holder) {
            o.fade_scale = alpha;
        }
    }

    /// The movement rate recomputed: the product over types 9 and 11, `initial` and `excluded` as the apply or remove gives them
    /// (`ApplyMovementRate` 0x007A0610, `RemoveMovementRate` 0x007A0690).
    fn recompute_movement_rate(&mut self, holder: u32, initial: f32, excluded: i32) {
        let rate = effect_float_product(self, holder, TYPE_MOVEMENT_RATE, initial, excluded);
        let rate = effect_float_product(self, holder, TYPE_MOVEMENT_RATE_DEBUFF, rate, excluded);
        self.set_movement_rate(holder, rate);
    }

    /// The apply handlers of the native types that act on the holder's numbers, run by the apply (0x007A0E30) before the
    /// effect is listed. The answer is the handler's: 0 for the effect to go on, 1 for it to be marked invalid and listed
    /// (`ApplyCameraShake`: only a temporary shake is carried out, the host's `camera_shakes`).
    pub(super) fn apply_native_numbers(&mut self, holder: u32, e: &EffectData) -> i32 {
        match e.kind {
            TYPE_MOVEMENT_RATE | TYPE_MOVEMENT_RATE_DEBUFF => {
                // Both types share one handler (0x007A0610) that starts from this effect's own float.
                self.recompute_movement_rate(holder, engine_float_1(e), e.id);
                0
            }
            TYPE_ALPHA => {
                let alpha = effect_float_product(self, holder, TYPE_ALPHA, engine_float_1(e), e.id);
                self.set_fade_scale(holder, alpha);
                0
            }
            TYPE_CAMERA_SHAKE if e.duration_type == DURATION_TEMPORARY => {
                self.camera_shakes.push((holder, e.clone()));
                0
            }
            TYPE_CAMERA_SHAKE => 1,
            _ => 0,
        }
    }

    /// The remove handlers of the same types (`RemoveMovementRate` 0x007A0690, `RemoveAlpha` 0x0079FA30): the product without
    /// the effect, from 1.0.
    pub(super) fn remove_native_numbers(&mut self, holder: u32, e: &EffectData) {
        match e.kind {
            TYPE_MOVEMENT_RATE | TYPE_MOVEMENT_RATE_DEBUFF => self.recompute_movement_rate(holder, 1.0, e.id),
            TYPE_ALPHA => {
                let alpha = effect_float_product(self, holder, TYPE_ALPHA, 1.0, e.id);
                self.set_fade_scale(holder, alpha);
            }
            _ => {}
        }
    }
}

impl Functions<'_> {
    /// The upkeep sum as the removal of effect `id` computes it (0x007A09B2: that one's id left out), the effect still listed.
    pub(super) fn upkeep_sum_without(&mut self, holder: u32, id: i32) {
        let Some(o) = self.world.get_mut(holder) else { return };
        o.creature.ability_upkeep_cost = o
            .effects
            .list
            .iter()
            .filter(|e| e.kind == TYPE_UPKEEP && e.id != id)
            .map(|e| e.floats.first().copied().unwrap_or(0.0))
            .sum();
    }

    /// After an apply or removal of an upkeep effect (type 0x3F8) the engine sums float 0 of the holder's upkeep effects and
    /// hands the sum to holder slot 0x80, `AbilityUpkeepCost` (0x007A1114-0x007A11C9 on apply, 0x007A09B2-0x007A0A63 on
    /// removal; DAOLib CB readings, 2026-11-02). `applied` is the effect being applied (0x007A1120: its own float 0 first),
    /// listed or not and valid or not; a listed effect with its id is passed over (0x007A119C).
    pub(super) fn upkeep_sum(&mut self, holder: u32, kind: i32, applied: Option<&EffectData>) {
        if kind != TYPE_UPKEEP {
            return;
        }
        let Some(o) = self.world.get_mut(holder) else { return };
        let float0 = |e: &EffectData| e.floats.first().copied().unwrap_or(0.0);
        let sum = applied.map_or(0.0, float0)
            + o.effects
                .list
                .iter()
                .filter(|e| e.kind == TYPE_UPKEEP && applied.is_none_or(|r| r.id != e.id))
                .map(float0)
                .sum::<f32>();
        o.creature.ability_upkeep_cost = sum;
    }
}
