//! `CCPlaceable`'s records, each a concern of the fields `CCPlaceable::InitFields` (0x0074EA90) makes (EBX is 0 and
//! EBP -1 there), plus path-based record access on [`Placeable`].

use super::Placeable;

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
#[derive(Clone, Debug, PartialEq, Eq, bevy_reflect::Reflect)]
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

impl Container {
    /// The creature appearance of a bag whose corpse has decayed: no body bag any more (+0x600 clear) and still its
    /// creature's (+0x664 not -1), the bag whose load asks for the corpse's model (`FinishLoad` 0x007528D0, the test of
    /// +0x664 before `GetBodyBagModelName` 0x0074CB80), or with its creature's appearance cached (+0x668), which
    /// `InitBodyBagFromCreature` (0x007526F0) loaded the corpse model of; none for any other placeable. The appearance
    /// is the cached one, 0 where none was cached (a creature of appearance 0, or a save without the word): its row
    /// names no corpse model, so the bag is the bone pile ([`crate::world::doors::body_bag_model_name`]).
    pub fn decayed_appearance(&self) -> Option<i32> {
        (self.is_body_bag == 0 && (self.lootable_object.is_some() || self.body_bag_appearance != 0))
            .then_some(self.body_bag_appearance)
    }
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
    // save writes it as `!= 0` (0x0074D600): its save label is the class's ([`super::saved::BODY_BAG`]).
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

#[cfg(test)]
mod tests {
    use super::Container;

    /// A container that is a body bag or not, with its creature or none, and the appearance cached.
    fn container(is_body_bag: i32, lootable_object: Option<u32>, body_bag_appearance: i32) -> Container {
        Container {
            is_body_bag,
            lootable_object,
            body_bag_appearance,
            ..Container::default()
        }
    }

    /// `FinishLoad` (0x007528D0) asks for the corpse's model of a placeable that is no body bag (+0x600) and has its
    /// creature (+0x664 not -1), whatever appearance it cached: with none cached (0) the bag is still its corpse,
    /// which `GetBodyBagModelName` (0x0074CB80) names the bone pile.
    #[test]
    fn a_bag_with_its_creature_and_no_cached_appearance_is_still_its_corpse() {
        assert_eq!(container(0, Some(7), 0).decayed_appearance(), Some(0));
        assert_eq!(container(0, Some(7), 12).decayed_appearance(), Some(12));
    }

    /// A body bag still (+0x600 set) loads no model, with its creature and an appearance cached or not; a placeable
    /// with neither a creature nor an appearance is no bag at all.
    #[test]
    fn a_body_bag_and_a_plain_container_have_no_corpse() {
        assert_eq!(container(1, Some(7), 12).decayed_appearance(), None);
        assert_eq!(container(1, None, 0).decayed_appearance(), None);
        assert_eq!(container(0, None, 0).decayed_appearance(), None);
    }

    /// A bag `InitBodyBagFromCreature` (0x007526F0) dressed keeps the appearance it cached (+0x668) as its corpse's.
    #[test]
    fn a_bag_dressed_as_its_corpse_keeps_the_cached_appearance() {
        assert_eq!(container(0, None, 5).decayed_appearance(), Some(5));
    }
}
