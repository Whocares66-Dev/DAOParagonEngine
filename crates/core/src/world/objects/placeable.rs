//! A placeable's state machine: what a door, a chest, a lever or a body bag is doing, and what a user may do to it.
//!
//! A placeable (`CCPlaceable`) is in one state of its type's state table (`PlaceableStateTable` 0x00A3BBB0, the
//! `StateController` of its `placeable_types` row). The state's row says which two actions a user may take, which state each
//! action's success leads to, the animation from every state to every other, and whether the state blocks sight (a closed
//! door). A lock is no state of the engine: a locked door is a row that offers Unlock and not Open.
//!
//! What happens, in order:
//! 1. A user's use (the command's `UseObject` 0x007A78F0, the chain's) asks [`placeable_action`] for the two actions the
//!    current state offers, refuses any other, and stores the one asked as the action in use ([`Placeable::begin_use`]); the
//!    placeable's script hears USE.
//! 2. The script answers with SetPlaceableActionResult ([`Functions::set_placeable_action_result`], 0x0074FC10): on
//!    success the row's result for that action becomes the state; the action in use is cleared either way.
//! 3. A state change ([`Functions::for_script_set_placeable_state`], 0x0074F9D0) makes all its effects before it returns:
//!    the transition asked of the model ([`Look`]), the state stored, a door's collision and fade
//!    ([`Functions::update_door_collision`]), a state that offers no action made not interactive, the action labels made
//!    again, and the old state's walk patch lifted and the new one's stamped ([`crate::world::objects::walk_patch`]).
//! 4. The transition's end ([`placeable_animation_done`], 0x0074D200) makes the placeable usable again, and removes a dead
//!    one whose type is removed when dead.
//!
//! The at-once change (the model's arrival, a conversation letting it go, a load) plays the state's idle with no
//! transition and destroys a dead placeable of a type removed when dead at once.

use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::walk_patch::PatchWrite;
use crate::world::state::object::{Object, ObjectType};

#[cfg(test)]
pub(crate) mod contract_support;
#[cfg(test)]
mod contract_tests;

/// The run-time words of a placeable (`CCPlaceable`): its state and what follows it. Only a placeable holds one
/// ([`Object::placeable`]); its template's fields (the lock's, the trap's difficulties, the container's) are the object's
/// state.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Placeable {
    /// The row of its state table it is in (+0x658), what GetPlaceableState answers.
    state: i32,
    /// The action the use under way asked for (+0x68C), what GetPlaceableAction answers; 0 for none.
    action_in_use: i32,
    /// A transition that does not loop is playing (+0x6CC): while it plays the placeable cannot be used.
    transition_playing: bool,
    /// The trap's detected word (+0x5EC), as SetTrapDetected stored it: the glow and the walk grid's placeable counter
    /// follow it.
    trap_detected: i32,
    /// What the model was last asked to play, and how many times it has been asked: the host plays each ask once.
    look: Option<Look>,
    looks: u32,
    /// The collision mask (+0x6D8): its model's physics object's groups mask, taken as the model enters the scene
    /// (`AddToScene` 0x0074F7A0); none is the constructor's -1, which keeps a placeable that is not a door off the walk
    /// grid.
    collision_mask: Option<u32>,
    /// The angle it is turning to (+0x6DC, a float, the engine's degrees; `SetFacingAngle` 0x0074BB10): 0.0 as made
    /// (`InitFields` 0x0074EA90, FLDZ stored at 0x0074EF8C).
    pub(crate) turn_target: f32,
    /// Whether it is turning to [`Self::turn_target`] (+0x6E0): off as made (0x0074EFAC).
    pub(crate) turning: bool,
    /// The darkness of the room it stands in as last given to its model (+0x65C, a float): 0.0 as made (FLDZ stored at
    /// 0x0074EE12), kept by `AIUpdate` (0x0074D8C0) on a change.
    pub(crate) room_darkness: f32,
}

/// What a state change asks of the placeable's model (`ForScript_SetPlaceableState` 0x0074F9D0, the play calls at 0x0074FA3E
/// and 0x0074FA9E): the transition \[from\]\[to\] then the idle \[to\]\[to\], or the idle alone at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    /// A script's change: the transition from the state left, then the new state's idle (`SetNextAnimation`).
    Transition { from: i32, to: i32 },
    /// An at-once change: the state's idle, no transition.
    Idle { state: i32 },
}

impl Placeable {
    /// The state it is in (+0x658).
    pub fn state(&self) -> i32 {
        self.state
    }

    /// The action of the use under way (+0x68C), 0 for none.
    pub fn action_in_use(&self) -> i32 {
        self.action_in_use
    }

    /// Whether a transition that does not loop is playing (+0x6CC).
    pub fn transition_playing(&self) -> bool {
        self.transition_playing
    }

    /// The trap's detected word (+0x5EC).
    pub fn trap_detected(&self) -> i32 {
        self.trap_detected
    }

    /// The collision mask (+0x6D8), none until the model is in the scene.
    pub fn collision_mask(&self) -> Option<u32> {
        self.collision_mask
    }

    /// What the model is to play, with the count of asks: the host plays an ask whose count it has not played yet.
    pub fn look(&self) -> Option<(u32, Look)> {
        self.look.map(|look| (self.looks, look))
    }

    /// A placeable read from its area's instance or a save (`LoadFromStruct` 0x0074FE30): its state as stored, nothing
    /// in use and no transition playing. The stored state is applied at once when the model arrives
    /// ([`Functions::on_model_ready`]).
    pub fn load(&mut self, state: i32) {
        self.state = state;
        self.action_in_use = 0;
        self.transition_playing = false;
    }

    /// The trap's detected word as a save stores it (field 0x3F83, read by `LoadFromStruct` 0x0074FE30); the walk grid's
    /// count is applied again by the areas' restore (`RestoreState` 0x007500D0, [`World::set_walk_grid`]).
    pub fn load_trap_detected(&mut self, detected: i32) {
        self.trap_detected = detected;
    }

    /// A transition marked playing or not, for a test's setup.
    #[cfg(test)]
    pub(crate) fn set_transition_playing(&mut self, playing: bool) {
        self.transition_playing = playing;
    }

    /// The use sub-action's store of the action asked (`UseObject` 0x007A78F0, after its check against the state's two
    /// actions).
    pub(crate) fn begin_use(&mut self, action: i32) {
        self.action_in_use = action;
    }

    /// `ForScript_SetTrapDetected` (0x0074FBD0), the word's side: stored; whether it changed. The glow is drawn from the
    /// word; the walk grid's count is [`World::for_script_set_trap_detected`]'s.
    pub(crate) fn set_trap_detected(&mut self, detected: i32) -> bool {
        std::mem::replace(&mut self.trap_detected, detected) != detected
    }

    /// `AddToScene` (0x0074F7A0): the model's groups mask taken where the mask is still the constructor's; whether it was.
    pub(crate) fn take_collision_mask(&mut self, groups_mask: u32) -> bool {
        let first = self.collision_mask.is_none();
        if first {
            self.collision_mask = Some(groups_mask);
        }
        first
    }

    /// The state change's own words, in the exe's order (0x0074F9D0): the model asked to play `look`; for a transition, the
    /// transition byte set when it does not loop and cleared when it does (`loops`: none where there is no transition
    /// clip, which leaves the byte); the state stored.
    fn change(&mut self, look: Look, loops: Option<bool>, state: i32) {
        self.look = Some(look);
        self.looks = self.looks.wrapping_add(1);
        if let Some(loops) = loops {
            self.transition_playing = !loops;
        }
        self.state = state;
    }
}

/// One row of a placeable's state table (the table's row, 0x14 bytes): its two actions, each with the state its success
/// leads to and the state with the variation, and whether the state blocks sight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateRow {
    actions: [RowAction; 2],
    blocks_sight: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RowAction {
    action: u16,
    result: u16,
    variation_result: u16,
}

/// The "no result" of a row (0xFFFF, `PlaceableStateTable::GetActionResult` 0x00A3BB16): a table's -1 read as its 16 bits.
const NO_RESULT: u16 = 0xFFFF;

impl StateRow {
    /// The row from its cells as the host reads them ([`Data::placeable_state`]: Action0, Success0, Success0a, Action1,
    /// Success1, Success1a, BlockVis), each action word kept as the table's 16 bits.
    pub fn from_cells([a0, s0, s0a, a1, s1, s1a, block_vis]: [i32; 7]) -> Self {
        let action = |action: i32, result: i32, variation_result: i32| RowAction {
            action: action as u16,
            result: result as u16,
            variation_result: variation_result as u16,
        };
        Self {
            actions: [action(a0, s0, s0a), action(a1, s1, s1a)],
            blocks_sight: block_vis != 0,
        }
    }

    /// The action of index 0 or 1 (`PlaceableStateTable::GetAction` 0x00A3BAE0).
    pub fn action(&self, index: usize) -> i32 {
        i32::from(self.actions[index].action)
    }

    /// Whether the state offers any action: one that offers none leaves the placeable not interactive (0x0074FB8A).
    pub fn offers_an_action(&self) -> bool {
        self.actions.iter().any(|a| a.action != 0)
    }

    /// Whether the state blocks sight (BlockVis): a door between rooms cuts their sight in it (`DoorBlocks` 0x0074BCC0).
    pub fn blocks_sight(&self) -> bool {
        self.blocks_sight
    }

    /// The state the success of `action` leads to (`PlaceableStateTable::GetActionResult` 0x00A3BB10): the first of the two
    /// actions equal to it (an action of 0, negative or past 16 bits matches none), its result or its variation's; none for
    /// no match or a result of 0xFFFF.
    pub fn result_of(&self, action: i32, variation: bool) -> Option<i32> {
        let entry = self
            .actions
            .iter()
            .find(|a| action != 0 && u32::from(a.action) == action as u32)?;
        let result = if variation {
            entry.variation_result
        } else {
            entry.result
        };
        (result != NO_RESULT).then_some(i32::from(result))
    }
}

/// A placeable's row for a state (its current one by default): none where the tables or its type's state table are not at
/// hand.
pub(crate) fn state_row(world: &World, data: Option<&dyn Data>, o: u32, state: Option<i32>) -> Option<StateRow> {
    let p = world.get(o)?;
    let state = state.unwrap_or_else(|| state_of(p));
    data?.placeable_state(p.appearance, state).map(StateRow::from_cells)
}

/// A placeable's state (+0x658), 0 for any other object.
pub fn state_of(o: &Object) -> i32 {
    o.placeable.as_ref().map_or(0, Placeable::state)
}

/// `CCPlaceable::GetAction` (slot +0x100, 0x0074C720): the action its current state offers, `index` 0 or 1, 0 with no
/// state table. A Destroy (4) reads as none on a plot object (0x0074C744): a plot placeable cannot be destroyed by a click.
pub fn placeable_action(world: &World, data: Option<&dyn Data>, o: u32, index: usize) -> i32 {
    let action = state_row(world, data, o, None).map_or(0, |row| row.action(index));
    action_unless_plot(world.get(o), action)
}

/// The action that reaches a script for a click: a Destroy (4) on a plot object is none (0x0074C744).
pub fn action_unless_plot(o: Option<&Object>, action: i32) -> i32 {
    const DESTROY: i32 = 4;
    let plot = o.is_some_and(|o| o.state.get("plot").copied().unwrap_or(0) != 0);
    if action == DESTROY && plot { 0 } else { action }
}

/// Whether a placeable's type is removed once it is dead (`IsRemovedWhenDead` 0x0074D1B0: `placeable_types.RemoveWhenDead`).
pub(crate) fn removed_when_dead(data: Option<&dyn Data>, appearance: i32) -> bool {
    data.and_then(|d| d.m2da_int(PLACEABLE_TYPES, "RemoveWhenDead", appearance, ""))
        .unwrap_or(0)
        != 0
}

/// `CCPlaceable::IsUsableNow` (slot 0x194, 0x00750F90): interactive (an absent byte reads as interactive) and no transition
/// that does not loop playing.
pub fn is_usable_now(o: &Object) -> bool {
    !o.placeable.as_ref().is_some_and(Placeable::transition_playing) && crate::world::interact::interactive(o)
}

/// The end of the placeable's animation (`CCPlaceable::OnAnimEventAnimationDone` 0x0074D200): the transition byte cleared;
/// a dead placeable of a type removed when dead faded out (`SetVisibilityTarget(0)`) and destroyed 3 s on, so the 3 s run
/// from the end of its last transition. A destroy already pending keeps its own time. The host calls this where the clip
/// ends.
pub fn placeable_animation_done(world: &mut World, data: Option<&dyn Data>, o: u32) {
    let Some(p) = world.get_mut(o).filter(|p| p.kind == ObjectType::Placeable) else {
        return;
    };
    let appearance = p.appearance;
    if let Some(placeable) = p.placeable.as_mut() {
        placeable.transition_playing = false;
    }
    if crate::world::properties::health_of(world, o) <= 0 && removed_when_dead(data, appearance) {
        crate::world::objects::scene::set_visibility_target(world, o, false);
        let at = world.now + DEAD_REMOVAL_DELAY;
        crate::world::destroy::queue(world, o, at);
    }
}

/// The rules' table of placeable types, `placeable_types` (93).
const PLACEABLE_TYPES: i32 = 93;

/// How long after its last animation ends a dead placeable of a type removed when dead is destroyed (the 3000 ms
/// `ForScript_DestroyObject` is given at 0x0074D234), in seconds.
const DEAD_REMOVAL_DELAY: f64 = 3.0;

impl Functions<'_> {
    /// SetPlaceableState as the script commands call it (SETPLACEABLESTATE 0x0065EE60): a change that is not at once.
    pub(crate) fn set_placeable_state(&mut self, o: u32, state: i32) {
        self.for_script_set_placeable_state(o, state, false);
    }

    /// `CCPlaceable::ForScript_SetPlaceableState(state, atOnce)` (0x0074F9D0): the whole of a state change, every effect made
    /// before it returns, in this order:
    /// 1. Nothing for a placeable with no state table, or for the state it is in unless at once.
    /// 2. The model asked to play: not at once, the transition \[old\]\[new\] then the idle (the transition byte set when the
    ///    transition does not loop, cleared when it does); at once, the idle alone, and a dead placeable of a type removed
    ///    when dead destroyed at once.
    /// 3. A placeable naming a room (either RoomID not -1) in an area sets the area's rooms to be worked out again
    ///    (+0x608, 0x0074FAF7: [`crate::world::World::mark_rooms_changed`]); the state stored, 0 for a value past the
    ///    table's rows (0x0074FB0D).
    /// 4. In an area, a door's collision and fade ([`Functions::update_door_collision`], 0x0074FB3D).
    /// 5. A state that offers no action makes the placeable not interactive (`SetObjectInteractive(0)`, 0x0074FBA1).
    /// 6. The action labels made again (0x0074FBAA).
    ///
    /// 7. The old state's walk patch lifted (0x0074FB27) whether or not the placeable is in an area or active, and in an
    ///    area the new state's stamped after the door's collision (0x0074FB4E): an inactive placeable's state change puts
    ///    its patch on the grid as the exe's does.
    ///
    /// The rooms' dirty byte (0x0074FAF7) is set in the call: a state set on a placeable that names a room has its area's
    /// rooms worked out again.
    pub(crate) fn for_script_set_placeable_state(&mut self, o: u32, state: i32, at_once: bool) {
        let Some(p) = self.game.world.get(o).filter(|p| p.placeable.is_some()) else {
            return;
        };
        let appearance = p.appearance;
        let old = state_of(p);
        // A host with rows but no count has a table with no rows to clamp against.
        let Some(count) = self
            .game
            .tables
            .map_or(Some(i32::MAX), |d| d.placeable_state_count(appearance))
        else {
            return;
        };
        if old == state && !at_once {
            return;
        }
        let (look, loops) = if at_once {
            if crate::world::properties::health_of(self.game.world, o) <= 0
                && removed_when_dead(self.game.tables, appearance)
            {
                let now = self.game.world.now;
                crate::world::destroy::queue(self.game.world, o, now);
            }
            (Look::Idle { state }, None)
        } else {
            let loops = self.game.tables.and_then(|d| {
                d.placeable_transition(appearance, old, state)
                    .map(|t| crate::animation::is_animation_looping(d, t.animation, t.tree_loops))
            });
            (Look::Transition { from: old, to: state }, loops)
        };
        // The area's rooms worked out again where the placeable names a room (0x0074FADB to 0x0074FAF7).
        let named_room = |p: &crate::world::state::object::Object| {
            [crate::world::rooms::ROOM_1, crate::world::rooms::ROOM_2]
                .iter()
                .any(|k| p.state.get(k).copied().unwrap_or(-1) != -1)
        };
        if let Some(area) = self.game.world.get(o).filter(|p| named_room(p)).map(|p| p.area) {
            self.game.world.mark_rooms_changed(area);
        }
        let stored = if (0..count).contains(&state) { state } else { 0 };
        if let Some(placeable) = self.game.world.get_mut(o).and_then(|p| p.placeable.as_mut()) {
            placeable.change(look, loops, stored);
        }
        self.game.world.apply_walk_patch(o, old, PatchWrite::Lift);
        if self
            .game
            .world
            .get(o)
            .is_some_and(|p| p.area != crate::scripting::value::OBJECT_INVALID)
        {
            self.update_door_collision(o, false);
            self.game.world.apply_walk_patch(o, stored, PatchWrite::Stamp);
        }
        if state_row(self.game.world, self.game.tables, o, None).is_some_and(|row| !row.offers_an_action()) {
            crate::game::effects::shimmer::set_object_interactive(&mut self.game, o, false);
        }
        self.refresh_action_labels(o, true);
    }

    /// `CCPlaceable::SnapToCurrentState` (0x0074FBC0): the state it is in applied again at once, as a conversation letting
    /// the placeable go does (`Conversation::ReleaseLookAt` 0x007F2800).
    pub(crate) fn snap_to_current_state(&mut self, o: u32) {
        if let Some(state) = self.game.world.get(o).map(state_of) {
            self.for_script_set_placeable_state(o, state, true);
        }
    }

    /// `CCPlaceable::ForScript_SetPlaceableActionResult(action, success, variation)` (0x0074FC10): the script's answer to a
    /// use. On success the state becomes the current row's result for `action` (the variation's when `variation` is set);
    /// nothing changes when the row has not that action or its result is none. The action in use is cleared in every case.
    pub(crate) fn placeable_action_result(&mut self, o: u32, action: i32, success: bool, variation: bool) {
        let to = state_row(self.game.world, self.game.tables, o, None).and_then(|row| row.result_of(action, variation));
        if let Some(placeable) = self.game.world.get_mut(o).and_then(|p| p.placeable.as_mut()) {
            placeable.action_in_use = 0;
        }
        if let Some(to) = to.filter(|_| success) {
            self.set_placeable_state(o, to);
        }
    }

    /// SETTRAPDETECTED (0x0065A740 over `ForScript_SetTrapDetected(detected, 0)` 0x0074FBD0): the word stored when it
    /// changes, the glow drawn from it, and the trap's patch counted on the walk grid or the count taken off.
    pub(crate) fn set_trap_detected(&mut self, o: u32, detected: i32) {
        self.game.world.for_script_set_trap_detected(o, detected, false);
    }
}
