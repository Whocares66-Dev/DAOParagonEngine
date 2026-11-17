//! The script functions of commands and locations, by their numbers in script.ldf.

use super::{COMMAND, CommandData, INTERACT, LOCATION, Location};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_ATTACK, COMMAND_DEATH_BLOW, COMMAND_EQUIP_ITEM,
    COMMAND_FLY, COMMAND_JUMP_TO_LOCATION, COMMAND_JUMP_TO_OBJECT, COMMAND_MOVE_AWAY_FROM_OBJECT,
    COMMAND_MOVE_TO_LOCATION, COMMAND_MOVE_TO_MULTI_LOCATIONS, COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION,
    COMMAND_SHEATHE_WEAPONS, COMMAND_START_CONVERSATION, COMMAND_SWITCH_WEAPON_SET, COMMAND_TURN, COMMAND_UNEQUIP_ITEM,
    COMMAND_UNSHEATHE_WEAPONS, COMMAND_USE_ABILITY, COMMAND_USE_OBJECT, COMMAND_WAIT, GET_AREA_FROM_LOCATION,
    GET_COMMAND_BY_INDEX, GET_COMMAND_FLOAT, GET_COMMAND_INT, GET_COMMAND_IS_PLAYER_ISSUED, GET_COMMAND_OBJECT,
    GET_COMMAND_PRIORITY, GET_COMMAND_QUEUE_SIZE, GET_COMMAND_TYPE, GET_CURRENT_COMMAND, GET_CURRENT_SCRIPT_NAME,
    GET_CURRENT_SCRIPT_RESOURCE, GET_EVENT_LOCATION, GET_EVENT_RESOURCE, GET_FACING, GET_FACING_FROM_LOCATION,
    GET_LOCAL_COMMAND, GET_LOCATION, GET_POSITION, GET_POSITION_FROM_LOCATION, GET_PREVIOUS_COMMAND,
    HANDLE_EVENT_STRING, INTERACT_WITH_OBJECT, IS_LOCATION_VALID, LOCATION as LOCATION_COMMAND, REMOVE_COMMAND,
    REMOVE_COMMAND_BY_INDEX, SET_COMMAND_FLOAT, SET_COMMAND_INT, SET_COMMAND_OBJECT, SET_COMMAND_RESULT,
    SET_EVENT_LOCATION, SET_EVENT_RESOURCE, SET_EVENT_SCRIPT, SET_FACING, SET_LOCAL_COMMAND, SET_LOCATION,
    UNREGISTER_EVENT_LISTENER, VECTOR,
};
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// Whether a name is a resource's as the exe's check 0x004C55F0 takes it (`GetEventResource`,
/// DAOLib dev/script_commands/events.md): 1 to 32 characters, each a letter, a digit or one of
/// `_ - ( ) .` and space, with a `.` at index 1 or later and at most 3 characters after the last.
pub(crate) fn resource_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=32).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ' ' | '.'))
        && name.rfind('.').is_some_and(|dot| dot >= 1 && name.len() - dot - 1 <= 3)
}

/// The first event type RegisterEventListener ignores (`CMP EAX, 0x69; JGE` at 0x00658E05, a signed compare): the
/// engine's own types end below it, so the scripts' own events (1000 up) cannot be listened to.
pub(crate) const LISTENABLE_TYPES_END: i32 = 0x69;

/// The team id that is no team (`CCArea::AddObjectToTeam` 0x00687980 returns at 0x006879AE for -1).
const NO_TEAM: i32 = -1;

/// The class SetLocation's mode as the script's command and the LOCATION event pass it (0x0065B446, 0x006A26AF).
pub(crate) const SET_LOCATION_MODE_MOVE: i32 = 0;
/// The class SetLocation's mode that takes the object out and puts it back in the same area (`CCObject::SetLocation`
/// 0x00696FB0 `CMP .., 0x1`; `AddObject`'s flag is `mode != 1`).
pub(crate) const SET_LOCATION_MODE_READD: i32 = 1;

impl Functions<'_> {
    /// The script's SetLocation (`ScriptCommand::SETLOCATION` 0x0065B3B0): an object moved to an area other than its own,
    /// where the location's area is one (the CMP at 0x0065B419, `GetAreaById` at 0x0065B428), goes through its class's
    /// SetLocation, vtable +0xF8, with mode 0 (the PUSH 0 at 0x0065B446, CALL EDX at 0x0065B45B: [`set_location`]).
    /// Every object then has its position set by `CCObject::SetPosition` with force 0 (CALL 0x0065B47E,
    /// [`Self::set_position`]): nothing where it is at that place already, as the class's SetLocation leaves it unless a
    /// snap moved it; else the place stored and its OnPositionChanged run (a creature's snap, its regions, its linked areas
    /// of effect). Then its orientation vector (+0x130) where one is given, stored as it is (`SetOrientation`, CALL
    /// 0x0065B4A3). A move within the area it is in, or to a location whose area is not one (OBJECT_INVALID, a creature's
    /// id), is the position and the orientation alone.
    /// The object is `GetObjectById`'s (0x005D5BE0 at 0x0065B403, [`World::object`]): an id not found, or the module's, an
    /// area's or the party's, changes nothing (`JZ` at 0x0065B40C).
    pub fn set_location(&mut self, object: u32, area: u32, position: Vec3, orientation: Option<Vec3>) {
        let Some(current) = self.world.object(object).map(|o| o.area) else {
            return;
        };
        if current != area && self.world.get(area).is_some_and(|a| a.kind == ObjectType::Area) {
            set_location(self, object, area, position, SET_LOCATION_MODE_MOVE);
        }
        self.set_position(object, position, false);
        if let (Some(orientation), Some(o)) = (orientation, self.world.get_mut(object)) {
            o.orientation = orientation;
        }
        self.world.place(object);
    }

    pub(crate) fn keep_location(&mut self, l: Location) -> Value {
        let id = self.world.keep(EngineData::Location(l));
        Value::Engine(Engine { kind: LOCATION, id })
    }

    /// Keeps a command and returns its handle. A new one (a constructor's) is given its sequence
    /// number here (`CommandPool::New` 0x007468C0); a copy of one (a getter's, a setter's) keeps
    /// its own, as the exe's copies do, so `RemoveCommand` finds it. A null command (type 0, as a
    /// getter gives for none) has none.
    pub(crate) fn keep_command(&mut self, mut c: CommandData) -> Value {
        if c.id == 0 && c.kind != 0 {
            c.id = self.world.next_command_id();
        }
        let id = self.world.keep(EngineData::Command(c));
        Value::Engine(Engine { kind: COMMAND, id })
    }

    pub(crate) fn pop_location(&mut self, m: &mut Machine) -> Result<Location, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: LOCATION, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Location(l)) => *l,
                _ => Location::empty(),
            }),
            v => Err(format!("a location wanted, {v:?} found")),
        }
    }

    pub(crate) fn pop_command(&mut self, m: &mut Machine) -> Result<CommandData, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: COMMAND, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Command(c)) => c.clone(),
                _ => CommandData::default(),
            }),
            v => Err(format!("a command wanted, {v:?} found")),
        }
    }

    /// `CCCreature::ForScript_InteractWithObject` (0x006A9390, commands.md): the id, pose, loops and exit are stored whatever
    /// it is doing (0x006A939F-0x006A93B7), so a creature already interacting (its current command type 37: 0x006A93C2) takes
    /// them with no new command; else an interaction is queued at its front (`QueueInteractCommand` 0x006A3920:
    /// `QueueCommand(command, front 1, override -1)`, so commands.gda's add behaviour of row 37 applies first, a hard
    /// clear in the shipped table, ending what the creature was doing): object 0 the other party, ints 0
    /// to 2 the id, pose and loops, flag 2 whether it began it, flag 4 bPlayExit, flag 1
    /// bSkipReposition. `ints` are the script's id, pose, loops, bPlayExit, bSkipReposition.
    pub(crate) fn interact_with_object(&mut self, creature: u32, other: u32, initiator: bool, ints: &[i32]) {
        let mut flags = vec![false; 5];
        (flags[1], flags[2], flags[4]) = (ints[4] != 0, initiator, ints[3] != 0);
        let Some(o) = self.world.get_mut(creature) else { return };
        if let Some(c) = o.current.as_mut().filter(|c| c.kind == INTERACT) {
            c.ints = ints[..3].to_vec();
            if c.flags.len() < 5 {
                c.flags.resize(5, false);
            }
            c.flags[4] = ints[3] != 0;
            return;
        }
        let command = CommandData {
            kind: INTERACT,
            ints: ints[..3].to_vec(),
            objects: vec![other],
            flags,
            ..CommandData::default()
        };
        crate::game::commands::queue::queue_new_command(self, creature, command, -1, true); // QueueCommand 0x0073CD10
    }
}

/// The arguments script.ldf declares for CommandDeathBlow (0x0066E860): the target and the death flag.
pub(crate) const DEATHBLOW_DECLARED_ARGUMENTS: u8 = 2;

/// The arguments a command function may be given beyond script.ldf's count, popped by its exe handler only when
/// the call's count says so: CommandFly's int (0x0066F5C0 pops it `if (1 < paramCount)`), which the shipped
/// scripts were compiled with (rules_core, ai_main_h_2's creature scripts: 82 calls; script census).
pub(crate) fn undeclared_arguments(command: u16) -> u8 {
    match command {
        COMMAND_FLY => 1,
        // CommandDeathBlow's optional replacing target object (0x0066E8DF).
        COMMAND_DEATH_BLOW => 1,
        _ => 0,
    }
}

/// The arguments the command and location functions take (script.ldf).
pub(crate) fn arity(command: u16) -> Option<u8> {
    Some(match command {
        GET_FACING => 2,       // GetFacing (oTarget, bMirrorYAxis)
        SET_FACING => 3,       // SetFacing (oTarget, fFacing, bMirrorYAxis)
        GET_POSITION => 1,     // GetPosition
        VECTOR => 3,           // Vector
        LOCATION_COMMAND => 3, // Location (oArea, vPosition, fAngle)
        IS_LOCATION_VALID
        | GET_LOCATION
        | GET_POSITION_FROM_LOCATION
        | GET_AREA_FROM_LOCATION
        | GET_FACING_FROM_LOCATION => 1, // IsLocationValid, GetLocation, GetPosition/Area/FacingFromLocation
        SET_LOCATION => 2,     // SetLocation
        ADD_COMMAND => 5,      // AddCommand
        REMOVE_COMMAND | CLEAR_ALL_COMMANDS | GET_COMMAND_BY_INDEX | SET_COMMAND_RESULT => 2, // RemoveCommand, ClearAllCommands, GetCommandByIndex, SetCommandResult
        GET_COMMAND_QUEUE_SIZE | GET_CURRENT_COMMAND | GET_COMMAND_TYPE => 1, // GetCommandQueueSize, GetCurrentCommand, GetCommandType
        GET_COMMAND_INT | GET_COMMAND_FLOAT | GET_COMMAND_OBJECT => 2,        // GetCommandInt, Float, Object
        COMMAND_PLAY_ANIMATION => 4,                                          // CommandPlayAnimation
        COMMAND_WAIT => 1,                                                    // CommandWait
        COMMAND_MOVE_TO_LOCATION => 3,                                        // CommandMoveToLocation
        COMMAND_JUMP_TO_LOCATION => 1,                                        // CommandJumpToLocation
        COMMAND_MOVE_TO_OBJECT => 5,                                          // CommandMoveToObject
        COMMAND_JUMP_TO_OBJECT => 1,                                          // CommandJumpToObject
        SET_COMMAND_INT | SET_COMMAND_FLOAT | SET_COMMAND_OBJECT => 3,        // SetCommandInt, Float, Object
        COMMAND_MOVE_TO_MULTI_LOCATIONS => 4,                                 // CommandMoveToMultiLocations
        COMMAND_ATTACK | COMMAND_USE_OBJECT | COMMAND_DEATH_BLOW | COMMAND_START_CONVERSATION => 2, // CommandAttack, UseObject, DeathBlow, StartConversation
        COMMAND_TURN | COMMAND_FLY | COMMAND_SWITCH_WEAPON_SET | GET_PREVIOUS_COMMAND => 1, // CommandTurn, Fly, SwitchWeaponSet, GetPreviousCommand
        COMMAND_USE_ABILITY => 5,                                                           // CommandUseAbility
        COMMAND_MOVE_AWAY_FROM_OBJECT => 3,                                                 // CommandMoveAwayFromObject
        COMMAND_SHEATHE_WEAPONS | COMMAND_UNSHEATHE_WEAPONS | GET_CURRENT_SCRIPT_NAME | GET_CURRENT_SCRIPT_RESOURCE => {
            0
        } // Sheathe, Unsheathe, GetCurrentScriptName, Resource
        INTERACT_WITH_OBJECT => 7,                                                          // InteractWithObject
        GET_EVENT_LOCATION | GET_EVENT_RESOURCE => 2, // GetEventLocation, GetEventResource
        SET_EVENT_LOCATION | SET_EVENT_RESOURCE => 3, // SetEventLocation, SetEventResource
        SET_EVENT_SCRIPT => 2,                        // SetEventScript
        REMOVE_COMMAND_BY_INDEX | GET_LOCAL_COMMAND => 2,
        CLEAR_CURRENT_COMMAND | COMMAND_UNEQUIP_ITEM | GET_COMMAND_IS_PLAYER_ISSUED | GET_COMMAND_PRIORITY => 1,
        COMMAND_EQUIP_ITEM | SET_LOCAL_COMMAND => 3,
        123..=UNREGISTER_EVENT_LISTENER => 3,
        HANDLE_EVENT_STRING => 2,
        _ => return None,
    })
}

/// AddCommand's bFront value that queues at the front: QueueCommand's `param_3 == 1` (0x0073CE93).
pub(crate) const ADD_COMMAND_FRONT: i32 = 1;

/// `CCCreature::RemoveFromArea` (slot 0xFC, 0x006B6E60) up to the equipped items' effects, which its callers take off in their
/// own way (the script's `SetLocation` at once, the party's leaving by the host's request): the creature's barks ended
/// (`CAmbientDialogManager::Clear(id, 0, 1)`, CALL 0x006B6E81), its movement path cleared (`MovementPath::Clear`, CALL
/// 0x006B6E93), the hard `ClearAllCommands(1, 0)` (CALL 0x006B6EB6) where it has an area (slot 0xA0, 0x006B6EA6; the area's
/// creature tree, rebuilt each frame by combat/perception.rs, is not kept), then its areas of effect
/// ([`crate::game::combat::aoe::leave_areas_of_effect`]), and its root motion reset (`ResetRootMotion` 0x006A2150, CALL 0x006B6F52: the
/// host lets go the clip it holds). The physics controller's destruction (0x0069EDC0) is the host's own (ledger). Whether a command
/// was cleared.
pub(crate) fn remove_from_area(f: &mut Functions<'_>, creature: u32) -> bool {
    // CALL 0x006B6E81; `Clear` is idempotent, so a request already waiting for the same creature (its destructor's) is the same one.
    let clear = crate::conversation::BarkClear::of(creature, true);
    if !f.world.bark_clears.contains(&clear) {
        f.world.bark_clears.push(clear);
    }
    f.world.path_clears.push(creature); // CALL 0x006B6E93
    let in_area = f
        .world
        .get(creature)
        .is_some_and(|c| f.world.get(c.area).is_some_and(|a| a.kind == ObjectType::Area));
    let cleared = in_area && f.world.clear_all_commands_hard(creature); // CALL 0x006B6EB6
    crate::game::combat::aoe::leave_areas_of_effect(f, creature); // CALL 0x006B6ED2, the loop at 0x006B6EE0
    // CALL 0x006B6F52: GetAnimation (0x006A2159) non-null, then `RootMotion::Reset`, which is a no-op with no clip held.
    f.world
        .sync_requests
        .push(crate::animation::sync_align::SyncRequest::ResetRootMotion(creature));
    cleared
}

/// The class's SetLocation (vtable +0xF8): `CCCreature::SetLocation` (0x006B6BC0) for a creature, around
/// `CCObject::SetLocation` (0x00696F90) as every class has it. `mode` is its third argument: 1 takes the object out of its
/// area and puts it back even where the area is the same ([`SET_LOCATION_MODE_READD`]); the script's command and the
/// LOCATION event pass 0 ([`SET_LOCATION_MODE_MOVE`]: 0x0065B446, 0x006A26AF).
pub(crate) fn set_location(f: &mut Functions<'_>, object: u32, area: u32, position: Vec3, mode: i32) {
    let Some((kind, current)) = f.world.get(object).map(|o| (o.kind, o.area)) else {
        return;
    };
    let to_area = f.world.get(area).is_some_and(|a| a.kind == ObjectType::Area);
    let creature = kind == ObjectType::Creature;
    // SPAWN on the first entry (`World::add_to_area`): a creature's when the area is given and is not the one it is in
    // (0x006B6BE0, 0x006B6C0D; the event queued at 0x006B6C13), a placeable's (0x00750B10) and a trigger's (0x0079B6B0) whenever the area is given.
    if to_area && (!creature || current != area) {
        f.world.add_to_area(object);
    }
    // `CCObject::SetLocation` (0x00696F90): the object is taken out of its area (slot 0xFC, CALL at 0x00696FB4) where it
    // has none, it is another, or the mode is 1 (0x00696FB0).
    let in_area = f.world.get(current).is_some_and(|a| a.kind == ObjectType::Area);
    let removed = !in_area || current != area || mode == SET_LOCATION_MODE_READD;
    if removed {
        if creature {
            // `CCCreature::RemoveFromArea` (slot 0xFC): its steps before the equipped items' effects
            // (`remove_from_area`), then those taken off (`SetEquippedItemsEffectsActive(false)`, CALL at 0x006B6F44)
            // before `CCObject::RemoveFromArea` queues the EXIT.
            remove_from_area(f, object);
            crate::game::effects::set_equipped_items_effects_active(f, object, false);
        }
        // 0x0068B050 (the id compared at 0x0068B115): the controlled creature taken out of the area it leaves queues EXIT.
        if in_area {
            crate::scripting::events::queue_exit_of_removed(f.world, object, current);
            // `CCObject::RemoveFromArea` (0x00697060) leaves it in no area: +0x254 set to -1 (0x00697079) and it is taken off
            // the area's lists (`CCArea::RemoveFromObjectLists`, CALL 0x0068B07B). So `AddObject` below puts it back at the
            // end of the list (`AddToObjectLists` 0x00682450), even into the same area (mode 1), and with no area given it
            // stays in none.
            if let Some(o) = f.world.get_mut(object) {
                o.area = OBJECT_INVALID;
            }
        }
    }
    // With no area given nothing more of `CCObject::SetLocation` is done (0x00696FC3 `JZ` to the return).
    if to_area {
        // `SetPosition(position, 1)` (CALL 0x00696FD4), forced, so its OnPositionChanged (slot 0x7C, 0x006955A7) runs even
        // for the place the object holds. An object left in its area takes all of it ([`Functions::set_position`]: a
        // creature's snap and regions, the linked areas of effect). One taken out is in no area by now, and for a creature
        // `CCCreature::RemoveFromArea` (0x006B6E60) has destroyed its physics controller and taken its areas of effect out
        // of their area: no snap (0x006B5F06), no scan of theirs (0x007E5977), no regions (0x006B2FA6), and their place is
        // `carry_attached`'s below. Another kind holds no linked area of effect (`MoveLinkedObjects` 0x006969F0, CALL at
        // 0x00697AE3, walks a list only a creature's `AttachToObject` 0x007E64D0 fills).
        if !removed {
            f.set_position(object, position, true);
        } else if let Some(o) = f.world.get_mut(object) {
            o.position = position;
        }
        // Then for an object taken out its area and `CCArea::AddObject` (0x0068BF90, CALL at 0x00697001; its flag
        // `mode != 1`, the controlled creature's ENTER; the area made current for it either way).
        if removed {
            crate::world::area_objects::add_to_object_lists(f.world, object, area);
            crate::scripting::events::area_add_object(f.world, object, area, mode != SET_LOCATION_MODE_READD);
            // An object active (slot 0x6C) and visible (+0x1AC) is put in the area's scene at once (slot 0x104 with the
            // area's scene, +0x62C, CALL at 0x0069702F): a creature joins the scene's creatures now, not at the frame's
            // rebuild.
            let shown = f
                .world
                .get(object)
                .is_some_and(|o| o.active && o.scene.shown() && o.kind == ObjectType::Creature);
            if shown {
                f.world.scene_creatures.join(area, object);
            }
        }
        // `CCArea::AddObjectToTeam(area, this, +0x3C4)` (CALL 0x00687A1A in 0x00687980, from 0x0069703B), whether or not
        // the object was taken out: a team other than -1 puts its id at the back of the team's list again, so GetTeam
        // lists it after those that joined before.
        let team_seq = f
            .world
            .get(object)
            .is_some_and(|o| o.state.get("team").is_some_and(|t| *t != NO_TEAM))
            .then(|| f.world.next_team_seq());
        if let (Some(seq), Some(o)) = (team_seq, f.world.get_mut(object)) {
            o.state.insert("team_seq", seq);
        }
        // UpdateAILevel (slot 0x154, 0x00697042).
        f.world.place(object);
        // The object's effects applied again with the events off, the holder's slot 0x14 with 0 (`ApplyAllEffects`;
        // CALL EAX at 0x00697057), whenever the area is given, taken out or not.
        crate::game::effects::apply_all_effects(f, object, false);
    }
    if creature {
        creature_set_location_tail(f, object, area, position, to_area);
    }
}

/// `CCCreature::SetLocation` (0x006B6BC0) after its `CCObject::SetLocation` (CALL 0x006B6C9C), whatever that did: `area` and
/// `position` are its arguments, `to_area` whether the area is given (`CMP [EBP+0x8], 0` at 0x006B6DF1).
///
/// Left: the controlled creature's room made the area's focus object (`CCArea::SetFocusObject(RoomAt(+0x120))`, 0x006B6D6F
/// and 0x006B6D77), which has no port: the host takes the controlled creature's room as the scene's focus each frame. The
/// area's physics scene (+0x62C, `GetPhysicsScene` 0x006B6D9A) is taken as there for any area, as
/// [`Functions::has_controller`] takes it. The map icon's fourth lane (+0xD1C, 0x006B6E43): only x and y are read.
fn creature_set_location_tail(f: &mut Functions<'_>, object: u32, area: u32, position: Vec3, to_area: bool) {
    // The attached areas of effect re-placed and re-attached (the loop over +0xB9C from 0x006B6CA3, slot 0xF8 of each, and
    // `ReattachAreasOfEffect` 0x006B3070 at 0x006B6D39).
    f.carry_attached(object);
    // `SetupMovementPath` (0x006A2A40, CALL 0x006B6D22): the movement controller takes the model's level now (0x006A2AB5),
    // the holder's +0x150: none (-1) until a band was handed to it.
    let level = crate::rendering::lod_band::band(f.world, object);
    f.world.movement_path_setups.push((object, level));
    // The physics controller made again (`CreatePhysicsController(-1, -1)`, CALL 0x006B6DC4) where the creature is in an
    // area (slot 0xA0, 0x006B6D88) and has an appearance (the row id at +0x7B0's +0x58, 0x006B6DA9); its own gates are
    // `has_controller`'s, and outside the loading mode it ends with `SnapToGround(1)` (0x006B1790). Then
    // `OnPositionChanged(position, 1)` (slot 0x7C, CALL 0x006B6DD6): the snap again for the flag (0x006B5F61) and
    // `CCObject::OnPositionChanged`'s linked objects; the flag leaves the trigger membership as it is (0x006B60FF). A
    // snap that moves the creature does so through its own `SetPosition(spot, 0)` (CALL 0x006B18FD), whose
    // OnPositionChanged has the flag 0: the linked objects and the trigger membership follow it there (0x006B610A).
    let has_appearance = f.world.get(object).is_some_and(|o| o.appearance != 0);
    if f.world.area(object).is_some() && has_appearance {
        let loading = f.world.interface.game_mode == crate::gui::GameMode::Loading;
        let at = f.world.get(object).map_or(position, |o| o.position);
        let built = if loading {
            at
        } else {
            f.snap_placement_forced(object, at)
        };
        let snaps = crate::world::placement::on_position_changed(f, object, position, built, true);
        let landed = if snaps && !loading {
            f.snap_placement(object, built)
        } else {
            built
        };
        if landed != at {
            if let Some(o) = f.world.get_mut(object) {
                o.position = landed;
            }
            f.world.place(object); // kept for the host to move what shows it
            crate::game::combat::aoe::position_set(f.world, object, at);
        }
        crate::game::combat::aoe::move_linked_objects(f.world, object);
    }
    // The selection ring placed again (`SetSelectionVfx(+0xA0C, 1)`, 0x006B6DE3) and the equipped items' effects made
    // active (`SetEquippedItemsEffectsActive(true)`, CALL at 0x006B6DEC).
    f.world.located.push(object);
    crate::game::effects::set_equipped_items_effects_active(f, object, true);
    // With the area given and a pool reference (+0xB60, 0x006B6DF7), the creature joins the area's pool of it
    // (`CCArea::AddPooledObject` 0x00687360, CALL 0x006B6E26).
    if to_area {
        f.world.add_pooled_object(area, object);
    }
    // Its map icon is drawn at its place from now (+0x120 copied to +0xD10, 0x006B6E43).
    if let Some(at) = f.world.get(object).map(|o| (o.position.x, o.position.y)) {
        f.world.map_icons.insert(object, Some(at));
    }
}
