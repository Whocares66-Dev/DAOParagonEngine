//! The interactive marker: the shimmer on an object that can be used or looted, an innate effect of type 2.

use super::apply::{VisualApplied, apply_visual_effect, remove_visual_effect};
use super::manager::{EffectFilter, Test};
use super::{DURATION_INNATE, EffectData};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The manager's type 2, the interactive shimmer ([`Functions::add_interactive_effect`]).
pub(crate) const TYPE_2: i32 = 2;

/// The visual effects row of a type 2 effect: its apply (`ApplyEffectType2` 0x007A01A0) writes it in the effect's own int 0
/// (`PUSH 0x47b` at 0x007A01AC, `MOV ECX,ESI` at 0x007A01B3: the effect's arrays, not the engine's at +0x54), which
/// `ApplyVisualEffect` (0x007A00A0) reads as the row it makes (`GetInteger(0)` at 0x007A00EA).
pub(crate) const TYPE_2_ROW: i32 = 0x47B;

/// `ApplyVisualEffect` (0x007A00A0) on a type 2 effect, its visual handed to the host where it is made (the holder's slot 0x3C,
/// CALL EDX at 0x007A0102): from its apply (`ApplyEffectType2` 0x007A01A0, CALL at 0x007A01D7) and each age
/// ([`age_type_2_visuals`], CALL at 0x007A0BE6).
pub(super) fn make_type_2_visual(world: &mut World, holder: u32, e: &mut EffectData) -> VisualApplied {
    let applied = apply_visual_effect(world, holder, e);
    if applied == VisualApplied::Answered(true) {
        world
            .applied_visuals
            .push((holder, e.id, e.ints.first().copied().unwrap_or(0)));
    }
    applied
}

/// The holder's effects the matchers of `GameModes::ClearType2EffectVisualsInArea` (0x007F2FF0) pass: `TypeIs` 2 (0x651810
/// with 2 and the expected byte 0, pushed at 0x007F30CE) and the `InvalidWordIs` 0 that `StopEffectVisualsMatching`
/// (0x007A07F0) adds (0x6953E0, pushed at 0x007A0820).
pub(crate) fn valid_type_2_effects(world: &World, holder: u32) -> Vec<i32> {
    let filter = EffectFilter::default()
        .require(Test::Type(TYPE_2))
        .require(Test::Invalid(false));
    world.get(holder).map_or_else(Vec::new, |o| {
        o.effects
            .list
            .iter()
            .filter(|e| filter.matches_all(e))
            .map(|e| e.id)
            .collect()
    })
}

/// `SEffectsHolder::StopEffectVisualsMatching` (0x007A07F0) with the one matcher its one caller builds, `TypeIs` 2
/// (`GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0, CALL at 0x007F30E3): `ForEachMatchingEffect` (0x0079F5D0, CALL at
/// 0x007A082E) over the holder's valid type 2 effects ([`valid_type_2_effects`]) with `RemoveVisualEffectKeep` (PUSH 0x7A0210
/// at 0x007A0825: `RemoveVisualEffect` 0x007A0150, then the answer 3), so a visual made is stopped, the host handed its
/// stop, and the effect stays listed and valid.
pub(crate) fn stop_type_2_visuals(world: &mut World, holder: u32) {
    for id in valid_type_2_effects(world, holder) {
        remove_visual_effect(world, holder, id);
    }
}

/// `EffectsManager::AgeEffect` (0x007A0B10), its step for a type 2 effect (`CMP [ESI+0x24],EBX`, EBX 2, at 0x007A0BB1), run on
/// a valid one at its turn in each age of its holder (an invalid one is answered 1 at 0x007A0B28 before it): with the LootShimmer
/// option off (`GetByte_0xC` of the client options +0x1D8, CALL at 0x007A0BCF) or in a cutscene or a conversation (`GetGameMode`
/// 0x005D5E70 answering 5 or 4, 0x007A0BD8 and 0x007A0BDD) its visual is stopped (`RemoveVisualEffect` 0x007A0150, CALL at
/// 0x007A0BF1), else made where it is not ([`make_type_2_visual`], whose answer the age drops: `JMP` at 0x007A0BEB to the `MOV EAX,1` at
/// 0x007A0BF6). A cutscene's holders are not aged by the world's pass, which mode 5 does not run (`World::update_held`). So the shimmer a
/// conversation's enter stopped (`ClearType2EffectVisualsInArea` 0x007F2FF0) comes back at the first age after it, and the
/// option takes effect at the next.
pub(super) fn age_type_2_visual(world: &mut World, holder: u32, id: i32) {
    let hidden = !world.interface.loot_shimmer
        || matches!(
            world.game_mode_controller.mode(),
            crate::gui::GameMode::Cutscene | crate::gui::GameMode::Dialog
        );
    let valid = |e: &EffectData| e.id == id && e.kind == TYPE_2 && !e.invalid;
    let Some(mut e) = world
        .get(holder)
        .and_then(|o| o.effects.list.iter().find(|e| valid(e)))
        .cloned()
    else {
        return;
    };
    if hidden {
        remove_visual_effect(world, holder, id);
        return;
    }
    make_type_2_visual(world, holder, &mut e);
    if let Some(listed) = world
        .get_mut(holder)
        .and_then(|o| o.effects.list.iter_mut().find(|x| valid(x)))
    {
        *listed = e;
    }
}

impl Functions<'_> {
    /// The object's slot 0x94, whether it shows the interactive sparkle: `CCPlaceable::ShouldShowInteractiveEffect`
    /// (0x0074E940), `CCCreature::ShouldShowInteractiveEffect` (0x006BA840), `CCObject`'s own `ReturnFalse` (0x005C5E80).
    pub(super) fn should_show_interactive_effect(&self, object: u32) -> bool {
        match self.world.get(object).map(|o| o.kind) {
            Some(ObjectType::Placeable) => crate::world::objects::placeables::placeable_should_show_interactive_effect(
                self.world, self.data, object,
            ),
            Some(ObjectType::Creature) => {
                crate::world::creature::effect_queries::creature_should_show_interactive_effect(self.world, object)
            }
            _ => false,
        }
    }

    /// `CCObject::SetObjectInteractive` (0x0069BA70): the interactive byte (+0x42C, the state "interactive") written
    /// (0x0069BA79), then, by what the object's slot 0x94 now answers (`CALL EAX` at 0x0069BA85), the interactive sparkle
    /// added ([`Self::add_interactive_effect`], 0x0069B900 at 0x0069BA8D) or its innate type 2 effects removed
    /// (`RemoveInnateType2Effects` 0x0069B830 at 0x0069BA96).
    pub(crate) fn set_object_interactive(&mut self, object: u32, on: bool) {
        let Some(o) = self.world.get_mut(object) else { return };
        o.state.insert("interactive", i32::from(on)); // MOV byte [ESI + 0x42C], AL at 0x0069BA79
        if self.should_show_interactive_effect(object) {
            self.add_interactive_effect(object); // CALL 0x0069B900 at 0x0069BA8D
        } else {
            crate::game::combat::remove_innate_type_2_effects(self, object); // CALL 0x0069B830 at 0x0069BA96
        }
    }

    /// `CCObject::AddInteractiveEffect` (0x0069B900): for an object whose slot 0x94 answers that it shows the interactive
    /// sparkle (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940, `CCCreature::ShouldShowInteractiveEffect` 0x006BA840;
    /// `CCObject`'s own is `ReturnFalse` 0x005C5E80, the `JZ` at 0x0069B936) and that holds no valid innate effect of type 2
    /// yet (the matchers `TypeIs` 2, `DurationTypeIs` 5, `InvalidWordIs` 0; the empty test at 0x0069B9E9), a new effect of
    /// type 2 (`CGameEffect(2)`, CALL 0x0069BA0D), innate (+0x28 = 5, 0x0069BA24), the object its own creator
    /// (`SetCreatorFromObjectId` 0x0079F410), added to its holder (`SEffectsHolder::AddEffect` 0x007A1A20), whose apply
    /// (`ApplyEffectType2` 0x007A01A0) starts the shimmer's visual. `RemoveInnateType2Effects` (0x0069B830) takes it off.
    pub(crate) fn add_interactive_effect(&mut self, object: u32) {
        let shows = self.should_show_interactive_effect(object);
        let Some(o) = self.world.get(object) else { return };
        let held = o
            .effects
            .list
            .iter()
            .any(|e| e.kind == TYPE_2 && e.duration_type == DURATION_INNATE && !e.invalid);
        if !shows || held {
            return;
        }
        let mut e = self.new_effect(TYPE_2, object);
        e.duration_type = DURATION_INNATE;
        self.hold_effect(object, e);
    }
}
