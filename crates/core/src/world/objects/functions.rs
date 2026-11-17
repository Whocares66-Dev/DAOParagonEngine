//! The script functions of objects, by their numbers in script.ldf.

use super::shapes::apply_facing;
use super::{MAX_HEALTH, PLACEABLE_ACTION, PLACEABLE_STATE};
use crate::game::commands::{CommandData, JUMP_TO_LOCATION, Location};
use crate::game::effects::EFFECT;
use crate::math::Vec3;
use crate::scripting::commands::{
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
    SET_PLOT_ACTIONS_ENABLED, SET_PLOT_GIVER, SET_POSITION, SET_TAG, SET_TRAP_DETECTED, UT_GET_NEAREST_OBJECT_BY_TAG,
};

use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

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
pub(super) const OBJECTS: u8 = 0x43;

/// The type bytes of an item property's handle and a player's (ENGINE_STRUCTURE_4 and 5).
pub(super) const ITEM_PROPERTY: u8 = 0x14;
pub(super) const PLAYER: u8 = 0x15;
/// The player handle GetLocalPlayer (0x00656EF0) pushes for an object with no variable table, or none found: the 32-bit
/// -1 of `OR ESI, 0xffffffff` at 0x00656FE6.
pub(super) const NO_TABLE_PLAYER: u64 = u32::MAX as u64;

/// The radius of the movement path `ISLOCATIONSAFE` (0x0065AF40) builds, `MovementPath::SetRadius(0.5, -1)`: a literal, no
/// creature's PerSpace (the script command has no object).
const LOCATION_SAFE_RADIUS: f32 = 0.5;
/// GetSafeLocation's search radius (0x0065B0D0 pushes the float at 0x00AE72FC).
pub(crate) const GET_SAFE_LOCATION_RADIUS: f32 = 20.0;

/// How far a safe SetPosition searches for a safe spot (0xAE7308).
pub(super) const SAFE_POSITION_REACH: f32 = 5.0;
/// The squared move a creature's body is put back on the ground after: the double at 0x00AF70B0, which
/// `CCCreature::OnPositionChanged` (0x006B5F51) compares `DistanceSquared` (0x0045B080) with.
pub(crate) const SNAP_MOVE_SQUARED: f64 = 0.05;

/// A placeable's or trap's int field by its getter's number (and setter's, 0 for none), its key
/// in the object's state and its default: the template's where the host gives it, else as
/// scripts set it.
const FIELDS: &[(u16, u16, &str, i32)] = &[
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
const PLACEABLE_ONLY: &[u16] = &[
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
const OBJECT_ONLY: &[u16] = &[HAS_CONVERSATION, GET_NAME_STRREF];

/// What `GetPlaceableState` (0x0065F590, placeables.md) answers for an object that is not a
/// placeable.
const NOT_PLACEABLE: i32 = -1;

/// A placeable's text field by its getter's number and its key in the object's `strings`.
// GetPlaceablePopupText 0x0065F2E0 (LocPopupText +0x5B8), GetPlaceableKeyTag 0x0065F0E0 (KeyName +0x574).
const TEXTS: &[(u16, &str)] = &[(GET_PLACEABLE_POPUP_TEXT, "popup_text"), (156, "key_tag")];

/// The text between `<summary>` and `</summary>` (GetPlotSummary 0x006640B0): empty where the text has no such pair.
pub(super) fn get_plot_summary(text: &str) -> &str {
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
    fn pop_objects(m: &mut Machine) -> Result<Vec<u32>, String> {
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

    /// An object, place and space function by its number (one `arity` lists).
    pub(crate) fn object_function(&mut self, m: &mut Machine, command: u16) -> Result<(), String> {
        let refused = |w: &crate::world::World, o: u32| {
            PLACEABLE_ONLY.contains(&command) && w.get(o).is_none_or(|o| o.kind != ObjectType::Placeable)
        };
        if command == SET_PLOT_GIVER {
            // SetPlotGiver (0x00663E90, the object's slot 98, 0x0074E6A0; DAOLib
            // dev/script_commands/plotman.md): a creature's or placeable's flag (+0x25A, saved as
            // SavegameIsPlotGiver), any non-zero as 1; anything else nothing. The journal's list of
            // plot givers and the overhead icon (PlotGiver, or PlotDestination for one the party
            // counts a destination, with the PlotAssist option on), refreshed when the flag
            // changes, are the host's to draw from the flag.
            let o = m.pop_object()?;
            let giver = m.pop_int()? != 0;
            if let Some(o) = self
                .world
                .get_mut(o)
                .filter(|o| matches!(o.kind, ObjectType::Creature | ObjectType::Placeable))
            {
                o.state.insert("plot_giver", giver.into());
            }
            return Ok(());
        }
        if let Some(&(_, _, key, default)) = FIELDS.iter().find(|f| f.0 != 0 && f.0 == command) {
            let o = m.pop_object()?;
            // HasConversation (0x0065DB60 over `ForScript_HasConversation` 0x00A29F60: the resref's first byte, +0x21, non-zero;
            // DAOLib dev/script_commands/dialog.md) and
            // GetNameStrref (0x00669370, objects.md) find the object with `GetObjectById`: an
            // object not there, an area, the module or the party answers 0 (the name's strref
            // too, not -1).
            let unread = OBJECT_ONLY.contains(&command) && self.world.object(o).is_none();
            let v = if unread {
                0
            } else if refused(self.world, o) {
                if command == GET_PLACEABLE_STATE {
                    NOT_PLACEABLE
                } else {
                    0
                }
            } else {
                self.state_of(o, key, default)
            };
            m.push(Value::Int(v));
            return Ok(());
        }
        if let Some(&(_, _, key, _)) = FIELDS.iter().find(|f| f.1 != 0 && f.1 == command) {
            let o = m.pop_object()?;
            let v = m.pop_int()?;
            if refused(self.world, o) {
                return Ok(());
            }
            if key == PLACEABLE_STATE {
                self.set_placeable_state(o, v);
            } else if key == "health" {
                self.set_health(o, v);
            } else if let Some(o) = self.world.get_mut(o) {
                o.state.insert(key, v);
            }
            return Ok(());
        }
        if let Some(&(_, key)) = TEXTS.iter().find(|t| t.0 == command) {
            let o = m.pop_object()?;
            // `GetPlaceableById` (0x005D5B40, the `JZ` at 0x0065F35D): anything not a placeable gives the empty string, both
            // reads below behind it.
            let s = self.world.get(o).filter(|_| !refused(self.world, o)).and_then(|p| {
                p.strings.get(key).cloned().or_else(|| {
                    // GetPlaceablePopupText (0x0065F2E0): the placeable's LocPopupText (+0x5B8), its talk-table string
                    // taken when it is asked (`LocString::GetText` 0x004D1EB0 resolving through 0x004D1D50); a string
                    // the table lacks, or no table, is empty.
                    let id = p.state.get("popup_strref").copied().filter(|_| key == "popup_text")?;
                    self.data?.string(id)
                })
            });
            m.push(Value::String(Arc::from(s.unwrap_or_default())));
            return Ok(());
        }
        match command {
            // Objects.
            // UT_GetNearestObjectByTag 0x0066DB20: handler (DAOLib dev/script_commands)
            UT_GET_NEAREST_OBJECT_BY_TAG => {
                // UT_GetNearestObjectByTag: of any type, in the object's area, inactive ones too:
                // the exe's search filter (0x0067FEC0) leaves out an inactive object only when no
                // tag is given (lib-agent-2, DAOLib dev/PARTY.md). bhm000pt_tranquility's
                // MOVED_BOOKCASE finds the inactive bookcase_2 this way to show it.
                let from = m.pop_object()?;
                let tag = m.pop_string()?;
                let include_self = m.pop_int()? != 0;
                // GetNearestObjects (0x006849C0) over the reference's area with the reference, type -1, count 1, the tag, group
                // -1 and no hostile, living or perceived filter (0x0066DC0A): equidistant matches come in the area's x-sorted
                // list's walk order, and a reference not in the list gives none.
                let what = crate::world::creature::Nearest {
                    tag: tag.to_string(),
                    group: -1,
                    hostile: false,
                };
                // The reference by `GetObjectById` (0x005D5BE0 at 0x0066DBD8: an area, the module or the party is none) and its
                // area by `CCObject::Area` (0x00695180 at 0x0066DBE5: an area id naming no area is none); either missing
                // pushes OBJECT_INVALID, the handler's -1 (0x0066DB51), unsearched.
                let source = self.world.object(from).map(|f| f.position).zip(self.world.area(from));
                let found = source.and_then(|(at, area)| {
                    let nearest = self.get_nearest_objects(area, at, from, -1, 1, false, false, include_self, &what); // CALL GetNearestObjects 0x0066DC0A
                    match nearest[..] {
                        [Value::Object(id), ..] => Some(id),
                        _ => None,
                    }
                });
                m.push(Value::Object(found.unwrap_or(OBJECT_INVALID)));
            }
            // COMMAND_SETACTIVE (140: `00676068 PUSH 0x6618b0 / PUSH 0x8c` in InitializeCommands 0x00675210), 0x006618B0.
            SET_OBJECT_ACTIVE => {
                // SetObjectActive(oObject, bActive, nAnimation = 0, nVFX = 0). A disabled object's commands are cleared, as
                // script.ldf says. The object's top effect animation priority is read first (0x006618B0 calls
                // `GetTopEffectAnimationPriority` 0x0079F270): above 0 it skips the clip, the Wait and the vfx.
                let o = m.pop_object()?;
                let active = m.pop_int()? != 0;
                let animation = m.pop_int()?;
                let vfx = m.pop_int()?;
                // `GetObjectById` (0x005D5BE0, called at 0x00661958): an area, the module or the party answers null as no
                // object does, and nothing is done (0x00661961): `World::object`.
                let Some(object) = self.world.object(o) else {
                    return Ok(());
                };
                let (kind, appearance, gender, is_active, pending) = (
                    object.kind,
                    object.appearance,
                    object.state.get("gender").copied().unwrap_or(1),
                    object.is_active(), // slot 0x6C, called at 0x00661992 (activate) and 0x00661A91 (deactivate)
                    object.deactivating,
                );
                // GetTopEffectAnimationPriority, called at 0x00661977.
                let priority = crate::game::effects::animation::top_animation_effect(object) // 0x00661977
                    .map_or(0, crate::game::effects::animation::animation_priority); // 0x00661977
                let animated = animation != 0 && priority <= 0; // 0x006619C3/0x006619CB, 0x00661AA0/0x00661AA8
                // `CCCreature::AnimationLength` (0x00694E50, called at 0x00661A0F and 0x00661B9E): the clip's whole
                // milliseconds, of the host's length in seconds (`crate::animation::animation_length`).
                let length_ms = self
                    .data
                    .and_then(|d| d.animation_length(appearance, gender, animation))
                    .map(|s| crate::animation::animation_length(true, animation, Some(s), false));
                if active {
                    // Slot 0x6C (IsActive) true: nothing is done (0x00661996).
                    if is_active {
                        return Ok(());
                    }
                    // The pending animated deactivation (+0x421) is ended by clearing every command first (0x006619A2).
                    if pending {
                        self.world.clear_all_commands_with(o, true, true); // ClearAllCommands(1, 1) called at 0x006619AA
                    }
                    self.set_active(o, true); // slot 0x140(1), with the tables: a creature's activation snaps it
                    // The clip is for the host to play at once (`World::appear_clips`, slot 0xB0), and a STATIC Wait of the
                    // clip's milliseconds less their blend (`Animation::BlendLength` 0x00694FE0 with the code -2.0 at
                    // 0x00AFF63C, called at 0x00661A23: a fifth, in whole ms) is queued at the front (DAOLib dev/PARTY.md
                    // "Activating with an animation queues a Wait"): the Harrowing's wisps wait 2.64 s, the demon 3.333 s,
                    // which holds the creature's AI.
                    // Left: the exe plays the clip and queues the Wait on any CCObject; Paragon on a creature only, as
                    // `Data::animation_length` reads creature appearance rows and has no placeable's clip length. Left too:
                    // with no length from the host no Wait is queued, where the exe's `AnimationLength` answers 0 for an
                    // object with no animation object (0x00694E58) and queues a Wait of 0 ms, which holds nothing.
                    if animated && kind == ObjectType::Creature {
                        self.world.appear_clips.push((o, animation));
                        if let Some(ms) = length_ms {
                            let wait_ms = ms
                                - crate::game::performing::blend_length(ms, crate::game::performing::BLEND_CODE_FIFTH); // SUB EDI, EAX at 0x00661A28
                            let wait = crate::game::commands::CommandData {
                                kind: crate::game::commands::WAIT,
                                floats: vec![wait_ms as f32 / crate::ai::ai_slice::MS_PER_SECOND],
                                is_static: true,
                                ..crate::game::commands::CommandData::default()
                            };
                            crate::game::commands::queue::queue_new_command(self, o, wait, -1, true); // QueueCommand(wait, 1, -1) called at 0x00661A79
                        }
                    }
                } else {
                    // Slot 0x6C false while deactivating: nothing is done (0x00661A95).
                    if !is_active {
                        return Ok(());
                    }
                    if animated {
                        // A command of type 0xE (PlayAnimation) with the animation, static, queued at the front; the
                        // pending-deactivation byte +0x421 set and the object made non-interactive (0x00661AA8). The
                        // object goes inactive when that command ends (`PlayAnimationEnd` 0x00746E80 calls slot 0x140(0)
                        // once +0x421 was set: `World::command_ended`).
                        let play = crate::game::commands::CommandData {
                            kind: crate::game::commands::PLAY_ANIMATION,
                            ints: vec![animation],
                            is_static: true,
                            ..crate::game::commands::CommandData::default()
                        };
                        crate::game::commands::queue::queue_new_command(self, o, play, -1, true); // QueueCommand(play, 1, -1) called at 0x00661B16
                        if let Some(x) = self.world.get_mut(o) {
                            x.deactivating = true;
                        }
                        self.set_object_interactive(o, false); // SetObjectInteractive(0), 0x0069BA70
                    } else {
                        // A creature in the active party is not deactivated: CCCreature's SetActive(false) (0x006B5D90) only
                        // clears its +0x421 when IsFollower (0x00631830) holds it (0x006B5D9C-0x006B5DC6, DAOLib
                        // dev/PARTY.md), so it stays active with its commands.
                        self.set_active(o, false); // slot 0x140(0), called at 0x00661B40
                    }
                }
                // The visual effect, for either path where an animation was given and no effect animation outranks it
                // (0x00661B42): a type-4 effect for the clip's whole milliseconds (duration type 2, the ms into +0x2C at
                // 0x00661BC2), its creator the object itself (0x0079F410 at 0x00661BCB), on the object. Paragon needs the
                // clip's length from the host's tables; without it none is made.
                if vfx != 0
                    && animated
                    && let Some(ms) = length_ms
                {
                    // Duration type 2, 0x00661B99 in 0x006618B0, the effect type 4 made at 0x00661B7A.
                    let seconds = ms as f32 / crate::ai::ai_slice::MS_PER_SECOND;
                    crate::game::effects::apply_visual_effect(self, o, vfx, 2, seconds, 0); // 0x006618B0: 0x00661B7A
                }
            }
            GET_TEAM => {
                // GetTeam (COMMAND_GETTEAM 0x0066E570, over `CCArea::GetTeam` 0x0066E3D0): the current area's team of
                // one object type, in the order the objects joined it (`AddObjectToTeam` 0x00687980). The type is
                // `OBJECT_TYPE_*`'s highest set bit as the exe's own number (log2 + 1; creature 32 is its 6): a
                // combined mask asks for its highest type alone, a type of 0 or less for none. Team -1 is no team and
                // answers an empty array; nMembersType is optional (creatures).
                let team = m.pop_int()?;
                let kind = m.pop_int()?;
                let wanted = (kind > 0).then(|| 1 << kind.ilog2());
                // Only the module's current area's team (0x0066E638 CurrentArea, then CCArea::GetTeam 0x0066E3D0); none without one.
                let area = crate::game::party::selection::current_area(self.world); // CurrentArea called at 0x0066E631
                let mut ids: Vec<(i32, u32)> = if team == -1 || area.is_none() {
                    Vec::new()
                } else {
                    self.world
                        .ids()
                        .into_iter()
                        .filter_map(|id| {
                            let o = self.world.get(id)?;
                            (Some(o.kind.bit()) == wanted
                                && Some(o.area) == area
                                && o.state.get("team").copied().unwrap_or(-1) == team)
                                .then(|| (o.state.get("team_seq").copied().unwrap_or(0), id))
                        })
                        .collect()
                };
                ids.sort_unstable();
                m.push(Value::array(
                    OBJECTS,
                    ids.into_iter().map(|(_, id)| Value::Object(id)).collect(),
                ));
            }
            // IsObjectHostile 0x0065BA20 (ForScript_IsObjectHostile 0x0064BB40: both ids resolved as creatures, then IsCreatureHostile)
            IS_OBJECT_HOSTILE => {
                // By their groups, as GetGroupHostility, unless the target's reaction is
                // overridden (SetReactionOverride): the same answer perception takes.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let hostile = self.world.get(a).is_some()
                    && self.world.get(b).is_some()
                    && crate::game::combat::hostile_to(self.world, a, b);
                m.push(Value::Int(hostile.into()));
            }
            DESTROY_OBJECT => {
                // DestroyObject (0x006599E0, DAOLib dev/script_commands/objects.md): never inside
                // the calling script. Its slot +0x198 (0x00696A60) sets the destroy pending
                // (+0x2BD) and queues the engine event 0xB nDelay milliseconds on, which the
                // world's next events deliver (world::destroy::deliver: destroyable objects only, never
                // the hero); with one already pending it does nothing, so the first delay wins.
                // An item with no delay first leaves its holder at once, destroyable or not, pending or not
                // (CCItem's slot, 0x00752C90). Not for an area, the module or the party. Plot and
                // immortal are not consulted. A negative delay is due at once (AddEventDeltaTime 0x0064ACE0 compares
                // the milliseconds UNSIGNED against 0, objects.md, so a negative one is a huge delay queued by 0x0064A740;
                // the sum 0x00A35B90 makes of it a time in the past, [C] by the arithmetic: due at once; the exe's
                // due time is in the past).
                let o = m.pop_object()?;
                let delay = m.pop_int()?;
                let Some(x) = self.world.object(o) else {
                    return Ok(());
                };
                // CCItem's slot (0x00752C90) takes the item out before the base slot tests the pending flag
                // (0x00752C9D, then the CALL at 0x00752CBB into the `CMP` at 0x00696A60): an item whose delayed
                // destroy is pending still leaves its holder on a later call with no delay.
                let item = x.kind == ObjectType::Item;
                // The pending flag's test and set are the base slot's (`destroy::queue`, 0x00696A60..0x00696A6F).
                let at = self.world.now + f64::from(delay.max(0)) / 1000.0;
                if item {
                    self.for_script_destroy_object(o, delay, at); // slot 0x198, CALL EDX at 0x00659A37
                } else {
                    crate::world::destroy::queue(self.world, o, at); // slot 0x198, CALL EDX at 0x00659A37
                }
            }
            IS_DESTROYABLE => {
                // IsDestroyable (0x00659A50): the flag +0x2BC, as SetDestroyable or the template
                // set it, TRUE by default (Object::destroyable); FALSE for no object, an area, the
                // module or the party.
                let o = m.pop_object()?;
                let yes = self.world.get(o).is_some_and(|o| o.destroyable());
                m.push(Value::Int(yes.into()));
            }
            SET_DESTROYABLE => {
                // SetDestroyable (0x00659AB0): `bDestroyable != 0` into +0x2BC, which the destroy
                // event reads as it arrives (World::next_due_event); an object whose destroy is
                // already pending is not destroyed by a later DestroyObject all the same. Nothing
                // for an area, the module or the party.
                let o = m.pop_object()?;
                let v = m.pop_int()?;
                if let Some(o) = self.world.object_mut(o) {
                    o.state.insert("destroyable", (v != 0).into());
                }
            }
            CREATE_OBJECT => {
                // CreateObject(nType, rTemplate, lLocation, sOverrideScript, bSpawnActive,
                // bNoPermDeath): the object made from its template as an area's spawn makes a
                // placed one (level.rs): its tag, script, VarTable, state, abilities, perception
                // range and appearance (Data::object_template), a creature's items equipped and in
                // its backpack, then a creature's or placeable's EVENT_TYPE_SPAWN queued. The override script, where
                // given, is its script in the template's place. A template that does not load, or a type other than a
                // creature or a placeable, makes nothing (create_object).
                // The exe's handler is 0x00669550 over CCArea::CreateObject 0x00687830 (objects.md, CreateObject): the
                // object is made at the location's position in the area of the CONTROLLED creature (the location's own
                // area is ignored), the type the mask's highest bit (create_object), its orientation from the location,
                // SetActive(bSpawnActive), the override script when not empty; the order of construction, template
                // load, SPAWN, orientation, active flag and override script is LOAD_EVENTS.md's "EVENT_TYPE_SPAWN (3)".
                // That the items come before SPAWN is [I].
                let kind = m.pop_int()?;
                let template = m.stack_pop_resource()?; // StackPopResource, 0x006695CF
                let l = self.pop_location(m)?;
                let script = m.pop_string()?;
                let active = m.pop_int()? != 0;
                let no_perm_death = m.pop_int()?; // kept as +0xBD8 by a pooled creature only (0x00669550)
                let made = self.create_object(kind, &template, l, &script, active, no_perm_death); // CALL 0x00687830 at 0x00669705
                m.push(Value::Object(made));
            }
            // GetObjectsInArea (command 0x2C3 of 0x00672CC0; its branch at 0x00672D1E): the area's objects, the tag optional (scripting/functions.rs).
            GET_OBJECTS_IN_AREA => {
                let area = m.pop_object()?;
                let tag = m.pop_string()?; // 0x00672D3A, only for more than 1 argument (scripting/functions.rs gives the empty default)
                // `GetAreaById` (0x005D5960, called at 0x00672D7B): an id that is no area (the module, any other object,
                // none at all) answers null and the empty vector is pushed (`JZ` at 0x00672D82, then 0x00672DC0).
                let is_area = self.world.get(area).is_some_and(|o| o.kind == ObjectType::Area);
                let ids: Vec<u32> = if !is_area {
                    Vec::new()
                } else if tag.is_empty() {
                    // No tag: the area's own list, +0x690 (0x00672D8A: `objectVector = area + 0x690`), in its x order.
                    crate::world::creature::area_by_x(self.world, area) // the list `FindObjectIndexByX` keeps, CALL 0x006824AB
                } else if tag.encode_utf16().count() > crate::world::module::TAG_INDEX_UNITS {
                    // `GetObjectsInAreaByTag` (0x00601860, called at 0x00672DAA) compares each index entry, which the index
                    // holds cut to its first 64 units, with the whole tag (`std::operator==`, the call at 0x00601954, the
                    // test at 0x0060195B): a longer tag is equal to none and the walk ends at the first entry.
                    Vec::new()
                } else {
                    // A tag: the module's tag index from the tag's first entry, in the index's order (`FindTagIndex` 0x005FF370 at
                    // 0x006018CE, the walk 0x006018E0..0x00601A38), the objects whose area is the one asked (the slot 0xA0 answer
                    // against the area at 0x006019E0).
                    self.world
                        .tagged(&tag) // `FindTagIndex`, CALL 0x006018CE
                        .into_iter()
                        .filter(|&id| self.world.get(id).is_some_and(|o| o.area == area))
                        .collect()
                };
                m.push(Value::array(OBJECTS, ids.into_iter().map(Value::Object).collect()));
            }
            // SetName 0x0066BA00: handler (DAOLib dev/script_commands)
            SET_NAME => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                // `GetObjectById` (0x005D5BE0, called at 0x0066BAA2): an area, the module or the party answers null as no
                // object does, and nothing is named (the `JZ` at 0x0066BAAB): `World::object_mut`.
                if let Some(o) = self.world.object_mut(o) {
                    // `0066babf`: the object whose tag is exactly gen00fl_dog (a case-sensitive wstring compare) also gives
                    // the party its dog's name (+0x48C, `PartyNames::dog`); the party always exists here (0x0066BACE).
                    let is_dog = o.tag == DOG_TAG;
                    o.strings.insert("name", name.to_string());
                    if is_dog {
                        self.world.party_state.names.dog = name.to_string();
                    }
                }
            }
            SET_TAG => {
                // SetTag (0x006693E0, objects.md): the object out of the module's tag index and
                // back in with the tag as given (World::retag, which registers it again). An empty tag does nothing
                // (the string's length tested at 0x0066949A), so a tag cannot be cleared; nor does an area, the module
                // or the party. The tag "player" is taken only by a creature whose CharType is 1 (`CCObject::SetTag`
                // 0x00696590: its slot 0x10's creature, `CMP byte [EDI+0x7D4], 1` at 0x006965B6, `World::is_hero`),
                // not by the world's hero as such: any other object keeps its old tag, put back in the index all the
                // same.
                let o = m.pop_object()?;
                let tag = m.pop_string()?;
                let Some(x) = self.world.object(o) else {
                    return Ok(());
                };
                if tag.is_empty() {
                    return Ok(());
                }
                let tag = if &*tag == "player" && !self.world.is_hero(o) {
                    x.tag.clone()
                } else {
                    tag.to_string()
                };
                self.world.retag(o, &tag);
            }
            DEPRECATED_GET_MAX_HEALTH => {
                // Deprecated_GetMaxHealth (0x0065A2C0, the object's slot +0x128; DAOLib
                // dev/script_commands/stats.md): a creature's health's total, truncated; a
                // placeable's maximum (+0x670, as SetMaxHealth keeps it); every other object, a
                // waypoint too, and no object, -1.
                let o = m.pop_object()?;
                let v = match self.world.get(o).map(|o| o.kind) {
                    Some(ObjectType::Creature) => self
                        .property(o, crate::game::combat::HEALTH, crate::world::properties::TOTAL)
                        .map_or(0, |v| v as i32),
                    Some(ObjectType::Placeable) => self
                        .world
                        .get(o)
                        .map_or(0, |o| o.state.get(MAX_HEALTH).copied().unwrap_or(0)),
                    _ => -1,
                };
                m.push(Value::Int(v));
            }
            // Place and facing.
            // SetPosition (0x006554B0; DAOLib dev/PATHFINDING.md, "A. SetPosition"). Anything not a creature is put where it
            // is asked, its z as given. A creature asked for a safe position takes GetSafeLocation's
            // within 5 m (reachable, on the ground), and stays where it is if there is none. Any other
            // move of a creature ends with its body on the ground (the snap 0x006B1790: z =
            // GroundHeight, and at the nearest safe place where its capsule overlaps a shape or a creature
            // there: placement.rs), but in game mode 9 (loading) or for a move of 0.05 m or less. A party member
            // asked for a safe position onto the controlled creature's own spot takes its formation spot first
            // (0x006555F9, `place_in_party_formation`, 0x006AA440).
            SET_POSITION => {
                let o = m.pop_object()?;
                let mut p = m.pop_vector()?;
                let safe = m.pop_int()? != 0;
                // An area, the module or the party is found by `GetGameObjectById` (0x0065551F) but its slot 0x18 (AsCCObject,
                // 0x00655535) answers null (0x00655539): nothing, as for no object (`World::object`).
                let Some(kind) = self.world.object(o).map(|x| x.kind) else {
                    return Ok(());
                };
                if kind == ObjectType::Creature {
                    // The safe form of a creature in no area does nothing (`CCObject::Area` null, 0x0065558E).
                    if safe && self.world.area(o).is_none() {
                        return Ok(());
                    }
                    if safe {
                        p = crate::game::party::follow::place_near_controlled_in_formation(self, o, p); // 0x006555F9
                    }
                    let found = safe
                        .then(|| {
                            self.data
                                .and_then(|d| d.safe_location(p, SAFE_POSITION_REACH, &self.safe_probe(o, true)))
                        })
                        .flatten();
                    match found {
                        Some(Some(spot)) => {
                            p = spot;
                            // RemoveSyncEffects (0x00655643, 0x007A0DC0) first.
                            self.remove_sync_effects(o);
                            // The safe branch resets the root motion (0x00655671, after RemoveSyncEffects and
                            // SyncAlign::SetRate(0)); the unsafe branch and every other SetPosition do not.
                            self.world.root_motion_resets.push(o);
                            // Then the creature lets go of its pair: `SyncAlign::SetRate(0)` at 0x00655656 and `StopPartnerRate`
                            // at 0x0065565D, before `RootMotion::Reset`.
                            crate::animation::sync_align::set_rate(self.world, o, 0.0); // CALL 0x007C1690 at 0x00655656
                            crate::animation::sync_align::stop_partner_rate(self.world, o); // CALL 0x007C1EA0 at 0x0065565D
                        }
                        Some(None) => return Ok(()),
                        None => {}
                    }
                }
                // Both SetPosition calls pass force 0 (PUSH 0x0 at 0x00655676 and 0x0065568F; CALL 0x0065567F and
                // 0x00655698): nothing for the place it holds; else for a creature the snap (0x006B1790, placement.rs)
                // by OnPositionChanged's gate, the ground's z and the nearest safe place where the capsule would
                // overlap a shape or a creature's controller there, but in the loading mode (0x006B5F76).
                self.set_position(o, p, false);
            }
            // GetOrientation 0x00655290: handler (DAOLib dev/script_commands)
            GET_ORIENTATION => {
                let o = m.pop_object()?;
                // Its +0x130 as it is (not normalized, z kept, 0x00655307); (0, 0, 0) for no object, and for an area, the
                // module or the party, which `GetGameObjectById` (0x005D5840) finds but whose slot 0x18 (AsCCObject, called at
                // 0x006552E5) answers null (0x006552E9): `World::object`.
                let v = self.world.object(o).map_or(Vec3::ZERO, |o| o.orientation);
                m.push_vector(v);
            }
            SET_ORIENTATION => {
                let o = m.pop_object()?;
                // SetOrientation 0x00655340 stores normalize(v) (0x00451A30) through `CCObject::SetOrientation` (0x006553EC),
                // for any object, active or not, at once: a vector of squared length 1e-6 or less is (1, 0, 0), east; a z is
                // kept, so a tilted or vertical one stays so.
                let v = (m.pop_vector()?).normalized();
                // An id that is no object does nothing (0x006553A0), nor does an area, the module or the party, whose slot 0x18
                // (AsCCObject, called at 0x006553A9) answers null (0x006553AD): `World::object_mut`.
                if let Some(x) = self.world.object_mut(o) {
                    x.orientation = v;
                    self.world.place(o);
                }
            }
            GET_ORIENTATION_FROM_LOCATION => {
                // GetOrientationFromLocation (0x0065B7B0, locations.md): the orientation vector, raw; a default location's
                // is (0, 0, 0), a normalized one's keeps its z. A null location handle is not ported: the exe reads +0x10 of
                // the null pointer the pop copies (0x0065B7F6) and faults; `pop_location` answers the default location's.
                let l = self.pop_location(m)?;
                m.push_vector(l.vector());
            }
            GET_ANGLE_BETWEEN_OBJECTS => {
                // GetAngleBetweenObjects 0x00655910: b = normalize(A - B) in 3D (0x00451A30), s = SignedAngleBetween(A's
                // orientation, b) (0x004D4D10: acos of the clamped dot, negated when the xy cross is negative), the answer
                // s + 180: the angle from A's facing to B, counterclockwise, 0 ahead (360 exactly ahead), 90 left, 180
                // behind, 270 right; either object missing is 0.0. Both are found by `GetObjectById` (0x00655959,
                // 0x0065596B), whose slot 0x18 answers null for an area, the module or the party: 0.0 for them too
                // (the `JZ`s at 0x00655978 and 0x00655980), `World::object`.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                let angle = match (self.world.object(a), self.world.object(b)) {
                    (Some(a), Some(b)) => {
                        let d = (a.position - b.position).normalized();
                        // SignedAngleBetween 0x004D4D10 (core's `angle`, 0x004D4CC0 and AngleBetweenUnit 0x004D4B80), A's
                        // +0x130 as it is: a tilted or short vector, or (0, 0, 0), gives another angle than its yaw. Then + 180.0,
                        // the double at 0x00AF7ED8 (0x00655910).
                        a.orientation.signed_angle_between(d) + 180.0
                    }
                    _ => 0.0,
                };
                m.push(Value::Float(angle));
            }
            SET_FACING_POSITION => {
                let o = m.pop_object()?;
                let p = m.pop_vector()?;
                // SetFacingPosition 0x006556B0: the 3D direction normalized (0x00451A30), so a point within 1e-3 m of the
                // object is east; then the facing apply. An area, the module or the party is found by `GetGameObjectById`
                // (0x00655713) but its slot 0x18 (AsCCObject, 0x00655725) answers null (0x00655729): nothing, as for no object
                // (`World::object`).
                if let Some(at) = self.world.object(o).map(|o| o.position) {
                    let d = (p - at).normalized();
                    apply_facing(self.world, self.data, o, d); // SETFACINGPOSITION's call, 0x00655778
                    self.world.place(o);
                }
            }
            SET_FACING_OBJECT => {
                // bInvert TRUE (the default) faces the target; FALSE turns the other way, as the
                // ballista's script (cli220ip_ballista_top) uses it for a model built backwards.
                let o = m.pop_object()?;
                let target = m.pop_object()?;
                let toward = m.pop_int()? != 0;
                // SetFacingObject 0x00655790, as SetFacingPosition; the same spot is east, or west when facing away (the
                // normalized 3D direction negated, 0x006558C9). Both ids must be objects: an area, the module or the party is
                // found by `GetGameObjectById` (0x0065580B, 0x0065581D) but its slot 0x18 (AsCCObject, 0x00655833 and
                // 0x0065584C) answers null, and nothing is done (`World::object`), the facer's place not reported either.
                let at = self.world.object(target).map(|t| t.position);
                if let (Some(at), Some(from)) = (at, self.world.object(o).map(|o| o.position)) {
                    let mut d = (at - from).normalized();
                    if !toward {
                        d = -d;
                    }
                    apply_facing(self.world, self.data, o, d); // SETFACINGOBJECT's call, 0x006558F7
                    self.world.place(o);
                }
            }
            // SetLocationPosition 0x0065B580: handler (DAOLib dev/script_commands)
            SET_LOCATION_POSITION => {
                let mut l = self.pop_location(m)?;
                l.position = m.pop_vector()?;
                let v = self.keep_location(l);
                m.push(v);
            }
            // SetLocationFacing 0x0065B6F0: handler (DAOLib dev/script_commands)
            SET_LOCATION_FACING => {
                let l = self.pop_location(m)?;
                let v = set_location_facing(l, m.pop_float()?);
                let v = self.keep_location(v);
                m.push(v);
            }
            // SetLocationArea 0x00651000: handler (DAOLib dev/script_commands)
            SET_LOCATION_AREA => {
                let mut l = self.pop_location(m)?;
                l.area = m.pop_object()?;
                let v = self.keep_location(l);
                m.push(v);
            }
            SET_LOCATION_ORIENTATION => {
                let l = self.pop_location(m)?;
                let v = set_location_orientation(l, m.pop_vector()?);
                let v = self.keep_location(v);
                m.push(v);
            }
            IS_LOCATION_SAFE => {
                // ISLOCATIONSAFE (0x0065AF40): takes no object. No area at the location's id: 0. Else CCArea::IsLocationSafe
                // (0x0073DE70) with creatureCheck 0: the walk grid's IsFree and one ray clear of the level and every creature's
                // controller (none excepted), the radius the literal 0.5. No test of creatures' positions.
                let l = self.pop_location(m)?;
                let safe = self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area) && {
                    let probe = self.safe_probe_at(l.area, LOCATION_SAFE_RADIUS, None);
                    match self.data.and_then(|d| d.location_safe(l.position, &probe)) {
                        Some(safe) => safe,
                        None => probe.controllers_clear_of_ray(l.position),
                    }
                };
                m.push(Value::Int(safe.into()));
            }
            GET_SAFE_LOCATION => {
                // GetSafeLocation (0x0065B0D0): CCArea::GetSafeLocation (0x0073E370) in the location's area with the throw-away
                // mover ISLOCATIONSAFE builds (radius 0.5, id -1), 20.0 (0x00AE72FC), reachable 1, snap 1, creatureCheck 0,
                // minimum radius 0.0. The handler copies the search's `out` into the location only when the search answered
                // 0 (`test eax, eax; jnz` at 0x0065B1FD), the opposite of what a script wants and vanilla's behaviour (#440,
                // confirmed in the running game): a safe point, and a blocked one with a safe spot found (answer 1), come
                // back as they went in; a point the search stopped at (answer 0, out the point on the ground) comes back
                // with its z snapped; nothing found (answer 0, out the handler's zeroed vector) comes back (0, 0, 0). No area
                // leaves the location as it came. Where the host has no walk grid to search, nothing is searched either.
                let mut l = self.pop_location(m)?;
                if self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area) {
                    let probe = self.safe_probe_at(l.area, LOCATION_SAFE_RADIUS, None);
                    match self
                        .data
                        .and_then(|d| d.safe_search(l.position, GET_SAFE_LOCATION_RADIUS, &probe))
                    {
                        Some(crate::world::placement::SafeSearch::Stopped(out)) => l.position = out,
                        Some(crate::world::placement::SafeSearch::Nothing) => l.position = Vec3::ZERO,
                        Some(crate::world::placement::SafeSearch::Found(_)) | None => {}
                    }
                }
                let v = self.keep_location(l);
                m.push(v);
            }
            GET_MELEE_RING_POSITION => {
                // GetMeleeRingPosition (0x0066CAC0, objects.md): the centre of the creature's ring
                // nRingIndex, (0, 0, 0) for anything not a creature or an index not below its
                // ring count (compared unsigned, so a negative one too). The rings are melee_ring.rs's:
                // ring 0 the creature's own, rings 1 to 9 where its appearance has meleering1 to 9 rows. The centre is
                // the ring's stored one (its +0..+8, read at 0x0066CB54..0x0066CB61), as `UpdateMeleeRingCentre`
                // (0x006A3060) last made it: `ring_geoms` places the rings from that anchor.
                // Left: the (0, 0, 0) of a creature whose ring vector (+0xB48) is null (the `JZ` at 0x0066CB3C). Only
                // `CreateMeleeRings` (0x006AC2A0) fills it, at the model's build (`BuildModel` 0x006BDC70,
                // `OnModelLoaded` 0x006C04C0); core keeps no "model built" state and `ring_geoms` gives every creature
                // its ring 0 where it stands, so a creature in play always has one.
                // Left too: the return code (0x0066CB82) is the VM's plumbing; a failed pop is the `Err` of
                // `pop_object`/`pop_int`, and `push_vector` cannot fail.
                let o = m.pop_object()?;
                let ring = m.pop_int()?;
                let v = self
                    .world
                    .get(o)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .and_then(|_| {
                        crate::game::combat::melee_ring::ring_geoms(self, o)
                            .get(ring as u32 as usize)
                            .map(|g| g.centre)
                    })
                    .unwrap_or(Vec3::ZERO);
                m.push_vector(v);
            }
            GET_VISUAL_EFFECT_LOCATION => {
                // GetVisualEffectLocation (0x006646B0, DAOLib dev/script_commands/
                // effect_access.md): for a visual effect (type 4) alone, by its object 0, which its
                // start makes its holder: an area gives the effect's vectors 0 and 1 as position and
                // orientation (applied at a location, 0x00664768 to 0x00664786), any other object its
                // +0x120 and +0x130 as they are and its area id +0x254 (0x006647AD to 0x006647BB), the -1 of
                // one in no area included: only an area id of 0 is refused (`TEST ESI, ESI` at 0x006647C1).
                // Anything else, an effect never applied, a holder gone, or the module or the party (slot 0x18,
                // AsCCObject, null at 0x006647AB: `World::object`): the default location (`CScriptLocation`
                // 0x007ABD00: area none, both vectors zero).
                let e = match m.pop()? {
                    Value::Engine(Engine { kind: EFFECT, id }) => match self.world.engine(id) {
                        Some(EngineData::Effect(e)) => e.clone(),
                        _ => crate::game::effects::EffectData::default(),
                    },
                    v => return Err(format!("an effect wanted, {v:?} found")),
                };
                let none = Location::empty();
                let holder = e.objects.first().copied().unwrap_or(OBJECT_INVALID);
                let l = match self.world.get(holder) {
                    _ if e.kind != crate::game::effects::TYPE_VISUAL_EFFECT => none, // CMP [ECX + 0x24], 4 at 0x00664745
                    Some(a) if a.kind == ObjectType::Area => Location {
                        area: holder,
                        position: e.vectors.first().copied().unwrap_or_default(),
                        ..Location::default()
                    }
                    .with_vector(e.vectors.get(1).copied().unwrap_or_default()),
                    _ => match self.world.object(holder) {
                        Some(o) if o.area != 0 => Location::of(o), // TEST ESI, ESI at 0x006647C1
                        _ => none,
                    },
                };
                let v = self.keep_location(l);
                m.push(v);
            }
            GET_CLUSTER_CENTER => {
                let creator = m.pop_object()?;
                let ability = m.pop_int()?;
                let size = m.pop_int()?;
                let ally_fail = m.pop_int()?;
                m.pop_int()?; // bReturnFirstMatch: popped and never read by the exe
                let l = self.cluster_center(creator, ability, size, ally_fail);
                let v = self.keep_location(l);
                m.push(v);
            }
            // Space.
            GET_OBJECTS_IN_SHAPE | FILTER_OBJECTS_IN_SHAPE => {
                let among = if command == FILTER_OBJECTS_IN_SHAPE {
                    Some(Self::pop_objects(m)?)
                } else {
                    None
                };
                let kind = m.pop_int()?;
                let shape = m.pop_int()?;
                let l = self.pop_location(m)?;
                let a = m.pop_float()?;
                let b = m.pop_float()?;
                m.pop_float()?; // fC: no shape here uses it
                let exclude_dead = m.pop_int()? != 0;
                let found = self.filter_or_get_objects_in_shape(among, kind, shape, &l, a, b, exclude_dead);
                m.push(Value::array(OBJECTS, found));
            }
            CHECK_LINE_OF_SIGHT_OBJECT => {
                // CheckLineOfSightObject (0x00668DB0, math.md): FALSE for an object missing or in another area;
                // else the ray from the source's position to the target's, each 1.8 m up (`EYE_HEIGHT`), over
                // the level (`Data::line_of_sight`, 0x0067C3F0). Where the host has no collision, seen.
                let a = m.pop_object()?;
                let b = m.pop_object()?;
                // Both found by `GetGameObjectById` (0x00668E1F, 0x00668E31) and their slot 0x18 (AsCCObject, 0x00668E47 and
                // 0x00668E60) non-null: an area, the module or the party is FALSE (`World::object`). The source's area is
                // `CCObject::Area` (0x00668E75, `World::area`): none, as for an area id naming nothing or no area, skips the
                // ray (the `JZ` at 0x00668ECB) and is FALSE; else its id must be the target's own area id (+0x254, the `CMP`
                // at 0x00668EA8).
                let source_area = self.world.area(a);
                let seen = match (self.world.object(a), self.world.object(b), source_area) {
                    (Some(a), Some(b), Some(area)) if b.area == area => {
                        let eye = |p: Vec3| Vec3::new(p.x, p.y, p.z + crate::game::combat::perception::EYE_HEIGHT);
                        self.data
                            .and_then(|d| d.line_of_sight(eye(a.position), eye(b.position)))
                            .unwrap_or(true)
                    }
                    _ => false,
                };
                m.push(Value::Int(seen.into()));
            }
            CHECK_LINE_OF_SIGHT_VECTOR => {
                // CheckLineOfSightVector (0x00655CA0, math.md): the same ray between two ground points, 1.8 m
                // added to each z (the float at 0x00B0F264, 0x00655D34), in OBJECT_SELF's area, the first vector popped
                // the ray's start (`CCArea::LineOfSight` 0x0067C3F0, called at 0x00655D5E). FALSE for a caller that
                // `GetGameObjectById` (0x00655D08) does not find, or whose slot 0x18 (AsCCObject, 0x00655D1A) answers
                // null, an area, the module or the party (`World::object`); FALSE too for one in no area
                // (`CCObject::Area` 0x00695180, the `JZ` at 0x00655D32: `World::area`).
                let from = m.pop_vector()?;
                let to = m.pop_vector()?;
                let eye = |p: Vec3| Vec3::new(p.x, p.y, p.z + crate::game::combat::perception::EYE_HEIGHT);
                let in_area = self.world.object(m.caller).is_some() && self.world.area(m.caller).is_some();
                let seen = in_area
                    && self
                        .data
                        .and_then(|d| d.line_of_sight(eye(from), eye(to)))
                        .unwrap_or(true);
                m.push(Value::Int(seen.into()));
            }
            IS_IN_TRIGGER => {
                // IsInTrigger (`ScriptCommand::INTRIGGER` 0x0066DA90): the object, then the trigger; for a creature, whether the
                // trigger's id is in its +0xBA8 vector, the one list `UpdateTriggerSet` 0x006AE100 keeps (the triggers and areas of
                // effect its position is in, set by `RefreshTriggerMembership` 0x006B2F70): `creature.regions`, which
                // `IsInAOE` reads too. Any other object is in none.
                let o = m.pop_object()?;
                let trigger = m.pop_object()?;
                let inside = self
                    .world
                    .get(o)
                    .is_some_and(|c| c.kind == ObjectType::Creature && c.creature.regions.contains(&trigger));
                m.push(Value::Int(inside.into()));
            }
            GET_AOE_FLAGS => {
                // GetAOEFlags (0x00668A20, the AOE cast's block at 0x00668CA7, aoe.md): the area of effect's +0x4DC;
                // 0 for anything else.
                let o = m.pop_object()?;
                let flags = self.world.get(o).and_then(|o| o.aoe.as_ref()).map_or(0, |a| a.flags);
                m.push(Value::Int(flags));
            }
            SET_AOE_FLAGS => {
                // SetAOEFlags (0x0066BE50, at 0x0066C0EE): the int whole into +0x4DC; nothing for anything else.
                let o = m.pop_object()?;
                let flags = m.pop_int()?;
                if let Some(a) = self.world.get_mut(o).and_then(|o| o.aoe.as_mut()) {
                    a.flags = flags;
                }
            }
            GET_CREATURES_IN_AOE => {
                // GetCreaturesInAOE (0x00672CC0 → 0x007E5E60): the area's creatures listed in the area of effect.
                let aoe = m.pop_object()?;
                let creatures = crate::game::combat::aoe::creatures_in(self.world, aoe);
                m.push(Value::array(
                    OBJECTS,
                    creatures.into_iter().map(Value::Object).collect(),
                ));
            }
            IS_IN_AOE => {
                // IsInAOE (0x0066E040, aoe.md): whether the creature's list of the areas of effect
                // it has entered, as their scans keep it (+0xBA8, 0x006AE2B0), holds the id; FALSE for
                // anything not a creature, and for an id that is no area of effect (not looked up).
                let creature = m.pop_object()?;
                let aoe = m.pop_object()?;
                m.push(Value::Int(
                    crate::game::combat::aoe::listed(self.world, creature, aoe).into(),
                ));
            }
            DO_AREA_TRANSITION => {
                // DoAreaTransition: kept for the host, which loads the area and places the party.
                let area = m.pop_string()?;
                let waypoint = m.pop_string()?;
                // CCModule::ForScript_DoAreaTransition (0x00600A40) looks the tag up in the module's areas (map +0x2D0,
                // then each area list +0x300) and returns false at 0x00600B66 for a tag none has: no request, no
                // loading mode, the waypoint never read; command 745's wrapper (0x0065F5F0) answers the script 0
                // (DAOLib dev/LOAD_EVENTS.md:207, lib-agent-2). The bhm200 stair's "none" ends here.
                // The wrapper asks the module first (`CCModule::GetModule` null at 0x0065F6F9: the call skipped, the
                // answer 0); a world always has one, so only a module object gone answers so.
                let known = self.world.get(self.world.module()).is_some() && self.world.module_has_area(&area); // ForScript_DoAreaTransition called at 0x0065F70D
                // The tag is looked up as given, an empty one too (0x00600AA3): no test of it before.
                let ok = known;
                if ok {
                    self.world.area_transition = Some((area.to_string(), waypoint.to_string()));
                    // ArrivalPoint+0x7C from the command's +0x8 (0x0065F6E2).
                    self.world.area_transition_caller = m.caller;
                }
                m.push(Value::Int(ok.into()));
            }
            // Placeables.
            // SetPlaceableActionResult 0x0065EEC0: handler (DAOLib dev/script_commands)
            SET_PLACEABLE_ACTION_RESULT => {
                // SetPlaceableActionResult (0x0074FC10, lib-agent-2's reading; the row's lookup is
                // `PlaceableStateTable::GetActionResult` 0x00A3BB10: Action0 then Action1, SuccessN or SuccessNa): on success, the
                // state its controller's row gives the action (SuccessN, or SuccessNa with the
                // variation) set as SetPlaceableState does; -1 changes nothing. The action under
                // way (GetPlaceableAction) is cleared either way.
                let o = m.pop_object()?;
                let action = m.pop_int()?;
                let success = m.pop_int()? != 0;
                let variation = m.pop_int()? != 0;
                // The object, the action, success and variation all popped first (0x0065EECD..0x0065EF14), then found by
                // `GetPlaceableById` (0x005D5B40, called at 0x0065EF27): anything not a placeable is left alone, its action
                // under way too (the `JZ` at 0x0065EF2E past the call).
                if refused(self.world, o) {
                    return Ok(());
                }
                let row = self.placeable_row(o, None);
                if let Some(p) = self.world.get_mut(o) {
                    p.state.remove(PLACEABLE_ACTION);
                }
                let to = row.and_then(|r| super::placeables::get_action_result(r, action, variation)); // CALL 0x00a3bb10 at 0x0074FC38
                if let Some(to) = to.filter(|_| success) {
                    self.set_placeable_state(o, to);
                }
            }
            GET_PLACEABLE_BASE_TYPE => {
                // GetPlaceableBaseType (0x0065EFC0, placeables.md): placeable_types' (93) BaseType
                // at its Appearance's row, read at its template's load into a byte (so its low 8
                // bits); 0 where the row or the tables are missing (the constructor's default, not
                // read), and for anything not a placeable. "base_type" where the host gives one.
                let o = m.pop_object()?;
                let v = match self.world.get(o).filter(|_| !refused(self.world, o)) {
                    None => 0,
                    Some(p) => p.state.get("base_type").copied().unwrap_or_else(|| {
                        self.data
                            .and_then(|d| d.m2da_int(93, "BaseType", p.appearance, ""))
                            .map_or(0, |t| t & 0xFF)
                    }),
                };
                m.push(Value::Int(v));
            }
            // The plot actions control.
            // SetPlotActionState 0x00665980: handler (DAOLib dev/script_commands)
            SET_PLOT_ACTION_STATE => {
                let id = m.pop_int()?;
                let state = m.pop_int()?;
                self.plot_action_table();
                self.world.plot_actions.set_state(id, state);
            }
            // GetPlotActionState 0x006659E0 (ForScript_GetPlotActionState 0x006FD020: the action found by `FindArmyInfoById` 0x006FCA50, 0 for none)
            GET_PLOT_ACTION_STATE => {
                let id = m.pop_int()?;
                self.plot_action_table();
                m.push(Value::Int(self.world.plot_actions.get_plot_action_state(id)));
            }
            // SetPlotActionCount 0x00665A50 (ForScript_SetPlotActionCount 0x006FD050: only an action in the list)
            SET_PLOT_ACTION_COUNT => {
                let id = m.pop_int()?;
                let count = m.pop_int()?;
                self.plot_action_table();
                self.world.plot_actions.set_plot_action_count(id, count);
            }
            // GetPlotActionCount 0x00665AB0 (ForScript_GetPlotActionCount 0x006FD080)
            GET_PLOT_ACTION_COUNT => {
                let id = m.pop_int()?;
                self.plot_action_table();
                m.push(Value::Int(self.world.plot_actions.get_plot_action_count(id)));
            }
            // SetPlotActionSet 0x006658E0: handler (DAOLib dev/script_commands)
            SET_PLOT_ACTION_SET => {
                let set = m.pop_int()?;
                self.plot_action_table();
                self.world.plot_actions.set_set(set);
            }
            // SetPlotActionsEnabled 0x00665930 (ForScript_SetPlotActionsEnabled 0x006FC450: the byte stored, the attribute notified)
            SET_PLOT_ACTIONS_ENABLED => self.world.plot_actions.enabled = m.pop_int()? != 0,
            // SetPlotActionCooldown (0x00665B20, ForScript 0x006FCF40): the action, the seconds, the event type, the object it goes to
            // and the script, popped only when the call has more than four arguments (`4 < param_3`, 0x00665BBD; the machine
            // puts the empty default under a shorter call: `Functions::call`).
            SET_PLOT_ACTION_COOLDOWN => {
                let id = m.pop_int()?;
                let seconds = m.pop_float()?;
                let event = m.pop_int()?;
                let target = m.pop_object()?;
                let script = m.pop_string()?;
                self.plot_action_table();
                let caller = m.caller;
                self.world
                    .plot_actions
                    .set_plot_action_cooldown(id, seconds, event, caller, target, &script);
            }
            // Plots, by their files (plots.rs).
            GET_PLOT_SUMMARY => {
                // GetPlotSummary (0x006640B0): the flag's journal text (0x0075F520) cut to what lies between "<summary>"
                // (0x00B08044) and "</summary>" (0x00B0802C); "" when the text is empty or lacks either marker.
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let journal = self.plot(&plot).and_then(|p| p.flag(flag).map(|f| f.journal));
                let text = journal
                    .filter(|&j| j != u32::MAX)
                    .and_then(|j| self.data.and_then(|d| d.string(j as i32)))
                    .unwrap_or_default();
                m.push(Value::String(Arc::from(get_plot_summary(&text)))); // 0x006640B0: the handler, which inlines the cut (the substr at 0x00664256)
            }
            // GetPlotGUID 0x0065FE60 (ForScript_GetPlotGUID 0x0075CB30: the plot found by its resref, answering the manager's key, its GUID)
            GET_PLOT_GUID => {
                // GetPlotGUID: the plot's GUID by its resref; "" for none.
                let plot = m.pop_string()?;
                // ForScript_GetPlotGUID (0x0075CB30, called at 0x0065FF01): a GUID, or a resref in another case, answers ""
                // (the `JNZ` at 0x0065FF08 falling to the "" assigned at 0x0065FF26).
                // It is asked only where the client has a party (`CClientExoApp::GetParty` 0x005D57C0 at 0x0065FEE2, the
                // `JZ` at 0x0065FEE9); with none, the empty string constructed at 0x0065FED2 is pushed.
                // Left: the party's plot manager null (+0x210, the `JZ` at 0x0065FEF3): Paragon's plots are the host's
                // `Data` (`Functions::plot`) and their state the world's, so a party never lacks them. Left too: the
                // error codes, -639 for a failed pop (0x0065FEC4), which is `pop_string`'s `Err` here, and -638 for a
                // failed push (0x0065FF6C), which `Machine::push` cannot give. The wide strings' constructors,
                // assignment and destructors (0x004C0D90, 0x004C4140, 0x004C2AB0, 0x004C0DB0) are the `Arc<str>`'s.
                let guid = crate::game::party::membership::get_party(self.world)
                    .and_then(|_| self.for_script_get_plot_guid(&plot))
                    .unwrap_or_default();
                m.push(Value::String(Arc::from(guid)));
            }
            // GetPlotFlagRewardId 0x00660100 (ForScript_GetPlotFlagRewardId 0x0075F710 over FindPlot 0x0075E850)
            GET_PLOT_FLAG_REWARD_ID => {
                // GetPlotFlagRewardId: the flag's reward (a row of the rewards table); 0 for none.
                let plot = m.pop_string()?;
                let flag = m.pop_int()?;
                let reward = self.plot(&plot).and_then(|p| p.flag(flag).map(|f| f.reward));
                m.push(Value::Int(reward.unwrap_or(0)));
            }
            // DialogIsAmbient (0x0065DC00): the client app's +0x214, which the conversation's last action or condition set.
            DIALOG_IS_AMBIENT => m.push(Value::Int(self.world.conversation_globals.ambient.into())),
            // GetConversationEntryParameter (0x0065DBD0): the client app's +0x210, the last action's or condition's
            // ScriptParameter.
            GET_CONVERSATION_ENTRY_PARAMETER => m.push(Value::Int(self.world.conversation_globals.parameter)),
            // GetPCSpeaker (0x00661870, DAOLib dev/script_commands/dialog.md): the creature the
            // player controls, whatever conversation runs or none; no conversation state is read,
            // so a controlled follower is answered rather than the hero. Only in a script run on a
            // valid object (the command object's +0x4, `CMP [ECX + 0x4], 1` at 0x00661873, RunScript
            // 0x00A31E70's fourth argument): one run with none, as Deprecated_ExecuteScript of a target
            // not found (0x00653E99) and a cutscene's end script (0x006925DC) are, OBJECT_SELF invalid
            // in Paragon, answers OBJECT_INVALID (the -1 at 0x00661870).
            GET_PC_SPEAKER => m.push(Value::Object(if m.caller == OBJECT_INVALID {
                OBJECT_INVALID
            } else {
                crate::game::party::selection::controlled(self.world)
            })),
            // BeginConversation 0x0065D9A0: handler (DAOLib dev/script_commands)
            BEGIN_CONVERSATION => {
                // BeginConversation(oInitiator, oTarget, rDialogFile): the name cut at its first '.', the initiator the
                // controlled creature where it is the target; a target missing, inactive or dead asks nothing and answers 0
                // (`crate::conversation::begin_conversation_initiator`). Else asked of the host, which plays the target's
                // conversation (or the one named) as the mode's request (dialogue.rs), and 1; 0 where it does not open
                // (`Conversation::Open` 0x007EF310: no name, no resource, or no conversation header).
                let initiator = m.pop_object()?;
                let target = m.pop_object()?;
                let file = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x0065DA3E
                let file = crate::conversation::conversation_name(&file).to_owned();
                self.log
                    .push(format!("BeginConversation {initiator} {target} {file:?}"));
                // CCObject::BeginConversation (0x006976B0): the name given or the object's own; `GameModeDialogData::Create`
                // (0x0068CEE0) opens it, 0x00697750 `test eax, eax; jz` -> 0x00697790 `xor al, al` where it does not open,
                // else `SetGameMode(4, 1, data)` (0x00697765) and 0x0069777B `mov al, 1`.
                let asked =
                    crate::conversation::begin_conversation_initiator(self.world, initiator, target).and_then(|i| {
                        let name = crate::conversation::conversation_to_open(self.world, target, &file);
                        self.data
                            .is_some_and(|d| d.conversation_opens(&name))
                            .then_some((i, name))
                    });
                let answer = asked.is_some();
                if let Some((initiator, name)) = asked {
                    self.world.conversations.push((initiator, target, name));
                }
                m.push(Value::Int(answer.into()));
            }
            // ClearAmbientDialogs 0x006510F0: handler (DAOLib dev/script_commands)
            CLEAR_AMBIENT_DIALOGS => {
                // `ScriptCommand::CLEARAMBIENTDIALOGS` (0x006510F0): the manager's `Clear(id, id == -1, 1)` (after the pop's success test at 0x00651115, call at 0x00651129), its barks the
                // host's (`World::bark_clears`), then 1.
                let id = m.pop_object()?;
                self.world.bark_clears.push(crate::conversation::BarkClear::script(id));
                m.push(Value::Int(1));
            }
            // Locals of type resource (`ScriptBackend::ForScript_GetLocalResource` 0x00703370, `ForScript_SetLocalResource`
            // 0x00704200).
            // GetLocalResource 0x00657980: handler (DAOLib dev/script_commands)
            GET_LOCAL_RESOURCE => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                // The table is the module's (+0x260, type byte 4), an area's (+0x394, type 3) or a CCObject's (+0x2E0, its slot
                // 0x18 non-null); the party, a world map and a pin have none (the `JZ` at 0x00657A69), nor has an id
                // `GetGameObjectById` (0x00657A28) does not find: the empty resource is pushed (0x00657AC8). A name not in the
                // table answers "" too (`ForScript_GetLocalResource` 0x00703370).
                let r = self
                    .world
                    .get(o)
                    .filter(|o| o.kind.has_script_state())
                    .and_then(|o| o.locals.resources.get(&*name))
                    .cloned();
                m.push(Value::Resource(Arc::from(r.unwrap_or_default())));
            }
            // SetLocalResource 0x00657B40: handler (DAOLib dev/script_commands)
            SET_LOCAL_RESOURCE => {
                let o = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let r = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x00657BE8
                // ForScript_SetLocalResource (0x00704200, called at 0x00657C77 with create 0 and the changed flag 1): a declared
                // name only. The table is GetLocalResource's: the module's, an area's or a CCObject's; the party, a world map and
                // a pin have none (slot 0x18 null, the `JZ` at 0x00657C37) and are left alone, as is an id `GetGameObjectById`
                // (0x00657BFC) does not find.
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                if let Some(o) = self.world.get_mut(o).filter(|o| o.kind.has_script_state()) {
                    crate::scripting::functions::store(&mut o.locals.resources, name, r, declared_first);
                }
            }
            // Locals of type location, player and item property (a location's: `ScriptBackend::ForScript_GetLocalLocation`
            // 0x00702FE0, `ForScript_SetLocalLocation` 0x00703EB0).
            // GetLocalLocation 0x00656BC0: handler (DAOLib dev/script_commands)
            GET_LOCAL_LOCATION => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                // The table is the module's (+0x260, type byte 4), an area's (+0x394, type 3) or a CCObject's (+0x2E0, its slot
                // 0x18 non-null); the party, a world map and a pin have none (slot 0x18 null, the `JZ` at 0x00656CA5), nor
                // has an id `GetGameObjectById` (0x00656C68) does not find: the null location is pushed then
                // (StackPushEngineStructure(1, 0) at 0x00656CED, `CopyGameDefinedStructure` 0x00674AF0 copying none).
                let v = match self.world.get(o).filter(|o| o.kind.has_script_state()) {
                    None => Value::Engine(Engine {
                        kind: crate::game::commands::LOCATION,
                        id: 0,
                    }),
                    // A local never set reads back the default CScriptLocation (ForScript_GetLocalLocation 0x00702FE0 calls
                    // 0x007ABD00 when FindVariable finds nothing): zero vectors, facing -90.
                    Some(x) => {
                        let l = x.locals.locations.get(&*name).copied();
                        self.keep_location(l.unwrap_or_else(Location::empty)) // 0x0070301B
                    }
                };
                m.push(v);
            }
            // SetLocalLocation 0x00656D60: handler (DAOLib dev/script_commands)
            SET_LOCAL_LOCATION => {
                let o = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let l = self.pop_location(m)?;
                // ForScript_SetLocalLocation (0x00703EB0, called at 0x00656E97 with create 0): a declared name only, as the other
                // setters. The table is GetLocalLocation's: the module's, an area's or a CCObject's; the party, a world map and a
                // pin have none (slot 0x18 null, the `JZ` at 0x00656E56) and are left alone, as is an id `GetGameObjectById`
                // (0x00656E1B) does not find.
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                if let Some(o) = self.world.get_mut(o).filter(|o| o.kind.has_script_state()) {
                    crate::scripting::functions::store(&mut o.locals.locations, name, l, declared_first);
                }
            }
            // A player and an item property are kept as the handles given (no player or item
            // property structure is made here yet), the null handle where none was set. The exe
            // registers no implementation of 93 and 94 (DAOLib dev/script_commands.csv).
            // GetLocalPlayer 0x00656EF0 (ForScript_GetLocalPlayer 0x007030A0: the variable table's type-6 entry by name, its value at +0xC; 0 for none)
            GET_LOCAL_PLAYER | GET_LOCAL_ITEM_PROPERTY => {
                let o = m.pop_object()?;
                let name = m.pop_string()?;
                if command == GET_LOCAL_PLAYER {
                    // The table is the module's (+0x260, type byte 4), an area's (+0x394, type 3) or a CCObject's (+0x2E0,
                    // its slot 0x18 non-null); with none (the party, a world map, a pin: the `JZ` at 0x00656FD5) or no
                    // object found (0x00656FA1), the handle -1 is pushed as it is (0x00656FE6; type 5 is copied as given
                    // by `CopyGameDefinedStructure` 0x00674AF0). A name not in the table answers 0 (0x007030BA).
                    let v = match self.world.get(o).filter(|o| o.kind.has_script_state()) {
                        None => Value::Engine(Engine {
                            kind: PLAYER,
                            id: NO_TABLE_PLAYER,
                        }),
                        Some(x) => x
                            .locals
                            .players
                            .get(&*name)
                            .cloned()
                            .unwrap_or(Value::Engine(Engine { kind: PLAYER, id: 0 })),
                    };
                    m.push(v);
                    return Ok(());
                }
                let kept = self.world.get(o).and_then(|o| o.locals.item_properties.get(&*name));
                m.push(kept.cloned().unwrap_or(Value::Engine(Engine {
                    kind: ITEM_PROPERTY,
                    id: 0,
                })));
            }
            // SetLocalPlayer 0x00657070: handler (DAOLib dev/script_commands)
            SET_LOCAL_PLAYER | SET_LOCAL_ITEM_PROPERTY => {
                let o = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let kind = if command == SET_LOCAL_PLAYER {
                    PLAYER
                } else {
                    ITEM_PROPERTY
                };
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                let v = m.pop()?;
                if !matches!(v, Value::Engine(e) if e.kind == kind) {
                    return Err(format!("SetLocal ({command}) given {v:?}"));
                }
                // 0x00657166: an object whose class has no variable table (the party, a world map, a pin) is left alone.
                // SetLocalItemProperty (94) is another function (no implementation registered, DAOLib dev/script_commands.csv) and
                // keeps the write it had.
                let has_table = |o: &crate::world::state::object::Object| {
                    command == SET_LOCAL_ITEM_PROPERTY || o.kind.has_script_state()
                };
                if let Some(o) = self.world.get_mut(o).filter(|o| has_table(o)) {
                    let locals = &mut o.locals;
                    let map = if command == SET_LOCAL_PLAYER {
                        &mut locals.players
                    } else {
                        &mut locals.item_properties
                    };
                    // ForScript_SetLocalPlayer (0x00703F50, called at 0x006571A9 with create 0): a declared name only, which
                    // `Data::locals_declared_first` makes of every host's objects, as for the other setters. (The entry's flag byte, +0x10, which
                    // the call's last argument sets at 0x00703F71, is not kept: a player-typed variable is neither saved nor
                    // read back, `GetSaveLabelForType` 0x007024A0 and `WriteValueField` 0x00702BC0 handling the five saved
                    // types alone; a `left` row in dev/ledger_notes.csv says so.)
                    if command == SET_LOCAL_ITEM_PROPERTY || !declared_first || map.contains_key(&name) {
                        map.insert(name, v);
                    }
                }
            }
            // The data tables.
            // GetM2DARows 0x006549D0: handler (DAOLib dev/script_commands)
            GET_M2DA_ROWS => {
                let table = m.pop_int()?;
                let file = m.pop_string()?;
                let rows = self.data.and_then(|d| d.m2da_rows(table, &file));
                m.push(Value::Int(rows.unwrap_or(0)));
            }
            // GetM2DARowIdFromRowIndex (`ScriptCommand::GETM2DAROWIDFROMROWINDEX` 0x006543B0): the table (0x006543F1) and
            // the row's index (0x0065440D) popped, then the file name, which a call of 2 arguments has as the empty one
            // (`CMP argc,2 / JLE` at 0x0065441F, the default `Functions::call` puts under them). The table is found by
            // its number (FindTable 0x004DF580, 0x00654468), or for -1 by the name (FindTableByName 0x004E0590,
            // 0x0065447D), the host's `m2da_row_id`; its int getter by row index (slot +0x48, `CALL EDX` at 0x006544A0)
            // is asked the "ID" column (hash 0x66FBC936, crate daolib-sys's `gda_column_hash("ID")`). -1, the answer's
            // start (0x00654484), where there is no table (`JZ` at 0x00654488) or the getter writes none (no such row).
            // Left: the error codes, -639 for a failed pop (0x0065444F) and -638 for a failed push (0x006544C3): a
            // failed pop is the pop's `Err` here, the script's failure as the VM reports it, and `Machine::push` cannot
            // fail. The wide string's constructor and destructors (0x004C0D90, 0x004C0DB0) are the `Arc<str>`'s drop.
            GET_M2DA_ROW_ID_FROM_ROW_INDEX => {
                let table = m.pop_int()?;
                let index = m.pop_int()?;
                let file = m.pop_string()?;
                let id = self.data.and_then(|d| d.m2da_row_id(table, index, &file));
                m.push(Value::Int(id.unwrap_or(-1)));
            }
            // GetHashedM2DAInt 0x00654700: the table (0x0065472D), the column's hash (0x0065474C) and the row's ID
            // (0x00654760) popped, the table's getter asked (row, hash) (0x0065479A); 0, the answer's start (0x00654725),
            // where the table is `HASHED_M2DA_NO_TABLE` (asked of no table, `JZ` at 0x0065476F), not found (0x00654782)
            // or has no such cell.
            // Left: the exe reaches its tables through the store's global (0x00C1D090, 0x00654771), and FindTable
            // (0x004DF580) loads a worksheet on its first use; here the tables are the host's `Data`. The getter's own
            // answer is dropped (nothing reads EAX after 0x0065479A), as `unwrap_or` drops it here. The error codes,
            // -639 for a failed pop (0x00654736) and -638 for a failed push (0x006547AC): a failed pop is the pop's
            // `Err`, the script's failure as the VM reports it, and `Machine::push` cannot fail.
            GET_HASHED_M2DA_INT => {
                let table = m.pop_int()?;
                let hash = m.pop_int()?;
                let row = m.pop_int()?;
                let v = self
                    .data
                    .filter(|_| table != HASHED_M2DA_NO_TABLE)
                    .and_then(|d| d.m2da_int_hashed(table, hash, row));
                m.push(Value::Int(v.unwrap_or(0)));
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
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
        let mut f = crate::scripting::functions::Functions::new(self);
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
                let mut f = crate::scripting::functions::Functions::new(self);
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
        let mut f = crate::scripting::functions::Functions::new(self);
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
    ///   [`crate::world::creature::creature_should_show_interactive_effect`]) is answered from the world, so its visuals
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
                ObjectType::Creature if crate::world::creature::creature_should_show_interactive_effect(self, id) => {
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
pub(crate) fn arity(command: u16) -> Option<u8> {
    // A 0 in FIELDS is no function (0 is PrintInteger).
    if command == PRINT_INTEGER {
        return None;
    }
    if FIELDS.iter().any(|f| f.0 == command) || TEXTS.iter().any(|t| t.0 == command) {
        return Some(1);
    }
    if FIELDS.iter().any(|f| f.1 == command) {
        return Some(2);
    }
    Some(match command {
        DIALOG_IS_AMBIENT | GET_PC_SPEAKER | GET_CONVERSATION_ENTRY_PARAMETER => 0, // DialogIsAmbient, GetPCSpeaker, GetConversationEntryParameter
        IS_DESTROYABLE
        | DEPRECATED_GET_MAX_HEALTH
        | GET_ORIENTATION
        | GET_ORIENTATION_FROM_LOCATION
        | GET_SAFE_LOCATION
        | GET_VISUAL_EFFECT_LOCATION
        | GET_CREATURES_IN_AOE
        | GET_PLACEABLE_BASE_TYPE
        | CLEAR_AMBIENT_DIALOGS => 1, // IsDestroyable, ..., ClearAmbientDialogs
        GET_PLOT_ACTION_STATE
        | GET_PLOT_ACTION_COUNT
        | SET_PLOT_ACTION_SET
        | SET_PLOT_ACTIONS_ENABLED
        | GET_PLOT_GUID => 1, // GetPlotActionState, ..., GetPlotGUID
        GET_TEAM
        | IS_OBJECT_HOSTILE
        | DESTROY_OBJECT
        | GET_OBJECTS_IN_AREA
        | SET_NAME
        | SET_TAG
        | SET_ORIENTATION
        | GET_ANGLE_BETWEEN_OBJECTS
        | SET_FACING_POSITION => 2, // GetTeam, ..., SetFacingPosition
        SET_LOCATION_POSITION
        | SET_LOCATION_FACING
        | GET_MELEE_RING_POSITION
        | CHECK_LINE_OF_SIGHT_OBJECT
        | IS_IN_TRIGGER
        | IS_IN_AOE
        | DO_AREA_TRANSITION
        | SET_PLOT_ACTION_STATE
        | SET_PLOT_ACTION_COUNT => 2, // SetLocationPosition, ..., SetPlotActionCount
        GET_PLOT_SUMMARY | GET_PLOT_FLAG_REWARD_ID | GET_LOCAL_RESOURCE | GET_M2DA_ROWS => 2, // GetPlotSummary, ..., GetM2DARows
        SET_DESTROYABLE => 2,                                                                 // SetDestroyable
        GET_AOE_FLAGS => 1,                                                                   // GetAOEFlags
        SET_AOE_FLAGS => 2,                                                                   // SetAOEFlags
        IS_LOCATION_SAFE => 1,                                                                // IsLocationSafe
        SET_LOCATION_AREA | SET_LOCATION_ORIENTATION | CHECK_LINE_OF_SIGHT_VECTOR => 2, // SetLocationArea, ..., CheckLineOfSightVector
        GET_LOCAL_LOCATION | GET_LOCAL_PLAYER | GET_LOCAL_ITEM_PROPERTY => 2, // GetLocalLocation, Player, ItemProperty
        SET_LOCAL_LOCATION | SET_LOCAL_PLAYER | SET_LOCAL_ITEM_PROPERTY => 3, // SetLocalLocation, Player, ItemProperty
        UT_GET_NEAREST_OBJECT_BY_TAG
        | SET_POSITION
        | SET_FACING_OBJECT
        | BEGIN_CONVERSATION
        | SET_LOCAL_RESOURCE
        | GET_M2DA_ROW_ID_FROM_ROW_INDEX
        | GET_HASHED_M2DA_INT => 3, // UT_GetNearestObjectByTag, ..., GetHashedM2DAInt
        SET_OBJECT_ACTIVE | SET_PLACEABLE_ACTION_RESULT => 4, // SetObjectActive, SetPlaceableActionResult
        GET_CLUSTER_CENTER | SET_PLOT_ACTION_COOLDOWN => 5,   // GetClusterCenter, SetPlotActionCooldown
        CREATE_OBJECT => 6,                                   // CreateObject
        GET_OBJECTS_IN_SHAPE => 7,                            // GetObjectsInShape
        FILTER_OBJECTS_IN_SHAPE => 8,                         // FilterObjectsInShape
        _ => return None,
    })
}

/// The dog's tag, the literal SetName compares an object's tag with (0x0066BA00, `0066babf`).
const DOG_TAG: &str = "gen00fl_dog";

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    // The contracts of the script command GETSAFELOCATION (`ScriptCommand::GETSAFELOCATION` 0x0065B0D0) over
    // `CCArea::GetSafeLocation` 0x0073E370, through core's public API alone (#440, confirmed in the running game).
    //
    // The handler copies the search's `out` into the script's location only when the search answered 0 (`test eax, eax; jnz`
    // at 0x0065B1FD), so a script sees the opposite of what it asks. The grid itself is the host's: the rule that
    // `ISLOCATIONSAFE`'s first test, `Grid::CircleClear` 0x00A46FC0, reads a far off-grid point as clear is pinned over a real
    // grid in the host (`walkgrid.rs`, `a_location_far_off_the_grid_is_safe_and_its_cells_are_read_at_the_base`).
    use super::LOCATION_SAFE_RADIUS;
    use crate::game::combat::aoe::AoeData;
    use crate::scripting::commands::{
        CHECK_LINE_OF_SIGHT_OBJECT, CHECK_LINE_OF_SIGHT_VECTOR, GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION,
        GET_POSITION_FROM_LOCATION, GET_SAFE_LOCATION, IS_LOCATION_SAFE, LOCATION as LOCATION_COMMAND,
    };
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::placement::SafeProbe;
    use crate::world::placement::SafeSearch;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    // `ScriptCommand::GetObjectsInAreaOrAOE` (0x00672CC0): GetObjectsInArea (707, 0x2C3) and GetCreaturesInAOE (337).
    mod get_objects_in_area_or_aoe {
        use super::super::OBJECTS;
        use crate::game::combat::aoe::AoeData;
        use crate::math::Vec3;
        use crate::scripting::commands::{GET_CREATURES_IN_AOE, GET_OBJECTS_IN_AREA};
        use crate::scripting::value::OBJECT_INVALID;
        use crate::scripting::value::Value;
        use crate::test_support::call;
        use crate::world::World;
        use crate::world::state::object::ObjectType;
        use std::sync::Arc;

        /// The objects of the one array the command pushed.
        fn ids(got: &[Value]) -> Vec<u32> {
            let [Value::Array(kind, items)] = got else {
                panic!("{got:?}")
            };
            assert_eq!(*kind, OBJECTS);
            items.to_vec().iter().filter_map(Value::object).collect()
        }

        /// GetObjectsInArea(area, tag) as the hero runs it.
        fn in_area(w: &mut World, area: u32, tag: &str) -> Vec<u32> {
            let hero = w.hero();
            ids(&call(
                w,
                hero,
                GET_OBJECTS_IN_AREA,
                &[Value::Object(area), Value::String(Arc::from(tag))],
            ))
        }

        /// GetCreaturesInAOE(aoe) as the hero runs it.
        fn in_aoe(w: &mut World, aoe: u32) -> Vec<u32> {
            let hero = w.hero();
            ids(&call(w, hero, GET_CREATURES_IN_AOE, &[Value::Object(aoe)]))
        }

        /// 0x00672D8A: with no tag the area's own list (+0x690), in its x order.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_no_tag_lists_the_area_by_x() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let far = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 0.0, 0.0));
            let near = w.add(ObjectType::Placeable, "q", "q", area, Vec3::new(2.0, 0.0, 0.0));
            w.add(ObjectType::Placeable, "p", "p", other, Vec3::ZERO);
            assert_eq!(in_area(&mut w, area, ""), [near, far]);
        }

        /// `JLE` at 0x00672D3A: a call of one argument pops no tag, the cell under the area is left on the stack, and
        /// the area's whole list is the answer.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_one_argument_pops_no_tag() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let far = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(5.0, 0.0, 0.0));
            let near = w.add(ObjectType::Placeable, "q", "q", area, Vec3::new(2.0, 0.0, 0.0));
            let hero = w.hero();
            // The string under the area is not the call's: were it popped as the tag, only `far` would be listed.
            let cells = [Value::Object(area), Value::String(Arc::from("p"))];
            let got = crate::test_support::call_counted(&mut w, hero, GET_OBJECTS_IN_AREA, &cells, 1);
            let [under, array] = &got[..] else { panic!("{got:?}") };
            assert_eq!(*under, Value::String(Arc::from("p")));
            assert_eq!(ids(std::slice::from_ref(array)), [near, far]);
        }

        /// 0x00672DAA (`GetObjectsInAreaByTag` 0x00601860): with a tag, the tagged objects of that area alone.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_tag_lists_the_areas_tagged_objects() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
            let tagged = w.add(ObjectType::Placeable, "t", "p", area, Vec3::new(1.0, 0.0, 0.0));
            w.add(ObjectType::Placeable, "u", "p", area, Vec3::ZERO);
            w.add(ObjectType::Placeable, "t", "p", other, Vec3::ZERO);
            assert_eq!(in_area(&mut w, area, "t"), [tagged]);
            assert!(in_area(&mut w, area, "none").is_empty());
        }

        /// `GetAreaById` (0x005D5960) answers null for an id that is no area (`JZ` at 0x00672D82): an empty array, even
        /// where objects carry that id as their area.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_lists_nothing_for_an_id_that_is_no_area() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let holder = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.add(ObjectType::Item, "t", "i", holder, Vec3::ZERO);
            w.add(ObjectType::Placeable, "t", "p", OBJECT_INVALID, Vec3::ZERO);
            let module = w.module();
            for id in [holder, module, OBJECT_INVALID, 0x7FFF_0000] {
                assert!(in_area(&mut w, id, "").is_empty(), "{id:x}");
                assert!(in_area(&mut w, id, "t").is_empty(), "{id:x}");
            }
        }

        /// 0x00672E02 (`GetCreaturesInside` 0x007E5E60): the area's creatures listed in the area of effect, no other.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_aoe_lists_the_creatures_inside() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
            w.get_mut(aoe).unwrap().aoe = Some(AoeData::default());
            let inside = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(inside).unwrap().creature.regions.push(aoe);
            w.add(ObjectType::Creature, "d", "d", area, Vec3::ZERO);
            assert_eq!(in_aoe(&mut w, aoe), [inside]);
        }

        /// `GetAreaOfEffectObjectById` (0x005D5B90) null (`JZ` at 0x00672DF9): an empty array for an id that is no area of
        /// effect, even one a creature's list holds.
        #[test]
        fn get_objects_in_area_or_aoe_0x00672cc0_aoe_lists_nothing_for_an_id_that_is_no_aoe() {
            let mut w = World::default();
            let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
            let trigger = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
            let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
            w.get_mut(c).unwrap().creature.regions.push(trigger);
            assert!(in_aoe(&mut w, trigger).is_empty());
            assert!(in_aoe(&mut w, area).is_empty());
            assert!(in_aoe(&mut w, 0x7FFF_0000).is_empty());
        }
    }

    /// A host whose search answers `search`, and asserts the call is the handler's: reach 20.0 (0x00AE72FC), the throw-away
    /// mover's radius 0.5 (`SetRadius(0.5, -1)`) as the probe's half, creatureCheck 0 (no discs), no mover to except.
    struct Search(SafeSearch);

    impl Data for Search {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn safe_search(&self, _: Vec3, reach: f32, probe: &SafeProbe) -> Option<SafeSearch> {
            assert_eq!(reach, super::GET_SAFE_LOCATION_RADIUS);
            assert_eq!(probe.half, LOCATION_SAFE_RADIUS);
            assert!(probe.discs.is_empty());
            assert!(probe.mover.is_none());
            Some(self.0)
        }
    }

    /// `Location(area, at, facing)`, then GetSafeLocation where `safe`, then `getter` of the location, as a script runs it
    /// over `5`; the stack it leaves.
    fn location_read(
        w: &mut World,
        (area, at, facing): (u32, Vec3, f32),
        safe: bool,
        getter: Option<u16>,
        host: &dyn Data,
    ) -> Vec<Value> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend([facing, at.x, at.y, at.z].map(|f| Op::Const(Value::Float(f))));
        ops.push(Op::Const(Value::Object(area)));
        ops.push(Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        });
        if safe {
            ops.push(Op::Action {
                command: GET_SAFE_LOCATION,
                args: 1,
            });
        }
        if let Some(command) = getter {
            ops.push(Op::Action { command, args: 1 });
        }
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = Some(host);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// 0x0065B1F8: reach 20.0 (0x00AE72FC), the path's radius 0.5 (0x00AE7104), creatureCheck 0 and no mover: a creature
    /// standing on the point gives the search no disc (`Search` asserts each), and the found spot is not taken.
    #[test]
    fn get_safe_location_0x0065b0d0_searches_at_20_with_radius_0_5_and_no_creature_check() {
        let (mut w, area) = world();
        let at = Vec3::new(3.0, 3.0, 0.0);
        creature(&mut w, area, 0, at);
        let host = Search(SafeSearch::Found(Vec3::new(4.0, 3.0, 0.0)));
        assert_eq!(get_safe_location(&mut w, area, at, &host), at);
    }

    /// Only the position is written (0x0065B20A, the first 16 bytes): the location's area and facing come back as they went
    /// in whatever the search answers.
    #[test]
    fn get_safe_location_0x0065b0d0_keeps_the_area_and_the_facing() {
        let (mut w, area) = world();
        let l = (area, Vec3::new(1.0, 2.0, 3.0), 30.0);
        for answer in [
            SafeSearch::Found(Vec3::new(9.0, 9.0, 0.0)),
            SafeSearch::Stopped(Vec3::new(1.0, 2.0, 0.5)),
            SafeSearch::Nothing,
        ] {
            let host = Search(answer);
            for getter in [GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION] {
                assert_eq!(
                    location_read(&mut w, l, true, Some(getter), &host),
                    location_read(&mut w, l, false, Some(getter), &host),
                    "{answer:?} {getter}"
                );
            }
        }
        let host = Search(SafeSearch::Nothing);
        assert_eq!(
            location_read(&mut w, l, true, Some(GET_AREA_FROM_LOCATION), &host),
            [Value::Int(5), Value::Object(area)]
        );
    }

    /// 0x0065B123 and 0x0065B242: one location popped and one location pushed, the stack below left alone; a non-location
    /// on top fails the pop and the call with it (0x0065B12C).
    #[test]
    fn get_safe_location_0x0065b0d0_pops_one_location_and_pushes_one() {
        let (mut w, area) = world();
        let host = Search(SafeSearch::Nothing);
        let stack = location_read(&mut w, (area, Vec3::new(1.0, 1.0, 0.0), 0.0), true, None, &host);
        assert_eq!(stack.len(), 2);
        assert_eq!(stack[0], Value::Int(5));
        assert!(
            matches!(&stack[1], Value::Engine(e) if e.kind == crate::game::commands::LOCATION),
            "{stack:?}"
        );
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(Value::Object(area)),
            Op::Action {
                command: GET_SAFE_LOCATION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }

    /// GetPositionFromLocation(GetSafeLocation(Location(area, at, 0))) as a script runs it, the host answering `host`.
    fn get_safe_location(w: &mut World, area: u32, at: Vec3, host: &dyn Data) -> Vec3 {
        let mut ops: Vec<Op> = [0.0, at.x, at.y, at.z].map(|f| Op::Const(Value::Float(f))).into();
        ops.push(Op::Const(Value::Object(area)));
        ops.push(Op::Action {
            command: LOCATION_COMMAND,
            args: 3,
        });
        ops.push(Op::Action {
            command: GET_SAFE_LOCATION,
            args: 1,
        });
        ops.push(Op::Action {
            command: GET_POSITION_FROM_LOCATION,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = Some(host);
        machine.run(&script, &mut f).unwrap();
        match machine.stack() {
            [Value::Float(x), Value::Float(y), Value::Float(z)] => Vec3::new(*x, *y, *z),
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B1FD: the found spot is discarded. A point that is safe (answer 1) and a blocked one with a safe spot nearby
    /// (answer 1) come back as they went in, not moved and not snapped.
    #[test]
    fn get_safe_location_0x0065b0d0_gives_back_the_input_when_the_search_finds() {
        let (mut w, area) = world();
        let at = Vec3::new(45.59, 146.49, -14.43);
        for found in [at, Vec3::new(45.59, 149.49, 7.01)] {
            assert_eq!(
                get_safe_location(&mut w, area, at, &Search(SafeSearch::Found(found))),
                at
            );
        }
    }

    /// 0x0065B1FD taken (answer 0): the search's `out` is the script's result. The search that stopped at the point (blocked
    /// by geometry, 0x0073E496) wrote the point with its z on the ground; the search that found nothing wrote nothing
    /// (0x0073E750), so the handler's zeroed vector comes back, whatever the point was.
    #[test]
    fn get_safe_location_0x0065b0d0_gives_back_the_searchs_out_on_an_answer_of_zero() {
        let (mut w, area) = world();
        let at = Vec3::new(54.59, 152.49, -14.43);
        let stopped = Vec3::new(54.59, 152.49, 7.01);
        assert_eq!(
            get_safe_location(&mut w, area, at, &Search(SafeSearch::Stopped(stopped))),
            stopped
        );
        assert_eq!(
            get_safe_location(&mut w, area, at, &Search(SafeSearch::Nothing)),
            Vec3::ZERO
        );
    }

    /// 0x0065B0D0 (`GetAreaById` of the location's area answering 0 skips the search): a location in no area comes back as it was.
    #[test]
    fn get_safe_location_0x0065b0d0_leaves_a_location_in_no_area_as_it_was() {
        let (mut w, _) = world();
        let at = Vec3::new(1.0, 2.0, 3.0);
        let nowhere = crate::scripting::value::OBJECT_INVALID;
        assert_eq!(get_safe_location(&mut w, nowhere, at, &Search(SafeSearch::Nothing)), at);
    }

    /// `MovementPath::IsFree` 0x00A62A90 answers clear when the path has no grid (`test edx, edx; mov al, 1; jz` at
    /// 0x00A62A9C-0x00A62AA0), before `CircleClear` is reached; ISLOCATIONSAFE (0x0065AF40 over `IsLocationSafe` 0x0073DE70)
    /// then goes on to its ray, so with no grid and nothing on the ray a location, however far off, is safe.
    #[test]
    fn is_location_safe_0x0065af40_takes_no_grid_as_clear_through_is_free() {
        let (mut w, area) = world();
        for at in [[1000.0, 1000.0, 0.0], [-500.0, 143.0, -14.0]] {
            let mut ops: Vec<Op> = [0.0, at[0], at[1], at[2]].map(|f| Op::Const(Value::Float(f))).into();
            ops.push(Op::Const(Value::Object(area)));
            ops.extend([
                Op::Action {
                    command: LOCATION_COMMAND,
                    args: 3,
                },
                Op::Action {
                    command: IS_LOCATION_SAFE,
                    args: 1,
                },
                Op::Retn,
            ]);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = w.hero();
            machine.run(&script, &mut Functions::new(&mut w)).unwrap();
            assert_eq!(machine.stack(), [Value::Int(1)], "{at:?}");
        }
    }

    /// What a host's `location_safe` was asked: the point, the probe's half, whether a mover was excepted, how many discs
    /// (creatureCheck) and how many controllers.
    type Asked = (Vec3, f32, bool, usize, usize);

    /// A host whose `IsLocationSafe` answers `safe` and keeps what it was asked.
    struct Safe {
        safe: bool,
        asked: std::sync::Mutex<Vec<Asked>>,
    }

    impl Safe {
        fn new(safe: bool) -> Self {
            Safe {
                safe,
                asked: std::sync::Mutex::new(Vec::new()),
            }
        }

        fn asked(&self) -> Vec<Asked> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl Data for Safe {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn location_safe(&self, at: Vec3, probe: &SafeProbe) -> Option<bool> {
            self.asked.lock().unwrap().push((
                at,
                probe.half,
                probe.mover.is_some(),
                probe.discs.len(),
                probe.others.len(),
            ));
            Some(self.safe)
        }
    }

    /// The script's `5; IsLocationSafe(Location(area, at, facing))`, the host `host` where given: the stack it leaves.
    fn is_location_safe(w: &mut World, area: u32, at: Vec3, facing: f32, host: Option<&dyn Data>) -> Vec<Value> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend([facing, at.x, at.y, at.z].map(|f| Op::Const(Value::Float(f))));
        ops.push(Op::Const(Value::Object(area)));
        ops.extend([
            Op::Action {
                command: LOCATION_COMMAND,
                args: 3,
            },
            Op::Action {
                command: IS_LOCATION_SAFE,
                args: 1,
            },
            Op::Retn,
        ]);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = host;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// 0x0065AFC4: `GetAreaById` null for an invalid id, a creature's, a placeable's or the module's: 0, no test asked.
    #[test]
    fn is_location_safe_0x0065af40_is_0_for_a_location_in_no_area() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let module = w.module();
        let host = Safe::new(true);
        for o in [OBJECT_INVALID, c, p, module] {
            let got = is_location_safe(&mut w, o, Vec3::new(1.0, 2.0, 0.0), 0.0, Some(&host));
            assert_eq!(got, [Value::Int(5), Value::Int(0)], "{o}");
        }
        assert!(host.asked().is_empty());
    }

    /// `CCArea::IsLocationSafe` (0x0073DE70, called at 0x0065B03C) for the location's position, its answer pushed (0x0065B06F).
    #[test]
    fn is_location_safe_0x0065af40_answers_the_areas_test_at_the_position() {
        let (mut w, area) = world();
        let at = Vec3::new(3.0, 4.0, 1.5);
        for safe in [true, false] {
            let host = Safe::new(safe);
            let got = is_location_safe(&mut w, area, at, 0.0, Some(&host));
            assert_eq!(got, [Value::Int(5), Value::Int(safe.into())]);
            let asked = host.asked();
            assert_eq!(asked.len(), 1);
            assert_eq!(asked[0].0, at);
        }
    }

    /// `SetRadius(0.5, -1)` at 0x0065B011 (the float at 0x00AE7104): the probe's half 0.5, and no mover excepted.
    #[test]
    fn is_location_safe_0x0065af40_asks_with_the_radius_0_5_and_no_mover() {
        let (mut w, area) = world();
        let host = Safe::new(true);
        is_location_safe(&mut w, area, Vec3::new(1.0, 1.0, 0.0), 0.0, Some(&host));
        let (_, half, mover, _, _) = host.asked()[0];
        assert_eq!(half, LOCATION_SAFE_RADIUS);
        assert!(!mover);
    }

    /// Only x, y and z are copied (0x0065B01A..0x0065B038): the location's facing changes neither the point asked nor the answer.
    #[test]
    fn is_location_safe_0x0065af40_ignores_the_facing() {
        let (mut w, area) = world();
        let at = Vec3::new(2.0, 7.0, 0.0);
        let host = Safe::new(false);
        for facing in [0.0, 90.0, -135.0] {
            let got = is_location_safe(&mut w, area, at, facing, Some(&host));
            assert_eq!(got, [Value::Int(5), Value::Int(0)], "{facing}");
        }
        assert!(host.asked().iter().all(|a| a.0 == at));
    }

    /// creatureCheck 0 (`PUSH 0x0` at 0x0065B01C): no creature discs, only the controllers for the ray. With no grid, a creature
    /// standing near but off the ray leaves the point safe, and one whose controller the ray crosses makes it unsafe.
    #[test]
    fn is_location_safe_0x0065af40_tests_controllers_on_the_ray_not_creatures_near() {
        let (mut w, area) = world();
        creature(&mut w, area, 0, Vec3::new(5.0, 5.0, 0.0));
        let host = Safe::new(true);
        is_location_safe(&mut w, area, Vec3::new(5.4, 4.6, 0.0), 0.0, Some(&host));
        let (_, _, _, discs, others) = host.asked()[0];
        assert_eq!(discs, 0);
        assert!(others > 0);
        let on_ray = is_location_safe(&mut w, area, Vec3::new(5.4, 5.4, 0.0), 0.0, None);
        let near = is_location_safe(&mut w, area, Vec3::new(5.4, 4.6, 0.0), 0.0, None);
        assert_eq!(on_ray, [Value::Int(5), Value::Int(0)]);
        assert_eq!(near, [Value::Int(5), Value::Int(1)]);
    }

    /// 0x0065AF88 and 0x0065B06F: one location popped and one int pushed, the stack below left alone; a non-location on top
    /// fails the pop and the call with it (0x0065AF91).
    #[test]
    fn is_location_safe_0x0065af40_pops_one_location_and_pushes_one_int() {
        let (mut w, area) = world();
        assert_eq!(
            is_location_safe(&mut w, area, Vec3::new(1.0, 1.0, 0.0), 0.0, None),
            [Value::Int(5), Value::Int(1)]
        );
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(Value::Object(area)),
            Op::Action {
                command: IS_LOCATION_SAFE,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }

    /// `CHECKLINEOFSIGHTOBJECT` (0x00668DB0): a source that is in no area (`CCObject::Area` null) is not tried for sight, the
    /// answer staying false (0x00668F0B pushes it).
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_a_source_in_no_area() {
        let (mut w, area) = crate::test_support::world();
        let a = w.add(ObjectType::Creature, "a", "a", area, Vec3::ZERO);
        let b = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(1.0, 0.0, 0.0));
        w.get_mut(a).unwrap().area = OBJECT_INVALID;
        w.get_mut(b).unwrap().area = OBJECT_INVALID;
        let out = crate::test_support::call(
            &mut w,
            a,
            CHECK_LINE_OF_SIGHT_OBJECT,
            &[Value::Object(a), Value::Object(b)],
        );
        assert_eq!(out, vec![Value::Int(0)]);
    }

    /// CheckLineOfSightObject with `pushed` on the stack (the last on top, popped first: the source) run by the hero over
    /// `host`: the stack it leaves, or None where the call fails.
    fn check_line_of_sight_object(w: &mut World, pushed: &[Value], host: Option<&dyn Data>) -> Option<Vec<Value>> {
        let mut ops: Vec<Op> = pushed.iter().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: CHECK_LINE_OF_SIGHT_OBJECT,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = host;
        machine.run(&script, &mut f).ok()?;
        Some(machine.stack().to_vec())
    }

    /// 0x00668EF7: two objects in one area answer the level's line of sight, 1 clear and 0 blocked.
    #[test]
    fn check_line_of_sight_object_0x00668db0_answers_the_levels_sight() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(4.0, 0.0, 0.0));
        for (clear, want) in [(true, 1), (false, 0)] {
            let host = Sight::new(clear);
            let out = check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
            assert_eq!(out, Some(vec![Value::Int(want)]), "{clear}");
            assert_eq!(host.rays.borrow().len(), 1);
        }
    }

    /// 0x00668E87..0x00668EF7: the ray runs from the source (popped first) to the target, each position's z raised by
    /// `EYE_HEIGHT` (the float at 0x00B0F264), x and y as they are.
    #[test]
    fn check_line_of_sight_object_0x00668db0_casts_from_the_source_raised_to_the_eyes() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 0.5));
        let b = creature(&mut w, area, 0, Vec3::new(3.0, 4.0, -1.0));
        let host = Sight::new(true);
        check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
        let eye = crate::game::combat::perception::EYE_HEIGHT;
        assert_eq!(
            *host.rays.borrow(),
            [(Vec3::new(1.0, 2.0, 0.5 + eye), Vec3::new(3.0, 4.0, -1.0 + eye))]
        );
    }

    /// 0x00668EA8..0x00668EB0: a target whose area id is not the source's area is FALSE, no ray cast.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_across_areas() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "o", "o", w.module(), Vec3::ZERO);
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, other, 0, Vec3::new(1.0, 0.0, 0.0));
        let host = Sight::new(true);
        let out = check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
        assert_eq!(out, Some(vec![Value::Int(0)]));
        let out = check_line_of_sight_object(&mut w, &[Value::Object(a), Value::Object(b)], Some(&host));
        assert_eq!(out, Some(vec![Value::Int(0)]));
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668E3A and 0x00668E53: an id naming no object, as source or target, is FALSE, no ray cast.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_an_object_not_there() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for gone in [a + 1000, OBJECT_INVALID] {
            for pair in [[gone, a], [a, gone]] {
                let out =
                    check_line_of_sight_object(&mut w, &[Value::Object(pair[1]), Value::Object(pair[0])], Some(&host));
                assert_eq!(out, Some(vec![Value::Int(0)]), "{pair:?}");
            }
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668E4B and 0x00668E64: an area, the module or the party is found but its slot 0x18 (AsCCObject) is null:
    /// FALSE as source or target, no ray cast, though an area in the module's area would otherwise share it.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_an_area_the_module_or_the_party() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for x in [area, w.module(), w.party()] {
            for pair in [[x, a], [a, x]] {
                let out =
                    check_line_of_sight_object(&mut w, &[Value::Object(pair[1]), Value::Object(pair[0])], Some(&host));
                assert_eq!(out, Some(vec![Value::Int(0)]), "{pair:?}");
            }
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668E75 and 0x00668ECB: a source whose area id names nothing or an object that is no area has no area
    /// (`CCObject::Area` null): FALSE, no ray cast, even with the target's area id the same.
    #[test]
    fn check_line_of_sight_object_0x00668db0_is_false_for_a_source_whose_area_is_no_area() {
        let (mut w, area) = world();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        for id in [other + 1000, other] {
            let a = creature(&mut w, area, 0, Vec3::ZERO);
            let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
            w.get_mut(a).unwrap().area = id;
            w.get_mut(b).unwrap().area = id;
            let out = check_line_of_sight_object(&mut w, &[Value::Object(b), Value::Object(a)], Some(&host));
            assert_eq!(out, Some(vec![Value::Int(0)]), "area id {id}");
        }
        assert!(host.rays.borrow().is_empty());
    }

    /// 0x00668F11: one int pushed, the stack below kept.
    #[test]
    fn check_line_of_sight_object_0x00668db0_pushes_one_int() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        let host = Sight::new(true);
        let out = check_line_of_sight_object(
            &mut w,
            &[Value::Int(7), Value::Object(b), Value::Object(a)],
            Some(&host),
        );
        assert_eq!(out, Some(vec![Value::Int(7), Value::Int(1)]));
    }

    /// 0x00668DF2 and 0x00668E12: a non-object, first or second, fails the call, no ray cast.
    #[test]
    fn check_line_of_sight_object_0x00668db0_a_non_object_fails() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let host = Sight::new(true);
        assert_eq!(
            check_line_of_sight_object(&mut w, &[Value::Object(a), Value::Int(1)], Some(&host)),
            None
        );
        assert_eq!(
            check_line_of_sight_object(&mut w, &[Value::Int(1), Value::Object(a)], Some(&host)),
            None
        );
        assert!(host.rays.borrow().is_empty());
    }

    /// A host whose `CCArea::LineOfSight` (0x0067C3F0) answers `clear` and keeps the rays it was asked.
    struct Sight {
        clear: bool,
        rays: std::cell::RefCell<Vec<(Vec3, Vec3)>>,
    }

    impl Sight {
        fn new(clear: bool) -> Self {
            Self {
                clear,
                rays: Default::default(),
            }
        }
    }

    impl Data for Sight {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn line_of_sight(&self, from: Vec3, to: Vec3) -> Option<bool> {
            self.rays.borrow_mut().push((from, to));
            Some(self.clear)
        }
    }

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
        w.model_levels.insert(c, super::VFX_INSTANT_LAST_MODEL_LEVEL + 1);
        Functions::new(&mut w).anim_event_vfx_instant(c, "5");
        assert!(w.instant_visuals.is_empty());
        w.model_levels.insert(c, super::VFX_INSTANT_LAST_MODEL_LEVEL);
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

    // `CCObject::QueueJumpToLocation` (0x0073D080): a JumpToLocation built from its arguments, queued through
    // `QueueNewCommand` (0x0073D000) with player 0 and override -1.

    use crate::game::commands::queue::{ADD_HARD_CLEAR, TABLE_COMMANDS};
    use crate::game::commands::{CommandData, JUMP_TO_LOCATION, PLAYER_COMMAND_ADDED, WAIT};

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

    /// Fixture: the animation SetObjectActive is given.
    const DEACTIVATE_ANIMATION: i32 = 600;

    /// SetObjectActive(o, FALSE, animation) that plays its animation makes the object non-interactive through
    /// `CCObject::SetObjectInteractive(0)` (0x0069BA70, from 0x00661AA8), the whole function: with the byte clear no slot 0x94
    /// answers yes, so the object's interactive marker (its innate type 2 effects) is ended (`RemoveInnateType2Effects`
    /// 0x0069B830) and no script or player sees it on an object that is going away.
    #[test]
    fn set_object_active_0x006618b0_an_animated_deactivation_ends_the_interactive_marker() {
        use crate::scripting::commands::SET_OBJECT_ACTIVE;
        const MARKER: i32 = crate::game::combat::INTERACTIVE_EFFECT_TYPE;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().effects = vec![crate::game::effects::EffectData {
            id: 1,
            kind: MARKER,
            duration_type: crate::game::effects::DURATION_INNATE,
            ..Default::default()
        }]
        .into();
        let args = [
            Value::Object(c),
            Value::Int(0),
            Value::Int(DEACTIVATE_ANIMATION),
            Value::Int(0),
        ];
        crate::test_support::call(&mut w, c, SET_OBJECT_ACTIVE, &args);
        let o = w.get(c).unwrap();
        assert!(o.deactivating, "the animation plays");
        assert_eq!(o.state["interactive"], 0);
        assert!(
            o.effects.iter().all(|e| e.kind != MARKER || e.invalid),
            "the marker ended"
        );
    }

    /// SetObjectActive(c, FALSE, animation) (0x006618B0) on an active creature holding `effects`: it reads
    /// `GetTopEffectAnimationPriority` (0x0079F270, at 0x00661977) and plays the animation only with that at or below 0
    /// (0x00661AA0). Whether it played it: a PlayAnimation queued and the creature still active, deactivating.
    fn deactivation_animated(effects: Vec<crate::game::effects::EffectData>) -> bool {
        use crate::game::commands::PLAY_ANIMATION;
        use crate::scripting::commands::SET_OBJECT_ACTIVE;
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
            crate::scripting::commands::DEPRECATED_GET_MAX_HEALTH,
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

    /// `ScriptCommand::SetObjectProperty` (0x0066BE50), case 0x14F: an area of effect (slot 0x0C) takes the int whole at
    /// +0x4DC (0x0066C109); a creature, which has no such slot, is given nothing and the script goes on.
    #[test]
    fn set_object_property_0x0066be50_aoe_flags_keeps_the_int_whole() {
        use crate::scripting::commands::SET_AOE_FLAGS;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "e", "e", area, Vec3::ZERO);
        w.get_mut(aoe).unwrap().aoe = Some(AoeData::default());
        crate::test_support::call(&mut w, c, SET_AOE_FLAGS, &[Value::Object(aoe), Value::Int(0x1234)]);
        assert_eq!(w.get(aoe).unwrap().aoe.as_ref().unwrap().flags, 0x1234);
        assert!(crate::test_support::call(&mut w, c, SET_AOE_FLAGS, &[Value::Object(c), Value::Int(3)]).is_empty());
        assert!(w.get(c).unwrap().aoe.is_none());
    }

    /// `UT_GetNearestObjectByTag(oReference, sTag, bIncludeSelf)` run by the hero; the one object it pushes.
    fn nearest_by_tag(w: &mut World, from: u32, tag: &str, include_self: i32) -> Value {
        let hero = w.hero();
        let pushed = crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::UT_GET_NEAREST_OBJECT_BY_TAG,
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
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::game::Data;
    use crate::world::objects::placeables::placeable_update_turn;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    use crate::scripting::commands::{
        GET_ANGLE_BETWEEN_OBJECTS, GET_FACING, GET_LOCATION, GET_ORIENTATION, SET_FACING, SET_FACING_POSITION,
        SET_LOCATION, SET_OBJECT_ACTIVE, SET_ORIENTATION,
    };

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

/// `ScriptCommand::SETLOCATIONAREA` (0x00651000): the location popped, then the object; the object's id stored at the
/// location's +0x20 (0x00651046) and the location pushed back (0x00651055).
#[cfg(test)]
mod set_location_area_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::{
        GET_AREA_FROM_LOCATION, GET_FACING_FROM_LOCATION, GET_ORIENTATION_FROM_LOCATION, GET_POSITION_FROM_LOCATION,
        LOCATION, SET_LOCATION_AREA,
    };
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// `read(SetLocationArea(Location(area, at, facing), to))` as a script runs it, or `read(Location(area, at, facing))`
    /// with no `to`: the stack it leaves.
    fn run(w: &mut World, area: u32, at: Vec3, facing: f32, to: Option<u32>, read: u16) -> Vec<Value> {
        let mut ops = Vec::new();
        if let Some(to) = to {
            ops.push(Op::Const(Value::Object(to)));
        }
        ops.push(Op::Const(Value::Float(facing)));
        ops.extend(at.to_array().map(|c| Op::Const(Value::Float(c))));
        ops.push(Op::Const(Value::Object(area)));
        ops.push(Op::Action {
            command: LOCATION,
            args: 3,
        });
        if to.is_some() {
            ops.push(Op::Action {
                command: SET_LOCATION_AREA,
                args: 2,
            });
        }
        ops.push(Op::Action { command: read, args: 1 });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine.run(&script, &mut Functions::new(w)).unwrap();
        machine.stack().to_vec()
    }

    /// 0x00651046: the location comes back in the area of the object popped after it.
    #[test]
    fn set_location_area_0x00651000_puts_the_location_in_the_object_given() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let got = run(
            &mut w,
            area,
            Vec3::new(1.0, 2.0, 3.0),
            45.0,
            Some(other),
            GET_AREA_FROM_LOCATION,
        );
        assert_eq!(got, [Value::Object(other)]);
    }

    /// 0x00651046 writes +0x20 alone: the position, the orientation and the facing are the location's as given.
    #[test]
    fn set_location_area_0x00651000_keeps_position_orientation_and_facing() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        let at = Vec3::new(4.0, -5.0, 6.5);
        for read in [
            GET_POSITION_FROM_LOCATION,
            GET_ORIENTATION_FROM_LOCATION,
            GET_FACING_FROM_LOCATION,
        ] {
            let before = run(&mut w, area, at, 30.0, None, read);
            let after = run(&mut w, area, at, 30.0, Some(other), read);
            assert_eq!(after, before, "command {read}");
        }
    }

    /// 0x00651042-0x00651046: the id is stored with no lookup, so one that is no area, or OBJECT_INVALID, is kept as given.
    #[test]
    fn set_location_area_0x00651000_stores_the_id_unchecked() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for to in [c, OBJECT_INVALID, 0x7777] {
            let got = run(&mut w, area, Vec3::ZERO, 0.0, Some(to), GET_AREA_FROM_LOCATION);
            assert_eq!(got, [Value::Object(to)], "{to:#x}");
        }
    }

    /// 0x0065101E: a first argument that is not a location fails the call (0xFFFFFD81).
    #[test]
    fn set_location_area_0x00651000_fails_on_a_non_location() {
        let (mut w, area) = world();
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Object(area)),
                Op::Const(Value::Int(1)),
                Op::Action {
                    command: SET_LOCATION_AREA,
                    args: 2,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }
}

/// `ScriptCommand::SETLOCATIONPOSITION` (0x0065B580): the location popped (0x0065B5AD), then the vector (0x0065B5CD);
/// the vector copied over the location's position (0x0065B5DA..0x0065B5DF) and the location pushed back (0x0065B5EF).
#[cfg(test)]
mod set_location_position_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::SET_LOCATION_POSITION;
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call_counted, world};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 0.6, 0.8)),
        }
    }

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    /// SetLocationPosition(l, v) run by the hero: the location it pushes.
    fn set_location_position(w: &mut World, l: Location, v: Vec3) -> Location {
        let hero = w.hero();
        let l = handle(w, l);
        // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
        let cells = [l, Value::Float(v.z), Value::Float(v.y), Value::Float(v.x)];
        let out = call_counted(w, hero, SET_LOCATION_POSITION, &cells, 2);
        match &out[..] {
            [
                Value::Engine(Engine {
                    kind: LOCATION_KIND,
                    id,
                }),
            ] => match w.engine(*id) {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("handle {id} holds no location"),
            },
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B5DA..0x0065B5DF: the position is the vector as given, with no normalizing or snapping, whatever it was.
    #[test]
    fn set_location_position_0x0065b580_takes_the_vector_as_given() {
        let (mut w, area) = world();
        for v in [Vec3::new(10.5, -20.25, 7.0), Vec3::ZERO, Vec3::new(-1e6, 1e-6, -3.5)] {
            let l = set_location_position(&mut w, given(area), v);
            assert_eq!(l.position, v, "{v:?}");
        }
    }

    /// The copy writes the position alone (offsets 0..0xC) before the push at 0x0065B5EF: the area, the facing and the
    /// orientation come back as given, an area that is none or no object's too.
    #[test]
    fn set_location_position_0x0065b580_keeps_area_facing_and_orientation() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "other", "other", OBJECT_INVALID, Vec3::ZERO);
        for l in [given(area), given(other), given(OBJECT_INVALID), Location::empty()] {
            let v = Vec3::new(4.0, 5.0, 6.0);
            let got = set_location_position(&mut w, l, v);
            assert_eq!(got, Location { position: v, ..l });
        }
    }

    /// SetLocationPosition over the cells given (the first popped first), above an int 5; the stack left, none where the
    /// call fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: SET_LOCATION_POSITION,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065B5AD then 0x0065B5CD: the location is popped first, then the vector, and one location is pushed with the
    /// stack below left alone (0x0065B5EF).
    #[test]
    fn set_location_position_0x0065b580_pops_the_location_then_the_vector() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = |x: f32| Value::Float(x);
        let stack = over(&mut w, vec![l, f(3.0), f(2.0), f(9.0)]).unwrap();
        match &stack[..] {
            [
                Value::Int(5),
                Value::Engine(Engine {
                    kind: LOCATION_KIND,
                    id,
                }),
            ] => match w.engine(*id) {
                Some(EngineData::Location(got)) => assert_eq!(got.position, Vec3::new(9.0, 2.0, 3.0)),
                _ => panic!("handle {id} holds no location"),
            },
            s => panic!("{s:?}"),
        }
    }

    /// 0x0065B5B4: a top of the stack that is no location fails the location's pop and the call with it, the vector
    /// where the location belongs too.
    #[test]
    fn set_location_position_0x0065b580_fails_without_a_location_on_top() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = |x: f32| Value::Float(x);
        assert!(over(&mut w, vec![f(3.0), f(2.0), f(9.0), l]).is_none());
        assert!(over(&mut w, vec![Value::Int(1), f(3.0), f(2.0), f(9.0)]).is_none());
    }

    /// 0x0065B5D4: a vector's pop that fails fails the call, whichever of its cells is no float.
    #[test]
    fn set_location_position_0x0065b580_fails_without_a_vector_under_the_location() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = |x: f32| Value::Float(x);
        assert!(over(&mut w, vec![l.clone(), Value::Int(1), f(2.0), f(9.0)]).is_none());
        assert!(over(&mut w, vec![l.clone(), f(3.0), f(2.0), Value::Int(9)]).is_none());
        assert!(over(&mut w, vec![l]).is_none());
    }

    /// The location pushed is a copy (0x0065B5EF pushes the popped copy): the handle given still holds the old position.
    #[test]
    fn set_location_position_0x0065b580_leaves_the_location_given_unchanged() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = handle(&mut w, given(area));
        let cells = [l.clone(), Value::Float(70.0), Value::Float(60.0), Value::Float(50.0)];
        call_counted(&mut w, hero, SET_LOCATION_POSITION, &cells, 2);
        let Value::Engine(Engine { id, .. }) = l else {
            unreachable!()
        };
        match w.engine(id) {
            Some(EngineData::Location(old)) => assert_eq!(*old, given(area)),
            _ => panic!("handle {id} holds no location"),
        }
    }
}

/// `ScriptCommand::SETLOCATIONFACING` (0x0065B6F0): the location popped (0x0065B70F), then the float (0x0065B72F); the
/// orientation (+0x10) made `Vector3::FromAngle(a)` with its y times -1 (0x0065B74E) and the location pushed back (0x0065B775).
#[cfg(test)]
mod set_location_facing_tests {
    use super::{SET_LOCATION_FACING_Y_SCALE, set_location_facing};
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_ORIENTATION_FROM_LOCATION, SET_LOCATION_FACING};
    use crate::scripting::value::Engine;
    use crate::test_support::{call, world};
    use crate::world::state::engine_structures::EngineData;
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::{OBJECT_INVALID, Value},
        },
        world::World,
    };
    use std::sync::Arc;

    fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 0.6, 0.8)),
        }
    }

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    fn held(w: &World, v: &Value) -> Location {
        match *v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id,
            }) => match w.engine(id) {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("handle {id} holds no location"),
            },
            ref other => panic!("not a location: {other:?}"),
        }
    }

    /// 0x0065B745 then 0x0065B74E: the orientation is `FromAngle(a)` (its x as it is) with its y times
    /// [`SET_LOCATION_FACING_Y_SCALE`], (-sin a, -cos a, 0): script facing 0 is south, 90 west, 180 north, 270 east.
    #[test]
    fn set_location_facing_0x0065b6f0_is_from_angle_with_its_y_mirrored() {
        for a in [0.0f32, 37.5, 90.0, 180.0, 270.0, -45.0, 400.0] {
            let v = set_location_facing(given(7), a).vector();
            let e = Vec3::from_angle(a);
            assert_eq!(v.x, e.x, "{a}");
            assert_eq!(v.y, e.y * SET_LOCATION_FACING_Y_SCALE, "{a}");
        }
        // FromAngle's factor (the double at 0x00AF14C0) is a little under pi / 180: a quarter turn's cosine is 1.2e-6, not 0.
        let near = |v: Vec3, x: f32, y: f32| (v.x - x).abs() < 1e-5 && (v.y - y).abs() < 1e-5;
        assert!(near(set_location_facing(given(7), 0.0).vector(), 0.0, -1.0));
        assert!(near(set_location_facing(given(7), 90.0).vector(), -1.0, 0.0));
        assert!(near(set_location_facing(given(7), 180.0).vector(), 0.0, 1.0));
        assert!(near(set_location_facing(given(7), 270.0).vector(), 1.0, 0.0));
    }

    /// FromAngle's z is 0 (0x004EAE76) and the 16 bytes at +0x10 are written whole (0x0065B764): a tilted orientation, and
    /// the empty one of the default location, come back flat and unit.
    #[test]
    fn set_location_facing_0x0065b6f0_drops_the_orientations_z() {
        for l in [given(7), Location::empty()] {
            let v = set_location_facing(l, 37.5).vector();
            assert_eq!(v.z, 0.0);
            assert!((v.x * v.x + v.y * v.y - 1.0).abs() < 1e-6, "{v:?}");
        }
    }

    /// Only +0x10 is written before the push: the position and the area are the location's as given.
    #[test]
    fn set_location_facing_0x0065b6f0_keeps_position_and_area() {
        for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
            let got = set_location_facing(l, 120.0);
            assert_eq!(got.position, l.position);
            assert_eq!(got.area, l.area);
        }
    }

    /// Through the script: GetOrientationFromLocation (0x0065B7B0, the vector raw) reads the vector the handler stored.
    #[test]
    fn set_location_facing_0x0065b6f0_is_read_back_by_get_orientation_from_location() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = handle(&mut w, given(area));
        let out = call(&mut w, hero, SET_LOCATION_FACING, &[l, Value::Float(37.5)]);
        let v = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
        let e = set_location_facing(given(area), 37.5).vector();
        assert_eq!(v, [Value::Float(e.x), Value::Float(e.y), Value::Float(e.z)]);
        // GetFacingFromLocation (0x0065B630) mirrors the y back: the script facing given.
        let facing = crate::game::commands::get_facing_from_location(&held(&w, &out[0]));
        assert!((facing - 37.5).abs() < 1e-4, "{facing}");
    }

    /// SetLocationFacing over the cells given (the first popped first), above an int 5; the stack left, none where it fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: SET_LOCATION_FACING,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065B70F then 0x0065B72F: the location first, then the float, one location pushed and the stack below kept; the
    /// float on top fails the location's pop (0x0065B716), an int where the float is fails its pop (0x0065B736).
    #[test]
    fn set_location_facing_0x0065b6f0_pops_the_location_then_the_float() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let stack = over(&mut w, vec![l.clone(), Value::Float(90.0)]).unwrap();
        match &stack[..] {
            [Value::Int(5), got] => assert_eq!(held(&w, got), set_location_facing(given(area), 90.0)),
            s => panic!("{s:?}"),
        }
        assert!(over(&mut w, vec![Value::Float(90.0), l.clone()]).is_none());
        assert!(over(&mut w, vec![l, Value::Int(90)]).is_none());
    }
}

/// `ScriptCommand::GETORIENTATIONFROMLOCATION` (0x0065B7B0): the location popped (0x0065B7DD) and its orientation vector
/// (+0x10..+0x18) pushed as it is held (StackPushVector at 0x0065B820).
#[cfg(test)]
mod get_orientation_from_location_tests {
    use super::set_location_facing;
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::GET_ORIENTATION_FROM_LOCATION;
    use crate::scripting::value::Engine;
    use crate::test_support::{call, world};
    use crate::world::state::engine_structures::EngineData;
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        },
        world::World,
    };
    use std::sync::Arc;

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    /// GetOrientationFromLocation(l) run by the hero: the three floats it pushes.
    fn read(w: &mut World, l: Location) -> Vec<Value> {
        let hero = w.hero();
        let l = handle(w, l);
        call(w, hero, GET_ORIENTATION_FROM_LOCATION, &[l])
    }

    fn floats(v: Vec3) -> [Value; 3] {
        [Value::Float(v.x), Value::Float(v.y), Value::Float(v.z)]
    }

    /// 0x0065B7F6..0x0065B812: the vector as held, neither normalized nor flattened: a tilted one keeps its z, a long one
    /// its length, and SetLocationFacing's (-sin a, -cos a, 0) comes back bit for bit.
    #[test]
    fn get_orientation_from_location_0x0065b7b0_gives_the_vector_as_held() {
        let (mut w, area) = world();
        for v in [
            Vec3::new(0.0, 0.6, 0.8),
            Vec3::new(3.0, -4.0, 12.0),
            Vec3::new(0.0, 0.0, 1.0),
        ] {
            let l = Location {
                area,
                position: Vec3::new(1.0, 2.0, 3.0),
                ..Location::default()
            }
            .with_vector(v);
            assert_eq!(read(&mut w, l), floats(v), "{v:?}");
        }
        let faced = set_location_facing(Location::empty(), 37.5);
        let held = faced.orientation.expect("SetLocationFacing keeps its vector");
        assert_eq!(read(&mut w, faced), floats(held));
    }

    /// No Normalize between the copy and the push: the default location's empty orientation is (0, 0, 0), not (1, 0, 0).
    #[test]
    fn get_orientation_from_location_0x0065b7b0_gives_the_empty_vector_as_zero() {
        let (mut w, _) = world();
        assert_eq!(read(&mut w, Location::empty()), floats(Vec3::ZERO));
    }

    /// GetOrientationFromLocation over the cells given (the first popped first), above an int 5; the stack left, none
    /// where the call fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: GET_ORIENTATION_FROM_LOCATION,
            args: 1,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065B7DD then 0x0065B820: one location popped, three floats x, y, z pushed, the stack below kept; a value that is
    /// not a location fails the pop and the call (0x0065B7E4).
    #[test]
    fn get_orientation_from_location_0x0065b7b0_pops_a_location_and_pushes_a_vector() {
        let (mut w, area) = world();
        let v = Vec3::new(0.25, -0.5, 0.75);
        let l = Location {
            area,
            ..Location::default()
        }
        .with_vector(v);
        let l = handle(&mut w, l);
        let stack = over(&mut w, vec![l]).unwrap();
        let mut want = vec![Value::Int(5)];
        want.extend(floats(v));
        assert_eq!(stack, want);
        assert!(over(&mut w, vec![Value::Float(1.0)]).is_none());
        assert!(over(&mut w, vec![Value::Object(area)]).is_none());
    }
}

/// `ScriptCommand::SETLOCATIONORIENTATION` (0x0065B860): the location popped (0x0065B88D), then the vector (0x0065B8AD); the
/// vector made unit (`Vector3::Normalized`, 0x0065B8C0) stored as the orientation (0x0065B8D1) and the location pushed back.
#[cfg(test)]
mod set_location_orientation_tests {
    use super::set_location_orientation;
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_ORIENTATION_FROM_LOCATION, SET_LOCATION_ORIENTATION};
    use crate::scripting::value::Engine;
    use crate::test_support::{call, call_counted, world};
    use crate::world::state::engine_structures::EngineData;
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::{OBJECT_INVALID, Value},
        },
        world::World,
    };
    use std::sync::Arc;

    fn given(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: None,
        }
    }

    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    fn held(w: &World, v: &Value) -> Location {
        match *v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id,
            }) => match w.engine(id) {
                Some(EngineData::Location(l)) => *l,
                _ => panic!("handle {id} holds no location"),
            },
            ref other => panic!("not a location: {other:?}"),
        }
    }

    /// 0x0065B8C0..0x0065B8D1: the orientation is `Vector3::Normalized` of the vector, bit for bit: a z kept, the length
    /// not, a flat vector stored as its own unit vector.
    #[test]
    fn set_location_orientation_0x0065b860_stores_the_vector_normalized() {
        for v in [
            Vec3::new(0.0, 3.0, 4.0),
            Vec3::new(2.0, -1.0, 0.0),
            Vec3::new(-7.0, 0.5, 2.0),
            Vec3::new(0.0, 0.0, 5.0),
        ] {
            let got = set_location_orientation(given(7), v).vector();
            assert_eq!(got, v.normalized(), "{v:?}");
            assert!((got.length_squared() - 1.0).abs() < 1e-6, "{v:?}");
        }
        let tilted = set_location_orientation(given(7), Vec3::new(0.0, 3.0, 4.0)).vector();
        assert_eq!(tilted, Vec3::new(0.0, 0.6, 0.8));
    }

    /// Normalized's guard (0x00451A64): a squared length of 1e-6 or less, (0, 0, 0) too, is stored as (1, 0, 0); one just
    /// above is scaled.
    #[test]
    fn set_location_orientation_0x0065b860_stores_a_tiny_vector_as_east() {
        for v in [Vec3::ZERO, Vec3::new(0.0005, 0.0005, 0.0), Vec3::new(0.0, 0.0, -0.0009)] {
            assert_eq!(set_location_orientation(given(7), v).vector(), Vec3::X, "{v:?}");
        }
        let above = Vec3::new(0.0, 0.002, 0.0);
        assert_eq!(set_location_orientation(given(7), above).vector(), above.normalized());
        assert_ne!(above.normalized(), Vec3::X);
    }

    /// Only +0x10 is written (0x0065B8D1) before the push: the position and the area are the location's as given.
    #[test]
    fn set_location_orientation_0x0065b860_keeps_position_and_area() {
        for l in [given(7), given(OBJECT_INVALID), Location::empty()] {
            let got = set_location_orientation(l, Vec3::new(1.0, 1.0, 1.0));
            assert_eq!((got.position, got.area), (l.position, l.area));
        }
    }

    /// Through the script: GetOrientationFromLocation (0x0065B7B0) reads back the unit vector stored.
    #[test]
    fn set_location_orientation_0x0065b860_is_read_back_by_get_orientation_from_location() {
        let (mut w, area) = world();
        let hero = w.hero();
        let l = handle(&mut w, given(area));
        let v = Vec3::new(-7.0, 0.5, 2.0);
        // The vector's cells, z on top (`pop_vector` takes z, y, x in turn).
        let cells = [l, Value::Float(v.z), Value::Float(v.y), Value::Float(v.x)];
        let out = call_counted(&mut w, hero, SET_LOCATION_ORIENTATION, &cells, 2);
        let read = call(&mut w, hero, GET_ORIENTATION_FROM_LOCATION, &[out[0].clone()]);
        let e = v.normalized();
        assert_eq!(read, [Value::Float(e.x), Value::Float(e.y), Value::Float(e.z)]);
    }

    /// SetLocationOrientation over the cells given (the first popped first), above an int 5; the stack left, none where it
    /// fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: SET_LOCATION_ORIENTATION,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// A pop that fails ends the command with nothing pushed (0x0065B896): the vector on top fails the location's pop
    /// (0x0065B894), an int or an object among the vector's cells fails its pop (0x0065B8B4).
    #[test]
    fn set_location_orientation_0x0065b860_fails_on_a_pop_that_fails() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = Value::Float;
        assert!(over(&mut w, vec![f(0.0), f(4.0), f(3.0), l.clone()]).is_none());
        assert!(over(&mut w, vec![l.clone(), Value::Int(0), f(4.0), f(3.0)]).is_none());
        assert!(over(&mut w, vec![l, f(4.0), f(3.0), Value::Object(area)]).is_none());
    }

    /// 0x0065B88D then 0x0065B8AD: the location first, then the vector, one location pushed (0x0065B8E5) and the stack
    /// below kept.
    #[test]
    fn set_location_orientation_0x0065b860_pops_the_location_then_the_vector() {
        let (mut w, area) = world();
        let l = handle(&mut w, given(area));
        let f = Value::Float;
        let stack = over(&mut w, vec![l, f(0.0), f(4.0), f(3.0)]).unwrap();
        match &stack[..] {
            [Value::Int(5), got] => {
                let got = held(&w, got);
                assert_eq!(got.vector(), Vec3::new(3.0, 4.0, 0.0).normalized());
                assert_eq!(got.position, given(area).position);
            }
            s => panic!("{s:?}"),
        }
    }
}

/// `ScriptCommand::ISHOSTILE` (0x0065BA20): two objects popped, `ForScript_IsObjectHostile(first, second)` (0x0064BB40: both
/// as creatures, then `IsCreatureHostile` 0x0064B900) pushed as an int.
#[cfg(test)]
mod is_object_hostile_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::{IS_OBJECT_HOSTILE, SET_REACTION_OVERRIDE};
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn hostile(w: &mut World, a: u32, b: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_OBJECT_HOSTILE, &[Value::Object(a), Value::Object(b)])
    }

    fn set_override(w: &mut World, c: u32, v: i32) {
        let hero = w.hero();
        call(w, hero, SET_REACTION_OVERRIDE, &[Value::Object(c), Value::Int(v)]);
    }

    /// 0x0064B966..0x0064B980: with no override, the groups' table, either way round.
    #[test]
    fn is_object_hostile_0x0065ba20_answers_the_groups_hostility() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(0)]);
        assert_eq!(hostile(&mut w, b, a), [Value::Int(0)]);
        w.set_hostile(5, 6, true);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(1)]);
        assert_eq!(hostile(&mut w, b, a), [Value::Int(1)]);
    }

    /// The same group is never hostile, overrides or not: `CMP ESI, EDI` at 0x0064B948 sends it to the table, which
    /// holds no group hostile to itself.
    #[test]
    fn is_object_hostile_0x0065ba20_is_0_within_one_group_even_overridden() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let c = creature(&mut w, area, 5, Vec3::ZERO);
        assert_eq!(hostile(&mut w, a, c), [Value::Int(0)]);
        set_override(&mut w, a, 1);
        set_override(&mut w, c, 1);
        assert_eq!(
            hostile(&mut w, a, c),
            [Value::Int(0)],
            "one group: the table, not the override"
        );
    }

    /// `GetCreatureById` (0x005D58C0) null on either side, tested at 0x0064B90C and 0x0064B914: 0 for no object, a
    /// placeable, an area or the module, even against a creature of a hostile group.
    #[test]
    fn is_object_hostile_0x0065ba20_is_0_for_anything_not_a_creature() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().state.insert("group", 6);
        let module = w.module();
        for other in [p, area, module, OBJECT_INVALID, 0x7777] {
            assert_eq!(hostile(&mut w, a, other), [Value::Int(0)], "{other:#x}");
            assert_eq!(hostile(&mut w, other, a), [Value::Int(0)], "{other:#x}");
        }
    }

    /// 0x0064B938..0x0064B95F: creatures of different groups, either with an override, answer 1 only where either's
    /// override is 1; an override of 0 makes hostile groups 0, one of 1 makes friendly groups 1.
    #[test]
    fn is_object_hostile_0x0065ba20_lets_an_override_decide_between_groups() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        let friend = creature(&mut w, area, 7, Vec3::ZERO);
        set_override(&mut w, b, 0);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(0)]);
        assert_eq!(hostile(&mut w, b, a), [Value::Int(0)]);
        set_override(&mut w, a, 1);
        assert_eq!(hostile(&mut w, a, b), [Value::Int(1)], "either side's 1");
        assert_eq!(hostile(&mut w, b, a), [Value::Int(1)]);
        assert_eq!(
            hostile(&mut w, a, friend),
            [Value::Int(1)],
            "1 against a friendly group"
        );
        assert_eq!(hostile(&mut w, friend, a), [Value::Int(1)]);
    }

    /// IsObjectHostile over the cells given (the first popped first), above an int 5; the stack left, none where it fails.
    fn over(w: &mut World, cells: Vec<Value>) -> Option<Vec<Value>> {
        let mut ops = vec![Op::Const(Value::Int(5))];
        ops.extend(cells.into_iter().rev().map(Op::Const));
        ops.push(Op::Action {
            command: IS_OBJECT_HOSTILE,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x0065BA31 then 0x0065BA51: two objects popped and one int pushed above what was there; a value not an object in
    /// either place fails the call (0x0065BA38, 0x0065BA58).
    #[test]
    fn is_object_hostile_0x0065ba20_pops_two_objects_and_pushes_an_int() {
        let (mut w, area) = world();
        w.set_hostile(5, 6, true);
        let a = creature(&mut w, area, 5, Vec3::ZERO);
        let b = creature(&mut w, area, 6, Vec3::ZERO);
        let stack = over(&mut w, vec![Value::Object(a), Value::Object(b)]).unwrap();
        assert_eq!(stack, [Value::Int(5), Value::Int(1)]);
        assert!(over(&mut w, vec![Value::Int(1), Value::Object(b)]).is_none());
        assert!(over(&mut w, vec![Value::Object(a), Value::Int(1)]).is_none());
    }
}

/// `ScriptCommand::GETLOCALLOCATION` (0x00656BC0): the object's own variable table (the module's +0x260, an area's +0x394, a
/// CCObject's +0x2E0) asked for a location by name (`ForScript_GetLocalLocation` 0x00702FE0); no table, the null location.
#[cfg(test)]
mod get_local_location_tests {
    use crate::game::commands::{LOCATION as LOCATION_KIND, Location};
    use crate::math::Vec3;
    use crate::scripting::commands::{
        GET_FACING_FROM_LOCATION, GET_LOCAL_LOCATION, SET_LOCAL_LOCATION, SET_LOCATION_POSITION,
    };
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::World;
    use crate::world::state::engine_structures::EngineData;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// What GetLocalLocation(o, name) pushes.
    fn get_local_location(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_LOCATION,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// The location a pushed handle holds; None for the null location (id 0).
    fn held(w: &World, v: &Value) -> Option<Location> {
        match *v {
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id: 0,
            }) => None,
            Value::Engine(Engine {
                kind: LOCATION_KIND,
                id,
            }) => match w.engine(id) {
                Some(EngineData::Location(l)) => Some(*l),
                _ => panic!("handle {id} holds no location"),
            },
            ref other => panic!("not a location: {other:?}"),
        }
    }

    fn stored(area: u32) -> Location {
        Location {
            area,
            position: Vec3::new(1.0, 2.0, 3.0),
            facing: 30.0,
            orientation: Some(Vec3::new(0.0, 1.0, 0.0)),
        }
    }

    fn put(w: &mut World, o: u32, name: &str, l: Location) {
        w.get_mut(o).unwrap().locals.locations.insert(name.to_owned(), l);
    }

    /// 0x00656C9E..0x00656CB0, then 0x00702FE0's copy: a creature's location local comes back with its position,
    /// orientation and area.
    #[test]
    fn get_local_location_reads_back_a_creatures_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
    }

    /// 0x00656C76..0x00656C96: the module (type byte 4) and an area (type byte 3) have tables of their own, read as a
    /// CCObject's is.
    #[test]
    fn get_local_location_reads_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        put(&mut w, module, "SPOT", stored(area));
        put(&mut w, area, "SPOT", stored(module));
        let v = get_local_location(&mut w, module, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
        let v = get_local_location(&mut w, area, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(module)));
    }

    /// `ForScript_GetLocalLocation` 0x00702FE0: FindVariable finding nothing gives the default `CScriptLocation` (0x007ABD00):
    /// no area, both vectors zero, facing -90.
    #[test]
    fn get_local_location_gives_the_default_location_for_a_name_not_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let v = get_local_location(&mut w, c, "OTHER");
        let l = held(&w, &v).expect("a location, not the null one");
        assert_eq!(l, Location::empty());
        assert_eq!(l.area, OBJECT_INVALID);
    }

    /// `FindVariable(key, 5)` (0x00703005): only location variables count; an int of the same name is not one.
    #[test]
    fn get_local_location_looks_up_location_variables_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().locals.ints.insert("SPOT".to_owned(), 7);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(Location::empty()));
    }

    /// `ForScript_GetLocalLocation` (0x00702FE0) answers a new location (operator_new at 0x00703011) that the stored one is
    /// copied into (0x00703021..0x00703049): a script moving the location it read (SetLocationPosition) leaves the local as
    /// it was, and the next read gives the stored location again.
    #[test]
    fn get_local_location_0x00702fe0_answers_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let read = get_local_location(&mut w, c, "SPOT");
        let hero = w.hero();
        let moved = call_counted(
            &mut w,
            hero,
            SET_LOCATION_POSITION,
            &[read.clone(), Value::Float(50.0), Value::Float(60.0), Value::Float(70.0)],
            2,
        );
        let [moved] = &moved[..] else { panic!("{moved:?}") };
        assert_eq!(held(&w, moved).map(|l| l.position), Some(Vec3::new(70.0, 60.0, 50.0)));
        assert_eq!(held(&w, &read), Some(stored(area)), "the location read is unchanged");
        assert_eq!(w.get(c).unwrap().locals.locations["SPOT"], stored(area));
        let again = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &again), Some(stored(area)));
    }

    /// 0x00656CA5: the party, a world map and a pin answer slot 0x18 with null and have no table: the null location
    /// (StackPushEngineStructure(1, 0) at 0x00656CED), whatever Paragon holds under the name.
    #[test]
    fn get_local_location_is_the_null_location_for_the_party_a_map_or_a_pin() {
        let (mut w, area) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            put(&mut w, o, "SPOT", stored(area));
            let v = get_local_location(&mut w, o, "SPOT");
            assert_eq!(held(&w, &v), None, "{kind:?}");
        }
    }

    /// 0x00656C71: an id `GetGameObjectById` (0x005D5840) does not find pushes the null location, which a reader takes as
    /// the empty location: GetFacingFromLocation reads -90.
    #[test]
    fn get_local_location_is_the_null_location_for_an_id_not_there() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        let v = get_local_location(&mut w, gone, "SPOT");
        assert_eq!(held(&w, &v), None);
        let ops = vec![
            Op::Const(Value::String(Arc::from("SPOT"))),
            Op::Const(Value::Object(gone)),
            Op::Action {
                command: GET_LOCAL_LOCATION,
                args: 2,
            },
            Op::Action {
                command: GET_FACING_FROM_LOCATION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine.run(&script, &mut Functions::new(&mut w)).unwrap();
        match machine.stack() {
            [Value::Float(f)] => assert!((f + 90.0).abs() < 1e-3, "{f}"),
            s => panic!("{s:?}"),
        }
    }

    /// 0x00656C0E, 0x00656C39, 0x00656CED: the object is popped first, then the name, and one location is pushed, the
    /// stack below left alone; with the name on top the object's pop fails and the call with it (0x00656C28).
    #[test]
    fn get_local_location_pops_the_object_then_the_name_and_pushes_one_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "SPOT", stored(area));
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: GET_LOCAL_LOCATION,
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
        let name = || Value::String(Arc::from("SPOT"));
        let stack = run(&mut w, Value::Object(c), name()).unwrap();
        match &stack[..] {
            [Value::Int(5), v] => assert_eq!(held(&w, v), Some(stored(area))),
            s => panic!("{s:?}"),
        }
        assert!(run(&mut w, name(), Value::Object(c)).is_err());
    }

    // `ScriptCommand::SETLOCALLOCATION` (0x00656D60): the object, the name, then the location popped; the same table as
    // GetLocalLocation's, written by `ForScript_SetLocalLocation` (0x00703EB0) with create 0.

    /// A host whose objects' locals are declared by their templates (`Data::locals_declared_first`).
    struct Declared;

    impl crate::world::game::Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    /// SetLocalLocation(o, name, the location handle `l`) run by the hero over `host`; the stack it leaves.
    fn set_local_location(
        w: &mut World,
        o: u32,
        name: &str,
        l: Value,
        host: Option<&dyn crate::world::game::Data>,
    ) -> Vec<Value> {
        let ops = vec![
            Op::Const(l),
            Op::Const(Value::String(Arc::from(name))),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_LOCAL_LOCATION,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = host;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// A script's location: kept as a handle.
    fn handle(w: &mut World, l: Location) -> Value {
        Value::Engine(Engine {
            kind: LOCATION_KIND,
            id: w.keep(EngineData::Location(l)),
        })
    }

    /// 0x00656E4F..0x00656E61 and 0x00703EB0's copy: a creature's local takes the location, which GetLocalLocation gives back
    /// with its position, orientation and area.
    #[test]
    fn set_local_location_stores_a_creatures_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        assert_eq!(set_local_location(&mut w, c, "SPOT", l, None), []);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
    }

    /// SetLocalLocation over the three values given, `top` popped first, above an int 5; the stack left, none where the call fails.
    fn set_local_location_over(w: &mut World, top: Value, middle: Value, bottom: Value) -> Option<Vec<Value>> {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(bottom),
            Op::Const(middle),
            Op::Const(top),
            Op::Action {
                command: SET_LOCAL_LOCATION,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let ran = machine.run(&script, &mut Functions::new(w));
        ran.ok().map(|()| machine.stack().to_vec())
    }

    /// 0x00656DAB, 0x00656DD6, 0x00656E07, 0x00656EC5: the object is popped first, then the name, then the location; nothing
    /// is pushed and the stack below is left alone.
    #[test]
    fn set_local_location_pops_the_object_the_name_then_the_location_and_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        let name = Value::String(Arc::from("SPOT"));
        let stack = set_local_location_over(&mut w, Value::Object(c), name, l).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert_eq!(w.get(c).unwrap().locals.locations.get("SPOT"), Some(&stored(area)));
    }

    /// 0x00656DC5, 0x00656DF0: a pop that fails (the name where the object is wanted, the location where the name is, an
    /// int where the location is) fails the call, and nothing is written.
    #[test]
    fn set_local_location_fails_on_a_pop_of_the_wrong_type_and_writes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        let name = || Value::String(Arc::from("SPOT"));
        let o = Value::Object(c);
        assert!(set_local_location_over(&mut w, name(), o.clone(), l.clone()).is_none());
        assert!(set_local_location_over(&mut w, o.clone(), l, name()).is_none());
        assert!(set_local_location_over(&mut w, o, name(), Value::Int(1)).is_none());
        assert!(w.get(c).unwrap().locals.locations.is_empty());
    }

    /// 0x00656E29..0x00656E47: the module (type byte 4) and an area (type byte 3) take the location into tables of their own.
    #[test]
    fn set_local_location_writes_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, module, "SPOT", l, None);
        let l = handle(&mut w, stored(module));
        set_local_location(&mut w, area, "SPOT", l, None);
        let v = get_local_location(&mut w, module, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
        let v = get_local_location(&mut w, area, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(module)));
    }

    /// 0x00703EB0: a variable already holding a location has it overwritten by the next set.
    #[test]
    fn set_local_location_overwrites_the_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let first = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "SPOT", first, None);
        let later = Location {
            position: Vec3::new(9.0, 8.0, 7.0),
            ..stored(OBJECT_INVALID)
        };
        let second = handle(&mut w, later);
        set_local_location(&mut w, c, "SPOT", second, None);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(later));
    }

    /// 0x00703EB0 copies the script's location into the record: moving the script's location afterwards (SetLocationPosition)
    /// leaves the local where it was set.
    #[test]
    fn set_local_location_keeps_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "SPOT", l.clone(), None);
        let hero = w.hero();
        let moved = call_counted(
            &mut w,
            hero,
            SET_LOCATION_POSITION,
            &[l, Value::Float(50.0), Value::Float(60.0), Value::Float(70.0)],
            2,
        );
        assert_eq!(moved.len(), 1);
        let v = get_local_location(&mut w, c, "SPOT");
        assert_eq!(held(&w, &v), Some(stored(area)));
    }

    /// PUSH 0x0 at 0x00656E8D (FindOrCreateVariable 0x00703BF0 with create 0): where the templates declare the names, an
    /// undeclared one is not made and reads back as the default location; a declared one takes the value.
    #[test]
    fn set_local_location_makes_no_undeclared_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c)
            .unwrap()
            .locals
            .locations
            .insert("DECLARED".to_owned(), Location::empty());
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "UNDECLARED", l.clone(), Some(&Declared));
        set_local_location(&mut w, c, "DECLARED", l, Some(&Declared));
        let locals = &w.get(c).unwrap().locals.locations;
        assert!(!locals.contains_key("UNDECLARED"));
        assert_eq!(locals.get("DECLARED"), Some(&stored(area)));
        let v = get_local_location(&mut w, c, "UNDECLARED");
        assert_eq!(held(&w, &v), Some(Location::empty()));
    }

    /// `FindOrCreateVariable(key, 5, create)` (PUSH 0x5 at 0x00703EC1): only the location variable of the name is found
    /// or written. An int, a string and a resource of the same name are other variables and keep their values; where the
    /// templates declare the names, an int of the name does not make it a declared location.
    #[test]
    fn set_local_location_0x00703eb0_writes_the_location_variable_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.locals.ints.insert("SPOT".to_owned(), 7);
        x.locals.strings.insert("SPOT".to_owned(), "text".to_owned());
        x.locals.resources.insert("SPOT".to_owned(), "r".to_owned());
        let l = handle(&mut w, stored(area));
        set_local_location(&mut w, c, "SPOT", l.clone(), Some(&Declared));
        assert!(
            !w.get(c).unwrap().locals.locations.contains_key("SPOT"),
            "no location declared"
        );
        set_local_location(&mut w, c, "SPOT", l, None);
        let x = w.get(c).unwrap();
        assert_eq!(x.locals.locations.get("SPOT"), Some(&stored(area)));
        assert_eq!(x.locals.ints.get("SPOT"), Some(&7));
        assert_eq!(x.locals.strings.get("SPOT").map(String::as_str), Some("text"));
        assert_eq!(x.locals.resources.get("SPOT").map(String::as_str), Some("r"));
    }

    /// 0x00656E56: the party, a world map and a pin have no table (slot 0x18 null): nothing is written, and GetLocalLocation
    /// on them stays the null location.
    #[test]
    fn set_local_location_writes_nothing_on_the_party_a_map_or_a_pin() {
        let (mut w, area) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            let l = handle(&mut w, stored(area));
            set_local_location(&mut w, o, "SPOT", l, None);
            assert!(w.get(o).unwrap().locals.locations.is_empty(), "{kind:?}");
            let v = get_local_location(&mut w, o, "SPOT");
            assert_eq!(held(&w, &v), None, "{kind:?}");
        }
    }

    /// 0x00656E24: an id `GetGameObjectById` (0x005D5840) does not find writes nothing, and the call succeeds (0 at
    /// 0x00656EC5) leaving nothing on the stack.
    #[test]
    fn set_local_location_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let gone = c + 1000;
        let l = handle(&mut w, stored(area));
        assert_eq!(set_local_location(&mut w, gone, "SPOT", l, None), []);
        assert!(w.get(c).unwrap().locals.locations.is_empty());
        assert!(w.get(gone).is_none());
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
        crate::game::party::selection::select(&mut crate::scripting::functions::Functions::new(&mut w), hero, false);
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
        crate::game::party::selection::select(&mut crate::scripting::functions::Functions::new(&mut w), hero, false);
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
    use crate::scripting::functions::Functions;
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
        assert!(crate::world::creature::creature_should_show_interactive_effect(w, c));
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
            let mut f = crate::scripting::functions::Functions::new(w);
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
        let mut f = crate::scripting::functions::Functions::new(w);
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
            command: crate::scripting::commands::SET_OBJECT_ACTIVE,
            args: 4,
        });
        ops.push(Op::Retn);
        let script = std::sync::Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = crate::scripting::functions::Functions::new(&mut w);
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
        assert!(crate::scripting::functions::Functions::new(&mut w).has_controller(c));
        w.set_active(c, false);
        assert!(!crate::scripting::functions::Functions::new(&mut w).has_controller(c));
        w.set_active(c, true);
        assert!(crate::scripting::functions::Functions::new(&mut w).has_controller(c));
    }
}

/// `ScriptCommand::GETLOCALPLAYER` (0x00656EF0): the object's own variable table (the module's +0x260, an area's +0x394, a
/// CCObject's +0x2E0) asked for a player by name (`ForScript_GetLocalPlayer` 0x007030A0); no table, or no object, the
/// handle -1.
#[cfg(test)]
mod get_local_player_tests {
    use super::{NO_TABLE_PLAYER, PLAYER};
    use crate::math::Vec3;
    use crate::scripting::commands::GET_LOCAL_PLAYER;
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn player(id: u64) -> Value {
        Value::Engine(Engine { kind: PLAYER, id })
    }

    /// What GetLocalPlayer(o, name) pushes.
    fn get_local_player(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_PLAYER,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn put(w: &mut World, o: u32, name: &str, v: Value) {
        w.get_mut(o).unwrap().locals.players.insert(name.to_owned(), v);
    }

    /// 0x00656FCE..0x00656FE0 then 0x007030B3: a CCObject's (a creature's, a placeable's) stored handle, its +0xC, comes
    /// back as it was kept.
    #[test]
    fn get_local_player_reads_back_a_stored_handle() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        put(&mut w, c, "P", player(9));
        put(&mut w, p, "P", player(12));
        assert_eq!(get_local_player(&mut w, c, "P"), player(9));
        assert_eq!(get_local_player(&mut w, p, "P"), player(12));
    }

    /// 0x00656FA6..0x00656FC6: the module (type byte 4) and an area (type byte 3) have tables of their own.
    #[test]
    fn get_local_player_reads_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        put(&mut w, module, "P", player(3));
        put(&mut w, area, "P", player(4));
        assert_eq!(get_local_player(&mut w, module, "P"), player(3));
        assert_eq!(get_local_player(&mut w, area, "P"), player(4));
    }

    /// 0x007030BA: FindVariable(key, 6) finding nothing answers 0, the handle 0 pushed; an int of the same name is no
    /// player variable.
    #[test]
    fn get_local_player_is_handle_0_for_a_name_not_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "P", player(9));
        w.get_mut(c).unwrap().locals.ints.insert("N".to_owned(), 7);
        assert_eq!(get_local_player(&mut w, c, "OTHER"), player(0));
        assert_eq!(get_local_player(&mut w, c, "N"), player(0));
    }

    /// `FindVariable(key, 6)` (PUSH 0x6 at 0x007030A5): only a player entry counts. A location or a resource of the
    /// name asked is another type and answers 0, while a player of the same name beside them comes back.
    #[test]
    fn get_local_player_0x007030a0_looks_up_player_variables_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.locals
            .locations
            .insert("L".to_owned(), crate::game::commands::Location::empty());
        x.locals.resources.insert("L".to_owned(), "r".to_owned());
        assert_eq!(get_local_player(&mut w, c, "L"), player(0));
        put(&mut w, c, "L", player(5));
        assert_eq!(get_local_player(&mut w, c, "L"), player(5));
    }

    /// 0x00656FD5, 0x00656FE6: the party, a world map and a pin answer slot 0x18 with null and have no table: the handle
    /// -1 (the 32-bit 0xFFFFFFFF), whatever Paragon holds under the name.
    #[test]
    fn get_local_player_is_minus_1_for_the_party_a_map_or_a_pin() {
        let (mut w, _) = world();
        assert_eq!(NO_TABLE_PLAYER, 0xFFFF_FFFF);
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            put(&mut w, o, "P", player(9));
            assert_eq!(get_local_player(&mut w, o, "P"), player(NO_TABLE_PLAYER), "{kind:?}");
        }
    }

    /// CopyGameDefinedStructure (0x00674AF0): a player handle (type 5) is answered as it is (`SETNZ DL / SUB EDX,1 /
    /// AND EDX,[ESP+0x20]` at 0x00674BF8), -1 included, so the handle GetLocalPlayer pushes reaches the script unchanged.
    #[test]
    fn copy_game_defined_structure_0x00674af0_passes_a_player_handle_through() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "P", player(5));
        assert_eq!(get_local_player(&mut w, c, "P"), player(5));
        let o = w.add(ObjectType::Party, "x", "x", OBJECT_INVALID, Vec3::ZERO);
        assert_eq!(get_local_player(&mut w, o, "P"), player(NO_TABLE_PLAYER));
    }

    /// 0x00656FA1: an id `GetGameObjectById` (0x005D5840) does not find gives the handle -1, not 0.
    #[test]
    fn get_local_player_is_minus_1_for_an_id_not_there() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        assert_eq!(get_local_player(&mut w, gone, "P"), player(NO_TABLE_PLAYER));
    }

    /// 0x00656F3C, 0x00656F67, 0x00657020: the object is popped first, then the name, and one player is pushed, the
    /// stack below left alone; with the name on top the object's pop fails and the call with it (0x00656F56).
    #[test]
    fn get_local_player_pops_the_object_then_the_name_and_pushes_one_player() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "P", player(9));
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: GET_LOCAL_PLAYER,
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
        let name = || Value::String(Arc::from("P"));
        let stack = run(&mut w, Value::Object(c), name()).unwrap();
        assert_eq!(stack, [Value::Int(5), player(9)]);
        assert!(run(&mut w, name(), Value::Object(c)).is_err());
    }

    /// The lookup runs in the found object's own table: a handle kept on one object is not another's.
    #[test]
    fn get_local_player_reads_only_the_objects_own_table() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, a, "P", player(9));
        assert_eq!(get_local_player(&mut w, b, "P"), player(0));
        assert_eq!(get_local_player(&mut w, area, "P"), player(0));
    }
}

/// `ScriptCommand::SETLOCALPLAYER` (0x00657070): the object, the name and a player (an engine structure of type 5) popped,
/// then the player written in the object's own variable table (the module's +0x260, an area's +0x394, a CCObject's +0x2E0)
/// by `ForScript_SetLocalPlayer` (0x00703F50) with create 0: a declared name alone.
#[cfg(test)]
mod set_local_player_tests {
    use super::PLAYER;
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_LOCAL_PLAYER, SET_LOCAL_PLAYER};
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Engine;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A host whose objects' locals are declared by their templates (`Data::locals_declared_first`).
    struct Declared;

    impl crate::world::game::Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    fn player(id: u64) -> Value {
        Value::Engine(Engine { kind: PLAYER, id })
    }

    fn name(n: &str) -> Value {
        Value::String(Arc::from(n))
    }

    /// SetLocalPlayer run by the hero with the value, the name and the object pushed (the object on top) above an int 5,
    /// over the `Declared` host where `declared`; the run's result and the stack it leaves.
    fn set_local_player(
        w: &mut World,
        declared: bool,
        object: Value,
        name: Value,
        value: Value,
    ) -> (Result<(), crate::scripting::machine::Error>, Vec<Value>) {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(value),
            Op::Const(name),
            Op::Const(object),
            Op::Action {
                command: SET_LOCAL_PLAYER,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        if declared {
            f.data = Some(&Declared);
        }
        let result = machine.run(&script, &mut f);
        (result, machine.stack().to_vec())
    }

    fn declare(w: &mut World, o: u32, n: &str) {
        w.get_mut(o).unwrap().locals.players.insert(n.to_owned(), player(0));
    }

    /// 0x006571A9: a creature's and a placeable's declared name (their slot 0x18's +0x2E0, 0x00657171) takes the player,
    /// which GetLocalPlayer (0x00656EF0) reads back; a second set overwrites it.
    #[test]
    fn set_local_player_0x00657070_stores_the_player_under_a_declared_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let hero = w.hero();
        for o in [c, p] {
            declare(&mut w, o, "P");
            set_local_player(&mut w, true, Value::Object(o), name("P"), player(9))
                .0
                .unwrap();
            assert_eq!(
                call(&mut w, hero, GET_LOCAL_PLAYER, &[Value::Object(o), name("P")]),
                [player(9)]
            );
            set_local_player(&mut w, true, Value::Object(o), name("P"), player(12))
                .0
                .unwrap();
            assert_eq!(w.get(o).unwrap().locals.players.get("P"), Some(&player(12)), "{o:x}");
        }
    }

    /// 0x00657146 and 0x00657157: an area (type byte 4, slot 8's +0x260) and the module (3, slot 0x1C's +0x394) are
    /// written in their own tables.
    #[test]
    fn set_local_player_0x00657070_writes_an_areas_and_the_modules_own_table() {
        let (mut w, area) = world();
        let module = w.module();
        declare(&mut w, area, "P");
        declare(&mut w, module, "P");
        set_local_player(&mut w, true, Value::Object(area), name("P"), player(3))
            .0
            .unwrap();
        set_local_player(&mut w, true, Value::Object(module), name("P"), player(4))
            .0
            .unwrap();
        assert_eq!(w.get(area).unwrap().locals.players.get("P"), Some(&player(3)));
        assert_eq!(w.get(module).unwrap().locals.players.get("P"), Some(&player(4)));
    }

    /// Create 0 (`PUSH 0x0` at 0x0065719F): with the locals declared first, a name the player table does not hold is not
    /// made, one declared as an int alone neither, and a declared one is overwritten.
    #[test]
    fn set_local_player_0x00657070_creates_no_variable() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "KNOWN");
        w.get_mut(c).unwrap().locals.ints.insert("INT".to_owned(), 1);
        for n in ["NEW", "INT"] {
            set_local_player(&mut w, true, Value::Object(c), name(n), player(9))
                .0
                .unwrap();
            assert!(!w.get(c).unwrap().locals.players.contains_key(n), "{n}");
        }
        set_local_player(&mut w, true, Value::Object(c), name("KNOWN"), player(9))
            .0
            .unwrap();
        assert_eq!(w.get(c).unwrap().locals.players.get("KNOWN"), Some(&player(9)));
    }

    /// `JZ` at 0x00657134 and 0x00657166: an id `GetGameObjectById` does not find, or the party, a world map or a pin,
    /// whose slot 0x18 answers null, write nothing, a declared name too, and the script goes on.
    #[test]
    fn set_local_player_0x00657070_writes_nothing_with_no_table() {
        let (mut w, _) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            declare(&mut w, o, "P");
            let (r, _) = set_local_player(&mut w, true, Value::Object(o), name("P"), player(9));
            assert!(r.is_ok(), "{kind:?}");
            assert_eq!(w.get(o).unwrap().locals.players.get("P"), Some(&player(0)), "{kind:?}");
        }
        for o in [0xDEAD, OBJECT_INVALID] {
            let (r, _) = set_local_player(&mut w, false, Value::Object(o), name("P"), player(9));
            assert!(r.is_ok(), "{o:x}");
        }
        assert!(w.get(0xDEAD).is_none());
    }

    /// The player table alone: an int, a string and an object kept under the same name are left as they were.
    #[test]
    fn set_local_player_0x00657070_writes_the_player_table_alone() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "V");
        let l = &mut w.get_mut(c).unwrap().locals;
        l.ints.insert("V".to_owned(), 3);
        l.strings.insert("V".to_owned(), "s".to_owned());
        l.objects.insert("V".to_owned(), area);
        set_local_player(&mut w, true, Value::Object(c), name("V"), player(9))
            .0
            .unwrap();
        let l = &w.get(c).unwrap().locals;
        assert_eq!(l.players.get("V"), Some(&player(9)));
        assert_eq!(l.ints.get("V"), Some(&3));
        assert_eq!(l.strings.get("V").map(String::as_str), Some("s"));
        assert_eq!(l.objects.get("V"), Some(&area));
    }

    /// A failed pop of the object (0x006570BB), the name (0x006570E6) or the player (StackPopEngineStructure(5) at
    /// 0x00657117, whose type test at 0x00A2F67F refuses another engine type or a plain value) fails the script (-639 at
    /// 0x006570D5 and 0x00657100) before the lookup: an object not found fails the same, and nothing is written.
    #[test]
    fn set_local_player_0x00657070_fails_on_a_failed_pop() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "P");
        let other = Value::Engine(Engine {
            kind: crate::game::effects::EFFECT,
            id: 1,
        });
        let cases = [
            (Value::Int(1), name("P"), player(9), "object"),
            (Value::Object(c), Value::Int(1), player(9), "name"),
            (Value::Object(c), name("P"), Value::Int(9), "an int for the player"),
            (Value::Object(c), name("P"), other, "another engine type"),
            (Value::Object(0xDEAD), name("P"), Value::Int(9), "no object, an int"),
        ];
        for (object, n, value, what) in cases {
            assert!(set_local_player(&mut w, true, object, n, value).0.is_err(), "{what}");
        }
        assert_eq!(w.get(c).unwrap().locals.players.get("P"), Some(&player(0)));
    }

    /// 0x006571CC: the handler pushes nothing; the int under its three arguments is left as it was.
    #[test]
    fn set_local_player_0x00657070_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "P");
        let (r, stack) = set_local_player(&mut w, true, Value::Object(c), name("P"), player(9));
        assert!(r.is_ok());
        assert_eq!(stack, [Value::Int(5)]);
    }

    /// `MOV ECX, ESI` at 0x006571A7: the write goes to the found object's table alone; the same declared name on another
    /// creature and on their area keeps its value.
    #[test]
    fn set_local_player_0x00657070_writes_only_the_objects_own_table() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        for o in [a, b, area] {
            declare(&mut w, o, "P");
        }
        set_local_player(&mut w, true, Value::Object(a), name("P"), player(9))
            .0
            .unwrap();
        assert_eq!(w.get(a).unwrap().locals.players.get("P"), Some(&player(9)));
        assert_eq!(w.get(b).unwrap().locals.players.get("P"), Some(&player(0)));
        assert_eq!(w.get(area).unwrap().locals.players.get("P"), Some(&player(0)));
    }
}

/// `ScriptCommand::GETLOCALRESOURCE` (0x00657980): the object's own variable table (the module's +0x260, an area's +0x394,
/// a CCObject's +0x2E0) asked for a resource by name (`ForScript_GetLocalResource` 0x00703370); no table, or no object,
/// the empty resource.
#[cfg(test)]
mod get_local_resource_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::GET_LOCAL_RESOURCE;
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn resource(r: &str) -> Value {
        Value::Resource(Arc::from(r))
    }

    /// What GetLocalResource(o, name) pushes.
    fn get_local_resource(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_RESOURCE,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    fn put(w: &mut World, o: u32, name: &str, r: &str) {
        w.get_mut(o)
            .unwrap()
            .locals
            .resources
            .insert(name.to_owned(), r.to_owned());
    }

    /// 0x00657A62..0x00657A74 then 0x007033D9: a creature's and a placeable's stored resource comes back as it was kept.
    #[test]
    fn get_local_resource_reads_back_a_stored_resource() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        put(&mut w, p, "R", "door.dlg");
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("bark.ncs"));
        assert_eq!(get_local_resource(&mut w, p, "R"), resource("door.dlg"));
    }

    /// 0x00657A3A..0x00657A5A: the module (type byte 4) and an area (type byte 3) answer from their own tables.
    #[test]
    fn get_local_resource_reads_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        put(&mut w, module, "R", "m.ncs");
        put(&mut w, area, "R", "a.ncs");
        assert_eq!(get_local_resource(&mut w, module, "R"), resource("m.ncs"));
        assert_eq!(get_local_resource(&mut w, area, "R"), resource("a.ncs"));
    }

    /// 0x007033D7: FindVariable(key, 0xC) finding nothing leaves the answer empty; a string local of the name is no
    /// resource.
    #[test]
    fn get_local_resource_is_empty_for_a_name_not_set() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        w.get_mut(c)
            .unwrap()
            .locals
            .strings
            .insert("S".to_owned(), "text".to_owned());
        assert_eq!(get_local_resource(&mut w, c, "OTHER"), resource(""));
        assert_eq!(get_local_resource(&mut w, c, "S"), resource(""));
    }

    /// 0x00657A69: the party, a world map and a pin answer slot 0x18 with null and have no table: the empty resource,
    /// whatever Paragon holds under the name.
    #[test]
    fn get_local_resource_is_empty_for_the_party_a_map_or_a_pin() {
        let (mut w, _) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            put(&mut w, o, "R", "bark.ncs");
            assert_eq!(get_local_resource(&mut w, o, "R"), resource(""), "{kind:?}");
        }
    }

    /// 0x00657A31: an id `GetGameObjectById` (0x005D5840) does not find answers the empty resource.
    #[test]
    fn get_local_resource_is_empty_for_an_id_not_there() {
        let (mut w, area) = world();
        let gone = creature(&mut w, area, 0, Vec3::ZERO) + 1000;
        assert_eq!(get_local_resource(&mut w, gone, "R"), resource(""));
    }

    /// 0x006579D8, 0x00657A14, 0x00657AD3: the object is popped first, then the name, and one resource is pushed, the
    /// stack below left alone; with the name on top the object's pop fails and the call with it (0x006579FF).
    #[test]
    fn get_local_resource_pops_the_object_then_the_name_and_pushes_one_resource() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: GET_LOCAL_RESOURCE,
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
        let name = || Value::String(Arc::from("R"));
        let stack = run(&mut w, Value::Object(c), name()).unwrap();
        assert_eq!(stack, [Value::Int(5), resource("bark.ncs")]);
        assert!(run(&mut w, name(), Value::Object(c)).is_err());
    }

    /// The lookup runs in the found object's own table: a resource kept on one object is not another's.
    #[test]
    fn get_local_resource_reads_only_the_objects_own_table() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, a, "R", "bark.ncs");
        assert_eq!(get_local_resource(&mut w, b, "R"), resource(""));
        assert_eq!(get_local_resource(&mut w, area, "R"), resource(""));
    }

    /// `FindVariable(key, 0xC)` (PUSH 0xC at 0x007033BB): only a resource entry counts. An int and a string of the name
    /// asked are other types and answer the empty resource, while a resource of the same name beside them comes back.
    #[test]
    fn get_local_resource_0x00703370_looks_up_resource_variables_only() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let x = w.get_mut(c).unwrap();
        x.locals.ints.insert("R".to_owned(), 7);
        x.locals.strings.insert("R".to_owned(), "text".to_owned());
        assert_eq!(get_local_resource(&mut w, c, "R"), resource(""));
        put(&mut w, c, "R", "bark.ncs");
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("bark.ncs"));
    }

    /// `ForScript_GetLocalResource` (0x00703370) copies the stored string into the caller's own (`wstring::operator=` at
    /// 0x007033DF): a resource read keeps its value when the local is changed afterwards, and the local is not changed by
    /// the read.
    #[test]
    fn get_local_resource_0x00703370_answers_a_copy() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        put(&mut w, c, "R", "bark.ncs");
        let read = get_local_resource(&mut w, c, "R");
        assert_eq!(w.get(c).unwrap().locals.resources["R"], "bark.ncs");
        put(&mut w, c, "R", "door.dlg");
        assert_eq!(read, resource("bark.ncs"));
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("door.dlg"));
    }
}

/// `ScriptCommand::SETLOCALRESOURCE` (0x00657B40): the object, the name and the resource popped; the object's own variable
/// table (the module's +0x260, an area's +0x394, a CCObject's +0x2E0) written by `ForScript_SetLocalResource` (0x00704200)
/// with create 0 and the changed flag 1.
#[cfg(test)]
mod set_local_resource_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_LOCAL_RESOURCE, SET_LOCAL_RESOURCE};
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// A host whose objects' locals are declared by their templates (`Data::locals_declared_first`).
    struct Declared;

    impl crate::world::game::Data for Declared {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn locals_declared_first(&self) -> bool {
            true
        }
    }

    fn resource(r: &str) -> Value {
        Value::Resource(Arc::from(r))
    }

    /// SetLocalResource(o, name, r) run by the hero over the `Declared` host, above an int 5; the stack it leaves.
    fn set_local_resource(w: &mut World, o: u32, name: &str, r: &str) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Int(5)),
            Op::Const(resource(r)),
            Op::Const(Value::String(Arc::from(name))),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: SET_LOCAL_RESOURCE,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = Some(&Declared);
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    /// What GetLocalResource(o, name) pushes.
    fn get_local_resource(w: &mut World, o: u32, name: &str) -> Value {
        let hero = w.hero();
        let out = call(
            w,
            hero,
            GET_LOCAL_RESOURCE,
            &[Value::Object(o), Value::String(Arc::from(name))],
        );
        match &out[..] {
            [v] => v.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// The template's declaration of a resource variable.
    fn declare(w: &mut World, o: u32, name: &str, r: &str) {
        w.get_mut(o)
            .unwrap()
            .locals
            .resources
            .declare(name.to_owned(), r.to_owned());
    }

    fn held(w: &World, o: u32, name: &str) -> Option<String> {
        w.get(o).unwrap().locals.resources.get(name).cloned()
    }

    /// 0x00657C30..0x00657C42 then 0x00704220: a creature's and a placeable's declared resource takes the new value, which
    /// GetLocalResource reads back.
    #[test]
    fn set_local_resource_stores_a_ccobjects_declared_resource() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        declare(&mut w, p, "R", "old.dlg");
        set_local_resource(&mut w, c, "R", "bark.ncs");
        set_local_resource(&mut w, p, "R", "door.dlg");
        assert_eq!(get_local_resource(&mut w, c, "R"), resource("bark.ncs"));
        assert_eq!(get_local_resource(&mut w, p, "R"), resource("door.dlg"));
    }

    /// 0x00657C0A..0x00657C28: the module (type byte 4) and an area (type byte 3) are written in their own tables.
    #[test]
    fn set_local_resource_writes_the_module_and_an_areas_own_tables() {
        let (mut w, area) = world();
        let module = w.module();
        declare(&mut w, module, "R", "");
        declare(&mut w, area, "R", "");
        set_local_resource(&mut w, module, "R", "m.ncs");
        set_local_resource(&mut w, area, "R", "a.ncs");
        assert_eq!(held(&w, module, "R").as_deref(), Some("m.ncs"));
        assert_eq!(held(&w, area, "R").as_deref(), Some("a.ncs"));
    }

    /// 0x00657C6A: create 0 into FindOrCreateVariable (0x00703BF0): a name the table does not declare is not made.
    #[test]
    fn set_local_resource_does_not_create_an_undeclared_name() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        set_local_resource(&mut w, c, "OTHER", "bark.ncs");
        assert_eq!(held(&w, c, "OTHER"), None);
        assert_eq!(held(&w, c, "R").as_deref(), Some("old.ncs"));
    }

    /// 0x00657C37: the party, a world map and a pin answer slot 0x18 with null and have no table: nothing is written, a
    /// declared name keeping its value.
    #[test]
    fn set_local_resource_leaves_the_party_a_map_or_a_pin_alone() {
        let (mut w, _) = world();
        for kind in [ObjectType::Party, ObjectType::Map, ObjectType::MapPatch] {
            let o = w.add(kind, "x", "x", OBJECT_INVALID, Vec3::ZERO);
            declare(&mut w, o, "R", "old.ncs");
            set_local_resource(&mut w, o, "R", "bark.ncs");
            assert_eq!(held(&w, o, "R").as_deref(), Some("old.ncs"), "{kind:?}");
            assert!(!w.get(o).unwrap().locals.resources.is_changed("R"), "{kind:?}");
        }
    }

    /// 0x00657C05: an id `GetGameObjectById` (0x005D5840) does not find changes nothing, and the call succeeds.
    #[test]
    fn set_local_resource_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        assert_eq!(set_local_resource(&mut w, c + 1000, "R", "bark.ncs"), [Value::Int(5)]);
        assert_eq!(held(&w, c, "R").as_deref(), Some("old.ncs"));
    }

    /// 0x00657B98, 0x00657BD4, 0x00657BE8: the object, the name and the resource popped, nothing pushed, the stack below left
    /// alone; with the name on top the object's pop fails and the call with it (0x00657BBF).
    #[test]
    fn set_local_resource_pops_three_values_and_pushes_none() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        assert_eq!(set_local_resource(&mut w, c, "R", "bark.ncs"), [Value::Int(5)]);
        assert_eq!(held(&w, c, "R").as_deref(), Some("bark.ncs"));
        let ops = vec![
            Op::Const(resource("x.ncs")),
            Op::Const(Value::Object(c)),
            Op::Const(Value::String(Arc::from("R"))),
            Op::Action {
                command: SET_LOCAL_RESOURCE,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err());
    }

    /// 0x00657C68 and 0x0070422C: the stored variable's changed byte (+0x10) is set, so the save writes it.
    #[test]
    fn set_local_resource_marks_the_variable_changed() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        declare(&mut w, c, "R", "old.ncs");
        assert!(!w.get(c).unwrap().locals.resources.is_changed("R"));
        set_local_resource(&mut w, c, "R", "bark.ncs");
        assert!(w.get(c).unwrap().locals.resources.is_changed("R"));
    }
}

/// `ScriptCommand::DESTROYOBJECT` (0x006599E0): the object and the delay popped, the object found by `GetObjectById`
/// (0x005D5BE0) asked to destroy itself through its slot 0x198 (`CCObject::ForScript_DestroyObject` 0x00696A60).
#[cfg(test)]
mod destroy_object_tests {
    use crate::game::items::{ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::commands::DESTROY_OBJECT;
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::destroy::{DESTROY_EVENT, due_at};
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    /// DestroyObject(o, ms) run by the hero.
    fn destroy_object(w: &mut World, o: u32, ms: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, DESTROY_OBJECT, &[Value::Object(o), Value::Int(ms)])
    }

    /// How many destroy events (0xB) are queued to the object.
    fn destroys_queued(w: &World, o: u32) -> usize {
        w.pending_events()
            .iter()
            .filter(|(to, q)| *to == o && q.event.plain == Some(DESTROY_EVENT))
            .count()
    }

    /// 0x00659A37 into 0x00696A6F and 0x00696A9B: a creature's, a placeable's and a waypoint's flag is set and event 0xB is
    /// queued to it, the delay in milliseconds on; it is still there until the event comes.
    #[test]
    fn destroy_object_marks_the_object_and_queues_its_event_the_delay_on() {
        let (mut w, area) = world();
        w.now = 10.0;
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for (o, ms) in [(c, 0), (p, 1500), (wp, 250)] {
            assert_eq!(destroy_object(&mut w, o, ms), []);
            let x = w.get(o).expect("not destroyed before its event");
            assert!(x.destroy_pending);
            assert_eq!(destroys_queued(&w, o), 1);
            let due = due_at(&w, o).unwrap();
            assert!((due - (10.0 + f64::from(ms) / 1000.0)).abs() < 1e-9, "{due}");
        }
    }

    /// 0x00696A60..0x00696A67: a destroy already pending queues nothing more, so the first delay wins.
    #[test]
    fn destroy_object_keeps_the_first_delay() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        destroy_object(&mut w, p, 3000);
        destroy_object(&mut w, p, 0);
        assert_eq!(destroys_queued(&w, p), 1);
        assert!((due_at(&w, p).unwrap() - 3.0).abs() < 1e-9);
    }

    /// A chest holding one item in its backpack.
    fn chest_with_item(w: &mut World, area: u32) -> (u32, u32) {
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = chest;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(chest).unwrap().inventory.push(item);
        (chest, item)
    }

    /// Whether the chest still holds the item, by both ends: the chest's list and the item's owner.
    fn held(w: &World, chest: u32, item: u32) -> bool {
        let listed = w.get(chest).unwrap().inventory.contains(&item);
        let owned = w.get(item).unwrap().item.as_ref().unwrap().owner == chest;
        assert_eq!(listed, owned);
        listed
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90, the slot 0x198 called at 0x00659A37 for an item: with a zero delay the
    /// item leaves its holder at once (0x00752CA7) and its destroy is queued (0x00752CBB); with a delay it stays held (the
    /// `JNZ` at 0x00752C9D) until its event.
    #[test]
    fn destroy_object_takes_an_item_from_its_holder_only_with_no_delay() {
        let (mut w, area) = world();
        let (chest, now) = chest_with_item(&mut w, area);
        let (chest_later, later) = chest_with_item(&mut w, area);
        destroy_object(&mut w, now, 0);
        destroy_object(&mut w, later, 500);
        assert!(!held(&w, chest, now));
        assert!(held(&w, chest_later, later));
        for item in [now, later] {
            assert!(w.get(item).unwrap().destroy_pending);
            assert_eq!(destroys_queued(&w, item), 1);
        }
    }

    /// 0x00752CA7 before 0x00752CBB: the item is removed before the base slot tests the pending flag (0x00696A60), so an item
    /// whose delayed destroy is pending still leaves its holder on a later call with no delay, and no second event is queued.
    #[test]
    fn destroy_object_takes_a_pending_item_from_its_holder_with_no_delay() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        destroy_object(&mut w, item, 3000);
        assert!(held(&w, chest, item));
        destroy_object(&mut w, item, 0);
        assert!(!held(&w, chest, item));
        assert_eq!(destroys_queued(&w, item), 1);
        assert!((due_at(&w, item).unwrap() - 3.0).abs() < 1e-9);
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90 destroys nothing itself: an item with no delay is out of its holder but
    /// there until its event 0xB is delivered (0x00752CBB into 0x00696A9B), and that event destroys only a destroyable one
    /// (`CCObject::EventHandler` 0x00698A50, +0x2BC): one not destroyable stays, out of its holder.
    #[test]
    fn destroy_object_destroys_an_item_only_by_its_event_and_only_if_destroyable() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        let (kept_chest, kept) = chest_with_item(&mut w, area);
        w.get_mut(kept).unwrap().state.insert("destroyable", 0);
        destroy_object(&mut w, item, 0);
        destroy_object(&mut w, kept, 0);
        assert!(w.get(item).is_some(), "still there until its event");
        w.destroy_due();
        assert!(w.get(item).is_none());
        assert!(!w.get(chest).unwrap().inventory.contains(&item));
        let x = w.get(kept).expect("not destroyable: kept");
        assert_eq!(x.item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(!w.get(kept_chest).unwrap().inventory.contains(&kept));
    }

    /// `CCItem::ForScript_DestroyObject` 0x00752C90 with 0: a worn item is taken off its wearer at once (the holder's
    /// `Remove` through `ForScript_RemoveItem(item, -1)`, CALL 0x00752CA7) and is there, its destroy pending, until its event.
    #[test]
    fn destroy_object_takes_a_worn_item_off_its_wearer_with_no_delay() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "blade", "blade", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = c;
        w.get_mut(item).unwrap().item = Some(data);
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, item);
        destroy_object(&mut w, item, 0);
        assert!(w.get(c).unwrap().equipped.is_empty(), "00752ca7: off its wearer");
        let x = w.get(item).expect("not destroyed before its event");
        assert_eq!(x.item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(x.destroy_pending);
        assert_eq!(destroys_queued(&w, item), 1);
    }

    /// `ForScript_RemoveItem` (0x00762100) removes nothing for an item no location holds (0x007621B6), and 0x00752CBB runs
    /// all the same: a loose item's destroy is queued due now, and its event destroys it.
    #[test]
    fn destroy_object_queues_the_destroy_of_an_item_with_no_holder() {
        let (mut w, area) = world();
        w.now = 4.0;
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        w.get_mut(item).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
        destroy_object(&mut w, item, 0);
        assert!(w.get(item).expect("there until its event").destroy_pending);
        assert_eq!(destroys_queued(&w, item), 1);
        assert!((due_at(&w, item).unwrap() - 4.0).abs() < 1e-9);
        w.destroy_due();
        assert!(w.get(item).is_none());
    }

    /// `CCItem::EventHandler` (0x00753B10) calls the slot 0x198 with 0 for the last of a stack (CALL EDX at 0x00753B6C): the
    /// event 0xB that 0x00752CBB queues is due at once, and `AIMaster::UpdateState` (0x0064AE30) delivers while an event is
    /// pending, so the same drain that delivers the event 0x10 takes the item out of its holder and destroys it.
    #[test]
    fn destroy_queued_by_an_items_last_use_is_delivered_in_the_same_drain() {
        let (mut w, area) = world();
        let (chest, item) = chest_with_item(&mut w, area);
        w.get_mut(item).unwrap().item.as_mut().unwrap().stack = 1;
        let now = w.now;
        assert!(w.restore_plain_event(0x10, item, item, now));
        // The whole drain: what it hands on (the chest's INVENTORY_REMOVED) is the holder's, not this rule's, and the
        // event 0xB stands behind it in the queue.
        while w.next_due().is_some() {}
        assert!(w.get(item).is_none(), "its event 0xB came in the same drain");
        assert!(!w.get(chest).unwrap().inventory.contains(&item));
    }

    /// 0x00659A26: `GetObjectById` answers null for an area, the module and the party: no flag, no event.
    #[test]
    fn destroy_object_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            destroy_object(&mut w, o, 0);
            assert!(!w.get(o).unwrap().destroy_pending, "{o}");
            assert_eq!(destroys_queued(&w, o), 0, "{o}");
        }
    }

    /// 0x00659A39: an id not found changes nothing, and the call succeeds with nothing pushed.
    #[test]
    fn destroy_object_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let before = w.pending_events().len();
        assert_eq!(destroy_object(&mut w, c + 1000, 0), []);
        assert_eq!(w.pending_events().len(), before);
        assert!(!w.get(c).unwrap().destroy_pending);
    }

    /// 0x006599ED, 0x00659A0C: the object popped first, then the delay, nothing pushed, the stack below left alone; with the
    /// delay on top the object's pop fails and the call with it (0x006599F6).
    #[test]
    fn destroy_object_pops_the_object_then_the_delay_and_pushes_nothing() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: DESTROY_OBJECT,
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
        assert!(run(&mut w, Value::Int(0), Value::Object(p)).is_err());
        assert!(!w.get(p).unwrap().destroy_pending);
        let stack = run(&mut w, Value::Object(p), Value::Int(2000)).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert!((due_at(&w, p).unwrap() - (w.now + 2.0)).abs() < 1e-9);
    }
}

/// `ScriptCommand::ISDESTROYABLE` (0x00659A50): the object found by `GetObjectById` (0x005D5BE0), its byte +0x2BC pushed
/// as an int; 0 where none is found.
#[cfg(test)]
mod is_destroyable_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::{IS_DESTROYABLE, SET_DESTROYABLE};
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn is_destroyable(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_DESTROYABLE, &[Value::Object(o)])
    }

    fn set_destroyable(w: &mut World, o: u32, v: i32) {
        let hero = w.hero();
        call(w, hero, SET_DESTROYABLE, &[Value::Object(o), Value::Int(v)]);
    }

    /// 0x00659A83: CCObject's constructor leaves +0x2BC at 1, so a creature, a placeable or a waypoint never set answers 1.
    #[test]
    fn is_destroyable_is_1_by_default() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let wp = w.add(ObjectType::Waypoint, "w", "w", area, Vec3::ZERO);
        for o in [c, p, wp] {
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(1)], "{o}");
        }
    }

    /// 0x00659A8F: the byte SetDestroyable stored, zero-extended: FALSE reads 0, any non-zero 1.
    #[test]
    fn is_destroyable_reads_what_set_destroyable_stored() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(0)]);
        set_destroyable(&mut w, p, 7);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
        set_destroyable(&mut w, p, -1);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
    }

    /// 0x00659A78, 0x00659A81: `GetObjectById` answers null for an area, the module and the party: 0.
    #[test]
    fn is_destroyable_is_0_for_an_area_the_module_and_the_party() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(0)], "{o}");
        }
    }

    /// 0x00659A81: an id not found answers 0.
    #[test]
    fn is_destroyable_is_0_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(is_destroyable(&mut w, c + 1000), [Value::Int(0)]);
    }

    /// 0x00659A5B, 0x00659A93: one object popped and one int pushed, the stack below left alone; with an int on top the
    /// object's pop fails and the call with it (0x00659A64).
    #[test]
    fn is_destroyable_pops_one_object_and_pushes_one_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(top),
                Op::Action {
                    command: IS_DESTROYABLE,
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
        assert_eq!(run(&mut w, Value::Object(p)).unwrap(), [Value::Int(5), Value::Int(1)]);
        assert!(run(&mut w, Value::Int(3)).is_err());
    }
}

/// `ScriptCommand::SETDESTROYABLE` (0x00659AB0): the object and the int popped, the object found by `GetObjectById`
/// (0x005D5BE0), `bDestroyable != 0` stored into its byte +0x2BC; nothing pushed, 0 answered either way.
#[cfg(test)]
mod set_destroyable_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::{DESTROY_OBJECT, IS_DESTROYABLE, SET_DESTROYABLE};
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{call, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn set_destroyable(w: &mut World, o: u32, v: i32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, SET_DESTROYABLE, &[Value::Object(o), Value::Int(v)])
    }

    fn is_destroyable(w: &mut World, o: u32) -> Vec<Value> {
        let hero = w.hero();
        call(w, hero, IS_DESTROYABLE, &[Value::Object(o)])
    }

    fn destroy_object(w: &mut World, o: u32) {
        let hero = w.hero();
        call(w, hero, DESTROY_OBJECT, &[Value::Object(o), Value::Int(0)]);
    }

    /// 0x00659B00: FALSE stored into +0x2BC of a creature or a placeable, which IsDestroyable then reads as 0.
    #[test]
    fn set_destroyable_false_clears_the_flag() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            assert_eq!(set_destroyable(&mut w, o, 0), []);
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(0)], "{o}");
        }
    }

    /// 0x00659B00: TRUE stores 1 again over a cleared flag.
    #[test]
    fn set_destroyable_true_sets_the_flag_again() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        set_destroyable(&mut w, p, 1);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
    }

    /// 0x00659AF8..0x00659AFD: `CMP 0; SETNZ`, so any non-zero int stores the byte 1.
    #[test]
    fn set_destroyable_takes_any_non_zero_as_true() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for v in [5, -1, i32::MIN] {
            set_destroyable(&mut w, p, 0);
            set_destroyable(&mut w, p, v);
            assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)], "{v}");
        }
    }

    /// The destroy event (0x00698A50) reads +0x2BC as it arrives: an object made indestructible survives DestroyObject.
    #[test]
    fn set_destroyable_false_keeps_the_object_from_destroy_object() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        destroy_object(&mut w, p);
        w.destroy_due();
        assert!(w.get(p).is_some());
    }

    /// The flag is read when the event arrives, not when DestroyObject queues it: set TRUE in between, the object goes.
    #[test]
    fn set_destroyable_true_before_the_event_lets_the_object_be_destroyed() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        set_destroyable(&mut w, p, 0);
        destroy_object(&mut w, p);
        set_destroyable(&mut w, p, 1);
        w.destroy_due();
        assert!(w.get(p).is_none());
    }

    /// 0x00659AF6: `GetObjectById` answers null for an area, the module and the party; nothing stored, no error.
    #[test]
    fn set_destroyable_leaves_an_area_the_module_and_the_party_alone() {
        let (mut w, area) = world();
        let module = w.module();
        let party = w.add(ObjectType::Party, "party", "party", OBJECT_INVALID, Vec3::ZERO);
        for o in [area, module, party] {
            assert_eq!(set_destroyable(&mut w, o, 1), [], "{o}");
            assert!(!w.get(o).unwrap().state.contains_key("destroyable"), "{o}");
            assert_eq!(is_destroyable(&mut w, o), [Value::Int(0)], "{o}");
        }
    }

    /// 0x00659AF6 to 0x00659B06: an id not found changes nothing and the call succeeds with nothing pushed.
    #[test]
    fn set_destroyable_does_nothing_for_an_id_not_there() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(set_destroyable(&mut w, c + 1000, 0), []);
        assert_eq!(is_destroyable(&mut w, c), [Value::Int(1)]);
    }

    /// 0x00659ABD, 0x00659ADC: the object popped first, then the int, nothing pushed, the stack below left alone; with
    /// the int on top the object's pop fails and the call with it (0x00659AC4).
    #[test]
    fn set_destroyable_pops_the_object_then_the_int() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let run = |w: &mut World, top: Value, under: Value| {
            let ops = vec![
                Op::Const(Value::Int(5)),
                Op::Const(under),
                Op::Const(top),
                Op::Action {
                    command: SET_DESTROYABLE,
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
        assert!(run(&mut w, Value::Int(0), Value::Object(p)).is_err());
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(1)]);
        let stack = run(&mut w, Value::Object(p), Value::Int(0)).unwrap();
        assert_eq!(stack, [Value::Int(5)]);
        assert_eq!(is_destroyable(&mut w, p), [Value::Int(0)]);
    }
}

/// `ScriptCommand::SETHEALTH` (0x0065A250), SetPlaceableHealth: the object found by `GetObjectById` (0x005D5BE0), its slot
/// 0x124 called with the value's low 16 bits and the flag 1; nothing pushed.
#[cfg(test)]
mod set_health_tests {
    use crate::game::combat::HEALTH;
    use crate::game::effects::DURATION_DEATH;
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_HEALTH, SET_PLACEABLE_HEALTH};
    use crate::scripting::functions::Functions;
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
    use crate::scripting::commands::DEPRECATED_GET_MAX_HEALTH;
    use crate::scripting::functions::Functions;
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
                command: crate::scripting::commands::GET_NAME_STRREF,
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
        use crate::scripting::commands::SET_LOC_NAME;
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

#[cfg(test)]
mod get_m2da_rows_tests {
    use crate::game::effects::TYPE_VISUAL_EFFECT;
    use crate::math::Vec3;
    use crate::scripting::commands::{GET_M2DA_ROW_ID_FROM_ROW_INDEX, GET_M2DA_ROWS};
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::scripting::value::Value;
    use crate::test_support::{creature, world};
    use crate::world::World;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;
    use std::cell::RefCell;
    use std::sync::Arc;

    /// A host whose table 5 has 3 rows and whose table named "named" (number -1) has 8; no other. Each count asked is
    /// written down: (table, file).
    #[derive(Default)]
    struct Rows {
        asked: RefCell<Vec<(i32, String)>>,
    }

    impl crate::world::game::Data for Rows {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_rows(&self, table: i32, file: &str) -> Option<i32> {
            self.asked.borrow_mut().push((table, file.to_owned()));
            match (table, file) {
                (5, _) => Some(3),
                (-1, "named") => Some(8),
                _ => None,
            }
        }
    }

    fn text(s: &str) -> Value {
        Value::String(Arc::from(s))
    }

    /// A script that pushes 9, then calls GetM2DARows with `args` (the first popped first) over `host`, or no tables: whether
    /// it ran to its end, and the stack it leaves.
    fn get_m2da_rows(host: Option<&Rows>, args: &[Value]) -> (bool, Vec<Value>) {
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: GET_M2DA_ROWS,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut world = World::default();
        let mut machine = Machine::default();
        let mut f = Functions::new(&mut world);
        if let Some(host) = host {
            f.data = Some(host);
        }
        let answer = machine.run(&script, &mut f).is_ok();
        (answer, machine.stack().to_vec())
    }

    /// GETM2DAROWS 0x006549D0 pops the table (0x00654A21), then for more than 1 argument the file name (0x00654A53,
    /// `CMP argc,1 / JLE` at 0x00654A41); a call of 1 has the empty name. A failed pop of the name is the command's
    /// error (`JZ` at 0x00654A5A), no table asked and nothing pushed.
    #[test]
    fn get_m2da_rows_0x006549d0_pops_the_file_name_only_for_more_than_one() {
        let host = Rows::default();
        let (answer, one) = get_m2da_rows(Some(&host), &[Value::Int(5)]);
        assert!(answer);
        assert_eq!(one, [Value::Int(9), Value::Int(3)]);
        let (answer, two) = get_m2da_rows(Some(&host), &[Value::Int(5), text("file")]);
        assert!(answer);
        assert_eq!(two, [Value::Int(9), Value::Int(3)]);
        assert_eq!(*host.asked.borrow(), [(5, String::new()), (5, "file".to_owned())]);
        let host = Rows::default();
        let (answer, stack) = get_m2da_rows(Some(&host), &[Value::Int(-1), Value::Int(2)]);
        assert!(!answer);
        assert!(host.asked.borrow().is_empty());
        assert!(!stack.contains(&Value::Int(8)), "{stack:?}");
    }

    /// The table is popped first, an int (StackPopInteger at 0x00654A21): anything else there is the command's error
    /// (0x00654A37), no table asked and no count pushed.
    #[test]
    fn get_m2da_rows_0x006549d0_fails_without_an_int_table() {
        let host = Rows::default();
        let (answer, stack) = get_m2da_rows(Some(&host), &[text("5"), text("named")]);
        assert!(!answer);
        assert!(host.asked.borrow().is_empty());
        assert!(
            !stack.contains(&Value::Int(8)) && !stack.contains(&Value::Int(3)),
            "{stack:?}"
        );
    }

    /// 0x00654A5C-0x00654A82: table -1 is found by the file name (FindTableByName 0x004E0590), any other number by its
    /// number (FindTable 0x004DF580), the name then unused.
    #[test]
    fn get_m2da_rows_0x006549d0_finds_minus_one_by_name_and_others_by_number() {
        let host = Rows::default();
        let (_, named) = get_m2da_rows(Some(&host), &[Value::Int(-1), text("named")]);
        assert_eq!(named, [Value::Int(9), Value::Int(8)]);
        let (_, numbered) = get_m2da_rows(Some(&host), &[Value::Int(5), text("named")]);
        assert_eq!(numbered, [Value::Int(9), Value::Int(3)]);
    }

    /// 0x00654A92, 0x00654A9D, 0x00654ABF: the table's row count is pushed, one int, the arguments gone and the value
    /// beneath kept; the command succeeds.
    #[test]
    fn get_m2da_rows_0x006549d0_pushes_the_tables_row_count() {
        let host = Rows::default();
        let (answer, stack) = get_m2da_rows(Some(&host), &[Value::Int(-1), text("named")]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(8)]);
    }

    /// 0x00654A0B, 0x00654A89: the answer starts at 0, so no table (by number or name, or no tables at all) pushes 0.
    #[test]
    fn get_m2da_rows_0x006549d0_pushes_zero_for_no_table() {
        let host = Rows::default();
        for args in [[Value::Int(6), text("")], [Value::Int(-1), text("other")]] {
            let (answer, stack) = get_m2da_rows(Some(&host), &args);
            assert!(answer);
            assert_eq!(stack, [Value::Int(9), Value::Int(0)], "{args:?}");
        }
        let (answer, stack) = get_m2da_rows(None, &[Value::Int(5)]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(0)]);
    }

    /// A host whose table 5 has the rows of IDs 10, 20 and 30 and whose table named "named" (number -1) has 7 and 8; no
    /// other. Each row asked for is written down: (table, index, file).
    #[derive(Default)]
    struct RowIds {
        asked: RefCell<Vec<(i32, i32, String)>>,
    }

    impl crate::world::game::Data for RowIds {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_row_id(&self, table: i32, index: i32, file: &str) -> Option<i32> {
            self.asked.borrow_mut().push((table, index, file.to_owned()));
            let rows: &[i32] = match (table, file) {
                (5, _) => &[10, 20, 30],
                (-1, "named") => &[7, 8],
                _ => return None,
            };
            rows.get(usize::try_from(index).ok()?).copied()
        }
    }

    /// A script that pushes 9, then calls GetM2DARowIdFromRowIndex with `args` (the first popped first) over `host`, or no
    /// tables: whether it ran to its end, and the stack it leaves.
    fn get_m2da_row_id(host: Option<&RowIds>, args: &[Value]) -> (bool, Vec<Value>) {
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: GET_M2DA_ROW_ID_FROM_ROW_INDEX,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut world = World::default();
        let mut machine = Machine::default();
        let mut f = Functions::new(&mut world);
        if let Some(host) = host {
            f.data = Some(host);
        }
        let answer = machine.run(&script, &mut f).is_ok();
        (answer, machine.stack().to_vec())
    }

    /// GETM2DAROWIDFROMROWINDEX 0x006543B0 pops the table (0x006543F1), the row index (0x0065440D), then for more than 2
    /// arguments the file name (0x00654439, `CMP argc,2 / JLE` at 0x0065441F); a call of 2 has the empty name. One int is
    /// pushed (0x006544AD), the value beneath kept. A failed pop of the index is the command's error (0x00654414), no
    /// table asked and nothing pushed.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_pops_table_index_then_the_name_for_more_than_two() {
        let host = RowIds::default();
        let (answer, three) = get_m2da_row_id(Some(&host), &[Value::Int(5), Value::Int(1), text("file")]);
        assert!(answer);
        assert_eq!(three, [Value::Int(9), Value::Int(20)]);
        let (answer, two) = get_m2da_row_id(Some(&host), &[Value::Int(5), Value::Int(2)]);
        assert!(answer);
        assert_eq!(two, [Value::Int(9), Value::Int(30)]);
        assert_eq!(*host.asked.borrow(), [(5, 1, "file".to_owned()), (5, 2, String::new())]);
        let host = RowIds::default();
        let (answer, stack) = get_m2da_row_id(Some(&host), &[Value::Int(5), text("1"), text("file")]);
        assert!(!answer);
        assert!(host.asked.borrow().is_empty());
        assert!(!stack.contains(&Value::Int(20)), "{stack:?}");
    }

    /// 0x0065445A-0x00654468: a table number other than -1 is found by its number (FindTable 0x004DF580), the name then
    /// unused.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_finds_other_numbers_by_number() {
        let host = RowIds::default();
        for name in ["named", "other", ""] {
            let (answer, stack) = get_m2da_row_id(Some(&host), &[Value::Int(5), Value::Int(0), text(name)]);
            assert!(answer);
            assert_eq!(stack, [Value::Int(9), Value::Int(10)], "{name}");
        }
    }

    /// 0x0065446F-0x0065447D: table -1 is the one named by the file (FindTableByName 0x004E0590).
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_finds_minus_one_by_name() {
        let host = RowIds::default();
        let (answer, stack) = get_m2da_row_id(Some(&host), &[Value::Int(-1), Value::Int(1), text("named")]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(8)]);
    }

    /// 0x0065448A-0x006544A0: the table's getter is asked the "ID" column (hash 0x66FBC936) of the row at the index: index
    /// i, from 0, is the i-th row's ID.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_pushes_the_id_of_the_row_at_the_index() {
        let host = RowIds::default();
        for (index, id) in [(0, 10), (1, 20), (2, 30)] {
            let (answer, stack) = get_m2da_row_id(Some(&host), &[Value::Int(5), Value::Int(index), text("")]);
            assert!(answer);
            assert_eq!(stack, [Value::Int(9), Value::Int(id)], "{index}");
        }
    }

    /// 0x00654484, 0x00654488: the answer starts at -1 and no table skips the getter, so no table (by number or name, or no
    /// tables at all) pushes -1.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_pushes_minus_one_for_no_table() {
        let host = RowIds::default();
        for args in [
            [Value::Int(6), Value::Int(0), text("")],
            [Value::Int(-1), Value::Int(0), text("other")],
        ] {
            let (answer, stack) = get_m2da_row_id(Some(&host), &args);
            assert!(answer);
            assert_eq!(stack, [Value::Int(9), Value::Int(-1)], "{args:?}");
        }
        let (answer, stack) = get_m2da_row_id(None, &[Value::Int(5), Value::Int(0), text("")]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(-1)]);
    }

    /// 0x00654484: an index before the first row or past the last leaves the getter's answer at its -1.
    #[test]
    fn get_m2da_row_id_from_row_index_0x006543b0_pushes_minus_one_for_no_such_row() {
        let host = RowIds::default();
        for index in [-1, 3, 100] {
            let (answer, stack) = get_m2da_row_id(Some(&host), &[Value::Int(5), Value::Int(index), text("")]);
            assert!(answer);
            assert_eq!(stack, [Value::Int(9), Value::Int(-1)], "{index}");
        }
    }

    /// SetPlotGiver(`args`) run over `7` as a script calls it, the arguments pushed last first: whether the run
    /// succeeded, and the stack it leaves.
    fn set_plot_giver(w: &mut World, args: &[Value]) -> (bool, Vec<Value>) {
        let mut ops = vec![Op::Const(Value::Int(7))];
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: crate::scripting::commands::SET_PLOT_GIVER,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    fn plot_giver(w: &World, o: u32) -> Option<i32> {
        w.get(o).unwrap().state.get("plot_giver").copied()
    }

    /// 0x00663EE5 `SETNZ CL`: any non-zero flag, 2 or negative too, is stored as 1 (0x0074E6B0 writes the byte).
    #[test]
    fn set_plot_giver_0x00663e90_stores_any_non_zero_as_one_on_a_creature() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        for v in [1, 2, -5] {
            w.get_mut(c).unwrap().state.remove("plot_giver");
            assert!(set_plot_giver(&mut w, &[Value::Object(c), Value::Int(v)]).0);
            assert_eq!(plot_giver(&w, c), Some(1), "{v}");
        }
    }

    /// 0x0074E6A8..0x0074E6B0: a flag 0 on a plot giver clears it, a creature's and a placeable's.
    #[test]
    fn set_plot_giver_0x00663e90_zero_clears_the_flag() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        for o in [c, p] {
            set_plot_giver(&mut w, &[Value::Object(o), Value::Int(1)]);
            assert_eq!(plot_giver(&w, o), Some(1));
            assert!(set_plot_giver(&mut w, &[Value::Object(o), Value::Int(0)]).0);
            assert_eq!(plot_giver(&w, o), Some(0));
        }
    }

    /// Slot 0x188 of a placeable is `CCPlaceable::ForScript_SetPlotGiver` (0x0074E6A0): its +0x25A set as a creature's.
    #[test]
    fn set_plot_giver_0x00663e90_sets_a_placeables_flag() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        assert!(set_plot_giver(&mut w, &[Value::Object(p), Value::Int(3)]).0);
        assert_eq!(plot_giver(&w, p), Some(1));
    }

    /// 0x00663ED6: `GetObjectById` (0x005D5BE0) finding nothing skips the slot and answers 0: the script goes on.
    #[test]
    fn set_plot_giver_0x00663e90_an_id_no_object_has_is_nothing() {
        let (mut w, _) = world();
        let (ok, stack) = set_plot_giver(&mut w, &[Value::Object(OBJECT_INVALID), Value::Int(1)]);
        assert!(ok);
        assert_eq!(stack, [Value::Int(7)]);
        let (ok, _) = set_plot_giver(&mut w, &[Value::Object(987_654), Value::Int(1)]);
        assert!(ok);
    }

    /// 0x00663ED6: an area, the module and the party are null to `GetObjectById` (0x005D5BE0): no flag.
    #[test]
    fn set_plot_giver_0x00663e90_leaves_an_area_the_module_and_the_party() {
        let (mut w, area) = world();
        for o in [area, w.module(), w.party()] {
            assert!(set_plot_giver(&mut w, &[Value::Object(o), Value::Int(1)]).0);
            assert_eq!(plot_giver(&w, o), None, "{o}");
        }
    }

    /// Only a creature and a placeable carry +0x25A (dev/ledger_notes.csv, 0x006f20a9): a waypoint, a store, an item and
    /// a trigger get no flag.
    #[test]
    fn set_plot_giver_0x00663e90_other_objects_get_no_flag() {
        let (mut w, area) = world();
        for kind in [
            ObjectType::Waypoint,
            ObjectType::Store,
            ObjectType::Item,
            ObjectType::Trigger,
        ] {
            let o = w.add(kind, "o", "o", area, Vec3::ZERO);
            assert!(set_plot_giver(&mut w, &[Value::Object(o), Value::Int(1)]).0);
            assert_eq!(plot_giver(&w, o), None, "{kind:?}");
        }
    }

    /// 0x00663EED: the handler answers 0 and pushes nothing; both arguments are consumed, the stack below left alone.
    #[test]
    fn set_plot_giver_0x00663e90_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (ok, stack) = set_plot_giver(&mut w, &[Value::Object(c), Value::Int(1)]);
        assert!(ok);
        assert_eq!(stack, [Value::Int(7)]);
    }

    /// A host of two plots, each found by its GUID or its resref exactly (`PlotManager::FindPlot` 0x0075E850): "GUIDX"
    /// (plt_x) whose flag 1's journal text is strref 10, holding `text`, flag 2 with no text and flag 3 a strref the table
    /// lacks; and "GUIDY" (plt_y) whose flag 1's text, strref 20, is "<summary>y</summary>".
    struct Plots {
        text: String,
    }

    impl Data for Plots {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn string(&self, id: i32) -> Option<String> {
            match id {
                10 => Some(self.text.clone()),
                20 => Some("<summary>y</summary>".into()),
                _ => None,
            }
        }
        fn plot(&self, plot: &str) -> Option<Arc<crate::world::plots::PlotData>> {
            let flag = |id: i32, journal: u32| crate::world::plots::PlotFlagData {
                id,
                journal,
                ..crate::world::plots::PlotFlagData::default()
            };
            let (guid, resref, flags) = match plot {
                "GUIDX" | "plt_x" => ("GUIDX", "plt_x", vec![flag(1, 10), flag(2, u32::MAX), flag(3, 99)]),
                "GUIDY" | "plt_y" => ("GUIDY", "plt_y", vec![flag(1, 20)]),
                _ => return None,
            };
            Some(Arc::new(crate::world::plots::PlotData {
                guid: guid.into(),
                resref: resref.into(),
                flags,
                ..crate::world::plots::PlotData::default()
            }))
        }
    }

    /// GetPlotSummary(`args`) run over `7` as a script calls it, the arguments pushed last first, flag 10's text `text`:
    /// whether the run succeeded, and the stack it leaves.
    fn get_plot_summary_run(text: &str, args: &[Value]) -> (bool, Vec<Value>) {
        let (mut w, _) = world();
        let host = Plots { text: text.into() };
        let mut ops = vec![Op::Const(Value::Int(7))];
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: crate::scripting::commands::GET_PLOT_SUMMARY,
            args: 2,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(&mut w);
        f.data = Some(&host);
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// GetPlotSummary of plt_x's flag 1 whose text is `text`: the string it answers.
    fn plot_summary_of(text: &str) -> String {
        let (ok, stack) = get_plot_summary_run(text, &[Value::String(Arc::from("plt_x")), Value::Int(1)]);
        assert!(ok);
        match &stack[..] {
            [Value::Int(7), Value::String(s)] => s.to_string(),
            other => panic!("{other:?}"),
        }
    }

    /// 0x0066425F: substr from the open tag's end (open + 9, the size at 0x00C34B78) for close - (open + 9) units.
    #[test]
    fn get_plot_summary_0x006640b0_answers_the_text_between_the_tags() {
        assert_eq!(plot_summary_of("Intro <summary>The gist.</summary> more"), "The gist.");
    }

    /// 0x00664246 and 0x0066424A: either tag missing pushes L"" (0x006642C3).
    #[test]
    fn get_plot_summary_0x006640b0_a_missing_tag_answers_empty() {
        for text in ["no tags", "<summary>unclosed", "unopened</summary>", ""] {
            assert_eq!(plot_summary_of(text), "", "{text:?}");
        }
    }

    /// 0x00664256: a close tag before the open one wraps the unsigned count, which substr clamps: the rest after the open tag.
    #[test]
    fn get_plot_summary_0x006640b0_a_close_tag_first_answers_the_rest_after_the_open_tag() {
        assert_eq!(plot_summary_of("a</summary> x <summary>abc"), "abc");
    }

    /// 0x00664256: the tags back to back give a count of 0.
    #[test]
    fn get_plot_summary_0x006640b0_adjacent_tags_answer_empty() {
        assert_eq!(plot_summary_of("x<summary></summary>y"), "");
    }

    /// 0x0066422A and 0x0066423C: `std::wstring::find` from position 0 gives each tag's first place, and the substr at
    /// 0x0066425F cuts between those two, so the answer is the text inside the first pair.
    #[test]
    fn get_plot_summary_0x006640b0_the_first_tags_are_the_ones_cut() {
        assert_eq!(plot_summary_of("<summary>one</summary><summary>two</summary>"), "one");
        assert_eq!(plot_summary_of("<summary>a<summary>b</summary>"), "a<summary>b");
    }

    /// 0x0075F520 leaves the default LocString, and `LocString::GetText` (0x004D1EB0) gives "": no plot, no such flag, a flag
    /// with no journal text, or a strref the table lacks answers "".
    #[test]
    fn get_plot_summary_0x006640b0_no_text_answers_empty() {
        for (plot, flag) in [("plt_none", 1), ("plt_x", 4), ("plt_x", 2), ("plt_x", 3)] {
            let (ok, stack) = get_plot_summary_run(
                "<summary>s</summary>",
                &[Value::String(Arc::from(plot)), Value::Int(flag)],
            );
            assert!(ok);
            assert_eq!(stack, [Value::Int(7), Value::String(Arc::from(""))], "{plot} {flag}");
        }
    }

    /// `FindPlot` (0x0075E850): the plot is found by its GUID or its resref, and the flag's text is that plot's own.
    #[test]
    fn get_plot_summary_0x006640b0_finds_the_plot_by_guid_or_resref() {
        let text = "<summary>x</summary>";
        for (plot, want) in [("GUIDX", "x"), ("plt_x", "x"), ("GUIDY", "y"), ("plt_y", "y")] {
            let (ok, stack) = get_plot_summary_run(text, &[Value::String(Arc::from(plot)), Value::Int(1)]);
            assert!(ok);
            assert_eq!(stack, [Value::Int(7), Value::String(Arc::from(want))], "{plot}");
        }
    }

    /// 0x00664100 then 0x00664132: the plot string is popped first, then the flag; one string pushed. An int on top fails the
    /// string pop and the call (0xFFFFFD81 at 0x0066411D).
    #[test]
    fn get_plot_summary_0x006640b0_pops_the_plot_then_the_flag_and_pushes_one_string() {
        let (ok, stack) = get_plot_summary_run(
            "<summary>s</summary>",
            &[Value::String(Arc::from("plt_x")), Value::Int(1)],
        );
        assert!(ok);
        assert_eq!(stack, [Value::Int(7), Value::String(Arc::from("s"))]);
        let (ok, _) = get_plot_summary_run(
            "<summary>s</summary>",
            &[Value::Int(1), Value::String(Arc::from("plt_x"))],
        );
        assert!(!ok);
    }

    /// `std::wstring::find` and `substr` (0x004C0F70, 0x004C3250) count UTF-16 units: text outside ASCII, before and inside
    /// the tags, is cut at the tags all the same.
    #[test]
    fn get_plot_summary_0x006640b0_keeps_text_outside_ascii_whole() {
        assert_eq!(
            plot_summary_of("Ära 😀 <summary>Zwölf 😀 Ölfässer</summary> é"),
            "Zwölf 😀 Ölfässer"
        );
    }

    /// A visual effect (type 4) held by `objects` with `vectors`, as its handle.
    fn visual_effect(w: &mut World, kind: i32, objects: Vec<u32>, vectors: Vec<Vec3>) -> Value {
        let id = w.keep(crate::world::state::engine_structures::EngineData::Effect(
            crate::game::effects::EffectData {
                kind,
                objects,
                vectors,
                ..crate::game::effects::EffectData::default()
            },
        ));
        Value::Engine(crate::scripting::value::Engine {
            kind: crate::game::effects::EFFECT,
            id,
        })
    }

    /// GetVisualEffectLocation(`arg`) run over `7` as a script calls it: whether the run succeeded, and the stack it leaves.
    fn get_visual_effect_location_run(w: &mut World, arg: Value) -> (bool, Vec<Value>) {
        let ops = vec![
            Op::Const(Value::Int(7)),
            Op::Const(arg),
            Op::Action {
                command: crate::scripting::commands::GET_VISUAL_EFFECT_LOCATION,
                args: 1,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        let ok = machine.run(&script, &mut f).is_ok();
        (ok, machine.stack().to_vec())
    }

    /// The location GetVisualEffectLocation answers for `effect`.
    fn visual_effect_location(w: &mut World, effect: Value) -> crate::game::commands::Location {
        let (ok, stack) = get_visual_effect_location_run(w, effect);
        assert!(ok);
        match &stack[..] {
            [Value::Int(7), Value::Engine(crate::scripting::value::Engine { id, .. })] => match w.engine(*id) {
                Some(crate::world::state::engine_structures::EngineData::Location(l)) => *l,
                d => panic!("{d:?}"),
            },
            other => panic!("{other:?}"),
        }
    }

    /// 0x006647AD to 0x006647CC: an object's +0x120, +0x130 as it is (a tilt kept) and its area +0x254.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_objects_place_area_and_raw_orientation() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        w.get_mut(c).unwrap().orientation = Vec3::new(0.0, 0.6, 0.8);
        let e = visual_effect(&mut w, crate::game::effects::TYPE_VISUAL_EFFECT, vec![c], vec![]);
        let l = visual_effect_location(&mut w, e);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(1.0, 2.0, 3.0), Some(Vec3::new(0.0, 0.6, 0.8)))
        );
    }

    /// 0x00664766 to 0x00664786: an area holder gives the area, vector 0 as the position and vector 1 as the orientation.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_area_gives_the_effects_vectors() {
        let (mut w, area) = world();
        let e = visual_effect(
            &mut w,
            crate::game::effects::TYPE_VISUAL_EFFECT,
            vec![area],
            vec![Vec3::new(3.0, 4.0, 5.0), Vec3::new(0.0, 0.6, 0.8)],
        );
        let l = visual_effect_location(&mut w, e);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(3.0, 4.0, 5.0), Some(Vec3::new(0.0, 0.6, 0.8)))
        );
    }

    /// 0x00664766 with `GetVector` 0x00A59F10: a vector the effect lacks is (0, 0, 0), the area still given.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_areas_missing_vectors_are_zero() {
        let (mut w, area) = world();
        let e = visual_effect(&mut w, TYPE_VISUAL_EFFECT, vec![area], vec![Vec3::new(3.0, 4.0, 5.0)]);
        let l = visual_effect_location(&mut w, e);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (area, Vec3::new(3.0, 4.0, 5.0), Some(Vec3::ZERO))
        );
    }

    /// 0x00664749: an effect of any type but 4 gives the default location (0x007ABD00).
    #[test]
    fn get_visual_effect_location_0x006646b0_another_effect_type_is_the_default() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        for kind in [0, 1, 3, 5, 1013] {
            let e = visual_effect(&mut w, kind, vec![c], vec![]);
            assert_eq!(
                visual_effect_location(&mut w, e),
                crate::game::commands::Location::empty(),
                "{kind}"
            );
        }
    }

    /// 0x0066479E: a holder no longer there gives the default location.
    #[test]
    fn get_visual_effect_location_0x006646b0_a_holder_gone_is_the_default() {
        let (mut w, _) = world();
        let e = visual_effect(
            &mut w,
            crate::game::effects::TYPE_VISUAL_EFFECT,
            vec![987_654],
            vec![Vec3::new(1.0, 1.0, 1.0)],
        );
        assert_eq!(
            visual_effect_location(&mut w, e),
            crate::game::commands::Location::empty()
        );
    }

    /// 0x006647AB: AsCCObject (slot 0x18) is null for the module and the party: the default location.
    #[test]
    fn get_visual_effect_location_0x006646b0_the_module_and_the_party_are_the_default() {
        let (mut w, _) = world();
        for o in [w.module(), w.party()] {
            let e = visual_effect(
                &mut w,
                crate::game::effects::TYPE_VISUAL_EFFECT,
                vec![o],
                vec![Vec3::new(1.0, 1.0, 1.0); 2],
            );
            assert_eq!(
                visual_effect_location(&mut w, e),
                crate::game::commands::Location::empty(),
                "{o}"
            );
        }
    }

    /// 0x006647C1 `TEST ESI, ESI`: only an area id of 0 is refused, so an object in no area (+0x254 = -1, 0x00697079)
    /// still gives its position and orientation, the area OBJECT_INVALID.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_object_in_no_area_keeps_its_place() {
        let (mut w, _) = world();
        let o = w.add(
            ObjectType::Placeable,
            "p",
            "p",
            OBJECT_INVALID,
            Vec3::new(4.0, 5.0, 6.0),
        );
        w.get_mut(o).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let e = visual_effect(&mut w, crate::game::effects::TYPE_VISUAL_EFFECT, vec![o], vec![]);
        let l = visual_effect_location(&mut w, e);
        assert_eq!(
            (l.area, l.position, l.orientation),
            (OBJECT_INVALID, Vec3::new(4.0, 5.0, 6.0), Some(Vec3::new(0.0, 1.0, 0.0)))
        );
    }

    /// 0x00664751 then 0x0066479E: an effect with no object 0 finds no holder: the default location.
    #[test]
    fn get_visual_effect_location_0x006646b0_an_effect_never_applied_is_the_default() {
        let (mut w, _) = world();
        let e = visual_effect(&mut w, crate::game::effects::TYPE_VISUAL_EFFECT, vec![], vec![]);
        assert_eq!(
            visual_effect_location(&mut w, e),
            crate::game::commands::Location::empty()
        );
    }

    /// 0x00664717 and 0x006647D8: the effect is popped and one location pushed, the stack below kept; anything else on top
    /// fails the pop and the call (0x0066471E).
    #[test]
    fn get_visual_effect_location_0x006646b0_pops_an_effect_and_pushes_one_location() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let e = visual_effect(&mut w, crate::game::effects::TYPE_VISUAL_EFFECT, vec![c], vec![]);
        let (ok, stack) = get_visual_effect_location_run(&mut w, e);
        assert!(ok);
        assert!(matches!(
            &stack[..],
            [Value::Int(7), Value::Engine(crate::scripting::value::Engine { kind, .. })] if *kind == crate::game::commands::LOCATION
        ));
        let (ok, _) = get_visual_effect_location_run(&mut w, Value::Int(1));
        assert!(!ok);
    }

    /// 0x00663E9D then 0x00663EBC: the object is popped first, then the integer; either pop failing is the error
    /// 0xFFFFFD81 (0x00663EA6), so the arguments the other way round fail the call and set nothing.
    #[test]
    fn set_plot_giver_0x00663e90_pops_the_object_then_the_integer() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let (ok, _) = set_plot_giver(&mut w, &[Value::Int(1), Value::Object(c)]);
        assert!(!ok);
        assert_eq!(plot_giver(&w, c), None);
    }

    /// SetName (0x0066BA00): its call, the object then the name as the script gives them (StackPopObject at 0x0066BA53,
    /// StackPopString at 0x0066BA7A).
    fn set_name(w: &mut World, o: u32, name: &str) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::SET_NAME,
            &[Value::Object(o), Value::String(Arc::from(name))],
        )
    }

    /// The object's name as SetName left it (`LocString::SetText` 0x004D1BB0, its plain text).
    fn name_of(w: &World, o: u32) -> Option<&str> {
        w.get(o).and_then(|o| o.strings.get("name")).map(String::as_str)
    }

    /// 0x0066BA53 then 0x0066BA7A: the object first, the name second; the name becomes the object's plain text
    /// (`LocString::SetText` at 0x0066BAF4), which GetName answers.
    #[test]
    fn set_name_0x0066ba00_pops_the_object_then_the_name_and_names_it() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        set_name(&mut w, c, "Alistair");
        assert_eq!(name_of(&w, c), Some("Alistair"));
        let hero = w.hero();
        let got = crate::test_support::call(&mut w, hero, crate::scripting::commands::GET_NAME, &[Value::Object(c)]);
        assert_eq!(got, [Value::String(Arc::from("Alistair"))]);
        set_name(&mut w, c, "Loghain");
        assert_eq!(name_of(&w, c), Some("Loghain"));
    }

    /// `GetObjectById` (0x005D5BE0, at 0x0066BAA2) answers null for an area, the module, the party and an id of nothing: the
    /// `JZ` at 0x0066BAAB names none of them, an area tagged as the dog not giving the party its dog's name either.
    #[test]
    fn set_name_0x0066ba00_names_no_area_module_party_or_missing_id() {
        let (mut w, _) = world();
        let tagged_area = w.add(ObjectType::Area, super::DOG_TAG, super::DOG_TAG, w.module(), Vec3::ZERO);
        for o in [tagged_area, w.module(), w.party()] {
            set_name(&mut w, o, "Barkspawn");
            assert_eq!(name_of(&w, o), None, "{o}");
        }
        set_name(&mut w, 0x7FFF_0000, "Barkspawn");
        assert_eq!(w.party_state.names.dog, "");
    }

    /// 0x0066BAB8: the tag compared, with case, against "gen00fl_dog" (0x00B05EF8); equal, the party's dog name (+0x48C) is
    /// the name too (0x0066BADB), and the object is named all the same (0x0066BAF4).
    #[test]
    fn set_name_0x0066ba00_the_dog_names_the_party_dog_and_itself() {
        let (mut w, area) = world();
        let dog = w.add(ObjectType::Creature, super::DOG_TAG, "c", area, Vec3::ZERO);
        set_name(&mut w, dog, "Barkspawn");
        assert_eq!(w.party_state.names.dog, "Barkspawn");
        assert_eq!(name_of(&w, dog), Some("Barkspawn"));
    }

    /// 0x0066BABF: any other tag, one differing only in case too, skips the party: its dog name is kept, the object named.
    #[test]
    fn set_name_0x0066ba00_another_tag_leaves_the_party_dog_name() {
        let (mut w, area) = world();
        w.party_state.names.dog = "Hound".into();
        let other = creature(&mut w, area, 0, Vec3::ZERO);
        let upper = w.add(ObjectType::Creature, "GEN00FL_DOG", "c", area, Vec3::ZERO);
        for o in [other, upper] {
            set_name(&mut w, o, "Rex");
            assert_eq!(name_of(&w, o), Some("Rex"));
        }
        assert_eq!(w.party_state.names.dog, "Hound");
    }

    /// 0x0066BB0F: the handler answers 0 with nothing pushed.
    #[test]
    fn set_name_0x0066ba00_pushes_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        assert!(set_name(&mut w, c, "Rex").is_empty());
    }

    /// A host whose appearance table gives every row the `MeleeRingOffset` `.0` and lacks every other column and table.
    struct RingOffset(f32);

    impl Data for RingOffset {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, column: &str, _: i32, _: &str) -> Option<f32> {
            (column == "MeleeRingOffset").then_some(self.0)
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// GetMeleeRingPosition (0x0066CAC0) of `o` and `ring`, the object then the index as the script gives them
    /// (StackPopObject at 0x0066CADC, StackPopInteger at 0x0066CB03), over `host`: the stack it leaves.
    fn ring_position(w: &mut World, o: u32, ring: i32, host: Option<&dyn Data>) -> Vec<Value> {
        let ops = vec![
            Op::Const(Value::Int(ring)),
            Op::Const(Value::Object(o)),
            Op::Action {
                command: crate::scripting::commands::GET_MELEE_RING_POSITION,
                args: 2,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        let mut f = Functions::new(w);
        f.data = host;
        machine.run(&script, &mut f).unwrap();
        machine.stack().to_vec()
    }

    fn floats(v: Vec3) -> Vec<Value> {
        vec![Value::Float(v.x), Value::Float(v.y), Value::Float(v.z)]
    }

    /// 0x0066CADC then 0x0066CB03: the object is the cell on top, the index under it; the creature's ring 0 is answered.
    #[test]
    fn get_melee_ring_position_0x0066cac0_pops_the_object_then_the_index() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(1.0, 2.0, 3.0)));
    }

    /// `MeleeRings::At` (0x007CCC30, at 0x0066CB4F): ring 0's centre, its position plus its offset (the clamped
    /// `MeleeRingOffset` times the share at 0x00B0F500) along its orientation.
    #[test]
    fn get_melee_ring_position_0x0066cac0_answers_the_rings_centre() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        w.get_mut(c).unwrap().orientation = Vec3::new(0.0, 1.0, 0.0);
        let host = RingOffset(0.5);
        let offset = 0.5 * crate::game::combat::melee_ring::OFFSET_SHARE;
        assert_eq!(
            ring_position(&mut w, c, 0, Some(&host)),
            floats(Vec3::new(1.0, 2.0 + offset, 3.0))
        );
    }

    /// 0x0066CB54..0x0066CB61 read the ring's stored centre (its +0..+8), which only `UpdateMeleeRingCentre` (0x006A3060)
    /// writes: a creature moved since keeps the centre last made, until it is made again.
    #[test]
    fn get_melee_ring_position_0x0066cac0_answers_the_centre_last_made() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        crate::game::combat::melee_ring::update_melee_ring_centre(&mut w, c);
        w.get_mut(c).unwrap().position = Vec3::new(7.0, 8.0, 9.0);
        assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(1.0, 2.0, 3.0)));
        crate::game::combat::melee_ring::update_melee_ring_centre(&mut w, c);
        assert_eq!(ring_position(&mut w, c, 0, None), floats(Vec3::new(7.0, 8.0, 9.0)));
    }

    /// The `JNC` at 0x0066CB4C: an index not below the ring count, compared unsigned, gives (0, 0, 0); -1 too.
    #[test]
    fn get_melee_ring_position_0x0066cac0_an_index_past_the_rings_is_zero() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        for ring in [1, 2, -1, i32::MIN] {
            assert_eq!(ring_position(&mut w, c, ring, None), floats(Vec3::ZERO), "{ring}");
        }
    }

    /// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066CB2C: a placeable, an area, the module, the party and an id of
    /// nothing give (0, 0, 0).
    #[test]
    fn get_melee_ring_position_0x0066cac0_anything_not_a_creature_is_zero() {
        let (mut w, area) = world();
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(4.0, 5.0, 6.0));
        for o in [p, area, w.module(), w.party(), 0x7FFF_0000] {
            assert_eq!(ring_position(&mut w, o, 0, None), floats(Vec3::ZERO), "{o}");
        }
    }

    /// StackPushVector (0x0066CB7D) on both paths: one vector, its three floats and nothing more, found or not.
    #[test]
    fn get_melee_ring_position_0x0066cac0_pushes_one_vector() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 2.0, 3.0));
        assert_eq!(ring_position(&mut w, c, 0, None).len(), 3);
        assert_eq!(ring_position(&mut w, c, 5, None).len(), 3);
        assert_eq!(ring_position(&mut w, OBJECT_INVALID, 0, None).len(), 3);
    }

    /// IsInTrigger (`ScriptCommand::INTRIGGER` 0x0066DA90) of `o` and `trigger`, the object then the trigger as the script gives
    /// them (StackPopObject at 0x0066DA9D, then at 0x0066DABC): the stack it leaves.
    fn in_trigger(w: &mut World, o: u32, trigger: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::IS_IN_TRIGGER,
            &[Value::Object(o), Value::Object(trigger)],
        )
    }

    /// 0x0066DA9D then 0x0066DABC: the object is the cell on top, the trigger under it; asked the other way round, the
    /// trigger is no creature and answers 0.
    #[test]
    fn is_in_trigger_0x0066da90_pops_the_object_then_the_trigger() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.regions.push(t);
        assert_eq!(in_trigger(&mut w, c, t), [Value::Int(1)]);
        assert_eq!(in_trigger(&mut w, t, c), [Value::Int(0)]);
    }

    /// `Core::VectorContains` (0x008663A0, at 0x0066DAEA) over the creature's +0xBA8 as it stands: 0 before the trigger is
    /// listed, 1 while it is, 0 once it is taken out.
    #[test]
    fn is_in_trigger_0x0066da90_answers_the_creatures_trigger_list() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let other = w.add(ObjectType::Trigger, "u", "u", area, Vec3::ZERO);
        assert_eq!(in_trigger(&mut w, c, t), [Value::Int(0)]);
        w.get_mut(c).unwrap().creature.regions.extend([other, t]);
        assert_eq!(in_trigger(&mut w, c, t), [Value::Int(1)]);
        w.get_mut(c).unwrap().creature.regions.retain(|&r| r != t);
        assert_eq!(in_trigger(&mut w, c, t), [Value::Int(0)]);
        assert_eq!(in_trigger(&mut w, c, other), [Value::Int(1)]);
    }

    /// The id is not looked up (no `GetObjectById` of it): an area of effect listed answers 1 as a trigger does, an id of
    /// nothing listed answers 1 too, and one not listed 0.
    #[test]
    fn is_in_trigger_0x0066da90_any_listed_id_is_in() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        let gone = 0x7FFF_0000;
        w.get_mut(c).unwrap().creature.regions.extend([aoe, gone]);
        assert_eq!(in_trigger(&mut w, c, aoe), [Value::Int(1)]);
        assert_eq!(in_trigger(&mut w, c, gone), [Value::Int(1)]);
        assert_eq!(in_trigger(&mut w, c, 0x7FFF_0001), [Value::Int(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066DAD9: a placeable, a trigger, an area, the module, the party
    /// and an id of nothing answer 0, whatever they hold.
    #[test]
    fn is_in_trigger_0x0066da90_anything_not_a_creature_is_in_none() {
        let (mut w, area) = world();
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        w.get_mut(p).unwrap().creature.regions.push(t);
        for o in [p, t, area, w.module(), w.party(), 0x7FFF_0000] {
            assert_eq!(in_trigger(&mut w, o, t), [Value::Int(0)], "{o}");
        }
    }

    /// StackPushInteger (0x0066DAF9) on both paths: one int and nothing more, found or not.
    #[test]
    fn is_in_trigger_0x0066da90_pushes_one_int() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let t = w.add(ObjectType::Trigger, "t", "t", area, Vec3::ZERO);
        assert_eq!(in_trigger(&mut w, c, t).len(), 1);
        w.get_mut(c).unwrap().creature.regions.push(t);
        assert_eq!(in_trigger(&mut w, c, t).len(), 1);
        assert_eq!(in_trigger(&mut w, OBJECT_INVALID, t).len(), 1);
    }

    /// `ScriptCommand::IsPerceivingOrInAOE` (0x0066E040) as `command` (IsPerceiving or IsInAOE) of `o` and `other`, the creature
    /// then the other id as the script gives them (StackPopObject at 0x0066E051, then at 0x0066E071): the stack it leaves.
    fn perceiving_or_in_aoe(w: &mut World, command: u16, o: u32, other: u32) -> Vec<Value> {
        let hero = w.hero();
        crate::test_support::call(w, hero, command, &[Value::Object(o), Value::Object(other)])
    }

    /// The two commands the handler serves: the one 0xAA names (the `CMP` at 0x0066E08E) and IsInAOE.
    const PERCEIVING_OR_IN_AOE: [u16; 2] = [
        crate::scripting::commands::IS_PERCEIVING,
        crate::scripting::commands::IS_IN_AOE,
    ];

    /// 0x0066E051 then 0x0066E071: the creature is the cell on top, the other id under it; asked the other way round, the
    /// other creature's own (empty) lists are read.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_pops_the_creature_then_the_other() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.perceived.push(b);
        w.get_mut(c).unwrap().creature.regions.push(b);
        for command in PERCEIVING_OR_IN_AOE {
            assert_eq!(
                perceiving_or_in_aoe(&mut w, command, c, b),
                [Value::Int(1)],
                "{command}"
            );
            assert_eq!(
                perceiving_or_in_aoe(&mut w, command, b, c),
                [Value::Int(0)],
                "{command}"
            );
        }
    }

    /// IsPerceiving (0xAA): `std::set::Contains` (0x008704D0, at 0x0066E0AB) over the creature's perceived set (+0xC18) as
    /// it stands: 0 before the other is in it, 1 while it is, 0 once it is out.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_is_perceiving_reads_the_perceived_set() {
        use crate::scripting::commands::IS_PERCEIVING;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let d = creature(&mut w, area, 0, Vec3::ZERO);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [Value::Int(0)]);
        w.get_mut(c).unwrap().creature.perceived.extend([b, d]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [Value::Int(1)]);
        w.get_mut(c).unwrap().creature.perceived.retain(|&x| x != b);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, b), [Value::Int(0)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, d), [Value::Int(1)]);
    }

    /// IsPerceiving looks the other id up in the set alone (no `GetCreatureById` of it): an id listed answers 1 though it is
    /// a placeable or names nothing, as one whose creature is gone does.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_the_perceived_id_is_not_looked_up() {
        use crate::scripting::commands::IS_PERCEIVING;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let gone = 0x7FFF_0000;
        w.get_mut(c).unwrap().creature.perceived.extend([p, gone]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, p), [Value::Int(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, gone), [Value::Int(1)]);
        assert_eq!(
            perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, 0x7FFF_0001),
            [Value::Int(0)]
        );
    }

    /// The `JNZ` at 0x0066E09A: IsInAOE reads the trigger and area-of-effect list (+0xBA8, `IsInsideTriggerOrAOE` 0x006AE2B0),
    /// IsPerceiving the perceived set; an id in one list only is in for its own command alone.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_each_command_reads_its_own_list() {
        use crate::scripting::commands::{IS_IN_AOE, IS_PERCEIVING};
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        let seen = creature(&mut w, area, 0, Vec3::ZERO);
        w.get_mut(c).unwrap().creature.regions.push(aoe);
        w.get_mut(c).unwrap().creature.perceived.push(seen);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [Value::Int(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, aoe), [Value::Int(0)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_PERCEIVING, c, seen), [Value::Int(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, seen), [Value::Int(0)]);
    }

    /// IsInAOE (the `JNZ` at 0x0066E09A into `IsInsideTriggerOrAOE` 0x006AE2B0): the creature's +0xBA8 list as it stands,
    /// 0 before the id is in it, 1 while it is, 0 once it is out; the id is not looked up, so one naming nothing is in too.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_is_in_aoe_reads_the_trigger_and_aoe_list() {
        use crate::scripting::commands::IS_IN_AOE;
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let aoe = w.add(ObjectType::AreaOfEffect, "a", "a", area, Vec3::ZERO);
        let nothing = 0x7FFF_0000;
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [Value::Int(0)]);
        w.get_mut(c).unwrap().creature.regions.extend([aoe, nothing]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [Value::Int(1)]);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, nothing), [Value::Int(1)]);
        w.get_mut(c).unwrap().creature.regions.retain(|&x| x != aoe);
        assert_eq!(perceiving_or_in_aoe(&mut w, IS_IN_AOE, c, aoe), [Value::Int(0)]);
    }

    /// `GetCreatureById` (0x005D58C0) null, the `JZ` at 0x0066E08C: for either command a placeable, an area, the module,
    /// the party and an id of nothing answer 0, whatever their lists hold.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_anything_not_a_creature_answers_0() {
        let (mut w, area) = world();
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let x = w.get_mut(p).unwrap();
        x.creature.perceived.push(b);
        x.creature.regions.push(b);
        for command in PERCEIVING_OR_IN_AOE {
            for o in [p, area, w.module(), w.party(), 0x7FFF_0000] {
                assert_eq!(
                    perceiving_or_in_aoe(&mut w, command, o, b),
                    [Value::Int(0)],
                    "{command} {o}"
                );
            }
        }
    }

    /// StackPushInteger (0x0066E0C4) on every path: one int and nothing more.
    #[test]
    fn is_perceiving_or_in_aoe_0x0066e040_pushes_one_int() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        for command in PERCEIVING_OR_IN_AOE {
            assert_eq!(perceiving_or_in_aoe(&mut w, command, c, b).len(), 1);
            w.get_mut(c).unwrap().creature.perceived.push(b);
            w.get_mut(c).unwrap().creature.regions.push(b);
            assert_eq!(perceiving_or_in_aoe(&mut w, command, c, b).len(), 1);
            assert_eq!(perceiving_or_in_aoe(&mut w, command, OBJECT_INVALID, b).len(), 1);
        }
    }

    /// `o` joins `team` as a script does it (SetTeamID 0x0065BC30: `RemoveObjectFromTeam` 0x00687A50, then `AddObjectToTeam`
    /// 0x00687980 at the list's back).
    fn join_team(w: &mut World, o: u32, team: i32) {
        let hero = w.hero();
        crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::SET_TEAM_ID,
            &[Value::Object(o), Value::Int(team)],
        );
    }

    /// `CCArea::GetTeam` (0x0066E3D0) as GETTEAM (0x0066E570) reaches it, over the current area: the members of `team` of
    /// the type `kind` (an `OBJECT_TYPE_*` bit), in the list's order.
    fn team_members(w: &mut World, team: i32, kind: ObjectType) -> Vec<u32> {
        let hero = w.hero();
        let got = crate::test_support::call(
            w,
            hero,
            crate::scripting::commands::GET_TEAM,
            &[Value::Int(team), Value::Int(kind.bit())],
        );
        match got.as_slice() {
            [Value::Array(_, members)] => members
                .to_vec()
                .iter()
                .map(|v| match v {
                    Value::Object(o) => *o,
                    v => panic!("a member that is no object: {v:?}"),
                })
                .collect(),
            other => panic!("GetTeam answers one array, not {other:?}"),
        }
    }

    /// `MapFindValue` (0x005D0AB0) finds the team's vector, which `AddObjectToTeam` (0x00687980) fills at the back: the
    /// members in the order they joined, not their ids'.
    #[test]
    fn get_team_0x0066e3d0_lists_the_members_in_join_order() {
        let (mut w, area) = world();
        let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        for o in [c, a, b] {
            join_team(&mut w, o, 7);
        }
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c, a, b]);
    }

    /// `GetTeamMapForType` (0x006863C0): one map per object type, so the same team number of another type is another
    /// list.
    #[test]
    fn get_team_0x0066e3d0_keeps_each_types_teams_apart() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, p, 7);
        join_team(&mut w, c, 7);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [c]);
        assert_eq!(team_members(&mut w, 7, ObjectType::Placeable), [p]);
    }

    /// `MapFindValue`'s miss (0x005D0B04, the map's own default slot): a team no object joined is the empty list, team -1
    /// too, which `AddObjectToTeam` never keeps.
    #[test]
    fn get_team_0x0066e3d0_a_team_nobody_joined_is_empty() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let d = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, c, 7);
        join_team(&mut w, d, -1);
        assert!(team_members(&mut w, 9, ObjectType::Creature).is_empty());
        assert!(team_members(&mut w, -1, ObjectType::Creature).is_empty());
    }

    /// `RemoveObjectFromTeam` (0x00687A50): a member that leaves is out of the list; joining again puts it at the back.
    #[test]
    fn get_team_0x0066e3d0_a_member_that_leaves_is_out_and_rejoins_last() {
        let (mut w, area) = world();
        let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        for o in [a, b, c] {
            join_team(&mut w, o, 7);
        }
        join_team(&mut w, a, 3);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [b, c]);
        assert_eq!(team_members(&mut w, 3, ObjectType::Creature), [a]);
        join_team(&mut w, a, 7);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [b, c, a]);
        assert!(team_members(&mut w, 3, ObjectType::Creature).is_empty());
    }

    /// The maps are the area's own (+0x218): a member of the same team and type in another area is not in this area's list.
    #[test]
    fn get_team_0x0066e3d0_reads_only_the_area_asked() {
        let (mut w, area) = world();
        let other_area = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = creature(&mut w, area, 0, Vec3::ZERO);
        let there = creature(&mut w, other_area, 0, Vec3::ZERO);
        join_team(&mut w, there, 7);
        join_team(&mut w, here, 7);
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [here]);
    }

    /// `CCArea::AddObjectToTeam` (0x00687980): team -1 returns at once (`CMP EBP, -1; JZ` at 0x006879AB): the object is
    /// on no list, -1's or another team's.
    #[test]
    fn add_object_to_team_0x00687980_team_minus_one_is_kept_nowhere() {
        let (mut w, area) = world();
        let a = creature(&mut w, area, 0, Vec3::ZERO);
        let b = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, a, 7);
        join_team(&mut w, b, -1);
        assert!(team_members(&mut w, -1, ObjectType::Creature).is_empty());
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [a]);
    }

    /// `CCArea::AddObjectToTeam` (0x00687980): any other team gets the id pushed at the back of its list (`push_back` at
    /// 0x00687A2A), so the list is in join order, not id order.
    #[test]
    fn add_object_to_team_0x00687980_pushes_at_the_back() {
        let (mut w, area) = world();
        let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        join_team(&mut w, b, 4);
        join_team(&mut w, c, 4);
        join_team(&mut w, a, 4);
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [b, c, a]);
    }

    /// GETTEAM (0x0066E570) run by the hero over `cells` (the first on top) with `args` arguments: the script's answer and
    /// the stack it leaves.
    fn get_team(w: &mut World, cells: &[Value], args: u8) -> Result<Vec<Value>, String> {
        let mut ops: Vec<Op> = cells.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command: crate::scripting::commands::GET_TEAM,
            args,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("get_team", ops));
        let mut machine = Machine::default();
        machine.caller = w.hero();
        machine
            .run(&script, &mut Functions::new(w))
            .map_err(|e| e.to_string())?;
        Ok(machine.stack().to_vec())
    }

    /// The array of `ids` as GETTEAM pushes it.
    fn objects(ids: &[u32]) -> Value {
        Value::array(super::OBJECTS, ids.iter().map(|&o| Value::Object(o)).collect())
    }

    /// 0x0066E5C9-0x0066E5D6: with one argument only the team is popped, the type staying the creature's (6, 0x0066E5CE):
    /// the cell beneath stays and a placeable of the team is not listed.
    #[test]
    fn get_team_0x0066e570_one_argument_pops_the_team_alone_and_lists_creatures() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, p, 7);
        join_team(&mut w, c, 7);
        let got = get_team(&mut w, &[Value::Int(7), Value::Int(99)], 1).unwrap();
        assert_eq!(got, [Value::Int(99), objects(&[c])]);
    }

    /// 0x0066E5EC-0x0066E610: a popped mask becomes the type truncate(ln(mask) / ln(2)) + 1, its highest set bit's, so a
    /// mask with a lower bit added asks for the same type as its highest bit alone.
    #[test]
    fn get_team_0x0066e570_a_combined_mask_asks_for_its_highest_type() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, c, 7);
        join_team(&mut w, p, 7);
        let (creature_bit, placeable_bit) = (ObjectType::Creature.bit(), ObjectType::Placeable.bit());
        let (high, low) = if placeable_bit > creature_bit { (p, c) } else { (c, p) };
        let both = creature_bit | placeable_bit;
        assert_eq!(
            get_team(&mut w, &[Value::Int(7), Value::Int(both)], 2).unwrap(),
            [objects(&[high])]
        );
        let low_bit = creature_bit.min(placeable_bit);
        assert_eq!(
            get_team(&mut w, &[Value::Int(7), Value::Int(low_bit | 1)], 2).unwrap(),
            [objects(&[low])]
        );
    }

    /// 0x0066E5F0-0x0066E608: the log of 0 or of a negative mask truncates to INT_MIN, a type nothing has: empty.
    #[test]
    fn get_team_0x0066e570_a_mask_of_zero_or_less_lists_nothing() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, c, 7);
        for mask in [0, -1, i32::MIN] {
            assert_eq!(
                get_team(&mut w, &[Value::Int(7), Value::Int(mask)], 2).unwrap(),
                [objects(&[])],
                "{mask}"
            );
        }
    }

    /// 0x0066E618: team -1 is not looked up: the empty array, though an object never given a team holds -1.
    #[test]
    fn get_team_0x0066e570_team_minus_one_lists_nothing() {
        let (mut w, area) = world();
        let _never_joined = creature(&mut w, area, 0, Vec3::ZERO);
        let creature_bit = ObjectType::Creature.bit();
        assert_eq!(
            get_team(&mut w, &[Value::Int(-1), Value::Int(creature_bit)], 2).unwrap(),
            [objects(&[])]
        );
        assert_eq!(get_team(&mut w, &[Value::Int(-1)], 1).unwrap(), [objects(&[])]);
    }

    /// 0x0066E631: the area searched is the module's current one, the controlled creature's, not the caller's: moving the
    /// controlled creature moves the list with it.
    #[test]
    fn get_team_0x0066e570_lists_the_current_areas_team() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = creature(&mut w, area, 0, Vec3::ZERO);
        let there = creature(&mut w, other, 0, Vec3::ZERO);
        join_team(&mut w, here, 7);
        join_team(&mut w, there, 7);
        let controlled = crate::game::party::selection::controlled(&w);
        assert_eq!(crate::game::party::selection::current_area(&w), Some(area));
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [here]);
        w.get_mut(controlled).unwrap().area = other;
        assert_eq!(crate::game::party::selection::current_area(&w), Some(other));
        assert_eq!(team_members(&mut w, 7, ObjectType::Creature), [there]);
    }

    /// `CCArea::GetTeam` (0x0066E3D0, called at 0x0066E646) answers the join order, copied as it is (0x0066E66E).
    #[test]
    fn get_team_0x0066e570_keeps_the_join_order() {
        let (mut w, area) = world();
        let [a, b, c] = [0, 1, 2].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        for o in [b, c, a] {
            join_team(&mut w, o, 5);
        }
        assert_eq!(get_team(&mut w, &[Value::Int(5)], 1).unwrap(), [objects(&[b, c, a])]);
    }

    /// 0x0066E6A3, 0x0066E6BD: one object array is pushed on every path, the empty one where nothing is found.
    #[test]
    fn get_team_0x0066e570_pushes_one_object_array() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, c, 7);
        for cells in [
            vec![Value::Int(7)],
            vec![Value::Int(8)],
            vec![Value::Int(-1)],
            vec![Value::Int(7), Value::Int(0)],
        ] {
            let args = cells.len() as u8;
            let got = get_team(&mut w, &cells, args).unwrap();
            assert!(
                matches!(got.as_slice(), [Value::Array(super::OBJECTS, _)]),
                "{cells:?}: {got:?}"
            );
        }
    }

    /// 0x0066E5AF, 0x0066E5EA: a team or a type that is not an int fails the command (-639) and pushes nothing.
    #[test]
    fn get_team_0x0066e570_fails_without_ints() {
        let (mut w, _) = world();
        assert!(get_team(&mut w, &[Value::Float(7.0)], 1).is_err());
        assert!(get_team(&mut w, &[Value::Int(7), Value::Float(32.0)], 2).is_err());
    }

    /// `CCArea::AddObjectToTeam` (0x00687980): the map is the one for the object's type byte (+0x14, MOVZX at 0x006879B4,
    /// `GetTeamMapForType` 0x006863C0): a placeable joining team 4 is not added to the creatures' team 4.
    #[test]
    fn add_object_to_team_0x00687980_uses_the_objects_type_map() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        join_team(&mut w, c, 4);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        join_team(&mut w, p, 4);
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [c]);
        assert_eq!(team_members(&mut w, 4, ObjectType::Placeable), [p]);
    }

    /// `CCArea::AddObjectToTeam` (0x00687980): a team with no list yet gets a new empty vector (0x006879D2 to 0x00687A12)
    /// before the push, so its first member is its only one, whatever other teams hold.
    #[test]
    fn add_object_to_team_0x00687980_a_new_team_starts_with_the_object_alone() {
        let (mut w, area) = world();
        let [a, b] = [0, 1].map(|_| creature(&mut w, area, 0, Vec3::ZERO));
        join_team(&mut w, a, 4);
        join_team(&mut w, b, 9);
        assert_eq!(team_members(&mut w, 9, ObjectType::Creature), [b]);
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [a]);
    }

    /// `CCArea::AddObjectToTeam` (0x00687980) works on the area it is called on. `CCObject::SetLocation` (0x00696F90)
    /// calls it on the new area (0x0069703B) after `RemoveFromArea` (0x00697060) has removed the object from the old
    /// area's team (0x00697083): an object moved in joins this area's team behind the members already there.
    #[test]
    fn add_object_to_team_0x00687980_set_location_joins_the_new_areas_team_last() {
        let (mut w, area) = world();
        let other = w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO);
        let here = creature(&mut w, area, 0, Vec3::ZERO);
        let mover = creature(&mut w, other, 0, Vec3::ZERO);
        join_team(&mut w, mover, 4);
        join_team(&mut w, here, 4);
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [here]);
        crate::game::commands::functions::set_location(
            &mut Functions::new(&mut w),
            mover,
            area,
            Vec3::ZERO,
            crate::game::commands::functions::SET_LOCATION_MODE_MOVE,
        );
        assert_eq!(team_members(&mut w, 4, ObjectType::Creature), [here, mover]);
    }
}

#[cfg(test)]
mod get_hashed_m2da_int_tests {
    use super::HASHED_M2DA_NO_TABLE;
    use crate::scripting::commands::GET_HASHED_M2DA_INT;
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        },
        world::World,
    };
    use std::cell::RefCell;
    use std::sync::Arc;

    /// A host whose tables 5 and -1 both hold, at row ID 2 and column hash 70, the int 11, at row 3 and hash 70 the int
    /// -4, and no other cell. Each cell asked is written down: (table, hash, row).
    #[derive(Default)]
    struct Cells {
        asked: RefCell<Vec<(i32, i32, i32)>>,
    }

    impl crate::world::game::Data for Cells {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn m2da_int_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<i32> {
            self.asked.borrow_mut().push((table, column_hash, row));
            match (table, column_hash, row) {
                (5 | -1, 70, 2) => Some(11),
                (5 | -1, 70, 3) => Some(-4),
                _ => None,
            }
        }
    }

    /// A script that pushes 9, then calls GetHashedM2DAInt with `args` (the first popped first) over `host`, or no
    /// tables: whether it ran to its end, and the stack it leaves.
    fn get_hashed_m2da_int(host: Option<&Cells>, args: &[Value]) -> (bool, Vec<Value>) {
        let mut ops = vec![Op::Const(Value::Int(9))];
        ops.extend(args.iter().rev().cloned().map(Op::Const));
        ops.push(Op::Action {
            command: GET_HASHED_M2DA_INT,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut world = World::default();
        let mut machine = Machine::default();
        let mut f = Functions::new(&mut world);
        if let Some(host) = host {
            f.data = Some(host);
        }
        let answer = machine.run(&script, &mut f).is_ok();
        (answer, machine.stack().to_vec())
    }

    /// GETHASHEDM2DAINT 0x00654700 pops the table (0x0065472D), the column hash (0x0065474C), then the row (0x00654760),
    /// and asks the table's getter (row, hash) (0x0065478E-0x0065479A): the cell's int is pushed, one int, the value
    /// beneath kept.
    #[test]
    fn get_hashed_m2da_int_0x00654700_pushes_the_cell_at_the_row_and_hash() {
        let host = Cells::default();
        let (answer, stack) = get_hashed_m2da_int(Some(&host), &[Value::Int(5), Value::Int(70), Value::Int(2)]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(11)]);
        assert_eq!(*host.asked.borrow(), [(5, 70, 2)]);
        // The hash and the row the other way round are another cell, none here.
        let (_, swapped) = get_hashed_m2da_int(Some(&host), &[Value::Int(5), Value::Int(2), Value::Int(70)]);
        assert_eq!(swapped, [Value::Int(9), Value::Int(0)]);
    }

    /// 0x0065476C-0x0065476F: table -1 asks no table, even one the host would answer for, and pushes 0, the answer's
    /// start (0x00654725).
    #[test]
    fn get_hashed_m2da_int_0x00654700_asks_no_table_for_minus_one() {
        let host = Cells::default();
        let args = [Value::Int(HASHED_M2DA_NO_TABLE), Value::Int(70), Value::Int(2)];
        let (answer, stack) = get_hashed_m2da_int(Some(&host), &args);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(0)]);
        assert!(host.asked.borrow().is_empty());
    }

    /// 0x00654782: a table the install lacks (FindTable null), or no tables at all, pushes 0.
    #[test]
    fn get_hashed_m2da_int_0x00654700_pushes_zero_for_a_missing_table() {
        let host = Cells::default();
        let (answer, stack) = get_hashed_m2da_int(Some(&host), &[Value::Int(6), Value::Int(70), Value::Int(2)]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(0)]);
        let (answer, stack) = get_hashed_m2da_int(None, &[Value::Int(5), Value::Int(70), Value::Int(2)]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(0)]);
    }

    /// 0x00654725, 0x0065479C: a row or a hash the table lacks leaves the answer at 0, which is pushed.
    #[test]
    fn get_hashed_m2da_int_0x00654700_pushes_zero_for_a_missing_cell() {
        let host = Cells::default();
        for args in [
            [Value::Int(5), Value::Int(71), Value::Int(2)],
            [Value::Int(5), Value::Int(70), Value::Int(4)],
        ] {
            let (answer, stack) = get_hashed_m2da_int(Some(&host), &args);
            assert!(answer);
            assert_eq!(stack, [Value::Int(9), Value::Int(0)], "{args:?}");
        }
    }

    /// 0x0065472D, 0x0065474C, 0x00654760: any pop that is not an int is the command's error (0x00654736): no table
    /// asked and no answer pushed.
    #[test]
    fn get_hashed_m2da_int_0x00654700_fails_on_a_non_int_argument() {
        let text = || Value::String(Arc::from("5"));
        for args in [
            [text(), Value::Int(70), Value::Int(2)],
            [Value::Int(5), text(), Value::Int(2)],
            [Value::Int(5), Value::Int(70), text()],
        ] {
            let host = Cells::default();
            let (answer, stack) = get_hashed_m2da_int(Some(&host), &args);
            assert!(!answer, "{args:?}");
            assert!(host.asked.borrow().is_empty(), "{args:?}");
            assert!(
                !stack.contains(&Value::Int(11)) && !stack.contains(&Value::Int(0)),
                "{stack:?}"
            );
        }
    }

    /// 0x0065479C-0x006547A7: the cell's int is pushed as it is, a negative one too.
    #[test]
    fn get_hashed_m2da_int_0x00654700_pushes_a_negative_cell_as_it_is() {
        let host = Cells::default();
        let (answer, stack) = get_hashed_m2da_int(Some(&host), &[Value::Int(5), Value::Int(70), Value::Int(3)]);
        assert!(answer);
        assert_eq!(stack, [Value::Int(9), Value::Int(-4)]);
    }
}

/// `ScriptCommand::DOAREATRANSITION` (0x0065F5F0) over `CCModule::ForScript_DoAreaTransition` (0x00600A40).
#[cfg(test)]
mod do_area_transition_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::DO_AREA_TRANSITION;
    use crate::scripting::functions::Functions;
    use crate::scripting::machine::Machine;
    use crate::scripting::machine::Op;
    use crate::scripting::machine::Script;
    use crate::scripting::value::Value;
    use crate::test_support::{call, call_counted, creature, world};
    use crate::world::World;
    use crate::world::state::object::ObjectType;
    use std::sync::Arc;

    fn s(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// A world whose module has the area tagged "far".
    fn with_far() -> (World, u32) {
        let (mut w, _) = world();
        let module = w.module();
        let far = w.add(ObjectType::Area, "far", "far", module, Vec3::ZERO);
        (w, far)
    }

    /// 0x0065F662 pops the area's tag first, 0x0065F6A0 the waypoint second: a tag the module has files (area,
    /// waypoint) and answers 1 (ForScript_DoAreaTransition's byte pushed at 0x0065F71C).
    #[test]
    fn do_area_transition_0x0065f5f0_files_the_known_area_with_its_waypoint_and_answers_1() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        assert_eq!(
            call(&mut w, hero, DO_AREA_TRANSITION, &[s("far"), s("wp_gate")]),
            [Value::Int(1)]
        );
        assert_eq!(w.area_transition, Some(("far".into(), "wp_gate".into())));
    }

    /// The first argument is the area: the same strings the other way round ask for an area "wp_gate", which the module
    /// does not have, and answer 0 with nothing filed.
    #[test]
    fn do_area_transition_0x0065f5f0_the_first_argument_is_the_area() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        assert_eq!(
            call(&mut w, hero, DO_AREA_TRANSITION, &[s("wp_gate"), s("far")]),
            [Value::Int(0)]
        );
        assert!(w.area_transition.is_none());
    }

    /// ForScript_DoAreaTransition (0x00600A40) answers false for a tag the module does not hold: 0 pushed, no request.
    #[test]
    fn do_area_transition_0x0065f5f0_unknown_area_answers_0_and_files_nothing() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        let before = w.area_transition_caller;
        assert_eq!(
            call(&mut w, hero, DO_AREA_TRANSITION, &[s("nowhere"), s("wp")]),
            [Value::Int(0)]
        );
        assert!(w.area_transition.is_none());
        assert_eq!(w.area_transition_caller, before);
    }

    /// 0x0065F6E2: the command's +8, the object running the script, is the ArrivalPoint's caller (+0x7C).
    #[test]
    fn do_area_transition_0x0065f5f0_keeps_the_calling_object() {
        let (mut w, area) = with_far();
        let c = creature(&mut w, area, 0, Vec3::new(1.0, 0.0, 0.0));
        call(&mut w, c, DO_AREA_TRANSITION, &[s("far"), s("wp")]);
        assert_eq!(w.area_transition_caller, c);
    }

    /// The two strings are popped and one int pushed (0x0065F71C): a value under the arguments stays under the answer.
    #[test]
    fn do_area_transition_0x0065f5f0_pushes_one_int_over_what_lies_under() {
        let (mut w, _) = with_far();
        let hero = w.hero();
        let stack = call_counted(&mut w, hero, DO_AREA_TRANSITION, &[s("far"), s("wp"), Value::Int(7)], 2);
        assert_eq!(stack, [Value::Int(7), Value::Int(1)]);
    }

    /// StackPopString (0x00A2F4C0) fails on a non-string: -639 (0x0065F68F), the script aborted, nothing filed.
    #[test]
    fn do_area_transition_0x0065f5f0_a_non_string_argument_aborts() {
        for args in [[Value::Int(1), s("wp")], [s("far"), Value::Int(1)]] {
            let (mut w, _) = with_far();
            let hero = w.hero();
            let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
            ops.push(Op::Action {
                command: DO_AREA_TRANSITION,
                args: 2,
            });
            ops.push(Op::Retn);
            let script = Arc::new(Script::assemble("test", ops));
            let mut machine = Machine::default();
            machine.caller = hero;
            assert!(machine.run(&script, &mut Functions::new(&mut w)).is_err(), "{args:?}");
            assert!(w.area_transition.is_none(), "{args:?}");
        }
    }
}

#[cfg(test)]
mod get_plot_guid_tests {
    use crate::scripting::commands::GET_PLOT_GUID;
    use crate::world::plots::{PlotData, find_plot};
    use crate::{
        scripting::{
            functions::Functions,
            machine::{Machine, Op, Script},
            value::Value,
        },
        world::{World, game::Data},
    };
    use std::collections::BTreeMap;
    use std::sync::Arc;

    /// The plot's GUID, as its file and the scripts' constants have it.
    const GUID: &str = "0123ABCD";

    /// A plot manager holding the one plot `plt_bears` of [`GUID`], found as `PlotManager::FindPlot` finds one.
    struct Bears;

    impl Data for Bears {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn plot(&self, plot: &str) -> Option<Arc<PlotData>> {
            let mut plots = BTreeMap::new();
            plots.insert(
                GUID.to_owned(),
                Arc::new(PlotData {
                    guid: GUID.into(),
                    resref: "plt_bears".into(),
                    ..Default::default()
                }),
            );
            find_plot(&plots, plot).cloned()
        }
    }

    fn s(t: &str) -> Value {
        Value::String(Arc::from(t))
    }

    /// GetPlotGUID run on `w` with 7 beneath `arg`, [`Bears`] as the plots: whether the run ended without an error, and
    /// the stack it leaves.
    fn get_plot_guid(w: &mut World, arg: Value) -> (bool, Vec<Value>) {
        let script = Arc::new(Script::assemble(
            "test",
            vec![
                Op::Const(Value::Int(7)),
                Op::Const(arg),
                Op::Action {
                    command: GET_PLOT_GUID,
                    args: 1,
                },
                Op::Retn,
            ],
        ));
        let mut machine = Machine::default();
        let mut f = Functions::new(w);
        f.data = Some(&Bears);
        let run = machine.run(&script, &mut f).is_ok();
        (run, machine.stack().to_vec())
    }

    /// 0x0065FEAA pops the one string, 0x0065FF44 pushes one string: the 7 beneath stays.
    #[test]
    fn get_plot_guid_0x0065fe60_pops_one_string_and_pushes_one_string() {
        let mut w = World::default();
        assert_eq!(
            get_plot_guid(&mut w, s("plt_bears")),
            (true, vec![Value::Int(7), s(GUID)])
        );
    }

    /// 0x0065FEB1: an argument that is not a string fails the pop (-639), and nothing is pushed.
    #[test]
    fn get_plot_guid_0x0065fe60_fails_without_a_string() {
        let mut w = World::default();
        let (run, stack) = get_plot_guid(&mut w, Value::Int(3));
        assert!(!run);
        assert!(!stack.iter().any(|v| matches!(v, Value::String(_))), "{stack:?}");
    }

    /// ForScript_GetPlotGUID 0x0075CB30 (called at 0x0065FF01): with a party, the plot named by its resref answers its GUID.
    #[test]
    fn get_plot_guid_0x0065fe60_answers_the_guid_of_the_plot_named_by_resref() {
        let mut w = World::default();
        assert!(crate::game::party::membership::get_party(&w).is_some());
        assert_eq!(get_plot_guid(&mut w, s("plt_bears")).1[1], s(GUID));
    }

    /// 0x0065FF08 to 0x0065FF0A: a resref in another case, the plot's GUID, or a name no plot has answers "".
    #[test]
    fn get_plot_guid_0x0065fe60_answers_empty_for_anything_but_the_exact_resref() {
        let mut w = World::default();
        for name in ["PLT_BEARS", GUID, "plt_wolves", ""] {
            assert_eq!(
                get_plot_guid(&mut w, s(name)),
                (true, vec![Value::Int(7), s("")]),
                "{name:?}"
            );
        }
    }

    /// `JZ` at 0x0065FEE9 after CClientExoApp::GetParty (0x005D57C0): with no party the lookup is skipped and the empty
    /// string (0x0065FED2) is pushed, even for the plot's own resref.
    #[test]
    fn get_plot_guid_0x0065fe60_answers_empty_with_no_party() {
        let mut w = World::default();
        let party = w.party();
        w.destroy(party);
        assert_eq!(crate::game::party::membership::get_party(&w), None);
        assert_eq!(
            get_plot_guid(&mut w, s("plt_bears")),
            (true, vec![Value::Int(7), s("")])
        );
    }
}
