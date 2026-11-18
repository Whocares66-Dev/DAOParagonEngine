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
//! 1. An object is made interactive or stops being so ([`set_object_interactive`](crate::game::effects::shimmer::set_object_interactive)), or something else
//!    changes whether it should glitter (a corpse gets loot, a body bag appears): where the object's class says it shows
//!    a marker ([`shows_marker`](crate::game::effects::shimmer::shows_marker)) it is given one unless it has one already ([`add_marker`](crate::game::effects::shimmer::add_marker));
//!    where it does not, its markers are removed ([`remove_markers`](crate::game::effects::shimmer::remove_markers)).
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

use super::visuals::{self, VisualApplied};
use super::{DURATION_INNATE, EffectData, put};
use crate::game::Game;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The effect type of the interactive marker: the manager's table has its handlers at entry 2, and the three `CCObject`
/// functions above match on the number.
pub(crate) const TYPE_INTERACTIVE_MARKER: i32 = 2;

/// The visual effects row of the shimmer (`PUSH 0x47b` at 0x007A01AC).
pub(crate) const SHIMMER_ROW: i32 = 0x47B;

/// The script integer in which a marker carries the row of its visual, as a visual effect (type 4) does: the maker of
/// both reads it there (`GetInteger(0)` at 0x007A00EA).
const VISUAL_ROW_INT: usize = 0;

/// Sets whether an object is interactive, and gives it or takes from it the marker that goes with that
/// (`CCObject::SetObjectInteractive` 0x0069BA70). Being interactive does not by itself mean a marker: the object's
/// class decides ([`Self::shows_marker`](crate::game::effects::shimmer::shows_marker)), asked after the new state is stored.
pub(crate) fn set_object_interactive(game: &mut Game<'_>, object: u32, on: bool) {
    let Some(o) = game.world.get_mut(object) else {
        return;
    };
    o.state.insert("interactive", i32::from(on));
    if shows_marker(game.world, game.tables, object) {
        add_marker(game, object);
    } else {
        remove_markers(game, object);
    }
}

/// Whether an object should glitter now, which is its class's to say (the object's slot 0x94): a placeable by its
/// state's primary action (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940), a creature when it is a corpse with
/// loot (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840), anything else never (`CCObject`'s `ReturnFalse`
/// 0x005C5E80).
pub(super) fn shows_marker(world: &World, tables: Option<&dyn Data>, object: u32) -> bool {
    match world.get(object).map(|o| o.kind) {
        Some(ObjectType::Placeable) => {
            crate::world::objects::placeables::placeable_should_show_interactive_effect(world, tables, object)
        }
        Some(ObjectType::Creature) => {
            crate::world::creature::effect_queries::creature_should_show_interactive_effect(world, object)
        }
        _ => false,
    }
}

/// Gives an object its marker, if it should glitter and has none yet (`CCObject::AddInteractiveEffect` 0x0069B900):
/// a new innate effect of the marker's type, the object its own creator, applied to it at once, which starts the
/// shimmer ([`apply_marker`]). Asking twice makes one marker.
pub(crate) fn add_marker(game: &mut Game<'_>, object: u32) {
    if !shows_marker(game.world, game.tables, object) || !innate_markers(game.world, object).is_empty() {
        return;
    }
    let mut marker = super::record::new_effect(game.world, game.tables, TYPE_INTERACTIVE_MARKER, object);
    marker.duration_type = DURATION_INNATE;
    super::life::hold_effect(game, object, marker);
}

/// Takes an object's markers off it, each ended as any effect is (`CCObject::RemoveInnateType2Effects` 0x0069B830):
/// when it stops being interactive, when its loot is taken, when a corpse is revived.
pub(crate) fn remove_markers(game: &mut Game<'_>, object: u32) {
    for id in innate_markers(game.world, object) {
        super::life::remove_effect(game, object, id);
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
    put(&mut marker.script.ints, VISUAL_ROW_INT, 0, SHIMMER_ROW);
    if world.interface.loot_shimmer && visuals::make(world, holder, marker) == VisualApplied::Refused {
        return MarkerApplied::Refused;
    }
    MarkerApplied::Stands
}

/// A marker's turn in its holder's update (`EffectsManager::AgeEffect` 0x007A0B10, the step from 0x007A0BB1): its visual
/// hidden while nothing may glitter ([`glitter_is_off`]), made again otherwise. Only for a valid marker of that id: an
/// ended one is left as it is.
pub(super) fn show_or_hide(world: &mut World, holder: u32, id: i32) {
    let holds_the_marker = world.get(holder).is_some_and(|o| {
        o.effects
            .valid()
            .any(|e| e.id == id && e.kind == TYPE_INTERACTIVE_MARKER)
    });
    if !holds_the_marker {
        return;
    }
    if glitter_is_off(world) {
        visuals::stop(world, holder, id);
    } else {
        visuals::make_listed(world, holder, id, TYPE_INTERACTIVE_MARKER);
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

/// Whether an object holds a valid marker effect, innate or not: what the tests of an object's glitter look for.
#[cfg(test)]
pub(crate) fn has_marker(world: &World, holder: u32) -> bool {
    !valid_markers(world, holder).is_empty()
}

/// Hides the visuals of an object's valid markers at once, the markers staying on it (a conversation's start:
/// `SEffectsHolder::StopEffectVisualsMatching` 0x007A07F0 with the matcher `TypeIs` 2, from
/// `GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0). The next update of the object outside a conversation shows
/// them again ([`show_or_hide`]).
pub(crate) fn hide(world: &mut World, holder: u32) {
    for id in valid_markers(world, holder) {
        visuals::stop(world, holder, id);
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
