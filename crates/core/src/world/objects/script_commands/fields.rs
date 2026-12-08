use crate::scripting::commands::names::{
    GET_NAME_STRREF, GET_PLACEABLE_ACTION, GET_PLACEABLE_AUTO_REMOVE_KEY, GET_PLACEABLE_BASE_TYPE,
    GET_PLACEABLE_KEY_REQUIRED, GET_PLACEABLE_KEY_TAG, GET_PLACEABLE_PICK_LOCK_LEVEL, GET_PLACEABLE_POPUP_TEXT,
    GET_PLACEABLE_STATE, GET_PLACEABLE_TREASURE_CATEGORY, GET_PLACEABLE_TREASURE_RANK, GET_TRAP_DETECTION_DIFFICULTY,
    GET_TRAP_DISARM_DIFFICULTY, PRINT_INTEGER, SET_PLACEABLE_ACTION_RESULT, SET_PLACEABLE_STATE, SET_TRAP_DETECTED,
};
/// A placeable's or trap's int field by its getter's number (and setter's, 0 for none), its path
/// in the object's records ([`crate::world::state::object::Object::field`]) and its default.
pub(crate) const FIELDS: &[(u16, u16, &str, i32)] = &[
    // GetPlaceableTreasureRank 0x0065F220 (+0x6BC), GetPlaceableTreasureCategory 0x0065F280 (+0x6C0).
    // The placeable's own fields, apart from a creature's rank and category.
    (
        GET_PLACEABLE_TREASURE_RANK,
        0,
        crate::world::objects::placeables::TREASURE_RANK,
        0,
    ),
    (
        GET_PLACEABLE_TREASURE_CATEGORY,
        0,
        crate::world::objects::placeables::TREASURE_CATEGORY,
        0,
    ),
    // AutoRemoveKey and PickLock: every placeable has its constructor's values from its making (its `Lock`'s
    // `Default`). GetPlaceableAutoRemoveKey 0x0065F020 (+0x5E8), GetPlaceableKeyRequired 0x0065F080 (+0x5E4),
    // GetPlaceablePickLockLevel 0x0065F1C0 (+0x5E0): each by `GetPlaceableById`, 0 for anything else.
    (GET_PLACEABLE_AUTO_REMOVE_KEY, 0, "placeable.lock.key.auto_remove", 0),
    (GET_PLACEABLE_PICK_LOCK_LEVEL, 0, "placeable.lock.pick_lock", 0),
    (GET_PLACEABLE_KEY_REQUIRED, 0, "placeable.lock.key_required", 0),
    (GET_TRAP_DISARM_DIFFICULTY, 0, "placeable.trap.checks.disarm", 0),
    (GET_TRAP_DETECTION_DIFFICULTY, 0, "placeable.trap.checks.detection", 0),
    (PRINT_INTEGER, 751, "map_marker.plot_giver", 0),
    // SetPlaceableHealth 0x0065A250 (`script_commands::set_health`: the object's slot 0x124, a creature's or a
    // placeable's).
    (PRINT_INTEGER, 234, HEALTH_PATH, 0),
    // Its name's string id; -1 where the host gives none.
    (GET_NAME_STRREF, 0, "name.strref", -1),
];

/// The fields a placeable alone has: the getters answer 0 and the setter does nothing for anything else. The trap's
/// (GetTrapDetectionDifficulty, GetTrapDisarmDifficulty, SetTrapDetected), a trigger's trap too (DAOLib
/// dev/script_commands/inventory.md, 0x00668A20 and 0x0074FBD0; SetTrapDetected's walk-grid patch for the pathfinder,
/// 0x0074E5E0, is the grid's, `WalkGrid::for_script_set_trap_detected`, applied by the host from the state); and the
/// placeable's own (placeables.md, each by `GetPlaceableById`): its state (-1 for anything else, `NOT_PLACEABLE`), base
/// type, AutoRemoveKey, KeyRequired, KeyName, PickLock, Rank, TreasureCategory and LocPopupText. SetPlaceableState
/// (0x0065EE60) finds its object with `GetPlaceableById` (0x005D5B40, the `JZ` at 0x0065EEA6) and leaves anything else
/// alone, as SetPlaceableActionResult (0x0065EEC0, the `JZ` at 0x0065EF2E) does; GetPlaceableAction (0x0065EF60, the
/// `JZ` at 0x0065EF94) answers 0 for anything else.
pub(crate) const PLACEABLE_ONLY: &[u16] = &[
    SET_PLACEABLE_ACTION_RESULT,
    GET_PLACEABLE_ACTION,
    GET_TRAP_DETECTION_DIFFICULTY,
    GET_TRAP_DISARM_DIFFICULTY,
    SET_TRAP_DETECTED,
    GET_PLACEABLE_STATE,
    SET_PLACEABLE_STATE,
    GET_PLACEABLE_BASE_TYPE,
    GET_PLACEABLE_AUTO_REMOVE_KEY,
    GET_PLACEABLE_KEY_REQUIRED,
    GET_PLACEABLE_KEY_TAG,
    GET_PLACEABLE_PICK_LOCK_LEVEL,
    GET_PLACEABLE_TREASURE_RANK,
    GET_PLACEABLE_TREASURE_CATEGORY,
    GET_PLACEABLE_POPUP_TEXT,
];

/// The fields whose getters answer 0 for anything not a `CCObject` (GetNameStrref; HasConversation's own handler
/// alike).
pub(crate) const OBJECT_ONLY: &[u16] = &[GET_NAME_STRREF];

/// What `GetPlaceableState` (0x0065F590, placeables.md) answers for an object that is not a
/// placeable.
pub(crate) const NOT_PLACEABLE: i32 = -1;

/// A placeable's text field by its getter's number and its path in the placeable's records.
// GetPlaceablePopupText 0x0065F2E0 (LocPopupText +0x5B8), GetPlaceableKeyTag 0x0065F0E0 (KeyName +0x574).
pub(crate) const TEXTS: &[(u16, &str)] = &[
    (GET_PLACEABLE_POPUP_TEXT, "placeable.labels.popup"),
    (156, "placeable.lock.key.name"),
];

/// The placeable's health's path in its records: SetPlaceableHealth's row, which goes through the health's setter.
pub(crate) const HEALTH_PATH: &str = "placeable.durability.health";
