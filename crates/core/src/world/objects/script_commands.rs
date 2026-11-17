//! The script functions of objects, by their numbers in script.ldf.

use super::{PLACEABLE_ACTION, PLACEABLE_STATE};
use crate::game::commands::{CommandData, JUMP_TO_LOCATION, Location};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    BEGIN_CONVERSATION, CHECK_LINE_OF_SIGHT_OBJECT, CHECK_LINE_OF_SIGHT_VECTOR, CLEAR_AMBIENT_DIALOGS, CREATE_OBJECT,
    DEPRECATED_GET_MAX_HEALTH, DESTROY_OBJECT, DIALOG_IS_AMBIENT, DO_AREA_TRANSITION, FILTER_OBJECTS_IN_SHAPE,
    GET_ANGLE_BETWEEN_OBJECTS, GET_AOE_FLAGS, GET_CLUSTER_CENTER, GET_CONVERSATION_ENTRY_PARAMETER,
    GET_CREATURES_IN_AOE, GET_HASHED_M2DA_INT, GET_LOCAL_ITEM_PROPERTY, GET_LOCAL_LOCATION, GET_LOCAL_PLAYER,
    GET_LOCAL_RESOURCE, GET_M2DA_ROW_ID_FROM_ROW_INDEX, GET_M2DA_ROWS, GET_MELEE_RING_POSITION, GET_NAME_STRREF,
    GET_OBJECTS_IN_AREA, GET_OBJECTS_IN_SHAPE, GET_ORIENTATION, GET_ORIENTATION_FROM_LOCATION, GET_PC_SPEAKER,
    GET_PLACEABLE_ACTION, GET_PLACEABLE_AUTO_REMOVE_KEY, GET_PLACEABLE_BASE_TYPE, GET_PLACEABLE_KEY_REQUIRED,
    GET_PLACEABLE_KEY_TAG, GET_PLACEABLE_PICK_LOCK_LEVEL, GET_PLACEABLE_POPUP_TEXT, GET_PLACEABLE_STATE,
    GET_PLACEABLE_TREASURE_CATEGORY, GET_PLACEABLE_TREASURE_RANK, GET_PLOT_ACTION_COUNT, GET_PLOT_ACTION_STATE,
    GET_PLOT_FLAG_REWARD_ID, GET_PLOT_GUID, GET_PLOT_SUMMARY, GET_SAFE_LOCATION, GET_TEAM,
    GET_TRAP_DETECTION_DIFFICULTY, GET_TRAP_DISARM_DIFFICULTY, GET_VISUAL_EFFECT_LOCATION, HAS_CONVERSATION,
    IS_DESTROYABLE, IS_IN_AOE, IS_IN_TRIGGER, IS_LOCATION_SAFE, IS_OBJECT_HOSTILE, PRINT_INTEGER, SET_AOE_FLAGS,
    SET_DESTROYABLE, SET_FACING_OBJECT, SET_FACING_POSITION, SET_LOCAL_ITEM_PROPERTY, SET_LOCAL_LOCATION,
    SET_LOCAL_PLAYER, SET_LOCAL_RESOURCE, SET_LOCATION_AREA, SET_LOCATION_FACING, SET_LOCATION_ORIENTATION,
    SET_LOCATION_POSITION, SET_NAME, SET_OBJECT_ACTIVE, SET_ORIENTATION, SET_PLACEABLE_ACTION_RESULT,
    SET_PLACEABLE_STATE, SET_PLOT_ACTION_COOLDOWN, SET_PLOT_ACTION_COUNT, SET_PLOT_ACTION_SET, SET_PLOT_ACTION_STATE,
    SET_PLOT_ACTIONS_ENABLED, SET_POSITION, SET_TAG, SET_TRAP_DETECTED, UT_GET_NEAREST_OBJECT_BY_TAG,
};

use crate::scripting::commands::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// What `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0) multiplies the direction's y by (`FMUL double ptr [0x00AF0E48]` at
/// 0x0065B74E): the script facing's mirror of the engine's `Vector3::FromAngle`.
pub const SET_LOCATION_FACING_Y_SCALE: f32 = -1.0;

/// `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0): the location with its orientation vector (+0x10) replaced by the script
/// facing's direction, `Vector3::FromAngle(fFacing)` (CALL 0x004EAE30 at 0x0065B745, (-sin a, cos a, 0)) with its y times
/// [`SET_LOCATION_FACING_Y_SCALE`] (0x0065B74E), so (-sin a, -cos a, 0): any z the orientation had is lost
/// (`MOVAPS` at 0x0065B764). The position and the area are kept.
pub fn set_location_facing(l: Location, facing: f32) -> Location {
    let Vec3 { x, y, .. } = Vec3::from_angle(facing);
    l.with_vector(Vec3::new(x, y * SET_LOCATION_FACING_Y_SCALE, 0.0))
}

/// `ScriptCommand::SETLOCATIONORIENTATION` (0x0065B860): the location with its orientation vector (+0x10) replaced by the
/// vector given, made unit by `Vector3::Normalized` (CALL 0x00451A30 at 0x0065B8C0) and stored whole (`MOVAPS` at 0x0065B8D1):
/// a z is kept, the length is not, and one of squared length 1e-6 or less is (1, 0, 0). The position and the area are kept.
pub fn set_location_orientation(l: Location, v: Vec3) -> Location {
    l.with_vector(v.normalized())
}

/// The type byte of an object array.
pub(crate) const OBJECTS: u8 = 0x43;

/// The type bytes of an item property's handle and a player's (ENGINE_STRUCTURE_4 and 5).
#[cfg(test)]
pub(crate) const ITEM_PROPERTY: u8 = 0x14;
pub(crate) const PLAYER: u8 = 0x15;
/// The player handle GetLocalPlayer (0x00656EF0) pushes for an object with no variable table, or none found: the 32-bit
/// -1 of `OR ESI, 0xffffffff` at 0x00656FE6.
pub(crate) const NO_TABLE_PLAYER: u64 = u32::MAX as u64;

/// The radius of the movement path `ISLOCATIONSAFE` (0x0065AF40) builds, `MovementPath::SetRadius(0.5, -1)`: a literal, no
/// creature's PerSpace (the script command has no object).
pub(crate) const LOCATION_SAFE_RADIUS: f32 = 0.5;
/// GetSafeLocation's search radius (0x0065B0D0 pushes the float at 0x00AE72FC).
pub(crate) const GET_SAFE_LOCATION_RADIUS: f32 = 20.0;

/// How far a safe SetPosition searches for a safe spot (0xAE7308).
pub(crate) const SAFE_POSITION_REACH: f32 = 5.0;
/// The squared move a creature's body is put back on the ground after: the double at 0x00AF70B0, which
/// `CCCreature::OnPositionChanged` (0x006B5F51) compares `DistanceSquared` (0x0045B080) with.
pub(crate) const SNAP_MOVE_SQUARED: f64 = 0.05;

/// A placeable's or trap's int field by its getter's number (and setter's, 0 for none), its key
/// in the object's state and its default: the template's where the host gives it, else as
/// scripts set it.
pub(crate) const FIELDS: &[(u16, u16, &str, i32)] = &[
    // SetPlaceableState 0x0065EE60 (CCPlaceable::SetState 0x0074F9D0).
    (GET_PLACEABLE_STATE, SET_PLACEABLE_STATE, PLACEABLE_STATE, 0),
    // The use action under way (PLACEABLE_ACTION_*), which the host sets as it sends
    // EVENT_TYPE_USE.
    // GetPlaceableAction 0x0065EF60 (the word at +0x68C).
    (GET_PLACEABLE_ACTION, 0, PLACEABLE_ACTION, 0),
    // GetPlaceableTreasureRank 0x0065F220 (+0x6BC), GetPlaceableTreasureCategory 0x0065F280 (+0x6C0).
    // The rank is the state "rank": `CCPlaceable::ReadFields` (0x00750370) stores the field Rank at +0x6BC (0x0075099B), and the
    // save keeps it under the same key.
    (GET_PLACEABLE_TREASURE_RANK, 0, "rank", 0),
    (GET_PLACEABLE_TREASURE_CATEGORY, 0, "treasure_category", 0),
    // AutoRemoveKey and PickLock: every placeable has its constructor's values from its making (`placeables::init_fields`).
    // GetPlaceableAutoRemoveKey 0x0065F020 (+0x5E8), GetPlaceableKeyRequired 0x0065F080 (+0x5E4), GetPlaceablePickLockLevel
    // 0x0065F1C0 (+0x5E0): each by `GetPlaceableById`, 0 for anything else.
    (GET_PLACEABLE_AUTO_REMOVE_KEY, 0, "auto_remove_key", 0),
    (GET_PLACEABLE_PICK_LOCK_LEVEL, 0, "pick_lock_level", 0),
    (GET_PLACEABLE_KEY_REQUIRED, 0, "key_required", 0),
    (GET_TRAP_DISARM_DIFFICULTY, 0, "trap_disarm_difficulty", 0),
    (GET_TRAP_DETECTION_DIFFICULTY, 0, "trap_detection_difficulty", 0),
    (PRINT_INTEGER, 416, "trap_detected", 0),
    (PRINT_INTEGER, 751, "plot_giver", 0),
    // SetPlaceableHealth 0x0065A250 (`Functions::set_health`: the object's slot 0x124, a creature's or a placeable's).
    (PRINT_INTEGER, 234, "health", 0),
    // Whether a conversation is set on it (the template's, which the host says; ForScript_HasConversation 0x00A29F60 reads the byte +0x21).
    (HAS_CONVERSATION, 0, "has_conversation", 0),
    // Its name's string id; -1 where the host gives none.
    (GET_NAME_STRREF, 0, "name_strref", -1),
];

/// The fields a placeable alone has: the getters answer 0 and the setter does nothing for
/// anything else. The trap's (GetTrapDetectionDifficulty, GetTrapDisarmDifficulty,
/// SetTrapDetected), a trigger's trap too (DAOLib dev/script_commands/inventory.md, 0x00668A20 and
/// 0x0074FBD0; SetTrapDetected's walk-grid patch for the pathfinder, 0x0074E5E0, is the grid's,
/// `WalkGrid::for_script_set_trap_detected`, applied by the host from the state);
/// and the placeable's own (placeables.md, each by `GetPlaceableById`): its state (-1 for anything
/// else, `NOT_PLACEABLE`), base type, AutoRemoveKey, KeyRequired, KeyName, PickLock, Rank,
/// TreasureCategory and LocPopupText. SetPlaceableState (0x0065EE60) finds its object with `GetPlaceableById`
/// (0x005D5B40, the `JZ` at 0x0065EEA6) and leaves anything else alone, as SetPlaceableActionResult (0x0065EEC0, the `JZ`
/// at 0x0065EF2E) does; GetPlaceableAction (0x0065EF60, the `JZ` at 0x0065EF94) answers 0 for anything else.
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

/// The fields whose getters answer 0 for anything not a `CCObject` (HasConversation,
/// GetNameStrref).
pub(crate) const OBJECT_ONLY: &[u16] = &[HAS_CONVERSATION, GET_NAME_STRREF];

/// What `GetPlaceableState` (0x0065F590, placeables.md) answers for an object that is not a
/// placeable.
pub(crate) const NOT_PLACEABLE: i32 = -1;

/// A placeable's text field by its getter's number and its key in the object's `strings`.
// GetPlaceablePopupText 0x0065F2E0 (LocPopupText +0x5B8), GetPlaceableKeyTag 0x0065F0E0 (KeyName +0x574).
pub(crate) const TEXTS: &[(u16, &str)] = &[(GET_PLACEABLE_POPUP_TEXT, "popup_text"), (156, "key_tag")];

/// The text between `<summary>` and `</summary>` (GetPlotSummary 0x006640B0): empty where the text has no such pair.
pub(crate) fn get_plot_summary(text: &str) -> &str {
    const OPEN: &str = "<summary>";
    let Some(start) = text.find(OPEN).map(|i| i + OPEN.len()) else {
        return "";
    };
    // 0x00664256: both tags are found from position 0, and substr's count is the unsigned close - (open + length): a close
    // tag before the open tag's end wraps it to a huge count, which substr clamps to the text's end, so the rest of the text
    // after the open tag comes back.
    text.find("</summary>").map_or("", |end| {
        if end >= start {
            &text[start..end]
        } else {
            &text[start..]
        }
    })
}

/// The last model level of detail `Lod::IsModelLevelAtMost2` (0x007C4990) lets through: `CMP EAX, 0x2` at 0x007C499F, `SETLE`
/// at 0x007C49A2 (signed, so no model's -1 is in).
pub const VFX_INSTANT_LAST_MODEL_LEVEL: i32 = 2;

impl Functions<'_> {
    /// `CCObject::OnAnimEventVFXInstant` (0x00696DE0), the animation event 38 "VFXInstant" of a clip: the event's string is
    /// the visual effect's row (`ForScript_StringToInt`, 0x004C0950, `wcstol` with base 0); a row of 0, or a model whose
    /// level of detail is above 2 (`Lod::IsModelLevelAtMost2` 0x007C4990: the object's slot 0x64 on its +0x70 interface,
    /// `GetModelLodLevel` 0x00695DE0, [`World::get_model_lod_level`], at most [`VFX_INSTANT_LAST_MODEL_LEVEL`]; no model's
    /// -1 passes), does nothing. Else an instant type-4 effect (duration type 1, int 0 the row, duration 0) with the object
    /// as its creator is added to the object's effects holder (`SEffectsHolder::AddEffect` 0x007A1A20, the holder's
    /// 0x007A1920): an instant visual is never kept, so it goes to the host to play once (`World::instant_visuals`). The
    /// host calls this where its clip raises the event.
    pub fn anim_event_vfx_instant(&mut self, object: u32, text: &str) {
        let row = crate::scripting::strings::wcstol(text);
        if row == 0 || self.world.get_model_lod_level(object) > VFX_INSTANT_LAST_MODEL_LEVEL {
            return;
        }
        // 0x00696E9D `SetCreatorFromObjectId` (0x0079F410): an area of effect stands for its own creator.
        let mut e = self.new_effect(
            crate::game::effects::TYPE_VISUAL_EFFECT,
            crate::game::effects::creator_of(self.world, object),
        );
        e.duration_type = crate::game::effects::DURATION_INSTANT;
        e.duration = 0.0;
        e.ints = vec![row];
        self.apply_effect_on_object(object, e);
    }

    /// The object's `SetActive` (slot 0x140) from where the effects' tables are at hand: [`World::set_active`], its
    /// deactivating tail's `EffectsHolder::RemoveSyncEffects` (CALL 0x007A0DC0 at 0x00698E3A in `CCObject::SetActive`
    /// 0x00698CD0) run inside the call, between the visuals' stop and the clear of the commands.
    ///
    /// [`World::set_active`]: crate::world::World::set_active
    pub(crate) fn set_active(&mut self, o: u32, active: bool) {
        let data = self.data;
        self.world.set_active_with(data, o, active);
    }

    /// An object array's ids.
    pub(crate) fn pop_objects(m: &mut Machine) -> Result<Vec<u32>, String> {
        match m.pop()? {
            Value::Array(_, elements) => Ok(elements.to_vec().iter().filter_map(Value::object).collect()),
            v => Err(format!("an array wanted, {v:?} found")),
        }
    }

    /// `ScriptCommand::SETHEALTH` (0x0065A250), SetPlaceableHealth: the object found by `GetObjectById` (an area, the module
    /// or the party none), its slot 0x124 called with the value's low 16 bits sign-extended (`MOVSX ECX, word` at 0x0065A298)
    /// and the flag 1 (0x0065A2A5). A creature's is `CCCreature::SetCurrentHealth` (0x006A7DD0): property 7's current, which
    /// kills at 0 as any health change does; a placeable's `CCPlaceable::SetCurrentHealth` (0x0074E8E0). Any other object
    /// gets its own class's slot 0x124, while GetHealth's slot 0x120 answers a waypoint 1 and every other object -1
    /// (`properties::health_of`), so Paragon stores no value for it.
    pub fn set_health(&mut self, o: u32, value: i32) {
        let value = i32::from(value as i16); // 0x0065A298
        match self.world.object(o).map(|x| x.kind) {
            Some(ObjectType::Creature) => {
                self.set_property(
                    o,
                    crate::game::combat::HEALTH,
                    crate::world::properties::CURRENT,
                    value as f32,
                );
            }
            Some(ObjectType::Placeable) => self.set_placeable_current_health(o, value),
            _ => {}
        }
    }
}

/// The table number GetHashedM2DAInt (0x00654700) asks of no table, pushing 0 (`CMP EAX,-0x1 / JZ` at 0x0065476C).
pub const HASHED_M2DA_NO_TABLE: i32 = -1;

impl World {
    /// `CCObject::QueueJumpToLocation` (0x0073D080): a JumpToLocation (command 10) for an object, queued as `QueueNewCommand`
    /// (0x0073D000) does with its type's add behaviour (`commands::queue`). Its place is `position` in `area`, its second
    /// vector the object's own orientation now (+0x130: the facing it holds), flag 0 `reachable` (the jump's safe spot is
    /// asked reachable, 0x007A4100; `CommandJumpToLocation` 0x00670010 sets it too), at the front of the queue or the back
    /// (its fourth argument, QueueNewCommand's third: `MOV EDX,[ESP+0x2C]` at 0x0073D112), static or not (its fifth, the
    /// command's +0xC: `MOV ECX,[ESP+0x30]` at 0x0073D10E), never the player's (`PUSH 0x0` at 0x0073D11A).
    /// The party follow's far-behind jump asks (spot, area, 1, 1, 0): reachable, in front, not static (0x00761133, DAOLib
    /// dev/PARTY.md). False where there is no such object.
    pub(crate) fn queue_jump_to_location(
        &mut self,
        data: Option<&dyn crate::world::game::Data>,
        object: u32,
        position: Vec3,
        area: u32,
        reachable: bool,
        front: bool,
        is_static: bool,
    ) -> bool {
        let Some(orientation) = self.get(object).map(|o| o.orientation) else {
            return false;
        };
        let mut command = CommandData {
            kind: JUMP_TO_LOCATION,
            location: Some(
                Location {
                    area,
                    position,
                    ..Location::default()
                }
                .with_vector(orientation),
            ),
            is_static,
            ..CommandData::default()
        };
        command.set_flag(0, reachable);
        // Override -1: commands.gda's add behaviour of the jump's row, read through `data` as QueueCommand reads it (0x0073CD10).
        let mut f = crate::scripting::commands::Functions::new(self);
        f.data = data;
        crate::game::commands::queue::queue_new_command(&mut f, object, command, -1, front)
    }

    /// `SetActive` of an object at once (CCCreature 0x006B5D90, the body of SetObjectActive without its animation). A
    /// creature in the active party is not deactivated: it only clears its +0x421 (0x00631830, 0x006B5D9C-0x006B5DC6, DAOLib
    /// dev/PARTY.md), so it stays active with its commands. A deactivation pending is cleared either way (0x00698CD0), and a
    /// deactivation's ClearAllCommands(1, 1) ends a static command under way too (ClearCurrentCommand 0x0073C730), the death's
    /// ExecuteEffect among them: a death not yet finished raises no DEATH of the engine's. Activating a creature that is
    /// active with a deactivation pending only takes the pending mark away (0x006B5DD2 +0x2C5 and 0x006B5DDB +0x421 both set, +0x421
    /// cleared and the call returns): its scene, commands and the rest are left as they are.
    ///
    /// The deactivating tail's `EffectsHolder::RemoveSyncEffects` (CALL 0x007A0DC0 at 0x00698E3A) needs the effects' tables to
    /// say what is sync: a caller without them has it asked of the holder ([`HolderEffects::RemoveSync`], which the host runs
    /// with the tables, after the clear of the commands and not before it); one with them calls
    /// [`Functions::set_active`], which runs it where the exe does. So does the activation's snap (`CreatePhysicsController`
    /// 0x006B1ED0 at 0x006B5ECD, `SnapToGround(1)`): it asks the host's ground and safe places, so without the tables the
    /// creature stays where it stands, as the snap with no ground leaves it.
    ///
    /// Left:
    /// - The activation's snap for the callers that hold no tables ([`World::reactivate_hostiles`], 0x0068F7A0,
    ///   [`crate::game::party::membership::add_non_party_follower`], 0x006342E0, and a cut's bind,
    ///   [`crate::conversation::participants::bind_effects`], 0x007F2460): the ground and the safe places are the host's physics scene
    ///   and walk grid, which only a caller with the tables can ask, so their creature stands where it was
    ///   deactivated, on the ground the host's capsule finds it.
    /// - `PlaceObstacle` (0x006A3BC0 at 0x006B5E27) and `MovementPath::LiftObstacle` (0x00A627D0 at 0x006B5E30) of
    ///   0x006B5D90: the walk grid's stamps are the host's, which lifts an inactive creature's and places an active one's
    ///   from the active byte ([`crate::ai::pathfinding::CreatureStamp::place_obstacle`]). An activation of a
    ///   creature already active, which the exe stamps again, places none until its next move or stop.
    /// - `SetSelectionVfx` (0x006A5F90 at 0x006B5E67) of 0x006B5D90, with the mode's gate (slot 0x40 at 0x006B5E4C): the
    ///   ring is the host's, from the object's activity ([`crate::rendering::selection_ring::set_active`]).
    /// - The capsule `CreatePhysicsController` (0x006B1ED0) builds (+0x770, +0x77C to +0x784, the PhysX calls) and
    ///   `DestroyPhysicsController` (0x0069EDC0 at 0x006B5ED7) frees: whether a creature has one is computed from its state
    ///   ([`crate::vm::functions::Functions::has_controller`]), an inactive creature having none.
    /// - `Journal::RebuildPlotDestinations` and `RebuildPlotGivers` on a change of a plot destination's (+0x259) or a plot
    ///   giver's (+0x25A) byte (0x00698D1A-0x00698D4B) rebuild lists Paragon does not keep: the pins are made from the
    ///   objects' activity when they are read (gui/panels/map.rs).
    /// - `ObjectTimer::Update` on a change (0x00698E17): the timer of an inactive object is held at the frame's clock
    ///   ([`crate::ai::ai_slice::begin_frame`]), which reads the same after the reactivation.
    /// - The scene-controlled list's `VectorIndexOf`, `push_back` and `VectorRemoveValue` (0x00698DB6, 0x00698DCA,
    ///   0x00698E01): the list is derived from the objects' activity ([`crate::world::objects::scene::scene_controlled_list`]).
    ///
    /// [`HolderEffects::RemoveSync`]: crate::world::state::effects_holder::HolderEffects::RemoveSync
    /// [`Functions::set_active`]: crate::vm::functions::Functions::set_active
    pub(crate) fn set_active(&mut self, o: u32, active: bool) {
        self.set_active_with(None, o, active);
    }

    /// [`World::set_active`] with the effects' tables where the caller has them (`data`).
    pub(crate) fn set_active_with(&mut self, data: Option<&dyn crate::world::game::Data>, o: u32, active: bool) {
        if active && let Some(x) = self.get_mut(o).filter(|x| x.active && x.deactivating) {
            x.deactivating = false;
            return;
        }
        let kept = !active && crate::game::party::membership::in_party(self, o);
        let mut changed = false;
        if let Some(x) = self.get_mut(o) {
            x.deactivating = false;
        }
        if !kept {
            changed = crate::world::state::object::set_object_active(self, o, active); // CCObject::SetActive 0x00698CD0
            // Then, changed or not, the object's slot 0x154 (`CALL EDX` at 0x00698D5A), before its `SetVisible`: a creature's
            // or a placeable's `UpdateAILevel`, which reads the byte just written (a placeable's level is -1 while inactive),
            // any other class's `Stub::NoOp` (0x005BDCF0).
            crate::ai::ai_level::request_ai_level_update(self, o);
        }
        // A change to inactive ends in `ForScript_ClearAllCommands(1, 1)` (`CCObject::SetActive` 0x00698CD0, after the
        // active byte is written): what waits not static is freed, a static queued command kept, and the command under
        // way ended as cleared whatever it is ([`World::clear_all_commands_with`], 0x0073C730 with a4 and a5 1), its
        // COMMAND_COMPLETE queued.
        if !active && changed {
            // The tail's slot 0x8C (`RemoveVisualEffects`, CALL at 0x00698E35; the creature's 0x006A9460 also sets its selection
            // ring row 0, which the host's ring follows from the object's activity: render/vfx/rings.rs), whose holder part is
            // `StopAllEffectVisuals` (0x007A0750); it comes before `ClearAllCommands`.
            crate::game::effects::stop_all_effect_visuals(self, o);
            // `EffectsHolder::RemoveSyncEffects` (CALL 0x007A0DC0 at 0x00698E3A, on the holder +0x70), between the two: run
            // here with the tables, else asked of the holder for the host to run with them.
            if data.is_some() {
                let mut f = crate::scripting::commands::Functions::new(self);
                f.data = data;
                f.remove_sync_effects(o);
            } else {
                self.effects_requests
                    .push((o, crate::world::state::effects_holder::HolderEffects::RemoveSync));
            }
            self.clear_all_commands_with(o, true, true);
        }
        if !kept && self.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            // `CCCreature::SetActive` (0x006B5D90) lets go of the creature's pair right after `CCObject::SetActive`: `SetRate(0)`
            // at 0x006B5E0B and `StopPartnerRate` at 0x006B5E12.
            crate::animation::sync_align::set_rate(self, o, 0.0); // CALL 0x007C1690 at 0x006B5E0B
            crate::animation::sync_align::stop_partner_rate(self, o); // CALL 0x007C1EA0 at 0x006B5E12
        }
        if !kept {
            // `CCObject::SetActive` goes on to `SetVisible` (0x00698D87): the scene follows the activity.
            crate::world::objects::scene::active_changed(self, o, active);
            // Then the creature's triggers, inside the call (`RefreshTriggerMembership`, CALL 0x006B2F70 at 0x006B5E86, when it has an area):
            // activating finds those it stands in, deactivating none, their ENTER and EXIT queued (`AddEventNow`, run when
            // `AIMaster::Update` 0x0064AF00 drains the list), the set itself at once, so `IsInTrigger` and `IsInAOE` read it
            // before the next frame (DAOLib dev/PARTY.md, "A creature's triggers are refreshed in the call").
            if self.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
                crate::game::combat::aoe::refresh_trigger_membership(self, o);
            }
        }
        if active && changed {
            // The activating tail of `SetActive`: `ResumeEffects` (CALL 0x006978F0 at 0x00698E22) for an activation that changed the byte,
            // after the scene.
            crate::game::effects::request_resume_effects(self, o);
        }
        if !active && !kept {
            // The death's ExecuteEffect went with the clear: its DEATH waits for the command again, which only an update of
            // the creature active again queues (`crate::game::effects::death::death_command_ended`).
            crate::game::effects::death::death_command_ended(self, o);
            // The end of 0x006B5D90 (0x006B5E9A..0x006B5EAB): a deactivated creature with a pool reference becomes available
            // again (`CreaturePoolRef::SetAvailable(1)` 0x0069E300), unless its head is gone (the appearance's +0x5D, the
            // Decapitate event 0x006AAC20; [`crate::game::combat::CreatureData::decapitated`], the byte the event sets).
            let headless = self.get(o).is_some_and(|x| x.creature.decapitated);
            if !headless {
                self.set_pool_available(o, true);
            }
        }
        // The last of 0x006B5D90: a change of the active byte (+0x2C5 before the call against the argument, SETNZ at
        // 0x006B5DF3) to active makes the creature's physics controller (`CreatePhysicsController(-1, -1)`, CALL 0x006B1ED0 at
        // 0x006B5ECD), to inactive destroys it (0x0069EDC0 at 0x006B5ED7). The controller is the creature's state
        // ([`Functions::has_controller`]); what the build does besides is its `SnapToGround(1)` (0x006B1790) outside the
        // loading mode (game mode 9 places it as it stands), a move made through `SetPosition(spot, 0)`.
        if active && changed && self.get(o).is_some_and(|x| x.kind == ObjectType::Creature) {
            self.create_physics_controller(data, o);
        }
    }

    /// The snap `CCCreature::CreatePhysicsController` (0x006B1ED0) ends with where it builds a controller (its gates are
    /// [`Functions::has_controller`]'s, which [`Functions::snap_placement_forced`] asks): `SnapToGround(1)` outside the
    /// loading mode (the game mode +0x78 tested against 9 at 0x006B21B8, CALL 0x006B1790 at 0x006B21C2), the creature placed
    /// as it stands in it (0x006B21C9). A snap
    /// that moves the creature does so as its `SetPosition(spot, 0)` does: kept for the host and its regions refreshed.
    pub(crate) fn create_physics_controller(&mut self, data: Option<&dyn crate::world::game::Data>, o: u32) {
        if self.interface.game_mode == crate::gui::GameMode::Loading {
            return;
        }
        let Some(at) = self.get(o).map(|x| x.position) else {
            return;
        };
        let mut f = crate::scripting::commands::Functions::new(self);
        f.data = data;
        let landed = f.snap_placement_forced(o, at);
        if landed == at {
            return;
        }
        if let Some(x) = self.get_mut(o) {
            x.position = landed;
        }
        self.place(o);
        crate::game::combat::aoe::position_set(self, o, at);
    }

    /// Dialogue mode entered (BeginConversation 0x006913E0 -> `GameModeDialog::DeactivateHostiles` 0x0068F6B0; both branches,
    /// forced or not, and only with an active conversation, which dialogue mode always has here). It walks `ClientAIMaster`'s
    /// id list (app+0xC4: the objects set visible and not yet faded out, in the order each was put on it,
    /// [`World::visible_order`]) and takes the creatures that are not dead (IsDead 0x006A3660, slot 0x1D0), whose cached
    /// IsHostile (+0x4E8, [`crate::game::combat::perception::cache_hostility`]: the party's group's hostility to the creature's
    /// group when it was last grouped, not the matrix now) is set, and which are active (`CCObject::IsActive` 0x00699FA0, the
    /// +0x70 interface's slot 0x6C: active and no deactivation pending). Each is deactivated (`set_active`, slot 0x140) and put
    /// on the list (+0x1B8) even where the party exception left it active. The list is not emptied here
    /// (`ResetConversationState` 0x0068F420 clears another vector, +0x1A4): only `reactivate_hostiles` does.
    pub(crate) fn deactivate_hostiles(&mut self) {
        for id in self.visible_order().to_vec() {
            let hostile = self.get(id).is_some_and(|o| {
                o.kind == ObjectType::Creature
                    && !self.creature_dead(id)
                    && o.state
                        .get(crate::game::combat::perception::IS_HOSTILE)
                        .copied()
                        .unwrap_or(0)
                        != 0
                    && o.is_active()
            });
            if hostile {
                self.set_active(id, false);
                self.dialog_deactivated.push(id);
            }
        }
    }

    /// `GameModes::ClearType2EffectVisualsInArea` (0x007F2FF0), run by dialogue mode's enter (0x0068FE40) and the cutscene's
    /// (0x00692980): each object of the module's current area (`CurrentArea` 0x005FE470, the caller's:
    /// [`crate::game::party::selection::current_area`]) that its slot 0x94 (`ShouldShowInteractiveEffect`, `CALL EAX` at 0x007F309D)
    /// answers for has the visuals of its valid type 2 effects stopped (`StopEffectVisualsMatching` 0x007A07F0 with
    /// `TypeIs` 2, CALL at 0x007F30E3: [`crate::game::effects::apply::stop_type_2_visuals`]). An object the slot answers false
    /// for keeps its visuals (`JZ` at 0x007F30A1). The slot by class:
    /// - a creature's (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840,
    ///   [`crate::world::creature::effect_queries::creature_should_show_interactive_effect`]) is answered from the world, so its visuals
    ///   are stopped here: a lootable corpse's, a live creature's never;
    /// - a placeable's (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) asks its state's primary action of the
    ///   placeable state table, which the world does not hold: one holding a valid type 2 effect has the stop asked of its
    ///   holder ([`HolderEffects::StopType2Visuals`]), and the host runs the slot and the stop with the tables
    ///   ([`crate::game::effects::apply_requested_effects`]), as it does a deactivation's sync effects;
    /// - any other class's is `CCObject`'s `ReturnFalse` (0x005C5E80): nothing of it is stopped.
    ///
    /// The exe's list is the area's +0x690, here the objects whose area is this one (the same set unless an object's area
    /// field and that list differ, which nothing makes).
    ///
    /// [`HolderEffects::StopType2Visuals`]: crate::world::state::effects_holder::HolderEffects::StopType2Visuals
    pub(crate) fn clear_type2_effect_visuals_in_area(&mut self, area: u32) {
        let objects: Vec<(u32, ObjectType)> = self
            .objects
            .iter()
            .filter(|(_, o)| o.area == area)
            .map(|(&id, o)| (id, o.kind))
            .collect();
        for (id, kind) in objects {
            match kind {
                ObjectType::Creature
                    if crate::world::creature::effect_queries::creature_should_show_interactive_effect(self, id) =>
                {
                    crate::game::effects::apply::stop_type_2_visuals(self, id);
                }
                ObjectType::Placeable if !crate::game::effects::apply::valid_type_2_effects(self, id).is_empty() => {
                    self.effects_requests
                        .push((id, crate::world::state::effects_holder::HolderEffects::StopType2Visuals));
                }
                _ => {}
            }
        }
    }

    /// Dialogue mode left (Leave 0x006910D0 -> ReactivateHostiles 0x0068F7A0): every listed object that still exists is
    /// activated, dead or not, hostile or not, and the list emptied.
    pub(crate) fn reactivate_hostiles(&mut self) {
        for id in std::mem::take(&mut self.dialog_deactivated) {
            if self.get(id).is_some() {
                self.set_active(id, true);
            }
        }
    }
}

/// The arguments the object, place and space functions take (script.ldf).
pub(crate) fn handles(command: u16) -> bool {
    // A 0 in FIELDS is no function (0 is PrintInteger).
    if command == PRINT_INTEGER {
        return false;
    }
    if FIELDS.iter().any(|f| f.0 == command) || TEXTS.iter().any(|t| t.0 == command) {
        return true;
    }
    if FIELDS.iter().any(|f| f.1 == command) {
        return true;
    }
    match command {
        DIALOG_IS_AMBIENT | GET_PC_SPEAKER | GET_CONVERSATION_ENTRY_PARAMETER => true, // DialogIsAmbient, GetPCSpeaker, GetConversationEntryParameter
        IS_DESTROYABLE
        | DEPRECATED_GET_MAX_HEALTH
        | GET_ORIENTATION
        | GET_ORIENTATION_FROM_LOCATION
        | GET_SAFE_LOCATION
        | GET_VISUAL_EFFECT_LOCATION
        | GET_CREATURES_IN_AOE
        | GET_PLACEABLE_BASE_TYPE
        | CLEAR_AMBIENT_DIALOGS => true, // IsDestroyable, ..., ClearAmbientDialogs
        GET_PLOT_ACTION_STATE
        | GET_PLOT_ACTION_COUNT
        | SET_PLOT_ACTION_SET
        | SET_PLOT_ACTIONS_ENABLED
        | GET_PLOT_GUID => true, // GetPlotActionState, ..., GetPlotGUID
        GET_TEAM
        | IS_OBJECT_HOSTILE
        | DESTROY_OBJECT
        | GET_OBJECTS_IN_AREA
        | SET_NAME
        | SET_TAG
        | SET_ORIENTATION
        | GET_ANGLE_BETWEEN_OBJECTS
        | SET_FACING_POSITION => true, // GetTeam, ..., SetFacingPosition
        SET_LOCATION_POSITION
        | SET_LOCATION_FACING
        | GET_MELEE_RING_POSITION
        | CHECK_LINE_OF_SIGHT_OBJECT
        | IS_IN_TRIGGER
        | IS_IN_AOE
        | DO_AREA_TRANSITION
        | SET_PLOT_ACTION_STATE
        | SET_PLOT_ACTION_COUNT => true, // SetLocationPosition, ..., SetPlotActionCount
        GET_PLOT_SUMMARY | GET_PLOT_FLAG_REWARD_ID | GET_LOCAL_RESOURCE | GET_M2DA_ROWS => true, // GetPlotSummary, ..., GetM2DARows
        SET_DESTROYABLE => true,                                                                 // SetDestroyable
        GET_AOE_FLAGS => true,                                                                   // GetAOEFlags
        SET_AOE_FLAGS => true,                                                                   // SetAOEFlags
        IS_LOCATION_SAFE => true,                                                                // IsLocationSafe
        SET_LOCATION_AREA | SET_LOCATION_ORIENTATION | CHECK_LINE_OF_SIGHT_VECTOR => true, // SetLocationArea, ..., CheckLineOfSightVector
        GET_LOCAL_LOCATION | GET_LOCAL_PLAYER | GET_LOCAL_ITEM_PROPERTY => true, // GetLocalLocation, Player; ItemProperty, the exe's null slot
        SET_LOCAL_LOCATION | SET_LOCAL_PLAYER | SET_LOCAL_ITEM_PROPERTY => true, // SetLocalLocation, Player; ItemProperty, the exe's null slot
        UT_GET_NEAREST_OBJECT_BY_TAG
        | SET_POSITION
        | SET_FACING_OBJECT
        | BEGIN_CONVERSATION
        | SET_LOCAL_RESOURCE
        | GET_M2DA_ROW_ID_FROM_ROW_INDEX
        | GET_HASHED_M2DA_INT => true, // UT_GetNearestObjectByTag, ..., GetHashedM2DAInt
        SET_OBJECT_ACTIVE | SET_PLACEABLE_ACTION_RESULT => true, // SetObjectActive, SetPlaceableActionResult
        GET_CLUSTER_CENTER | SET_PLOT_ACTION_COOLDOWN => true,   // GetClusterCenter, SetPlotActionCooldown
        CREATE_OBJECT => true,                                   // CreateObject
        GET_OBJECTS_IN_SHAPE => true,                            // GetObjectsInShape
        FILTER_OBJECTS_IN_SHAPE => true,                         // FilterObjectsInShape
        _ => false,
    }
}

/// The dog's tag, the literal SetName compares an object's tag with (0x0066BA00, `0066babf`).
pub(crate) const DOG_TAG: &str = "gen00fl_dog";

#[cfg(test)]
mod tests {
    use crate::game::combat::aoe::AoeData;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::CHECK_LINE_OF_SIGHT_VECTOR;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;
    // `CCObject::QueueJumpToLocation` (0x0073D080): a JumpToLocation built from its arguments, queued through
    // `QueueNewCommand` (0x0073D000) with player 0 and override -1.
    use crate::game::commands::queue::{ADD_HARD_CLEAR, TABLE_COMMANDS};
    use crate::game::commands::{CommandData, JUMP_TO_LOCATION, PLAYER_COMMAND_ADDED, WAIT};
    use crate::scripting::commands::world::tests_support::tests::{DEACTIVATE_ANIMATION, Sight};

    /// CheckLineOfSightVector(from, to) run by `caller` over `host`, as a script calls it: what it leaves on the stack.
    fn check_line_of_sight_vector(
        w: &mut World,
        caller: u32,
        from: Vec3,
        to: Vec3,
        host: Option<&dyn Data>,
    ) -> Vec<Value> {
        let mut ops = Vec::new();
        for v in [to, from] {
            ops.extend(v.to_array().map(|c| Op::Const(Value::Float(c))));
        }
        ops.push(Op::Action {
            command: CHECK_LINE_OF_SIGHT_VECTOR,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        let mut f = Functions::new(w);
        f.data = host;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    const FROM: Vec3 = Vec3::new(1.0, 2.0, 0.5);
    const TO: Vec3 = Vec3::new(3.0, 4.0, -1.0);

    /// 0x00655D08..0x00655D11: a caller id `GetGameObjectById` (0x005D5840) does not find answers FALSE, no ray cast.
    #[test]
    fn check_line_of_sight_position_is_false_for_a_caller_that_is_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for gone in [c + 1000, OBJECT_INVALID] {
            assert_eq!(
                check_line_of_sight_vector(&mut w, gone, FROM, TO, Some(&host)),
                [Value::Int(0)],
                "{gone}"
            );
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00655D1A..0x00655D1E: an area, the module or the party is found, but its slot 0x18 (AsCCObject) answers null:
    /// FALSE, no ray cast, though an area's own area id names the module.
    #[test]
    fn check_line_of_sight_position_is_false_for_an_area_the_module_or_the_party() {
        let (mut w, area) = world();
        let host = Sight::new(true);
        for caller in [area, w.module(), w.party()] {
            assert_eq!(
                check_line_of_sight_vector(&mut w, caller, FROM, TO, Some(&host)),
                [Value::Int(0)],
                "{caller}"
            );
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00655D2B..0x00655D32: `CCObject::Area` (0x00695180) null, the area id naming nothing or an object that is no
    /// area: FALSE, no ray cast.
    #[test]
    fn check_line_of_sight_position_is_false_for_a_caller_in_no_area() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for id in [OBJECT_INVALID, other + 1000, other] {
            let c = creature(&mut w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().area = id;
            assert_eq!(
                check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host)),
                [Value::Int(0)],
                "area id {id}"
            );
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00655D34..0x00655D5E: the ray runs from the first vector popped to the second, each z raised by 1.8 (the float
    /// at 0x00B0F264, `EYE_HEIGHT`), its x and y as given.
    #[test]
    fn check_line_of_sight_position_casts_from_the_first_vector_raised_to_the_eyes() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(50.0, 50.0, 0.0));
        let host = Sight::new(true);
        check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host));
        let eye = crate::game::combat::perception::EYE_HEIGHT;
        assert_eq!(
            host.rays.borrow()[..],
            [(
                Vec3::new(FROM.x, FROM.y, FROM.z + eye),
                Vec3::new(TO.x, TO.y, TO.z + eye)
            )]
        );
    }

    /// 0x00655D63..0x00655D72: LineOfSight's boolean pushed as an int, 1 clear and 0 blocked.
    #[test]
    fn check_line_of_sight_position_answers_the_rays_verdict() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for (clear, want) in [(true, 1), (false, 0)] {
            let host = Sight::new(clear);
            assert_eq!(
                check_line_of_sight_vector(&mut w, c, FROM, TO, Some(&host)),
                [Value::Int(want)]
            );
            assert_eq!(host.rays.borrow().len(), 1);
        }
    }

    /// Where the host has no collision (`Data::line_of_sight` None), a caller in an area is answered seen.
    #[test]
    fn check_line_of_sight_position_is_seen_without_collision() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(check_line_of_sight_vector(&mut w, c, FROM, TO, None), [Value::Int(1)]);
    }

    /// 0x00696E9D: an instant visual raised on an area of effect has that area's creator for its creator.
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_gives_an_area_of_effect_its_creator() {
        let (mut w, area) = world();
        let owner = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "aoe", "aoe", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData {
            creator: owner,
            ..AoeData::default()
        });
        Functions::new(&mut w).anim_event_vfx_instant(aoe, "7");
        assert_eq!(w.instant_visuals.len(), 1);
        assert_eq!(w.instant_visuals[0].1.creator, owner);
    }

    /// 0x004C0950 (`wcstol` base 0) and the JZ at 0x00696E39: the row is the string's number as wcstol reads it (hex
    /// included); a row of 0, text not a number among them, adds nothing.
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_reads_the_row_as_wcstol_and_skips_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for text in ["0", "", "none"] {
            Functions::new(&mut w).anim_event_vfx_instant(c, text);
        }
        assert!(w.instant_visuals.is_empty());
        Functions::new(&mut w).anim_event_vfx_instant(c, "0x10");
        Functions::new(&mut w).anim_event_vfx_instant(c, "12abc");
        let rows: Vec<&[i32]> = w.instant_visuals.iter().map(|(_, e)| e.ints.as_slice()).collect();
        assert_eq!(rows, [&[16][..], &[12][..]]);
    }

    /// `Lod::IsModelLevelAtMost2` (0x007C4990, JZ at 0x00696E4A): a model drawn above level 2 gets nothing; level 2 passes.
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_skips_a_model_above_level_2() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.model_levels.insert(
            c,
            crate::world::objects::script_commands::VFX_INSTANT_LAST_MODEL_LEVEL + 1,
        );
        Functions::new(&mut w).anim_event_vfx_instant(c, "5");
        assert!(w.instant_visuals.is_empty());
        w.model_levels
            .insert(c, crate::world::objects::script_commands::VFX_INSTANT_LAST_MODEL_LEVEL);
        Functions::new(&mut w).anim_event_vfx_instant(c, "5");
        assert_eq!(w.instant_visuals.len(), 1);
    }

    /// `SETLE` at 0x007C49A2 is signed: an object with no model (`GetModelLodLevel`'s -1) passes and gets its effect.
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_passes_an_object_with_no_model() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.model_levels.remove(&c);
        assert_eq!(
            w.get_model_lod_level(c),
            crate::rendering::model_lod_level::NO_MODEL_LEVEL
        );
        Functions::new(&mut w).anim_event_vfx_instant(c, "5");
        assert_eq!(w.instant_visuals.len(), 1);
    }

    /// 0x00696E67, 0x00696E80, 0x00696E87, 0x00696E8F: a type-4 effect, duration type 1 (instant), duration 0, int 0 the row.
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_makes_an_instant_visual_effect_of_the_row() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        Functions::new(&mut w).anim_event_vfx_instant(c, "1514");
        let (target, e) = &w.instant_visuals[0];
        assert_eq!(*target, c);
        assert_eq!(e.kind, crate::game::effects::TYPE_VISUAL_EFFECT);
        assert_eq!(e.duration_type, crate::game::effects::DURATION_INSTANT);
        assert_eq!(e.duration, 0.0);
        assert_eq!(e.ints, [1514]);
    }

    /// 0x00696E9D: the creator is the object itself where it is no area of effect.
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_makes_the_object_its_creator() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        Functions::new(&mut w).anim_event_vfx_instant(c, "3");
        assert_eq!(w.instant_visuals[0].1.creator, c);
    }

    /// `AddEffect` 0x007A1A20 on the object's own holder: the visual is played once on it and, instant, not kept after the
    /// holder's next age (0x007A0B10).
    #[test]
    fn on_anim_event_vfx_instant_0x00696de0_adds_to_the_objects_holder_and_keeps_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        Functions::new(&mut w).anim_event_vfx_instant(c, "3");
        assert_eq!(w.instant_visuals.len(), 1);
        assert_eq!(w.instant_visuals[0].0, c);
        crate::game::effects::expire_effects(&mut Functions::new(&mut w));
        assert!(w.get(c).unwrap().effects.is_empty());
        assert!(w.get(other).unwrap().effects.is_empty());
    }

    /// commands.gda as the test's own: the jump's row hard-clears in both columns, every other row has none.
    struct JumpHardClears;

    impl Data for JumpHardClears {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            let column = matches!(column, "AddBehavior" | "AddBehaviorSelf");
            (table == TABLE_COMMANDS && column && row == JUMP_TO_LOCATION).then_some(ADD_HARD_CLEAR)
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    fn wait(is_static: bool) -> CommandData {
        CommandData {
            kind: WAIT,
            is_static,
            ..CommandData::default()
        }
    }

    fn kinds(w: &World, c: u32) -> Vec<i32> {
        w.get(c).unwrap().commands.iter().map(|q| q.kind).collect()
    }

    /// 0x0073D11F `PUSH 0xa`: the command queued is a JumpToLocation.
    #[test]
    fn queue_jump_to_location_0x0073d080_queues_a_jump_to_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.queue_jump_to_location(None, c, Vec3::new(1.0, 2.0, 0.0), area, false, false, false));
        assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION]);
    }

    /// SetVector(0, position) at 0x0073D0DD and SetObject(0, area) at 0x0073D109: the place is the position given in the
    /// area given, not the object's own.
    #[test]
    fn queue_jump_to_location_0x0073d080_goes_to_the_position_in_the_area_given() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let c = creature(&mut w, area, 0, Vec3::new(9.0, 9.0, 0.0));
        assert!(w.queue_jump_to_location(None, c, Vec3::new(3.0, 4.0, 5.0), other, false, false, false));
        let at = w.get(c).unwrap().commands[0].location.unwrap();
        assert_eq!((at.area, at.position), (other, Vec3::new(3.0, 4.0, 5.0)));
    }

    /// SetVector(1, this+0x130) at 0x0073D0E2..0x0073D0ED: the second vector is the object's orientation when queued, a copy
    /// a later turn leaves as it was.
    #[test]
    fn queue_jump_to_location_0x0073d080_keeps_the_orientation_it_had_when_queued() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().set_facing(40.0);
        let then = w.get(c).unwrap().orientation;
        assert!(w.queue_jump_to_location(None, c, Vec3::new(1.0, 0.0, 0.0), area, false, false, false));
        w.get_mut(c).unwrap().set_facing(130.0);
        let at = w.get(c).unwrap().commands[0].location.unwrap();
        assert_eq!(at.vector(), then);
        assert!((at.facing - 40.0).abs() < 1e-3);
    }

    /// SetFlag(0, flag) at 0x0073D0FB: flag 0 is the caller's, set or cleared.
    #[test]
    fn queue_jump_to_location_0x0073d080_flag_0_is_the_callers() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, true, false, false));
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, false, false, false));
        let queue = &w.get(c).unwrap().commands;
        assert!(queue[0].flag(0));
        assert!(!queue[1].flag(0));
    }

    /// The fourth argument is QueueNewCommand's third (`MOV EDX,[ESP+0x2C]` at 0x0073D112): 1 queues the jump ahead of what
    /// waits, 0 behind it.
    #[test]
    fn queue_jump_to_location_0x0073d080_goes_in_front_or_at_the_back() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait(false));
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, false, true, false));
        assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION, WAIT]);
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, false, false, false));
        assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION, WAIT, JUMP_TO_LOCATION]);
    }

    /// The fifth argument is the command's static mark (`MOV ECX,[ESP+0x30]` at 0x0073D10E, stored at +0xC by 0x0073D032).
    #[test]
    fn queue_jump_to_location_0x0073d080_is_static_as_the_caller_asks() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, false, false, true));
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, false, false, false));
        let queue = &w.get(c).unwrap().commands;
        assert!(queue[0].is_static);
        assert!(!queue[1].is_static);
    }

    /// A static jump survives the hard clear that the next jump's add behaviour makes; a non-static one does not.
    #[test]
    fn queue_jump_to_location_0x0073d080_a_static_jump_outlives_the_next_jumps_clear() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let gda = JumpHardClears;
        assert!(w.queue_jump_to_location(Some(&gda), c, Vec3::new(1.0, 0.0, 0.0), area, false, false, true));
        assert!(w.queue_jump_to_location(Some(&gda), c, Vec3::new(2.0, 0.0, 0.0), area, false, false, false));
        assert!(w.queue_jump_to_location(Some(&gda), c, Vec3::new(3.0, 0.0, 0.0), area, false, false, false));
        let places: Vec<Vec3> = w
            .get(c)
            .unwrap()
            .commands
            .iter()
            .map(|q| q.location.unwrap().position)
            .collect();
        assert_eq!(places, [Vec3::new(1.0, 0.0, 0.0), Vec3::new(3.0, 0.0, 0.0)]);
    }

    /// `PUSH 0x0` at 0x0073D11A: the jump is never the player's, and no PLAYER_COMMAND_ADDED is raised for it.
    #[test]
    fn queue_jump_to_location_0x0073d080_is_not_the_players() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, true, true, true));
        assert!(!w.get(c).unwrap().commands[0].player_issued);
        let raised = crate::test_support::events(&mut w);
        assert!(raised.iter().all(|e| e.1 != PLAYER_COMMAND_ADDED));
    }

    /// `PUSH -0x1` at 0x0073D118: commands.gda's add behaviour of row 10 is read, its hard clear dropping the non-static
    /// commands waiting and keeping the static one; with no table nothing is cleared.
    #[test]
    fn queue_jump_to_location_0x0073d080_clears_by_the_jumps_row_first() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(c, wait(false));
        w.add_command(c, wait(true));
        assert!(w.queue_jump_to_location(Some(&JumpHardClears), c, Vec3::ZERO, area, false, true, false));
        assert_eq!(kinds(&w, c), [JUMP_TO_LOCATION, WAIT]);
        assert!(w.get(c).unwrap().commands[1].is_static);

        let d = creature(&mut w, area, 0, Vec3::ZERO);
        w.add_command(d, wait(false));
        w.add_command(d, wait(true));
        assert!(w.queue_jump_to_location(None, d, Vec3::ZERO, area, false, true, false));
        assert_eq!(kinds(&w, d), [JUMP_TO_LOCATION, WAIT, WAIT]);
    }

    /// `MOV EAX,0x1` at 0x0073D128: true for an object that is there.
    #[test]
    fn queue_jump_to_location_0x0073d080_answers_true() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(w.queue_jump_to_location(None, c, Vec3::ZERO, area, false, false, false));
        assert!(!w.queue_jump_to_location(None, OBJECT_INVALID, Vec3::ZERO, area, false, false, false));
    }

    /// SetObjectActive(c, FALSE, animation) (0x006618B0) on an active creature holding `effects`: it reads
    /// `GetTopEffectAnimationPriority` (0x0079F270, at 0x00661977) and plays the animation only with that at or below 0
    /// (0x00661AA0). Whether it played it: a PlayAnimation queued and the creature still active, deactivating.
    fn deactivation_animated(effects: Vec<crate::game::effects::EffectData>) -> bool {
        use crate::game::commands::PLAY_ANIMATION;
        use crate::scripting::commands::names::SET_OBJECT_ACTIVE;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = effects.into();
        crate::test_support::call(
            &mut w,
            c,
            SET_OBJECT_ACTIVE,
            &[
                Value::Object(c),
                Value::Int(0),
                Value::Int(DEACTIVATE_ANIMATION),
                Value::Int(0),
            ],
        );
        let o = w.get(c).unwrap();
        let queued = o
            .current
            .iter()
            .chain(o.commands.iter())
            .any(|q| q.kind == PLAY_ANIMATION);
        assert_eq!(queued, o.deactivating);
        assert_eq!(
            queued, o.active,
            "animated: still active until the clip ends; else inactive at once"
        );
        queued
    }

    /// An effect of a type above the native ones, with an animation and the stored priority given.
    fn shown_effect(priority: i32) -> crate::game::effects::EffectData {
        /// Fixture: effects.gda's stun.
        const KIND: i32 = 1027;
        crate::game::effects::EffectData {
            kind: KIND,
            animation: DEACTIVATE_ANIMATION,
            priority,
            ..Default::default()
        }
    }

    /// `EffectsHolder::GetTopEffectAnimationPriority` (0x0079F270) answers the top effect's animation priority
    /// (`GetAnimationPriority` 0x00A65380, its stored +0x38): above 0, SetObjectActive (0x006618B0) skips the clip and the
    /// object goes inactive at once.
    #[test]
    fn get_top_effect_animation_priority_0x0079f270_answers_the_tops_priority() {
        assert!(!deactivation_animated(vec![shown_effect(1)]));
        assert!(!deactivation_animated(vec![shown_effect(0), shown_effect(5)]));
    }

    /// A death-duration top answers 999 (0x00A65380, `CMP [ECX+0x28], 6`) whatever priority it stores, even 0, so
    /// SetObjectActive (0x006618B0) plays no clip under it.
    #[test]
    fn get_top_effect_animation_priority_0x0079f270_a_death_top_is_999() {
        let death = crate::game::effects::EffectData {
            duration_type: crate::game::effects::DURATION_DEATH,
            ..shown_effect(0)
        };
        assert_eq!(crate::game::effects::animation::animation_priority(&death), 999);
        assert!(!deactivation_animated(vec![death]));
    }

    /// With no top effect (`SafePointer::Get` null, `JZ` at 0x0079F287) `GetTopEffectAnimationPriority` (0x0079F270) answers 0:
    /// an effect of priority 0 is no top, and one of a type above the native ones with no animation has priority 0 whatever it
    /// stores (0x00A65380), so SetObjectActive (0x006618B0) plays the animation.
    #[test]
    fn get_top_effect_animation_priority_0x0079f270_answers_0_without_a_top() {
        assert!(deactivation_animated(vec![shown_effect(0)]));
        let unanimated = crate::game::effects::EffectData {
            animation: 0,
            ..shown_effect(5)
        };
        assert!(deactivation_animated(vec![unanimated]));
    }

    /// A holder with no effects at all (its list empty, as slot +0x4 giving none, `JZ` at 0x0079F27C) answers 0:
    /// SetObjectActive (0x006618B0) plays the animation.
    #[test]
    fn get_top_effect_animation_priority_0x0079f270_answers_0_with_no_effects() {
        assert!(deactivation_animated(Vec::new()));
    }

    /// A placeable's maximum health as Deprecated_GetMaxHealth (0x0065A2C0) reads it through slot +0x128,
    /// `CCPlaceable::GetMaxHealth` (0x00750F60).
    fn placeable_max_health(w: &mut World, caller: u32, p: u32) -> Vec<Value> {
        crate::test_support::call(
            w,
            caller,
            crate::scripting::commands::names::DEPRECATED_GET_MAX_HEALTH,
            &[Value::Object(p)],
        )
    }

    /// `CCPlaceable::GetMaxHealth` (0x00750F60): the int at +0x670 as it was kept, with no clamping.
    #[test]
    fn get_max_health_0x00750f60_answers_the_placeable_maximum_as_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for max in [70, 1, 0, -1, 40000] {
            w.get_mut(p)
                .unwrap()
                .state
                .insert(crate::world::objects::MAX_HEALTH, max);
            assert_eq!(placeable_max_health(&mut w, c, p), [Value::Int(max)]);
        }
    }

    /// `CCPlaceable::GetMaxHealth` (0x00750F60) of a placeable with no maximum set: `InitFields` zeroes +0x670 (0x0074EEC4).
    #[test]
    fn get_max_health_0x00750f60_of_a_placeable_with_none_set_is_0() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert_eq!(placeable_max_health(&mut w, c, p), [Value::Int(0)]);
    }

    /// `CCPlaceable::GetMaxHealth` (0x00750F60) reads +0x670 only: the health (+0x66C) neither replaces nor raises it, even
    /// above the maximum.
    #[test]
    fn get_max_health_0x00750f60_is_apart_from_the_health() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("health", 90);
        assert_eq!(placeable_max_health(&mut w, c, p), [Value::Int(0)]);
        w.get_mut(p)
            .unwrap()
            .state
            .insert(crate::world::objects::MAX_HEALTH, 30);
        assert_eq!(placeable_max_health(&mut w, c, p), [Value::Int(30)]);
        assert_eq!(w.health_of(p), 90);
    }

    /// `UT_GetNearestObjectByTag(oReference, sTag, bIncludeSelf)` run by the hero; the one object it pushes.
    fn nearest_by_tag(w: &mut World, from: u32, tag: &str, include_self: i32) -> Value {
        let hero = w.hero();
        let pushed = crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::names::UT_GET_NEAREST_OBJECT_BY_TAG,
            &[
                Value::Object(from),
                Value::String(Arc::from(tag)),
                Value::Int(include_self),
            ],
        );
        assert_eq!(pushed.len(), 1);
        pushed[0].clone()
    }

    /// `ScriptCommand::GETSINGLENEARESTOBJECTBYTAG` (0x0066DB20): GetNearestObjects with type -1 and count 1 (0x0066DBF7..
    /// 0x0066DC01): the nearest of any type whose tag matches without case, a creature over a farther placeable.
    #[test]
    fn get_single_nearest_object_by_tag_0x0066db20_answers_the_nearest_of_any_type() {
        let (mut w, area) = world();
        let from = w.add(ObjectType::Placeable, "r", "r", area, Vec3::ZERO);
        let _far = w.add(ObjectType::Placeable, "Gate", "g", area, Vec3::new(9.0, 0.0, 0.0));
        let near = w.add(ObjectType::Creature, "GATE", "g", area, Vec3::new(2.0, 0.0, 0.0));
        let _other = w.add(ObjectType::Creature, "wall", "w", area, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(nearest_by_tag(&mut w, from, "gate", 0), Value::Object(near));
    }

    /// The search filter (0x0067FEC0) skips an inactive object only where no tag is asked; a tag is always asked here, so an
    /// inactive match is answered.
    #[test]
    fn get_single_nearest_object_by_tag_0x0066db20_finds_an_inactive_object() {
        let (mut w, area) = world();
        let from = w.add(ObjectType::Placeable, "r", "r", area, Vec3::ZERO);
        let hidden = w.add(ObjectType::Placeable, "t", "t", area, Vec3::new(2.0, 0.0, 0.0));
        w.get_mut(hidden).unwrap().active = false;
        assert_eq!(nearest_by_tag(&mut w, from, "t", 0), Value::Object(hidden));
    }

    /// bIncludeSelf is handed on whole (0x0066DBF2) and tested against 0 (0x00684B08): with it the tagged reference answers
    /// itself, any non-zero alike; without it the nearest other match.
    #[test]
    fn get_single_nearest_object_by_tag_0x0066db20_includes_the_reference_only_when_asked() {
        let (mut w, area) = world();
        let from = w.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
        let other = w.add(ObjectType::Placeable, "t", "t", area, Vec3::new(4.0, 0.0, 0.0));
        assert_eq!(nearest_by_tag(&mut w, from, "t", 0), Value::Object(other));
        assert_eq!(nearest_by_tag(&mut w, from, "t", 1), Value::Object(from));
        assert_eq!(nearest_by_tag(&mut w, from, "t", -5), Value::Object(from));
    }

    /// A reference `GetObjectById` (0x005D5BE0, `JZ` at 0x0066DBE1) does not answer, an area, the module, the party or no
    /// object, is searched from nowhere: OBJECT_INVALID, the handler's -1 (0x0066DB51), though tagged objects stand in the
    /// area.
    #[test]
    fn get_single_nearest_object_by_tag_0x0066db20_an_area_or_the_module_as_reference_answers_none() {
        let (mut w, area) = world();
        let _t = w.add(ObjectType::Placeable, "t", "t", area, Vec3::ZERO);
        let (module, party) = (w.module(), w.party());
        for from in [area, module, party, OBJECT_INVALID] {
            assert_eq!(
                nearest_by_tag(&mut w, from, "t", 1),
                Value::Object(OBJECT_INVALID),
                "{from}"
            );
        }
    }

    /// A reference whose area `CCObject::Area` (0x00695180, `JZ` at 0x0066DBEC) does not answer, one standing in the module
    /// rather than an area, answers OBJECT_INVALID, even beside a match.
    #[test]
    fn get_single_nearest_object_by_tag_0x0066db20_a_reference_in_no_area_answers_none() {
        let mut w = World::default();
        let module = w.module();
        let from = w.add(ObjectType::Placeable, "r", "r", module, Vec3::ZERO);
        let _t = w.add(ObjectType::Placeable, "t", "t", module, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(nearest_by_tag(&mut w, from, "t", 0), Value::Object(OBJECT_INVALID));
    }

    /// No match in the reference's area (the empty list's test at 0x0066DC15..0x0066DC20) answers OBJECT_INVALID; a match in
    /// another area is not searched.
    #[test]
    fn get_single_nearest_object_by_tag_0x0066db20_no_match_answers_none() {
        let (mut w, area) = world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let from = w.add(ObjectType::Placeable, "r", "r", area, Vec3::ZERO);
        let _t = w.add(ObjectType::Placeable, "t", "t", elsewhere, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(nearest_by_tag(&mut w, from, "t", 0), Value::Object(OBJECT_INVALID));
    }
}

#[cfg(test)]
// An object's orientation vector (`CCObject` +0x130) as the exe keeps it: written raw by `CCObject::SetOrientation`
// (0x00694CE0) from each writer, its yaw alone the facing, and read in 3-D by the melee ring and GetAngleBetweenObjects
// (DAOLib dev/script_commands/posorient.md, "Who can leave a creature's +0x130 tilted or not unit"; dev/TURN_BASED.md,
// "The angle's sign").
mod orientation_tests {
    use crate::game::combat::melee_ring::ring_facing;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{
        GET_ANGLE_BETWEEN_OBJECTS, GET_FACING, GET_LOCATION, GET_ORIENTATION, SET_FACING, SET_FACING_POSITION,
        SET_LOCATION, SET_OBJECT_ACTIVE, SET_ORIENTATION,
    };
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::game::Data;
    use crate::world::objects::placeables::placeable_update_turn;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A command of (object, vector) run by `o`, as a script's ACTION runs it: the vector one argument of three floats, x pushed
    /// first, then the object on top.
    fn call_with_vector(w: &mut crate::world::World, o: u32, command: u16, v: Vec3) {
        let mut ops: Vec<Op> = v.to_array().iter().map(|&c| Op::Const(Value::Float(c))).collect();
        ops.push(Op::Const(Value::Object(o)));
        ops.push(Op::Action { command, args: 2 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = o;
        machine.run(&script, &mut Functions::new(w)).unwrap();
    }

    fn near(a: Vec3, b: Vec3) -> bool {
        let d = a - b;
        d.x.abs() < 1e-5 && d.y.abs() < 1e-5 && d.z.abs() < 1e-5
    }

    /// What `GetOrientation` (0x00655290) gives: +0x130 as it is.
    fn orientation(w: &mut crate::world::World, o: u32) -> Vec3 {
        match call(w, o, GET_ORIENTATION, &[Value::Object(o)])[..] {
            [Value::Float(x), Value::Float(y), Value::Float(z)] => Vec3::new(x, y, z),
            ref other => panic!("{other:?}"),
        }
    }

    /// `CCCreature::RefreshMeleeRing` 0x006AC5BF: the ring's facing is `SignedAngleBetween(+0x130, UnitY)`, whose size is
    /// `AngleBetweenUnit` (0x004D4B80: acos of the 3-D dot, not normalized, clamped at 0x004D4B88..0x004D4BCC), so acos(y).
    /// It is the yaw only for a horizontal unit vector: a tilted one reads wider, a short one wider, a long one as straight
    /// ahead, and (0, 0, 0) as +90 (east of the nose).
    #[test]
    fn refresh_melee_ring_takes_its_facing_from_the_vector_in_3d() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut facing = |v: Vec3| {
            w.get_mut(c).unwrap().orientation = v;
            ring_facing(w.get(c).unwrap())
        };
        let (s, k) = 45f32.to_radians().sin_cos();
        assert!(
            (facing(Vec3::new(s, k, 0.0)) - 45.0).abs() < 1e-3,
            "horizontal and unit: the yaw"
        );
        // Yawed 45 to +x and pitched 45 up: its yaw is still 45, the ring's angle acos(cos 45 cos 45) = 60.
        assert!((facing(Vec3::new(s * k, k * k, s)) - 60.0).abs() < 1e-3, "tilted");
        assert!(
            (facing(Vec3::new(0.0, 0.5, 0.0)) - 60.0).abs() < 1e-3,
            "short: acos(0.5), where the yaw is 0"
        );
        assert!(
            facing(Vec3::new(0.0, 2.0, 0.0)).abs() < 1e-3,
            "long: the dot clamped at 1"
        );
        assert!(
            (facing(Vec3::ZERO) - 90.0).abs() < 1e-3,
            "zero: acos(0), the sign's cross 0 so positive"
        );
    }

    /// `GetAngleBetweenObjects` (0x00655910): `SignedAngleBetween` of A's +0x130 as it is and the direction from B to A, plus
    /// 180. A's never-set (0, 0, 0) is 90 from everything, so B anywhere reads 270 (or 90), not ahead or behind.
    #[test]
    fn get_angle_between_objects_reads_the_vector_unnormalized() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(0.0, 5.0, 0.0));
        w.get_mut(a).unwrap().orientation = Vec3::ZERO;
        let angle = call(
            &mut w,
            a,
            GET_ANGLE_BETWEEN_OBJECTS,
            &[Value::Object(a), Value::Object(b)],
        );
        assert!(
            matches!(angle[..], [Value::Float(f)] if (f - 270.0).abs() < 1e-3),
            "{angle:?}"
        );
    }

    /// GetAngleBetweenObjects(A, B) as a script calls it, run by A.
    fn angle_between(w: &mut crate::world::World, a: u32, b: u32) -> f32 {
        match call(w, a, GET_ANGLE_BETWEEN_OBJECTS, &[Value::Object(a), Value::Object(b)])[..] {
            [Value::Float(f)] => f,
            ref other => panic!("{other:?}"),
        }
    }

    /// A creature at `at` whose +0x130 is `facing`.
    fn facer(w: &mut crate::world::World, area: u32, at: Vec3, facing: Vec3) -> u32 {
        let c = creature(w, area, 0, at);
        w.get_mut(c).unwrap().orientation = facing;
        c
    }

    /// 0x00655910: the first object popped (local_48, 0x00655925) is A, whose position and +0x130 are read through ESI
    /// (0x00655986..0x006559F2); the second is B. A facing +x with B ahead reads 360, while B facing +x with A behind it
    /// reads 180.
    #[test]
    fn get_angle_between_objects_measures_from_the_first_objects_facing() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::X);
        let b = facer(&mut w, area, Vec3::new(5.0, 0.0, 0.0), Vec3::X);
        assert!((angle_between(&mut w, a, b) - 360.0).abs() < 1e-3);
        assert!((angle_between(&mut w, b, a) - 180.0).abs() < 1e-3);
    }

    /// 0x00655970..0x00655980: the answer starts as 0.0 (`FLDZ`) and an id naming no object skips straight to the push.
    #[test]
    fn get_angle_between_objects_is_zero_for_a_missing_object() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::X);
        let gone = a + 1000;
        assert_eq!(angle_between(&mut w, a, gone), 0.0);
        assert_eq!(angle_between(&mut w, gone, a), 0.0);
        assert_eq!(angle_between(&mut w, crate::scripting::value::OBJECT_INVALID, a), 0.0);
    }

    /// `GetObjectById` (0x005D5BE0, called at 0x00655959 and 0x0065596B) answers null for an area, the module and the
    /// party (slot 0x18), so either one, as A or B, reads 0.0.
    #[test]
    fn get_angle_between_objects_is_zero_for_an_area_the_module_or_the_party() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::new(5.0, 3.0, 0.0), Vec3::Y);
        for not_an_object in [area, w.module(), w.party()] {
            assert_eq!(angle_between(&mut w, a, not_an_object), 0.0, "{not_an_object} as B");
            assert_eq!(angle_between(&mut w, not_an_object, a), 0.0, "{not_an_object} as A");
        }
    }

    /// SignedAngleBetween(A's +0x130, normalize(A - B)) + 180 (0x00AF7ED8, `FADD` at 0x00655A10): with A facing +x, B ahead
    /// 360, on its left (+y) 90, behind 180, on its right (-y) 270.
    #[test]
    fn get_angle_between_objects_turns_counterclockwise_from_the_facing() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::X);
        for (at, want) in [
            (Vec3::new(5.0, 0.0, 0.0), 360.0),
            (Vec3::new(0.0, 5.0, 0.0), 90.0),
            (Vec3::new(-5.0, 0.0, 0.0), 180.0),
            (Vec3::new(0.0, -5.0, 0.0), 270.0),
            (Vec3::new(3.0, 3.0, 0.0), 45.0),
        ] {
            let b = creature(&mut w, area, 0, at);
            let got = angle_between(&mut w, a, b);
            assert!((got - want).abs() < 1e-3, "{at:?}: {got}");
        }
    }

    /// The direction is the 3D difference normalized (`SUBPS` at 0x006559DC, `Normalized` 0x00451A30): B ahead and 45 up
    /// reads 315, not the 360 of B ahead on the ground.
    #[test]
    fn get_angle_between_objects_takes_the_height_difference_in() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::X);
        let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 1.0));
        let got = angle_between(&mut w, a, b);
        assert!((got - 315.0).abs() < 1e-3, "{got}");
    }

    /// A's +0x130 goes to `SignedAngleBetween` (0x004D4D10) unnormalized: a short (0.5, 0, 0) with B behind reads
    /// acos(0.5) + 180 = 240, where the unit +x reads 180.
    #[test]
    fn get_angle_between_objects_uses_a_short_orientation_as_it_is() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::new(0.5, 0.0, 0.0));
        let b = creature(&mut w, area, 0, Vec3::new(-5.0, 0.0, 0.0));
        let got = angle_between(&mut w, a, b);
        assert!((got - 240.0).abs() < 1e-3, "{got}");
    }

    /// `Normalized` (0x00451A30) makes a difference of squared length 1e-6 or less (+1, 0, 0): A facing +y with B on its
    /// spot, or 0.0005 m ahead of it, reads SignedAngleBetween(+y, +x) + 180 = 90, not the 360 of B ahead.
    #[test]
    fn get_angle_between_objects_takes_a_coincident_pair_as_east() {
        let (mut w, area) = world();
        let a = facer(&mut w, area, Vec3::ZERO, Vec3::Y);
        for at in [Vec3::ZERO, Vec3::new(0.0, 0.0005, 0.0)] {
            let b = creature(&mut w, area, 0, at);
            let got = angle_between(&mut w, a, b);
            assert!((got - 90.0).abs() < 1e-3, "{at:?}: {got}");
        }
    }

    /// `SetOrientation` (0x00655340, its `CCObject::SetOrientation` at 0x006553EC): the vector normalized (0x00451A30) with its
    /// z kept, for an active creature too, at once; a vertical one stays vertical, a tiny one is (1, 0, 0). `GetOrientation`
    /// gives it back raw and `GetFacing` (0x00655090) its yaw alone.
    #[test]
    fn set_orientation_stores_the_normalized_vector_with_its_tilt() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let set = |w: &mut crate::world::World, v: Vec3| call_with_vector(w, c, SET_ORIENTATION, v);
        set(&mut w, Vec3::new(0.0, 3.0, 4.0));
        assert!(near(orientation(&mut w, c), Vec3::new(0.0, 0.6, 0.8)));
        // Its yaw is north, the engine angle 0, the script's 180.
        let facing = call(&mut w, c, GET_FACING, &[Value::Object(c), Value::Int(1)]);
        assert!(
            matches!(facing[..], [Value::Float(f)] if (f.abs() - 180.0).abs() < 1e-3),
            "{facing:?}"
        );
        set(&mut w, Vec3::new(0.0, 0.0, -2.0));
        assert!(
            near(orientation(&mut w, c), Vec3::new(0.0, 0.0, -1.0)),
            "vertical, kept"
        );
        set(&mut w, Vec3::new(0.0, 0.0, 0.0));
        assert!(near(orientation(&mut w, c), Vec3::new(1.0, 0.0, 0.0)), "tiny: east");
    }

    /// `SetLocation` (0x0065B3B0, `CCObject::SetOrientation` at 0x0065B4A3): the location's orientation vector stored as it is,
    /// so a default location's (0, 0, 0) (here `GetLocation` of no object, the constructor 0x007ABD00) is the object's, and the
    /// melee ring then faces +90. A location from `GetLocation` (0x0065B2A0) carries the object's vector raw, its tilt too.
    #[test]
    fn set_location_copies_the_locations_vector_raw() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(a).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
        let here = call(&mut w, a, GET_LOCATION, &[Value::Object(a)]).remove(0);
        call(&mut w, b, SET_LOCATION, &[Value::Object(b), here]);
        assert!(
            near(orientation(&mut w, b), Vec3::new(0.0, 0.6, 0.8)),
            "the tilt goes with the location"
        );
        let nowhere = call(
            &mut w,
            a,
            GET_LOCATION,
            &[Value::Object(crate::scripting::value::OBJECT_INVALID)],
        )
        .remove(0);
        call(&mut w, b, SET_LOCATION, &[Value::Object(b), nowhere]);
        assert_eq!(orientation(&mut w, b), Vec3::ZERO);
        assert!((ring_facing(w.get(b).unwrap()) - 90.0).abs() < 1e-3);
    }

    /// The facing apply (`ScriptBackend::SetFacing` 0x00655170) of `SetFacingPosition` (0x006556B0): an object not active
    /// takes the 3-D direction itself (`CCObject::SetOrientation` at 0x0065518B), tilted toward a point above it; an active
    /// creature turns on the ground alone (`SetDesiredFacing` 0x00A638B0 over (x, y, 0)).
    #[test]
    fn set_facing_position_tilts_only_an_inactive_object() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let face_up_north =
            |w: &mut crate::world::World| call_with_vector(w, c, SET_FACING_POSITION, Vec3::new(0.0, 3.0, 4.0));
        face_up_north(&mut w);
        assert!(
            near(orientation(&mut w, c), Vec3::new(0.0, 1.0, 0.0)),
            "active: horizontal and unit"
        );
        call(
            &mut w,
            c,
            SET_OBJECT_ACTIVE,
            &[Value::Object(c), Value::Int(0), Value::Int(0), Value::Int(0)],
        );
        assert!(!w.get(c).unwrap().active);
        face_up_north(&mut w);
        assert!(
            near(orientation(&mut w, c), Vec3::new(0.0, 0.6, 0.8)),
            "inactive: the direction itself"
        );
    }

    /// The loaders' vector (`CCObject::ReadFields` 0x0069AC75, `LoadFromStruct` 0x00698F84, `LoadPlacementFromStruct`
    /// 0x00697BD2): +Y turned by the file's quaternion (`Quaternion::GetYAxis` 0x004CBD30): a yaw alone gives the flat
    /// direction of that yaw, a pitch tilts it.
    #[test]
    fn the_loaders_take_the_quaternions_y_axis() {
        let half = 45f32.to_radians();
        // 90 degrees about +z: +Y turned to -X, the engine angle 90.
        let yaw = crate::math::Quat::from_xyzw(0.0, 0.0, half.sin(), half.cos()).y_axis();
        assert!(near(yaw, Vec3::new(-1.0, 0.0, 0.0)));
        // 90 degrees about +x: +Y turned to +Z.
        let pitch = crate::math::Quat::from_xyzw(half.sin(), 0.0, 0.0, half.cos()).y_axis();
        assert!(near(pitch, Vec3::new(0.0, 0.0, 1.0)));
    }

    /// `ScriptBackend::SetFacing` (0x00655170) to `MovementController::SetDesiredFacing` (0x00A638B0): the length test is of
    /// the 3-D direction (0x00A638BF to 0x00A638EA), so a point straight above an active creature passes it, and the ground's
    /// (0, 0) is normalized to (1, 0, 0): it faces east, it is not left as it was.
    #[test]
    fn set_facing_position_straight_above_turns_an_active_creature_east() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        call_with_vector(&mut w, c, SET_FACING_POSITION, Vec3::new(0.0, 0.0, 5.0));
        assert!(
            near(orientation(&mut w, c), Vec3::new(1.0, 0.0, 0.0)),
            "{:?}",
            orientation(&mut w, c)
        );
    }

    /// `SetFacingPosition` (0x006556B0): the direction is the point minus the object's own position (`SUBPS` at 0x0065575C),
    /// normalized (0x00451A30), so an inactive object away from the origin takes the unit vector from where it stands.
    #[test]
    fn set_facing_position_0x006556b0_faces_from_the_objects_position() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 1.0, 0.0));
        w.set_active(c, false);
        call_with_vector(&mut w, c, SET_FACING_POSITION, Vec3::new(1.0, 4.0, 4.0));
        assert!(
            near(orientation(&mut w, c), Vec3::new(0.0, 0.6, 0.8)),
            "{:?}",
            orientation(&mut w, c)
        );
    }

    /// `SetFacingPosition` (0x006556B0): a point at the object's own position normalizes (0x00451A30) to (1, 0, 0), east.
    #[test]
    fn set_facing_position_0x006556b0_at_its_own_spot_faces_east() {
        let (mut w, area) = world();
        let at = Vec3::new(2.0, 3.0, 0.0);
        let c = creature(&mut w, area, 0, at);
        w.set_active(c, false);
        call_with_vector(&mut w, c, SET_FACING_POSITION, at);
        assert!(near(orientation(&mut w, c), Vec3::new(1.0, 0.0, 0.0)));
    }

    /// `SetFacingPosition` (0x006556B0): an area, the module and the party are found by `GetGameObjectById` (0x00655713) but
    /// their slot 0x18 answers null (0x00655729), so none is faced: the vector each holds stays, and none is among the
    /// objects the script placed.
    #[test]
    fn set_facing_position_0x006556b0_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let party = w.add(
            ObjectType::Party,
            "",
            "",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let before = Vec3::new(0.0, 1.0, 0.0);
        for o in [area, w.module(), party] {
            w.get_mut(o).unwrap().orientation = before;
            w.placed.clear();
            call_with_vector(&mut w, o, SET_FACING_POSITION, Vec3::new(5.0, 0.0, 0.0));
            assert_eq!(w.get(o).unwrap().orientation, before, "{o}");
            assert!(!w.placed.contains(&o), "{o}");
        }
    }

    /// `SetFacingPosition` (0x006556B0): an id that finds nothing (`JZ` at 0x0065571C) faces nothing and the command still
    /// succeeds (0x00655780), pushing nothing: the script runs on and the caller's own vector is as it was.
    #[test]
    fn set_facing_position_0x006556b0_of_no_object_does_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let before = Vec3::new(0.0, 1.0, 0.0);
        w.get_mut(c).unwrap().orientation = before;
        let cells = [
            Value::Object(crate::scripting::value::OBJECT_INVALID),
            Value::Float(5.0),
            Value::Float(0.0),
            Value::Float(0.0),
        ];
        let left = call_counted(&mut w, c, SET_FACING_POSITION, &cells, 2);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(c).unwrap().orientation, before);
    }

    /// `SetOrientation` (0x00655340): an area, the module and the party are found by `GetGameObjectById` but their slot 0x18
    /// answers null (0x006553AD), so nothing is stored: the vector each holds stays.
    #[test]
    fn set_orientation_0x00655340_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let party = w.add(
            ObjectType::Party,
            "",
            "",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        let before = Vec3::new(0.0, 1.0, 0.0);
        for o in [area, w.module(), party] {
            w.get_mut(o).unwrap().orientation = before;
            call_with_vector(&mut w, o, SET_ORIENTATION, Vec3::new(3.0, 0.0, 0.0));
            assert_eq!(w.get(o).unwrap().orientation, before, "{o}");
        }
    }

    /// `SetOrientation` (0x00655340): an id that finds nothing (0x006553A0) stores nothing and the command still succeeds
    /// (0x006553F1): the script runs on and the caller's own vector is as it was.
    #[test]
    fn set_orientation_0x00655340_of_no_object_does_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let before = Vec3::new(0.0, 1.0, 0.0);
        w.get_mut(c).unwrap().orientation = before;
        let cells = [
            Value::Object(crate::scripting::value::OBJECT_INVALID),
            Value::Float(0.0),
            Value::Float(0.0),
            Value::Float(3.0),
        ];
        let left = call_counted(&mut w, c, SET_ORIENTATION, &cells, 2);
        assert!(left.is_empty(), "{left:?}");
        assert_eq!(w.get(c).unwrap().orientation, before);
    }

    /// `SetOrientation` (0x00655340): the object popped first (0x00655363), then the vector (0x00655383), and nothing
    /// pushed: the cell under the arguments is all that stays, and the vector's cells are x, y, z in the order pushed.
    #[test]
    fn set_orientation_0x00655340_pops_an_object_and_a_vector_and_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let under = Value::Int(7);
        // The cells from the top down: the object, then z, y, x.
        let cells = [
            Value::Object(c),
            Value::Float(0.0),
            Value::Float(4.0),
            Value::Float(3.0),
            under.clone(),
        ];
        let left = call_counted(&mut w, c, SET_ORIENTATION, &cells, 2);
        assert_eq!(left, [under]);
        assert!(near(w.get(c).unwrap().orientation, Vec3::new(0.6, 0.8, 0.0)));
    }

    /// `SetOrientation` (0x00655340) stores `Vector3::Normalized`'s answer (0x00451A30, called at 0x006553D5): a vector of
    /// squared length 1e-6 or less, the zero vector too, is (1, 0, 0) whatever its direction; a longer one keeps its
    /// direction at length 1.
    #[test]
    fn set_orientation_0x00655340_stores_a_tiny_vector_as_east() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for tiny in [Vec3::ZERO, Vec3::new(0.0, 5e-4, 0.0), Vec3::new(0.0, 0.0, -5e-4)] {
            w.get_mut(c).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
            call_with_vector(&mut w, c, SET_ORIENTATION, tiny);
            assert_eq!(w.get(c).unwrap().orientation, Vec3::new(1.0, 0.0, 0.0), "{tiny:?}");
        }
        call_with_vector(&mut w, c, SET_ORIENTATION, Vec3::new(0.0, 2e-3, 0.0));
        assert!(near(w.get(c).unwrap().orientation, Vec3::new(0.0, 1.0, 0.0)));
    }

    /// `GetOrientation` (0x00655290): an object's +0x130 pushed as stored (0x00655307), a short or tilted vector not
    /// normalized.
    #[test]
    fn get_orientation_0x00655290_pushes_the_vector_as_stored() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for v in [Vec3::new(0.0, 0.3, 0.4), Vec3::new(2.0, -1.0, 0.5)] {
            w.get_mut(c).unwrap().orientation = v;
            assert_eq!(orientation(&mut w, c), v);
        }
    }

    /// `GetOrientation` (0x00655290): an id that finds nothing (0x006552DC) pushes the zeroed vector.
    #[test]
    fn get_orientation_0x00655290_of_no_object_is_zero() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let got = call(
            &mut w,
            c,
            GET_ORIENTATION,
            &[Value::Object(crate::scripting::value::OBJECT_INVALID)],
        );
        assert_eq!(got, [Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)]);
    }

    /// `GetOrientation` (0x00655290): an area is found by `GetGameObjectById` but its slot 0x18 answers null (0x006552E9), which
    /// jumps past the copy of +0x130 (0x00655307) to the push (0x00655313) of the vector zeroed at 0x00655299: (0, 0, 0).
    #[test]
    fn get_orientation_0x00655290_of_an_area_is_zero() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(area).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let got = call(&mut w, c, GET_ORIENTATION, &[Value::Object(area)]);
        assert_eq!(got, [Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)]);
    }

    /// `GetOrientation` (0x00655290): the module and the party are found by `GetGameObjectById` too, and their slot 0x18
    /// answers null as an area's does (0x006552E9): (0, 0, 0), whatever vector they hold.
    #[test]
    fn get_orientation_0x00655290_of_the_module_or_the_party_is_zero() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let party = w.add(
            ObjectType::Party,
            "",
            "",
            crate::scripting::value::OBJECT_INVALID,
            Vec3::ZERO,
        );
        for o in [w.module(), party] {
            w.get_mut(o).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
            let got = call(&mut w, c, GET_ORIENTATION, &[Value::Object(o)]);
            assert_eq!(got, [Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)], "{o}");
        }
    }

    /// `GetOrientation` (0x00655290): one object popped (0x006552B3) and one vector pushed (0x0065531E), for an object and
    /// for none: the cell under the argument stays where it was, under the three floats.
    #[test]
    fn get_orientation_0x00655290_pops_one_object_and_pushes_one_vector() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let under = Value::Int(7);
        let got = call_counted(&mut w, c, GET_ORIENTATION, &[Value::Object(c), under.clone()], 1);
        assert_eq!(
            got,
            [under.clone(), Value::Float(0.0), Value::Float(1.0), Value::Float(0.0)]
        );
        let none = Value::Object(crate::scripting::value::OBJECT_INVALID);
        let got = call_counted(&mut w, c, GET_ORIENTATION, &[none, under.clone()], 1);
        assert_eq!(got, [under, Value::Float(0.0), Value::Float(0.0), Value::Float(0.0)]);
    }

    /// `ScriptBackend::SetFacing` (0x00655170) on an active object that is neither a creature nor a placeable (slot +0x10 null,
    /// 0x0065519B): `Vector3::ToAngle` (0x004EE570, atan2(-x, y)) of the direction to its slot 0x78 (`CCObject::SetFacing(float)`
    /// 0x00699EB0): a waypoint faces along the direction on the ground, its tilt not kept.
    #[test]
    fn set_facing_0x00655170_sets_another_active_object_to_the_angle_along() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
        assert!(w.get(wp).unwrap().is_active());
        call_with_vector(&mut w, wp, SET_FACING_POSITION, Vec3::new(-3.0, 0.0, 0.0));
        let facing = w.get(wp).unwrap().facing();
        assert!((facing - 90.0).abs() < 1e-3, "west: {facing}");
        call_with_vector(&mut w, wp, SET_FACING_POSITION, Vec3::new(0.0, 3.0, 4.0));
        let facing = w.get(wp).unwrap().facing();
        assert!(facing.abs() < 1e-3, "north, up: {facing}");
        assert!(
            orientation(&mut w, wp).z.abs() < 1e-5,
            "the tilt is not kept: {:?}",
            orientation(&mut w, wp)
        );
    }

    /// A placement saved and read again, as a save writes field 5 (`CCObject::SaveToStruct` 0x00697EE0, 0x00697F34 to
    /// 0x00697FAD) and a load reads it (`LoadPlacementFromStruct` 0x00697B50: `GetYAxis` 0x004CBD30 into +0x130).
    fn saved_and_read(o: &crate::world::state::object::Object) -> Vec3 {
        o.saved_rotation().y_axis()
    }

    /// An object with no model (a waypoint, a trigger) is saved as `FromYawPitchRoll(ToAngle(v), Elevation(v), 0)`
    /// (0x00697F5E to 0x00697F81): its vector comes back from a save, tilted or not; a never-set (0, 0, 0) is saved as the
    /// identity and so comes back as (0, 1, 0), north.
    #[test]
    fn save_to_struct_0x00697ee0_keeps_a_modelless_objects_vector_through_a_save() {
        let (mut w, area) = world();
        let wp = w.add(
            crate::world::state::object::ObjectType::Waypoint,
            "wp",
            "wp",
            area,
            Vec3::ZERO,
        );
        let (s, k) = 30f32.to_radians().sin_cos();
        for v in [Vec3::new(-s, k, 0.0), Vec3::new(-s * 0.6, k * 0.6, 0.8)] {
            w.get_mut(wp).unwrap().orientation = v;
            let back = saved_and_read(w.get(wp).unwrap());
            assert!(near(back, v), "{v:?} came back as {back:?}");
        }
        w.get_mut(wp).unwrap().orientation = Vec3::ZERO;
        assert!(near(saved_and_read(w.get(wp).unwrap()), Vec3::new(0.0, 1.0, 0.0)));
    }

    /// A creature is saved by its model's turn (`AnimBase::GetOrientation` 0x00A5CD00), which takes the yaw of +0x130 alone
    /// (`AnimBase::SetFacingFromDirection` 0x00A5CBE0 with its elevation flag off): a tilted creature comes back from a save
    /// level, facing the same way.
    #[test]
    fn save_to_struct_0x00697ee0_writes_a_creatures_yaw_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
        assert!(near(saved_and_read(w.get(c).unwrap()), Vec3::new(0.0, 1.0, 0.0)));
    }

    /// `CCCreature::OnOrientationChanged` 0x006A0190 runs `CCObject::OnOrientationChanged` 0x006955C0 first (0x006A0193): a
    /// creature turned to a new facing, tilted or not, has a model that takes that facing's yaw alone and stays level.
    #[test]
    fn cccreature_on_orientation_changed_turns_the_model_by_the_yaw_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for v in [
            Vec3::new(0.6, 0.0, 0.8),
            Vec3::new(-0.6, -0.6, 0.5),
            Vec3::new(0.6, -0.8, 0.0),
        ] {
            w.get_mut(c).unwrap().orientation = v;
            let q = w.get(c).unwrap().saved_rotation();
            assert!((q.yaw() - v.to_angle()).abs() < 1e-3, "{v:?}: yaw {}", q.yaw());
            assert!(
                q.pitch().abs() < 1e-3 && q.roll().abs() < 1e-3,
                "{v:?}: {} {}",
                q.pitch(),
                q.roll()
            );
        }
    }

    /// A placeable's model is made with the quaternion it was loaded with (`CCPlaceable::OnModelReady` 0x00751FB0 at
    /// 0x00752015): saved untouched, that quaternion is written as it was read, its roll too; turned, the model keeps its pitch
    /// and roll under the new yaw (`CCObject::OnOrientationChanged` 0x006955C0).
    #[test]
    fn save_to_struct_0x00697ee0_writes_a_placeables_model_turn() {
        use crate::math::Quat;
        let (mut w, area) = world();
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            area,
            Vec3::ZERO,
        );
        let loaded = Quat::from_yaw_pitch_roll(40.0, 10.0, 20.0);
        w.get_mut(p).unwrap().load_rotation(loaded);
        assert_eq!(w.get(p).unwrap().saved_rotation(), loaded, "untouched: the file's bits");
        w.get_mut(p).unwrap().set_facing(-70.0);
        let turned = w.get(p).unwrap().saved_rotation();
        assert!((turned.yaw() + 70.0).abs() < 1e-3, "the new yaw: {}", turned.yaw());
        assert!((turned.pitch() - 10.0).abs() < 1e-3 && (turned.roll() - 20.0).abs() < 1e-3);
    }

    /// `placeable_types` with one row's `TurnRate` (hash 0x5F75A070, read by `CCPlaceable::ReadFields` 0x00750370 at 0x007508BF).
    struct Turner(f32);

    impl Data for Turner {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (table == 93 && column == "TurnRate").then_some(self.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `ScriptBackend::SetFacing` (0x00655170) on an active placeable gives it `CCPlaceable::SetFacingAngle` (0x0074BB10), and
    /// `CCPlaceable::UpdateTurn` (0x0074CE50, from `CCPlaceable::AIUpdate` 0x0074D8C0 at 0x0074DA28) turns it each update at its
    /// placeable_types TurnRate (Ballista 2's 20 degrees a second): not at once, never past the angle. A type with no rate takes
    /// the angle at once (0x0074CEF2).
    #[test]
    fn set_facing_turns_a_placeable_over_time_at_its_turn_rate() {
        for (rate, after_one_second) in [(20.0, 20.0), (0.0, 90.0)] {
            let (mut w, area) = world();
            let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
            let data = Turner(rate);
            let script = Arc::new(Script::assemble(
                "test",
                vec![
                    Op::Const(Value::Int(0)),
                    Op::Const(Value::Float(90.0)),
                    Op::Const(Value::Object(p)),
                    Op::Action {
                        command: SET_FACING,
                        args: 3,
                    },
                    Op::Retn,
                ],
            ));
            let mut machine = Machine::default();
            machine.caller = p;
            let mut f = Functions::new(&mut w);
            f.data = Some(&data);
            machine.run(&script, &mut f).unwrap();
            placeable_update_turn(&mut w, Some(&data), p, 1.0);
            let turned = w.get(p).unwrap().facing();
            assert!((turned - after_one_second).abs() < 1e-3, "rate {rate}: {turned}");
            for _ in 0..10 {
                placeable_update_turn(&mut w, Some(&data), p, 1.0);
            }
            assert!((w.get(p).unwrap().facing() - 90.0).abs() < 1e-3, "rate {rate}");
        }
    }
}

/// `GameModeDialog::ReactivateHostiles` (0x0068F7A0), from dialogue mode's leave (0x006910D0): the objects its enter
/// deactivated (`DeactivateHostiles` 0x0068F6B0) activated again, through the mode switch as the game runs it.
#[cfg(test)]
mod reactivate_hostiles_tests {
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world whose controlled creature is in an area, and the area.
    fn scene() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
        crate::game::party::selection::select(&mut crate::scripting::commands::Functions::new(&mut w), hero, false);
        (w, area)
    }

    /// A living creature of `group` in `area`, its hostility cached as its grouping writes it (group 1 hostile to the
    /// party's, group 2 not).
    fn grouped(w: &mut World, area: u32, group: i32) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("group", group);
        crate::game::combat::perception::cache_hostility(w, c);
        w.set_dead_for_test(c, false);
        c
    }

    fn active(w: &World, o: u32) -> bool {
        w.get(o).unwrap().active
    }

    /// Slot +0x140 with 1 (0x0068F800) for each listed object that exists, with no test of its death: one that died during
    /// the conversation is activated as one alive.
    #[test]
    fn reactivate_hostiles_0x0068f7a0_activates_each_listed_object_dead_or_alive() {
        let (mut w, area) = scene();
        let alive = grouped(&mut w, area, 1);
        let dying = grouped(&mut w, area, 1);
        w.switch_mode(GameMode::Dialog, true);
        assert!(!active(&w, alive) && !active(&w, dying));
        w.set_dead_for_test(dying, true);
        w.switch_mode(GameMode::Explore, true);
        assert!(active(&w, alive));
        assert!(active(&w, dying));
    }

    /// An id that resolves to no object any more (`GetObjectById` null, the JZ at 0x0068F7F4) is skipped and the walk goes
    /// on: the listed object after it is activated.
    #[test]
    fn reactivate_hostiles_0x0068f7a0_skips_an_object_gone_and_goes_on() {
        let (mut w, area) = scene();
        let gone = grouped(&mut w, area, 1);
        let kept = grouped(&mut w, area, 1);
        w.switch_mode(GameMode::Dialog, true);
        assert!(!active(&w, gone) && !active(&w, kept));
        crate::world::destroy::queue(&mut w, gone, 0.0);
        w.destroy_due();
        assert!(w.get(gone).is_none());
        w.switch_mode(GameMode::Explore, true);
        assert!(w.get(gone).is_none());
        assert!(active(&w, kept));
    }

    /// The list is emptied after the walk (0x005198D0 with 0 at 0x0068F80F): an object it held, made inactive again by
    /// another cause after the leave, is not activated by a second walk.
    #[test]
    fn reactivate_hostiles_0x0068f7a0_empties_the_list() {
        let (mut w, area) = scene();
        let c = grouped(&mut w, area, 1);
        w.switch_mode(GameMode::Dialog, true);
        w.switch_mode(GameMode::Explore, true);
        assert!(active(&w, c));
        w.set_active(c, false);
        w.reactivate_hostiles();
        assert!(!active(&w, c));
    }

    /// The walk is the list's order, index 0 upward (ESI from 0 at 0x0068F7BF, stepped at 0x0068F804): the order the enter
    /// listed the objects in, so each activation's `ResumeEffects` request is filed in that order.
    #[test]
    fn reactivate_hostiles_0x0068f7a0_activates_in_the_lists_order() {
        use crate::world::state::effects_holder::HolderEffects;
        let (mut w, area) = scene();
        let listed = [
            grouped(&mut w, area, 1),
            grouped(&mut w, area, 1),
            grouped(&mut w, area, 1),
        ];
        w.switch_mode(GameMode::Dialog, true);
        assert!(listed.iter().all(|&c| !active(&w, c)));
        w.effects_requests.clear();
        w.switch_mode(GameMode::Explore, true);
        let resumed: Vec<u32> = w
            .effects_requests
            .iter()
            .filter(|(o, request)| *request == HolderEffects::Resume && listed.contains(o))
            .map(|&(o, _)| o)
            .collect();
        assert_eq!(resumed, listed);
    }

    /// Only the listed objects are activated: one made inactive during the conversation by another cause, not on the list,
    /// stays inactive when the mode is left.
    #[test]
    fn reactivate_hostiles_0x0068f7a0_leaves_an_object_not_listed_inactive() {
        let (mut w, area) = scene();
        let hostile = grouped(&mut w, area, 1);
        let friend = grouped(&mut w, area, 2);
        w.switch_mode(GameMode::Dialog, true);
        assert!(active(&w, friend), "a friend is not deactivated, so not listed");
        w.set_active(friend, false);
        w.switch_mode(GameMode::Explore, true);
        assert!(active(&w, hostile));
        assert!(!active(&w, friend));
    }
}

/// `GameModeDialog::DeactivateHostiles` (0x0068F6B0), from `BeginConversation` (0x006913E0): over `ClientAIMaster`'s id list,
/// each creature alive, cached hostile and active is deactivated (slot 0x140 with 0) and put on the +0x1B8 list.
#[cfg(test)]
mod deactivate_hostiles_tests {
    use crate::game::combat::perception::IS_HOSTILE;
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// A world whose controlled creature is in an area, and the area.
    fn scene() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
        let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
        crate::game::party::selection::select(&mut crate::scripting::commands::Functions::new(&mut w), hero, false);
        (w, area)
    }

    /// A living creature of `group` in `area`, its hostility cached as its grouping writes it (group 1 hostile to the
    /// party's, group 2 not).
    fn grouped(w: &mut World, area: u32, group: i32) -> u32 {
        let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("group", group);
        crate::game::combat::perception::cache_hostility(w, c);
        w.set_dead_for_test(c, false);
        c
    }

    fn active(w: &World, o: u32) -> bool {
        w.get(o).unwrap().active
    }

    /// Alive (0x0068F734), cached hostile (0x0068F74C) and active (0x0068F75B): slot 0x140 with 0 (0x0068F769) and the id
    /// pushed on +0x1B8 (0x0068F782).
    #[test]
    fn deactivate_hostiles_0x0068f6b0_deactivates_and_lists_a_living_active_hostile() {
        let (mut w, area) = scene();
        let c = grouped(&mut w, area, 1);
        assert_ne!(w.get(c).unwrap().state.get(IS_HOSTILE).copied().unwrap_or(0), 0);
        w.switch_mode(GameMode::Dialog, true);
        assert!(!active(&w, c));
        assert_eq!(w.dialog_deactivated, [c]);
    }

    /// The byte read is the cached IsHostile (+0x4E8, JZ at 0x0068F74C): a creature grouped friendly and then made hostile
    /// in the matrix, its cache not refreshed, stays active and unlisted.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_reads_the_cached_hostility_not_the_matrix() {
        let (mut w, area) = scene();
        let friend = grouped(&mut w, area, 2);
        w.set_hostile(0, 2, true);
        assert_eq!(w.get(friend).unwrap().state.get(IS_HOSTILE).copied().unwrap_or(0), 0);
        w.deactivate_hostiles();
        assert!(active(&w, friend));
        assert!(w.dialog_deactivated.is_empty());
    }

    /// IsDead (slot 0x1D0) nonzero, the JNZ at 0x0068F734: a dead hostile is left active and unlisted.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_skips_a_dead_hostile() {
        let (mut w, area) = scene();
        let dead = grouped(&mut w, area, 1);
        w.set_dead_for_test(dead, true);
        w.deactivate_hostiles();
        assert!(active(&w, dead));
        assert!(w.dialog_deactivated.is_empty());
    }

    /// `CCObject::IsActive` false (JZ at 0x0068F75B): a hostile already inactive, or active with a deactivation pending, is
    /// not deactivated again nor listed; the pending mark stays.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_skips_a_hostile_not_active() {
        let (mut w, area) = scene();
        let inactive = grouped(&mut w, area, 1);
        let pending = grouped(&mut w, area, 1);
        w.set_active(inactive, false);
        w.get_mut(pending).unwrap().deactivating = true;
        w.deactivate_hostiles();
        assert!(w.dialog_deactivated.is_empty());
        assert!(!active(&w, inactive));
        let p = w.get(pending).unwrap();
        assert!(p.active && p.deactivating);
    }

    /// Slot 0x10 null for what is not a creature (JZ at 0x0068F71B): a placeable carrying the hostile byte is left alone.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_skips_an_object_not_a_creature() {
        let (mut w, area) = scene();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert(IS_HOSTILE, 1);
        let c = grouped(&mut w, area, 1);
        w.deactivate_hostiles();
        assert!(active(&w, p));
        assert_eq!(w.dialog_deactivated, [c], "the walk goes on past it");
    }

    /// The push follows slot 0x140 whatever it did: a hostile party member, kept active by `SetActive`'s party exception, is
    /// listed all the same.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_lists_a_party_member_it_could_not_deactivate() {
        let (mut w, area) = scene();
        let ally = grouped(&mut w, area, 1);
        w.get_mut(ally)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::ACTIVE);
        w.deactivate_hostiles();
        assert!(active(&w, ally));
        assert_eq!(w.dialog_deactivated, [ally]);
    }

    /// The walk is `ClientAIMaster`'s order (GetNext 0x0071C190), not the ids'; each push appends after what the list holds,
    /// which is not emptied here.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_lists_in_the_masters_order_after_what_is_held() {
        let (mut w, area) = scene();
        let a = grouped(&mut w, area, 1);
        let b = grouped(&mut w, area, 1);
        let c = grouped(&mut w, area, 1);
        w.visible_order.retain(|&v| v != a);
        w.visible_order.push(a);
        w.deactivate_hostiles();
        assert_eq!(w.dialog_deactivated, [b, c, a]);
        let d = grouped(&mut w, area, 1);
        w.deactivate_hostiles();
        assert_eq!(w.dialog_deactivated, [b, c, a, d]);
    }

    /// Only `ClientAIMaster`'s list (app+0xC4) is walked: a hostile not on it stays active and unlisted.
    #[test]
    fn deactivate_hostiles_0x0068f6b0_walks_only_the_masters_list() {
        let (mut w, area) = scene();
        let off = grouped(&mut w, area, 1);
        w.visible_order.retain(|&v| v != off);
        w.deactivate_hostiles();
        assert!(active(&w, off));
        assert!(w.dialog_deactivated.is_empty());
    }
}

/// `CCObject::SetActive` (0x00698CD0), through `World::set_active` (the class's slot 0x140: `CCCreature::SetActive` 0x006B5D90,
/// `CCPlaceable::SetActive` 0x0074F200), for objects outside the active party.
#[cfg(test)]
mod clear_type2_effect_visuals_in_area_tests {
    use crate::game::effects::{EffectData, EngineArguments, TYPE_VISUAL_EFFECT};
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::effects_holder::HolderEffects;
    use crate::world::state::object::ObjectType;

    /// A host whose placeable state rows offer the placeable's appearance as Action0 and nothing else.
    struct Chests;
    impl crate::world::game::Data for Chests {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn placeable_state(&self, appearance: i32, _: i32) -> Option<[i32; 7]> {
            Some([appearance, 0, 0, 0, 0, 0, 0])
        }
    }

    /// An effect of `kind`, its visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0) or not.
    fn effect(id: i32, kind: i32, made: bool) -> EffectData {
        EffectData {
            id,
            kind,
            engine: EngineArguments {
                ints: if made { vec![0, 0, 77] } else { Vec::new() },
                ..Default::default()
            },
            ..EffectData::default()
        }
    }

    /// A type 2 effect with its visual made.
    fn shimmer(id: i32) -> EffectData {
        effect(id, 2, true)
    }

    /// A creature dead, interactive and with money to loot: its slot 0x94 (0x006BA840) answers true.
    fn corpse(w: &mut World, area: u32) -> u32 {
        let c = w.add(ObjectType::Creature, "corpse", "corpse", area, Vec3::ZERO);
        w.set_dead_for_test(c, true);
        w.set_money(c, 5);
        assert!(crate::world::creature::effect_queries::creature_should_show_interactive_effect(w, c));
        c
    }

    /// A placeable whose primary action is `action`, holding `items` items.
    fn chest(w: &mut World, area: u32, action: i32, items: usize) -> u32 {
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let o = w.get_mut(p).unwrap();
        o.appearance = action;
        o.inventory.extend((0..items).map(|i| 1000 + i as u32));
        p
    }

    /// The stops asked of the holders, run by the host with its tables.
    fn drain(w: &mut World) {
        let mut f = Functions::new(w);
        f.data = Some(&Chests);
        crate::game::effects::apply_requested_effects(&mut f);
    }

    fn stopped(w: &World, o: u32) -> Vec<bool> {
        w.get(o).unwrap().effects.iter().map(|e| e.visual_stopped).collect()
    }

    /// 0x007F309D answering true, then `StopEffectVisualsMatching` (CALL at 0x007F30E3) with `RemoveVisualEffectKeep`
    /// (0x007A0210): the visual stopped, the host handed its stop, the effect still listed and valid.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_stops_a_lootable_corpses_type_2_visual() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area);
        w.get_mut(c).unwrap().effects = vec![shimmer(1)].into();
        w.switch_mode(GameMode::Dialog, true);
        let effects = &w.get(c).unwrap().effects;
        assert_eq!(effects.len(), 1);
        assert!(effects[0].visual_stopped && !effects[0].invalid);
        assert_eq!(w.pictures.stops, [(c, 1, false)]);
    }

    /// `JZ` at 0x007F30A1: a creature whose slot 0x94 answers false (a live one, 0x006BA85B) keeps its visual.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_spares_a_live_creature() {
        let (mut w, area) = world();
        let live = creature(&mut w, area, 2, Vec3::ZERO);
        w.set_dead_for_test(live, false);
        w.set_money(live, 5);
        w.get_mut(live).unwrap().effects = vec![shimmer(1)].into();
        w.switch_mode(GameMode::Dialog, true);
        drain(&mut w);
        assert_eq!(stopped(&w, live), [false]);
        assert!(w.pictures.stops.is_empty());
    }

    /// A placeable's slot 0x94 (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940) answering true, for a primary action
    /// of 3 and of 0xB with items held: its type 2 visual is stopped once the host has run the stop with the tables.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_stops_a_lootable_placeables_type_2_visual() {
        for action in [3, 0xB] {
            let (mut w, area) = world();
            let p = chest(&mut w, area, action, 1);
            w.get_mut(p).unwrap().effects = vec![shimmer(1)].into();
            w.switch_mode(GameMode::Dialog, true);
            assert!(
                w.effects_requests.contains(&(p, HolderEffects::StopType2Visuals)),
                "action {action}"
            );
            drain(&mut w);
            let e = &w.get(p).unwrap().effects[0];
            assert!(e.visual_stopped && !e.invalid, "action {action}");
            assert_eq!(w.pictures.stops, [(p, 1, false)], "action {action}");
        }
    }

    /// `JZ` at 0x007F30A1 for a placeable: holding nothing (0x0074E962), not interactive (0x0074E94C) or offering another
    /// primary action (0x0074E980), it keeps its type 2 visual.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_spares_a_placeable_that_shows_no_interactive_effect() {
        let (mut w, area) = world();
        let empty = chest(&mut w, area, 3, 0);
        let inert = chest(&mut w, area, 3, 1);
        w.get_mut(inert).unwrap().state.insert("interactive", 0);
        let door = chest(&mut w, area, 1, 1);
        for p in [empty, inert, door] {
            w.get_mut(p).unwrap().effects = vec![shimmer(1)].into();
        }
        w.switch_mode(GameMode::Dialog, true);
        drain(&mut w);
        for p in [empty, inert, door] {
            assert_eq!(stopped(&w, p), [false]);
        }
        assert!(w.pictures.stops.is_empty());
    }

    /// Any other class's slot 0x94 is `CCObject`'s `ReturnFalse` (0x005C5E80): an item keeps its type 2 visual and has
    /// nothing asked of its holder.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_spares_an_object_of_another_class() {
        let (mut w, area) = world();
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.get_mut(item).unwrap().effects = vec![shimmer(1)].into();
        w.switch_mode(GameMode::Dialog, true);
        assert!(!w.effects_requests.iter().any(|&(o, _)| o == item));
        drain(&mut w);
        assert_eq!(stopped(&w, item), [false]);
        assert!(w.pictures.stops.is_empty());
    }

    /// The matcher is `TypeIs` 2 (0x651810 with 2, pushed at 0x007F30CE): a visual effect, type 4, on a holder whose type 2
    /// visual is stopped keeps its own, on a creature and on a placeable.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_matches_type_2_alone() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area);
        let p = chest(&mut w, area, 3, 1);
        for o in [c, p] {
            w.get_mut(o).unwrap().effects = vec![effect(1, TYPE_VISUAL_EFFECT, true), shimmer(2)].into();
        }
        w.switch_mode(GameMode::Dialog, true);
        drain(&mut w);
        assert_eq!(stopped(&w, c), [false, true]);
        assert_eq!(stopped(&w, p), [false, true]);
    }

    /// `StopEffectVisualsMatching` adds `InvalidWordIs` 0 (0x6953E0, pushed at 0x007A0820): an invalid type 2 effect keeps
    /// its visual, on a creature and on a placeable.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_leaves_an_invalid_effect_alone() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area);
        let p = chest(&mut w, area, 3, 1);
        for o in [c, p] {
            let mut stale = shimmer(1);
            stale.invalid = true;
            w.get_mut(o).unwrap().effects = vec![stale, shimmer(2)].into();
        }
        w.switch_mode(GameMode::Dialog, true);
        drain(&mut w);
        assert_eq!(stopped(&w, c), [false, true]);
        assert_eq!(stopped(&w, p), [false, true]);
        assert_eq!(w.pictures.stops.len(), 2);
    }

    /// `RemoveVisualEffect` (0x007A0150) leaves an effect with no visual made alone (the handle's test at 0x007A0162): nothing
    /// is marked and the host is handed no stop.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_hands_no_stop_for_a_visual_not_made() {
        let (mut w, area) = world();
        let c = corpse(&mut w, area);
        let p = chest(&mut w, area, 3, 1);
        for o in [c, p] {
            w.get_mut(o).unwrap().effects = vec![effect(1, 2, false)].into();
        }
        w.switch_mode(GameMode::Dialog, true);
        drain(&mut w);
        assert_eq!(stopped(&w, c), [false]);
        assert_eq!(stopped(&w, p), [false]);
        assert!(w.pictures.stops.is_empty());
    }

    /// The list walked is the current area's (+0x690 of `CurrentArea` 0x005FE470, 0x007F3040 to 0x007F3045): an object of
    /// another area keeps its type 2 visual.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_walks_the_current_area_alone() {
        let (mut w, area) = world();
        let elsewhere = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let far_corpse = corpse(&mut w, elsewhere);
        let far_chest = chest(&mut w, elsewhere, 3, 1);
        let near = corpse(&mut w, area);
        for o in [far_corpse, far_chest, near] {
            w.get_mut(o).unwrap().effects = vec![shimmer(1)].into();
        }
        w.switch_mode(GameMode::Dialog, true);
        assert!(!w.effects_requests.iter().any(|&(o, _)| o == far_chest));
        drain(&mut w);
        assert_eq!(stopped(&w, far_corpse), [false]);
        assert_eq!(stopped(&w, far_chest), [false]);
        assert_eq!(stopped(&w, near), [true]);
    }

    /// The callers: dialogue mode's enter (0x0068FE40, CALL at 0x0068FED0) and the cutscene's (0x00692980, CALL at
    /// 0x00692BFF) run it; explore's enter does not.
    #[test]
    fn clear_type2_effect_visuals_in_area_0x007f2ff0_runs_at_the_dialogues_and_the_cutscenes_enter() {
        for mode in [GameMode::Dialog, GameMode::Cutscene] {
            let (mut w, area) = world();
            let c = corpse(&mut w, area);
            let p = chest(&mut w, area, 3, 1);
            for o in [c, p] {
                w.get_mut(o).unwrap().effects = vec![shimmer(1)].into();
            }
            w.switch_mode(GameMode::Explore, true);
            assert_eq!(stopped(&w, c), [false], "explore's enter stops none");
            assert!(!w.effects_requests.contains(&(p, HolderEffects::StopType2Visuals)));
            w.switch_mode(mode, true);
            assert_eq!(stopped(&w, c), [true], "{mode:?}");
            assert!(
                w.effects_requests.contains(&(p, HolderEffects::StopType2Visuals)),
                "{mode:?}"
            );
            drain(&mut w);
            assert_eq!(stopped(&w, p), [true], "{mode:?}");
        }
    }
}

#[cfg(test)]
mod set_active_tests {
    use crate::game::commands::CommandData;
    use crate::game::commands::WAIT;
    use crate::gui::GameMode;
    use crate::math::Vec3;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::effects_holder::HolderEffects;
    use crate::world::state::object::ObjectType;

    fn wait(is_static: bool) -> CommandData {
        CommandData {
            kind: WAIT,
            floats: vec![1.0],
            is_static,
            ..CommandData::default()
        }
    }

    fn sync_asked(w: &World, o: u32) -> bool {
        w.effects_requests.contains(&(o, HolderEffects::RemoveSync))
    }

    /// 0x00698CDD-0x00698CEF: activating an object active with a deactivation pending only clears the mark and returns: it
    /// stays active, its commands are kept and no effect, picture or scene change is asked.
    #[test]
    fn set_active_0x00698cd0_an_activation_while_pending_only_clears_the_mark() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.deactivating = true;
        o.commands.push_back(wait(false));
        w.pictures.activity.clear();
        w.effects_requests.clear();
        w.set_active(c, true);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating);
        assert_eq!(o.commands.len(), 1);
        assert!(o.scene.shown());
        assert!(w.effects_requests.is_empty());
        assert!(w.pictures.activity.is_empty());
    }

    /// 0x00698D02, 0x00698D11: any other call writes the byte as asked and clears a pending deactivation, a deactivation
    /// included.
    #[test]
    fn set_active_0x00698cd0_writes_the_byte_and_clears_the_pending_mark() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().deactivating = true;
        w.set_active(c, false);
        let o = w.get(c).unwrap();
        assert!(!o.active && !o.deactivating);
        w.set_active(c, true);
        assert!(w.get(c).unwrap().is_active());
    }

    /// Slot 0x154 at 0x00698D5A, changed or not: a placeable's `UpdateAILevel` (0x0074D840) reads the byte just written, so it
    /// is at -1 while inactive and at a level again once active; a creature's `UpdateAILevel` (0x006A53E0) runs on a call
    /// that changes nothing too.
    #[test]
    fn set_active_0x00698cd0_runs_the_objects_ai_level_update_on_every_call() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.set_active(p, false);
        assert_eq!(crate::ai::ai_level::held_ai_level(&w, p), -1);
        w.set_active(p, true);
        assert!(crate::ai::ai_level::held_ai_level(&w, p) >= 0);
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.party_state.selection = vec![c];
        w.get_mut(c).unwrap().state.insert("ai_level", -1);
        assert!(w.get(c).unwrap().active);
        w.set_active(c, true);
        assert_eq!(
            crate::ai::ai_level::ai_level(&w, c),
            crate::ai::ai_level::chosen_ai_level(&w, c)
        );
        assert_ne!(crate::ai::ai_level::ai_level(&w, c), -1);
    }

    /// 0x00698D85: a deactivation is `SetVisible(0)`, for any kind of object.
    #[test]
    fn set_active_0x00698cd0_a_deactivation_hides_the_object() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for o in [c, wp] {
            assert!(w.get(o).unwrap().scene.shown());
            w.set_active(o, false);
            assert!(!w.get(o).unwrap().scene.shown(), "{o}");
        }
    }

    /// 0x00698D60-0x00698D81, 0x00698DCF: an activation shows an object that is not scene-controlled at once; a
    /// scene-controlled one (a creature) is left to the band pass, asked for at once, unless the dialogue running holds it.
    #[test]
    fn set_active_0x00698cd0_an_activation_shows_only_what_the_band_pass_does_not() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let talker = creature(&mut w, area, 0, Vec3::ZERO);
        for o in [wp, c, talker] {
            w.set_active(o, false);
        }
        w.band_pass_due = false;
        w.set_active(wp, true);
        assert!(w.get(wp).unwrap().scene.shown());
        assert!(!w.band_pass_due, "a waypoint is not scene-controlled");
        w.set_active(c, true);
        assert!(!w.get(c).unwrap().scene.shown());
        assert!(w.band_pass_due);
        w.interface.game_mode = GameMode::Dialog;
        w.scene_bound.insert(talker);
        w.set_active(talker, true);
        assert!(w.get(talker).unwrap().scene.shown());
    }

    /// Slot 0x144 with 3 at 0x00698DE5: a scene-controlled creature made inactive is handed the last band; made active it is
    /// on the scene-controlled list again (0x00698DCA), off it while inactive (0x00698E01).
    #[test]
    fn set_active_0x00698cd0_a_deactivation_hands_the_last_band_and_leaves_the_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.set_active(c, false);
        assert_eq!(
            crate::rendering::lod_band::band(&w, c),
            Some(crate::world::objects::scene::DEACTIVATED_BAND)
        );
        assert!(!crate::world::objects::scene::scene_controlled_list(&w, |_| true).contains(&c));
        w.set_active(c, true);
        assert!(crate::world::objects::scene::scene_controlled_list(&w, |_| true).contains(&c));
    }

    /// `ResumeEffects` (0x006978F0 at 0x00698E22) for an activation that changes the byte; none for one that does not.
    #[test]
    fn set_active_0x00698cd0_a_change_to_active_resumes_the_effects() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.effects_requests.clear();
        w.set_active(c, true);
        assert!(!w.effects_requests.contains(&(c, HolderEffects::Resume)));
        w.set_active(c, false);
        w.effects_requests.clear();
        w.set_active(c, true);
        assert!(w.effects_requests.contains(&(c, HolderEffects::Resume)));
        assert!(!sync_asked(&w, c));
    }

    /// The deactivating tail (0x00698E2D-0x00698E45): the visuals stopped, `RemoveSyncEffects` (0x007A0DC0 at 0x00698E3A)
    /// asked of the holder, then `ClearAllCommands(1, 1)`: the waiting command not static dropped, the static one kept.
    #[test]
    fn set_active_0x00698cd0_a_change_to_inactive_removes_sync_effects_and_clears_commands() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.commands.push_back(wait(false));
        o.commands.push_back(wait(true));
        w.effects_requests.clear();
        w.set_active(c, false);
        assert!(sync_asked(&w, c));
        assert!(!w.effects_requests.contains(&(c, HolderEffects::Resume)));
        let kept: Vec<bool> = w.get(c).unwrap().commands.iter().map(|q| q.is_static).collect();
        assert_eq!(kept, [true]);
    }

    /// The ability whose sync row has a Percentage above 0: its effects are sync (`CGameEffect::IsSync` 0x00A653D0).
    const SYNC_ABILITY: i32 = 1;
    /// An ability with no sync row.
    const PLAIN_ABILITY: i32 = 2;

    /// The sync table with one row, [`SYNC_ABILITY`]'s.
    struct SyncRows;

    impl crate::world::game::Data for SyncRows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            (table == crate::game::sync::TABLE_SYNC_ABILITIES && column == "Percentage" && row == SYNC_ABILITY)
                .then_some(0.5)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// A temporary grab of an ability, with an animation and a priority: sync where the ability has a sync row.
    fn grab(id: i32, ability: i32) -> crate::game::effects::EffectData {
        crate::game::effects::EffectData {
            id,
            kind: crate::game::sync::TYPE_GRABBED,
            duration_type: crate::game::effects::DURATION_TEMPORARY,
            ability,
            animation: 148,
            priority: 981,
            ..crate::game::effects::EffectData::default()
        }
    }

    /// `EffectsHolder::RemoveSyncEffects` (CALL 0x007A0DC0 at 0x00698E3A) runs inside the call: with the effects' tables at
    /// hand a deactivation that changes the byte has ended the holder's sync effects when it returns, an effect that is not
    /// sync kept, and nothing is left asked of the holder; an activation and a deactivation that changes nothing end none.
    #[test]
    fn set_active_0x00698cd0_a_change_to_inactive_ends_the_sync_effects_inside_the_call() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = vec![grab(1, SYNC_ABILITY), grab(2, PLAIN_ABILITY)].into();
        let held = |w: &World| {
            let listed = &w.get(c).unwrap().effects;
            listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect::<Vec<_>>()
        };
        let rows = SyncRows;
        let set = |w: &mut World, active: bool| {
            let mut f = crate::scripting::commands::Functions::new(w);
            f.data = Some(&rows);
            f.set_active(c, active);
        };
        set(&mut w, true);
        assert_eq!(held(&w), [1, 2], "an activation ends none");
        set(&mut w, false);
        assert_eq!(held(&w), [2]);
        assert!(!sync_asked(&w, c));
        w.get_mut(c).unwrap().effects.push(grab(3, SYNC_ABILITY));
        set(&mut w, false);
        assert_eq!(held(&w), [2, 3], "already inactive: no tail");
    }

    /// The JZ at 0x00698E0B: a deactivation of an object already inactive runs no tail: no sync-effect removal, no clear.
    #[test]
    fn set_active_0x00698cd0_deactivating_an_inactive_object_runs_no_tail() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.set_active(c, false);
        w.get_mut(c).unwrap().commands.push_back(wait(false));
        w.effects_requests.clear();
        w.set_active(c, false);
        assert!(!sync_asked(&w, c));
        assert_eq!(w.get(c).unwrap().commands.len(), 1);
    }

    /// A change of the byte is handed to the host's pictures (`Pictures::activity`: slot 0x8C's stop, `ResumeEffects`); a
    /// call that leaves it as it was is not.
    #[test]
    fn set_active_0x00698cd0_hands_each_change_to_the_pictures() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.pictures.activity.clear();
        w.set_active(c, true);
        w.set_active(c, false);
        w.set_active(c, false);
        w.set_active(c, true);
        assert_eq!(w.pictures.activity, [(c, false), (c, true)]);
    }
}

/// `CCCreature::SetActive` (0x006B5D90), the creature's slot 0x140, through `World::set_active` and `Functions::set_active`.
#[cfg(test)]
mod creature_set_active_tests {
    use crate::game::commands::CommandData;
    use crate::game::commands::WAIT;
    use crate::gui::GameMode;
    use crate::math::{Vec2, Vec3};
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::cell::Cell;

    /// Fixture: the host's ground height.
    const GROUND: f32 = 2.0;
    /// Fixture: the safe spot the host's search answers.
    const FOUND: Vec3 = Vec3::new(4.0, 5.0, GROUND);

    /// A host with ground everywhere at [`GROUND`] and a safe-place search that answers [`FOUND`], counting its searches.
    #[derive(Default)]
    struct Ground {
        searches: Cell<usize>,
    }

    impl crate::world::game::Data for Ground {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn ground_height(&self, _: Vec3) -> Option<f32> {
            Some(GROUND)
        }
        fn capsule_overlaps(&self, _: Vec3, _: f32, _: f32, _: f32) -> Option<bool> {
            Some(false)
        }
        fn controllers_overlap(
            &self,
            _: crate::world::placement::Placed,
            _: crate::world::placement::Placed,
        ) -> Option<bool> {
            Some(false)
        }
        fn snap_location(
            &self,
            _: Vec3,
            _: f32,
            _: Option<Vec2>,
            _: &crate::world::placement::SafeProbe,
        ) -> Option<Option<Vec3>> {
            self.searches.set(self.searches.get() + 1);
            Some(Some(FOUND))
        }
    }

    /// The creature's slot 0x140 with the host's tables, as a script's SetObjectActive calls it.
    fn set(w: &mut World, host: &Ground, c: u32, active: bool) {
        let mut f = crate::scripting::commands::Functions::new(w);
        f.data = Some(host);
        f.set_active(c, active);
    }

    fn wait() -> CommandData {
        CommandData {
            kind: WAIT,
            floats: vec![1.0],
            ..CommandData::default()
        }
    }

    fn position(w: &World, c: u32) -> Vec3 {
        w.get(c).unwrap().position
    }

    /// A living, active creature at the origin of `area`: one `CreatePhysicsController` builds for.
    fn alive(w: &mut World, area: u32) -> u32 {
        let c = creature(w, area, 0, Vec3::ZERO);
        w.set_dead_for_test(c, false);
        c
    }

    /// 0x006B5DCB-0x006B5DE6: an activation of a creature active with a deactivation pending clears the mark and returns:
    /// its commands are kept and no controller is made, so it is not snapped.
    #[test]
    fn creature_set_active_0x006b5d90_an_activation_while_pending_only_clears_the_mark() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.deactivating = true;
        o.commands.push_back(wait());
        let host = Ground::default();
        set(&mut w, &host, c, true);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating);
        assert_eq!(o.commands.len(), 1);
        assert_eq!(position(&w, c), Vec3::ZERO);
        assert_eq!(host.searches.get(), 0);
    }

    /// 0x006B5D9C-0x006B5DC6: a party member is not deactivated: its mark is cleared and it stays active with its commands;
    /// its pool reference is not made available.
    #[test]
    fn creature_set_active_0x006b5d90_a_party_member_only_has_its_mark_cleared() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.state.insert("follower_state", crate::game::party::membership::ACTIVE);
        o.deactivating = true;
        o.commands.push_back(wait());
        o.creature.pool = Some(crate::world::pool::PoolRef {
            name: "p".into(),
            available: false,
        });
        w.set_active(c, false);
        let o = w.get(c).unwrap();
        assert!(o.active && !o.deactivating);
        assert_eq!(o.commands.len(), 1);
        assert!(!w.get_pool_available(c));
    }

    /// 0x006B5DF8: otherwise `CCObject::SetActive` runs: the byte written, the mark cleared, and a deactivation's clear of
    /// the commands.
    #[test]
    fn creature_set_active_0x006b5d90_otherwise_runs_the_objects_set_active() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let o = w.get_mut(c).unwrap();
        o.deactivating = true;
        o.commands.push_back(wait());
        w.set_active(c, false);
        let o = w.get(c).unwrap();
        assert!(!o.active && !o.deactivating);
        assert!(o.commands.is_empty());
    }

    /// `SetRate(0)` (0x006B5E0B) and `StopPartnerRate` (0x006B5E12) after the base call: a deactivated creature's pair is let
    /// go, the partner's record no longer bound to a running rate; a party member, which returns before, keeps its pair.
    #[test]
    fn creature_set_active_0x006b5d90_lets_go_of_the_pair_but_for_a_party_member() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        w.sync_bind(a, b);
        w.sync_align_mut(a).record_mut().rate = 1.0;
        w.get_mut(a)
            .unwrap()
            .state
            .insert("follower_state", crate::game::party::membership::ACTIVE);
        w.set_active(a, false);
        assert!(w.sync_rate_runs(a), "a party member returns before the pair");
        w.get_mut(a).unwrap().state.insert("follower_state", 0);
        w.set_active(a, false);
        assert!(!w.sync_rate_runs(a));
    }

    /// `RefreshTriggerMembership` (0x006B5E86) inside the call for a creature in an area: deactivated it is in no trigger,
    /// activated again it is in the one it stands in, the set read at once.
    #[test]
    fn creature_set_active_0x006b5d90_refreshes_the_triggers_inside_the_call() {
        let (mut w, area) = world();
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.triggers = vec![(
            t,
            vec![
                Vec2::new(-1.0, -1.0),
                Vec2::new(1.0, -1.0),
                Vec2::new(1.0, 1.0),
                Vec2::new(-1.0, 1.0),
            ],
        )];
        let c = alive(&mut w, area);
        w.set_active(c, false);
        assert!(!w.get(c).unwrap().creature.regions.contains(&t));
        w.set_active(c, true);
        assert!(w.get(c).unwrap().creature.regions.contains(&t));
    }

    /// 0x006B5E8B-0x006B5EAB: a deactivation makes a pool reference available, whether the byte changed or not, unless the
    /// creature's head is gone.
    #[test]
    fn creature_set_active_0x006b5d90_a_deactivation_makes_the_pool_reference_available_unless_headless() {
        let (mut w, area) = world();
        let pooled = |w: &mut World| {
            let c = creature(w, area, 0, Vec3::ZERO);
            w.get_mut(c).unwrap().creature.pool = Some(crate::world::pool::PoolRef {
                name: "p".into(),
                available: false,
            });
            c
        };
        let c = pooled(&mut w);
        w.set_active(c, false);
        assert!(w.get_pool_available(c));
        w.set_pool_available(c, false);
        w.set_active(c, false);
        assert!(w.get_pool_available(c), "the byte unchanged: available all the same");
        let headless = pooled(&mut w);
        w.get_mut(headless).unwrap().creature.decapitated = true;
        w.set_active(headless, false);
        assert!(!w.get_pool_available(headless));
        let active = pooled(&mut w);
        w.set_active(active, true);
        assert!(!w.get_pool_available(active), "an activation leaves it");
    }

    /// 0x006B5ECD -> `CreatePhysicsController` (0x006B1ED0): a change to active outside the loading mode snaps the creature
    /// with `SnapToGround(1)` (0x006B21C2), the search run whatever the overlap, to the spot found; in the loading mode
    /// (0x006B21B8) it stays where it stands.
    #[test]
    fn creature_set_active_0x006b5d90_an_activation_snaps_outside_the_loading_mode() {
        let (mut w, area) = world();
        let c = alive(&mut w, area);
        w.set_active(c, false);
        let host = Ground::default();
        set(&mut w, &host, c, true);
        assert_eq!(position(&w, c), FOUND);
        assert_eq!(host.searches.get(), 1);
        let d = alive(&mut w, area);
        w.set_active(d, false);
        w.interface.game_mode = GameMode::Loading;
        let host = Ground::default();
        set(&mut w, &host, d, true);
        assert!(w.get(d).unwrap().active);
        assert_eq!(position(&w, d), Vec3::ZERO);
        assert_eq!(host.searches.get(), 0);
    }

    /// SETNZ at 0x006B5DF3: an activation that leaves the byte as it was makes no controller and snaps nothing.
    #[test]
    fn creature_set_active_0x006b5d90_an_activation_of_an_active_creature_snaps_nothing() {
        let (mut w, area) = world();
        let c = alive(&mut w, area);
        assert!(w.get(c).unwrap().active);
        let host = Ground::default();
        set(&mut w, &host, c, true);
        assert_eq!(position(&w, c), Vec3::ZERO);
        assert_eq!(host.searches.get(), 0);
    }

    /// The snap moves the creature through its own `CCObject::SetPosition(spot, 0)` (CALL 0x00695540 at 0x006B18FD), whose
    /// `OnPositionChanged` refreshes the triggers where it lands: after the call the creature is in the trigger about the
    /// spot found, not only those where it stood.
    #[test]
    fn creature_set_active_0x006b5d90_the_activations_snap_refreshes_the_triggers_where_it_lands() {
        let (mut w, area) = world();
        let t = w.add(ObjectType::Trigger, "t", "t", area, FOUND);
        w.triggers = vec![(
            t,
            vec![
                Vec2::new(3.0, 4.0),
                Vec2::new(5.5, 4.0),
                Vec2::new(5.5, 6.0),
                Vec2::new(3.0, 6.0),
            ],
        )];
        let c = alive(&mut w, area);
        w.set_active(c, false);
        let host = Ground::default();
        set(&mut w, &host, c, true);
        assert_eq!(position(&w, c), FOUND);
        assert!(w.get(c).unwrap().creature.regions.contains(&t));
    }

    /// The script's SetObjectActive(TRUE) (0x006618B0, slot 0x140(1)) on an inactive creature reaches the controller's build
    /// with the host's ground: the creature is snapped inside the command.
    #[test]
    fn creature_set_active_0x006b5d90_a_scripts_activation_snaps_the_creature() {
        use crate::scripting::{
            machine::{Machine, Op, Script},
            value::Value,
        };
        let (mut w, area) = world();
        let c = alive(&mut w, area);
        w.set_active(c, false);
        let host = Ground::default();
        let cells = [Value::Object(c), Value::Int(1), Value::Int(0), Value::Int(0)];
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::names::SET_OBJECT_ACTIVE,
            args: 4,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = crate::scripting::commands::Functions::new(&mut w);
        f.data = Some(&host);
        machine.run(&script, &mut f).unwrap();
        drop(f);
        assert!(w.get(c).unwrap().active);
        assert_eq!(position(&w, c), FOUND);
        assert_eq!(host.searches.get(), 1);
    }

    /// 0x006B5ED7, `DestroyPhysicsController`: a change to inactive leaves the creature with no controller, which a later
    /// activation makes again.
    #[test]
    fn creature_set_active_0x006b5d90_a_deactivation_destroys_the_controller() {
        let (mut w, area) = world();
        let c = alive(&mut w, area);
        assert!(crate::scripting::commands::Functions::new(&mut w).has_controller(c));
        w.set_active(c, false);
        assert!(!crate::scripting::commands::Functions::new(&mut w).has_controller(c));
        w.set_active(c, true);
        assert!(crate::scripting::commands::Functions::new(&mut w).has_controller(c));
    }
}

/// `ScriptCommand::SETHEALTH` (0x0065A250), SetPlaceableHealth: the object found by `GetObjectById` (0x005D5BE0), its slot
/// 0x124 called with the value's low 16 bits and the flag 1; nothing pushed.
#[cfg(test)]
mod set_health_tests {
    use crate::game::combat::HEALTH;
    use crate::game::effects::DURATION_DEATH;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{GET_HEALTH, SET_PLACEABLE_HEALTH};
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::properties::{BASE, CURRENT, Kind, Row, Rows};
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A world whose health is a depletable from 0 to 999, and a creature at 50 of 50.
    fn creature_world() -> (World, u32, u32) {
        let (mut w, area) = world();
        let mut rows = Rows::new();
        rows.insert(
            HEALTH,
            Row {
                kind: Kind::Depletable,
                min: 0.0,
                max: 999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(rows));
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.set_property(c, HEALTH, BASE, 50.0);
        f.set_property(c, HEALTH, CURRENT, 50.0);
        (w, area, c)
    }

    fn set_health(w: &mut World, o: u32, v: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, SET_PLACEABLE_HEALTH, &[Value::Object(o), Value::Int(v)])
    }

    fn get_health(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, GET_HEALTH, &[Value::Object(o)])
    }

    fn death_effects(w: &World, o: u32) -> usize {
        w.get(o)
            .unwrap()
            .effects
            .iter()
            .filter(|e| e.duration_type == DURATION_DEATH)
            .count()
    }

    fn interactive(w: &World, o: u32) -> bool {
        w.get(o).unwrap().state.get("interactive").is_none_or(|&v| v != 0)
    }

    /// 0x0074E92F: a placeable's +0x66C is the value, with no clamp to its maximum.
    #[test]
    fn set_health_stores_a_placeables_health_unclamped() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("max_health", 10);
        assert_eq!(set_health(&mut w, p, 25), []);
        assert_eq!(get_health(&mut w, p), [Value::Int(25)]);
        assert!(interactive(&w, p));
    }

    /// 0x0074E8EA..0x0074E905: at 0 or less, an empty placeable is made not interactive; one holding an item stays so.
    #[test]
    fn set_health_to_0_makes_an_empty_placeable_not_interactive() {
        let (mut w, area) = world();
        let empty = w.add(ObjectType::Placeable, "e", "e", area, Vec3::ZERO);
        let full = w.add(ObjectType::Placeable, "f", "f", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        w.get_mut(full).unwrap().inventory.push(item);
        set_health(&mut w, empty, 0);
        set_health(&mut w, full, -3);
        assert!(!interactive(&w, empty));
        assert!(interactive(&w, full));
        assert_eq!(get_health(&mut w, full), [Value::Int(-3)]);
    }

    /// `CCCreature::SetCurrentHealth` (0x006A7DD0): property 7's current, which GetHealth reads; alive above 0.
    #[test]
    fn set_health_sets_a_creatures_current_health() {
        let (mut w, _, c) = creature_world();
        set_health(&mut w, c, 30);
        assert_eq!(get_health(&mut w, c), [Value::Int(30)]);
        assert_eq!(Functions::new(&mut w).property(c, HEALTH, BASE), Some(50.0));
        assert!(!w.creature_dead(c));
        assert_eq!(death_effects(&w, c), 0);
    }

    /// The flag 1 (0x0065A2A5) into `SetCurrent`: a creature set to 0 dies, its death effect applied.
    #[test]
    fn set_health_to_0_kills_a_creature() {
        let (mut w, _, c) = creature_world();
        set_health(&mut w, c, 0);
        assert!(w.creature_dead(c));
        assert_eq!(death_effects(&w, c), 1);
    }

    /// `MOVSX ECX, word` at 0x0065A298: the low 16 bits, sign-extended: 65537 is 1, 40000 is -25536.
    #[test]
    fn set_health_takes_the_values_low_16_bits() {
        let (mut w, area, c) = creature_world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_health(&mut w, p, 65537);
        assert_eq!(get_health(&mut w, p), [Value::Int(1)]);
        set_health(&mut w, p, 40000);
        assert_eq!(get_health(&mut w, p), [Value::Int(-25536)]);
        set_health(&mut w, c, 65537);
        assert_eq!(get_health(&mut w, c), [Value::Int(1)]);
        assert!(!w.creature_dead(c));
        set_health(&mut w, c, 40000);
        assert!(w.creature_dead(c));
    }

    /// 0x0065A296: `GetObjectById` answers null for an area, the module and the party: nothing stored.
    #[test]
    fn set_health_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            assert_eq!(set_health(&mut w, o, 0), [], "{o}");
            let x = w.get(o).unwrap();
            assert!(!x.state.contains_key("health"), "{o}");
            assert!(!x.state.contains_key("interactive"), "{o}");
        }
    }

    /// 0x0065A2AC: an id not found changes nothing, and the call succeeds with nothing pushed.
    #[test]
    fn set_health_does_nothing_for_an_id_not_there() {
        let (mut w, _, c) = creature_world();
        assert_eq!(set_health(&mut w, c + 1000, 0), []);
        assert_eq!(get_health(&mut w, c), [Value::Int(50)]);
    }

    /// 0x0065A25D, 0x0065A27C: the object popped first, then the int, nothing pushed, the stack below left alone; with
    /// the int on top the object's pop fails and the call with it (0x0065A264).
    #[test]
    fn set_health_pops_the_object_then_the_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: SET_PLACEABLE_HEALTH,
                    args: 2,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut Functions::new(w));
            ran.map(|_| machine.stack().to_vec())
        };
        assert!(run(&mut w, Value::Int(7), Value::Object(p)).is_err());
        assert_eq!(get_health(&mut w, p), [Value::Int(0)]);
        let stack = run(&mut w, Value::Object(p), Value::Int(7)).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert_eq!(get_health(&mut w, p), [Value::Int(7)]);
    }
}

/// `ScriptCommand::GETMAXHEALTH` (0x0065A2C0), Deprecated_GetMaxHealth: the object found by `GetObjectById` (0x005D5BE0),
/// its slot 0x128's int pushed; -1 (0x0065A2E8) where none is found.
#[cfg(test)]
mod get_max_health_tests {
    use crate::game::combat::HEALTH;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::DEPRECATED_GET_MAX_HEALTH;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::objects::MAX_HEALTH;
    use crate::world::properties::{BASE, CURRENT, Kind, MODIFIER, Row, Rows};
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn get_max_health(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, DEPRECATED_GET_MAX_HEALTH, &[Value::Object(o)])
    }

    /// A world whose health is a depletable from 0 to 999.
    fn health_world() -> (World, u32) {
        let (mut w, area) = world();
        let mut rows = Rows::new();
        rows.insert(
            HEALTH,
            Row {
                kind: Kind::Depletable,
                min: 0.0,
                max: 999.0,
                link: 0,
                regen: 0,
                regen_combat: 0,
            },
        );
        w.property_rows = Some(Arc::new(rows));
        (w, area)
    }

    /// `CCCreature::GetMaxHealth` (0x006AB530): Health's total, base and modifier, truncated (0x008E34F0); not the current.
    #[test]
    fn get_max_health_is_a_creatures_health_total_truncated() {
        let (mut w, area) = health_world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let mut f = Functions::new(&mut w);
        f.set_property(c, HEALTH, BASE, 40.7);
        f.set_property(c, HEALTH, MODIFIER, 10.0);
        f.set_property(c, HEALTH, CURRENT, 12.0);
        assert_eq!(get_max_health(&mut w, c), [Value::Int(50)]);
    }

    /// `CCPlaceable::GetMaxHealth` (0x00750F60): its +0x670, not its current health (+0x66C).
    #[test]
    fn get_max_health_is_a_placeables_maximum() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let x = w.get_mut(p).unwrap();
        x.state.insert(MAX_HEALTH, 30);
        x.state.insert("health", 7);
        assert_eq!(get_max_health(&mut w, p), [Value::Int(30)]);
    }

    /// Slot 0x128 of any other object, a waypoint or an item: -1.
    #[test]
    fn get_max_health_is_minus_1_for_a_waypoint_or_an_item() {
        let (mut w, area) = world();
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for o in [wp, item] {
            assert_eq!(get_max_health(&mut w, o), [Value::Int(-1)], "{o}");
        }
    }

    /// 0x0065A2F2: `GetObjectById` answers null for an area, the module and the party, and the -1 of 0x0065A2E8 is pushed.
    #[test]
    fn get_max_health_is_minus_1_for_an_area_the_module_and_the_party() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            assert_eq!(get_max_health(&mut w, o), [Value::Int(-1)], "{o}");
        }
    }

    /// 0x0065A2F2: an id not found answers -1.
    #[test]
    fn get_max_health_is_minus_1_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(get_max_health(&mut w, c + 1000), [Value::Int(-1)]);
    }

    /// 0x0065A2CB, 0x0065A309: one object popped and one int pushed, the stack below left alone; with an int on top the
    /// object's pop fails and the call with it (0x0065A2D4).
    #[test]
    fn get_max_health_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert(MAX_HEALTH, 9);
        let run = |w: &mut World, top: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(top),
                Op::Action {
                    command: DEPRECATED_GET_MAX_HEALTH,
                    args: 1,
                },
                Op::Retn,
            ];
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            let ran = machine.run(&script, &mut Functions::new(w));
            ran.map(|_| machine.stack().to_vec())
        };
        assert_eq!(run(&mut w, Value::Object(p)).unwrap(), [Value::Int(5), Value::Int(9)]);
        assert!(run(&mut w, Value::Int(3)).is_err());
    }

    /// GetNameStrref (838) over `cell`, run by the hero after a 5 pushed below it; the stack it leaves, or the failure.
    fn get_name_strref_run(w: &mut World, cell: Value) -> Result<Vec<Value>, String> {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(cell),
            Op::Action {
                command: crate::scripting::commands::names::GET_NAME_STRREF,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.map(|_| machine.stack().to_vec()).map_err(|e| format!("{e:?}"))
    }

    /// SetLocName (0x00664440) then GetNameStrref: the strref at +4 of the name LocString (+0xD4, 0x006693A6..0x006693B1),
    /// for any kind of object `GetObjectById` (0x005D5BE0) finds.
    #[test]
    fn get_name_strref_0x00669370_answers_the_strref_set_loc_name_gave() {
        use crate::scripting::commands::names::SET_LOC_NAME;
        let (mut w, area) = world();
        let hero = w.hero();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "i", "i", area, Vec3::ZERO);
        for (o, id) in [(c, 1234), (p, 7), (wp, 0), (item, -5)] {
            crate::test_support::call(&mut w, hero, SET_LOC_NAME, &[Value::Object(o), Value::Int(id)]);
            assert_eq!(
                get_name_strref_run(&mut w, Value::Object(o)).unwrap(),
                [Value::Int(5), Value::Int(id)]
            );
        }
    }

    /// An object found whose name LocString never had an id answers the LocString's unset id, -1, not the 0 of no object.
    #[test]
    fn get_name_strref_0x00669370_an_unnamed_object_answers_minus_one() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(
            get_name_strref_run(&mut w, Value::Object(c)).unwrap(),
            [Value::Int(5), Value::Int(-1)]
        );
    }

    /// `GetObjectById` null (the `JZ` at 0x006693A4): 0 pushed (`uVar3 = 0`): no object of the id, OBJECT_INVALID, and an
    /// area, the module or the party (their slot 0x18 null), even with a strref of their own.
    #[test]
    fn get_name_strref_0x00669370_an_id_that_is_no_object_answers_zero() {
        let (mut w, area) = world();
        w.get_mut(area).unwrap().state.insert("name_strref", 99);
        let (module, party) = (w.module(), w.party());
        for o in [OBJECT_INVALID, 0x7FFF_0000, area, module, party] {
            assert_eq!(
                get_name_strref_run(&mut w, Value::Object(o)).unwrap(),
                [Value::Int(5), Value::Int(0)],
                "{o:#x}"
            );
        }
    }

    /// A top cell that is no object (`StackPopObject` fails, the `JNZ` at 0x00669386 not taken) fails the command, -639
    /// (0x00669388).
    #[test]
    fn get_name_strref_0x00669370_a_cell_that_is_no_object_fails_the_command() {
        let (mut w, _) = world();
        assert!(get_name_strref_run(&mut w, Value::Int(3)).is_err());
        assert!(get_name_strref_run(&mut w, Value::String("x".into())).is_err());
    }

    /// One cell popped, one int pushed (the 5 below kept), and the object's name left as it was: a second read answers the same.
    #[test]
    fn get_name_strref_0x00669370_pops_one_pushes_one_and_changes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().state.insert("name_strref", 42);
        w.get_mut(c).unwrap().strings.insert("name", "Rex".into());
        let first = get_name_strref_run(&mut w, Value::Object(c)).unwrap();
        assert_eq!(first, [Value::Int(5), Value::Int(42)]);
        assert_eq!(get_name_strref_run(&mut w, Value::Object(c)).unwrap(), first);
        assert_eq!(w.get(c).unwrap().strings.get("name").map(String::as_str), Some("Rex"));
    }
}
