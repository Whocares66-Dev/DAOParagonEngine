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
//! 2. The script answers with SetPlaceableActionResult ([`Functions::set_placeable_action_result`], 0x0074FC10): on
//!    success the row's result for that action becomes the state; the action in use is cleared either way.
//! 3. A state change ([`Functions::for_script_set_placeable_state`], 0x0074F9D0) makes all its effects before it
//!    returns: the transition asked of the model ([`Look`]), the state stored, a door's collision and fade
//!    ([`door::update_door_collision`]), a state that offers no action made not interactive, the action labels
//!    made again, and the old state's walk patch lifted and the new one's stamped
//!    ([`crate::world::objects::walk_patch`]).
//! 4. The transition's end ([`placeable_animation_done`], 0x0074D200) makes the placeable usable again, and removes a
//!    dead one whose type is removed when dead.
//!
//! The at-once change (the model's arrival, a conversation letting it go, a load) plays the state's idle with no
//! transition and destroys a dead placeable of a type removed when dead at once.

use super::door;
use super::placeables;
use crate::game::Game;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::game::Data;
use crate::world::objects::walk_patch::PatchWrite;
use crate::world::state::object::ObjectType;

#[cfg(test)]
pub(crate) mod contract_support;
pub mod saved;

#[cfg(test)]
mod contract_tests;

/// The run-time words of a placeable (`CCPlaceable`): its state and what follows it. Only a placeable holds one (a
/// component of its entity, [`World::placeable`]), with its template's fields as its records (its lock, trap,
/// container, durability, rooms and labels).
#[derive(Clone, Debug, Default, PartialEq, bevy_ecs::component::Component)]
pub struct Placeable {
    /// The row of its state table it is in (+0x658), what GetPlaceableState answers.
    state: i32,
    /// The action the use under way asked for (+0x68C), what GetPlaceableAction answers; 0 for none.
    action_in_use: i32,
    /// A transition that does not loop is playing (+0x6CC): while it plays the placeable cannot be used.
    transition_playing: bool,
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
    /// Its lock and key.
    pub lock: Lock,
    /// Its trap.
    pub trap: Trap,
    /// What it holds as a container.
    pub container: Container,
    /// Its health.
    pub durability: Durability,
    /// The rooms it stands between.
    pub rooms: Rooms,
    /// What its pointer and popup show.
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
    /// Its use points (+0x698): where its model's use-point nodes stood, in the game's space, when the model was made
    /// (`CCPlaceable::CollectNodePoints` 0x00751EA0,
    /// [`collect_node_points`](placeables::collect_node_points)), in the model's order; none
    /// as made. Nothing moves them after: a placeable moved since keeps the points of where it was made.
    pub use_points: Vec<crate::math::Vec3>,
}

// `CCPlaceable`'s records, each a concern of the fields `CCPlaceable::InitFields` (0x0074EA90) makes: EBX is 0 and EBP
// -1 there.

/// A placeable's lock (`CCPlaceable`): how hard it is to pick and whether a key opens it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lock {
    /// PickLock (+0x5E0): 10 as made (0x0074ECC8).
    pub pick_lock: i32,
    /// KeyRequired (+0x5E4), the word as stored (GetPlaceableKeyRequired answers it whole), a key needed where it is
    /// not 0: 0 as made (0x0074ECD2).
    pub key_required: i32,
    /// The key that opens it.
    pub key: Key,
}

impl Default for Lock {
    fn default() -> Self {
        Self {
            pick_lock: PICK_LOCK_MADE,
            key_required: 0,
            key: Key::placeable(),
        }
    }
}

/// The AutoRemoveKey a placeable is made with (`MOV EAX, 0x1` at 0x0074EC77, stored at 0x0074EC82).
const AUTO_REMOVE_MADE: i32 = 1;

/// The lock a placeable is made with (`MOV dword ptr [ESI + 0x5e0], 0xa` at 0x0074ECC8).
const PICK_LOCK_MADE: i32 = 10;

crate::record! { Lock {
    // ReadFields 0x00750370 "PickLock"; SaveToStruct 0x0074D600 and LoadFromStruct 0x0074FE30 16258, where PLC1 has it.
    pick_lock: Int, template "PickLock" I32, save OBJECT_PICK_LOCK I32;
    // Not in the save.
    key_required: Int, template "KeyRequired" U8;
    key: Record;
} }

/// The key that opens a lock: its tag and whether a use takes it from the user. The placeable's and the trigger's
/// (`CCTrigger` +0x460, +0x47C) are the same pair, each made by its own class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// KeyName (`CCPlaceable` +0x574, `CCTrigger` +0x460): empty as made.
    pub name: String,
    /// AutoRemoveKey (`CCPlaceable` +0x5E8, `CCTrigger` +0x47C), the word as stored (GetPlaceableAutoRemoveKey answers
    /// it whole), the key taken where it is not 0.
    pub auto_remove: i32,
}

impl Key {
    /// A placeable's key as `CCPlaceable::InitFields` (0x0074EA90) makes it: no tag, removed on use (`MOV EAX, 0x1` at
    /// 0x0074EC77, stored at 0x0074EC82).
    pub fn placeable() -> Self {
        Self {
            name: String::new(),
            auto_remove: AUTO_REMOVE_MADE,
        }
    }

    /// A trigger's key as `CCTrigger::CCTrigger` (0x0079B0B0) makes it: no tag (+0x460, the empty wstring of
    /// 0x0079B133), not removed on use (+0x47C stored 0 at 0x0079B150). `CCTrigger::ReadFields` (0x007993C0) reads
    /// KeyName over it and AutoRemoveKey where the struct has one.
    pub fn trigger() -> Self {
        Self {
            name: String::new(),
            auto_remove: 0,
        }
    }
}

crate::record! { Key {
    // ReadFields 0x00750370; neither is in the save.
    name: Text, template "KeyName" Text;
    auto_remove: Int, template "AutoRemoveKey" U8;
} }

/// A placeable's trap (`CCPlaceable`): whether it is trapped and how hard the trap is to find and to disarm.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Trap {
    /// TrapFlag (+0x628), the byte as read; a use of a placeable holding 1 springs the trap: 0 as made (0x0074EE99).
    pub flag: i32,
    /// Its checks.
    pub checks: TrapChecks,
}

crate::record! { Trap {
    // ReadFields 0x00750370 "TrapFlag"; not in the save.
    flag: Int, template "TrapFlag" U8;
    checks: Record;
} }

/// A trap's difficulties, the placeable's and the trap trigger's alike (`CCPlaceable` +0x644, +0x648; `CCTriggerTrap`
/// +0x518, +0x51C).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrapChecks {
    /// TrapDetection (+0x644): 0 as made (0x0074EE93).
    pub detection: i32,
    /// TrapDisarm (+0x648): 0 as made (0x0074EE9F).
    pub disarm: i32,
}

crate::record! { TrapChecks {
    // The placeable's labels (ReadFields 0x00750370; LoadFromStruct 0x0074FE30 and SaveToStruct 0x0074D600 where PLC1
    // has them). The trap trigger's are its class's own (AREA_TRIGGER_DC_DETECT_CHECK 16105, 16106), named at its turn.
    detection: Int, template "TrapDetection" I32, save OBJECT_DC_DETECT_CHECK I32;
    disarm: Int, template "TrapDisarm" I32, save OBJECT_DC_DISARM_CHECK I32;
} }

/// What a placeable holds as a container (`CCPlaceable`): whether it is a body bag and whose, whether it may be added
/// to or goes when emptied, and the treasure its loot is rolled by.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    /// IsBodyBag (+0x600), the dword `SetIsBodyBag` stores as given (0x0074BD8C), a body bag where it is not 0: 0 as
    /// made (0x0074ECF0).
    pub is_body_bag: i32,
    /// DieWhenEmpty (+0x614): off as made (0x0074ECFC).
    pub die_when_empty: bool,
    /// Whether nothing may be put in it (+0x618): on as made (0x0074EC94), so a container emptied before it is ever
    /// opened so is made not interactive (`HandleEmptiedContainer` 0x0074E710); only `OpenInventory` clears it, and the
    /// save does not keep it (`SaveToStruct` 0x0074D600 writes no +0x618).
    pub cannot_add_items: bool,
    /// The creature whose body bag it is (+0x664): OBJECT_INVALID as made (0x0074EED0), none.
    pub lootable_object: Option<u32>,
    /// The body bag's appearance as `GetBodyBagModelName` cached it (+0x668, a word): 0 as made (0x0074EED6), none
    /// cached.
    pub body_bag_appearance: i32,
    /// Rank (+0x6BC), the treasure's rank: 0 as made (0x0074EF94).
    pub treasure_rank: i32,
    /// TreasureCategory (+0x6C0): 0 as made (0x0074EF9A).
    pub treasure_category: i32,
}

impl Default for Container {
    fn default() -> Self {
        Self {
            is_body_bag: 0,
            die_when_empty: false,
            cannot_add_items: true,
            lootable_object: None,
            body_bag_appearance: 0,
            treasure_rank: 0,
            treasure_category: 0,
        }
    }
}

crate::record! { Container {
    // Both reads hand it to SetIsBodyBag (0x0074BD70: ReadFields at 0x00750696, LoadFromStruct at 0x0074FF15), and the
    // save writes it as `!= 0` (0x0074D600): its save label is the class's ([`saved::BODY_BAG`]).
    is_body_bag: Int, template "IsBodyBag" U8, setter IS_BODY_BAG;
    // One set makes the container take nothing more (0x0075081B), the template load's code; not in the save.
    die_when_empty: Flag, template "DieWhenEmpty" U8, setter DIE_WHEN_EMPTY;
    // OpenInventory's alone; not in the template or the save.
    cannot_add_items: Flag;
    // Read whatever the flag (0x0074FF30), written always (0x0074D600).
    lootable_object: Object, template "LootableObjectId" U32, save LOOTABLE_OBJECT_ID U32;
    // Not in the template; where PLC1 has it in the save (0x0074FFB1).
    body_bag_appearance: Int, save OBJECT_LOOTABLE_CREATURE_APPEARANCE_TYPE U16;
    // ReadFields' "Rank" (the label at 0x00B10754) and "TreasureCategory"; the save's where PLC1 has them.
    treasure_rank: Int, template "Rank" I32, save OBJECT_RANK I32;
    treasure_category: Int, template "TreasureCategory" I32, save OBJECT_TREASURE_GROUP I32;
} }

/// A placeable's health (`CCPlaceable`), which a placeable keeps itself where a creature has its Health property.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Durability {
    /// Its health (+0x66C), `SetCurrentHealth`'s: 0 as made (0x0074EEC4).
    pub health: i32,
    /// MaxHealth (+0x670): 0 as made (0x0074EECA).
    pub max_health: i32,
}

crate::record! { Durability {
    // Both handed to the class's setters: the template reads them as SHORT (0x00750370, the labels at 0x00B1BF14 and
    // 0x00B069E4), the save as Int32 (LoadFromStruct 0x0074FE30, SaveToStruct 0x0074D600).
    health: Int, template "Health" I16, save OBJECT_HEALTH I32, setter HEALTH;
    max_health: Int, template "MaxHealth" I16, save OBJECT_MAX_HEALTH I32, setter MAX_HEALTH;
} }

/// The rooms a placeable stands between and how the party has seen them (`CCPlaceable`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rooms {
    /// The first of its RoomIDs (+0x6A8): -1 as made (0x0074EEFD), none.
    pub room_1: i32,
    /// The second (+0x6AC): -1 as made (0x0074EF03).
    pub room_2: i32,
    /// Its rooms' state as its last update stored it (+0x6E4, `SetRoomSeenState` 0x0074BDE0), worked out again each
    /// update and kept nowhere else: in view as made (`InitFields` 0x0074EA90 stores 1 at 0x0074EFB2), so a placeable
    /// is pickable before its first update, and a first update that finds it in view changes nothing.
    pub seen: crate::world::rooms::RoomSeen,
}

impl Default for Rooms {
    fn default() -> Self {
        Self {
            room_1: NO_ROOM,
            room_2: NO_ROOM,
            seen: crate::world::rooms::RoomSeen::InView,
        }
    }
}

/// A RoomIDs entry that names no room (the EBP of `InitFields`, -1).
pub const NO_ROOM: i32 = -1;

crate::record! { Rooms {
    // ReadFields 0x00750370 "RoomID1", "RoomID2"; not in the save (the engine takes them from the area's instance).
    room_1: Int, template "RoomID1" I32;
    room_2: Int, template "RoomID2" I32;
} }

/// What a placeable's pointer and popup show (`CCPlaceable`): its popup text and its two action labels, each a
/// talk-table string.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Labels {
    /// LocPopupText (+0x5B8).
    pub popup: crate::world::state::object::TlkString,
    /// The primary action's label (+0x488).
    pub primary_action: crate::world::state::object::TlkString,
    /// The secondary action's label (+0x4BC).
    pub secondary_action: crate::world::state::object::TlkString,
}

crate::record! { Labels {
    // ReadFields 0x00750370 "LocPopupText" (ReadFieldCExoLocString, the LocString whole); not in the save.
    popup: Tlk, template "LocPopupText" Tlk;
    // RefreshActionLabels' (0x0074C760), made again from the state.
    primary_action: Tlk;
    secondary_action: Tlk;
} }

impl Placeable {
    /// The placeable's records, each by its name and as its fields' view.
    pub fn records(&self) -> Vec<(&'static str, crate::world::state::record::Value)> {
        use crate::world::state::record::{Value, view};
        vec![
            ("lock", Value::Record(view(&self.lock))),
            ("trap", Value::Record(view(&self.trap))),
            ("container", Value::Record(view(&self.container))),
            ("durability", Value::Record(view(&self.durability))),
            ("rooms", Value::Record(view(&self.rooms))),
            ("labels", Value::Record(view(&self.labels))),
            ("base_type", Value::MaybeInt(self.base_type)),
            ("lifecycle", Value::Record(view(&self.lifecycle))),
            ("no_model", Value::Flag(self.no_model)),
        ]
    }

    /// One field of the placeable's records stored by its path (`lock.pick_lock`), as
    /// [`crate::world::state::record::set`] stores one; false for a path no record of the placeable has.
    pub fn set_field(&mut self, path: &str, value: crate::world::state::record::Value) -> bool {
        use crate::world::state::record::{Value, set};
        let (name, rest) = path.split_once('.').unwrap_or((path, ""));
        match name {
            "lock" => set(&mut self.lock, rest, value),
            "trap" => set(&mut self.trap, rest, value),
            "container" => set(&mut self.container, rest, value),
            "durability" => set(&mut self.durability, rest, value),
            "rooms" => set(&mut self.rooms, rest, value),
            "labels" => set(&mut self.labels, rest, value),
            "lifecycle" => set(&mut self.lifecycle, rest, value),
            "base_type" => match value {
                Value::Int(v) | Value::MaybeInt(Some(v)) => {
                    self.base_type = Some(v);
                    true
                }
                _ => false,
            },
            "no_model" => match value.as_flag() {
                Some(b) => {
                    self.no_model = b;
                    true
                }
                None => false,
            },
            _ => false,
        }
    }

    /// The value of a field of the placeable's records by its path, as [`Self::set_field`] names it.
    pub fn field(&self, path: &str) -> Option<crate::world::state::record::Value> {
        use crate::world::state::record::get;
        let (name, rest) = path.split_once('.').unwrap_or((path, ""));
        match name {
            // Read a nested field directly to avoid building the whole key or checks record.
            "lock" if let Some(field) = rest.strip_prefix("key.") => get(&self.lock.key, field),
            "lock" => get(&self.lock, rest),
            "trap" if let Some(field) = rest.strip_prefix("checks.") => get(&self.trap.checks, field),
            "trap" => get(&self.trap, rest),
            "container" => get(&self.container, rest),
            "durability" => get(&self.durability, rest),
            "rooms" => get(&self.rooms, rest),
            "labels" => get(&self.labels, rest),
            "lifecycle" => get(&self.lifecycle, rest),
            "base_type" => Some(crate::world::state::record::Value::MaybeInt(self.base_type)),
            "no_model" => Some(crate::world::state::record::Value::Flag(self.no_model)),
            _ => None,
        }
    }
}

/// What a state change asks of the placeable's model (`ForScript_SetPlaceableState` 0x0074F9D0, the play calls at
/// 0x0074FA3E and 0x0074FA9E): the transition \[from\]\[to\] then the idle \[to\]\[to\], or the idle alone at once.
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

    /// Whether a door's state change is under way (+0x6B0).
    pub fn door_moving(&self) -> bool {
        self.door_moving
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
    /// ([`Functions::on_model_ready`]).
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

    /// `ForScript_SetTrapDetected` (0x0074FBD0), the word's side: stored; whether it changed. The glow is drawn from
    /// the word; the walk grid's count is [`World::for_script_set_trap_detected`]'s.
    pub(crate) fn set_trap_detected(&mut self, detected: i32) -> bool {
        std::mem::replace(&mut self.trap_detected, detected) != detected
    }

    /// `AddToScene` (0x0074F7A0): the model's groups mask taken where the mask is still the constructor's; whether it
    /// was.
    pub(crate) fn take_collision_mask(&mut self, groups_mask: u32) -> bool {
        let first = self.collision_mask.is_none();
        if first {
            self.collision_mask = Some(groups_mask);
        }
        first
    }

    /// The state change's own words, in the exe's order (0x0074F9D0): the model asked to play `look`; for a transition,
    /// the transition byte set when it does not loop and cleared when it does (`loops`: none where there is no
    /// transition clip, which leaves the byte); the state stored.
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

/// The "no result" of a row (0xFFFF, `PlaceableStateTable::GetActionResult` 0x00A3BB16): a table's -1 read as its 16
/// bits.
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

    /// Whether the state blocks sight (BlockVis): a door between rooms cuts their sight in it (`DoorBlocks`
    /// 0x0074BCC0).
    pub fn blocks_sight(&self) -> bool {
        self.blocks_sight
    }

    /// The state the success of `action` leads to (`PlaceableStateTable::GetActionResult` 0x00A3BB10): the first of the
    /// two actions equal to it (an action of 0, negative or past 16 bits matches none), its result or its variation's;
    /// none for no match or a result of 0xFFFF.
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

/// A placeable's row for a state (its current one by default): none where the tables or its type's state table are not
/// at hand.
pub(crate) fn state_row(world: &World, data: Option<&dyn Data>, o: u32, state: Option<i32>) -> Option<StateRow> {
    world.get(o)?;
    let state = state.unwrap_or_else(|| state_of(world.placeable(o)));
    data?
        .placeable_state(world.model_state(o)?.appearance, state)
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
    let appearance = world.model_state(o).map_or(0, |m| m.appearance);
    if world.get(o).is_none_or(|p| p.kind != ObjectType::Placeable) {
        return;
    }
    if let Some(placeable) = world.placeable_mut(o) {
        placeable.transition_playing = false;
        // The same event in `OnAnimationEvent` (0x0074C360, case 13): a door's moving word cleared. Only a door's is
        // ever set, so the exe's BaseType test there changes nothing.
        placeable.set_door_moving(false);
    }
    if world.health_of(o) <= 0 && removed_when_dead(data, appearance) {
        crate::world::objects::scene::set_visibility_target(world, o, false);
        crate::world::destroy::queue(world, o, DEAD_REMOVAL_DELAY_MS);
    }
}

/// The rules' table of placeable types, `placeable_types` (93).
const PLACEABLE_TYPES: i32 = 93;

/// How long after its last animation ends a dead placeable of a type removed when dead is destroyed (the 3000 ms
/// `ForScript_DestroyObject` is given at 0x0074D234), in milliseconds.
const DEAD_REMOVAL_DELAY_MS: i32 = 3000;

/// SetPlaceableState as the script commands call it (SETPLACEABLESTATE 0x0065EE60): a change that is not at once.
pub(crate) fn set_placeable_state(game: &mut Game<'_>, o: u32, state: i32) {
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
    let old = state_of(Some(p));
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
    // The area's rooms worked out again where the placeable names a room (0x0074FADB to 0x0074FAF7).
    let world = &*game.world;
    let named_room = [crate::world::rooms::ROOM_1, crate::world::rooms::ROOM_2]
        .iter()
        .any(|k| world.object_field(o, k).and_then(|v| v.word()).unwrap_or(-1) != -1);
    if let Some(area) = world.get(o).filter(|_| named_room).and(world.place(o)).map(|p| p.area) {
        game.world.mark_rooms_changed(area);
    }
    let stored = if (0..count).contains(&state) { state } else { 0 };
    if let Some(placeable) = game.world.placeable_mut(o) {
        placeable.change(look, loops, stored);
    }
    game.world.apply_walk_patch(o, old, PatchWrite::Lift);
    if game
        .world
        .place(o)
        .is_some_and(|p| p.area != crate::scripting::value::OBJECT_INVALID)
    {
        door::update_door_collision(game, o, false);
        game.world.apply_walk_patch(o, stored, PatchWrite::Stamp);
    }
    if state_row(game.world, game.tables, o, None).is_some_and(|row| !row.offers_an_action()) {
        crate::game::effects::shimmer::set_object_interactive(game, o, false);
    }
    placeables::refresh_action_labels(game, o, true);
}

/// `CCPlaceable::SnapToCurrentState` (0x0074FBC0): the state it is in applied again at once, as a conversation
/// letting the placeable go does (`Conversation::ReleaseLookAt` 0x007F2800).
pub(crate) fn snap_to_current_state(game: &mut Game<'_>, o: u32) {
    if let Some(state) = game.world.get(o).map(|_| state_of(game.world.placeable(o))) {
        for_script_set_placeable_state(game, o, state, true);
    }
}

/// `CCPlaceable::ForScript_SetPlaceableActionResult(action, success, variation)` (0x0074FC10): the script's answer
/// to a use. On success the state becomes the current row's result for `action` (the variation's when `variation`
/// is set); nothing changes when the row has not that action or its result is none. The action in use is cleared in
/// every case.
pub(crate) fn placeable_action_result(game: &mut Game<'_>, o: u32, action: i32, success: bool, variation: bool) {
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
pub(crate) fn set_trap_detected(game: &mut Game<'_>, o: u32, detected: i32) {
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
}
