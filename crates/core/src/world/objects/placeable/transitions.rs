//! Placeable state queries, transitions (`ForScript_SetPlaceableState`), animation completion, and script command
//! adapters.

use super::{Look, NO_ROOM, Placeable, StateRow};
use crate::game::Game;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::walk_patch::PatchWrite;
use crate::world::objects::{door, placeables};
use crate::world::state::object::ObjectType;

/// The rules' table of placeable types, `placeable_types` (93).
const PLACEABLE_TYPES: i32 = 93;

/// How long after its last animation ends a dead placeable of a type removed when dead is destroyed (the 3000 ms
/// `ForScript_DestroyObject` is given at 0x0074D234), in milliseconds.
const DEAD_REMOVAL_DELAY_MS: i32 = 3000;

/// A placeable's row for a state (its current one by default): none where the tables or its type's state table are not
/// at hand.
pub(crate) fn state_row(world: &World, data: Option<&dyn Data>, o: u32, state: Option<i32>) -> Option<StateRow> {
    let data = data?;
    world.get(o)?;
    let state = state.unwrap_or_else(|| state_of(world.placeable(o)));
    data.placeable_state(world.model_state(o)?.appearance, state)
        .map(StateRow::from_cells)
}

/// A placeable's state (+0x658), of its part ([`World::placeable`]); 0 for any other object.
pub fn state_of(placeable: Option<&Placeable>) -> i32 {
    placeable.map_or(0, Placeable::state)
}

/// `CCPlaceable::GetAction` (slot +0x100, 0x0074C720): the action its current state offers, `index` 0 or 1, 0 with no
/// state table. A Destroy (4) reads as none on a plot object (0x0074C744): a plot placeable cannot be destroyed by a
/// click.
pub fn placeable_action(world: &World, data: Option<&dyn Data>, o: u32, index: usize) -> i32 {
    let action = state_row(world, data, o, None).map_or(0, |row| row.action(index));
    action_unless_plot(world.standing(o), action)
}

/// The action that reaches a script for a click: a Destroy (4) on a plot object is none (0x0074C744).
pub fn action_unless_plot(standing: Option<&crate::world::state::standing::Standing>, action: i32) -> i32 {
    const DESTROY: i32 = 4;
    let plot = standing.is_some_and(|s| s.protection.plot);
    if action == DESTROY && plot { 0 } else { action }
}

/// Whether a placeable's type is removed once it is dead (`IsRemovedWhenDead` 0x0074D1B0:
/// `placeable_types.RemoveWhenDead`).
pub(crate) fn removed_when_dead(data: Option<&dyn Data>, appearance: i32) -> bool {
    data.and_then(|d| d.m2da_int(PLACEABLE_TYPES, "RemoveWhenDead", appearance, ""))
        .unwrap_or(0)
        != 0
}

/// `CCPlaceable::IsUsableNow` (slot 0x194, 0x00750F90): interactive (an absent byte reads as interactive) and no
/// transition that does not loop playing.
pub fn is_usable_now(placeable: Option<&Placeable>, standing: &crate::world::state::standing::Standing) -> bool {
    !placeable.is_some_and(Placeable::transition_playing) && crate::world::interact::interactive(standing)
}

/// A placeable's BaseType, the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0 reads it): `placeable_types.BaseType`
/// at its Appearance's row, its low 8 bits, as `CCPlaceable::ReadFields` (0x00750370) writes it at the template's
/// load over the 0 `InitFields` (0x0074EA90, 0x0074ED29) set. The byte the host read at the template's load
/// ([`Placeable::base_type`]) where it gave one, else the table's (0 with no tables or no row); 0 for anything not a
/// placeable.
pub fn base_type(world: &World, data: Option<&dyn Data>, o: u32) -> i32 {
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return 0;
    }
    let byte = world.placeable(o).and_then(|h| h.base_type).unwrap_or_else(|| {
        let appearance = world.model_state(o).map_or(0, |m| m.appearance);
        data.map_or(0, |d| crate::tables::placeable_types::base_type(d, appearance))
    });
    byte & 0xFF
}

/// The end of the placeable's animation (`CCPlaceable::OnAnimEventAnimationDone` 0x0074D200): the transition byte
/// cleared; a dead placeable of a type removed when dead faded out (`SetVisibilityTarget(0)`) and destroyed 3 s on, so
/// the 3 s run from the end of its last transition. A destroy already pending keeps its own time. The host calls this
/// where the clip ends.
pub fn placeable_animation_done(world: &mut World, data: Option<&dyn Data>, o: u32) {
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return;
    }
    if let Some(placeable) = world.placeable_mut(o) {
        placeable.transition_playing = false;
        // The same event in `OnAnimationEvent` (0x0074C360, case 13): a door's moving word cleared. Only a door's is
        // ever set, so the exe's BaseType test there changes nothing.
        placeable.set_door_moving(false);
    }
    if world.health_of(o) <= 0 {
        let appearance = world.model_state(o).map_or(0, |m| m.appearance);
        if removed_when_dead(data, appearance) {
            crate::world::objects::scene::set_visibility_target(world, o, false);
            crate::world::destroy::queue(world, o, DEAD_REMOVAL_DELAY_MS);
        }
    }
}

/// SetPlaceableState as the script commands call it (SETPLACEABLESTATE 0x0065EE60): a change that is not at once.
fn set_placeable_state(game: &mut Game<'_>, o: u32, state: i32) {
    for_script_set_placeable_state(game, o, state, false);
}

/// `CCPlaceable::ForScript_SetPlaceableState(state, atOnce)` (0x0074F9D0): the whole of a state change, every
/// effect made before it returns, in this order:
/// 1. Nothing for a placeable with no state table, or for the state it is in unless at once.
/// 2. The model asked to play: not at once, the transition \[old\]\[new\] then the idle (the transition byte set
///    when the transition does not loop, cleared when it does); at once, the idle alone, and a dead placeable of a
///    type removed when dead destroyed at once.
/// 3. A placeable naming a room (either RoomID not -1) in an area sets the area's rooms to be worked out again
///    (+0x608, 0x0074FAF7: [`crate::world::World::mark_rooms_changed`]); the state stored, 0 for a value past the
///    table's rows (0x0074FB0D).
/// 4. In an area, a door's collision and fade ([`door::update_door_collision`], 0x0074FB3D).
/// 5. A state that offers no action makes the placeable not interactive (`SetObjectInteractive(0)`, 0x0074FBA1).
/// 6. The action labels made again (0x0074FBAA).
///
/// 7. The old state's walk patch lifted (0x0074FB27) whether or not the placeable is in an area or active, and in
///    an area the new state's stamped after the door's collision (0x0074FB4E): an inactive placeable's state change
///    puts its patch on the grid as the exe's does.
///
/// The rooms' dirty byte (0x0074FAF7) is set in the call: a state set on a placeable that names a room has its
/// area's rooms worked out again.
pub(crate) fn for_script_set_placeable_state(game: &mut Game<'_>, o: u32, state: i32, at_once: bool) {
    // The state asked is its low 16 bits, unsigned: the compare with the held state is `CMP AX, BP` (0x0074F9ED)
    // and every later use takes the word.
    let state = i32::from(state as u16);
    let Some(p) = game.world.placeable(o) else {
        return;
    };
    let old = p.state();
    let named_room = p.rooms.room_1 != NO_ROOM || p.rooms.room_2 != NO_ROOM;
    let appearance = game.world.model_state(o).map_or(0, |m| m.appearance);
    // A host with rows but no count has a table with no rows to clamp against.
    let Some(count) = game
        .tables
        .map_or(Some(i32::MAX), |d| d.placeable_state_count(appearance))
    else {
        return;
    };
    if old == state && !at_once {
        return;
    }
    // A door is marked moving first of all (0x0074F9FD, 0x0074FA06), whether or not the change plays a clip: an
    // at-once change, or one with no transition clip, leaves it set until some later animation of the door ends.
    if door::is_door(game.world, game.tables, o)
        && let Some(placeable) = game.world.placeable_mut(o)
    {
        placeable.set_door_moving(true);
    }
    let (look, loops) = if at_once {
        if game.world.health_of(o) <= 0 && removed_when_dead(game.tables, appearance) {
            crate::world::destroy::queue(game.world, o, 0);
        }
        (Look::Idle { state }, None)
    } else {
        let loops = game.tables.and_then(|d| {
            d.placeable_transition(appearance, old, state)
                .map(|t| crate::animation::is_animation_looping(d, t.animation, t.tree_loops))
        });
        (Look::Transition { from: old, to: state }, loops)
    };
    let area = game.world.place(o).map(|p| p.area);
    // The area's rooms worked out again where the placeable names a room (0x0074FADB to 0x0074FAF7).
    if named_room && let Some(area) = area {
        game.world.mark_rooms_changed(area);
    }
    let stored = if (0..count).contains(&state) { state } else { 0 };
    if let Some(placeable) = game.world.placeable_mut(o) {
        placeable.change(look, loops, stored);
    }
    game.world.apply_walk_patch(o, old, PatchWrite::Lift);
    if area.is_some_and(|a| a != crate::scripting::value::OBJECT_INVALID) {
        door::update_door_collision(game, o, false);
        game.world.apply_walk_patch(o, stored, PatchWrite::Stamp);
    }
    if game
        .tables
        .and_then(|d| d.placeable_state(appearance, stored))
        .map(StateRow::from_cells)
        .is_some_and(|row| !row.offers_an_action())
    {
        crate::game::effects::shimmer::set_object_interactive(game, o, false);
    }
    placeables::refresh_action_labels(game, o, true);
}

/// `CCPlaceable::SnapToCurrentState` (0x0074FBC0): the state it is in applied again at once, as a conversation
/// letting the placeable go does (`Conversation::ReleaseLookAt` 0x007F2800).
fn snap_to_current_state(game: &mut Game<'_>, o: u32) {
    if let Some(state) = game.world.placeable(o).map(Placeable::state) {
        for_script_set_placeable_state(game, o, state, true);
    }
}

/// `CCPlaceable::ForScript_SetPlaceableActionResult(action, success, variation)` (0x0074FC10): the script's answer
/// to a use. On success the state becomes the current row's result for `action` (the variation's when `variation`
/// is set); nothing changes when the row has not that action or its result is none. The action in use is cleared in
/// every case.
fn placeable_action_result(game: &mut Game<'_>, o: u32, action: i32, success: bool, variation: bool) {
    let to = state_row(game.world, game.tables, o, None).and_then(|row| row.result_of(action, variation));
    if let Some(placeable) = game.world.placeable_mut(o) {
        placeable.action_in_use = 0;
    }
    if let Some(to) = to.filter(|_| success) {
        set_placeable_state(game, o, to);
    }
}

/// SETTRAPDETECTED (0x0065A740 over `ForScript_SetTrapDetected(detected, 0)` 0x0074FBD0): the word stored when it
/// changes, the glow drawn from it, and the trap's patch counted on the walk grid or the count taken off.
fn set_trap_detected(game: &mut Game<'_>, o: u32, detected: i32) {
    game.world.for_script_set_trap_detected(o, detected, false);
}

impl Functions<'_> {
    pub(crate) fn set_placeable_state(&mut self, o: u32, state: i32) {
        set_placeable_state(&mut self.game, o, state);
    }

    #[cfg(test)]
    pub(crate) fn for_script_set_placeable_state(&mut self, o: u32, state: i32, at_once: bool) {
        for_script_set_placeable_state(&mut self.game, o, state, at_once);
    }

    pub(crate) fn snap_to_current_state(&mut self, o: u32) {
        snap_to_current_state(&mut self.game, o);
    }

    pub(crate) fn placeable_action_result(&mut self, o: u32, action: i32, success: bool, variation: bool) {
        placeable_action_result(&mut self.game, o, action, success, variation);
    }

    pub(crate) fn set_trap_detected(&mut self, o: u32, detected: i32) {
        set_trap_detected(&mut self.game, o, detected);
    }
}
