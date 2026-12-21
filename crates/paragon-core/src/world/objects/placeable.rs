//! A placeable's state machine: what a door, a chest, a lever or a body bag is doing, and what a user may do to it.
//!
//! A placeable (`CCPlaceable`) is in one state of its type's state table (`PlaceableStateTable` 0x00A3BBB0, the
//! `StateController` of its `placeable_types` row). The state's row says which two actions a user may take, which state
//! each action's success leads to, the animation from every state to every other, and whether the state blocks sight (a
//! closed door). A lock is no state of the engine: a locked door is a row that offers Unlock and not Open.
//!
//! What happens, in order:
//! 1. A user's use (the command's `UseObject` 0x007A78F0, the chain's) asks [`placeable_action`] for the two actions
//!    the current state offers, refuses any other, and stores the one asked as the action in use
//!    ([`Placeable::begin_use`]); the placeable's script hears USE.
//! 2. The script answers with SetPlaceableActionResult
//!    ([`crate::scripting::commands::Functions::set_placeable_action_result`], 0x0074FC10): on
//!    success the row's result for that action becomes the state; the action in use is cleared either way.
//! 3. A state change ([`for_script_set_placeable_state`], 0x0074F9D0) makes all its effects before it returns: the
//!    transition asked of the model ([`Look`]), the state stored, a door's collision and fade
//!    ([`super::door::update_door_collision`]), a state that offers no action made not interactive, the action labels
//!    made again, and the old state's walk patch lifted and the new one's stamped
//!    ([`crate::world::objects::walk_patch`]).
//! 4. The transition's end ([`placeable_animation_done`], 0x0074D200) makes the placeable usable again, and removes a
//!    dead one whose type is removed when dead.
//!
//! The at-once change (the model's arrival, a conversation letting it go, a load) plays the state's idle with no
//! transition and destroys a dead placeable of a type removed when dead at once.

use super::walk_patch::PatchWrite;
use crate::world::World;
use crate::world::game::Data;

#[cfg(test)]
pub(crate) mod contract_support;
mod records;
pub mod saved;
mod state_machine;
mod transitions;

#[cfg(test)]
mod contract_tests;

pub use records::{Container, Durability, Key, Labels, Lock, NO_ROOM, Rooms, Trap, TrapChecks};
pub use state_machine::{Look, StateRow};
pub use transitions::removed_when_dead;
pub use transitions::{
    action_unless_plot, base_type, base_type_of, is_usable_now, placeable_action, placeable_animation_done, state_of,
};
pub(crate) use transitions::{for_script_set_placeable_state, state_row};
pub(crate) use transitions::{placeable_action_result, set_placeable_state, snap_to_current_state};

use bevy_ecs::reflect::ReflectComponent;

/// The run-time words of a placeable (`CCPlaceable`): its state and what follows it. Only a placeable holds one (a
/// component of its entity, [`World::placeable`]), with its template's fields as its records (its lock, trap,
/// container, durability, rooms and labels).
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::component::Component, bevy_reflect::Reflect)]
#[reflect(Component)]
pub struct Placeable {
    /// The row of its state table it is in (+0x658), what GetPlaceableState answers.
    state: i32,
    /// The action the use under way asked for (+0x68C), what GetPlaceableAction answers; 0 for none.
    action_in_use: i32,
    /// A transition that does not loop is playing (+0x6CC): while it plays the placeable cannot be used.
    transition_playing: bool,
    /// Its collision event is raised (+0x6CD): set by `RaisePlaceableCollisionEvent` (0x0074DAA0), cleared by each
    /// `AIUpdate` (0x0074D8C0 at 0x0074D9D0), so the placeable raises once between two of its updates.
    pub(crate) collision_event_raised: bool,
    /// A door's state change is under way (+0x6B0, a dword): set by `ForScript_SetPlaceableState` (0x0074F9D0) for a
    /// placeable whose BaseType is a door's (`CMP byte [ESI+0x638], 1` at 0x0074F9FD, the store at 0x0074FA06),
    /// whatever the change plays and at once or not, and cleared where its animation ends (`OnAnimationEvent`
    /// 0x0074C360, the animation-done event 13). Its one reader is the physics trigger report's stay
    /// ([`crate::game::traps::controller_stays`]). Off as made.
    door_moving: bool,
    /// The trap's detected word (+0x5EC), as SetTrapDetected stored it: the glow and the walk grid's placeable counter
    /// follow it.
    trap_detected: i32,
    /// What the model was last asked to play, and how many times it has been asked: the host plays each ask once.
    #[reflect(ignore)]
    look: Option<Look>,
    looks: u32,
    /// The collision mask (+0x6D8): its model's physics object's groups mask, taken as the model enters the scene
    /// (`AddToScene` 0x0074F7A0); none is the constructor's -1, which keeps a placeable that is not a door off the walk
    /// grid.
    collision_mask: Option<u32>,
    /// Its collision written open by its death: `SetCurrentHealth` (0x0074E8E0) calls `SetCollisionBlocking(0)`
    /// (0x0074E92A) for a type removed when dead, door or not, and a door keeps that mask until `UpdateDoorCollision`
    /// (0x0074E850) writes its state's again. Off as made.
    pub(crate) collision_opened_by_death: bool,
    /// The angle it is turning to (+0x6DC, a float, the engine's degrees; `SetFacingAngle` 0x0074BB10): 0.0 as made
    /// (`InitFields` 0x0074EA90, FLDZ stored at 0x0074EF8C).
    pub(crate) turn_target: f32,
    /// Whether it is turning to [`Self::turn_target`] (+0x6E0): off as made (0x0074EFAC).
    pub(crate) turning: bool,
    /// The darkness of the room it stands in as last given to its model (+0x65C, a float): 0.0 as made (FLDZ stored at
    /// 0x0074EE12), kept by `AIUpdate` (0x0074D8C0) on a change.
    pub(crate) room_darkness: f32,
    /// Its lock and key.
    #[reflect(ignore)]
    pub lock: Lock,
    /// Its trap.
    #[reflect(ignore)]
    pub trap: Trap,
    /// What it holds as a container.
    #[reflect(ignore)]
    pub container: Container,
    /// Its health.
    #[reflect(ignore)]
    pub durability: Durability,
    /// The rooms it stands between.
    #[reflect(ignore)]
    pub rooms: Rooms,
    /// What its pointer and popup show.
    #[reflect(ignore)]
    pub labels: Labels,
    /// Its BaseType (+0x638, a byte: 0 as made, 0x0074ED29), as the host read it at its template's load; none where the
    /// host gave none, when GetPlaceableBaseType reads the table itself.
    pub base_type: Option<i32>,
    /// Its first entry (+0x6D0): 0 as made (0x0074ECB0).
    pub lifecycle: crate::world::state::object::Lifecycle,
    /// Whether it has no model: its appearance's ModelName is empty (a body bag's too), so its model holder never
    /// answers one (`CCObject::GetAnimation` 0x0069A000, the `CALL EAX` of slot 0x60 at 0x00697F4A in `SaveToStruct`
    /// 0x00697EE0). Off as made; set by the host that draws it, which reads the appearance.
    pub no_model: bool,
    /// Its model has been made ready (+0x6D4, a byte: 0 as made, 0x00750CE0), as `OnModelReady` (0x00751FB0) stores
    /// it last ([`crate::world::objects::placeables::on_model_ready`]). The exe calls that once for a model's load,
    /// whichever areas of its list are shown after; the host draws a kept area's placeables again each time the area
    /// is shown, and reads this so as not to make such a model ready a second time (which would set a door's or a
    /// lever's state at once again, over a transition a script started since). The exe reads the byte nowhere but the
    /// copy (0x007525A4), and writes it in two more places that are not kept: 1 where a load ends with no model
    /// (`FinishLoad` 0x007528D0) and 0 where `LoadModel` (0x00752600) lets a model of another name go
    /// (`ReleaseAnimationState` 0x0074BB90). So a body bag's stays off until its corpse's model is made ready.
    pub(crate) load_finished: bool,
    /// Its use points (+0x698): where its model's use-point nodes stood, in the game's space, when the model was made
    /// (`CCPlaceable::CollectNodePoints` 0x00751EA0,
    /// [`collect_node_points`](super::placeables::collect_node_points)), in the model's order; none as made. Nothing
    /// moves them after: a placeable moved since keeps the points of where it was made.
    pub use_points: Vec<crate::math::Vec3>,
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

    /// Whether a door's state change is under way (+0x6B0).
    pub fn door_moving(&self) -> bool {
        self.door_moving
    }

    /// Whether its model has been made ready (+0x6D4 as `OnModelReady` 0x00751FB0 stores it).
    pub fn load_finished(&self) -> bool {
        self.load_finished
    }

    /// The door's moving word stored (+0x6B0): the state change sets it, the animation's end clears it.
    pub(crate) fn set_door_moving(&mut self, moving: bool) {
        self.door_moving = moving;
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
    /// ([`crate::world::objects::placeables::on_model_ready`]).
    pub fn load(&mut self, state: i32) {
        self.state = state;
        self.action_in_use = 0;
        self.transition_playing = false;
    }

    /// The trap's detected word as a save stores it (field 0x3F83, read by `LoadFromStruct` 0x0074FE30); the walk
    /// grid's count is applied again by the areas' restore (`RestoreState` 0x007500D0, [`World::set_walk_grid`]).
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

    /// The state change's own words, in the exe's order (0x0074F9D0): the model asked to play `look`; for a transition,
    /// the transition byte set when it does not loop and cleared when it does (`loops`: none where there is no
    /// transition clip, which leaves the byte); the state stored.
    pub(super) fn change(&mut self, look: Look, loops: Option<bool>, state: i32) {
        self.look = Some(look);
        self.looks = self.looks.wrapping_add(1);
        if let Some(loops) = loops {
            self.transition_playing = !loops;
        }
        self.state = state;
    }
}

impl World {
    /// A placeable's state machine and records (`CCPlaceable`'s, as `GetPlaceableById` (0x005D5B40) finds them), the
    /// part of the object of id `id`: none for an id naming no object and for an object of another kind.
    pub fn placeable(&self, id: u32) -> Option<&Placeable> {
        self.part(id)
    }

    /// [`World::placeable`], to change it: the part is marked changed, not the object.
    pub fn placeable_mut(&mut self, id: u32) -> Option<&mut Placeable> {
        self.part_mut(id)
    }

    /// `CCPlaceable::ForScript_SetTrapDetected(detected, force)` (0x0074FBD0): nothing for the flag the trap has unless
    /// forced; else the flag (+0x5EC) stored, then any value but 0 counts the trap's patch and 0 takes the count off.
    /// The glow is drawn from the flag. A flag changed from one value other than 0 to another counts again.
    pub(crate) fn for_script_set_trap_detected(&mut self, placeable: u32, detected: i32, force: bool) {
        let Some(p) = self.placeable_mut(placeable) else {
            return;
        };
        if !force && p.trap_detected == detected {
            return;
        }
        p.trap_detected = detected;
        let write = if detected != 0 {
            PatchWrite::Stamp
        } else {
            PatchWrite::Lift
        };
        self.count_trap_patch(placeable, write);
    }

    /// `CCPlaceable::AddToScene` (0x0074F7A0), its walk grid's part: where the collision mask is still the
    /// constructor's -1 and the model has a physics object, the mask becomes the object's groups mask and the current
    /// state's patch is stamped (0x0074F867), with no test of activity. A placeable whose type has no model keeps -1.
    pub(crate) fn add_to_scene_walk_patch(&mut self, tables: &dyn Data, o: u32) {
        let Some(appearance) = self.model_state(o).map(|m| m.appearance) else {
            return;
        };
        let Some(p) = self.placeable_mut(o).filter(|p| p.collision_mask.is_none()) else {
            return;
        };
        let Some(mask) = tables.placeable_groups_mask(appearance) else {
            return;
        };
        p.collision_mask = Some(mask);
        self.apply_current_walk_patch(o, PatchWrite::Stamp);
    }
}
