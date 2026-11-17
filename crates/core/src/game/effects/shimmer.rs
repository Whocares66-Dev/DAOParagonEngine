//! The interactive marker: the shimmer on something the player can use or loot.
//!
//! A chest that can be opened and a corpse with loot on it glitter, so the player sees them. The glitter is an effect
//! like any other: a marker effect on the object's own list, of type [`TYPE_INTERACTIVE_MARKER`], innate (it is part of
//! what the object is, so no removal of effects by a script takes it), its creator the object itself. The effect is the
//! whole state: this module keeps nothing else. The marker being on the object's list is one thing and its visual being
//! shown is another: the marker stays while the object is interactive, and its visual comes and goes with the player's
//! LootShimmer option and with conversations and cutscenes, during which nothing glitters.
//!
//! What happens, in order:
//! 1. An object is made interactive or stops being so ([`Functions::set_object_interactive`]), or something else
//!    changes whether it should glitter (a corpse gets loot, a body bag appears): where the object's class says it shows
//!    a marker ([`Functions::shows_marker`]) it is given one unless it has one already ([`Functions::add_marker`]);
//!    where it does not, its markers are removed ([`Functions::remove_markers`]).
//! 2. The marker is applied like any effect, and its apply ([`apply_marker`]) gives it the shimmer's row
//!    ([`SHIMMER_ROW`]) and, with the LootShimmer option on, makes its visual.
//! 3. At each update of its holder ([`show_or_hide`]) the visual is hidden if the option is off or a conversation or a
//!    cutscene runs, and made again otherwise. So the option takes effect at the next update, and the glitter comes back
//!    at the first update after a conversation.
//! 4. A conversation's start does not wait for that update: it hides the markers' visuals of the whole area at once
//!    ([`hide`], asked object by object by the game modes' `clear_type2_effect_visuals_in_area`).
//!
//! In the exe these are `CCObject::SetObjectInteractive` 0x0069BA70, `AddInteractiveEffect` 0x0069B900 and
//! `RemoveInnateType2Effects` 0x0069B830; the manager's handler for type 2, `ApplyInteractiveMarker` 0x007A01A0; the type 2 step
//! of `EffectsManager::AgeEffect` 0x007A0B10 (from 0x007A0BB1); and `SEffectsHolder::StopEffectVisualsMatching` 0x007A07F0
//! as `GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0 calls it.

use super::apply::{VisualApplied, apply_visual_effect, remove_visual_effect};
use super::{DURATION_INNATE, EffectData, put};
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The effect type of the interactive marker: the manager's table has its handlers at entry 2, and the three `CCObject`
/// functions above match on the number.
pub(crate) const TYPE_INTERACTIVE_MARKER: i32 = 2;

/// The visual effects row of the shimmer (`PUSH 0x47b` at 0x007A01AC).
pub(crate) const SHIMMER_ROW: i32 = 0x47B;

/// The script integer in which a marker carries the row of its visual, as a visual effect (type 4) does: the maker of
/// both reads it there (`GetInteger(0)` at 0x007A00EA).
const VISUAL_ROW_INT: usize = 0;

impl Functions<'_> {
    /// Sets whether an object is interactive, and gives it or takes from it the marker that goes with that
    /// (`CCObject::SetObjectInteractive` 0x0069BA70). Being interactive does not by itself mean a marker: the object's
    /// class decides ([`Self::shows_marker`]), asked after the new state is stored.
    pub(crate) fn set_object_interactive(&mut self, object: u32, on: bool) {
        let Some(o) = self.world.get_mut(object) else { return };
        o.state.insert("interactive", i32::from(on));
        if self.shows_marker(object) {
            self.add_marker(object);
        } else {
            self.remove_markers(object);
        }
    }

    /// Whether an object should glitter now, which is its class's to say (the object's slot 0x94): a placeable by its
    /// state's primary action (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940), a creature when it is a corpse with
    /// loot (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840), anything else never (`CCObject`'s `ReturnFalse`
    /// 0x005C5E80).
    pub(super) fn shows_marker(&self, object: u32) -> bool {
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

    /// Gives an object its marker, if it should glitter and has none yet (`CCObject::AddInteractiveEffect` 0x0069B900):
    /// a new innate effect of the marker's type, the object its own creator, applied to it at once, which starts the
    /// shimmer ([`apply_marker`]). Asking twice makes one marker.
    pub(crate) fn add_marker(&mut self, object: u32) {
        if !self.shows_marker(object) || !innate_markers(self.world, object).is_empty() {
            return;
        }
        let mut marker = self.new_effect(TYPE_INTERACTIVE_MARKER, object);
        marker.duration_type = DURATION_INNATE;
        self.hold_effect(object, marker);
    }

    /// Takes an object's markers off it, each ended as any effect is (`CCObject::RemoveInnateType2Effects` 0x0069B830):
    /// when it stops being interactive, when its loot is taken, when a corpse is revived.
    pub(crate) fn remove_markers(&mut self, object: u32) {
        for id in innate_markers(self.world, object) {
            self.remove_effect(object, id);
        }
    }
}

/// The ids of the valid, innate marker effects an object holds: what the exe's matchers `TypeIs` 2, `DurationTypeIs` 5
/// and `InvalidWordIs` 0 pass (0x0069B830, 0x0069B900).
fn innate_markers(world: &World, object: u32) -> Vec<i32> {
    world.get(object).map_or_else(Vec::new, |o| {
        o.effects
            .valid()
            .filter(|e| e.kind == TYPE_INTERACTIVE_MARKER && e.duration_type == DURATION_INNATE)
            .map(|e| e.id)
            .collect()
    })
}

/// What the apply of a marker answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MarkerApplied {
    /// The marker stands, with its visual made or, the option off, without one.
    Stands,
    /// Its visual was asked for and refused (an instant effect on a holder drawn at a far level of detail): the apply
    /// lists the marker invalid.
    Refused,
}

/// A marker's apply, the manager's handler for its type (`ApplyInteractiveMarker` 0x007A01A0): the effect is given the
/// shimmer's row whatever the option says (0x007A01B5, before the option is read), and its visual is made only with the
/// LootShimmer option on (the option's byte tested at 0x007A01CD).
pub(super) fn apply_marker(world: &mut World, holder: u32, marker: &mut EffectData) -> MarkerApplied {
    put(&mut marker.ints, VISUAL_ROW_INT, 0, SHIMMER_ROW);
    if world.interface.loot_shimmer && make_visual(world, holder, marker) == VisualApplied::Refused {
        return MarkerApplied::Refused;
    }
    MarkerApplied::Stands
}

/// A marker's turn in its holder's update (`EffectsManager::AgeEffect` 0x007A0B10, the step from 0x007A0BB1): its visual
/// hidden while nothing may glitter ([`glitter_is_off`]), made again otherwise. Only for a valid marker of that id: an
/// ended one is left as it is.
pub(super) fn show_or_hide(world: &mut World, holder: u32, id: i32) {
    let is_the_marker = |e: &EffectData| e.id == id && e.kind == TYPE_INTERACTIVE_MARKER && !e.invalid;
    let Some(mut marker) = world
        .get(holder)
        .and_then(|o| o.effects.with_invalid().iter().find(|e| is_the_marker(e)))
        .cloned()
    else {
        return;
    };
    if glitter_is_off(world) {
        remove_visual_effect(world, holder, id);
        return;
    }
    // The visual's maker reads the world and writes the effect, so it works on a copy that is then put back.
    make_visual(world, holder, &mut marker);
    if let Some(listed) = world
        .get_mut(holder)
        .and_then(|o| o.effects.with_invalid_mut().iter_mut().find(|e| is_the_marker(e)))
    {
        *listed = marker;
    }
}

/// Whether nothing glitters now: the player's LootShimmer option is off (read at 0x007A0BCF), or the game is in a
/// conversation or a cutscene (the game modes 4 and 5, tested at 0x007A0BDD and 0x007A0BD8).
fn glitter_is_off(world: &World) -> bool {
    !world.interface.loot_shimmer
        || matches!(
            world.game_mode_controller.mode(),
            crate::gui::GameMode::Cutscene | crate::gui::GameMode::Dialog
        )
}

/// Makes a marker's visual where it has none, and hands it to the host to draw (`ApplyVisualEffect` 0x007A00A0 on the
/// marker, called from its apply at 0x007A01D7 and from the update at 0x007A0BE6). A visual already made is left.
fn make_visual(world: &mut World, holder: u32, marker: &mut EffectData) -> VisualApplied {
    let applied = apply_visual_effect(world, holder, marker);
    if applied == VisualApplied::Answered(true) {
        let row = marker.ints.get(VISUAL_ROW_INT).copied().unwrap_or(0);
        world.applied_visuals.push((holder, marker.id, row));
    }
    applied
}

/// Whether an object holds a valid marker effect, innate or not: what a conversation's start looks for before it asks
/// for the object's markers to be hidden.
pub(crate) fn has_marker(world: &World, holder: u32) -> bool {
    !valid_markers(world, holder).is_empty()
}

/// Hides the visuals of an object's valid markers at once, the markers staying on it (a conversation's start:
/// `SEffectsHolder::StopEffectVisualsMatching` 0x007A07F0 with the matcher `TypeIs` 2, from
/// `GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0). The next update of the object outside a conversation shows
/// them again ([`show_or_hide`]).
pub(crate) fn hide(world: &mut World, holder: u32) {
    for id in valid_markers(world, holder) {
        remove_visual_effect(world, holder, id);
    }
}

/// The ids of the valid marker effects an object holds, of any duration type: the exe's matchers here are `TypeIs` 2
/// (pushed at 0x007F30CE) and the `InvalidWordIs` 0 that the stop adds (pushed at 0x007A0820), with no test of the
/// duration type.
fn valid_markers(world: &World, holder: u32) -> Vec<i32> {
    world.get(holder).map_or_else(Vec::new, |o| {
        o.effects
            .valid()
            .filter(|e| e.kind == TYPE_INTERACTIVE_MARKER)
            .map(|e| e.id)
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::effects::{
        DURATION_INSTANT, DURATION_TEMPORARY, INSTANT_VISUAL_LAST_LEVEL, TYPE_VISUAL_EFFECT, held_pictures,
    };
    use crate::math::Vec3;
    use crate::test_support::{creature, world};

    /// A marker effect as a script or the engine would hand it to the apply: of a duration type, with some other row in
    /// the integer the shimmer's row goes in.
    fn marker(id: i32, holder: u32, duration_type: i32) -> EffectData {
        EffectData {
            id,
            kind: TYPE_INTERACTIVE_MARKER,
            duration_type,
            creator: holder,
            ints: vec![77],
            ..EffectData::default()
        }
    }

    /// Each case: a marker applied to a creature, with the LootShimmer option on or off and the creature drawn near or
    /// at a level of detail too far for an instant effect's visual; then whether the marker stands and whether the host
    /// was handed its visual. The marker carries the shimmer's row in every case.
    #[test]
    fn a_marker_applied_to_its_holder() {
        // The holder's level of detail where one is given: too far for an instant effect's visual.
        const FAR: Option<i32> = Some(INSTANT_VISUAL_LAST_LEVEL + 1);
        const NEAR: Option<i32> = None;
        // (the case, the option, the marker's duration type, the holder's level of detail, it stands, its visual is made)
        let cases = [
            (
                "with the option off the marker stands and no visual is made",
                false,
                DURATION_INNATE,
                NEAR,
                true,
                false,
            ),
            (
                "with the option on its visual is made and handed to the host",
                true,
                DURATION_INNATE,
                NEAR,
                true,
                true,
            ),
            (
                "a marker whose visual is refused is listed invalid",
                true,
                DURATION_INSTANT,
                FAR,
                false,
                false,
            ),
            (
                "with the option off no visual is asked for, so none is refused",
                false,
                DURATION_INSTANT,
                FAR,
                true,
                false,
            ),
        ];
        for (name, option, duration_type, level, stands, visual_made) in cases {
            let (mut w, area) = world();
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.interface.loot_shimmer = option;
            if let Some(level) = level {
                w.model_levels.insert(c, level);
            }
            Functions::new(&mut w).hold_effect(c, marker(1, c, duration_type));
            let listed = w.get(c).unwrap().effects.with_invalid()[0].clone();
            assert_eq!(listed.ints.first(), Some(&SHIMMER_ROW), "{name}: the shimmer's row");
            assert_eq!(!listed.invalid, stands, "{name}");
            let handed: &[(u32, i32, i32)] = if visual_made { &[(c, 1, SHIMMER_ROW)] } else { &[] };
            assert_eq!(w.applied_visuals, handed, "{name}");
            // The visual's row is kept on the effect only where the visual was made.
            let made_row = listed.engine.ints.get(2).copied().unwrap_or(0);
            assert_eq!(made_row, if visual_made { SHIMMER_ROW } else { 0 }, "{name}");
            if !visual_made {
                assert!(held_pictures(&w, c).is_empty(), "{name}: nothing to draw");
            }
        }
    }

    /// Each case: a lootable corpse holding some effects whose visuals are made or not, and a conversation starting in
    /// its area; then which effects had their visual stopped, and the stops the host was handed (none of them at once).
    #[test]
    fn a_conversations_start_hides_the_markers_of_its_area() {
        /// An effect whose visual is made (its row kept in engine int 2) or not.
        fn effect(id: i32, effect_type: i32, duration_type: i32, made: bool, valid: bool) -> EffectData {
            let mut e = EffectData {
                id,
                kind: effect_type,
                duration_type,
                invalid: !valid,
                ..EffectData::default()
            };
            if made {
                e.engine.ints = vec![0, 0, 77];
            }
            e
        }
        let cases = [
            (
                "a marker's made visual is stopped; an unmade marker and a visual effect of the corpse are left",
                vec![
                    effect(1, TYPE_INTERACTIVE_MARKER, DURATION_TEMPORARY, true, true),
                    effect(2, TYPE_VISUAL_EFFECT, DURATION_INNATE, true, true),
                    effect(3, TYPE_INTERACTIVE_MARKER, DURATION_TEMPORARY, false, true),
                ],
                vec![true, false, false],
                vec![1],
            ),
            (
                "an ended marker still listed keeps its visual",
                vec![effect(1, TYPE_INTERACTIVE_MARKER, DURATION_TEMPORARY, true, false)],
                vec![false],
                vec![],
            ),
        ];
        for (name, effects, stopped, stops) in cases {
            let (mut w, area) = world();
            // A corpse with loot on it shows a marker; a live creature shows none and is passed over.
            let corpse = creature(&mut w, area, 0, Vec3::ZERO);
            w.set_dead_for_test(corpse, true);
            w.set_money(corpse, 5);
            w.get_mut(corpse).unwrap().effects = effects.into();
            w.clear_type2_effect_visuals_in_area(area);
            let now_stopped: Vec<bool> = w
                .get(corpse)
                .unwrap()
                .effects
                .with_invalid()
                .iter()
                .map(|e| e.visual_stopped)
                .collect();
            assert_eq!(now_stopped, stopped, "{name}");
            let handed: Vec<(u32, i32, bool)> = stops.into_iter().map(|id| (corpse, id, false)).collect();
            assert_eq!(w.pictures.stops, handed, "{name}");
        }
    }
}
