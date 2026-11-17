//! The script functions of commands and locations, by their numbers in script.ldf.

use super::queue::queue_index;
use super::{
    ATTACK, COMMAND, CommandData, DEATHBLOW, EQUIP_ITEM, FLAG_DEACTIVATE, FLAG_RUN, FLY, INTERACT, JUMP_TO_LOCATION,
    JUMP_TO_OBJECT, LOCATION, Location, MOVE_TO_LOCATION, MOVE_TO_OBJECT, MOVE_TO_POINTS, PLAY_ANIMATION, SHEATHING,
    START_CONVERSATION, SWITCH_WEAPON_SETS, UNEQUIP_ITEM, USE_ABILITY, USE_OBJECT, WAIT, put,
};
use crate::math::Vec3;
use crate::scripting::commands::{
    ADD_COMMAND, CLEAR_ALL_COMMANDS, CLEAR_CURRENT_COMMAND, COMMAND_ATTACK, COMMAND_DEATH_BLOW, COMMAND_EQUIP_ITEM,
    COMMAND_FLY, COMMAND_JUMP_TO_LOCATION, COMMAND_JUMP_TO_OBJECT, COMMAND_MOVE_AWAY_FROM_OBJECT,
    COMMAND_MOVE_TO_LOCATION, COMMAND_MOVE_TO_MULTI_LOCATIONS, COMMAND_MOVE_TO_OBJECT, COMMAND_PLAY_ANIMATION,
    COMMAND_SHEATHE_WEAPONS, COMMAND_START_CONVERSATION, COMMAND_SWITCH_WEAPON_SET, COMMAND_TURN, COMMAND_UNEQUIP_ITEM,
    COMMAND_UNSHEATHE_WEAPONS, COMMAND_USE_ABILITY, COMMAND_USE_OBJECT, COMMAND_WAIT, ENABLEV_EVENT,
    GET_AREA_FROM_LOCATION, GET_COMMAND_BY_INDEX, GET_COMMAND_FLOAT, GET_COMMAND_INT, GET_COMMAND_IS_PLAYER_ISSUED,
    GET_COMMAND_OBJECT, GET_COMMAND_PRIORITY, GET_COMMAND_QUEUE_SIZE, GET_COMMAND_TYPE, GET_CURRENT_COMMAND,
    GET_CURRENT_SCRIPT_NAME, GET_CURRENT_SCRIPT_RESOURCE, GET_EVENT_LOCATION, GET_EVENT_RESOURCE, GET_FACING,
    GET_FACING_FROM_LOCATION, GET_LOCAL_COMMAND, GET_LOCATION, GET_POSITION, GET_POSITION_FROM_LOCATION,
    GET_PREVIOUS_COMMAND, HANDLE_EVENT_STRING, INTERACT_WITH_OBJECT, IS_LOCATION_VALID, LOCATION as LOCATION_COMMAND,
    REGISTER_EVENT_LISTENER, REMOVE_COMMAND, REMOVE_COMMAND_BY_INDEX, SET_COMMAND_FLOAT, SET_COMMAND_INT,
    SET_COMMAND_OBJECT, SET_COMMAND_RESULT, SET_EVENT_LOCATION, SET_EVENT_RESOURCE, SET_EVENT_SCRIPT, SET_FACING,
    SET_LOCAL_COMMAND, SET_LOCATION, UNREGISTER_EVENT_LISTENER, VECTOR,
};
use crate::scripting::functions::Functions;
use crate::scripting::machine::Machine;
use crate::scripting::value::{Engine, OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::engine_structures::EngineData;
use crate::world::state::object::ObjectType;

/// Whether a name is a resource's as the exe's check 0x004C55F0 takes it (`GetEventResource`,
/// DAOLib dev/script_commands/events.md): 1 to 32 characters, each a letter, a digit or one of
/// `_ - ( ) .` and space, with a `.` at index 1 or later and at most 3 characters after the last.
fn resource_name(name: &str) -> bool {
    let n = name.chars().count();
    (1..=32).contains(&n)
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '(' | ')' | ' ' | '.'))
        && name.rfind('.').is_some_and(|dot| dot >= 1 && name.len() - dot - 1 <= 3)
}

/// The first event type RegisterEventListener ignores (`CMP EAX, 0x69; JGE` at 0x00658E05, a signed compare): the
/// engine's own types end below it, so the scripts' own events (1000 up) cannot be listened to.
const LISTENABLE_TYPES_END: i32 = 0x69;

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
    fn keep_command(&mut self, mut c: CommandData) -> Value {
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

    fn pop_command(&mut self, m: &mut Machine) -> Result<CommandData, String> {
        match m.pop()? {
            Value::Engine(Engine { kind: COMMAND, id }) => Ok(match self.world.engine(id) {
                Some(EngineData::Command(c)) => c.clone(),
                _ => CommandData::default(),
            }),
            v => Err(format!("a command wanted, {v:?} found")),
        }
    }

    /// A command or location function, by its number (one `arity` lists), called with `args` arguments.
    pub(crate) fn command_function(&mut self, m: &mut Machine, command: u16, args: u8) -> Result<(), String> {
        match command {
            // Locations and places.
            GET_FACING => {
                // GetFacing (0x00655090, DAOLib dev/script_commands/posorient.md): the object's orientation (+0x130,
                // copied at 0x006550FD), its y negated (`FMUL -1.0` at 0x00655121) when bMirrorYAxis is EXACTLY 1 (the
                // default, `CMP 1` at 0x006550F8), then `Vector3::ToAngle` (0x00655130): atan2(-x, y) of the vector as
                // it is, from -180 to 180 with its signed zeros, so (0, -1) unmirrored reads -180, not 180. Any other
                // value gives the engine angle itself. An id `GetObjectById` (0x005D5BE0 at 0x006550EF, `World::object`)
                // does not answer, one not found or an area's, the module's or the party's, gives -1.0 (the float at
                // 0x00AE2E00, stored first at 0x006550A9).
                // Left: the int is popped only with more than 1 argument (`JLE` at 0x006550CE), the flag else 1; the
                // compiler pushes defaults too and `arity` takes 2 alone. The -0x27E of a push out of memory
                // (0x0065514F): `Machine::push` cannot fail.
                let object = m.pop_object()?;
                let mirror = m.pop_int()?;
                m.push(Value::Float(self.world.object(object).map_or(-1.0, |o| {
                    let mut v = o.orientation;
                    if mirror == 1 {
                        v.y = -v.y;
                    }
                    v.to_angle()
                })));
            }
            SET_FACING => {
                // SetFacing (0x006551D0, posorient.md): the direction `Vector3::FromAngle` (0x0065523B) of the float as
                // given, unwrapped, its y negated (`FMUL -1.0` at 0x0065524E) when bMirrorYAxis is EXACTLY 1 (`CMP 1` at
                // 0x00655243): a script facing; any other value takes the engine angle. An active creature turns over
                // time (the facing apply 0x00655170 through SetDesiredFacing 0x00A638B0, state 4); here it is at once,
                // [I]: the host's walker takes the facing the moment the object is placed.
                let object = m.pop_object()?;
                let facing = m.pop_float()?;
                let mirror = m.pop_int()?;
                let mut direction = Vec3::from_angle(facing); // `Vector3::FromAngle` 0x004EAE30
                if mirror == 1 {
                    direction.y = -direction.y;
                }
                // The apply (ScriptBackend::SetFacing 0x00655170, `apply_facing`) of the direction (-sin a, cos a, 0): an
                // object not active stores it, an active placeable is given the angle to turn to (its slot 0x78,
                // `CCPlaceable::SetFacingAngle` 0x0074BB10), turned by its update (`UpdateTurn` 0x0074CE50). The turn rate (+0x63C) is
                // the placeable_types row's TurnRate (`ReadFields` 0x00750370 at 0x007508BF; the constructor's 0, `InitFields`
                // 0x0074EC7C; `turn_rate`): with it 0 or less the update ends on the angle (0x0074CEF2), which this call with no time is; with
                // more (Ballista 2's 20) it turns on each frame's update (`object_update`).
                // Slot 0x6C of the holder at +0x70 is `IsActive` (0x00699FA0), the not-active branch above.
                // The object is `GetObjectById`'s (0x005D5BE0 at 0x00655263, `World::object`): an id not found, or an
                // area's, the module's or the party's, changes nothing (`JZ` at 0x0065526A) and the command succeeds.
                // Left: the int is popped only with more than 2 arguments (`JLE` at 0x00655218), the flag else 1; the
                // compiler pushes defaults too and `arity` takes 3 alone.
                if self.world.object(object).is_some() {
                    crate::world::objects::shapes::apply_facing(self.world, self.data, object, direction); // SETFACING's call, 0x00655272
                    self.world.place(object);
                }
            }
            // GetPosition 0x00655400: handler (DAOLib dev/script_commands). The game object (`GetGameObjectById` 0x005D5840)
            // cast by its slot +0x18 (0x00655455, 0x00655462) to a `CCObject`, which the module, an area and the party are
            // not (`World::object`), and that object's position (+0x120, 0x00655477); (0, 0, 0), stored first
            // (0x00655409), for any other id.
            // Left: the -0x27E of a push out of memory (0x00655493): `Machine::push` cannot fail. The fourth lane the
            // `MOVAPS` copies (+0x12C, 0x00655477): `StackPushVector` (0x00A2D6D0) pushes x, y and z alone.
            GET_POSITION => {
                let object = m.pop_object()?;
                m.push_vector(self.world.object(object).map_or(Vec3::ZERO, |o| o.position));
            }
            // Vector 0x0064F0A0: pops x, y, z and pushes them as they are.
            VECTOR => {
                let x = m.pop_float()?;
                let y = m.pop_float()?;
                let z = m.pop_float()?;
                m.push_vector(Vec3::new(x, y, z));
            }
            // Location 0x0065ACE0: handler (DAOLib dev/script_commands). The pops are the area (0x0065AD23), the position
            // (0x0065AD4F) and the facing (0x0065AD63); the new `CScriptLocation` (0x007ABD00) takes the area as popped,
            // looked up nowhere (+0x20, 0x0065AD91), the position (+0x0, 0x0065AD9A) and, as its orientation (+0x10,
            // 0x0065ADCF), `Vector3::FromAngle` (0x004EAE30 at 0x0065ADB1) of the facing as given with its y negated
            // (`FMUL -1.0` at 0x0065ADBA): the script facing's (-sin a, -cos a, 0), kept as that vector, so its readers
            // (GetFacingFromLocation, SetLocation) have the exe's bits, not those of the engine angle's own FromAngle.
            // Left: the -0x27E of a push out of memory (0x0065ADE2): `Machine::push` cannot fail. The failed operator new
            // (0x0065AD82) and the delete after the push (0x0065AE02): memory management, the location a value here.
            LOCATION_COMMAND => {
                let area = m.pop_object()?;
                let position = m.pop_vector()?;
                let facing = m.pop_float()?;
                let mut orientation = Vec3::from_angle(facing);
                orientation.y = -orientation.y;
                let v = self.keep_location(
                    Location {
                        area,
                        position,
                        ..Location::default()
                    }
                    .with_vector(orientation),
                );
                m.push(v);
            }
            IS_LOCATION_VALID => {
                // IsLocationValid (0x0065AE20, DAOLib dev/script_commands/locations.md): its area
                // must be an area (`CClientExoApp::GetAreaById` 0x005D5960 at 0x0065AE71: an object of the area type),
                // and a location whose position is (0, 0, 0) (the three `FCOM`s with 0 at 0x0065AEBF..0x0065AED5, -0
                // equal, NaN not) and whose orientation vector (+0x10, `Location::vector`) has the magnitude 0
                // (`Vector3::Magnitude` 0x00451990 at 0x0065AEE5, `Vec3::length`, against 0.0 at 0x00B190A4) is not
                // valid either: an empty one (`Location::empty`, GetEventLocation's) and one so short its squares
                // underflow the float; a facing's unit vector never is.
                // Left: the null location (`JZ` at 0x0065AE5C, 0 pushed): `pop_location` always gives one. The -0x27E
                // of a push out of memory (0x0065AF10): `Machine::push` cannot fail. The delete after the push
                // (0x0065AF2C): memory management, the location a value here.
                let l = self.pop_location(m)?;
                let empty = l.position == Vec3::ZERO && l.vector().length() == 0.0;
                let valid = !empty && self.world.get(l.area).is_some_and(|a| a.kind == ObjectType::Area);
                m.push(Value::Int(valid.into()));
            }
            // GetLocation 0x0065B2A0: handler (DAOLib dev/script_commands)
            GET_LOCATION => {
                let object = m.pop_object()?;
                // The default location (0x007ABD00: zero vectors, area -1) for an id not found; else the object's
                // position, orientation vector (+0x130, raw) and area.
                let l = self.world.get(object).map_or(Location::empty(), Location::of);
                let v = self.keep_location(l);
                m.push(v);
            }
            SET_LOCATION => {
                // SetLocation (0x0065B3B0, locations.md): at once, not a command; none is queued or
                // cleared; the place is SetPosition's (a creature's snap for a move over 0.05 m). The area changes only to an
                // area: a location whose area is not one (OBJECT_INVALID, a creature's id) still
                // places the object, at its position and facing, in the area it is in. SPAWN is not
                // SetLocation's: the add-to-area (0x006B6BC0) raises it before it calls SetLocation
                // (0x006B6C9C), on the first entry alone (World::add_to_area; DAOLib
                // dev/LOAD_EVENTS.md "SPAWN at the first entry").
                let object = m.pop_object()?;
                let l = self.pop_location(m)?;
                // The location's orientation vector stored as it is (0x0065B4A3), (0, 0, 0) for a default one.
                self.set_location(object, l.area, l.position, Some(l.vector()));
            }
            // GetPositionFromLocation 0x0065B4D0: handler (DAOLib dev/script_commands)
            GET_POSITION_FROM_LOCATION => {
                let l = self.pop_location(m)?;
                m.push_vector(l.position);
            }
            // GetAreaFromLocation 0x00650F90: handler (DAOLib dev/script_commands)
            GET_AREA_FROM_LOCATION => {
                let l = self.pop_location(m)?;
                m.push(Value::Object(l.area));
            }
            GET_FACING_FROM_LOCATION => {
                // GetFacingFromLocation (0x0065B630, locations.md): the facing read back from the
                // orientation vector, so from -180 to 180 (a 270 given reads back as -90), not as given.
                let l = self.pop_location(m)?;
                m.push(Value::Float(super::get_facing_from_location(&l)));
            }
            // The queue.
            // AddCommand 0x0066E0E0: handler (DAOLib dev/script_commands). All four pops come first (0x0066E10C..0x0066E172),
            // then the object, `GetObjectById`'s (0x005D5BE0 at 0x0066E186, `World::object`): an id not found, or the
            // module's, an area's or the party's, queues nothing, as the null command does (`JZ`s at 0x0066E191,
            // 0x0066E195), the command released (0x0066E1C8, its drop here) and 0 pushed (EDI cleared at 0x0066E0EA). Else
            // `QueueCommand` (0x0073CD10 at 0x0066E1AF, `queue::queue_command`) with the command as the script holds it, its
            // id kept and a player's order raising PLAYER_COMMAND_ADDED again, and its 1 pushed.
            // Left: the -0x27E of a push out of memory (0x0066E1D4): `Machine::push` cannot fail.
            ADD_COMMAND => {
                let object = m.pop_object()?;
                let mut c = self.pop_command(m)?;
                // QueueCommand, called at 0x0066E1AF with the raw int, tests it against 1 (`0073ce93`), so 2 queues at the back.
                let front = m.pop_int()? == ADD_COMMAND_FRONT; // CALL StackPopInteger at 0x0066E143
                // The handler overwrites the command's static word with bStatic (0x0066E19B,
                // commands.md): a constructor's static (Deathblow's, Fly's) holds only when the
                // script passes TRUE, and UT_ExitDestroy's walk-out is static by it.
                c.is_static = m.pop_int()? != 0;
                // The behaviour is popped for more than 4 arguments, else -1 (0x0066E165): the call's default, scripting/functions.rs.
                let behaviour = m.pop_int()?; // CALL StackPopInteger at 0x0066E172
                let added = self.world.object(object).is_some()
                    && c.kind != 0
                    && super::queue::queue_command(self, object, c, behaviour, front);
                if added {
                    // QueueCommand's modal check runs at once, inside the add (0x0073CEF3).
                    self.run_queued_ability_checks();
                }
                m.push(Value::Int(added.into()));
            }
            REMOVE_COMMAND => {
                // RemoveCommand (0x0066EB20, commands.md): by the command's sequence number. The
                // command under way with it is cleared (COMMAND_COMPLETE with -2) unless static;
                // else the first queued with it is taken out silently. The exe faults on a null
                // command with a valid object (it reads its number through a null pointer); here
                // nothing is done. Both pops come first (0x0066EB31, 0x0066EB53), then the object,
                // `GetObjectById`'s (0x005D5BE0 at 0x0066EB67, `World::object`): an id not found, or the
                // module's, an area's or the party's, is changed in nothing (`JZ` at 0x0066EB6E). The
                // command is released either way (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066EB86,
                // the drop here) and nothing is pushed (0x0066EB8B returns 0).
                let object = m.pop_object()?;
                let c = self.pop_command(m)?;
                if c.id == 0 || self.world.object(object).is_none() {
                    return Ok(());
                }
                self.world.for_script_remove_command(object, c.id); // CALL 0x0073C9E0 at 0x0066EB7A
            }
            // ClearAllCommands 0x0065BDE0: handler (DAOLib dev/script_commands). Hard is the int being exactly 1
            // (0x0065BE3E `CMP [ESP+0x8], 0x1; SETZ`); the result is 1 whenever the object exists (0x0065BE3C, 0x0065BE50
            // `MOV ESI, 0x1`), whatever the clear did, else 0. The object is `GetObjectById`'s (0x005D5BE0 at 0x0065BE35,
            // `World::object`): an id not found, or the module's, an area's or the party's, is cleared of nothing and answers 0.
            CLEAR_ALL_COMMANDS => {
                let object = m.pop_object()?;
                let hard = m.pop_int()? == 1;
                let exists = self.world.object(object).is_some();
                if exists {
                    self.clear(object, hard);
                }
                m.push(Value::Int(exists.into()));
            }
            // GetCommandQueueSize 0x0066D1C0: handler (DAOLib dev/script_commands). The size (the list's count, its +0x8 read
            // at 0x0066D1FC) of the object's queue (+0x2CC), the commands waiting, not the one under way (`current`). The
            // object is `GetObjectById`'s (0x005D5BE0 at 0x0066D1ED, `World::object`): an id not found, or the module's, an
            // area's or the party's, answers 0 (ESI cleared at 0x0066D1CD).
            // Left: the -0x27E of a push out of memory (0x0066D20A): `Machine::push` cannot fail.
            GET_COMMAND_QUEUE_SIZE => {
                let object = m.pop_object()?;
                m.push(Value::Int(
                    self.world.object(object).map_or(0, |o| o.commands.len() as i32),
                ));
            }
            // GetCurrentCommand 0x0065BEF0: handler (DAOLib dev/script_commands)
            GET_CURRENT_COMMAND | GET_COMMAND_BY_INDEX => {
                // GetCurrentCommand; GetCommandByIndex (0x0065BFA0, commands.md): the queue alone,
                // index 0 the next waiting, read as its low 16 bits unsigned; a null command past
                // the end, for a negative index or an invalid object.
                let object = m.pop_object()?;
                let index = if command == GET_COMMAND_BY_INDEX {
                    Some(m.pop_int()?)
                } else {
                    None
                };
                let c = match index {
                    // `CCObject::GetCurrentCommand` (0x0073C5F0, at 0x0065BF28): the command under way, the pointer at +0 of
                    // the record at +0x2DC that `CSCommandHandler::Start` writes (0x00742DCD) with the command
                    // `StartNextCommand` (0x0073C7D0) popped off the queue (+0x2CC); null with none begun, whatever is queued.
                    // The object is `GetObjectById`'s (0x005D5BE0 at 0x0065BF1D, `World::object`): an id not found, or the
                    // module's, an area's or the party's, pushes the null command (ESI cleared at 0x0065BEFD).
                    // Left: the -0x27E of a push out of memory (0x0065BF46): `Machine::push` cannot fail.
                    None => self.world.object(object).and_then(|o| o.current.clone()),
                    // `CCObject::GetCommandByIndex` (0x0073C6D0, at 0x0065C009): the queue (+0x2CC) walked from its front,
                    // the index compared as its low 16 bits (`MOVZX` at 0x0073C6FB, `queue_index`), null past the end. The
                    // object is `GetObjectById`'s (0x005D5BE0 at 0x0065BFD6, `World::object`): an id not found, or the
                    // module's, an area's or the party's, pushes the null command (EDI cleared at 0x0065BFAE, `JZ` at
                    // 0x0065C000). Both pops come first (0x0065BFB5, 0x0065BFE8), the object looked up between them.
                    // Left: the -0x27E of a push out of memory (0x0065C028): `Machine::push` cannot fail.
                    Some(i) => self
                        .world
                        .object(object)
                        .and_then(|o| o.commands.get(queue_index(i)).cloned()),
                };
                let v = self.keep_command(c.unwrap_or_default());
                m.push(v);
            }
            // GetCommandType 0x0066EBA0: handler (DAOLib dev/script_commands)
            GET_COMMAND_TYPE => {
                let c = self.pop_command(m)?;
                m.push(Value::Int(c.kind));
            }
            // GetCommandInt 0x0066EC70, GetCommandFloat 0x0066EDB0, GetCommandObject 0x0066EF20 (a null command or an index
            // past the list answers OBJECT_INVALID): handler (DAOLib dev/script_commands)
            GET_COMMAND_INT | GET_COMMAND_FLOAT | GET_COMMAND_OBJECT => {
                // GetCommandObject is 550 (0x0066EF20: -1 for a null command)
                // GetCommandInt (0x0066EC70): both pops first (0x0066EC8E, 0x0066ECAF), then the command's int by
                // `CDataArrays::GetInteger` (0x00A5A220 at 0x0066ECC8, `CommandData::get_integer`) over the exe's layout:
                // a wait's int 0 its milliseconds. A null command skips the read and pushes 0 (ESI cleared at
                // 0x0066EC82, `JZ` at 0x0066ECBE); so does an index past the list or negative. The handler's copy is
                // released after the push (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066ECF3, the drop here).
                // GetCommandFloat (0x0066EDB0): the same, both pops first (0x0066EDD9, 0x0066EDF9), the float by
                // `CDataArrays::GetFloat` (0x00A5A250 at 0x0066EE12, `CommandData::get_float`) over the exe's layout, where
                // a wait keeps none; a null command skips the read (`JZ` at 0x0066EE08) and pushes the 0.0 stored first
                // (0x0066EDBA), and the copy is released after the push (0x0066EE45).
                // Left: the -0x27E of a push out of memory (0x0066ECE0, 0x0066EE32): `Machine::push` cannot fail.
                let c = self.pop_command(m)?;
                let index = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                m.push(match command {
                    GET_COMMAND_INT => Value::Int(c.get_integer(index)),
                    GET_COMMAND_FLOAT => Value::Float(c.get_float(index)),
                    // A jump to a location's object 0 is its area (0x00670010, `CommandData::object`).
                    _ => Value::Object(c.object(index)),
                });
            }
            // SetCommandResult 0x0065C0B0: handler (DAOLib dev/script_commands). Both pops come first (0x0065C0BD,
            // 0x0065C0DC), then the object, `GetObjectById`'s (0x005D5BE0 at 0x0065C0EF, `World::object_mut`), whose +0x3D4
            // (`command_result`) takes the int as it is (0x0065C0FC); an id not found, or the module's, an area's or the
            // party's, keeps nothing (`JZ` at 0x0065C0F6). Nothing is pushed (0x0065C102 returns 0).
            SET_COMMAND_RESULT => {
                let object = m.pop_object()?;
                let result = m.pop_int()?;
                if let Some(o) = self.world.object_mut(object) {
                    o.command_result = result;
                }
            }
            // The constructors.
            COMMAND_PLAY_ANIMATION => {
                let ints = (0..4).map(|_| m.pop_int()).collect::<Result<Vec<_>, _>>()?;
                let v = self.keep_command(CommandData {
                    kind: PLAY_ANIMATION,
                    ints,
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_WAIT => {
                // CommandWait (0x0066FDB0): a time not above 0 is 0 (FCOM at 0x0066FE5C), and the command keeps whole
                // milliseconds, the seconds times the double 1000.0 at 0x00AEBC00 truncated (`_ftol2_sse` at 0x0066FE79)
                // into int 0 (`SetInteger(0, ..)` at 0x0066FE83). Paragon keeps the wait as seconds in float 0: those
                // milliseconds over 1000, which a save writes back as the same int (`to_saved`).
                let seconds = m.pop_float()?;
                let seconds = if seconds > 0.0 { seconds } else { 0.0 };
                let ms = crate::ai::ai_slice::ms_of(seconds);
                let v = self.keep_command(CommandData {
                    kind: WAIT,
                    floats: vec![ms / crate::ai::ai_slice::MS_PER_SECOND],
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_MOVE_TO_LOCATION | COMMAND_JUMP_TO_LOCATION => {
                // CommandMoveToLocation (0x0066F080, lib-agent-2's reading): flag 1 bRunToLocation,
                // flag 10 bDeactivateAtEnd, no ints in the exe; int 0 holds the run too, where the
                // host reads it (Paragon's own).
                let l = self.pop_location(m)?;
                let (ints, flags) = if command == COMMAND_MOVE_TO_LOCATION {
                    let run = m.pop_int()? != 0;
                    let deactivate = m.pop_int()? != 0;
                    let mut flags = vec![false; FLAG_DEACTIVATE + 1];
                    (flags[FLAG_RUN], flags[FLAG_DEACTIVATE]) = (run, deactivate);
                    (vec![i32::from(run)], flags)
                } else {
                    // CommandJumpToLocation (0x00670010): flag 0 set, the jump's GetSafeLocation asked reachable
                    // (`SetFlag(0, 1)`; 0x007A4100 reads it with GetFlag(0), DAOLib PATHFINDING.md a91beef). Vector 0
                    // the position, vector 1 the raw orientation and object 0 the area are the location's, kept in it
                    // (`CommandData::object`).
                    (Vec::new(), vec![true])
                };
                let v = self.keep_command(CommandData {
                    kind: if command == COMMAND_MOVE_TO_LOCATION {
                        MOVE_TO_LOCATION
                    } else {
                        JUMP_TO_LOCATION
                    },
                    ints,
                    flags,
                    location: Some(l),
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_MOVE_TO_OBJECT => {
                // CommandMoveToObject (ScriptCommand::COMMANDMOVETOOBJECT 0x0066F260, commands.md): the pops are the
                // target (0x0066F299), the run (0x0066F2C7), the minimum range (0x0066F2DB), bUseOriginalPosition
                // (0x0066F2EF) and the maximum range (0x0066F309). The maximum is raised to the minimum only when the
                // minimum is strictly above it (`FCOM` of the minimum against the maximum at 0x0066F31A, the store at
                // 0x0066F325 skipped by `TEST AH, 0x41; JNZ` when it is below, equal or unordered): an equal or NaN
                // pair keeps the maximum as given. Then type 0x15 (`Command::SetType` at 0x0066F3CE) with object 0
                // the target (0x0066F387), flag 1 the run (0x0066F395), float 0 the maximum (0x0066F3A6), float 1 the
                // minimum (0x0066F3B7) and flag 5 bUseOriginalPosition (0x0066F3C5). The handler looks the target up
                // nowhere: any id, OBJECT_INVALID too, is stored as it is.
                // Left: the null command pushed without a command pool (`JZ` at 0x0066F33E): the pool is made with
                // the game, and `keep_command` always has the world. The -0x27E of a push out of memory (0x0066F3E8):
                // `Machine::push` cannot fail. The data's failed operator new (0x0066F374) and the release of the
                // handler's reference (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x0066F409): memory management,
                // the command a value here. The flags' raw ints (`CDataArrays::SetFlag` 0x00A5B890 is handed the int
                // as popped): `CommandData::flags` are bools, their readers test them against 0 alone and shipped
                // scripts pass TRUE or FALSE.
                let target = m.pop_object()?;
                let run = m.pop_int()? != 0;
                let min = m.pop_float()?;
                let original = m.pop_int()? != 0;
                let max = m.pop_float()?;
                let mut flags = vec![false; 6];
                (flags[1], flags[5]) = (run, original);
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_OBJECT,
                    floats: vec![if min > max { min } else { max }, min],
                    objects: vec![target],
                    flags,
                    ..CommandData::default()
                });
                m.push(v);
            }
            // CommandJumpToObject 0x0066FEF0: handler (DAOLib dev/script_commands)
            COMMAND_JUMP_TO_OBJECT => {
                let target = m.pop_object()?;
                let v = self.keep_command(CommandData {
                    kind: JUMP_TO_OBJECT,
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            SET_COMMAND_INT => {
                // SetCommandInt (0x0066ED10, commands.md): set on the handler's own copy, which it
                // then frees, returning nothing: it changes no command at all.
                self.pop_command(m)?;
                m.pop_int()?;
                m.pop_int()?;
            }
            // SetCommandFloat (0x0066EE60, commands.md), SetCommandObject (0x0066EFC0): the command with an
            // argument set, returned. All three pops come first (0x0066EE89, 0x0066EEA9, 0x0066EEBD; SetCommandObject's
            // command, object, int at 0x0066EFEB, 0x0066F00B, 0x0066F01F); a null command skips the set (`JZ` at
            // 0x0066EECC, 0x0066F02E) and is returned as it is; the set is on the handler's copy, pushed
            // (`StackPushEngineStructure` 0x00A2D920 at 0x0066EEF0, a new command here) and then released (0x0066EF0C,
            // the drop), so the command the script passed is not changed. A negative index
            // clears the floats and the value is lost (CDataArrays::SetFloat 0x00A5B7D0 compares the index
            // unsigned with the size and resizes to index + 1, 0x00534B10 → the vector resize 0x00533920, a size
            // of 0 for -1: commands.md).
            // Left: the -0x27E of a push out of memory (0x0066EEF9, 0x0066F058): `Machine::push` cannot fail. The set
            // on a command that is there with type 0 (the exe skips only a null pointer, 0x0066F02C): `keep_command`
            // and `pop_command` hold type 0 as the null command, and only CommandStartConversation run for an invalid
            // OBJECT_SELF (0x0066E1F0) makes one. SetCommandObject's index below -1 (`CommandData::clear_objects`).
            SET_COMMAND_FLOAT | SET_COMMAND_OBJECT => {
                let mut c = self.pop_command(m)?;
                let value = m.pop()?;
                let index = m.pop_int()?;
                if c.kind != 0 {
                    match (command, value, usize::try_from(index)) {
                        // 0x0066EEDE: CDataArrays::SetFloat on the command's data (`CommandData::set_float`).
                        (SET_COMMAND_FLOAT, Value::Float(v), _) => c.set_float(index, v),
                        // 0x0066F03D: CDataArrays::SetObject (0x00A5B950) resizes the objects to index + 1 (0 for -1)
                        // and loses the value; past the end the gap is the id 0 (`CommandData::set_object`).
                        (SET_COMMAND_OBJECT, Value::Object(_), Err(_)) => c.clear_objects(),
                        (SET_COMMAND_OBJECT, Value::Object(v), Ok(i)) => c.set_object(i, v),
                        (_, v, _) => return Err(format!("SetCommand ({command}) given {v:?}")),
                    }
                }
                let v = self.keep_command(c);
                m.push(v);
            }
            COMMAND_MOVE_TO_MULTI_LOCATIONS => {
                let places = match m.pop()? {
                    Value::Array(_, elements) => elements.to_vec(),
                    v => return Err(format!("a location[] wanted, {v:?} found")),
                };
                let mut locations = Vec::new();
                for p in places {
                    m.push(p);
                    locations.push(self.pop_location(m)?);
                }
                // CommandMoveToMultiLocations (0x00673280, commands.md): type 22, int 4 the count,
                // ints 5 and 6 the first place (lowered to the last when past it, never raised:
                // -1 for none), flag 1 run, flag 15 loop; each place's position alone (vector
                // 5 + i in the exe; here the locations, their facing and area unread). Int 1 also
                // holds the first place, where the host reads it (Paragon's own).
                let run = m.pop_int()? != 0;
                let first = m.pop_int()?;
                let looped = m.pop_int()? != 0;
                let count = locations.len() as i32;
                let first = if first >= count { count - 1 } else { first };
                let mut flags = vec![false; 16];
                (flags[1], flags[15]) = (run, looped);
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_POINTS,
                    ints: vec![0, first, 0, 0, count, first, first],
                    locations,
                    flags,
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_ATTACK => {
                let target = m.pop_object()?;
                let forced = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: ATTACK,
                    ints: vec![forced],
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_TURN => {
                let facing = m.pop_float()?;
                let v = self.keep_command(super::command_turn(facing));
                m.push(v);
            }
            // CommandUseAbility (ScriptCommand::COMMANDUSEABILITY 0x006701B0): the pops are the ability (0x00670227), the
            // target (0x0067023B), the point (0x0067024F), the conjure time (0x0067026D) and the item's tag (0x0067028E),
            // any failing pop ending the script. Type 0x19 (`Command::SetType` at 0x00670348) with int 0 the ability
            // (0x006702F9), object 0 the target as popped (0x00670307, looked up nowhere), vector 0 the point
            // (0x00670315), float 0 the conjure time (0x00670326), object 1 OBJECT_INVALID (`SetObject(1, -1)` at
            // 0x00670331: the item a player's order puts there, `explore_actions::use_ability`) and string 0 the tag
            // (0x0067033F).
            // Left: the -1.0 stored before the float's pop (0x00670258): a failed pop ends the handler (0x00670274)
            // before it is read. The null command pushed without a command pool (`JZ` at 0x006702B4): the pool is made
            // with the game, and `keep_command` always has the world. The -0x27E of a push out of memory (0x00670373):
            // `Machine::push` cannot fail. The data's failed operator new (0x006702E9) and the release of the
            // handler's reference (`CommandPool::ReleaseCommand` 0x0066E3A0 at 0x00670383): memory management, the
            // command a value here.
            COMMAND_USE_ABILITY => {
                let ability = m.pop_int()?;
                let target = m.pop_object()?;
                let point = m.pop_vector()?;
                let conjure = m.pop_float()?;
                let item = m.pop_string()?.to_string();
                let v = self.keep_command(CommandData {
                    kind: USE_ABILITY,
                    ints: vec![ability],
                    // The engine's layout: float 0 the conjure time, vector 0 the point (here the location).
                    floats: vec![conjure],
                    location: Some(Location {
                        position: point,
                        ..Location::default()
                    }),
                    objects: vec![target, OBJECT_INVALID],
                    strings: vec![item],
                    ..CommandData::default()
                });
                m.push(v);
            }
            // CommandUseObject 0x0066F770: handler (DAOLib dev/script_commands)
            COMMAND_USE_OBJECT => {
                let target = m.pop_object()?;
                let action = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: USE_OBJECT,
                    ints: vec![action],
                    objects: vec![target],
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_MOVE_AWAY_FROM_OBJECT => {
                // CommandMoveAwayFromObject (0x0066F430, commands.md): a MoveToObject (type 21), its
                // range 0.5 and 0, float 4 the distance away, flag 1 run, flag 5 set.
                let target = m.pop_object()?;
                let away = m.pop_float()?;
                let run = m.pop_int()? != 0;
                let mut flags = vec![false; 6];
                (flags[1], flags[5]) = (run, true);
                let v = self.keep_command(CommandData {
                    kind: MOVE_TO_OBJECT,
                    floats: vec![0.5, 0.0, 0.0, 0.0, away],
                    objects: vec![target],
                    flags,
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_FLY => {
                // CommandFly (ScriptCommand::COMMANDFLY 0x0066F5C0, commands.md): the place to fly to, and
                // static as CommandDeathBlow's is; flag 0 is a second int script.ldf does not declare, popped after
                // the location only when the call gives more than one argument (`if (1 < paramCount)`). The
                // shipped scripts give it: rules_core and ai_main_h_2's users push FALSE then the location.
                let l = self.pop_location(m)?;
                let flag = if args > 1 { m.pop_int()? != 0 } else { false };
                let v = self.keep_command(CommandData {
                    kind: FLY,
                    location: Some(l),
                    flags: vec![flag],
                    is_static: true,
                    ..CommandData::default()
                });
                m.push(v);
            }
            // CommandSwitchWeaponSet 0x0066FA20: handler (DAOLib dev/script_commands)
            COMMAND_SWITCH_WEAPON_SET => {
                let set = m.pop_int()?;
                let v = self.keep_command(CommandData {
                    kind: SWITCH_WEAPON_SETS,
                    ints: vec![set],
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_SHEATHE_WEAPONS | COMMAND_UNSHEATHE_WEAPONS => {
                // Sheathing (0x0066FB30, commands.md), int 0 whether it sheathes (0) or draws (1).
                let v = self.keep_command(CommandData {
                    kind: SHEATHING,
                    ints: vec![i32::from(command == COMMAND_UNSHEATHE_WEAPONS)],
                    ..CommandData::default()
                });
                m.push(v);
            }
            // CommandDeathBlow 0x0066E860: handler (DAOLib dev/script_commands). Type 0x26 (`Command::SetType` at 0x0066E96E),
            // int 0 the death flag (`SetInteger(0, ..)` at 0x0066E954), object 0 the target (`SetObject(0, ..)` at
            // 0x0066E962), and static (+0xC = 1 at 0x0066E973), which AddCommand then overwrites with its bStatic.
            COMMAND_DEATH_BLOW => {
                let mut target = m.pop_object()?;
                let death = m.pop_int()?;
                // A third argument is an object that replaces the target (`0066E8DF CMP argc,2 / JLE`).
                if args > DEATHBLOW_DECLARED_ARGUMENTS {
                    target = m.pop_object()?;
                }
                let v = self.keep_command(CommandData {
                    kind: DEATHBLOW,
                    ints: vec![death],
                    objects: vec![target],
                    is_static: true,
                    ..CommandData::default()
                });
                m.push(v);
            }
            COMMAND_START_CONVERSATION => {
                // CommandStartConversation (0x0066E1F0, commands.md): filled only when the script
                // runs for a valid OBJECT_SELF; else a command of no type and no arguments. The
                // exe faults when one is started with an invalid target; here the host fails it.
                let target = m.pop_object()?;
                let dialog = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x0066E274
                let c = if self.world.get(m.caller).is_some() {
                    CommandData {
                        kind: START_CONVERSATION,
                        objects: vec![target],
                        strings: vec![dialog],
                        ..CommandData::default()
                    }
                } else {
                    CommandData::default()
                };
                let v = self.keep_command(c);
                m.push(v);
            }
            INTERACT_WITH_OBJECT => {
                // InteractWithObject (0x0065C110, commands.md): for a creature only, then for the
                // target too if it is a creature (its other party the creature, not the initiator).
                let creature = m.pop_object()?;
                let target = m.pop_object()?;
                let ints = (0..5).map(|_| m.pop_int()).collect::<Result<Vec<_>, _>>()?;
                let is_creature = |w: &World, o: u32| {
                    w.get(o)
                        .is_some_and(|o| o.kind == crate::world::state::object::ObjectType::Creature)
                };
                if is_creature(self.world, creature) {
                    self.interact_with_object(creature, target, true, &ints);
                    if is_creature(self.world, target) {
                        self.interact_with_object(target, creature, false, &ints);
                    }
                }
            }
            // GetPreviousCommand 0x0065BE80: handler (DAOLib dev/script_commands). The object is `GetObjectById`'s
            // (0x005D5BE0 at 0x0065BEB2, `World::object`), and its +0x2C8 (`CCObject::GetPreviousCommand` 0x0073C5E0 at
            // 0x0065BEBD) the command its last end kept; an id not found, or the module's, an area's or the party's, pushes
            // the null command (ESI cleared at 0x0065BEB0), type 0, which `keep_command` makes no id for.
            // Left: the -0x27E of a push out of memory (0x0065BEDB): `Machine::push` cannot fail.
            GET_PREVIOUS_COMMAND => {
                let object = m.pop_object()?;
                let c = self
                    .world
                    .object(object)
                    .and_then(|o| o.previous.clone())
                    .unwrap_or_default();
                let v = self.keep_command(c);
                m.push(v);
            }
            REMOVE_COMMAND_BY_INDEX => {
                // RemoveCommandByIndex (0x0065C040, commands.md): the queue alone (index 0 the next
                // waiting), its low 16 bits unsigned; taken out silently, with no end.
                // `CCObject::ForScript_RemoveCommandByIndex` (0x0073CA90, at 0x0065C0A2): the queue (+0x2CC) walked from its
                // front, the index its low 16 bits (`MOVZX` at 0x0073CABF, `queue_index`); the entry erased (0x0073CAF6) and
                // released (`CommandPool::Release` 0x0066DE30, the drop here), nothing past the end. Both pops come first
                // (0x0065C056, 0x0065C074), then the object, `GetObjectById`'s (0x005D5BE0 at 0x0065C093, `World::object_mut`):
                // an id not found, or the module's, an area's or the party's, is changed in nothing (`JZ` at 0x0065C09A).
                // Nothing is pushed (0x0065C0A7 returns 0).
                let object = m.pop_object()?;
                let index = queue_index(m.pop_int()?);
                if let Some(o) = self.world.object_mut(object)
                    && index < o.commands.len()
                {
                    o.commands.remove(index);
                }
            }
            // ClearCurrentCommand 0x0065BF50: handler (DAOLib dev/script_commands). The object is `GetObjectById`'s
            // (0x005D5BE0 at 0x0065BF77, `World::object`): an id not found, or the module's, an area's or the party's, is
            // cleared of nothing (`JZ` at 0x0065BF7E). Nothing is pushed (0x0065BF8F returns 0).
            CLEAR_CURRENT_COMMAND => {
                // `ClearCurrentCommand(-2, 0, 1, 0)` (0x0065BF8A): the command under way ends as cleared
                // (COMMAND_FAILED_COMMAND_CLEARED) unless static (0x0073C759), whatever its step.
                let object = m.pop_object()?;
                if self.world.object(object).is_some() {
                    self.world.clear_current_command(object, true, false);
                }
            }
            // CommandEquipItem 0x00651150, CommandEquipItem 0x0066F8B0: handler (DAOLib dev/script_commands)
            COMMAND_EQUIP_ITEM | COMMAND_UNEQUIP_ITEM => {
                let item = m.pop_object()?;
                let (kind, ints) = if command == COMMAND_EQUIP_ITEM {
                    (EQUIP_ITEM, vec![m.pop_int()?, m.pop_int()?])
                } else {
                    (UNEQUIP_ITEM, Vec::new())
                };
                let v = self.keep_command(CommandData {
                    kind,
                    ints,
                    objects: vec![item],
                    ..CommandData::default()
                });
                m.push(v);
            }
            // GetCommandIsPlayerIssued (0x00651090): the command's +0x10 (read at 0x006510C0), which QueuePlayerCommand sets
            // (`player_issued`), 0 for a script's own and for the null command.
            GET_COMMAND_IS_PLAYER_ISSUED => {
                let c = self.pop_command(m)?;
                m.push(Value::Int(c.player_issued.into())); // CALL 0x006510CA
            }
            // GetCommandPriority (0x0066EC10): always 0, nothing read.
            GET_COMMAND_PRIORITY => {
                self.pop_command(m)?;
                m.push(Value::Int(0));
            }
            // GetLocalCommand 0x00657500: handler (DAOLib dev/script_commands)
            GET_LOCAL_COMMAND => {
                // GetLocalCommand (`ScriptBackend::ForScript_GetLocalCommand` 0x00703170).
                let object = m.pop_object()?;
                let name = m.pop_string()?;
                // A missing object, table (the party, a map and a pin have none, 0x00657500) or variable pushes the null command
                // (0x00657620: EDI stays 0 on every failure path): type 0, which `keep_command` makes no id for.
                let c = self
                    .world
                    .get(object)
                    .filter(|o| o.kind.has_script_state())
                    .and_then(|o| o.locals.commands.get(&*name))
                    .cloned()
                    .unwrap_or_default();
                let v = self.keep_command(c);
                m.push(v);
            }
            // SetLocalCommand 0x0066E3F0: handler (DAOLib dev/script_commands). All three pops come first (0x0066E43E,
            // 0x0066E469, 0x0066E49A), then the object, `GetGameObjectById`'s (0x005D5840 at 0x0066E4AE): only three classes
            // keep a table, an area by its type byte (4, +0x260 at 0x0066E4C9), the module (3, +0x394 at 0x0066E4DA) and a
            // `CCObject` by its cast (slot +0x18, +0x2E0 at 0x0066E4F4); the party, a world map or a pin, as an id not
            // found, keeps nothing (`ObjectType::has_script_state`). Nothing is pushed (0x0066E54C returns 0).
            SET_LOCAL_COMMAND => {
                // SetLocalCommand (`ScriptBackend::ForScript_SetLocalCommand` 0x00704020).
                let object = m.pop_object()?;
                let name = m.pop_string()?.to_string();
                let c = self.pop_command(m)?;
                // ForScript_SetLocalCommand (0x00704020): a declared name only (`FindOrCreateVariable` 0x00703BF0 with
                // create 0, `PUSH 0x0` at 0x0066E520), as the other setters; the command stored as a copy (`Command_copy`
                // 0x00741F30 into a new record, `CopyFrom` 0x00741FC0 over one already there).
                let declared_first = self.data.is_some_and(|d| d.locals_declared_first());
                if let Some(o) = self.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
                    crate::scripting::functions::store(&mut o.locals.commands, name, c, declared_first);
                }
            }
            // EnablevEvent 0x00658CC0: handler (DAOLib dev/script_commands)
            ENABLEV_EVENT => {
                // EnablevEvent: the object's set (0x00698C00), the module's (`CCModule::SetEventEnabled` 0x00601610, tested by
                // `IsEventEnabled` 0x005FFE90) insert the type when bEnable is 0 and erase it otherwise; the area's (0x00681750, its set at +0x3A8) is the same code.
                // The object is `GetGameObjectById`'s (0x005D5840 at 0x00658D15) and only three classes keep a set: a
                // `CCObject` by its cast (slot +0x18, 0x00658D27), an area (type byte 4, 0x00658D53) and the module (3,
                // 0x00658D7A); the party, a world map or a pin changes nothing (`ObjectType::has_script_state`).
                let object = m.pop_object()?;
                let enable = m.pop_int()? != 0;
                let kind = m.pop_int()?;
                if self.world.get(object).is_some_and(|o| o.kind.has_script_state()) {
                    self.world.set_event_enabled(object, kind, enable);
                }
            }
            REGISTER_EVENT_LISTENER | UNREGISTER_EVENT_LISTENER => {
                // RegisterEventListener (0x00658DB0, DAOLib dev/script_commands/events.md; the area's 0x00682930 and the module's
                // 0x00601D00 find or make the record of the type in a list kept sorted by type, FindEventListener 0x005FE8A0, and append
                // the listener; the area's UnregisterEventListener 0x0067FAF0 removes it) ignores
                // EVENT_TYPE_LISTENER (21) and any type from 105 up (a signed compare: negative
                // types are taken), so the scripts' own events (1000 up) cannot be listened to;
                // the listener is not looked up. UnregisterEventListener (0x00658F20) has no such
                // filter. Who hears what, and when: events::dispatch.
                // The target is `GetGameObjectById`'s (0x005D5840 at 0x00658E1A) and only three classes keep listeners: a
                // `CCObject` by its cast (slot +0x18, 0x00658E2C, 0x0069B270), an area (type byte 4, 0x00658E58) and the
                // module (3, 0x00658E7F); the party, a world map or a pin registers nothing (`ObjectType::has_script_state`).
                let target = m.pop_object()?;
                let listener = m.pop_object()?;
                let kind = m.pop_int()?;
                if command == UNREGISTER_EVENT_LISTENER {
                    self.world.unlisten(target, listener, kind);
                } else if kind != crate::scripting::events::LISTENER
                    && kind < LISTENABLE_TYPES_END
                    && self.world.get(target).is_some_and(|o| o.kind.has_script_state())
                {
                    self.world.listen(target, listener, kind);
                }
            }
            HANDLE_EVENT_STRING => {
                // HandleEvent_String (0x006588E0, events.md): the event handed to OBJECT_SELF at
                // once with sName as the script, or its own script where sName is empty; not
                // through engineevents.gda. By OBJECT_SELF's kind (Functions::hand_on): an area's or
                // the module's script run alone (0x0067BFB0, 0x005FE840); another object's through
                // Functions::deliver (0x006985F0), where an event type it has switched off or no
                // script runs nothing, and its listeners are told after. A script not in the install
                // runs nothing and the caller goes on (0x00658A77 returns 0; Functions::handle_event).
                // The exe does not cut ".ncs" from sName: nothing in the handler strips an extension, so
                // such a name loads as "x.ncs.ncs" (the loader 0x00A2DC10 appends ".ncs") and Resources::Find
                // (0x004D5BA0), lower-casing it and keying the type on its last three characters, finds the
                // type and no source: nothing runs, silently (events.md and FILES.md, read 2026-10-29 by
                // lib-agent-2). handle_event takes the name as given, so the same.
                let e = self.pop_event(m)?;
                let name = m.pop_string()?;
                let caller = m.caller;
                let name = if name.is_empty() {
                    self.world.get(caller).map(|o| o.script.clone()).unwrap_or_default()
                } else {
                    name.to_string()
                };
                // As HANDLEEVENT, no answer is read from the run (the CALLs at 0x006589D3, 0x00658A11 and 0x00658A4B
                // return nothing; `XOR EAX,EAX` at 0x00658A77): a handed script that fails ends alone.
                if let Err(error) = self.hand_on(caller, e, &name) {
                    self.log.push(format!("HandleEvent_String {name}: {error}"));
                }
            }
            // The running script: its name, and as a resource with its extension.
            // GetCurrentScriptName 0x00654D40: handler (DAOLib dev/script_commands)
            GET_CURRENT_SCRIPT_NAME => m.push(Value::String(m.script.clone().into())),
            // GetCurrentScriptResource 0x00654D70: handler (DAOLib dev/script_commands)
            GET_CURRENT_SCRIPT_RESOURCE => m.push(Value::Resource(format!("{}.ncs", m.script).into())),
            // Events' locations and resources.
            GET_EVENT_LOCATION | GET_EVENT_RESOURCE => {
                let e = self.pop_event(m)?;
                // A negative index passes the exe's signed `count > index` test (JLE at 0x00658500) and reads outside the vector;
                // that read is undefined, so it answers the past-the-end (0, 0, 0) here.
                let i = usize::try_from(m.pop_int()?).unwrap_or(usize::MAX);
                if command == GET_EVENT_LOCATION {
                    // GetEventLocation (0x00658470, events.md): the event keeps a position alone
                    // (its vector), (0, 0, 0) past the end; the area is its creator's where the
                    // creator is now (its +0x254, 0x00658529), 0 (not OBJECT_INVALID, EDI cleared at 0x0065851E) for a
                    // creator `GetObjectById` (0x005D5BE0 at 0x00658520, `World::object`) does not find: one not there, or
                    // the module, an area or the party; the orientation (0, 0, 0, w) the empty one, which
                    // GetFacingFromLocation reads back as -90 (0x00658577).
                    let area = self.world.object(e.creator).map_or(0, |o| o.area);
                    let position = e.locations.get(i).map_or(Vec3::ZERO, |l| l.position);
                    let v = self.keep_location(Location {
                        area,
                        position,
                        ..Location::empty()
                    });
                    m.push(v);
                } else {
                    // GetEventResource (0x00659090, the event's `CScriptEvent::GetResource` 0x0069C0F0): a name that is not a
                    // resource's name (1 to 32
                    // characters of letters, digits, `_-() .`, with an extension of up to 3 after
                    // a `.` not first) reads back empty.
                    let r = e.resources.get(i).filter(|r| resource_name(r)).cloned();
                    m.push(Value::Resource(r.unwrap_or_default().into()));
                }
            }
            SET_EVENT_LOCATION | SET_EVENT_RESOURCE => {
                // SetEventLocation (0x006585F0) keeps the location's position alone, its area and
                // orientation dropped; SetEventResource (0x006591D0, `ScriptBackend::ForScript_SetEventResource` 0x0069CF90)
                // the name as given, unchecked.
                // A negative index: SetEventLocation faults in the exe (CDataArrays::SetVector 0x00A5A9B0
                // resizes by index + 1 and stores at data + index x 16 with no bounds check, events.md, [C] by the
                // arithmetic); Paragon keeps "nothing changes".
                let mut e = self.pop_event(m)?;
                let index = m.pop_int()?;
                let i = usize::try_from(index).ok();
                if command == SET_EVENT_LOCATION {
                    let l = self.pop_location(m)?;
                    let kept = Location {
                        area: OBJECT_INVALID,
                        position: l.position,
                        facing: 0.0,
                        orientation: None,
                    };
                    if let Some(i) = i {
                        put(
                            &mut e.locations,
                            i,
                            Location {
                                area: OBJECT_INVALID,
                                ..Location::default()
                            },
                            kept,
                        );
                    }
                } else {
                    let r = m.stack_pop_resource()?.to_string(); // StackPopResource, 0x0065925F
                    match i {
                        Some(i) => put(&mut e.resources, i, String::new(), r),
                        // -1 is past the count as unsigned (JC at 0x0069D01A), so the list is resized to index + 1,
                        // which wraps to 0 (`std::vector::resize` 0x0069CC70 at 0x0069D020): the list is cleared. The
                        // name then goes to what `ECDynArray::GetOrDefault` (0x0069BD60) answers out of range, the
                        // shared default string at 0xC35388, not to the event; that write into the shared default is
                        // not kept. Any other negative index asks the resize for some four billion names.
                        None if index == -1 => e.resources.clear(),
                        None => {}
                    }
                }
                let v = self.event_value(e);
                m.push(v);
            }
            SET_EVENT_SCRIPT => {
                // SetEventScript (0x00658AA0, events.md): the name cut at its first `.`
                // (R"x.ncs" is x); empty clears the script, so its events then run nothing. Not
                // checked to exist; events already queued run the new one. The object is `GetGameObjectById`'s
                // (0x005D5840 at 0x00658B91) and the script is stored only where it has one: a `CCObject` by its cast
                // (slot +0x18, +0x26C at 0x00658BB9), an area or the module by its type byte (+0x14, 0x00658BD0 and
                // 0x00658BEA); the party, a world map or a pin keeps nothing (`ObjectType::has_script_state`).
                let object = m.pop_object()?;
                let script = m.stack_pop_resource()?; // StackPopResource, 0x00658B16
                let stem = script.split('.').next().unwrap_or_default().to_owned();
                if let Some(o) = self.world.get_mut(object).filter(|o| o.kind.has_script_state()) {
                    o.script = stem;
                }
            }
            _ => unreachable!("arity() lists only these"),
        }
        Ok(())
    }

    /// `CCCreature::ForScript_InteractWithObject` (0x006A9390, commands.md): the id, pose, loops and exit are stored whatever
    /// it is doing (0x006A939F-0x006A93B7), so a creature already interacting (its current command type 37: 0x006A93C2) takes
    /// them with no new command; else an interaction is queued at its front (`QueueInteractCommand` 0x006A3920:
    /// `QueueCommand(command, front 1, override -1)`, so commands.gda's add behaviour of row 37 applies first, a hard
    /// clear in the shipped table, ending what the creature was doing): object 0 the other party, ints 0
    /// to 2 the id, pose and loops, flag 2 whether it began it, flag 4 bPlayExit, flag 1
    /// bSkipReposition. `ints` are the script's id, pose, loops, bPlayExit, bSkipReposition.
    fn interact_with_object(&mut self, creature: u32, other: u32, initiator: bool, ints: &[i32]) {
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
const DEATHBLOW_DECLARED_ARGUMENTS: u8 = 2;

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
pub(super) const ADD_COMMAND_FRONT: i32 = 1;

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
